use crate::operation::{now_local_iso, now_stamp, OperationResult};
use crate::paths::{
    atomic_write_path, expand_path, is_version_name, pstr, sha256_bytes, version_key, TARGETS,
};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

pub const DICTIONARY_MANIFEST: &str = "manifest.json";
pub const LOCAL_IMPORT_RECORD: &str = "local-import.json";

#[derive(Debug, Clone, Copy)]
pub struct EmbeddedDictionary {
    pub version: &'static str,
    pub target: &'static str,
    /// zlib 压缩后的字典字节（构建期由 `build.rs` 生成，显著缩小 EXE 体积）
    pub compressed: &'static [u8],
    /// 解压后的原始字节数；解压后必须精确匹配
    pub raw_size: usize,
}

include!(concat!(env!("OUT_DIR"), "/embedded_dictionaries.rs"));

static PROVENANCE_VERSION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(\d+\.\d+\.\d+)").expect("valid regex"));

fn dev_repo_root() -> Option<PathBuf> {
    if cfg!(debug_assertions) {
        Some(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join(".."),
        )
    } else {
        None
    }
}

fn resource_override() -> Option<PathBuf> {
    env::var_os("GDZH_RESOURCE_DIR").map(PathBuf::from)
}

pub fn local_dict_dir() -> PathBuf {
    if let Some(override_dir) = env::var_os("GITHUB_DESKTOP_ZH_LOCAL_DICT") {
        let raw = override_dir.to_string_lossy();
        let expanded = expand_path(&raw);
        if !expanded.is_empty() {
            return PathBuf::from(expanded);
        }
    }
    if cfg!(debug_assertions) {
        if let Some(root) = dev_repo_root() {
            return root.join("local-dictionaries");
        }
    }
    env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("dictionaries")
}

fn embedded_entry(version: &str, target: &str) -> Option<&'static EmbeddedDictionary> {
    EMBEDDED_DICTIONARIES
        .iter()
        .find(|d| d.version == version && d.target == target)
}

/// 解压内嵌字典并校验长度；任何解压失败或长度不符都返回 `None`（由上层显式报错）。
fn embedded_bytes(version: &str, target: &str) -> Option<Vec<u8>> {
    let entry = embedded_entry(version, target)?;
    let limit = entry.raw_size.saturating_add(64 * 1024);
    let decoded =
        miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(entry.compressed, limit).ok()?;
    if decoded.len() != entry.raw_size {
        return None;
    }
    Some(decoded)
}

fn builtin_disk_root() -> Option<PathBuf> {
    if let Some(root) = resource_override() {
        return Some(root);
    }
    dev_repo_root().map(|root| root.join("dictionaries"))
}

fn embedded_versions() -> BTreeSet<String> {
    EMBEDDED_DICTIONARIES
        .iter()
        .map(|d| d.version.to_string())
        .collect()
}

fn disk_builtin_versions() -> Vec<String> {
    let Some(root) = builtin_disk_root() else {
        return Vec::new();
    };
    if !root.is_dir() {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut result = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && TARGETS.iter().all(|t| path.join(t).is_file()) {
            if let Some(name) = entry.file_name().to_str() {
                result.push(name.to_string());
            }
        }
    }
    result.sort_by_key(|v| std::cmp::Reverse(version_key(v)));
    result
}

fn builtin_versions() -> Vec<String> {
    // In development, expose every dictionary in the repository directory.
    // In release builds only the embedded newest versions exist.
    if cfg!(debug_assertions) || resource_override().is_some() {
        return disk_builtin_versions();
    }
    let mut versions: Vec<String> = embedded_versions().into_iter().collect();
    versions.sort_by_key(|v| std::cmp::Reverse(version_key(v)));
    versions
}

fn read_builtin_file(version: &str, target: &str) -> Option<Vec<u8>> {
    if let Some(root) = builtin_disk_root() {
        let path = root.join(version).join(target);
        if path.is_file() {
            if let Ok(bytes) = fs::read(&path) {
                return Some(bytes);
            }
        }
    }
    embedded_bytes(version, target)
}

