use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub last_install_path: Option<String>,
}

pub fn app_data_dir() -> PathBuf {
    if let Some(local) = env::var_os("LOCALAPPDATA") {
        PathBuf::from(local).join("GitHubDesktopZh")
    } else {
        env::temp_dir().join("GitHubDesktopZh")
    }
}

pub fn settings_path() -> PathBuf {
    if let Some(override_path) = env::var_os("GITHUB_DESKTOP_ZH_SETTINGS") {
        return PathBuf::from(override_path);
    }
    app_data_dir().join("settings.json")
}

pub fn load_settings() -> Settings {
    let path = settings_path();
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save_settings(settings: &Settings) -> Result<(), String> {
    let path = settings_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("无法创建设置目录：{e}"))?;
    }
    let data = serde_json::to_vec_pretty(settings).map_err(|e| e.to_string())?;
    let temp = path.with_extension(format!("json.tmp-{}", std::process::id()));
    fs::write(&temp, data).map_err(|e| format!("无法写入设置：{e}"))?;
    fs::rename(&temp, &path).map_err(|e| {
        let _ = fs::remove_file(&temp);
        format!("无法保存设置：{e}")
    })
}

pub fn log_dir() -> PathBuf {
    if let Some(override_dir) = env::var_os("GITHUB_DESKTOP_ZH_LOG_DIR") {
        return PathBuf::from(override_dir);
    }
    app_data_dir().join("logs")
}

pub fn log_path() -> PathBuf {
    log_dir().join("app.log")
}

const MAX_LOG_BYTES: u64 = 512 * 1024;
const LOG_BACKUPS: usize = 3;

fn rotate_if_needed(path: &Path) {
    let Ok(meta) = fs::metadata(path) else {
        return;
    };
    if meta.len() < MAX_LOG_BYTES {
        return;
    }
    for index in (1..=LOG_BACKUPS).rev() {
        let from = if index == 1 {
            path.to_path_buf()
        } else {
            PathBuf::from(format!("{}.{}", path.to_string_lossy(), index - 1))
        };
        let to = PathBuf::from(format!("{}.{}", path.to_string_lossy(), index));
        let _ = fs::rename(&from, &to);
    }
}

pub fn append_log(line: &str) {
    let path = log_path();
    if let Some(parent) = path.parent() {
        if fs::create_dir_all(parent).is_err() {
            return;
        }
    }
    rotate_if_needed(&path);
    if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(
            file,
            "{} INFO {} {}",
            gdzh_core::operation::now_local_iso(),
            std::thread::current().name().unwrap_or("main"),
            line
        );
    }
}

#[allow(dead_code)]
pub fn ensure_log_dir() -> PathBuf {
    let dir = log_dir();
    let _ = fs::create_dir_all(&dir);
    dir
}

#[allow(dead_code)]
pub fn ensure_app_data_dir() -> PathBuf {
    let dir = app_data_dir();
    let _ = fs::create_dir_all(&dir);
    dir
}
