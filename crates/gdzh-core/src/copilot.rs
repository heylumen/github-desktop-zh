use crate::paths::write_temp_in;
use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub const START_MARKER: &str = "<!-- github-desktop-zh:commit-message:start -->";
pub const END_MARKER: &str = "<!-- github-desktop-zh:commit-message:end -->";
const MARKER_PREFIX: &str = "<!-- github-desktop-zh:commit-message:";
pub const MISSING_REVISION: &str = "missing";
pub const MAX_BACKUPS: usize = 5;

pub const DEFAULT_COMMIT_INSTRUCTIONS: &str = "始终使用简体中文生成 git commit message。\n第一行严格使用格式：<type>: <描述>\n如改动较多，可在第一行后空一行，再用「1. 2. 3.」逐条说明，每条一行，最多 4 条。\n只允许使用以下类型：feat、fix、docs、refactor、perf、dx、workflow、types、wip、test、build、ci、chore、deps、release。\n根据本次暂存改动的主要目的，选择最合适的一个 type，不要罗列多个。\n不要输出英文解释或其他额外文字，只输出最终的 commit message。\n描述要简洁、准确、自然，避免「更新代码」「调整内容」这类空话。";

#[derive(Debug, Clone, thiserror::Error)]
pub enum CopilotError {
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    IoMessage(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoadedConfig {
    pub path: String,
    pub prompt: String,
    pub other_instructions: String,
    pub exists: bool,
    pub revision: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SaveResult {
    pub path: String,
    pub backup_path: Option<String>,
    pub changed: bool,
}

pub fn global_instructions_path() -> Result<PathBuf, CopilotError> {
    let configured = env::var("COPILOT_HOME").unwrap_or_default();
    let directory = if !configured.is_empty() {
        let directory = PathBuf::from(&configured);
        if !directory.is_absolute() {
            return Err(CopilotError::Invalid(
                "COPILOT_HOME 必须是绝对路径，不能使用相对路径。".to_string(),
            ));
        }
        directory
    } else {
        dirs::home_dir()
            .ok_or_else(|| CopilotError::Invalid("无法确定用户主目录。".to_string()))?
            .join(".copilot")
    };
    Ok(directory.join("copilot-instructions.md"))
}

fn read_snapshot(path: &Path) -> Result<(bool, Vec<u8>), CopilotError> {
    match fs::read(path) {
        Ok(bytes) => Ok((true, bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok((false, Vec::new())),
        Err(error) => Err(CopilotError::IoMessage(format!(
            "无法读取 Copilot 全局指令文件 {}：{error}",
            path.to_string_lossy()
        ))),
    }
}

fn revision(exists: bool, content: &[u8]) -> String {
    if exists {
        sha256_hex(content)
    } else {
        MISSING_REVISION.to_string()
    }
}

fn decode(content: &[u8], path: &Path) -> Result<(String, bool), CopilotError> {
    if content.starts_with(&[0xFF, 0xFE]) || content.starts_with(&[0xFE, 0xFF]) {
        return Err(CopilotError::Invalid(format!(
            "Copilot 全局指令文件是 UTF-16 编码，请先另存为 UTF-8 后再编辑：{}",
            path.to_string_lossy()
        )));
    }
    if content.len() >= 2 && content.iter().filter(|byte| **byte == 0).count() * 4 >= content.len()
    {
        return Err(CopilotError::Invalid(format!(
            "Copilot 全局指令文件看起来是 UTF-16 编码，请先另存为 UTF-8 后再编辑：{}",
            path.to_string_lossy()
        )));
    }
    let bom = content.starts_with(&[0xEF, 0xBB, 0xBF]);
    let body = if bom { &content[3..] } else { content };
    let text = std::str::from_utf8(body).map_err(|_| {
        CopilotError::Invalid(format!(
            "Copilot 全局指令文件不是有效的 UTF-8 文本：{}",
            path.to_string_lossy()
        ))
    })?;
    Ok((text.to_string(), bom))
}

fn managed_section(text: &str) -> Result<Option<(usize, usize)>, CopilotError> {
    let starts = text.matches(START_MARKER).count();
    let ends = text.matches(END_MARKER).count();
    let without_markers = text.replace(START_MARKER, "").replace(END_MARKER, "");
    if without_markers.contains(MARKER_PREFIX) {
        return Err(CopilotError::Invalid(
            "Copilot 全局指令中的提交说明区块标记残缺，请先修复该文件。".to_string(),
        ));
    }
    if starts == 0 && ends == 0 {
        return Ok(None);
    }
    if starts != 1 || ends != 1 {
        return Err(CopilotError::Invalid(
            "Copilot 全局指令中的提交说明区块标记重复或残缺，请先修复该文件。".to_string(),
        ));
    }
    let start = text.find(START_MARKER).unwrap_or(0);
    let end = text.find(END_MARKER).unwrap_or(0);
    if end < start {
        return Err(CopilotError::Invalid(
            "Copilot 全局指令中的提交说明区块标记顺序错误，请先修复该文件。".to_string(),
        ));
    }
    Ok(Some((start, end + END_MARKER.len())))
}

fn strip_one_trailing_newline(mut text: &str) -> &str {
    if let Some(stripped) = text.strip_suffix("\r\n") {
        text = stripped;
    } else if let Some(stripped) = text.strip_suffix('\n') {
        text = stripped;
    } else if let Some(stripped) = text.strip_suffix('\r') {
        text = stripped;
    }
    text
}

fn strip_one_leading_newline(text: &str) -> &str {
    if let Some(stripped) = text.strip_prefix("\r\n") {
        stripped
    } else if let Some(stripped) = text.strip_prefix('\n') {
        stripped
    } else if let Some(stripped) = text.strip_prefix('\r') {
        stripped
    } else {
        text
    }
}

fn prompt_from_section(text: &str, section: Option<(usize, usize)>) -> String {
    let Some((start, end)) = section else {
        return String::new();
    };
    let prompt = &text[start + START_MARKER.len()..end - END_MARKER.len()];
    let prompt = strip_one_trailing_newline(strip_one_leading_newline(prompt));
    prompt.replace("\r\n", "\n").replace('\r', "\n")
}

pub fn load_global_commit_instructions() -> Result<LoadedConfig, CopilotError> {
    let path = global_instructions_path()?;
    let (exists, content) = read_snapshot(&path)?;
    let (text, _) = decode(&content, &path)?;
    let section = managed_section(&text)?;
    let other = match section {
        Some((start, end)) => format!("{}{}", &text[..start], &text[end..]),
        None => text.clone(),
    };
    Ok(LoadedConfig {
        path: path.to_string_lossy().into_owned(),
        prompt: prompt_from_section(&text, section),
        other_instructions: other,
        exists,
        revision: revision(exists, &content),
    })
}

fn assert_snapshot(
    path: &Path,
    expected_exists: bool,
    expected_content: &[u8],
) -> Result<(), CopilotError> {
    let (exists, content) = read_snapshot(path)?;
    if exists != expected_exists || content != expected_content {
        return Err(CopilotError::Conflict(format!(
            "Copilot 全局指令文件已被其他程序修改，请重新加载后再保存：{}",
            path.to_string_lossy()
        )));
    }
    Ok(())
}

fn prune_backups(directory: &Path, name: &str, keep: usize) {
    let prefix = format!("{name}.bak-");
    let mut backups: Vec<(SystemTime, String, PathBuf)> = Vec::new();
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let file_name = entry.file_name().to_string_lossy().into_owned();
        if !file_name.starts_with(&prefix) {
            continue;
        }
        let path = entry.path();
        if path.is_file() {
            let modified = entry
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            backups.push((modified, file_name, path));
        }
    }
    backups.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    for (_, _, path) in backups.iter().skip(keep.max(1)) {
        let _ = fs::remove_file(path);
    }
}

pub fn save_global_commit_instructions(
    prompt: &str,
    expected_revision: Option<&str>,
) -> Result<SaveResult, CopilotError> {
    if prompt.contains(START_MARKER)
        || prompt.contains(END_MARKER)
        || prompt.contains(MARKER_PREFIX)
    {
        return Err(CopilotError::Invalid(
            "提交说明提示词不能包含管理区块标记。".to_string(),
        ));
    }
    let path = global_instructions_path()?;
    let (exists, original) = read_snapshot(&path)?;
    if let Some(expected) = expected_revision {
        if expected != revision(exists, &original) {
            return Err(CopilotError::Conflict(format!(
                "Copilot 全局指令文件已被其他程序修改，请重新加载后再保存：{}",
                path.to_string_lossy()
            )));
        }
    }
    let (text, bom) = decode(&original, &path)?;
    let section = managed_section(&text)?;
    let newline = if text.contains("\r\n") {
        "\r\n"
    } else if text.contains('\n') {
        "\n"
    } else if text.contains('\r') {
        "\r"
    } else if cfg!(windows) {
        "\r\n"
    } else {
        "\n"
    };
    let normalized_prompt = prompt.replace("\r\n", "\n").replace('\r', "\n");
    if section.is_some()
        && !prompt.trim().is_empty()
        && prompt_from_section(&text, section) == normalized_prompt
    {
        return Ok(SaveResult {
            path: path.to_string_lossy().into_owned(),
            backup_path: None,
            changed: false,
        });
    }
    let block = if !prompt.trim().is_empty() {
        format!(
            "{START_MARKER}{newline}{}{newline}{END_MARKER}",
            normalized_prompt.replace('\n', newline)
        )
    } else {
        String::new()
    };
    let updated = if let Some((start, end)) = section {
        format!("{}{}{}", &text[..start], block, &text[end..])
    } else if !block.is_empty() {
        let separator = if text.is_empty() || text.ends_with('\n') || text.ends_with('\r') {
            ""
        } else {
            newline
        };
        format!("{text}{separator}{block}")
    } else {
        text.clone()
    };
    let mut encoded = Vec::new();
    if bom {
        encoded.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    }
    encoded.extend_from_slice(updated.as_bytes());
    if encoded == original {
        return Ok(SaveResult {
            path: path.to_string_lossy().into_owned(),
            backup_path: None,
            changed: false,
        });
    }

    let parent = path
        .parent()
        .ok_or_else(|| CopilotError::Invalid("无法确定 Copilot 配置目录。".to_string()))?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "copilot-instructions.md".to_string());
    let mut backup: Option<PathBuf> = None;
    let mut temporary: Option<PathBuf> = None;
    let result = (|| -> Result<Option<PathBuf>, CopilotError> {
        fs::create_dir_all(parent).map_err(|error| {
            CopilotError::IoMessage(format!(
                "无法保存 Copilot 全局指令文件 {}：{error}",
                path.to_string_lossy()
            ))
        })?;
        assert_snapshot(&path, exists, &original)?;
        if exists {
            let prefix = format!("{name}.bak-");
            let backup_path = write_temp_in(parent, &prefix, &original, None).map_err(|error| {
                CopilotError::IoMessage(format!(
                    "无法保存 Copilot 全局指令文件 {}：{error}",
                    path.to_string_lossy()
                ))
            })?;
            backup = Some(backup_path);
        }
        let original_perms = if exists {
            fs::metadata(&path).ok().map(|m| m.permissions())
        } else {
            None
        };
        let temp = write_temp_in(
            parent,
            &format!(".{name}.tmp-"),
            &encoded,
            original_perms.as_ref(),
        )
        .map_err(|error| {
            CopilotError::IoMessage(format!(
                "无法保存 Copilot 全局指令文件 {}：{error}",
                path.to_string_lossy()
            ))
        })?;
        temporary = Some(temp);
        assert_snapshot(&path, exists, &original)?;
        fs::rename(temporary.as_ref().unwrap(), &path).map_err(|error| {
            CopilotError::IoMessage(format!(
                "无法保存 Copilot 全局指令文件 {}：{error}",
                path.to_string_lossy()
            ))
        })?;
        temporary = None;
        if backup.is_some() {
            prune_backups(parent, &name, MAX_BACKUPS);
        }
        Ok(backup.clone())
    })();
    match result {
        Ok(backup_path) => Ok(SaveResult {
            path: path.to_string_lossy().into_owned(),
            backup_path: backup_path.map(|p| p.to_string_lossy().into_owned()),
            changed: true,
        }),
        Err(error) => {
            if let Some(temp) = temporary {
                let _ = fs::remove_file(temp);
            }
            Err(error)
        }
    }
}

pub fn sha256_hex(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(data);
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
