mod ast_verify;
mod dict_build;

use clap::{Parser, Subcommand};
use regex::Regex;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const TARGETS: [&str; 2] = ["main.js", "renderer.js"];

#[derive(Parser)]
#[command(
    name = "gdzh-tools",
    about = "Build, verification and release gates for GitHub Desktop 汉化工具"
)]
struct Cli {
    /// Repository root (defaults to the current directory)
    #[arg(long, global = true)]
    root: Option<PathBuf>,
    #[command(subcommand)]
    command: Commands,
}

#[allow(clippy::large_enum_variant)] // clap 子命令参数集天然大小不一，进程启动只解析一次
#[derive(Subcommand)]
enum Commands {
    /// 生成或校验 dictionaries/manifest.json
    Manifest {
        /// 只校验，不写入
        #[arg(long)]
        check: bool,
    },
    /// 校验全部字典文件、清单散列与 provenance
    CheckDictionaries,
    /// 用 Rust/oxc 校验译文只改动已审核的显示上下文
    VerifyAst {
        #[arg(long)]
        original: PathBuf,
        #[arg(long)]
        translated: PathBuf,
    },
    /// 由官方原版脚本与 `.zh` 规则在严格显示上下文内生成字典（先校验后落盘）
    BuildDictionary {
        #[arg(long)]
        version: String,
        /// 包含官方原版 main.js / renderer.js / *.LICENSE.txt 的目录
        #[arg(long)]
        original_dir: PathBuf,
        /// `.zh` 四列规则文件路径
        #[arg(long)]
        rules: PathBuf,
        #[arg(long)]
        output_dir: PathBuf,
        /// 可选：已验证旧字典目录，用作助记符安全的补充译文
        #[arg(long)]
        fallback_from: Option<PathBuf>,
        /// 可选：回退字典对应的官方原版脚本目录（跨版本回退时必填）
        #[arg(long)]
        fallback_original_dir: Option<PathBuf>,
        #[arg(long)]
        package_url: Option<String>,
        #[arg(long)]
        checksums_url: Option<String>,
        #[arg(long)]
        package_sha256: String,
        /// 写入 provenance 的规则仓库相对路径
        #[arg(long)]
        rules_repo_path: Option<String>,
        #[arg(long)]
        rules_source_note: Option<String>,
    },
    /// 下载/核验官方原包与 checksums.txt，并用 Rust AST 门禁核对全部规则构建字典
    VerifyOfficial {
        /// 只核验指定版本（可重复；默认核验所有规则构建版本）
        #[arg(long)]
        version: Vec<String>,
        /// nupkg 缓存目录（默认 .work/official-packages）
        #[arg(long)]
        packages_dir: Option<PathBuf>,
    },
    /// 校验工具运行时不包含网络请求/凭据写入
    CheckPrivacy,
    /// 以去标识路径映射（--remap-path-prefix）构建 release GUI 与 CLI
    BuildRelease,
    /// 发布前检查工作树、tag 与 EXE
    CheckRelease {
        #[arg(long)]
        exe: Option<PathBuf>,
        #[arg(long)]
        require_tag: bool,
    },
}

fn sha256_bytes(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(sha256_bytes(&bytes))
}

fn version_numbers(version: &str) -> Vec<u64> {
    let re = Regex::new(r"\d+").unwrap();
    re.find_iter(version)
        .filter_map(|m| m.as_str().parse().ok())
        .collect()
}

