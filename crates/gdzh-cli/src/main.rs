use clap::{Args, Parser, Subcommand};
use gdzh_core::copilot::{
    load_global_commit_instructions, save_global_commit_instructions, DEFAULT_COMMIT_INSTRUCTIONS,
};
use gdzh_core::{
    apply_version, import_local_dictionary, inspect_install, list_version_sources, list_versions,
    locate, restore, set_auto_update_disabled, update_state,
};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

#[derive(Parser)]
#[command(
    name = "gdzh",
    about = "GitHub Desktop 汉化工具（命令行版，支持官方安装与便携版，Windows 专用）",
    version
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// 自动检测 GitHub Desktop 安装目录
    Locate {
        #[arg(long, help = "优先验证的客户端路径（缺省全自动检测）")]
        path: Option<String>,
    },
    /// 列出所有可用汉化版本
    Versions,
    /// 应用指定版本的汉化
    Apply {
        #[arg(long, help = "客户端 EXE / 根目录 / resources/app")]
        path: Option<String>,
        #[arg(long, help = "汉化版本号（缺省用最新版本）")]
        version: Option<String>,
        #[arg(long, help = "客户端版本未知或与所选不一致时仍允许写入（危险）")]
        allow_mismatch: bool,
    },
    /// 还原为英文原版
    Restore {
        #[arg(long, help = "客户端 EXE / 根目录 / resources/app")]
        path: Option<String>,
    },
    /// 禁用/允许 GitHub Desktop 自动更新
    Update {
        #[arg(long, help = "客户端 EXE / 根目录 / resources/app")]
        path: Option<String>,
        #[arg(
            long,
            conflicts_with = "enable",
            help = "禁止自动更新（重命名 Update.exe）"
        )]
        disable: bool,
        #[arg(
            long,
            conflicts_with = "disable",
            help = "允许自动更新（恢复 Update.exe）"
        )]
        enable: bool,
        #[arg(long, help = "仅查看当前状态（默认）")]
        status: bool,
    },
    /// 导入下载好的版本文件夹到本地字典目录
    Import {
        #[arg(
            long,
            required = true,
            help = "包含 main.js + renderer.js 的文件夹（或其上级/Windows 目录）"
        )]
        source: String,
        #[arg(long, help = "目标版本号；缺省从文件夹或 provenance.json 推断")]
        version: Option<String>,
    },
    /// 读取或编辑全局 Copilot 提交说明提示词
    Copilot(CopilotArgs),
}

#[derive(Args)]
struct CopilotArgs {
    #[arg(long, help = "读取受管提示词（默认；正文输出到 stdout）")]
    show: bool,
    #[arg(long, value_name = "UTF8_FILE", conflicts_with_all = ["show", "preset", "clear"], help = "从 UTF-8 文本文件读取并保存提示词；空文件清除受管区块")]
    file: Option<String>,
    #[arg(long, conflicts_with_all = ["show", "file", "clear"], help = "写入默认中文提交说明模板")]
    preset: bool,
    #[arg(long, conflicts_with_all = ["show", "file", "preset"], help = "清除提示词区块，保留其他全局指令")]
    clear: bool,
}

fn resolve_path(raw: Option<&str>) -> Result<String, i32> {
    let text = raw.map(str::trim).unwrap_or("");
    let text = if text.is_empty() {
        locate(None).unwrap_or_default()
    } else {
        text.to_string()
    };
    if text.is_empty() {
        eprintln!("[错误] 未指定路径且无法自动检测，请用 --path 指定客户端目录。");
        return Err(2);
    }
    let info = inspect_install(&text);
    if !info.available() {
        eprintln!("[错误] {text} 不是可改写的 GitHub Desktop 安装。");
        for error in &info.errors {
            eprintln!("  · {error}");
        }
        if info.layout == "asar" {
            eprintln!("  · 该安装以 app.asar 发布，当前版本不支持直接改写。");
        }
        return Err(2);
    }
    Ok(info.appdir.unwrap_or(text))
}

fn resolve_version(version: Option<&str>) -> Result<String, i32> {
    let versions = list_versions();
    if versions.is_empty() {
        eprintln!("[错误] 未找到任何汉化版本。");
        return Err(2);
    }
    if let Some(version) = version.filter(|v| !v.is_empty()) {
        if !versions.iter().any(|v| v == version) {
            eprintln!(
                "[错误] 版本 {version} 不存在，可用：{}",
                versions.join(", ")
            );
            return Err(2);
        }
        return Ok(version.to_string());
    }
    Ok(versions[0].clone())
}

fn cmd_locate(path: Option<&str>) -> u8 {
    let Some(found) = locate(path) else {
        println!("（未检测到 GitHub Desktop 安装目录）");
        return 1;
    };
    println!("{found}");
    let info = inspect_install(&found);
    eprintln!(
        "版本：{}（{}）｜布局：{}｜便携版：{}",
        info.version.as_deref().unwrap_or("未知"),
        info.version_source.as_deref().unwrap_or("无法识别"),
        info.layout,
        if info.portable { "是" } else { "否" }
    );
    0
}

fn cmd_versions() -> u8 {
    let pairs = list_version_sources();
    if pairs.is_empty() {
        println!("（未找到任何汉化版本）");
        return 1;
    }
    let builtin = pairs.iter().filter(|(_, s)| s == "内置").count();
    println!(
        "可用汉化版本（共 {} 个，内置 {} 个，最新在前）：",
        pairs.len(),
        builtin
    );
    for (version, source) in pairs {
        if source == "本地" {
            println!("  {version}  （本地）");
        } else {
            println!("  {version}");
        }
    }
    0
}

