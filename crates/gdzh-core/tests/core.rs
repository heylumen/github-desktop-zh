use gdzh_core::copilot::{
    load_global_commit_instructions, save_global_commit_instructions, CopilotError, END_MARKER,
    START_MARKER,
};
use gdzh_core::dictionary::{
    dictionary_snapshot, import_local_dictionary, list_versions, validate_dictionaries,
};
use gdzh_core::paths::{inspect_install, version_key};
use gdzh_core::{apply_version, restore, set_auto_update_disabled, update_state, OperationResult};
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

fn env_lock() -> MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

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
            env::temp_dir().join(format!("gdzh-test-{label}-{}-{nanos}", std::process::id()));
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

struct EnvGuard {
    _lock: MutexGuard<'static, ()>,
    saved: Vec<(String, Option<OsString>)>,
}

impl EnvGuard {
    fn new() -> Self {
        Self {
            _lock: env_lock(),
            saved: Vec::new(),
        }
    }

    fn set(&mut self, key: &str, value: impl AsRef<std::ffi::OsStr>) {
        if !self.saved.iter().any(|(k, _)| k == key) {
            self.saved.push((key.to_string(), env::var_os(key)));
        }
        env::set_var(key, value);
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        for (key, value) in self.saved.drain(..).rev() {
            match value {
                Some(v) => env::set_var(&key, v),
                None => env::remove_var(&key),
            }
        }
    }
}

fn write(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, text).unwrap();
}

fn make_install(root: &Path, version: &str, with_update: bool) -> PathBuf {
    let app = root
        .join("GitHubDesktop")
        .join(format!("app-{version}"))
        .join("resources")
        .join("app");
    write(&app.join("main.js"), "\"About GitHub Desktop\"");
    write(&app.join("renderer.js"), "\"Changes\"");
    write(
        &app.join("package.json"),
        &format!("{{\"version\":\"{version}\"}}"),
    );
    if with_update {
        write(
            &root.join("GitHubDesktop").join("Update.exe"),
            "stub update",
        );
    }
    app
}

fn make_dictionary(root: &Path, version: &str) -> PathBuf {
    let dir = root.join(version);
    write(&dir.join("main.js"), &format!("\"主界面 {version}\""));
    write(&dir.join("renderer.js"), &format!("\"渲染器 {version}\""));
    dir
}

#[test]
fn inspect_detects_official_install_and_versions() {
    let mut env = EnvGuard::new();
    let temp = TempDir::new("inspect");
    env.set("LOCALAPPDATA", temp.path());
    let app = make_install(temp.path(), "3.6.10", true);
    let info = inspect_install(app.to_string_lossy().as_ref());
    assert!(info.available());
    assert_eq!(info.version.as_deref(), Some("3.6.10"));
    assert_eq!(info.version_source.as_deref(), Some("package.json"));
    assert!(!info.portable);
    assert_eq!(info.missing.len(), 0);
    assert_eq!(info.layout, "unpacked");
    assert!(info.update_exe.is_some());
    assert_eq!(info.files.len(), 2);
    assert_eq!(info.appdir.as_deref(), Some(app.to_string_lossy().as_ref()));

    // Passing the client exe or resources/app resolves to the same app dir.
    let via_resources = inspect_install(app.parent().unwrap().to_string_lossy().as_ref());
    assert_eq!(via_resources.appdir, info.appdir);
    let exe = temp.path().join("GitHubDesktop").join("GitHubDesktop.exe");
    write(&exe, "stub");
    let via_exe = inspect_install(exe.to_string_lossy().as_ref());
    assert_eq!(via_exe.appdir, info.appdir);
}

