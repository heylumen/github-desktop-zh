use crate::dictionary::{dictionary_source, read_dictionary_file};
use crate::operation::{now_local_iso, now_stamp, OperationResult};
use crate::paths::{
    atomic_write_path, inspect_install, sha256_bytes, sha256_file, unsupported_install,
    write_temp_in, InstallInfo, BACKUP_MANIFEST_NAME, TARGETS,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

fn version_guard(
    info: &InstallInfo,
    version: &str,
    allow_mismatch: bool,
) -> (bool, Vec<String>, String) {
    let mut warnings = Vec::new();
    if info.version.is_none() {
        if !allow_mismatch {
            return (
                false,
                warnings,
                "无法从 package.json 或 app-X.Y.Z 目录确认客户端版本。请选择包含版本信息的目录，或确认风险后强制继续。"
                    .to_string(),
            );
        }
        warnings.push("未能确认客户端版本，已按用户确认强制继续。".to_string());
        return (true, warnings, String::new());
    }
    if info.version.as_deref() != Some(version) {
        if !allow_mismatch {
            return (
                false,
                warnings,
                format!(
                    "客户端版本 {} 与所选汉化版本 {version} 不一致。为避免客户端无法启动，已阻止写入。",
                    info.version.as_deref().unwrap_or("未知")
                ),
            );
        }
        warnings.push(format!(
            "版本不一致：客户端 {}，所选 {version}。",
            info.version.as_deref().unwrap_or("未知")
        ));
    }
    (true, warnings, String::new())
}

pub fn apply_version(appdir: &str, version: &str, allow_mismatch: bool) -> OperationResult {
    let info = inspect_install(appdir);
    let mut details = vec![format!(
        "目标安装：{}",
        info.appdir.as_deref().unwrap_or(&info.requested)
    )];
    if info.portable {
        details.push("  · 检测到非默认目录安装（便携版/绿色版）".to_string());
    }
    if let Some(ver) = &info.version {
        details.push(format!(
            "  · 客户端版本：{ver}（来源：{}）",
            info.version_source.as_deref().unwrap_or("未知")
        ));
    }
    for warning in &info.warnings {
        details.push(format!("  ⚠ {warning}"));
    }
    if info.layout == "incomplete" {
        details.push(format!(
            "✗ [错误] 安装目录缺少：{}；为保持两个文件一致，未写入任何文件",
            info.missing.join("、")
        ));
        let mut result = OperationResult::fail("target_missing", "");
        result.details = details;
        return result;
    }
    if !info.available() {
        let mut result = unsupported_install(&info);
        result.details.splice(0..0, details);
        return result;
    }
    let Some(appdir_path) = info.appdir.clone() else {
        let mut result = OperationResult::fail("appdir_missing", "无法定位安装目录");
        result.details = details;
        return result;
    };
    let (guard_ok, mut warnings, guard_message) = version_guard(&info, version, allow_mismatch);
    if !guard_ok {
        let mut result =
            OperationResult::fail("version_mismatch", format!("✗ [错误] {guard_message}"));
        result.details = details;
        result.warnings = warnings;
        return result;
    }
    let Some(source) = dictionary_source(version) else {
        details.push(format!(
            "✗ [错误] 未找到汉化版本 {version} 的 main.js / renderer.js"
        ));
        let mut result = OperationResult::fail("dictionary_missing", "");
        result.details = details;
        return result;
    };
    details.push(format!("  · 字典来源：{} · {}", source.source, source.path));

    let app_root = PathBuf::from(&appdir_path);
    let mut destinations: BTreeMap<&str, PathBuf> = BTreeMap::new();
    for target in TARGETS {
        let dst = app_root.join(target);
        if !dst.is_file() {
            details.push(format!("✗ [错误] 安装目录缺少 {target}，未写入任何文件"));
            let mut result = OperationResult::fail("target_missing", "");
            result.details = details;
            return result;
        }
        destinations.insert(target, dst);
    }
    let mut sources: BTreeMap<&str, Vec<u8>> = BTreeMap::new();
    for target in TARGETS {
        let Some(bytes) = read_dictionary_file(&source, version, target) else {
            details.push(format!("✗ [错误] 字典缺少有效的 {target}"));
            let mut result = OperationResult::fail("dictionary_incomplete", "");
            result.details = details;
            return result;
        };
        if bytes.is_empty() {
            details.push(format!("✗ [错误] 字典缺少有效的 {target}"));
            let mut result = OperationResult::fail("dictionary_incomplete", "");
            result.details = details;
            return result;
        }
        sources.insert(target, bytes);
    }

    let mut originals: BTreeMap<&str, Vec<u8>> = BTreeMap::new();
    let mut modes: BTreeMap<&str, fs::Permissions> = BTreeMap::new();
    let mut original_hashes: BTreeMap<&str, String> = BTreeMap::new();
    for target in TARGETS {
        let dst = &destinations[target];
        match fs::read(dst) {
            Ok(bytes) => {
                original_hashes.insert(target, sha256_bytes(&bytes));
                originals.insert(target, bytes);
            }
            Err(error) => {
                details.push(format!("✗ [错误] 无法读取目标文件，已中止：{error}"));
                let mut result = OperationResult::fail("read_failed", "");
                result.details = details;
                return result;
            }
        }
        match fs::metadata(dst) {
            Ok(meta) => {
                modes.insert(target, meta.permissions());
            }
            Err(error) => {
                details.push(format!("✗ [错误] 无法读取目标文件，已中止：{error}"));
                let mut result = OperationResult::fail("read_failed", "");
                result.details = details;
                return result;
            }
        }
    }

    let started = Instant::now();
    let mut backup_paths: BTreeMap<&str, PathBuf> = BTreeMap::new();
    let mut created_backups: Vec<&str> = Vec::new();
    let mut temps: BTreeMap<&str, PathBuf> = BTreeMap::new();
    let mut replaced: Vec<&str> = Vec::new();

    let outcome: Result<(), String> = (|| {
        for target in TARGETS {
            let dst = &destinations[target];
            let backup = PathBuf::from(format!("{}.bak", dst.to_string_lossy()));
            backup_paths.insert(target, backup.clone());
            let backup_matches_current = backup.is_file()
                && sha256_file(&backup)
                    .map(|hash| hash == original_hashes[target])
                    .unwrap_or(false);
            if backup_matches_current {
                details.push(format!("  · 保留已有备份 -> {}", backup.to_string_lossy()));
            } else {
                if backup.is_file() {
                    // 已有 .bak 与本次应用前的文件不一致（陈旧备份）：归档保留，再重新备份当前原文件。
                    let mut archived =
                        PathBuf::from(format!("{}.old-{}", backup.to_string_lossy(), now_stamp()));
                    let mut suffix = 1;
                    while archived.exists() {
                        archived = PathBuf::from(format!(
                            "{}.old-{}-{}",
                            backup.to_string_lossy(),
                            now_stamp(),
                            suffix
                        ));
                        suffix += 1;
                    }
                    fs::rename(&backup, &archived)
                        .map_err(|e| format!("归档旧备份 {target} 失败：{e}"))?;
                    details.push(format!(
                        "  · 已归档旧备份（与当前文件不一致）-> {}",
                        archived.to_string_lossy()
                    ));
                }
                atomic_write_path(&backup, &originals[target], Some(&modes[target]))
                    .map_err(|e| format!("备份 {target} 失败：{e}"))?;
                created_backups.push(target);
                details.push(format!("  ✓ 已备份原文件 -> {}", backup.to_string_lossy()));
            }
        }
        for target in TARGETS {
            let prefix = format!(".{target}.zh-new-");
            let temp = write_temp_in(&app_root, &prefix, &sources[target], Some(&modes[target]))
                .map_err(|e| format!("暂存 {target} 失败：{e}"))?;
            temps.insert(target, temp);
        }
        // Refuse to overwrite if another process modified either target while staging.
        for target in TARGETS {
            let current = sha256_file(&destinations[target]).map_err(|e| e.to_string())?;
            if current != original_hashes[target] {
                return Err(format!("{target} 在应用过程中被其他程序修改，已中止。"));
            }
        }
        for target in TARGETS {
            let temp = temps.remove(target).expect("temp exists");
            fs::rename(&temp, &destinations[target])
                .map_err(|e| format!("替换 {target} 失败：{e}"))?;
            replaced.push(target);
        }
        for target in TARGETS {
            let actual = sha256_file(&destinations[target]).map_err(|e| e.to_string())?;
            let expected = sha256_bytes(&sources[target]);
            if actual != expected {
                return Err(format!("{target} 写入后散列不一致。"));
            }
        }
        Ok(())
    })();

    if let Err(error) = outcome {
        let mut rollback_errors = Vec::new();
        for target in &replaced {
            if let Err(restore_error) = atomic_write_path(
                &destinations[target],
                &originals[target],
                Some(&modes[target]),
            ) {
                rollback_errors.push(format!("{target}: {restore_error}"));
            }
        }
        for temp in temps.values() {
            let _ = fs::remove_file(temp);
        }
        if !replaced.is_empty() {
            details.push("  ↩ 已回滚本次已替换的文件".to_string());
        }
        details.push(format!("✗ [错误] 应用失败：{error}"));
        if !rollback_errors.is_empty() {
            details.push(format!(
                "  ⚠ 自动回滚未完成，请用 .bak 手动恢复：{}",
                rollback_errors.join("; ")
            ));
        }
        let rolled_back = !replaced.is_empty() && rollback_errors.is_empty();
        let mut result = OperationResult::fail("apply_failed", "");
        result.details = details;
        result.warnings = warnings;
        result.data = json!({ "rolled_back": rolled_back });
        return result;
    }

    for target in TARGETS {
        details.push(format!("  ✓ 已应用 {version} 的 {target}"));
    }
    let mut file_entries = serde_json::Map::new();
    for target in TARGETS {
        let backup = &backup_paths[target];
        let backup_sha = if backup.is_file() {
            sha256_file(backup).ok().map(Value::String)
        } else {
            None
        };
        let patched =
            sha256_file(&destinations[target]).unwrap_or_else(|_| sha256_bytes(&sources[target]));
        file_entries.insert(
            target.to_string(),
            json!({
                "patched_sha256": patched,
                "current_before_sha256": original_hashes[target],
                "backup_path": backup.to_string_lossy(),
                "backup_sha256": backup_sha,
                "backup_created": created_backups.contains(&target),
            }),
        );
    }
    let backup_manifest = json!({
        "schema": 1,
        "applied_at": now_local_iso(),
        "client_version": info.version,
        "dictionary_version": version,
        "dictionary_source": source.source,
        "dictionary_path": source.path,
        "portable": info.portable,
        "files": file_entries,
    });
    let manifest_path = app_root.join(BACKUP_MANIFEST_NAME);
    match serde_json::to_vec_pretty(&backup_manifest)
        .map_err(|e| e.to_string())
        .and_then(|bytes| {
            atomic_write_path(&manifest_path, &bytes, None).map_err(|e| e.to_string())
        }) {
        Ok(()) => details.push(format!(
            "  ✓ 已写入备份清单 -> {}",
            manifest_path.to_string_lossy()
        )),
        Err(error) => warnings.push(format!("备份清单写入失败（不影响汉化结果）：{error}")),
    }
    details.push(format!(
        "=== 应用完成（客户端 {} · 汉化 {version} · {:.2}s）===",
        info.version.as_deref().unwrap_or("未知"),
        started.elapsed().as_secs_f64()
    ));
    let backup_map: Value = backup_paths
        .iter()
        .map(|(k, v)| {
            (
                k.to_string(),
                Value::String(v.to_string_lossy().into_owned()),
            )
        })
        .collect::<serde_json::Map<_, _>>()
        .into();
    let mut result = OperationResult::ok("applied", "");
    result.details = details;
    result.warnings = warnings;
    result.data = json!({
        "backup_manifest": manifest_path.to_string_lossy(),
        "backup_paths": backup_map,
        "dictionary_source": source.source,
    });
    result
}

pub fn restore(appdir: &str) -> OperationResult {
    let info = inspect_install(appdir);
    let mut details = vec![format!(
        "目标安装：{}",
        info.appdir.as_deref().unwrap_or(&info.requested)
    )];
    if !info.available() {
        let mut result = unsupported_install(&info);
        result.details.splice(0..0, details);
        return result;
    }
    let Some(appdir_path) = info.appdir.clone() else {
        let mut result = OperationResult::fail("appdir_missing", "无法定位安装目录");
        result.details = details;
        return result;
    };
    let app_root = PathBuf::from(&appdir_path);
    let mut destinations: BTreeMap<&str, PathBuf> = BTreeMap::new();
    let mut backups: BTreeMap<&str, PathBuf> = BTreeMap::new();
    let mut missing = Vec::new();
    for target in TARGETS {
        let dst = app_root.join(target);
        destinations.insert(target, dst.clone());
        let backup = PathBuf::from(format!("{}.bak", dst.to_string_lossy()));
        if backup.is_file() {
            backups.insert(target, backup);
        } else {
            missing.push(target);
        }
    }
    if backups.is_empty() {
        details.push("· 未找到 .bak 备份，可能已是英文原版".to_string());
        let mut result = OperationResult::fail("no_backup", "");
        result.details = details;
        return result;
    }
    if !missing.is_empty() {
        details.push(format!(
            "⚠ 缺少备份：{}；为保持两个文件一致，未执行还原",
            missing.join("、")
        ));
        let mut result = OperationResult::fail("backup_incomplete", "");
        result.details = details;
        return result;
    }
    let mut originals: BTreeMap<&str, Vec<u8>> = BTreeMap::new();
    let mut modes: BTreeMap<&str, Option<fs::Permissions>> = BTreeMap::new();
    let mut backup_bytes: BTreeMap<&str, Vec<u8>> = BTreeMap::new();
    for target in TARGETS {
        let dst = &destinations[target];
        if dst.is_file() {
            match (fs::read(dst), fs::metadata(dst)) {
                (Ok(bytes), Ok(meta)) => {
                    originals.insert(target, bytes);
                    modes.insert(target, Some(meta.permissions()));
                }
                (Err(error), _) | (_, Err(error)) => {
                    details.push(format!("✗ [错误] 无法读取目标文件，已中止：{error}"));
                    let mut result = OperationResult::fail("read_failed", "");
                    result.details = details;
                    return result;
                }
            }
        } else {
            originals.insert(target, Vec::new());
            modes.insert(target, None);
        }
        match fs::read(&backups[target]) {
            Ok(bytes) => {
                backup_bytes.insert(target, bytes);
            }
            Err(error) => {
                details.push(format!("✗ [错误] 无法读取备份，已中止：{error}"));
                let mut result = OperationResult::fail("read_failed", "");
                result.details = details;
                return result;
            }
        }
    }
    let mut temps: BTreeMap<&str, PathBuf> = BTreeMap::new();
    let mut replaced: Vec<&str> = Vec::new();
    let outcome: Result<(), String> = (|| {
        for target in TARGETS {
            let prefix = format!(".{target}.restore-");
            let temp = write_temp_in(
                &app_root,
                &prefix,
                &backup_bytes[target],
                modes[target].as_ref(),
            )
            .map_err(|e| format!("暂存还原文件 {target} 失败：{e}"))?;
            temps.insert(target, temp);
        }
        for target in TARGETS {
            let temp = temps.remove(target).expect("temp exists");
            fs::rename(&temp, &destinations[target])
                .map_err(|e| format!("替换 {target} 失败：{e}"))?;
            replaced.push(target);
        }
        for target in TARGETS {
            let actual = sha256_file(&destinations[target]).map_err(|e| e.to_string())?;
            let expected = sha256_bytes(&backup_bytes[target]);
            if actual != expected {
                return Err(format!("{target} 还原后散列不一致。"));
            }
        }
        Ok(())
    })();
    if let Err(error) = outcome {
        let mut rollback_errors = Vec::new();
        for target in &replaced {
            if originals[target].is_empty() {
                continue;
            }
            if let Err(restore_error) = atomic_write_path(
                &destinations[target],
                &originals[target],
                modes[target].as_ref(),
            ) {
                rollback_errors.push(format!("{target}: {restore_error}"));
            }
        }
        for temp in temps.values() {
            let _ = fs::remove_file(temp);
        }
        details.push(format!("✗ [错误] 还原失败：{error}"));
        if !rollback_errors.is_empty() {
            details.push(format!("  ⚠ 回滚未完成：{}", rollback_errors.join("; ")));
        }
        let mut result = OperationResult::fail("restore_failed", "");
        result.details = details;
        return result;
    }
    for target in TARGETS {
        if let Err(error) = fs::remove_file(&backups[target]) {
            details.push(format!(
                "  ⚠ 无法删除备份 {}：{error}",
                backups[target].to_string_lossy()
            ));
        }
        details.push(format!("  ✓ 已还原 {target}"));
    }
    let manifest_path = app_root.join(BACKUP_MANIFEST_NAME);
    if manifest_path.is_file() {
        match fs::remove_file(&manifest_path) {
            Ok(()) => details.push("  ✓ 已清除备份清单".to_string()),
            Err(error) => details.push(format!("  ⚠ 无法删除备份清单：{error}")),
        }
    }
    details.push("=== 还原完成 ===".to_string());
    let mut result = OperationResult::ok("restored", "");
    result.details = details;
    result
}