pub fn list_versions() -> Vec<String> {
    let mut set = BTreeSet::new();
    for v in builtin_versions() {
        set.insert(v);
    }
    if let Ok(entries) = fs::read_dir(local_dict_dir()) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() && TARGETS.iter().all(|t| path.join(t).is_file()) {
                if let Some(name) = entry.file_name().to_str() {
                    set.insert(name.to_string());
                }
            }
        }
    }
    let mut list: Vec<String> = set.into_iter().collect();
    list.sort_by_key(|v| std::cmp::Reverse(version_key(v)));
    list
}

pub fn list_version_sources() -> Vec<(String, String)> {
    let mut map = BTreeMap::new();
    for version in builtin_versions() {
        map.insert(version, "内置".to_string());
    }
    if let Ok(entries) = fs::read_dir(local_dict_dir()) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() && TARGETS.iter().all(|t| path.join(t).is_file()) {
                if let Some(name) = entry.file_name().to_str() {
                    map.insert(name.to_string(), "本地".to_string());
                }
            }
        }
    }
    let mut list: Vec<(String, String)> = map.into_iter().collect();
    list.sort_by_key(|(v, _)| std::cmp::Reverse(version_key(v)));
    list
}

#[derive(Debug, Clone)]
pub struct DictionarySourceInfo {
    pub source: String,
    pub path: String,
    pub embedded: bool,
}

pub fn dictionary_source(version: &str) -> Option<DictionarySourceInfo> {
    let local = local_dict_dir().join(version);
    if TARGETS.iter().all(|t| local.join(t).is_file()) {
        return Some(DictionarySourceInfo {
            source: "本地".to_string(),
            path: pstr(&local),
            embedded: false,
        });
    }
    let has_disk = builtin_disk_root()
        .map(|root| TARGETS.iter().all(|t| root.join(version).join(t).is_file()))
        .unwrap_or(false);
    let has_embedded = TARGETS.iter().all(|t| embedded_entry(version, t).is_some());
    if has_disk {
        let root = builtin_disk_root().unwrap_or_default();
        return Some(DictionarySourceInfo {
            source: "内置".to_string(),
            path: pstr(&root.join(version)),
            embedded: false,
        });
    }
    if has_embedded {
        return Some(DictionarySourceInfo {
            source: "内置".to_string(),
            path: format!("embedded://dictionaries/{version}"),
            embedded: true,
        });
    }
    None
}

pub fn read_dictionary_file(
    info: &DictionarySourceInfo,
    version: &str,
    target: &str,
) -> Option<Vec<u8>> {
    if info.embedded {
        embedded_bytes(version, target)
    } else {
        fs::read(Path::new(&info.path).join(target)).ok()
    }
}

fn manifest_embedded_text() -> String {
    if let Some(root) = resource_override() {
        let path = root.join(DICTIONARY_MANIFEST);
        if let Ok(text) = fs::read_to_string(&path) {
            return text;
        }
    }
    if let Some(root) = dev_repo_root() {
        let path = root.join("dictionaries").join(DICTIONARY_MANIFEST);
        if let Ok(text) = fs::read_to_string(&path) {
            return text;
        }
    }
    EMBEDDED_MANIFEST.to_string()
}

pub fn load_dictionary_manifest() -> (Option<Value>, String) {
    let path = builtin_disk_root()
        .map(|root| pstr(&root.join(DICTIONARY_MANIFEST)))
        .unwrap_or_else(|| format!("embedded://dictionaries/{DICTIONARY_MANIFEST}"));
    let text = manifest_embedded_text();
    match serde_json::from_str::<Value>(&text) {
        Ok(value) => (Some(value), path),
        Err(error) => (Some(json!({ "__error__": error.to_string() })), path),
    }
}