fn collect_entries(root: &Path) -> Result<Map<String, Value>, String> {
    let dictionaries = root.join("dictionaries");
    let mut versions: Vec<(String, PathBuf)> = Vec::new();
    let entries = fs::read_dir(&dictionaries)
        .map_err(|e| format!("无法读取 {}: {e}", dictionaries.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && TARGETS.iter().all(|t| path.join(t).is_file()) {
            versions.push((entry.file_name().to_string_lossy().into_owned(), path));
        }
    }
    versions.sort_by(|a, b| {
        version_numbers(&a.0)
            .cmp(&version_numbers(&b.0))
            .then_with(|| a.0.cmp(&b.0))
    });
    let mut map = Map::new();
    for (version, dir) in versions {
        let mut files = Map::new();
        for target in TARGETS {
            let path = dir.join(target);
            let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            files.insert(
                target.to_string(),
                json!({"sha256": sha256_bytes(&bytes), "size": bytes.len()}),
            );
        }
        let source = if dir.join("provenance.json").is_file() {
            "official-adaptation"
        } else {
            "upstream-743859910"
        };
        map.insert(version, json!({"source": source, "files": files}));
    }
    Ok(map)
}

fn check_manifest(root: &Path) -> Result<(Value, Vec<String>), String> {
    let path = root.join("dictionaries/manifest.json");
    let text = fs::read_to_string(&path).map_err(|e| format!("缺少 {}：{e}", path.display()))?;
    let manifest: Value = serde_json::from_str(&text).map_err(|e| format!("清单无法解析：{e}"))?;
    let mut failures = Vec::new();
    let Some(versions) = manifest.get("versions").and_then(Value::as_object) else {
        return Err("清单缺少 versions 对象".to_string());
    };
    for (version, entry) in versions {
        let dir = root.join("dictionaries").join(version);
        for target in TARGETS {
            let path = dir.join(target);
            let expected = entry
                .get("files")
                .and_then(|f| f.get(target))
                .and_then(|f| f.get("sha256"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if !path.is_file() {
                failures.push(format!("{version}/{target}: 文件缺失"));
            } else if expected.is_empty() {
                failures.push(format!("{version}/{target}: 清单缺少散列"));
            } else {
                let actual = sha256_file(&path)?;
                if actual != expected {
                    failures.push(format!("{version}/{target}: 散列不一致"));
                }
            }
        }
    }
    let actual = collect_entries(root)?;
    for version in actual.keys() {
        if !versions.contains_key(version) {
            failures.push(format!("{version}: 目录存在但未登记到清单"));
        }
    }
    for version in versions.keys() {
        if !actual.contains_key(version) {
            failures.push(format!("{version}: 清单已登记但目录不可用"));
        }
    }
    Ok((manifest, failures))
}

fn cmd_manifest(root: &Path, check: bool) -> Result<(), String> {
    let manifest_path = root.join("dictionaries/manifest.json");
    if check {
        let (manifest, failures) = check_manifest(root)?;
        if !failures.is_empty() {
            for failure in &failures {
                eprintln!("✗ {failure}");
            }
            return Err(format!("{} 项清单校验失败", failures.len()));
        }
        let count = manifest
            .get("versions")
            .and_then(Value::as_object)
            .map(|m| m.len())
            .unwrap_or(0);
        println!("✓ 字典清单校验通过：{count} 个版本");
        return Ok(());
    }
    let entries = collect_entries(root)?;
    if entries.is_empty() {
        return Err("未找到任何字典版本".to_string());
    }
    let generated_at = chrono::Utc::now()
        .format("%Y-%m-%dT%H:%M:%S+00:00")
        .to_string();
    let manifest = json!({
        "schema": 1,
        "generated_at": generated_at,
        "targets": TARGETS,
        "versions": entries,
    });
    let text = format!(
        "{}\n",
        serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?
    );
    fs::write(&manifest_path, text)
        .map_err(|e| format!("写入 {}：{e}", manifest_path.display()))?;
    let count = manifest["versions"]
        .as_object()
        .map(|m| m.len())
        .unwrap_or(0);
    println!("✓ 已生成 {}（{count} 个版本）", manifest_path.display());
    Ok(())
}

fn cmd_check_dictionaries(root: &Path) -> Result<(), String> {
    let (_manifest, failures) = check_manifest(root)?;
    if !failures.is_empty() {
        for failure in &failures {
            eprintln!("✗ {failure}");
        }
        return Err(format!("{} 项校验失败", failures.len()));
    }
    let mut provenance_failures = Vec::new();
    let dictionaries = root.join("dictionaries");
    if let Ok(entries) = fs::read_dir(&dictionaries) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let version = entry.file_name().to_string_lossy().into_owned();
            if !TARGETS.iter().all(|t| path.join(t).is_file()) {
                continue;
            }
            for target in TARGETS {
                let bytes = fs::read(path.join(target)).map_err(|e| e.to_string())?;
                if bytes.is_empty() {
                    provenance_failures.push(format!("{version}/{target}: 文件为空"));
                }
                if let Err(error) = std::str::from_utf8(&bytes) {
                    provenance_failures.push(format!("{version}/{target}: 非 UTF-8（{error}）"));
                }
            }
            let provenance = path.join("provenance.json");
            if provenance.is_file() {
                let text = fs::read_to_string(&provenance).map_err(|e| e.to_string())?;
                let value: Value = serde_json::from_str(&text)
                    .map_err(|e| format!("{version}/provenance.json 无法解析：{e}"))?;
                if value.get("version").and_then(Value::as_str) != Some(version.as_str()) {
                    provenance_failures.push(format!("{version}/provenance.json 版本字段不一致"));
                }
                if let Some(rule_rel) = value.get("translation_rules").and_then(Value::as_str) {
                    let expected_rules_sha = value
                        .get("translation_rules_sha256")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let rule_path = root.join(rule_rel);
                    if expected_rules_sha.is_empty() || !rule_path.is_file() {
                        provenance_failures.push(format!(
                            "{version}: provenance 规则文件缺失或未记录规则散列"
                        ));
                    } else if sha256_file(&rule_path)? != expected_rules_sha.to_lowercase() {
                        provenance_failures
                            .push(format!("{version}: {rule_rel} 散列与 provenance 不一致"));
                    }
                }
                if let Some(files) = value.get("files").and_then(Value::as_object) {
                    for target in TARGETS {
                        let Some(entry) = files.get(target) else {
                            provenance_failures.push(format!("{version}/provenance 缺少 {target}"));
                            continue;
                        };
                        let expected = entry
                            .get("translated_sha256")
                            .or_else(|| entry.get("sha256"))
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        if expected.is_empty() {
                            provenance_failures
                                .push(format!("{version}/{target}: provenance 缺少译文散列"));
                        } else {
                            let actual = sha256_file(&path.join(target))?;
                            if actual != expected {
                                provenance_failures
                                    .push(format!("{version}/{target}: provenance 散列不一致"));
                            }
                        }
                    }
                }
            }
        }
    }
    if !provenance_failures.is_empty() {
        for failure in &provenance_failures {
            eprintln!("✗ {failure}");
        }
        return Err(format!("{} 项字典校验失败", provenance_failures.len()));
    }
    println!("✓ 字典内容与 provenance 校验通过");
    Ok(())
}

fn cmd_check_privacy(root: &Path) -> Result<(), String> {
    let mut failures = Vec::new();
    let lock = root.join("Cargo.lock");
    if lock.is_file() {
        let text = fs::read_to_string(&lock).map_err(|e| e.to_string())?;
        for forbidden in [
            "name = \"reqwest\"",
            "name = \"hyper\"",
            "name = \"ureq\"",
            "name = \"curl\"",
        ] {
            if text.contains(forbidden) {
                failures.push(format!("Cargo.lock 包含网络相关依赖：{forbidden}"));
            }
        }
    }
    let patterns = [
        (
            "硬编码 GitHub 密钥",
            Regex::new(r"gh[pousr]_[A-Za-z0-9_]{30,}").unwrap(),
        ),
        (
            "硬编码私钥",
            Regex::new(r"-----BEGIN [A-Z ]*PRIVATE KEY-----").unwrap(),
        ),
        (
            "疑似 AWS Access Key",
            Regex::new(r"\bAKIA[0-9A-Z]{16}\b").unwrap(),
        ),
        (
            "疑似 OpenAI 风格密钥",
            Regex::new(r"\bsk-[A-Za-z0-9]{20,}\b").unwrap(),
        ),
    ];
    let source_roots = [
        root.join("crates"),
        root.join("translations"),
        root.join("dictionaries"),
        root.join("docs"),
        root.join(".github"),
    ];
    for base in source_roots {
        if !base.exists() {
            continue;
        }
        scan_dir(&base, &patterns, &mut failures)?;
    }
    for name in [
        "README.md",
        "AGENTS.md",
        "CHANGELOG.md",
        "DESIGN.md",
        "THIRD_PARTY_NOTICES.md",
        "Cargo.toml",
        "Cargo.lock",
        ".gitignore",
        ".gitattributes",
    ] {
        let path = root.join(name);
        if path.is_file() {
            scan_file(&path, &patterns, &mut failures);
        }
    }
    if failures.is_empty() {
        println!("✓ 隐私与离线门禁通过");
        Ok(())
    } else {
        for failure in failures {
            eprintln!("✗ {failure}");
        }
        Err("隐私门禁失败".to_string())
    }
}

fn scan_file(path: &Path, patterns: &[(&str, Regex)], failures: &mut Vec<String>) {
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    for (label, re) in patterns {
        if re.is_match(&text) {
            failures.push(format!("{}：疑似{}", path.display(), label));
        }
    }
}

fn scan_dir(
    base: &Path,
    patterns: &[(&str, Regex)],
    failures: &mut Vec<String>,
) -> Result<(), String> {
    let Ok(entries) = fs::read_dir(base) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if matches!(
                name.as_str(),
                ".git" | "target" | "build_env" | "dist" | "node_modules" | ".work"
            ) {
                continue;
            }
            scan_dir(&path, patterns, failures)?;
        } else if matches!(
            path.extension().and_then(|e| e.to_str()),
            Some(
                "rs" | "py" | "mjs" | "js" | "json" | "toml" | "zh" | "md" | "txt" | "yml" | "yaml"
            )
        ) {
            scan_file(&path, patterns, failures);
        }
    }
    Ok(())
}