#[test]
fn inspect_detects_portable_incomplete_and_asar() {
    let mut env = EnvGuard::new();
    let temp = TempDir::new("layout");
    env.set("LOCALAPPDATA", temp.path().join("LocalAppData"));
    fs::create_dir_all(temp.path().join("LocalAppData")).unwrap();

    let portable = temp.path().join("Portable");
    let app = make_install(&portable, "3.6.10", false);
    let info = inspect_install(app.to_string_lossy().as_ref());
    assert!(info.portable);
    assert!(info.available());

    fs::remove_file(app.join("renderer.js")).unwrap();
    let incomplete = inspect_install(app.to_string_lossy().as_ref());
    assert_eq!(incomplete.layout, "incomplete");
    assert!(!incomplete.available());
    assert_eq!(incomplete.missing, vec!["renderer.js"]);

    let asar_root = temp.path().join("AsarClient");
    write(&asar_root.join("app-4.0.1/resources/app.asar"), "stub asar");
    let asar = inspect_install(asar_root.join("app-4.0.1").to_string_lossy().as_ref());
    assert_eq!(asar.layout, "asar");
    assert!(!asar.available());
    assert!(asar.asar_path.is_some());
}

#[test]
fn version_key_matches_numeric_sorting() {
    assert!(version_key("3.6.10") > version_key("3.6.7"));
    assert!(version_key("4.0.1") > version_key("3.6.10"));
    assert_eq!(version_key("3.6.10"), (1, vec![3, 6, 10]));
}