fn verify_builtin_version(manifest: &Value, version: &str) -> bool {
    let entry = manifest
        .get("versions")
        .and_then(|v| v.get(version))
        .and_then(Value::as_object);
    for target in TARGETS {
        let bytes = match read_builtin_file(version, target) {
            Some(bytes) => bytes,
            None => return false,
        };
        let expected = entry
            .and_then(|e| e.get("files"))
            .and_then(|f| f.get(target))
            .and_then(|f| f.get("sha256"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_lowercase();
        if expected.is_empty() || expected != sha256_bytes(&bytes) {
            return false;
        }
    }
    true
}

pub fn validate_dictionaries() -> OperationResult {
    let (manifest, manifest_path) = load_dictionary_manifest();
    let Some(manifest) = manifest else {
        return OperationResult::fail(
            "manifest_missing",
            format!("✗ [错误] 缺少字典清单：{manifest_path}"),
        );
    };
    if let Some(error) = manifest.get("__error__").and_then(Value::as_str) {
        return OperationResult::fail(
            "manifest_invalid",
            format!("✗ [错误] 字典清单无法解析：{error}"),
        );
    }
    let builtin = builtin_versions();
    let mut details = vec![format!("字典清单：{manifest_path}")];
    let mut failures = Vec::new();
    for version in &builtin {
        if verify_builtin_version(&manifest, version) {
            details.push(format!("  ✓ {version} · 内置散列一致"));
        } else {
            failures.push(version.clone());
            details.push(format!("  ✗ {version} · 内置散列不一致或清单缺失"));
        }
    }
    let mut local = Vec::new();
    if let Ok(entries) = fs::read_dir(local_dict_dir()) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() && TARGETS.iter().all(|t| path.join(t).is_file()) {
                if let Some(name) = entry.file_name().to_str() {
                    local.push(name.to_string());
                }
            }
        }
    }
    local.sort_by_key(|v| std::cmp::Reverse(version_key(v)));
    for version in &local {
        details.push(format!(
            "  ⚠ {version} · 本地字典（由你导入，需自行确认来源）"
        ));
    }
    let ok = failures.is_empty();
    if ok {
        let mut line = format!("结论：内置 {} 个版本散列校验通过", builtin.len());
        if !local.is_empty() {
            line.push_str(&format!("；本地 {} 个版本未验证", local.len()));
        }
        details.push(line);
    } else {
        details.push(format!(
            "结论：{} 个内置版本校验失败：{}",
            failures.len(),
            failures.join(", ")
        ));
    }
    let mut result = if ok {
        OperationResult::ok("dictionary_ok", "")
    } else {
        OperationResult::fail("dictionary_mismatch", "")
    };
    result.details = details;
    result.data = json!({
        "builtin": builtin,
        "local": local,
        "failures": failures,
    });
    result
}

pub fn dictionary_snapshot(version: &str) -> Option<Value> {
    let info = dictionary_source(version)?;
    let mut files = serde_json::Map::new();
    for target in TARGETS {
        let bytes = read_dictionary_file(&info, version, target)?;
        files.insert(
            target.to_string(),
            json!({
                "path": if info.embedded { format!("embedded://dictionaries/{version}/{target}") } else { pstr(&Path::new(&info.path).join(target)) },
                "size": bytes.len(),
                "sha256": sha256_bytes(&bytes),
            }),
        );
    }
    Some(json!({
        "version": version,
        "source": info.source,
        "path": info.path,
        "files": files,
    }))
}

fn resolve_dictionary_source(source: &str) -> Result<PathBuf, String> {
    let expanded = expand_path(source);
    let path = PathBuf::from(&expanded);
    if !path.is_dir() {
        return Err("请选择包含 main.js 与 renderer.js 的文件夹。".to_string());
    }
    let has_targets = |dir: &Path| TARGETS.iter().all(|t| dir.join(t).is_file());
    let mut candidates = Vec::new();
    if has_targets(&path) {
        candidates.push(path.clone());
    }
    let windows = path.join("Windows");
    if has_targets(&windows) {
        candidates.push(windows);
    }
    let entries = fs::read_dir(&path).map_err(|e| format!("无法读取所选文件夹：{e}"))?;
    let mut children: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    children.sort();
    for child in children {
        if child.is_dir() && has_targets(&child) {
            candidates.push(child);
        }
    }
    let mut seen = BTreeSet::new();
    let mut unique = Vec::new();
    for candidate in candidates {
        let key = crate::paths::norm_compare(&candidate);
        if seen.insert(key) {
            unique.push(candidate);
        }
    }
    if unique.is_empty() {
        return Err("所选文件夹中没有成对的 main.js 与 renderer.js。".to_string());
    }
    if unique.len() > 1 {
        return Err("所选文件夹包含多个候选汉化目录，请直接选择其中一个版本文件夹。".to_string());
    }
    Ok(unique.remove(0))
}