fn cmd_check_release(root: &Path, exe: Option<&Path>, require_tag: bool) -> Result<(), String> {
    fn git(root: &Path, args: &[&str]) -> Result<String, String> {
        let output = std::process::Command::new("git")
            .current_dir(root)
            .args(args)
            .output()
            .map_err(|e| format!("无法执行 git: {e}"))?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    }
    let status = git(root, &["status", "--porcelain"])?;
    if !status.is_empty() {
        return Err(format!("工作树不干净：\n{status}"));
    }
    let head = git(root, &["rev-parse", "HEAD"])?;
    println!(
        "[OK] clean working tree commit={}",
        &head[..head.len().min(12)]
    );
    if require_tag {
        let tag = git(root, &["describe", "--tags", "--exact-match", "HEAD"])
            .map_err(|_| "HEAD 没有 exact tag".to_string())?;
        println!("[OK] tag={tag}");
    }
    if let Some(exe) = exe {
        if !exe.is_file() {
            return Err(format!("EXE 不存在：{}", exe.display()));
        }
        let bytes = fs::read(exe).map_err(|e| format!("读取 EXE：{e}"))?;
        let mut embedded = Vec::new();
        if let Some(profile) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
            embedded.push(profile.join(".cargo"));
            embedded.push(profile);
        }
        embedded.push(root.to_path_buf());
        for path in embedded {
            for from in path_text_variants(&path) {
                if !from.is_empty() && contains_bytes(&bytes, from.as_bytes()) {
                    return Err(format!(
                        "EXE 内嵌本机/仓库构建路径（{}），请使用 `gdzh-tools build-release` 构建",
                        path.display()
                    ));
                }
            }
        }
        println!("[OK] exe 未内嵌本机用户路径/仓库绝对路径");
        if has_vcruntime_dependency(&bytes) {
            return Err(
                "EXE 依赖 VC++ 运行库（VCRUNTIME140.dll）；请使用 `gdzh-tools build-release`（静态 CRT）构建"
                    .to_string(),
            );
        }
        println!("[OK] exe 不依赖 VC++ 运行库（静态 CRT）");
        let sha = sha256_file(exe)?;
        println!(
            "[OK] exe={} size={} sha256={}…",
            exe.file_name().unwrap_or_default().to_string_lossy(),
            fs::metadata(exe).map(|m| m.len()).unwrap_or(0),
            &sha[..12]
        );
    }
    println!("[OK] release gate");
    Ok(())
}