#[test]
fn local_dictionary_apply_restore_is_transactional_and_keeps_manifest() {
    let mut env = EnvGuard::new();
    let temp = TempDir::new("apply");
    let local = temp.path().join("local-dicts");
    env.set("GITHUB_DESKTOP_ZH_LOCAL_DICT", &local);
    env.set("LOCALAPPDATA", temp.path());
    let dictionaries = make_dictionary(&local, "3.6.10");
    let app = make_install(temp.path(), "3.6.10", true);
    let original_main = fs::read_to_string(app.join("main.js")).unwrap();
    let original_renderer = fs::read_to_string(app.join("renderer.js")).unwrap();

    let snapshot = dictionary_snapshot("3.6.10").expect("snapshot");
    assert_eq!(snapshot["source"], "本地");
    assert!(snapshot["files"]["main.js"]["sha256"].is_string());

    let result = apply_version(app.to_string_lossy().as_ref(), "3.6.10", false);
    assert!(result.ok, "{}", result.details.join("\n"));
    assert_eq!(result.code, "applied");
    assert!(app.join("main.js.bak").is_file());
    assert!(app.join("renderer.js.bak").is_file());
    assert!(app.join(".github-desktop-zh-backup.json").is_file());
    assert_eq!(
        fs::read_to_string(app.join("main.js")).unwrap(),
        fs::read_to_string(dictionaries.join("main.js")).unwrap()
    );
    assert_eq!(
        fs::read_to_string(app.join("renderer.js")).unwrap(),
        fs::read_to_string(dictionaries.join("renderer.js")).unwrap()
    );
    let manifest: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(app.join(".github-desktop-zh-backup.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(manifest["client_version"], "3.6.10");
    assert_eq!(manifest["dictionary_version"], "3.6.10");
    assert_eq!(manifest["files"]["main.js"]["backup_created"], true);

    let restored = restore(app.to_string_lossy().as_ref());
    assert!(restored.ok, "{}", restored.details.join("\n"));
    assert_eq!(restored.code, "restored");
    assert_eq!(
        fs::read_to_string(app.join("main.js")).unwrap(),
        original_main
    );
    assert_eq!(
        fs::read_to_string(app.join("renderer.js")).unwrap(),
        original_renderer
    );
    assert!(!app.join("main.js.bak").exists());
    assert!(!app.join("renderer.js.bak").exists());
    assert!(!app.join(".github-desktop-zh-backup.json").exists());
}

#[test]
fn apply_blocks_version_mismatch_and_allows_with_flag() {
    let mut env = EnvGuard::new();
    let temp = TempDir::new("mismatch");
    let local = temp.path().join("local-dicts");
    env.set("GITHUB_DESKTOP_ZH_LOCAL_DICT", &local);
    env.set("LOCALAPPDATA", temp.path());
    make_dictionary(&local, "3.6.10");
    let app = make_install(temp.path(), "3.6.7", false);

    let blocked = apply_version(app.to_string_lossy().as_ref(), "3.6.10", false);
    assert!(!blocked.ok);
    assert_eq!(blocked.code, "version_mismatch");
    assert_eq!(
        fs::read_to_string(app.join("main.js")).unwrap(),
        "\"About GitHub Desktop\""
    );
    assert!(!app.join("main.js.bak").exists());

    let forced = apply_version(app.to_string_lossy().as_ref(), "3.6.10", true);
    assert!(forced.ok, "{}", forced.details.join("\n"));
    assert!(!forced.warnings.is_empty());
}

#[test]
fn apply_rejects_missing_dictionary_and_incomplete_backup_restore() {
    let mut env = EnvGuard::new();
    let temp = TempDir::new("blocked");
    let local = temp.path().join("local-dicts");
    env.set("GITHUB_DESKTOP_ZH_LOCAL_DICT", &local);
    env.set("LOCALAPPDATA", temp.path());
    let app = make_install(temp.path(), "3.6.10", false);

    let missing = apply_version(app.to_string_lossy().as_ref(), "9.9.9", true);
    assert!(!missing.ok);
    assert_eq!(missing.code, "dictionary_missing");

    write(&app.join("main.js.bak"), "backup");
    let incomplete = restore(app.to_string_lossy().as_ref());
    assert!(!incomplete.ok);
    assert_eq!(incomplete.code, "backup_incomplete");
    assert_eq!(
        fs::read_to_string(app.join("main.js")).unwrap(),
        "\"About GitHub Desktop\""
    );
}

#[test]
fn updater_toggle_only_touches_selected_install() {
    let mut env = EnvGuard::new();
    let temp = TempDir::new("updater");
    env.set("LOCALAPPDATA", temp.path());
    let app = make_install(temp.path(), "3.6.10", true);
    let app_text = app.to_string_lossy().into_owned();
    let update = temp.path().join("GitHubDesktop").join("Update.exe");

    assert_eq!(update_state(Some(&app_text))["state"], "enabled");
    let disabled = set_auto_update_disabled(true, Some(&app_text));
    assert!(disabled.ok, "{}", disabled.details.join("\n"));
    assert_eq!(disabled.code, "update_changed");
    assert!(!update.exists());
    assert!(temp
        .path()
        .join("GitHubDesktop/Update.exe.disabled")
        .is_file());
    assert_eq!(update_state(Some(&app_text))["state"], "disabled");

    let again = set_auto_update_disabled(true, Some(&app_text));
    assert!(again.ok);
    assert_eq!(again.code, "update_unchanged");

    let enabled = set_auto_update_disabled(false, Some(&app_text));
    assert!(enabled.ok);
    assert!(update.is_file());

    write(
        &temp.path().join("GitHubDesktop/Update.exe.disabled"),
        "both",
    );
    let inconsistent = set_auto_update_disabled(true, Some(&app_text));
    assert!(!inconsistent.ok);
    assert_eq!(inconsistent.code, "update_inconsistent");
    assert!(update.is_file());
    assert!(temp
        .path()
        .join("GitHubDesktop/Update.exe.disabled")
        .is_file());
}

#[test]
fn import_local_dictionary_infers_version_and_records_unverified_source() {
    let mut env = EnvGuard::new();
    let temp = TempDir::new("import");
    let local = temp.path().join("local-dicts");
    env.set("GITHUB_DESKTOP_ZH_LOCAL_DICT", &local);
    let source = temp.path().join("3.6.11");
    write(&source.join("main.js"), "console.log('ok');");
    // Non-JS content should still import but be flagged as unverified.
    write(&source.join("renderer.js"), "<html>not js</html>");

    let result = import_local_dictionary(source.to_string_lossy().as_ref(), None);
    assert!(result.ok, "{}", result.details.join("\n"));
    assert_eq!(result.code, "dictionary_imported");
    assert_eq!(result.data["version"], "3.6.11");
    assert_eq!(result.data["verified"], false);
    assert!(!result.warnings.is_empty());
    assert!(local.join("3.6.11/main.js").is_file());
    assert!(local.join("3.6.11/renderer.js").is_file());
    assert!(local.join("3.6.11/local-import.json").is_file());
    assert!(list_versions().iter().any(|v| v == "3.6.11"));

    // Re-importing the same target backs up the existing directory first.
    let second = import_local_dictionary(source.to_string_lossy().as_ref(), Some("3.6.11"));
    assert!(second.ok, "{}", second.details.join("\n"));
    let has_backup = fs::read_dir(&local)
        .unwrap()
        .flatten()
        .any(|e| e.file_name().to_string_lossy().starts_with("3.6.11.bak-"));
    assert!(has_backup);
}

#[test]
fn builtin_dictionaries_validate_in_repository() {
    let mut env = EnvGuard::new();
    let temp = TempDir::new("validate");
    env.set("GITHUB_DESKTOP_ZH_LOCAL_DICT", temp.path().join("empty"));
    let result = validate_dictionaries();
    assert!(result.ok, "{}", result.details.join("\n"));
    assert_eq!(result.code, "dictionary_ok");
    let builtin = result.data["builtin"].as_array().unwrap();
    assert!(builtin.len() >= 28);
    assert!(builtin.iter().any(|v| v == "3.6.10"));
    assert!(builtin.iter().any(|v| v == "3.6.11"));
    assert!(builtin.iter().any(|v| v == "4.0.0"));
    assert!(builtin.iter().any(|v| v == "4.0.1"));
}

#[test]
fn inspect_prefers_newest_app_under_install_root() {
    let mut env = EnvGuard::new();
    let temp = TempDir::new("multi-app");
    env.set("LOCALAPPDATA", temp.path());
    let portable = temp.path().join("Portable");
    let old = make_install(&portable, "3.6.10", false);
    let new = make_install(&portable, "4.0.1", false);
    let root = portable.join("GitHubDesktop");
    let exe = root.join("GitHubDesktop.exe");
    write(&exe, "stub");

    let from_root = inspect_install(root.to_string_lossy().as_ref());
    assert_eq!(from_root.version.as_deref(), Some("4.0.1"));
    assert_eq!(
        from_root.appdir.as_deref(),
        Some(new.to_string_lossy().as_ref())
    );

    let from_exe = inspect_install(exe.to_string_lossy().as_ref());
    assert_eq!(
        from_exe.appdir.as_deref(),
        Some(new.to_string_lossy().as_ref())
    );

    // 明确指定旧版本目录时仍以用户指定为准，不被同级新版本覆盖。
    let explicit_old = inspect_install(old.to_string_lossy().as_ref());
    assert_eq!(explicit_old.version.as_deref(), Some("3.6.10"));
    assert_eq!(
        explicit_old.appdir.as_deref(),
        Some(old.to_string_lossy().as_ref())
    );
}

#[test]
fn inspect_detects_asar_layout_from_root_and_exe() {
    let mut env = EnvGuard::new();
    let temp = TempDir::new("asar-root");
    env.set("LOCALAPPDATA", temp.path());
    let root = temp.path().join("AsarClient");
    write(&root.join("app-4.0.1/resources/app.asar"), "stub asar");
    let exe = root.join("GitHubDesktop.exe");
    write(&exe, "stub");

    let from_root = inspect_install(root.to_string_lossy().as_ref());
    assert_eq!(from_root.layout, "asar");
    assert!(!from_root.available());
    assert!(from_root.asar_path.is_some());
    assert_eq!(
        from_root.deploy_root.as_deref(),
        Some(root.to_string_lossy().as_ref())
    );

    let from_exe = inspect_install(exe.to_string_lossy().as_ref());
    assert_eq!(from_exe.layout, "asar");
    assert!(from_exe.asar_path.is_some());
}

#[test]
fn apply_replaces_stale_backup_and_restores_current_before() {
    let mut env = EnvGuard::new();
    let temp = TempDir::new("stale-bak");
    let local = temp.path().join("local-dicts");
    env.set("GITHUB_DESKTOP_ZH_LOCAL_DICT", &local);
    env.set("LOCALAPPDATA", temp.path());
    make_dictionary(&local, "3.6.10");
    let app = make_install(temp.path(), "3.6.10", false);
    write(&app.join("main.js"), "\"Current before apply\"");
    write(&app.join("main.js.bak"), "\"Stale backup\"");

    let result = apply_version(app.to_string_lossy().as_ref(), "3.6.10", false);
    assert!(result.ok, "{}", result.details.join("\n"));
    assert_eq!(
        fs::read_to_string(app.join("main.js.bak")).unwrap(),
        "\"Current before apply\""
    );
    let archived = fs::read_dir(&app)
        .unwrap()
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("main.js.bak.old-")
        })
        .count();
    assert_eq!(archived, 1, "旧 .bak 应归档保留");

    let restored = restore(app.to_string_lossy().as_ref());
    assert!(restored.ok, "{}", restored.details.join("\n"));
    assert_eq!(
        fs::read_to_string(app.join("main.js")).unwrap(),
        "\"Current before apply\""
    );
}

