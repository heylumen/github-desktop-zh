use crate::operation::OperationResult;
use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::env;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

pub const TARGETS: [&str; 2] = ["main.js", "renderer.js"];
pub const APP_DIR_NAME: &str = "app";
pub const RESOURCES_DIR_NAME: &str = "resources";
pub const BACKUP_MANIFEST_NAME: &str = ".github-desktop-zh-backup.json";

static APP_PATH_VERSION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)app-(\d+\.\d+\.\d+)").expect("valid regex"));
static VERSION_TEXT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(\d+\.\d+\.\d+)").expect("valid regex"));
static SEMVER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\d+(?:\.\d+){1,3}$").expect("valid regex"));
static VERSION_DIGITS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+").expect("valid regex"));

pub fn pstr(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

pub fn version_key(version: &str) -> (u8, Vec<u64>) {
    let nums: Vec<u64> = VERSION_DIGITS
        .find_iter(version)
        .filter_map(|m| m.as_str().parse().ok())
        .collect();
    if nums.is_empty() {
        (0, Vec::new())
    } else {
        (1, nums)
    }
}

pub fn is_version_name(value: &str) -> bool {
    SEMVER.is_match(value.trim())
}

fn normalize_abs(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

pub fn clean_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Expand quotes, environment variables and `~` without requiring existence.
pub fn expand_path(raw: &str) -> String {
    let mut text = raw
        .trim()
        .trim_matches('"')
        .trim_matches('\'')
        .trim()
        .to_string();
    if text.is_empty() {
        return String::new();
    }
    if text == "~" || text.starts_with("~/") || text.starts_with("~\\") {
        let home = env::var_os("USERPROFILE")
            .or_else(|| env::var_os("HOME"))
            .map(PathBuf::from);
        if let Some(home) = home {
            text = format!("{}{}", pstr(&home), &text[1..]);
        }
    }
    text = expand_windows_env(&text);
    let path = PathBuf::from(&text);
    let abs = normalize_abs(&path);
    pstr(&clean_path(&abs))
}

fn expand_windows_env(input: &str) -> String {
    // %NAME%
    let mut out = String::new();
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '%' {
            if let Some(end) = chars[i + 1..]
                .iter()
                .position(|c| *c == '%')
                .map(|p| p + i + 1)
            {
                let name: String = chars[i + 1..end].iter().collect();
                if !name.is_empty() && !name.contains('\\') && !name.contains('/') {
                    if let Ok(value) = env::var(&name) {
                        out.push_str(&value);
                        i = end + 1;
                        continue;
                    }
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    // $NAME / ${NAME}
    let re = Regex::new(r"\$\{([A-Za-z_][A-Za-z0-9_]*)\}|\$([A-Za-z_][A-Za-z0-9_]*)").unwrap();
    re.replace_all(&out, |caps: &regex::Captures| {
        let name = caps
            .get(1)
            .or_else(|| caps.get(2))
            .map(|m| m.as_str())
            .unwrap_or("");
        env::var(name).unwrap_or_else(|_| caps.get(0).unwrap().as_str().to_string())
    })
    .into_owned()
}

pub fn default_install_base() -> Option<PathBuf> {
    env::var_os("LOCALAPPDATA").map(|local| PathBuf::from(local).join("GitHubDesktop"))
}

pub fn norm_compare(path: &Path) -> String {
    let abs = clean_path(&normalize_abs(path));
    let text = pstr(&abs).replace('/', "\\");
    text.trim_end_matches('\\').to_lowercase()
}

fn looks_like_appdir(path: &Path) -> bool {
    if !path.is_dir() {
        return false;
    }
    let is_app = path
        .file_name()
        .map(|n| n.to_string_lossy().eq_ignore_ascii_case(APP_DIR_NAME))
        .unwrap_or(false);
    let is_resources = path
        .parent()
        .and_then(Path::file_name)
        .map(|n| n.to_string_lossy().eq_ignore_ascii_case(RESOURCES_DIR_NAME))
        .unwrap_or(false);
    is_app && is_resources
}

fn push_unique(candidates: &mut Vec<PathBuf>, seen: &mut HashSet<String>, path: PathBuf) {
    let key = norm_compare(&path);
    if seen.insert(key) {
        candidates.push(path);
    }
}

fn app_dir_version_key(path: &Path) -> (u8, Vec<u64>) {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    APP_PATH_VERSION
        .captures(&name)
        .and_then(|c| c.get(1))
        .map(|m| version_key(m.as_str()))
        .unwrap_or((0, Vec::new()))
}

fn candidate_appdirs(requested: &str) -> Vec<PathBuf> {
    if requested.is_empty() {
        return Vec::new();
    }
    let input = PathBuf::from(requested);
    let mut p = input.clone();
    if p.is_file() {
        p = p.parent().map(Path::to_path_buf).unwrap_or_default();
    }
    let mut raw = Vec::new();
    if looks_like_appdir(&p) {
        raw.push(p.clone());
    }
    let mut cur = Some(p);
    for _ in 0..3 {
        let Some(dir) = cur else { break };
        raw.push(dir.join(RESOURCES_DIR_NAME).join(APP_DIR_NAME));
        raw.push(dir.join(APP_DIR_NAME));
        if let Ok(entries) = fs::read_dir(&dir) {
            // 同一安装根下可能残留多个 app-X.Y.Z：按版本降序，避免读到旧版本。
            let mut version_dirs: Vec<PathBuf> = entries
                .flatten()
                .filter(|entry| {
                    entry
                        .file_name()
                        .to_string_lossy()
                        .to_lowercase()
                        .starts_with("app-")
                })
                .map(|entry| entry.path())
                .collect();
            version_dirs.sort_by(|a, b| {
                app_dir_version_key(b)
                    .cmp(&app_dir_version_key(a))
                    .then_with(|| pstr(b).cmp(&pstr(a)))
            });
            for version_dir in version_dirs {
                raw.push(version_dir.join(RESOURCES_DIR_NAME).join(APP_DIR_NAME));
            }
        }
        cur = dir.parent().map(Path::to_path_buf);
    }
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for path in raw {
        if looks_like_appdir(&path) {
            push_unique(&mut result, &mut seen, clean_path(&normalize_abs(&path)));
        }
    }
    result
}

fn read_package(appdir: &Path) -> (Option<serde_json::Value>, Option<PathBuf>, Option<String>) {
    let package_path = appdir.join("package.json");
    if !package_path.is_file() {
        return (None, None, None);
    }
    let raw = match fs::read_to_string(&package_path) {
        Ok(text) => text,
        Err(error) => {
            return (
                None,
                Some(package_path),
                Some(format!("无法读取 package.json：{error}")),
            )
        }
    };
    let data: serde_json::Value = match serde_json::from_str(&raw) {
        Ok(value) => value,
        Err(error) => {
            return (
                None,
                Some(package_path),
                Some(format!("无法读取 package.json：{error}")),
            )
        }
    };
    let version = data
        .get("version")
        .and_then(|v| v.as_str().or_else(|| v.as_u64().map(|_| "")))
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string);
    let error = version
        .is_none()
        .then(|| "package.json 缺少 version 字段".to_string());
    (Some(data), Some(package_path), error)
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct InstallInfo {
    pub requested: String,
    pub appdir: Option<String>,
    pub resources_dir: Option<String>,
    pub deploy_root: Option<String>,
    pub layout: String,
    pub version: Option<String>,
    pub version_source: Option<String>,
    pub package_version: Option<String>,
    pub path_version: Option<String>,
    pub files: BTreeMap<String, String>,
    pub missing: Vec<String>,
    pub update_exe: Option<String>,
    pub portable: bool,
    pub asar_path: Option<String>,
    pub package_json: Option<String>,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

impl InstallInfo {
    pub fn available(&self) -> bool {
        self.layout == "unpacked"
    }

    pub fn invalid(requested: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            requested: requested.into(),
            layout: "invalid".to_string(),
            errors: vec![error.into()],
            ..Default::default()
        }
    }
}

fn is_portable(deploy_root: Option<&Path>) -> bool {
    let Some(root) = deploy_root else {
        return false;
    };
    let Some(base) = default_install_base() else {
        return true;
    };
    norm_compare(root) != norm_compare(&base)
}

fn find_asar_layout(requested: &str) -> Option<InstallInfo> {
    let mut probe = PathBuf::from(requested);
    if probe.is_file() {
        probe = probe.parent()?.to_path_buf();
    }
    for _ in 0..3 {
        let mut candidates: Vec<PathBuf> = Vec::new();
        let direct = probe.join(RESOURCES_DIR_NAME).join("app.asar");
        if direct.is_file() {
            candidates.push(direct);
        }
        if let Ok(entries) = fs::read_dir(&probe) {
            let mut children: Vec<PathBuf> = entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| {
                    path.is_dir()
                        && path
                            .file_name()
                            .map(|n| n.to_string_lossy().to_lowercase().starts_with("app-"))
                            .unwrap_or(false)
                })
                .collect();
            children.sort_by(|a, b| {
                app_dir_version_key(b)
                    .cmp(&app_dir_version_key(a))
                    .then_with(|| pstr(b).cmp(&pstr(a)))
            });
            for child in children {
                let asar = child.join(RESOURCES_DIR_NAME).join("app.asar");
                if asar.is_file() {
                    candidates.push(asar);
                }
            }
        }
        if let Some(asar) = candidates.into_iter().next() {
            let resources_dir = asar.parent()?.to_path_buf();
            let parent = resources_dir.parent()?.to_path_buf();
            let is_version_dir = parent
                .file_name()
                .map(|n| n.to_string_lossy().to_lowercase().starts_with("app-"))
                .unwrap_or(false);
            let deploy_root = if is_version_dir {
                parent.parent().unwrap_or(&parent).to_path_buf()
            } else {
                parent
            };
            return Some(InstallInfo {
                requested: requested.to_string(),
                resources_dir: Some(pstr(&resources_dir)),
                deploy_root: Some(pstr(&deploy_root)),
                layout: "asar".to_string(),
                asar_path: Some(pstr(&asar)),
                portable: is_portable(Some(&deploy_root)),
                errors: vec![
                    "该 GitHub Desktop 以 app.asar 单包发布，当前版本不支持直接改写。".to_string(),
                ],
                ..Default::default()
            });
        }
        let Some(parent) = probe.parent().map(Path::to_path_buf) else {
            break;
        };
        if parent == probe {
            break;
        }
        probe = parent;
    }
    None
}

pub fn inspect_install(path: &str) -> InstallInfo {
    let requested = expand_path(path);
    if requested.is_empty() {
        return InstallInfo::invalid("", "未指定安装路径。");
    }
    let candidates = candidate_appdirs(&requested);
    if candidates.is_empty() {
        if let Some(info) = find_asar_layout(&requested) {
            return info;
        }
        return InstallInfo::invalid(requested, "未找到 GitHub Desktop 的 resources/app 目录。");
    }
    let appdir = candidates[0].clone();
    let resources_dir = appdir.parent().unwrap_or(Path::new("")).to_path_buf();
    let deploy_root = resources_dir
        .parent()
        .and_then(Path::parent)
        .unwrap_or(Path::new(""))
        .to_path_buf();
    let (package, package_path, package_error) = read_package(&appdir);
    let package_version = package.as_ref().and_then(|data| {
        let raw = data
            .get("version")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        if raw.is_empty() {
            None
        } else if let Some(m) = VERSION_TEXT.captures(&raw) {
            m.get(1).map(|m| m.as_str().to_string())
        } else {
            Some(raw)
        }
    });
    let appdir_text = pstr(&appdir);
    let path_version = APP_PATH_VERSION
        .captures(&requested)
        .or_else(|| APP_PATH_VERSION.captures(&appdir_text))
        .and_then(|c| c.get(1).map(|m| m.as_str().to_string()));

    let mut files = BTreeMap::new();
    let mut missing = Vec::new();
    for target in TARGETS {
        let p = appdir.join(target);
        if p.is_file() {
            files.insert(target.to_string(), pstr(&p));
        } else {
            missing.push(target.to_string());
        }
    }
    let asar_path = resources_dir.join("app.asar");
    let has_asar = asar_path.is_file();
    let layout = if missing.is_empty() {
        "unpacked"
    } else if has_asar {
        "asar"
    } else {
        "incomplete"
    };
    let version = package_version.clone().or_else(|| path_version.clone());
    let version_source = if package_version.is_some() {
        Some("package.json".to_string())
    } else if path_version.is_some() {
        Some("路径".to_string())
    } else {
        None
    };
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    if let Some(error) = package_error {
        warnings.push(error);
    }
    if layout == "asar" {
        errors.push("该安装以 app.asar 单包发布，当前版本不支持直接改写。".to_string());
    } else if layout == "incomplete" {
        errors.push(format!("安装目录缺少：{}", missing.join("、")));
    }
    if let (Some(pkg), Some(path_ver)) = (&package_version, &path_version) {
        if pkg != path_ver {
            warnings.push(format!(
                "package.json 版本 {pkg} 与路径版本 {path_ver} 不一致，以 package.json 为准。"
            ));
        }
    }
    let canonical_update = deploy_root.join("Update.exe");
    let disabled_update = PathBuf::from(format!("{}.disabled", pstr(&canonical_update)));
    let update_exe = if canonical_update.is_file() || disabled_update.is_file() {
        Some(pstr(&canonical_update))
    } else {
        None
    };
    InstallInfo {
        requested,
        appdir: Some(pstr(&appdir)),
        resources_dir: Some(pstr(&resources_dir)),
        deploy_root: Some(pstr(&deploy_root)),
        layout: layout.to_string(),
        version,
        version_source,
        package_version,
        path_version,
        files,
        missing,
        update_exe,
        portable: is_portable(Some(&deploy_root)),
        asar_path: has_asar.then(|| pstr(&asar_path)),
        package_json: package_path.map(|p| pstr(&p)),
        errors,
        warnings,
    }
}

fn default_install_dirs() -> Vec<PathBuf> {
    let Some(base) = default_install_base() else {
        return Vec::new();
    };
    if !base.is_dir() {
        return Vec::new();
    }
    let mut dirs = Vec::new();
    if let Ok(entries) = fs::read_dir(&base) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name.to_string_lossy().to_lowercase().starts_with("app-") {
                let candidate = entry.path().join(RESOURCES_DIR_NAME).join(APP_DIR_NAME);
                if candidate.is_dir() {
                    dirs.push(candidate);
                }
            }
        }
    }
    dirs
}

pub fn find_installs(extra: &[String], include_invalid: bool) -> Vec<InstallInfo> {
    let mut requested: Vec<String> = default_install_dirs()
        .into_iter()
        .map(|p| pstr(&p))
        .collect();
    requested.extend(extra.iter().filter(|p| !p.is_empty()).cloned());
    let mut seen = HashSet::new();
    let mut installs = Vec::new();
    for path in requested {
        let info = inspect_install(&path);
        let key = norm_compare(Path::new(
            info.appdir.as_deref().unwrap_or(info.requested.as_str()),
        ));
        if !seen.insert(key) {
            continue;
        }
        if info.layout != "invalid" || include_invalid {
            installs.push(info);
        }
    }
    installs.sort_by(|a, b| {
        let key_a = (
            u8::from(a.available()),
            version_key(a.version.as_deref().unwrap_or("")),
            a.appdir.clone().unwrap_or_default(),
        );
        let key_b = (
            u8::from(b.available()),
            version_key(b.version.as_deref().unwrap_or("")),
            b.appdir.clone().unwrap_or_default(),
        );
        key_b.cmp(&key_a)
    });
    installs
}

pub fn autodetect_appdir(extra: &[String]) -> Option<String> {
    find_installs(extra, false)
        .into_iter()
        .find(|i| i.available() && i.appdir.is_some())
        .and_then(|i| i.appdir)
}

pub fn detect_version(path: &str) -> Option<String> {
    inspect_install(path).version
}

pub fn sha256_bytes(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    let digest = hasher.finalize();
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 1 << 20];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

pub fn write_temp_in(
    directory: &Path,
    prefix: &str,
    data: &[u8],
    permissions: Option<&fs::Permissions>,
) -> std::io::Result<PathBuf> {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut attempt = 0u32;
    let path = loop {
        let candidate = directory.join(format!(
            "{prefix}{}-{}-{attempt}.tmp",
            std::process::id(),
            timestamp
        ));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(mut file) => {
                let result = (|| -> std::io::Result<()> {
                    file.write_all(data)?;
                    file.flush()?;
                    file.sync_all()?;
                    if let Some(perms) = permissions {
                        fs::set_permissions(&candidate, perms.clone())?;
                    }
                    Ok(())
                })();
                if let Err(error) = result {
                    let _ = fs::remove_file(&candidate);
                    return Err(error);
                }
                break candidate;
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                attempt += 1;
                if attempt > 1000 {
                    return Err(error);
                }
            }
            Err(error) => return Err(error),
        }
    };
    Ok(path)
}

pub fn atomic_write_path(
    dst: &Path,
    data: &[u8],
    permissions: Option<&fs::Permissions>,
) -> std::io::Result<()> {
    let directory = dst.parent().unwrap_or_else(|| Path::new("."));
    let name = dst
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    let temp = write_temp_in(directory, &format!(".{name}.tmp-"), data, permissions)?;
    if let Err(error) = fs::rename(&temp, dst) {
        let _ = fs::remove_file(&temp);
        return Err(error);
    }
    Ok(())
}

/// Build the same operation-result shape used by the Python core.
pub fn unsupported_install(info: &InstallInfo) -> OperationResult {
    let mut result = OperationResult::fail("unsupported_install", "")
        .detail("✗ [错误] 该目录不是可改写的 GitHub Desktop 安装。");
    for error in &info.errors {
        result.details.push(format!("  · {error}"));
    }
    if info.layout == "asar" {
        result
            .details
            .push("  · 便携版若以 app.asar 打包，请改用解包版或官方安装包后再汉化。".to_string());
    }
    result.data = serde_json::json!({ "install": info });
    result
}