fn path_text_variants(path: &Path) -> Vec<String> {
    let raw = path.to_string_lossy();
    let text = raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string();
    let slash = text.replace('\\', "/");
    let mut out = vec![text];
    if slash != out[0] {
        out.push(slash);
    }
    out
}

/// 生成 `--remap-path-prefix` 的（原前缀, 替换前缀）列表；替换侧绝不包含用户名或仓库绝对路径。
fn remap_rules_for(cargo_home: Option<&Path>, root: &Path) -> Vec<(String, String)> {
    let mut rules: Vec<(String, String)> = Vec::new();
    let mut push_source = |source: &Path, target: &str| {
        for from in path_text_variants(source) {
            if !rules.iter().any(|(existing, _)| existing == &from) {
                rules.push((from, target.to_string()));
            }
        }
    };
    if let Some(home) = cargo_home.filter(|p| !p.as_os_str().is_empty()) {
        push_source(home, "/cargo-home");
    }
    push_source(root, "src");
    rules
}

fn encoded_rustflags_with_remap(
    existing_encoded: Option<&str>,
    rules: &[(String, String)],
    crt_static: bool,
) -> String {
    let mut flags: Vec<String> = existing_encoded
        .unwrap_or("")
        .split('\u{1f}')
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    for (from, to) in rules {
        flags.push(format!("--remap-path-prefix={from}={to}"));
    }
    // 静态链接 CRT：release EXE 不再依赖外部 VCRUNTIME140.dll。
    if crt_static && !flags.iter().any(|flag| flag.contains("crt-static")) {
        flags.push("-C".to_string());
        flags.push("target-feature=+crt-static".to_string());
    }
    flags.join("\u{1f}")
}

