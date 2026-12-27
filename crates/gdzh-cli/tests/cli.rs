use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("gdzh-cli-{label}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self { path }
    }
    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn exe() -> &'static str {
    env!("CARGO_BIN_EXE_gdzh")
}

fn write(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, text).unwrap();
}

fn fixture(temp: &TempDir) -> (PathBuf, PathBuf) {
    let app = temp.path().join("GitHubDesktop/app-3.6.10/resources/app");
    write(&app.join("main.js"), "\"About GitHub Desktop\"");
    write(&app.join("renderer.js"), "\"Changes\"");
    write(&app.join("package.json"), "{\"version\":\"3.6.10\"}");
    write(&temp.path().join("GitHubDesktop/Update.exe"), "stub");
    let local = temp.path().join("local-dicts");
    write(&local.join("3.6.10/main.js"), "\"关于\"");
    write(&local.join("3.6.10/renderer.js"), "\"更改\"");
    (app, local)
}

#[test]
fn versions_apply_restore_and_update_roundtrip() {
    let temp = TempDir::new("roundtrip");
    let (app, local) = fixture(&temp);
    let app_s = app.to_string_lossy().into_owned();
    let env_common = |cmd: &mut Command| {
        cmd.env("GITHUB_DESKTOP_ZH_LOCAL_DICT", &local)
            .env("LOCALAPPDATA", temp.path().join("localappdata"));
    };

    let out = Command::new(exe())
        .arg("versions")
        .env("GITHUB_DESKTOP_ZH_LOCAL_DICT", &local)
        .output()
        .unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("3.6.10"));
    assert!(stdout.contains("（本地）"));

    let mut cmd = Command::new(exe());
    env_common(&mut cmd);
    let out = cmd
        .args(["apply", "--path", &app_s, "--version", "3.6.10"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(fs::read_to_string(app.join("main.js")).unwrap(), "\"关于\"");
    assert!(app.join("main.js.bak").is_file());
    assert!(app.join(".github-desktop-zh-backup.json").is_file());

    let mut cmd = Command::new(exe());
    env_common(&mut cmd);
    let out = cmd
        .args(["update", "--path", &app_s, "--status"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("已允许"));

    let mut cmd = Command::new(exe());
    env_common(&mut cmd);
    let out = cmd
        .args(["update", "--path", &app_s, "--disable"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(!temp.path().join("GitHubDesktop/Update.exe").exists());
    assert!(temp
        .path()
        .join("GitHubDesktop/Update.exe.disabled")
        .is_file());

    let mut cmd = Command::new(exe());
    env_common(&mut cmd);
    let out = cmd.args(["restore", "--path", &app_s]).output().unwrap();
    assert!(out.status.success());
    assert_eq!(
        fs::read_to_string(app.join("main.js")).unwrap(),
        "\"About GitHub Desktop\""
    );
    assert!(!app.join("main.js.bak").exists());
}

#[test]
fn apply_unknown_version_exits_two() {
    let temp = TempDir::new("mismatch");
    let (app, local) = fixture(&temp);
    let app_s = app.to_string_lossy().into_owned();
    let out = Command::new(exe())
        .env("GITHUB_DESKTOP_ZH_LOCAL_DICT", &local)
        .env("LOCALAPPDATA", temp.path().join("localappdata"))
        .args(["apply", "--path", &app_s, "--version", "9.9.9"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(
        fs::read_to_string(app.join("main.js")).unwrap(),
        "\"About GitHub Desktop\""
    );
    assert!(!app.join("main.js.bak").exists());
}

#[test]
fn copilot_preset_and_show() {
    let temp = TempDir::new("copilot");
    let home = temp.path().join("copilot-home");
    let out = Command::new(exe())
        .env("COPILOT_HOME", &home)
        .args(["copilot", "--preset"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(home.join("copilot-instructions.md").is_file());
    let out = Command::new(exe())
        .env("COPILOT_HOME", &home)
        .args(["copilot", "--show"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("始终使用简体中文生成 git commit message"));
    let out = Command::new(exe())
        .env("COPILOT_HOME", &home)
        .args(["copilot", "--clear"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let after = fs::read_to_string(home.join("copilot-instructions.md")).unwrap_or_default();
    assert!(!after.contains("始终使用简体中文"));
}