fn infer_dictionary_version(source: &Path, explicit: Option<&str>) -> Result<String, String> {
    if let Some(raw) = explicit.map(str::trim).filter(|v| !v.is_empty()) {
        if is_version_name(raw) {
            return Ok(raw.to_string());
        }
        return Err("版本号格式应为 3.6.10 这样的 X.Y.Z。".to_string());
    }
    let provenance = source.join("provenance.json");
    if provenance.is_file() {
        if let Ok(text) = fs::read_to_string(&provenance) {
            if let Ok(value) = serde_json::from_str::<Value>(&text) {
                let candidate = value
                    .get("version")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                if is_version_name(candidate) {
                    return Ok(candidate.to_string());
                }
            }
        }
    }
    // 目录名明确带版本号（例如 3.7.2 文件夹，或其 Windows 子目录）时优先采信目录名；
    // 若与文件内容实际版本不符，由导入流程的清单校验拒绝。
    let mut candidates = vec![source.to_path_buf()];
    if let Some(parent) = source.parent() {
        candidates.push(parent.to_path_buf());
    }
    for candidate in candidates {
        let name = candidate
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if is_version_name(&name) {
            return Ok(name);
        }
        if let Some(caps) = PROVENANCE_VERSION.captures(&name) {
            if let Some(m) = caps.get(1) {
                return Ok(m.as_str().to_string());
            }
        }
    }
    // 用户从仓库逐个下载 main.js / renderer.js（例如直接落在「下载」文件夹）时，
    // 目录名与 provenance 都无法识别版本：用内置清单（全部版本）的 SHA-256 精确识别。
    if let Some(version) = detect_version_from_manifest(source) {
        return Ok(version);
    }
    Err("无法从文件夹名或内置清单推断版本号；请把文件夹重命名为版本号（例如 4.0.0）后再导入，或用命令行 --version 指定版本。".to_string())
}

/// 按内置清单（全部 28 个版本）比对 `main.js` + `renderer.js` 的 SHA-256，
/// 同时用于版本识别与完整性校验；任一目标不匹配则返回 `None`。
fn detect_version_from_manifest(source: &Path) -> Option<String> {
    let (manifest, _) = load_dictionary_manifest();
    let versions = manifest?.get("versions")?.as_object()?.clone();
    let mut hashes: BTreeMap<&str, String> = BTreeMap::new();
    for target in TARGETS {
        let bytes = fs::read(source.join(target)).ok()?;
        hashes.insert(target, sha256_bytes(&bytes));
    }
    for (version, entry) in &versions {
        let Some(files) = entry.get("files").and_then(Value::as_object) else {
            continue;
        };
        let matched = TARGETS.iter().all(|target| {
            files
                .get(*target)
                .and_then(|item| item.get("sha256"))
                .and_then(Value::as_str)
                .map(|expected| {
                    hashes
                        .get(target)
                        .map(|actual| actual.eq_ignore_ascii_case(expected))
                        .unwrap_or(false)
                })
                .unwrap_or(false)
        });
        if matched {
            return Some(version.clone());
        }
    }
    None
}

fn looks_like_javascript(path: &Path) -> bool {
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    use std::io::Read;
    let mut head = [0u8; 512];
    let Ok(read) = file.read(&mut head) else {
        return false;
    };
    let slice = &head[..read];
    if slice.is_empty() || slice.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'<') {
        return false;
    }
    std::str::from_utf8(slice).is_ok()
}

pub fn infer_dictionary_version_public(
    source: &str,
    version: Option<&str>,
) -> (Option<String>, String) {
    let resolved = match resolve_dictionary_source(source) {
        Ok(path) => path,
        Err(error) => return (None, error),
    };
    match infer_dictionary_version(&resolved, version) {
        Ok(v) => (Some(v), String::new()),
        Err(error) => (None, error),
    }
}

fn create_unique_dir(parent: &Path, prefix: &str) -> std::io::Result<PathBuf> {
    for attempt in 0..1000u32 {
        let candidate = parent.join(format!(
            "{prefix}{}-{}-{attempt}",
            now_stamp(),
            std::process::id()
        ));
        match fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "unable to allocate unique directory",
    ))
}