/// 通过 `CARGO_ENCODED_RUSTFLAGS` 传参（支持路径含空格），不把构建机用户名写进 EXE。
fn cmd_build_release(root: &Path) -> Result<(), String> {
    let cargo_home = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .or_else(|| std::env::var_os("HOME"))
                .map(|home| PathBuf::from(home).join(".cargo"))
        });
    let rules = remap_rules_for(cargo_home.as_deref(), root);
    let crt_static = cfg!(all(windows, target_env = "msvc"));
    let encoded = encoded_rustflags_with_remap(
        std::env::var("CARGO_ENCODED_RUSTFLAGS").ok().as_deref(),
        &rules,
        crt_static,
    );
    for (package, bin) in [("gdzh-gui", "github-desktop-zh"), ("gdzh-cli", "gdzh")] {
        let status = std::process::Command::new("cargo")
            .current_dir(root)
            .env("CARGO_ENCODED_RUSTFLAGS", &encoded)
            .env_remove("RUSTFLAGS")
            .args([
                "build",
                "--release",
                "--locked",
                "-p",
                package,
                "--bin",
                bin,
            ])
            .status()
            .map_err(|e| format!("无法启动 cargo build：{e}"))?;
        if !status.success() {
            return Err(format!("release 构建失败：{package}/{bin}（{status}）"));
        }
    }
    println!("✓ release GUI/CLI 已构建（已启用构建路径重映射与静态 CRT，不含构建机用户名）");
    Ok(())
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let root = cli
        .root
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let result: Result<(), String> = match &cli.command {
        Commands::Manifest { check } => cmd_manifest(&root, *check),
        Commands::CheckDictionaries => cmd_check_dictionaries(&root),
        Commands::VerifyAst {
            original,
            translated,
        } => {
            let original_path = if original.is_absolute() {
                original.clone()
            } else {
                root.join(original)
            };
            let translated_path = if translated.is_absolute() {
                translated.clone()
            } else {
                root.join(translated)
            };
            match ast_verify::verify_files(&original_path, &translated_path) {
                Ok(summary) => {
                    println!(
                        "{}",
                        serde_json::to_string(&json!({
                            "file": translated_path.file_name().and_then(|n| n.to_str()).unwrap_or(""),
                            "changedLiterals": summary.changed_literals,
                            "changedTemplateParts": summary.changed_template_parts,
                            "structureUnchanged": true,
                            "protectedConstantsUnchanged": true,
                            "displayContextEnforced": true,
                        })).unwrap_or_default()
                    );
                    Ok(())
                }
                Err(error) => Err(error),
            }
        }
        Commands::BuildDictionary {
            version,
            original_dir,
            rules,
            output_dir,
            fallback_from,
            fallback_original_dir,
            package_url,
            checksums_url,
            package_sha256,
            rules_repo_path,
            rules_source_note,
        } => {
            let resolve = |p: &PathBuf| {
                if p.is_absolute() {
                    p.clone()
                } else {
                    root.join(p)
                }
            };
            let release_base =
                format!("https://github.com/desktop/desktop/releases/download/release-{version}/");
            let pkg_url = package_url
                .clone()
                .unwrap_or_else(|| format!("{release_base}GitHubDesktop-{version}-x64-full.nupkg"));
            let sums_url = checksums_url
                .clone()
                .unwrap_or_else(|| format!("{release_base}GitHub.Desktop-{version}-checksums.txt"));
            dict_build::build_dictionary(&dict_build::BuildOptions {
                version: version.clone(),
                original_dir: resolve(original_dir),
                rules_path: resolve(rules),
                output_dir: resolve(output_dir),
                fallback_from: fallback_from.as_ref().map(resolve),
                fallback_original_dir: fallback_original_dir.as_ref().map(resolve),
                package_url: pkg_url,
                checksums_url: sums_url,
                package_sha256: package_sha256.to_lowercase(),
                rules_repo_path: rules_repo_path
                    .clone()
                    .unwrap_or_else(|| format!("translations/{version}.zh")),
                rules_source_note: rules_source_note.clone().unwrap_or_else(|| {
                    "社区审校 .zh 译文规则，经本项目 AST 显示上下文与助记符门禁筛选生成".to_string()
                }),
                license_translations_src: root.join("LICENSE"),
                license_github_desktop_src: root.join("licenses/github-desktop-LICENSE"),
            })
        }
        Commands::VerifyOfficial {
            version,
            packages_dir,
        } => {
            let cache = packages_dir
                .clone()
                .map(|p| if p.is_absolute() { p } else { root.join(p) })
                .unwrap_or_else(|| root.join(".work/official-packages"));
            dict_build::verify_official_packages(&root, version, &cache)
        }
        Commands::CheckPrivacy => cmd_check_privacy(&root),
        Commands::BuildRelease => cmd_build_release(&root),
        Commands::CheckRelease { exe, require_tag } => {
            cmd_check_release(&root, exe.as_deref(), *require_tag)
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("[错误] {error}");
            ExitCode::FAILURE
        }
    }
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