#[test]
fn import_infers_version_from_manifest_for_plain_download_folder() {
    let mut env = EnvGuard::new();
    let temp = TempDir::new("manifest-infer");
    let local = temp.path().join("local-dicts");
    env.set("GITHUB_DESKTOP_ZH_LOCAL_DICT", &local);
    let repo_dict = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../dictionaries/4.0.0");
    let download = temp.path().join("Downloads");
    fs::create_dir_all(&download).unwrap();
    for name in ["main.js", "renderer.js"] {
        fs::copy(repo_dict.join(name), download.join(name)).unwrap();
    }

    let result = import_local_dictionary(download.to_string_lossy().as_ref(), None);
    assert!(result.ok, "{}", result.details.join("\n"));
    assert_eq!(result.data["version"], "4.0.0");
    assert_eq!(result.data["verified"], true);
    assert_eq!(result.data["matches_manifest"], true);
    assert!(result.warnings.is_empty());
    assert!(local.join("4.0.0/main.js").is_file());

    // 文件夹名写错（伪装为 3.7.2）但内容实际属于 4.0.0：必须拒绝导入。
    let disguised = temp.path().join("3.7.2");
    fs::create_dir_all(&disguised).unwrap();
    for name in ["main.js", "renderer.js"] {
        fs::copy(repo_dict.join(name), disguised.join(name)).unwrap();
    }
    let conflict = import_local_dictionary(disguised.to_string_lossy().as_ref(), None);
    assert!(!conflict.ok);
    assert_eq!(conflict.code, "version_conflict");
    assert!(!local.join("3.7.2").exists());
}