pub fn import_local_dictionary(source: &str, version: Option<&str>) -> OperationResult {
    let resolved = match resolve_dictionary_source(source) {
        Ok(path) => path,
        Err(error) => {
            return OperationResult::fail("source_invalid", format!("✗ [错误] {error}"));
        }
    };
    let inferred = match infer_dictionary_version(&resolved, version) {
        Ok(v) => v,
        Err(error) => return OperationResult::fail("version_unknown", format!("✗ [错误] {error}")),
    };
    let target_root = local_dict_dir();
    let target = target_root.join(&inferred);
    if crate::paths::norm_compare(&resolved) == crate::paths::norm_compare(&target) {
        return OperationResult::ok("dictionary_unchanged", "· 所选目录已是本地字典目录")
            .detail(format!("目录：{}", pstr(&target)));
    }
    let manifest_version = detect_version_from_manifest(&resolved);
    if let Some(detected) = &manifest_version {
        if detected != &inferred {
            let details = vec![
                format!("导入来源：{}", pstr(&resolved)),
                format!("目标版本：{inferred}"),
                format!(
                    "✗ [错误] 文件内容与内置清单的 {detected} 版本散列一致，与目标版本 {inferred} 不一致，已拒绝导入。"
                ),
            ];
            let mut result = OperationResult::fail("version_conflict", "");
            result.details = details;
            return result;
        }
    }
    let manifest_verified = manifest_version.is_some();
    let mut details = vec![
        format!("导入来源：{}", pstr(&resolved)),
        format!("目标版本：{inferred}"),
    ];
    if manifest_verified {
        details.push(format!("  ✓ 文件与内置清单散列一致（版本 {inferred}）"));
    }
    let mut warnings = Vec::new();
    if !manifest_verified {
        warnings.push(
            "该字典与内置清单散列不一致，本工具无法确认来源；使用前请确认文件可信".to_string(),
        );
    }
    for name in TARGETS {
        if !looks_like_javascript(&resolved.join(name)) {
            warnings.push(format!(
                "{name} 看起来不是有效的 UTF-8 JavaScript 文件，已标记为未验证"
            ));
        }
    }
    if let Err(error) = fs::create_dir_all(&target_root) {
        return OperationResult::fail(
            "dictionary_import_failed",
            format!("✗ [错误] 无法创建本地字典目录：{error}"),
        );
    }
    let staging = match create_unique_dir(&target_root, ".import-") {
        Ok(path) => path,
        Err(error) => {
            return OperationResult::fail(
                "dictionary_import_failed",
                format!("✗ [错误] 导入失败：{error}"),
            );
        }
    };
    let result = (|| -> Result<(Value, Vec<(PathBuf, PathBuf)>), String> {
        let mut hashes = serde_json::Map::new();
        for name in TARGETS {
            let src = resolved.join(name);
            let dst = staging.join(name);
            fs::copy(&src, &dst).map_err(|e| format!("复制 {name} 失败：{e}"))?;
            let bytes = fs::read(&dst).map_err(|e| format!("读取 {name} 失败：{e}"))?;
            hashes.insert(
                name.to_string(),
                json!({"sha256": sha256_bytes(&bytes), "size": bytes.len()}),
            );
        }
        let record = json!({
            "schema": 1,
            "version": inferred,
            "imported_at": now_local_iso(),
            "source": pstr(&resolved),
            "files": hashes,
            "verified": warnings.is_empty(),
        });
        fs::write(
            staging.join(LOCAL_IMPORT_RECORD),
            serde_json::to_vec_pretty(&record).map_err(|e| e.to_string())?,
        )
        .map_err(|e| format!("写入导入记录失败：{e}"))?;
        let mut backups = Vec::new();
        if target.exists() {
            let backup = target_root.join(format!("{}.bak-{}", inferred, now_stamp()));
            let mut backup = backup;
            let mut suffix = 1;
            while backup.exists() {
                backup = target_root.join(format!("{}.bak-{}-{}", inferred, now_stamp(), suffix));
                suffix += 1;
            }
            fs::rename(&target, &backup).map_err(|e| format!("备份旧本地字典失败：{e}"))?;
            backups.push((target.clone(), backup));
        }
        if let Err(error) = fs::rename(&staging, &target) {
            for (original, backup) in backups.iter().rev() {
                let _ = fs::rename(backup, original);
            }
            return Err(format!("写入本地字典失败：{error}"));
        }
        Ok((Value::Object(hashes), backups))
    })();
    match result {
        Ok((hashes, backups)) => {
            for (_, backup) in backups {
                details.push(format!("  ✓ 已备份旧本地字典 -> {}", pstr(&backup)));
            }
            details.push(format!("  ✓ 已导入到 {}", pstr(&target)));
            if let (Some(main), Some(renderer)) = (
                hashes
                    .get("main.js")
                    .and_then(|v| v.get("size"))
                    .and_then(Value::as_u64),
                hashes
                    .get("renderer.js")
                    .and_then(|v| v.get("size"))
                    .and_then(Value::as_u64),
            ) {
                details.push(format!(
                    "  · main.js {main} 字节 · renderer.js {renderer} 字节"
                ));
            }
            if !warnings.is_empty() {
                details.push(
                    "  ⚠ 该字典由你导入，本工具无法确认来源；使用前请确认文件可信".to_string(),
                );
            }
            details.push(format!(
                "=== 导入完成（版本 {inferred}），已在版本列表中生效 ==="
            ));
            let mut res = OperationResult::ok("dictionary_imported", "");
            res.details = details;
            res.warnings = warnings.clone();
            res.data = json!({
                "version": inferred,
                "target": pstr(&target),
                "hashes": hashes,
                "verified": warnings.is_empty(),
                "matches_manifest": manifest_verified,
            });
            res
        }
        Err(error) => {
            let _ = fs::remove_dir_all(&staging);
            details.push(format!("✗ [错误] {error}"));
            let mut res = OperationResult::fail("dictionary_import_failed", "");
            res.details = details;
            res
        }
    }
}

