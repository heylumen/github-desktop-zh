use crate::operation::OperationResult;
use crate::paths::{find_installs, inspect_install};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;

pub fn find_update_exe(appdir: Option<&str>) -> Option<String> {
    if let Some(path) = appdir {
        let info = inspect_install(path);
        let root = PathBuf::from(info.deploy_root?);
        let canonical = root.join("Update.exe");
        let disabled = PathBuf::from(format!("{}.disabled", canonical.to_string_lossy()));
        if canonical.is_file() || disabled.is_file() {
            return Some(canonical.to_string_lossy().into_owned());
        }
        return None;
    }
    find_installs(&[], false)
        .into_iter()
        .find_map(|info| info.update_exe)
}

pub fn update_state(appdir: Option<&str>) -> Value {
    let (root, version, portable) = if let Some(path) = appdir {
        let info = inspect_install(path);
        (
            info.deploy_root.map(PathBuf::from),
            info.version,
            info.portable,
        )
    } else {
        let installs = find_installs(&[], false);
        match installs.first() {
            Some(info) => (
                info.deploy_root.clone().map(PathBuf::from),
                info.version.clone(),
                info.portable,
            ),
            None => (None, None, false),
        }
    };
    let Some(root) = root else {
        return json!({
            "state": "missing",
            "deploy_root": null,
            "version": version,
            "portable": portable,
            "canonical": null,
            "disabled": null,
        });
    };
    let canonical = root.join("Update.exe");
    let disabled = PathBuf::from(format!("{}.disabled", canonical.to_string_lossy()));
    let has_canonical = canonical.is_file();
    let has_disabled = disabled.is_file();
    let state = match (has_canonical, has_disabled) {
        (true, true) => "inconsistent",
        (true, false) => "enabled",
        (false, true) => "disabled",
        (false, false) => "missing",
    };
    json!({
        "state": state,
        "deploy_root": root.to_string_lossy(),
        "version": version,
        "portable": portable,
        "canonical": canonical.to_string_lossy(),
        "disabled": disabled.to_string_lossy(),
    })
}

pub fn auto_update_disabled(appdir: Option<&str>) -> Option<bool> {
    match update_state(appdir).get("state").and_then(Value::as_str) {
        Some("disabled") => Some(true),
        Some("enabled") => Some(false),
        _ => None,
    }
}

fn state_str(value: &Value) -> &str {
    value
        .get("state")
        .and_then(Value::as_str)
        .unwrap_or("missing")
}

/// `disable = true` forbids automatic updates by renaming `Update.exe`.
pub fn set_auto_update_disabled(disable: bool, appdir: Option<&str>) -> OperationResult {
    let info = update_state(appdir);
    let state = state_str(&info);
    let root_text = info
        .get("deploy_root")
        .and_then(Value::as_str)
        .unwrap_or("（未找到）");
    let mut details = vec![format!("更新器目录：{root_text}")];
    if state == "missing" {
        details.push("✗ [错误] 该安装未检测到 Update.exe（便携版可能没有更新器）".to_string());
        let mut result = OperationResult::fail("update_missing", "");
        result.details = details;
        return result;
    }
    if state == "inconsistent" {
        details.push("✗ [错误] 同时存在 Update.exe 与 Update.exe.disabled，状态异常".to_string());
        details.push("  · 请确认要保留哪一个后手动清理，工具不会自动删除文件".to_string());
        let mut result = OperationResult::fail("update_inconsistent", "");
        result.details = details;
        return result;
    }
    let desired = if disable { "disabled" } else { "enabled" };
    if state == desired {
        details.push("· 自动更新已处于目标状态，无需修改".to_string());
        let mut result = OperationResult::ok("update_unchanged", "");
        result.details = details;
        return result;
    }
    let canonical = PathBuf::from(info["canonical"].as_str().unwrap_or(""));
    let disabled = PathBuf::from(info["disabled"].as_str().unwrap_or(""));
    let rename_result = if disable {
        fs::rename(&canonical, &disabled)
    } else {
        fs::rename(&disabled, &canonical)
    };
    if let Err(error) = rename_result {
        details.push(format!("✗ [错误] 无法修改自动更新状态：{error}"));
        details.push("  请关闭 GitHub Desktop 后重试；默认安装通常不需要管理员权限".to_string());
        let mut result = OperationResult::fail("update_failed", "");
        result.details = details;
        return result;
    }
    let actual = update_state(appdir);
    let actual_state = state_str(&actual);
    if actual_state != desired {
        details.push(format!(
            "✗ [错误] 操作后状态仍为 {actual_state}，请检查文件占用或权限"
        ));
        let mut result = OperationResult::fail("update_not_persisted", "");
        result.details = details;
        return result;
    }
    details.push(if disable {
        "✓ 已禁止自动更新".to_string()
    } else {
        "✓ 已允许自动更新".to_string()
    });
    let mut result = OperationResult::ok("update_changed", "");
    result.details = details;
    result
}