fn cmd_apply(path: Option<&str>, version: Option<&str>, allow_mismatch: bool) -> u8 {
    let Ok(appdir) = resolve_path(path) else {
        return 2;
    };
    let Ok(version) = resolve_version(version) else {
        return 2;
    };
    let result = apply_version(&appdir, &version, allow_mismatch);
    result.emit(|line| println!("{line}"));
    if result.ok {
        0
    } else {
        1
    }
}

fn cmd_restore(path: Option<&str>) -> u8 {
    let Ok(appdir) = resolve_path(path) else {
        return 2;
    };
    let result = restore(&appdir);
    result.emit(|line| println!("{line}"));
    if result.ok {
        0
    } else {
        1
    }
}

fn cmd_update(path: Option<&str>, disable: bool, enable: bool) -> u8 {
    let appdir = if path.is_some() {
        match resolve_path(path) {
            Ok(p) => Some(p),
            Err(code) => return code as u8,
        }
    } else {
        None
    };
    if disable {
        let result = set_auto_update_disabled(true, appdir.as_deref());
        result.emit(|line| println!("{line}"));
        return if result.ok { 0 } else { 1 };
    }
    if enable {
        let result = set_auto_update_disabled(false, appdir.as_deref());
        result.emit(|line| println!("{line}"));
        return if result.ok { 0 } else { 1 };
    }
    let state = update_state(appdir.as_deref());
    let label = match state
        .get("state")
        .and_then(|v| v.as_str())
        .unwrap_or("missing")
    {
        "enabled" => "已允许（可自动更新）",
        "disabled" => "已禁用（禁止自动更新）",
        "inconsistent" => "状态异常（Update.exe 与 .disabled 同时存在）",
        _ => "未检测到更新器",
    };
    println!("自动更新状态：{label}");
    if let Some(root) = state.get("deploy_root").and_then(|v| v.as_str()) {
        eprintln!("更新器目录：{root}");
    }
    let code = state
        .get("state")
        .and_then(|v| v.as_str())
        .unwrap_or("missing");
    if code == "enabled" || code == "disabled" {
        0
    } else {
        1
    }
}

fn cmd_import(source: &str, version: Option<&str>) -> u8 {
    let result = import_local_dictionary(source, version);
    result.emit(|line| println!("{line}"));
    if result.ok {
        if let Some(version) = result.data.get("version").and_then(|v| v.as_str()) {
            if let Some(target) = result.data.get("target").and_then(|v| v.as_str()) {
                println!("已导入汉化版本 {version} -> {target}");
            }
        }
        0
    } else {
        1
    }
}

fn cmd_copilot(args: &CopilotArgs) -> u8 {
    let prompt_result: Result<String, String> = if let Some(file) = &args.file {
        match fs::read(Path::new(file)) {
            Ok(bytes) => {
                let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
                match String::from_utf8(bytes.to_vec()) {
                    Ok(text) => Ok(text),
                    Err(error) => Err(format!("读取提示词文件失败：{error}")),
                }
            }
            Err(error) => Err(format!("读取提示词文件失败：{error}")),
        }
    } else if args.preset {
        Ok(DEFAULT_COMMIT_INSTRUCTIONS.to_string())
    } else if args.clear {
        Ok(String::new())
    } else {
        // Show mode.
        match load_global_commit_instructions() {
            Ok(current) => {
                eprintln!("全局指令文件：{}", current.path);
                let status = if !current.prompt.is_empty() {
                    "已设置本工具管理的提交说明提示词"
                } else if current.exists {
                    "文件已存在，尚未设置本工具管理的提示词"
                } else {
                    "文件尚不存在，尚未设置本工具管理的提示词"
                };
                eprintln!("状态：{status}");
                if !current.other_instructions.trim().is_empty() {
                    eprintln!("文件还包含其他全局指令，保存时会保留。");
                }
                print!("{}", current.prompt);
                if !current.prompt.is_empty() && !current.prompt.ends_with('\n') {
                    println!();
                }
                return 0;
            }
            Err(error) => {
                eprintln!("[错误] 无法读取或保存全局 Copilot 提示词：{error}");
                return 1;
            }
        }
    };
    let prompt = match prompt_result {
        Ok(prompt) => prompt,
        Err(error) => {
            eprintln!("[错误] 无法读取或保存全局 Copilot 提示词：{error}");
            return 1;
        }
    };
    match save_global_commit_instructions(&prompt, None) {
        Ok(result) => {
            let action = if prompt.trim().is_empty() {
                "已清除受管提示词"
            } else if result.changed {
                "已保存受管提示词"
            } else {
                "内容未变化"
            };
            eprintln!("{action}：{}", result.path);
            if let Some(backup) = result.backup_path {
                eprintln!("原文件备份：{backup}");
            }
            0
        }
        Err(error) => {
            eprintln!("[错误] 无法读取或保存全局 Copilot 提示词：{error}");
            1
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let code = match &cli.command {
        Commands::Locate { path } => cmd_locate(path.as_deref()),
        Commands::Versions => cmd_versions(),
        Commands::Apply {
            path,
            version,
            allow_mismatch,
        } => cmd_apply(path.as_deref(), version.as_deref(), *allow_mismatch),
        Commands::Restore { path } => cmd_restore(path.as_deref()),
        Commands::Update {
            path,
            disable,
            enable,
            status: _,
        } => cmd_update(path.as_deref(), *disable, *enable),
        Commands::Import { source, version } => cmd_import(source, version.as_deref()),
        Commands::Copilot(args) => cmd_copilot(args),
    };
    let _ = std::io::stdout().flush();
    ExitCode::from(code)
}