#[test]
fn copilot_rejects_utf16_instructions_file() {
    let mut env = EnvGuard::new();
    let temp = TempDir::new("copilot-utf16");
    let home = temp.path().join("home");
    env.set("COPILOT_HOME", &home);
    let path = home.join("copilot-instructions.md");
    let text = "keep this line\n";
    let mut utf16_bom = vec![0xFF, 0xFE];
    for unit in text.encode_utf16() {
        utf16_bom.extend_from_slice(&unit.to_le_bytes());
    }
    write(&path, "");
    fs::write(&path, &utf16_bom).unwrap();
    assert!(matches!(
        load_global_commit_instructions(),
        Err(CopilotError::Invalid(_))
    ));
    assert!(matches!(
        save_global_commit_instructions("使用中文提交说明", None),
        Err(CopilotError::Invalid(_))
    ));

    // 无 BOM 的 UTF-16LE 也不能被误当 UTF-8 并写坏。
    let mut utf16_no_bom = Vec::new();
    for unit in text.encode_utf16() {
        utf16_no_bom.extend_from_slice(&unit.to_le_bytes());
    }
    fs::write(&path, &utf16_no_bom).unwrap();
    assert!(matches!(
        load_global_commit_instructions(),
        Err(CopilotError::Invalid(_))
    ));
    assert_eq!(fs::read(&path).unwrap(), utf16_no_bom);
}