fn has_vcruntime_dependency(bytes: &[u8]) -> bool {
    contains_bytes(bytes, b"VCRUNTIME140.dll") || contains_bytes(bytes, b"VCRUNTIME140_1.dll")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remap_rules_and_flags_do_not_put_username_on_target_side() {
        let cargo_home = Path::new(r"C:/Users/AliceSmith/.cargo");
        let root = Path::new(r"D:/Work Root/repo");
        let rules = remap_rules_for(Some(cargo_home), root);
        assert!(rules.len() >= 2);
        for (_, to) in &rules {
            assert!(
                !to.contains("AliceSmith") && !to.contains("Work Root"),
                "{to}"
            );
        }
        let encoded = encoded_rustflags_with_remap(None, &rules, true);
        assert!(encoded.contains("--remap-path-prefix="));
        assert!(encoded.contains(r"D:/Work Root/repo=src"));
        let parts: Vec<&str> = encoded.split('\u{1f}').collect();
        assert!(parts.contains(&"-C"));
        assert!(parts.contains(&"target-feature=+crt-static"));
        let without_crt = encoded_rustflags_with_remap(None, &rules, false);
        assert!(!without_crt.contains("crt-static"));
    }

    #[test]
    fn vcruntime_dependency_detection() {
        assert!(has_vcruntime_dependency(
            b"...VCRUNTIME140.dll\x00KERNEL32.dll..."
        ));
        assert!(has_vcruntime_dependency(b"VCRUNTIME140_1.dll"));
        assert!(!has_vcruntime_dependency(b"KERNEL32.dll\x00USER32.dll"));
    }

    #[test]
    fn path_variants_strip_verbatim_prefix_and_provide_slashes() {
        let p = Path::new(r"\\?\D:/Work/repo");
        let variants = path_text_variants(p);
        assert!(variants.iter().any(|v| v == r"D:/Work/repo"));
        assert!(variants.iter().any(|v| v == "D:/Work/repo"));
    }
}

#[test]
fn release_gate_detects_embedded_build_user_path() {
    let variants = path_text_variants(Path::new(r"C:\Users\AliceSmith\.cargo"));
    let mut hay = b"prefix ".to_vec();
    hay.extend_from_slice(variants[0].as_bytes());
    hay.extend_from_slice(b"/registry/src/lib.rs suffix");
    assert!(contains_bytes(&hay, variants[0].as_bytes()));
    assert!(!contains_bytes(&hay, br"C:\Users\OtherUser\.cargo"));
}