/// Read a file in the dictionary directory; mostly used by tooling/tests.
pub fn dictionary_file_path(version: &str, target: &str) -> Option<PathBuf> {
    let info = dictionary_source(version)?;
    if info.embedded {
        None
    } else {
        Some(Path::new(&info.path).join(target))
    }
}

pub fn atomic_write_text(path: &Path, text: &str) -> std::io::Result<()> {
    atomic_write_path(path, text.as_bytes(), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_dictionaries_decompress_to_manifest_hashes() {
        let manifest: Value = serde_json::from_str(EMBEDDED_MANIFEST).expect("manifest json");
        let versions = manifest
            .get("versions")
            .and_then(Value::as_object)
            .expect("versions object");
        let latest = versions
            .keys()
            .max_by_key(|v| version_key(v))
            .expect("at least one dictionary version");
        assert_eq!(
            EMBEDDED_DICTIONARIES.len(),
            2,
            "只内嵌最新 1 版 × 2 个目标文件"
        );
        for entry in EMBEDDED_DICTIONARIES {
            assert_eq!(
                entry.version, latest,
                "内嵌版本必须是最新一版 {latest}，实际 {}",
                entry.version
            );
            assert!(
                entry.compressed.len() < entry.raw_size,
                "{}/{} 压缩后应更小",
                entry.version,
                entry.target
            );
            let decoded = embedded_bytes(entry.version, entry.target)
                .unwrap_or_else(|| panic!("解压失败：{}/{}", entry.version, entry.target));
            assert_eq!(decoded.len(), entry.raw_size);
            let expected = versions
                .get(entry.version)
                .and_then(|v| v.get("files"))
                .and_then(|f| f.get(entry.target))
                .and_then(|f| f.get("sha256"))
                .and_then(Value::as_str)
                .expect("manifest sha256");
            assert_eq!(sha256_bytes(&decoded), expected, "{}", entry.version);
        }
    }

    #[test]
    fn embedded_lookup_returns_none_for_unknown_version() {
        assert!(embedded_bytes("9.9.9", "main.js").is_none());
        assert!(embedded_entry("4.0.1", "not-a-target.js").is_none());
    }
}