#[test]
fn copilot_managed_block_preserves_other_instructions_and_handles_bom_and_crlf() {
    let mut env = EnvGuard::new();
    let temp = TempDir::new("copilot");
    let home = temp.path().join("copilot-home");
    env.set("COPILOT_HOME", &home);
    let config_path = home.join("copilot-instructions.md");
    write(&config_path, "keep this line\r\n");
    // Add BOM to simulate Windows editor output.
    let mut bytes = fs::read(&config_path).unwrap();
    let mut with_bom = vec![0xEF, 0xBB, 0xBF];
    with_bom.append(&mut bytes);
    fs::write(&config_path, &with_bom).unwrap();

    let saved = save_global_commit_instructions("使用中文提交说明", None).unwrap();
    assert!(saved.changed);
    assert!(saved.backup_path.is_some());
    let raw = fs::read(&config_path).unwrap();
    assert!(raw.starts_with(&[0xEF, 0xBB, 0xBF]));
    let text = String::from_utf8(raw[3..].to_vec()).unwrap();
    assert!(text.contains("keep this line\r\n"));
    assert!(text.contains(START_MARKER));
    assert!(text.contains(END_MARKER));
    assert!(text.contains("使用中文提交说明"));
    assert!(!text.contains('\n') || text.contains("\r\n"));

    let loaded = load_global_commit_instructions().unwrap();
    assert_eq!(loaded.prompt, "使用中文提交说明");
    assert!(loaded.other_instructions.contains("keep this line"));
    let unchanged =
        save_global_commit_instructions("使用中文提交说明", Some(&loaded.revision)).unwrap();
    assert!(!unchanged.changed);
    assert!(unchanged.backup_path.is_none());

    // Clear removes only the managed block.
    let cleared = save_global_commit_instructions("   ", Some(&loaded.revision)).unwrap();
    assert!(cleared.changed);
    let after = load_global_commit_instructions().unwrap();
    assert_eq!(after.prompt, "");
    assert!(after.other_instructions.contains("keep this line"));
}

#[test]
fn copilot_rejects_markers_and_stale_revision() {
    let mut env = EnvGuard::new();
    let temp = TempDir::new("copilot-errors");
    let home = temp.path().join("home");
    env.set("COPILOT_HOME", &home);
    let bad = save_global_commit_instructions(START_MARKER, None);
    assert!(matches!(bad, Err(CopilotError::Invalid(_))));

    let first = save_global_commit_instructions("first", None).unwrap();
    let loaded = load_global_commit_instructions().unwrap();
    let stale = save_global_commit_instructions("second", Some("missing"));
    assert!(matches!(stale, Err(CopilotError::Conflict(_))));
    assert!(first.changed);
    let second = save_global_commit_instructions("second", Some(&loaded.revision)).unwrap();
    assert!(second.changed);
    let updated = load_global_commit_instructions().unwrap();
    assert_eq!(updated.prompt, "second");
}

#[test]
fn operation_result_keeps_failure_details() {
    let result = OperationResult::fail("apply_failed", "").detail("✗ [错误] 应用失败：示例");
    assert!(!result.ok);
    let mut lines = Vec::new();
    result.emit(|line| lines.push(line.to_string()));
    assert_eq!(lines, vec!["✗ [错误] 应用失败：示例"]);
}
