#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod glass;
mod storage;
mod theme;
mod window;

use eframe::egui::{
    self, Align, Color32, CornerRadius, FontFamily, FontId, Layout, RichText, ScrollArea, Stroke,
    TextEdit, Ui,
};
use gdzh_core::copilot::{
    load_global_commit_instructions, save_global_commit_instructions, DEFAULT_COMMIT_INSTRUCTIONS,
};
use gdzh_core::{
    apply_version, import_local_dictionary, inspect_install, list_version_sources, list_versions,
    locate, restore, set_auto_update_disabled, update_state, validate_dictionaries, InstallInfo,
    OperationResult,
};
use glass::MaterialState;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use theme::{palette, semibold_family, Palette};
use window::LaunchLayout;

const PROJECT_URL: &str = "https://github.com/heylumen/github-desktop-zh";
const DICT_URL: &str = "https://github.com/743859910/GitHub_Desktop_Simplified_Chinese";

/// 状态栏默认文案（02 §5.3）
const STATUS_IDLE: &str = "等待操作 · 尚未选择客户端";
/// 路径被手工编辑后的行内提示（02 T1-E / W-13）
const PATH_DIRTY_HINT: &str = "路径已修改，按 Enter 或点击「检测」重新识别";
/// 状态栏的"待检测"短句
const PATH_DIRTY_STATUS: &str = "路径已修改，等待重新检测";

// 尺寸常量（01 §4.5 / §6）
const TITLEBAR_H: f32 = 40.0;
const WINBTN_SIZE: egui::Vec2 = egui::vec2(46.0, 32.0);
const STATUS_H: f32 = 28.0;
const NAV_ITEM_H: f32 = 36.0;
const CONTROL_H: f32 = 32.0;
const RADIUS_CONTROL: u8 = 4;
const RADIUS_PANEL: u8 = 8;
const FOCUS_RING: f32 = 2.0;
/// 版本选择器分段形态阈值（02 Q8：`≤4` 分段，`≥5` 下拉）
const SEGMENTED_VERSION_LIMIT: usize = 4;
/// 最小窗口 720×460（01 §4.6.1 / 02 Q13，替换原 780×540）
const MIN_WINDOW: [f32; 2] = [720.0, 460.0];
/// 默认窗口 1000×680
const DEFAULT_WINDOW: [f32; 2] = [1000.0, 680.0];
/// 启动定位的安全边距（每侧逻辑像素；两侧合计 8，与 01 §4.6.1 一致）
const LAUNCH_MARGIN: f32 = window::LAUNCH_MARGIN;
/// 工程兜底尺寸：工作区比 720×460 还小时最小尺寸随之降低的下限（01 §4.6.1）
const ENGINE_FLOOR: [f32; 2] = window::ENGINE_FLOOR;
/// 首帧后复核居中：窗口中心偏离工作区中心超过该逻辑像素数才纠正（2s 内最多 20 次）
const CENTER_TOLERANCE: f32 = 2.0;
const CENTER_PROBE_ATTEMPTS: u8 = 20;
/// 内容列的最大宽度（逻辑像素）：宽版行 = 168 标签列 + ≤720 控件（01 §4.6.2），
/// 超过这个宽度后余量留白（内容左对齐、不居中），输入框与井不再无限拉长。
const MAX_CONTENT_WIDTH: f32 = 920.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Home,
    Dictionary,
    Copilot,
    About,
}

#[derive(Clone, Copy)]
enum BadgeKind {
    Success,
    Warn,
    Neutral,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ButtonKind {
    Primary,
    Secondary,
    Ghost,
    Danger,
    /// 危险实心：**仅**二次确认弹层里的确认按钮（01 §6.5）
    DangerSolid,
}

/// InfoBar 语义（02 §5.1 / 01 S4）：只有危险 / 警告 / 中性三种，不引入多余色相。
///
/// 当前界面里实际出现的是 `Danger`（阻断）与 `Warn`（风险）；`Neutral` 保留为语义完整性
/// （单测覆盖），不额外引入色相（中性色取自 `surface.well` + `text.secondary`）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(dead_code)]
enum InfoTone {
    Danger,
    Warn,
    Neutral,
}

impl InfoTone {
    /// 形状编码（不仅是颜色）：危险用 `✕`、警告用 `⚠`、中性用 `·`。
    fn glyph(self) -> &'static str {
        match self {
            Self::Danger => "✕",
            Self::Warn => "⚠",
            Self::Neutral => "·",
        }
    }
}

/// 一条 InfoBar 的内容（标题 + 说明），由纯函数产出，便于单测。
#[derive(Clone, PartialEq, Eq, Debug)]
struct InfoSpec {
    tone: InfoTone,
    title: String,
    body: String,
}

impl InfoSpec {
    fn new(tone: InfoTone, title: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            tone,
            title: title.into(),
            body: body.into(),
        }
    }
}

/// 确认弹层种类（02 §6.5 / T5；全应用只有这两个）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ConfirmKind {
    /// 禁用自动更新（会阻断安全更新）
    DisableUpdate,
    /// 关闭窗口时存在未保存的 Copilot 草稿
    CloseUnsaved,
}

/// 确认弹层状态。
struct Confirm {
    kind: ConfirmKind,
    /// 下一次绘制时把焦点放到弹层的初始按钮上
    needs_focus: bool,
    /// 弹层内的失败原因（例如「保存并关闭」失败）——失败不关闭窗口
    error: Option<String>,
    /// 禁用自动更新弹层里展示的目标安装路径
    target: String,
    /// 弹层打开前的焦点，关闭后归还（02 §7.2）
    focus_return: Option<egui::Id>,
}

/// 用户对确认弹层的选择。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ConfirmAction {
    Cancel,
    DisableUpdate,
    DiscardAndClose,
    SaveAndClose,
}

/// 关闭弹层动作的纯状态转移：`(是否复位草稿, 是否发送关闭)`。
///
/// 两个关闭分支都必须先清掉弹层状态，否则下一帧 `handle_close_request`
/// 仍会因 `confirm` 存在（或草稿未复位）而发 `CancelClose`，窗口关不掉。
fn confirm_close_transition(action: ConfirmAction) -> (bool, bool) {
    match action {
        ConfirmAction::DiscardAndClose => (true, true),
        ConfirmAction::SaveAndClose => (false, true),
        ConfirmAction::Cancel | ConfirmAction::DisableUpdate => (false, false),
    }
}

/// 关闭请求是否需要拦截：弹层打开或 Copilot 草稿未保存。
fn close_request_blocked(confirm_open: bool, has_unsaved_draft: bool) -> bool {
    confirm_open || has_unsaved_draft
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WinButton {
    Minimize,
    /// 参数为「当前是否已最大化」，用于切换图标与可访问名
    ToggleMaximize(bool),
    Close,
}

#[derive(Default)]
struct CopilotState {
    path: String,
    draft: String,
    other: String,
    revision: Option<String>,
    loaded_prompt: String,
    status: String,
}

/// `main()` 在创建窗口前算好的材质结论与启动几何。
struct Startup {
    material: MaterialState,
    reason: String,
    /// 是否允许创建支持逐像素透明的窗口（只有 Win11 22H2+ 为真）
    transparent: bool,
    /// 启动窗口几何（主屏工作区居中；读不到工作区时 `fallback == true`）
    layout: LaunchLayout,
}

struct App {
    page: Page,
    logo_texture: Option<egui::TextureHandle>,
    dark: bool,
    high_contrast: bool,
    material: MaterialState,
    material_reason: String,
    /// 窗口是否具备透明能力（Win11 22H2+）；为假时永不调用 DWM、永不进入 Acrylic
    transparent_capable: bool,
    hwnd: Option<isize>,
    /// 已经成功写入 DWM 的背景（`None` = 还没写过）
    backdrop: Option<MaterialState>,
    /// DWM 调用失败后不再重试 Acrylic（不降级到 WCA / WinAppSDK）
    acrylic_unavailable: bool,
    last_policy_check: f64,
    install_path: String,
    /// 上一次"检测"实际检查的路径（规范化后）；输入框内容与它不一致即视为脏（W-13）
    detected_path: Option<String>,
    path_dirty_reported: bool,
    path_reveal_full: bool,
    path_edit_reveal: bool,
    info: Option<InstallInfo>,
    versions: Vec<(String, String)>,
    selected_version: Option<String>,
    log_lines: Vec<String>,
    status: String,
    dict_check_lines: Vec<String>,
    copilot: CopilotState,
    copilot_show_other: bool,
    saved_last_path: Option<String>,
    /// 启动几何（工作区居中）：用于首帧后复核与日志
    layout: LaunchLayout,
    /// 启动居中复核的起点时间（秒）；0 表示尚未开始
    center_started: f64,
    /// 首帧后复核居中的剩余探测次数
    center_probe: u8,
    /// 缓存当前安装的自动更新状态（避免每帧读目录/package.json）
    update_state_text: String,
    /// 确认弹层（同一时刻最多一个）
    confirm: Option<Confirm>,
    /// 拖入文件悬停时显示的路径末段（02 T1-D / A2）
    drag_hover: Option<String>,
    /// 是否已给顶层窗口装上 WM_NCHITTEST 子类（拖动/缩放命中）
    chrome_installed: bool,
}

/// 路径输入的规范化（与 `inspect_current` 使用同一套规则）。
fn normalize_path_input(raw: &str) -> &str {
    raw.trim().trim_matches('"')
}

/// **纯逻辑**：输入框内容是否已经偏离上次检测的路径（W-13）。
///
/// `detected = None` 表示还没有任何检测结论 —— 此时不需要"脏"标记，界面本来就是
/// `未检测`（徽标中性、主按钮禁用）。
fn path_is_dirty(detected: Option<&str>, current: &str) -> bool {
    match detected {
        Some(detected) => detected != normalize_path_input(current),
        None => false,
    }
}

/// 失败状态在状态栏给使用者的中文结论；内部 `result.code` 只留在日志/调试层。
fn failure_status_message(code: &str) -> &'static str {
    match code {
        "version_mismatch" => "未写入：客户端版本与字典不一致",
        "target_missing" => "未写入：客户端文件不完整",
        "appdir_missing" => "未写入：未找到客户端目录",
        "dictionary_missing" => "未写入：未找到对应字典",
        "dictionary_incomplete" => "未写入：字典文件不完整",
        "dictionary_missing_or_invalid" => "未写入：字典文件不可用",
        "read_failed" => "操作已中止：无法读取文件",
        "apply_failed" => "应用未完成，详情见下方操作记录",
        "restore_failed" => "还原未完成，详情见下方操作记录",
        "no_backup" => "未执行还原：未找到备份",
        "backup_incomplete" => "未执行还原：备份不完整",
        "unsupported_install" => "当前目录不支持直接修改",
        "update_missing" => "未找到自动更新程序",
        "update_inconsistent" => "更新文件状态不一致，请先确认保留哪一项",
        "update_failed" | "update_not_persisted" => "未能修改自动更新设置",
        "dictionary_import_failed" => "导入未完成，详情见下方操作记录",
        "source_invalid" => "未能导入：请选择包含成对文件的文件夹",
        "version_unknown" => "未能导入：请把文件夹重命名为版本号后再试",
        "version_conflict" => "未能导入：文件内容与所选版本不一致",
        "manifest_missing" => "字典清单缺失，未执行校验",
        "manifest_invalid" => "字典清单无法读取，未执行校验",
        "dictionary_mismatch" => "部分内置字典校验未通过",
        _ => "操作未完成，详情见下方操作记录",
    }
}

/// 替换 Windows 路径中 `Users\<name>` 的用户名段，保留其它目录结构。
fn replace_user_segment(input: &str, replacement: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let markers = ["\\users\\", "/users/"];
    let mut cursor = 0usize;
    let mut out = String::with_capacity(input.len());
    while cursor < input.len() {
        let mut found = None;
        for marker in markers {
            if let Some(rel) = lower[cursor..].find(marker) {
                let pos = cursor + rel;
                if found.is_none_or(|(best, _)| pos < best) {
                    found = Some((pos, marker));
                }
            }
        }
        let Some((pos, marker)) = found else {
            out.push_str(&input[cursor..]);
            break;
        };
        let seg_start = pos + marker.len();
        out.push_str(&input[cursor..seg_start]);
        let rest = &input[seg_start..];
        let seg_len = rest.find(['\\', '/']).unwrap_or(rest.len());
        if seg_len > 0 {
            out.push_str(replacement);
        }
        cursor = seg_start + seg_len;
    }
    out
}

fn shorten_middle(text: &str, max_chars: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars || max_chars < 8 {
        return text.to_string();
    }
    let keep = (max_chars - 1) / 2;
    let head: String = chars[..keep].iter().collect();
    let tail: String = chars[chars.len() - keep..].iter().collect();
    format!("{head}…{tail}")
}

/// 非编辑状态展示路径时默认隐去 Windows 用户名。
fn mask_user_path(path: &str) -> String {
    shorten_middle(&replace_user_segment(path, "…"), 88)
}

/// 复制操作记录时默认把用户名替换成占位文本。
fn redact_user_paths(text: &str) -> String {
    replace_user_segment(text, "<本机用户>")
}

fn other_instructions_summary(other: &str) -> String {
    format!("已保留其他全局指令（共 {} 行）", other.lines().count())
}

/// **纯逻辑**：主按钮"应用汉化"是否可用（02 T2 前置清单的 UI 侧子集）。
fn apply_allowed(
    dirty: bool,
    info_available: bool,
    version_matched: bool,
    selected_in_catalog: bool,
) -> bool {
    !dirty && info_available && version_matched && selected_in_catalog
}

/// **纯逻辑**：左侧导航宽度三档（01 §4.6.2），只按逻辑宽度判定。
fn nav_width(screen_width: f32) -> f32 {
    if screen_width >= 900.0 {
        208.0
    } else if screen_width >= 720.0 {
        192.0
    } else {
        148.0
    }
}

/// 内容层度量（按**逻辑**尺寸查表，01 §4.6.2）。宽度档只管横向、高度档只管纵向。
#[derive(Clone, Copy, Debug, PartialEq)]
struct Metrics {
    /// 内容层横向内边距（宽版 24 / 中版 20 / 兜底 16）
    pad_x: f32,
    /// 内容层纵向内边距（20 / 16 / 12 / 12）
    pad_y: f32,
    /// 页头下边距（20 / 16 / 12 / 12）
    header_gap: f32,
    /// 章节间距（24 / 20 / 16 / 16）
    section_gap: f32,
    /// 井的最大高度（160 / 140 / 120 / 100）
    well_height: f32,
}

fn metrics(screen_w: f32, screen_h: f32) -> Metrics {
    let pad_x = if screen_w >= 900.0 {
        24.0
    } else if screen_w >= 720.0 {
        20.0
    } else {
        16.0
    };
    let (pad_y, header_gap, section_gap, well_height) = if screen_h >= 600.0 {
        (20.0, 20.0, 24.0, 160.0)
    } else if screen_h >= 520.0 {
        (16.0, 16.0, 20.0, 140.0)
    } else if screen_h >= 380.0 {
        (12.0, 12.0, 16.0, 120.0)
    } else {
        (12.0, 12.0, 16.0, 100.0)
    };
    Metrics {
        pad_x,
        pad_y,
        header_gap,
        section_gap,
        well_height,
    }
}

/// 首页（汉化）页头 InfoBar 的判定（02 §4.1 状态矩阵）。**纯函数**，便于单测。
///
/// 同一时刻最多一条：阻断类（danger）优先于风险类（warn）；正常匹配时**不出现**。
#[allow(clippy::too_many_arguments)]
fn home_info_bar(
    dirty: bool,
    // 已检测到但不可改写时的布局（`Some("asar")` / `Some("incomplete")`，其余为 `None`）
    blocked_layout: Option<&str>,
    // 不可改写的具体原因（缺哪些文件 / 为什么）
    blocked_reason: &str,
    // 已检测到的客户端版本
    client_version: Option<&str>,
    selected_version: Option<&str>,
    // 所选版本是否来自本地导入字典（与内置同名时会覆盖内置）
    selected_is_local: bool,
    versions_empty: bool,
    // 字典里是否已有客户端对应版本的汉化
    client_version_in_catalog: bool,
) -> Option<InfoSpec> {
    if dirty {
        return Some(InfoSpec::new(
            InfoTone::Warn,
            "路径已修改，等待重新检测",
            PATH_DIRTY_HINT,
        ));
    }
    if let Some(layout) = blocked_layout {
        let reason = if blocked_reason.is_empty() {
            if layout == "asar" {
                "该便携版以 app.asar 单包发布，本工具不支持直接改写。请改用官方安装版或解包版。"
            } else {
                "安装目录缺少 main.js 或 renderer.js。为保持两个文件一致，不会写入任何文件。"
            }
        } else {
            blocked_reason
        };
        return Some(InfoSpec::new(InfoTone::Danger, "当前安装不能写入", reason));
    }
    if versions_empty {
        return Some(InfoSpec::new(
            InfoTone::Warn,
            "还没有可用字典",
            "到「字典」页导入包含 main.js 与 renderer.js 的目录。",
        ));
    }
    match (client_version, selected_version) {
        // 匹配：内置字典直接放行；本地字典给出显式来源提示（不阻断但需用户确认可信）
        (Some(client), Some(selected)) if client == selected => {
            if selected_is_local {
                Some(InfoSpec::new(
                    InfoTone::Warn,
                    "将使用本地导入的字典",
                    "所选版本来自本地字典，本工具无法确认其来源；请确认文件可信后再应用。"
                        .to_string(),
                ))
            } else {
                None
            }
        }
        (Some(client), Some(selected)) => {
            if client_version_in_catalog {
                Some(InfoSpec::new(
                    InfoTone::Danger,
                    "版本不匹配",
                    format!(
                        "客户端 {client}，所选字典 {selected}。为避免客户端无法启动，未写入任何文件。请把版本切换到 {client} 后再应用。"
                    ),
                ))
            } else {
                Some(InfoSpec::new(
                    InfoTone::Warn,
                    format!("缺少客户端 {client} 的字典"),
                    format!(
                        "客户端 {client} 与所选字典 {selected} 不一致，不会写入任何文件。到「字典」页导入 {client} 汉化包。"
                    ),
                ))
            }
        }
        // 版本未知：由章节内行内说明承担，不占用 InfoBar（02 §4.1）
        (None, _) => None,
        // 没有选中版本（版本列表为空已被上面的分支覆盖）→ 提示导入
        (Some(_), None) => Some(InfoSpec::new(
            InfoTone::Warn,
            "还没有可用字典",
            "到「字典」页导入包含 main.js 与 renderer.js 的目录。",
        )),
    }
}

/// 字典页：是否存在本地来源的字典（存在即提示来源未验证）。
fn dictionary_has_local_source(versions: &[(String, String)]) -> bool {
    versions.iter().any(|(_, source)| source == "本地")
}

/// Copilot 页：全局指令文件是否处于「读不出 / 存不进」状态（02 §5.1 阻断类）。
fn copilot_status_blocked(status: &str) -> bool {
    status.starts_with("读取失败") || status.starts_with("保存失败")
}

fn semibold(size: f32) -> FontId {
    FontId::new(size, semibold_family())
}

fn strong_text(text: &str, size: f32, color: Color32) -> RichText {
    RichText::new(text).font(semibold(size)).color(color)
}

/// 常规文本：显式给字号与颜色，避免全局 `override_text_color`（01 §2.3）。
fn text(text: &str, size: f32, color: Color32) -> RichText {
    RichText::new(text)
        .font(FontId::proportional(size))
        .color(color)
}

fn layout_galley(ui: &Ui, content: &str, font: FontId, color: Color32) -> Arc<egui::Galley> {
    ui.painter().layout_no_wrap(content.to_owned(), font, color)
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    // 常规 CJK 字面：只加载第一个可用文件（整份读入，避免重复 IO）。
    let mut cjk_name: Option<String> = None;
    for (name, path) in [
        ("cjk-msyh", "C:/Windows/Fonts/msyh.ttc"),
        ("cjk-simhei", "C:/Windows/Fonts/simhei.ttf"),
        ("cjk-simsun", "C:/Windows/Fonts/simsun.ttc"),
    ] {
        if let Ok(bytes) = fs::read(path) {
            fonts.font_data.insert(
                name.to_string(),
                Arc::new(egui::FontData::from_owned(bytes)),
            );
            for family in [FontFamily::Proportional, FontFamily::Monospace] {
                fonts
                    .families
                    .entry(family)
                    .or_default()
                    .insert(0, name.to_string());
            }
            cjk_name = Some(name.to_string());
            break;
        }
    }

    // 半粗体家族：egui 的 `RichText::strong()` 只换颜色、不切字形，所以要真正的粗体槽位
    // 只能靠自定义 FontFamily。缺字体时该家族退化为 Proportional，不会缺字。
    let mut semibold_chain: Vec<String> = Vec::new();
    for (name, path) in [
        ("semibold-latin", "C:/Windows/Fonts/seguisb.ttf"),
        ("semibold-cjk", "C:/Windows/Fonts/msyhbd.ttc"),
    ] {
        if let Ok(bytes) = fs::read(path) {
            fonts.font_data.insert(
                name.to_string(),
                Arc::new(egui::FontData::from_owned(bytes)),
            );
            semibold_chain.push(name.to_string());
        }
    }
    if let Some(name) = &cjk_name {
        semibold_chain.push(name.clone());
    }
    let proportional_fallback: Vec<String> = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for name in proportional_fallback {
        if !semibold_chain.contains(&name) {
            semibold_chain.push(name);
        }
    }
    fonts.families.insert(semibold_family(), semibold_chain);

    ctx.set_fonts(fonts);
}

/// 从实现了 `HasWindowHandle` 的对象（`CreationContext` / `Frame`）取 Win32 HWND。
/// 从嵌入的原版 ICO 解码最大帧 RGBA（窗口原生图标与标题栏共用）。
fn decode_app_icon() -> Option<egui::IconData> {
    let rgba = image::load_from_memory_with_format(
        include_bytes!("../assets/icon.ico"),
        image::ImageFormat::Ico,
    )
    .ok()?
    .into_rgba8();
    let (width, height) = rgba.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    Some(egui::IconData {
        rgba: rgba.into_raw(),
        width,
        height,
    })
}

fn hwnd_of<T: raw_window_handle::HasWindowHandle + ?Sized>(source: &T) -> Option<isize> {
    let handle = source.window_handle().ok()?;
    match handle.as_raw() {
        raw_window_handle::RawWindowHandle::Win32(win32) => Some(win32.hwnd.get()),
        _ => None,
    }
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, startup: Startup) -> Self {
        install_fonts(&cc.egui_ctx);
        let system_dark = cc
            .egui_ctx
            .system_theme()
            .map(|t| t == egui::Theme::Dark)
            .unwrap_or(false);
        let high_contrast = glass::read_high_contrast();
        theme::apply_theme(&cc.egui_ctx, system_dark, high_contrast, startup.material);
        let settings = storage::load_settings();
        let saved_last_path = settings.last_install_path.clone();
        let logo_texture = decode_app_icon().map(|icon| {
            let color_image = egui::ColorImage::from_rgba_unmultiplied(
                [icon.width as usize, icon.height as usize],
                &icon.rgba,
            );
            cc.egui_ctx
                .load_texture("gdzh-app-logo", color_image, egui::TextureOptions::LINEAR)
        });
        let mut app = Self {
            page: Page::Home,
            logo_texture,
            dark: system_dark,
            high_contrast,
            material: startup.material,
            material_reason: startup.reason.clone(),
            transparent_capable: startup.transparent,
            hwnd: hwnd_of(cc),
            backdrop: None,
            acrylic_unavailable: false,
            last_policy_check: 0.0,
            install_path: settings.last_install_path.unwrap_or_default(),
            detected_path: None,
            path_dirty_reported: false,
            path_reveal_full: false,
            path_edit_reveal: false,
            info: None,
            versions: Vec::new(),
            selected_version: None,
            log_lines: Vec::new(),
            status: String::new(),
            dict_check_lines: Vec::new(),
            copilot: CopilotState::default(),
            copilot_show_other: false,
            saved_last_path,
            layout: startup.layout,
            center_started: 0.0,
            center_probe: if startup.layout.fallback {
                0
            } else {
                CENTER_PROBE_ATTEMPTS
            },
            update_state_text: "missing".to_string(),
            confirm: None,
            drag_hover: None,
            chrome_installed: false,
        };
        app.install_window_chrome();
        app.refresh_versions();
        app.detect_initial();
        app.refresh_update_state();
        app.refresh_copilot();
        app.log("工具已启动；本工具默认不发起网络请求。");
        let material_line = format!(
            "界面材质：{}（{}）",
            app.material.label(),
            app.material_reason
        );
        storage::append_log(&format!("技术详情：{material_line}"));
        let material_user = match app.material {
            MaterialState::Solids => "界面背景：纯色（未启用透明效果）",
            MaterialState::Acrylic => "界面背景：半透明效果",
        };
        app.log(material_user);
        // 屏幕/窗口几何仅写入本地技术日志，不放在首页操作记录里供整段复制。
        storage::append_log(&startup.layout.log_line());
        app
    }

    fn palette(&self) -> Palette {
        palette(self.dark, self.high_contrast, self.material)
    }

    /// 输入框是否已经偏离上次检测路径（W-13）。
    fn path_is_dirty(&self) -> bool {
        path_is_dirty(self.detected_path.as_deref(), &self.install_path)
    }

    /// 只有"路径未被编辑"时检测结论才有效；否则视为未检测。
    fn active_info(&self) -> Option<&InstallInfo> {
        if self.path_is_dirty() {
            None
        } else {
            self.info.as_ref()
        }
    }

    /// 给无边框顶层窗口装 `WM_NCHITTEST` 子类：标题栏可拖动、四边四角可缩放
    /// （winit 的 `decorations(false)` 会把整块窗口都变成客户区，默认只能点不能拖）。
    fn install_window_chrome(&mut self) {
        if self.chrome_installed {
            return;
        }
        let Some(hwnd) = self.hwnd else {
            return;
        };
        if window::install_hit_test(hwnd) {
            self.chrome_installed = true;
            self.log("窗口边框：标题栏拖动 + 四边四角缩放（WM_NCHITTEST 子类）已启用");
        }
    }

    // ---- 首帧后复核居中（不同 DPI 下 winit 逻辑→物理取整可能偏 1px；只在启动后 2s 内做） ----

    fn probe_centering(&mut self, ctx: &egui::Context) {
        if self.center_probe == 0 {
            return;
        }
        let now = ctx.input(|i| i.time);
        if self.center_started <= 0.0 {
            self.center_started = now;
        }
        // 启动后约 2 秒内复核（按真实时间门控，避免高帧率下提前耗尽次数）。
        if now - self.center_started > 2.0 {
            self.center_probe = 0;
            return;
        }
        // 用户一旦动了鼠标/键盘，立即停止复核，绝不与用户抢窗口位置。
        if ctx.input(|i| i.pointer.any_down() || i.key_pressed(egui::Key::Escape)) {
            self.center_probe = 0;
            return;
        }
        if ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
            self.center_probe = 0;
            return;
        }
        if let Some(outer) = ctx.input(|i| i.viewport().outer_rect) {
            let center = [outer.center().x, outer.center().y];
            if let Some(_target) = self.layout.correction(center, CENTER_TOLERANCE) {
                self.log(format!(
                    "居中复核：窗口中心 ({:.0},{:.0}) 偏离工作区中心 ({:.0},{:.0})，重新定位到 ({:.0},{:.0})",
                    center[0],
                    center[1],
                    self.layout.work_center()[0],
                    self.layout.work_center()[1],
                    self.layout.position[0],
                    self.layout.position[1]
                ));
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
                    self.layout.position[0],
                    self.layout.position[1],
                )));
            }
        }
        self.center_probe = self.center_probe.saturating_sub(1);
        ctx.request_repaint_after(Duration::from_millis(120));
    }

    // ---- 拖入悬停（热区 = 整个内容层；02 T1-D / A2） ----

    fn update_drag_hover(&mut self, ctx: &egui::Context) {
        let hovered = ctx.input(|i| {
            i.raw
                .hovered_files
                .first()
                .and_then(|file| file.path.as_ref())
                .map(|path| {
                    path.file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.to_string_lossy().into_owned())
                })
        });
        self.drag_hover = hovered;
    }

    // ---- 确认弹层 ----

    fn has_unsaved_copilot_draft(&self) -> bool {
        self.copilot.draft != self.copilot.loaded_prompt
    }

    fn open_confirm(&mut self, ctx: &egui::Context, kind: ConfirmKind) {
        if self.confirm.is_some() {
            return;
        }
        let target = match kind {
            ConfirmKind::DisableUpdate => self
                .active_info()
                .and_then(|info| info.appdir.as_deref().map(mask_user_path))
                .unwrap_or_else(|| "当前未识别到可改写的安装".to_string()),
            ConfirmKind::CloseUnsaved => String::new(),
        };
        self.confirm = Some(Confirm {
            kind,
            needs_focus: true,
            error: None,
            target,
            focus_return: ctx.memory(|m| m.focused()),
        });
    }

    fn close_confirm(&mut self, ctx: &egui::Context) {
        if let Some(confirm) = self.confirm.take() {
            if let Some(id) = confirm.focus_return {
                ctx.memory_mut(|m| m.request_focus(id));
            }
        }
    }

    /// 标题栏关闭按钮 / Alt+F4 的统一入口（02 §6.5）：有未保存草稿先确认，否则直接关。
    fn request_close(&mut self, ctx: &egui::Context) {
        if self.has_unsaved_copilot_draft() {
            self.open_confirm(ctx, ConfirmKind::CloseUnsaved);
        } else {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// 系统发来的关闭请求（Alt+F4 / 任务栏关闭）：把窗口关掉之前先拦一次。
    fn handle_close_request(&mut self, ctx: &egui::Context) {
        if !ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        if close_request_blocked(self.confirm.is_some(), self.has_unsaved_copilot_draft()) {
            // 取消这次关闭请求：弹层继续，草稿不丢。
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.confirm.is_none() {
                self.open_confirm(ctx, ConfirmKind::CloseUnsaved);
            }
        }
    }

    fn show_confirm(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(confirm) = self.confirm.as_ref() else {
            return;
        };
        let kind = confirm.kind;
        let target = confirm.target.clone();
        let error = confirm.error.clone();
        let needs_focus = confirm.needs_focus;
        let mut action: Option<ConfirmAction> = None;

        let frame = egui::Frame::new()
            .fill(p.popup)
            .stroke(Stroke::new(1.0, p.stroke_control))
            .corner_radius(RADIUS_PANEL)
            .inner_margin(egui::Margin::symmetric(16, 16));
        let (title, body) = match kind {
            ConfirmKind::DisableUpdate => (
                "禁用自动更新？".to_string(),
                format!(
                    "将改名：{target} 下的 Update.exe。GitHub Desktop 之后不会自动更新，也会同时错过安全更新。随时可以在本页重新允许。"
                ),
            ),
            ConfirmKind::CloseUnsaved => (
                "有未保存的提示词修改".to_string(),
                "关闭前保存到全局指令文件吗？选择「放弃并关闭」后，未保存的修改会丢失。".to_string(),
            ),
        };

        let modal = egui::Modal::new(egui::Id::unique("gdzh_confirm"))
            .frame(frame)
            .show(ctx, |ui| {
                let screen_w = ui.ctx().content_rect().width();
                ui.set_width((screen_w - 32.0).clamp(240.0, 440.0));
                ui.label(strong_text(&title, 14.0, p.text_primary));
                ui.add_space(8.0);
                ui.add(egui::Label::new(text(&body, 13.0, p.text_primary)).wrap());
                if let Some(error) = &error {
                    ui.add_space(8.0);
                    info_bar(
                        ui,
                        p,
                        InfoSpec::new(InfoTone::Danger, "操作未完成", error.clone()),
                    );
                }
                ui.add_space(16.0);
                ui.horizontal_wrapped(|ui| match kind {
                    ConfirmKind::DisableUpdate => {
                        let cancel = button_labeled(
                            ui,
                            p,
                            "取消",
                            ButtonKind::Secondary,
                            true,
                            "取消，保持自动更新允许",
                        );
                        if needs_focus {
                            cancel.request_focus();
                        }
                        if cancel.clicked() {
                            action = Some(ConfirmAction::Cancel);
                        }
                        ui.add_space(8.0);
                        if button_labeled(
                            ui,
                            p,
                            "禁用自动更新",
                            ButtonKind::DangerSolid,
                            true,
                            "确认禁用自动更新",
                        )
                        .clicked()
                        {
                            action = Some(ConfirmAction::DisableUpdate);
                        }
                    }
                    ConfirmKind::CloseUnsaved => {
                        let cancel =
                            button_labeled(ui, p, "取消", ButtonKind::Secondary, true, "取消关闭");
                        if cancel.clicked() {
                            action = Some(ConfirmAction::Cancel);
                        }
                        ui.add_space(8.0);
                        if button_labeled(
                            ui,
                            p,
                            "放弃并关闭",
                            ButtonKind::Danger,
                            true,
                            "放弃并关闭",
                        )
                        .clicked()
                        {
                            action = Some(ConfirmAction::DiscardAndClose);
                        }
                        ui.add_space(8.0);
                        let save = button_labeled(
                            ui,
                            p,
                            "保存并关闭",
                            ButtonKind::Primary,
                            true,
                            "保存并关闭",
                        );
                        if needs_focus {
                            save.request_focus();
                        }
                        if save.clicked() {
                            action = Some(ConfirmAction::SaveAndClose);
                        }
                    }
                });
            });
        modal
            .response
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::AlertDialog, true, &title));

        if self.confirm.as_ref().is_some_and(|c| c.needs_focus) {
            self.confirm.as_mut().unwrap().needs_focus = false;
        }
        if modal.should_close() && action.is_none() {
            // 点背景或按 Esc = 取消（02 §6.5 / W-09）
            action = Some(ConfirmAction::Cancel);
        }
        match action {
            None => {}
            Some(ConfirmAction::Cancel) => self.close_confirm(ctx),
            Some(ConfirmAction::DisableUpdate) => {
                self.close_confirm(ctx);
                self.on_toggle_update(true);
            }
            Some(ConfirmAction::DiscardAndClose) => {
                let (reset_draft, close) = confirm_close_transition(ConfirmAction::DiscardAndClose);
                if reset_draft {
                    self.copilot.draft = self.copilot.loaded_prompt.clone();
                }
                if close {
                    self.close_confirm(ctx);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Some(ConfirmAction::SaveAndClose) => {
                if self.save_copilot() {
                    let (_, close) = confirm_close_transition(ConfirmAction::SaveAndClose);
                    if close {
                        self.close_confirm(ctx);
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                } else {
                    // 保存失败：**不关闭窗口**、草稿不丢，把原因留在弹层里（02 §6.5）
                    let status = self.copilot.status.clone();
                    if let Some(confirm) = self.confirm.as_mut() {
                        confirm.error = Some(status);
                        confirm.needs_focus = false;
                    }
                }
            }
        }
    }

    /// 每秒重算一次系统策略：明暗、高对比度、透明效果、远程桌面、节能。
    ///
    /// 变化时只重着色 / 重设 DWM 背景，**不重建窗口**，也不触碰页面数据
    /// （Copilot 草稿、选中版本、滚动位置、日志全部保持）。
    fn sync_environment(&mut self, ctx: &egui::Context, force: bool) {
        let now = ctx.input(|i| i.time);
        if !force && now - self.last_policy_check < 1.0 {
            return;
        }
        self.last_policy_check = now;

        let observation = glass::observe();
        let (state, mut reason) = glass::verdict(&observation);
        let system_dark = ctx
            .system_theme()
            .map(|t| t == egui::Theme::Dark)
            .unwrap_or(self.dark);
        let high_contrast = observation.high_contrast;

        // Win10 全系与 Win11 21H2：`transparent_capable == false`，不碰任何 DWM 材质 API。
        let desired = if self.transparent_capable && !self.acrylic_unavailable {
            state
        } else {
            MaterialState::Solids
        };
        let mut effective = desired;
        if self.transparent_capable && self.backdrop != Some(desired) {
            match self.hwnd {
                Some(hwnd) => match glass::set_backdrop(hwnd, desired) {
                    Ok(()) => {
                        self.backdrop = Some(desired);
                    }
                    Err(hr) => {
                        if desired == MaterialState::Acrylic {
                            // 路线 B：DWM 失败只回退实色 + 日志，不重试、不改用 WinAppSDK / WCA。
                            self.acrylic_unavailable = true;
                            effective = MaterialState::Solids;
                            reason = format!(
                                "DWM 背景设置失败（HRESULT 0x{:08X}），回退实色",
                                hr as u32
                            );
                        } else {
                            // 关闭背景失败：色板本身就是不透明实色，绘制侧照样不会残留半透明。
                            reason =
                                format!("关闭 DWM 背景返回 0x{:08X}；仍按实色色板绘制", hr as u32);
                        }
                    }
                },
                // 还没拿到 HWND：保持当前材质，下一拍再试。
                None => effective = self.material,
            }
        }

        let changed = effective != self.material
            || system_dark != self.dark
            || high_contrast != self.high_contrast;
        if !changed {
            return;
        }
        if effective != self.material {
            storage::append_log(&format!(
                "技术详情：界面材质切换为 {:?}（{reason}）",
                effective
            ));
            let user_text = match effective {
                MaterialState::Solids => "已切换为纯色背景（当前未启用透明效果）",
                MaterialState::Acrylic => "已切换为半透明背景",
            };
            self.log(user_text);
        }
        self.material = effective;
        self.material_reason = reason;
        self.dark = system_dark;
        self.high_contrast = high_contrast;
        theme::apply_theme(ctx, self.dark, self.high_contrast, self.material);
        ctx.request_repaint();
    }

    fn log(&mut self, line: impl Into<String>) {
        let text = line.into();
        if text.is_empty() {
            return;
        }
        storage::append_log(&text);
        for part in text.lines() {
            self.log_lines.push(part.to_string());
        }
        if self.log_lines.len() > 600 {
            let start = self.log_lines.len() - 500;
            self.log_lines.drain(0..start);
        }
    }

    fn log_result(&mut self, result: &OperationResult) {
        for line in &result.details {
            self.log(line.clone());
        }
        for line in &result.warnings {
            self.log(format!("⚠ {line}"));
        }
        if !result.message.is_empty() {
            self.log(result.message.clone());
        }
    }

    fn refresh_versions(&mut self) {
        self.versions = list_version_sources();
        let exists = self
            .selected_version
            .as_ref()
            .map(|v| self.versions.iter().any(|(name, _)| name == v))
            .unwrap_or(false);
        if !exists {
            self.selected_version = self.versions.first().map(|(v, _)| v.clone());
        }
    }

    fn select_default_version_for_client(&mut self) {
        if let Some(info) = &self.info {
            if let Some(version) = &info.version {
                if self.versions.iter().any(|(v, _)| v == version) {
                    self.selected_version = Some(version.clone());
                }
            }
        }
    }

    fn remember_path(&mut self) {
        if let Some(info) = &self.info {
            if info.available() {
                if let Some(appdir) = &info.appdir {
                    if self.saved_last_path.as_deref() != Some(appdir.as_str()) {
                        self.saved_last_path = Some(appdir.clone());
                        let settings = storage::Settings {
                            last_install_path: Some(appdir.clone()),
                        };
                        if let Err(error) = storage::save_settings(&settings) {
                            self.log(error);
                        }
                    }
                }
            }
        }
    }

    fn commit_inspection(
        &mut self,
        path: String,
        info: InstallInfo,
        log_result: bool,
        adopt_appdir: bool,
    ) {
        let mut detected = path;
        if log_result {
            if info.available() {
                self.log(format!(
                    "检测到客户端：{}（{}，{}）",
                    info.version.as_deref().unwrap_or("版本未知"),
                    info.version_source.as_deref().unwrap_or("无法识别"),
                    if info.portable {
                        "便携版"
                    } else {
                        "默认安装"
                    }
                ));
            } else {
                self.log(format!("未识别为可改写的 GitHub Desktop 安装：{detected}"));
            }
            for error in &info.errors {
                self.log(format!("✗ [错误] {error}"));
            }
        }
        if adopt_appdir {
            if let Some(appdir) = info.appdir.clone() {
                self.install_path = appdir.clone();
                detected = appdir;
            }
        }
        self.info = Some(info);
        // 检测结论与"被检测的路径"同源（W-13）。
        self.detected_path = Some(detected);
        self.path_dirty_reported = false;
        self.select_default_version_for_client();
        self.remember_path();
        self.refresh_update_state();
    }

    fn inspect_current(&mut self, log_result: bool) {
        let path = normalize_path_input(&self.install_path).to_string();
        let info = inspect_install(&path);
        self.commit_inspection(path, info, log_result, false);
    }

    fn refresh_update_state(&mut self) {
        let text = self
            .active_info()
            .filter(|info| info.available())
            .map(|info| update_state(info.appdir.as_deref()))
            .and_then(|value| {
                value
                    .get("state")
                    .and_then(|s| s.as_str())
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| "missing".to_string());
        self.update_state_text = text;
    }

    fn detect_initial(&mut self) {
        let preferred = self.install_path.trim().to_string();
        let preferred_opt = (!preferred.is_empty()).then_some(preferred.as_str());
        match locate(preferred_opt) {
            Some(found) => {
                self.install_path = found;
                self.inspect_current(false);
            }
            None => {
                if !self.install_path.trim().is_empty() {
                    self.inspect_current(false);
                } else {
                    self.info = None;
                    self.detected_path = None;
                }
            }
        }
    }

    /// 「检测」按钮 / 输入框 Enter：验证输入框里的路径。
    ///
    /// 输入为空时才自动探测；输入了具体路径却不可用时要如实报错，
    /// **不能**悄悄跳去另一个自动检测到的安装。
    fn detect(&mut self) {
        let preferred = normalize_path_input(&self.install_path).to_string();
        if preferred.is_empty() {
            match locate(None) {
                Some(found) => {
                    let info = inspect_install(&found);
                    self.commit_inspection(found, info, true, true);
                    self.status = self.detected_status();
                }
                None => {
                    self.info = None;
                    self.detected_path = None;
                    self.log("未检测到可改写的 GitHub Desktop 安装，请手动选择客户端目录。");
                    self.status = "未检测到安装".to_string();
                }
            }
            return;
        }
        let info = inspect_install(&preferred);
        let available = info.available();
        self.commit_inspection(preferred, info, true, available);
        self.status = if available {
            self.detected_status()
        } else {
            "未检测到安装".to_string()
        };
    }

    fn detected_status(&self) -> String {
        match &self.info {
            Some(info) if info.available() => match &info.version {
                Some(version) => format!("已检测到客户端 {version}"),
                None => "已检测到客户端目录".to_string(),
            },
            _ => "未检测到安装".to_string(),
        }
    }

    fn browse(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("选择 GitHub Desktop 根目录、resources/app 或客户端 EXE 所在目录")
            .pick_folder()
        {
            self.install_path = path.to_string_lossy().into_owned();
            self.inspect_current(true);
            self.status = "已选择客户端目录".to_string();
        }
    }

    fn selected_version(&self) -> Option<String> {
        self.selected_version
            .clone()
            .or_else(|| self.versions.first().map(|(v, _)| v.clone()))
    }

    fn client_badge(&self) -> (String, BadgeKind) {
        match self.active_info() {
            None => ("未检测".to_string(), BadgeKind::Neutral),
            Some(info) if !info.available() => {
                if info.layout == "asar" {
                    ("app.asar 不支持".to_string(), BadgeKind::Warn)
                } else if info.layout == "incomplete" {
                    ("文件不完整".to_string(), BadgeKind::Warn)
                } else {
                    ("未检测".to_string(), BadgeKind::Neutral)
                }
            }
            Some(info) => match (&info.version, &self.selected_version) {
                (Some(version), Some(selected)) if version == selected => {
                    ("版本匹配".to_string(), BadgeKind::Success)
                }
                (Some(_), Some(_)) => ("版本不匹配".to_string(), BadgeKind::Warn),
                _ => ("版本未知".to_string(), BadgeKind::Warn),
            },
        }
    }

    fn version_hint(&self) -> String {
        let Some(info) = self.active_info() else {
            return "尚未检测；输入路径后按 Enter 或点击「检测」。".to_string();
        };
        if !info.available() {
            return if info.layout == "asar" {
                "该便携版使用 app.asar 单包，当前不支持直接改写；请改用官方安装包或解包版。"
                    .to_string()
            } else if info.layout == "incomplete" {
                "安装目录缺少所需文件。为保持两个文件一致，不会写入任何文件。".to_string()
            } else if !info.errors.is_empty() {
                info.errors.join(" ")
            } else {
                "请选择包含 resources/app 的客户端目录。".to_string()
            };
        }
        let Some(selected) = &self.selected_version else {
            return "当前没有可用汉化版本。".to_string();
        };
        let client_version = info.version.as_deref();
        if client_version == Some(selected.as_str()) {
            return format!("版本已匹配，可应用 {selected} 汉化。");
        }
        if let Some(client_version) = client_version {
            if self.versions.iter().any(|(v, _)| v == client_version) {
                format!("检测到客户端 {client_version}；可切换到该版本后再应用。")
            } else {
                format!("尚未导入客户端 {client_version} 的汉化字典，请到「字典」页导入对应版本。")
            }
        } else {
            "无法确认客户端版本；请选择带 package.json 或 app-X.Y.Z 的目录。".to_string()
        }
    }

    fn on_apply(&mut self) {
        // W-13：路径被编辑过（结论已失效）时绝不按旧结论写盘。
        let Some(info) = self.active_info().cloned() else {
            self.log("✗ [错误] 路径已修改或尚未检测，请先按 Enter 或点击「检测」重新识别。");
            return;
        };
        let Some(appdir) = info.appdir.clone() else {
            self.log("✗ [错误] 无法定位客户端目录。");
            return;
        };
        let Some(version) = self.selected_version() else {
            self.log("✗ [错误] 当前没有可用汉化版本。");
            return;
        };
        if !self.versions.iter().any(|(v, _)| v == &version) {
            self.log(format!("✗ [错误] 未找到汉化版本 {version} 的字典。"));
            return;
        }
        let result = apply_version(&appdir, &version, false);
        self.log_result(&result);
        if result.ok {
            self.status = format!("已应用 {version} 汉化");
        } else {
            self.status = failure_status_message(&result.code).to_string();
        }
    }

    fn on_restore(&mut self) {
        let Some(info) = self.active_info().cloned() else {
            self.log("✗ [错误] 路径已修改或尚未检测，请先按 Enter 或点击「检测」重新识别。");
            return;
        };
        let Some(appdir) = info.appdir.clone() else {
            self.log("✗ [错误] 无法定位客户端目录。");
            return;
        };
        let result = restore(&appdir);
        self.log_result(&result);
        if result.ok {
            self.status = "已还原为英文原版".to_string();
        } else {
            self.status = failure_status_message(&result.code).to_string();
        }
    }

    fn on_toggle_update(&mut self, disable: bool) {
        let Some(info) = self.active_info().cloned() else {
            self.log("✗ [错误] 路径已修改或尚未检测，请先按 Enter 或点击「检测」重新识别。");
            return;
        };
        let appdir = info.appdir.clone();
        let result = set_auto_update_disabled(disable, appdir.as_deref());
        self.log_result(&result);
        if result.ok {
            self.status = if disable {
                "已禁用自动更新".to_string()
            } else {
                "已允许自动更新".to_string()
            };
        } else {
            self.status = failure_status_message(&result.code).to_string();
        }
        self.refresh_update_state();
    }

    fn on_import_dict(&mut self) {
        let Some(source) = rfd::FileDialog::new()
            .set_title("选择包含 main.js 与 renderer.js 的汉化目录")
            .pick_folder()
        else {
            return;
        };
        let result = import_local_dictionary(source.to_string_lossy().as_ref(), None);
        self.log_result(&result);
        if result.ok {
            self.refresh_versions();
            if let Some(version) = result.data.get("version").and_then(|v| v.as_str()) {
                self.selected_version = Some(version.to_string());
                self.status = format!("已导入 {version} 汉化字典");
            }
        } else {
            self.status = failure_status_message(&result.code).to_string();
        }
    }

    fn open_local_dict_dir(&mut self) {
        let dir = gdzh_core::dictionary::local_dict_dir();
        if let Err(error) = fs::create_dir_all(&dir) {
            self.log(format!("✗ [错误] 无法创建本地字典目录：{error}"));
            return;
        }
        self.log(format!("本地字典目录：{}", dir.to_string_lossy()));
        if let Err(error) = open::that(&dir) {
            self.log(format!("✗ [错误] 无法打开目录：{error}"));
        }
    }

    fn on_check_dict(&mut self) {
        let result = validate_dictionaries();
        self.dict_check_lines = result.details.clone();
        if !result.message.is_empty() {
            self.dict_check_lines.push(result.message.clone());
        }
        self.log_result(&result);
        self.status = if result.ok {
            "字典完整性检查通过".to_string()
        } else {
            failure_status_message(&result.code).to_string()
        };
    }

    fn refresh_copilot(&mut self) {
        match load_global_commit_instructions() {
            Ok(loaded) => {
                self.copilot.path = loaded.path.clone();
                self.copilot.draft = loaded.prompt.clone();
                self.copilot.loaded_prompt = loaded.prompt;
                self.copilot.other = loaded.other_instructions;
                self.copilot.revision = Some(loaded.revision);
                self.copilot.status = if loaded.exists {
                    "已读取全局指令文件".to_string()
                } else {
                    "全局指令文件尚不存在，保存时会创建".to_string()
                };
            }
            Err(error) => {
                self.copilot.status = format!("读取失败：{error}");
                self.log(format!("✗ [错误] 无法读取 Copilot 全局提示词：{error}"));
            }
        }
    }

    fn open_copilot_dir(&mut self) {
        let path = if !self.copilot.path.is_empty() {
            PathBuf::from(&self.copilot.path)
        } else {
            match gdzh_core::copilot::global_instructions_path() {
                Ok(path) => path,
                Err(error) => {
                    self.copilot.status = format!("无法确定路径：{error}");
                    return;
                }
            }
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
            if let Err(error) = open::that(parent) {
                self.copilot.status = format!("无法打开目录：{error}");
            }
        }
    }

    /// 保存 Copilot 全局提示词。返回 `true` 表示写盘成功（清空 / 模板 / 重读逻辑不变）。
    fn save_copilot(&mut self) -> bool {
        let prompt = self.copilot.draft.clone();
        match save_global_commit_instructions(&prompt, self.copilot.revision.as_deref()) {
            Ok(result) => {
                let action = if prompt.trim().is_empty() {
                    "已清除受管提示词"
                } else if result.changed {
                    "已保存受管提示词"
                } else {
                    "内容未变化"
                };
                let mut msg = format!("{action}：{}", result.path);
                if let Some(backup) = result.backup_path {
                    msg.push_str(&format!("（原文件备份：{backup}）"));
                }
                self.log(&msg);
                self.refresh_copilot();
                self.copilot.status = action.to_string();
                self.status = action.to_string();
                true
            }
            Err(error) => {
                self.copilot.status = format!("保存失败：{error}");
                self.log(format!("✗ [错误] 无法保存 Copilot 全局提示词：{error}"));
                self.status = "Copilot 提示词保存失败".to_string();
                false
            }
        }
    }
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        // Win10 全系与所有回退场景：不透明清屏（eframe 默认的 rgba(12,12,12,180) 会在
        // 透明窗口上留一层灰蒙版，所以这里显式给主题底色）。
        // 只有 Win11 22H2+ 的 Acrylic 分支才允许逐像素透明清屏。
        if self.material == MaterialState::Acrylic && self.transparent_capable {
            [0.0, 0.0, 0.0, 0.0]
        } else {
            palette(self.dark, self.high_contrast, self.material)
                .base
                .to_normalized_gamma_f32()
        }
    }

    fn ui(&mut self, root_ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = root_ui.ctx().clone();
        if self.hwnd.is_none() {
            self.hwnd = hwnd_of(frame);
        }
        if !self.chrome_installed {
            self.install_window_chrome();
        }
        self.sync_environment(&ctx, false);
        // 1Hz 唤醒：空闲时也要能感知系统明暗 / 透明效果 / 高对比度的变化。
        ctx.request_repaint_after(Duration::from_secs(1));

        // 启动居中复核（只在最初 ~2s 内、且用户没动过输入时进行）。
        self.probe_centering(&ctx);
        // 系统关闭请求（Alt+F4 / 任务栏关闭）：有未保存草稿时拦下来。
        self.handle_close_request(&ctx);
        self.update_drag_hover(&ctx);

        // W-13：路径一旦偏离上次检测结果，立刻回到"待检测"并禁用写操作。
        let dirty = self.path_is_dirty();
        if dirty && !self.path_dirty_reported {
            self.path_dirty_reported = true;
            self.status = PATH_DIRTY_STATUS.to_string();
        } else if !dirty {
            self.path_dirty_reported = false;
        }

        let p = self.palette();
        let status_text = if self.status.is_empty() {
            STATUS_IDLE.to_string()
        } else {
            self.status.clone()
        };

        // ---- 标题栏（40px，自绘，无边框窗口）----
        egui::Panel::top("titlebar")
            .exact_size(TITLEBAR_H)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(p.base)
                    .stroke(Stroke::new(1.0, p.hairline))
                    .inner_margin(egui::Margin {
                        left: 12,
                        right: 0,
                        top: 0,
                        bottom: 0,
                    }),
            )
            .show(root_ui, |ui| {
                ui.horizontal_centered(|ui| {
                    // 标题栏应用图标：与 EXE/窗口图标同源（原始 icon.ico）
                    let (mark_rect, _) =
                        ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::hover());
                    if let Some(texture) = &self.logo_texture {
                        ui.painter().image(
                            texture.id(),
                            mark_rect,
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    } else {
                        ui.painter()
                            .rect_filled(mark_rect, CornerRadius::same(4), p.brand_fill);
                    }
                    ui.add_space(8.0);
                    // 标题栏的拖动 / 双击最大化 / 右键系统菜单由原生 WM_NCHITTEST 的
                    // HTCAPTION 提供（见 window::hit_test）；这里不再用 egui 的
                    // StartDrag，避免两套拖动互相打架，也不再把空白区留成"死区"。
                    ui.add(
                        egui::Label::new(strong_text(
                            "GitHub Desktop 汉化工具",
                            13.0,
                            p.text_primary,
                        ))
                        .selectable(false),
                    );
                    ui.add_space(8.0);
                    ui.label(text(
                        &format!("v{}", gdzh_core::APP_VERSION),
                        12.0,
                        p.text_secondary,
                    ));
                    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if window_button(ui, &p, WinButton::Close).clicked() {
                            // 02 §6.5：有未保存 Copilot 草稿时不直接关窗，先走三选一弹层。
                            self.request_close(&ctx);
                        }
                        if window_button(ui, &p, WinButton::ToggleMaximize(maximized)).clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                        }
                        if window_button(ui, &p, WinButton::Minimize).clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                        }
                    });
                });
            });

        // ---- 状态栏（28px，12px 字）----
        egui::Panel::bottom("statusbar")
            .exact_size(STATUS_H)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(p.base)
                    .stroke(Stroke::new(1.0, p.hairline))
                    .inner_margin(egui::Margin::symmetric(14, 0)),
            )
            .show(root_ui, |ui| {
                ui.horizontal_centered(|ui| {
                    let response = ui.label(text(&status_text, 12.0, p.text_secondary));
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Status, true, &status_text)
                    });
                });
            });

        // ---- 左侧导航（36px 单行 + 3px accent 药丸，删副标题）----
        let nav_w = nav_width(ctx.input(|i| i.content_rect().width()));
        egui::Panel::left("sidebar")
            .exact_size(nav_w)
            .resizable(false)
            .frame(egui::Frame::new().fill(p.base).inner_margin(egui::Margin {
                left: 8,
                right: 8,
                top: 12,
                bottom: 8,
            }))
            .show(root_ui, |ui| {
                for (page, title, description) in [
                    (Page::Home, "汉化", "应用与还原汉化"),
                    (Page::Dictionary, "字典", "版本、导入与校验"),
                    (Page::Copilot, "Copilot 提示词", "全局提交说明要求"),
                    (Page::About, "关于", "来源、许可与隐私"),
                ] {
                    if nav_item(ui, &p, title, description, self.page == page).clicked() {
                        self.page = page;
                    }
                    ui.add_space(2.0);
                }
                ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                    ui.label(text(
                        &format!("v{}", gdzh_core::APP_VERSION),
                        12.0,
                        p.text_secondary,
                    ));
                    ui.label(text("仅本机运行 · 无联网", 12.0, p.text_secondary));
                });
            });

        // ---- 内容区：**单内容层**（surface.layer + hairline + 仅左上 8px 圆角，01 S1）----
        // 页面内容里不再有任何卡片：层级由「章节 + 行 + 章节间 hairline」建立。
        let screen = ctx.input(|i| i.content_rect().size());
        let m = metrics(screen.x, screen.y);
        let drag_active = self.drag_hover.is_some();
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(p.base)
                    .inner_margin(egui::Margin::ZERO),
            )
            .show(root_ui, |ui| {
                egui::Frame::new()
                    .fill(p.layer)
                    .stroke(Stroke::new(
                        1.0,
                        if drag_active {
                            p.accent_fill
                        } else {
                            p.hairline
                        },
                    ))
                    // 仅左上圆角 8，其余贴边（01 §4.2 / S1）
                    .corner_radius(CornerRadius {
                        nw: RADIUS_PANEL,
                        ne: 0,
                        sw: 0,
                        se: 0,
                    })
                    .inner_margin(egui::Margin {
                        left: m.pad_x as i8,
                        right: m.pad_x as i8,
                        top: m.pad_y as i8,
                        bottom: m.pad_y as i8,
                    })
                    .show(ui, |ui| {
                        ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                // 超大窗口（最大化 / 超宽屏）下不再拉伸控件：内容列封顶留白
                                // （01 §4.6.2：窗口 > 1152 后控件到 720 封顶，余量留白）。
                                ui.set_max_width(ui.available_width().min(MAX_CONTENT_WIDTH));
                                match self.page {
                                    Page::Home => self.render_home(ui, &p),
                                    Page::Dictionary => self.render_dictionary(ui, &p),
                                    Page::Copilot => self.render_copilot(ui, &p),
                                    Page::About => self.render_about(ui, &p),
                                }
                            });
                    });
            });

        // 拖放客户端目录或可执行文件（整个内容区热区，标题栏/导航/状态栏不接）。
        let dropped = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect::<Vec<_>>()
        });
        if !dropped.is_empty() {
            if dropped.len() > 1 {
                self.log(format!("拖入了 {} 项，仅使用第一项", dropped.len()));
            }
            if let Some(path) = dropped.first() {
                self.install_path = path.to_string_lossy().into_owned();
                self.inspect_current(true);
                self.status = "已拖入客户端路径".to_string();
            }
        }

        // ---- 确认弹层（禁用自动更新 / 关闭时未保存草稿）----
        self.show_confirm(&ctx, &p);
    }
}

impl App {
    fn render_home(&mut self, ui: &mut Ui, p: &Palette) {
        reset_sections(ui);
        let drag = self.drag_hover.clone();
        page_header(
            ui,
            p,
            "汉化",
            "选择客户端并应用对应版本的汉化文件",
            drag.as_deref(),
        );

        // 页头 InfoBar（02 §4.1）：同屏最多一条，阻断（danger）优先于风险（warn）。
        let dirty = self.path_is_dirty();
        let blocked_layout = self
            .active_info()
            .filter(|info| !info.available())
            .map(|info| info.layout.as_str())
            .filter(|layout| *layout == "asar" || *layout == "incomplete");
        let blocked_reason = self
            .active_info()
            .filter(|info| !info.available())
            .map(|info| info.errors.join(" "))
            .unwrap_or_default();
        let client_version = self.active_info().and_then(|info| info.version.clone());
        let client_version_in_catalog = client_version
            .as_ref()
            .map(|version| self.versions.iter().any(|(name, _)| name == version))
            .unwrap_or(false);
        let selected_is_local = self
            .selected_version
            .as_deref()
            .and_then(|selected| {
                self.versions
                    .iter()
                    .find(|(name, _)| name == selected)
                    .map(|(_, source)| source == "本地")
            })
            .unwrap_or(false);
        let info_spec = home_info_bar(
            dirty,
            blocked_layout,
            &blocked_reason,
            client_version.as_deref(),
            self.selected_version.as_deref(),
            selected_is_local,
            self.versions.is_empty(),
            client_version_in_catalog,
        );
        if let Some(spec) = &info_spec {
            info_bar(ui, p, spec.clone());
            ui.add_space(12.0);
        }

        let (badge_text, badge_kind) = self.client_badge();
        section(ui, p, "客户端", Some((&badge_text, badge_kind)), |ui| {
            ui.label(text(
                "自动检测或选择包含 resources\\app 的客户端目录；也可以把 EXE 或目录拖进窗口。",
                13.0,
                p.text_secondary,
            ));
            ui.add_space(6.0);
            path_row(ui, p, self);
            ui.add_space(4.0);
            let hint = if dirty {
                PATH_DIRTY_HINT.to_string()
            } else {
                self.version_hint()
            };
            ui.label(text(
                &hint,
                12.0,
                if dirty { p.warn_text } else { p.text_secondary },
            ));
            if !dirty {
                if let Some(info) = &self.info {
                    if let Some(version) = &info.version {
                        ui.label(text(
                            &format!(
                                "客户端版本 {version} · 来源 {} · {}",
                                info.version_source.as_deref().unwrap_or("未知"),
                                if info.portable {
                                    "便携 / 绿色版"
                                } else {
                                    "默认安装"
                                }
                            ),
                            12.0,
                            p.text_secondary,
                        ));
                    }
                    for error in &info.errors {
                        ui.label(text(&format!("· {error}"), 12.0, p.danger_text));
                    }
                    for warning in &info.warnings {
                        ui.label(text(&format!("· {warning}"), 12.0, p.text_secondary));
                    }
                }
            }
        });

        let version_count = self.versions.len();
        section(
            ui,
            p,
            "汉化版本",
            Some((&format!("{version_count} 个可用"), BadgeKind::Neutral)),
            |ui| {
                if self.versions.is_empty() {
                    ui.label(strong_text("还没有可用字典", 13.0, p.text_primary));
                    ui.label(text(
                        "「字典」页可导入包含 main.js 与 renderer.js 的目录",
                        12.0,
                        p.text_secondary,
                    ));
                    ui.add_space(6.0);
                    if button(ui, p, "导入汉化包…", ButtonKind::Secondary, true).clicked() {
                        self.on_import_dict();
                    }
                    return;
                }
                ui.label(text(
                    "按客户端 package.json 或 app-X.Y.Z 自动匹配，版本不一致会阻止写入。",
                    13.0,
                    p.text_secondary,
                ));
                ui.add_space(6.0);
                let previous = self.selected_version.clone();
                if self.versions.len() <= SEGMENTED_VERSION_LIMIT {
                    ui.horizontal_wrapped(|ui| {
                        for (version, source) in &self.versions {
                            let selected =
                                self.selected_version.as_deref() == Some(version.as_str());
                            let label = if source == "本地" {
                                format!("{version} · 本地")
                            } else {
                                version.clone()
                            };
                            if segment(ui, p, &label, selected).clicked() {
                                self.selected_version = Some(version.clone());
                            }
                            ui.add_space(4.0);
                        }
                    });
                } else {
                    let selected_text = self
                        .selected_version
                        .clone()
                        .unwrap_or_else(|| "选择版本".to_string());
                    egui::ComboBox::from_id_salt("version_selector")
                        .selected_text(RichText::new(selected_text).size(13.0))
                        .width(240.0)
                        .show_ui(ui, |ui| {
                            for (version, source) in &self.versions {
                                let label = if source == "本地" {
                                    format!("{version}（本地）")
                                } else {
                                    version.clone()
                                };
                                ui.selectable_value(
                                    &mut self.selected_version,
                                    Some(version.clone()),
                                    label,
                                );
                            }
                        });
                }
                if self.selected_version != previous {
                    if let Some(version) = &self.selected_version {
                        self.log(format!("已选择汉化版本：{version}"));
                    }
                }
            },
        );

        let dirty = self.path_is_dirty();
        let selected = self.selected_version();
        let info_available = self
            .active_info()
            .map(|info| info.available())
            .unwrap_or(false);
        let selected_in_catalog = selected
            .as_ref()
            .map(|version| self.versions.iter().any(|(name, _)| name == version))
            .unwrap_or(false);
        let version_matched = self
            .active_info()
            .and_then(|info| info.version.as_deref())
            .map(|client| selected.as_deref() == Some(client))
            .unwrap_or(false);
        let can_apply = apply_allowed(dirty, info_available, version_matched, selected_in_catalog);
        let apply_badge = if can_apply {
            ("准备就绪".to_string(), BadgeKind::Success)
        } else if dirty {
            ("未检测".to_string(), BadgeKind::Neutral)
        } else {
            ("等待匹配".to_string(), BadgeKind::Neutral)
        };
        section(
            ui,
            p,
            "应用汉化",
            Some((&apply_badge.0, apply_badge.1)),
            |ui| {
                ui.label(text(
                    "先备份 .bak，再写入两个文件并校验；任一步失败会回滚，不会留下半中文状态。",
                    12.0,
                    p.text_secondary,
                ));
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    let apply_name = if dirty {
                        "应用汉化（路径已修改，需重新检测）"
                    } else {
                        "应用汉化"
                    };
                    if button_labeled(
                        ui,
                        p,
                        "应用汉化",
                        ButtonKind::Primary,
                        can_apply,
                        apply_name,
                    )
                    .clicked()
                    {
                        self.on_apply();
                    }
                    ui.add_space(16.0);
                    let can_restore = !dirty && info_available;
                    let restore_name = if dirty {
                        "还原为英文原版（路径已修改，需重新检测）"
                    } else {
                        "还原为英文原版"
                    };
                    if button_labeled(
                        ui,
                        p,
                        "还原为英文原版",
                        ButtonKind::Danger,
                        can_restore,
                        restore_name,
                    )
                    .clicked()
                    {
                        self.on_restore();
                    }
                    if button(ui, p, "刷新客户端状态", ButtonKind::Ghost, !dirty).clicked() {
                        self.inspect_current(false);
                        self.refresh_versions();
                        self.status = self.detected_status();
                    }
                });
            },
        );

        let dirty = self.path_is_dirty();
        let update_state_text = if dirty {
            String::new()
        } else {
            self.update_state_text.clone()
        };
        let (update_label, update_kind) = if dirty {
            ("未检测".to_string(), BadgeKind::Neutral)
        } else {
            match update_state_text.as_str() {
                "enabled" => ("已允许自动更新".to_string(), BadgeKind::Neutral),
                "disabled" => ("已禁用自动更新".to_string(), BadgeKind::Warn),
                "inconsistent" => ("状态异常".to_string(), BadgeKind::Warn),
                _ => ("未检测到更新器".to_string(), BadgeKind::Neutral),
            }
        };
        section(
            ui,
            p,
            "自动更新",
            Some((&update_label, update_kind)),
            |ui| {
                ui.label(text(
                    "禁用后会把 Update.exe 改名为 Update.exe.disabled，只作用于当前选中的安装，并同时阻断安全更新。",
                    13.0,
                    p.text_secondary,
                ));
                ui.add_space(8.0);
                if dirty {
                    ui.label(text(PATH_DIRTY_HINT, 12.0, p.warn_text));
                    return;
                }
                ui.horizontal_wrapped(|ui| match update_state_text.as_str() {
                    "enabled" => {
                        // 危险方向（禁用）必须先确认（02 T5 / A3）：弹层里写清目标安装与后果。
                        if button(ui, p, "禁用自动更新", ButtonKind::Danger, true).clicked() {
                            self.open_confirm(ui.ctx(), ConfirmKind::DisableUpdate);
                        }
                    }
                    "disabled" => {
                        // 恢复方向无风险：直接执行，不弹确认。
                        if button(ui, p, "允许自动更新", ButtonKind::Secondary, true).clicked()
                        {
                            self.on_toggle_update(false);
                        }
                    }
                    "inconsistent" => {
                        ui.label(text(
                            "同时存在 Update.exe 与 Update.exe.disabled，请手动确认保留哪一个。",
                            12.0,
                            p.warn_text,
                        ));
                    }
                    _ => {
                        ui.label(text(
                            "当前安装没有可切换的 Update.exe（便携版可能没有更新器）。",
                            12.0,
                            p.text_secondary,
                        ));
                    }
                });
            },
        );

        let well_h = metrics_of(ui).well_height;
        section(ui, p, "操作记录", None, |ui| {
            ui.label(text(
                "记录中含本机文件路径；复制时会隐去 Windows 用户名，清空本页显示不会删除本地记录文件。",
                12.0,
                p.text_secondary,
            ));
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if button(ui, p, "复制记录", ButtonKind::Ghost, true).clicked() {
                    ui.ctx()
                        .copy_text(redact_user_paths(&self.log_lines.join("\n")));
                    self.status = "已复制操作记录（已隐去用户名）".to_string();
                }
                if button(ui, p, "记录文件夹", ButtonKind::Ghost, true).clicked() {
                    let dir = storage::ensure_log_dir();
                    let _ = open::that(dir);
                }
                if button(ui, p, "清空本页显示", ButtonKind::Ghost, true).clicked() {
                    self.log_lines.clear();
                    self.status = "已清空本页显示；本地记录文件未删除".to_string();
                }
            });
            ui.add_space(4.0);
            well(ui, p, well_h, true, |ui| {
                if self.log_lines.is_empty() {
                    ui.label(text("暂无日志", 12.0, p.text_secondary));
                }
                for line in &self.log_lines {
                    let color = if line.starts_with('✗') || line.contains("失败") {
                        p.danger_text
                    } else if line.starts_with('✓') {
                        p.success_text
                    } else if line.starts_with('⚠') || line.starts_with('·') {
                        p.text_secondary
                    } else {
                        p.text_primary
                    };
                    ui.label(text(line, 12.0, color));
                }
            });
        });
    }

    fn render_dictionary(&mut self, ui: &mut Ui, p: &Palette) {
        reset_sections(ui);
        let count = self.versions.len();
        let drag = self.drag_hover.clone();
        page_header(
            ui,
            p,
            "字典",
            "内置字典按清单校验；你导入的字典需自行确认来源",
            drag.as_deref(),
        );
        let m = metrics_of(ui);
        let has_local = dictionary_has_local_source(&self.versions);
        section(
            ui,
            p,
            "版本列表",
            Some((&format!("{count} 个版本"), BadgeKind::Neutral)),
            |ui| {
                // 章节内 InfoBar（02 §5.1）：本地字典来源未验证，条件存在即常驻，无关闭按钮。
                if has_local {
                    info_bar(
                        ui,
                        p,
                        InfoSpec::new(
                            InfoTone::Warn,
                            "该字典由你导入，本工具无法确认来源",
                            "应用前请确认文件来源可信；同版本时本地字典会优先使用。",
                        ),
                    );
                    ui.add_space(12.0);
                }
                ui.label(text(
                    "「本地」表示从本机文件夹导入的字典；同版本时优先使用。",
                    13.0,
                    p.text_secondary,
                ));
                ui.add_space(6.0);
                well(ui, p, m.well_height + 20.0, false, |ui| {
                    if self.versions.is_empty() {
                        ui.label(text("暂无可用版本", 12.0, p.text_secondary));
                    }
                    let versions = self.versions.clone();
                    for (version, source) in &versions {
                        let selected = self.selected_version.as_deref() == Some(version.as_str());
                        ui.horizontal(|ui| {
                            let label =
                                ui.selectable_label(selected, text(version, 13.0, p.text_primary));
                            if label.clicked() {
                                self.selected_version = Some(version.clone());
                                self.status = format!("已选版本 {version}");
                            }
                            if source == "本地" {
                                badge(ui, p, "本地", BadgeKind::Warn);
                            } else {
                                badge(ui, p, "内置", BadgeKind::Neutral);
                            }
                        });
                    }
                });
            },
        );

        section(ui, p, "操作", None, |ui| {
            ui.label(text(
                "导入目录可以包含 main.js 与 renderer.js，或其上级目录 / Windows 子目录。",
                13.0,
                p.text_secondary,
            ));
            ui.label(text(
                "其他版本可从项目主页 dictionaries/<版本> 下载 main.js 与 renderer.js（或整仓库 ZIP / git clone）；文件与内置清单一致时自动识别版本并校验，逐个下载到同一文件夹也可导入。",
                12.0,
                p.text_secondary,
            ));
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if button(ui, p, "导入汉化包…", ButtonKind::Primary, true).clicked() {
                    self.on_import_dict();
                }
                if button(ui, p, "打开本地字典目录", ButtonKind::Secondary, true).clicked()
                {
                    self.open_local_dict_dir();
                }
                if button(ui, p, "检查字典完整性", ButtonKind::Secondary, true).clicked() {
                    self.on_check_dict();
                }
            });
            if !self.dict_check_lines.is_empty() {
                ui.add_space(6.0);
                well(ui, p, m.well_height, false, |ui| {
                    for line in &self.dict_check_lines {
                        let color = if line.starts_with('✗')
                            || (line.starts_with("结论：") && line.contains("失败"))
                        {
                            p.danger_text
                        } else if line.starts_with("  ⚠") {
                            p.warn_text
                        } else {
                            p.text_primary
                        };
                        ui.label(text(line, 12.0, color));
                    }
                });
            }
        });

        // 长期安全说明：作为独立一段放在章节之后（02 §5.4 定稿句），不占用 InfoBar。
        ui.add_space(m.section_gap / 2.0);
        hairline(ui, p);
        ui.add_space(m.section_gap / 2.0);
        ui.label(text(
            "安全提示：导入的内容会由 GitHub Desktop 执行，请只使用来源可信的文件。",
            12.0,
            p.text_secondary,
        ));
    }

    fn render_copilot(&mut self, ui: &mut Ui, p: &Palette) {
        reset_sections(ui);
        let drag = self.drag_hover.clone();
        page_header(
            ui,
            p,
            "Copilot 提示词",
            "编辑当前用户的全局提交说明要求",
            drag.as_deref(),
        );
        let m = metrics_of(ui);
        // 读不出 / 存不进受管区块 = 阻断条件，必须可见（不能用灰字或折叠承载）。
        if copilot_status_blocked(&self.copilot.status) {
            info_bar(
                ui,
                p,
                InfoSpec::new(
                    InfoTone::Danger,
                    "Copilot 全局指令文件不可用",
                    self.copilot.status.clone(),
                ),
            );
            ui.add_space(12.0);
        }
        section(
            ui,
            p,
            "全局指令文件",
            Some(("用户级配置", BadgeKind::Neutral)),
            |ui| {
                ui.label(text(
                    "读取与保存只作用于本工具的受管区块，不修改 GitHub Desktop 客户端文件。",
                    13.0,
                    p.text_secondary,
                ));
                ui.add_space(4.0);
                let path = if self.copilot.path.is_empty() {
                    "尚未读取到路径".to_string()
                } else if self.path_reveal_full {
                    self.copilot.path.clone()
                } else {
                    mask_user_path(&self.copilot.path)
                };
                ui.label(text(&path, 12.0, p.text_secondary));
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if button(ui, p, "打开目录", ButtonKind::Secondary, true).clicked() {
                        self.open_copilot_dir();
                    }
                    let reveal_label = if self.path_reveal_full {
                        "隐藏路径"
                    } else {
                        "显示完整路径"
                    };
                    if button_labeled(
                        ui,
                        p,
                        reveal_label,
                        ButtonKind::Secondary,
                        !self.copilot.path.is_empty(),
                        if self.path_reveal_full {
                            "隐藏文件完整路径"
                        } else {
                            "显示文件完整路径"
                        },
                    )
                    .clicked()
                    {
                        self.path_reveal_full = !self.path_reveal_full;
                    }
                });
            },
        );

        section(ui, p, "提交说明要求", None, |ui| {
            ui.label(text(
                "只编辑受管区块；文件中的其他全局指令会原样保留。",
                13.0,
                p.text_secondary,
            ));
            ui.add_space(6.0);
            ui.add(
                TextEdit::multiline(&mut self.copilot.draft)
                    .desired_rows(8)
                    .desired_width(f32::INFINITY)
                    .font(FontId::proportional(13.0))
                    .margin(egui::Margin::symmetric(10, 8)),
            );
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if button(ui, p, "填入中文模板", ButtonKind::Secondary, true).clicked() {
                    self.copilot.draft = DEFAULT_COMMIT_INSTRUCTIONS.to_string();
                    self.copilot.status = "已填入默认中文模板，尚未保存".to_string();
                }
                if button(ui, p, "清除提示词", ButtonKind::Ghost, true).clicked() {
                    self.copilot.draft.clear();
                    self.copilot.status = "已清空输入，保存后会移除受管区块".to_string();
                }
                if button(ui, p, "重新读取", ButtonKind::Secondary, true).clicked() {
                    self.refresh_copilot();
                }
                if button(ui, p, "保存全局提示词", ButtonKind::Primary, true).clicked() {
                    self.save_copilot();
                }
            });
            ui.add_space(4.0);
            if self.copilot.draft != self.copilot.loaded_prompt {
                ui.label(text("有未保存修改", 12.0, p.warn_text));
            }
            if !self.copilot.status.is_empty() {
                ui.label(text(&self.copilot.status, 12.0, p.text_secondary));
            }
            ui.add_space(2.0);
            ui.label(text(
                "保存或清除前会备份原文件（最多保留最近 5 份）；清除提示词不会删除这些备份。",
                12.0,
                p.text_secondary,
            ));
        });

        section(ui, p, "其他全局指令", None, |ui| {
            ui.label(text(
                "保存时会原样保留这部分内容。为避免截图或分享屏幕时带出你的自定义内容，默认只显示摘要。",
                13.0,
                p.text_secondary,
            ));
            ui.add_space(6.0);
            if self.copilot.other.trim().is_empty() {
                ui.label(text("当前文件没有其他全局指令。", 12.0, p.text_secondary));
            } else if self.copilot_show_other {
                well(ui, p, (m.well_height - 30.0).max(80.0), false, |ui| {
                    ui.label(text(&self.copilot.other, 12.0, p.text_primary));
                });
                ui.add_space(4.0);
                if button_labeled(
                    ui,
                    p,
                    "收起原文",
                    ButtonKind::Secondary,
                    true,
                    "收起其他全局指令原文",
                )
                .clicked()
                {
                    self.copilot_show_other = false;
                }
            } else {
                ui.label(text(
                    &other_instructions_summary(&self.copilot.other),
                    13.0,
                    p.text_primary,
                ));
                ui.add_space(4.0);
                if button_labeled(
                    ui,
                    p,
                    "展开查看原文",
                    ButtonKind::Secondary,
                    true,
                    "展开查看其他全局指令原文",
                )
                .clicked()
                {
                    self.copilot_show_other = true;
                }
            }
        });
    }

    fn render_about(&mut self, ui: &mut Ui, p: &Palette) {
        reset_sections(ui);
        let drag = self.drag_hover.clone();
        page_header(
            ui,
            p,
            "关于",
            "本地运行的 GitHub Desktop 中文本地化工具",
            drag.as_deref(),
        );
        let builtin = self
            .versions
            .iter()
            .filter(|(_, source)| source == "内置")
            .count();
        let local = self.versions.len().saturating_sub(builtin);
        section(
            ui,
            p,
            &format!("{} v{}", gdzh_core::APP_TITLE, gdzh_core::APP_VERSION),
            Some((&format!("内置 {builtin} 版"), BadgeKind::Neutral)),
            |ui| {
                ui.label(text(
                    "为 GitHub Desktop 提供简体中文界面，支持官方安装版与便携版。",
                    13.0,
                    p.text_primary,
                ));
                ui.add_space(6.0);
                for line in [
                    "· 自动识别客户端和版本，版本不一致时不会写入",
                    "· 写入前自动备份，出错可恢复，也可随时还原为英文原版",
                    "· 可导入仓库中的其他版本，或检查已导入的文件是否完整",
                    "· 可编辑 Copilot 提交提示词、设置是否自动更新",
                ] {
                    ui.label(text(line, 12.0, p.text_secondary));
                }
                ui.add_space(6.0);
                ui.label(text(
                    &format!(
                        "当前内置 {builtin} 个版本，另有 {local} 个本地导入版本；其他版本可从仓库下载后到「字典」页导入。"
                    ),
                    12.0,
                    p.text_secondary,
                ));
                ui.label(text(
                    "运行时不联网，操作记录只保存在本机，界面路径默认隐藏 Windows 用户名。支持 Windows 10 / 11。",
                    12.0,
                    p.text_secondary,
                ));
                ui.label(text(
                    "本工具为非官方第三方工具，与 GitHub, Inc. / Microsoft 无关联。",
                    12.0,
                    p.text_secondary,
                ));
            },
        );
        section(ui, p, "致谢与许可", None, |ui| {
            ui.label(text(
                "汉化内容 © 2008–2026 743859910，MIT License。",
                12.0,
                p.text_secondary,
            ));
            ui.label(text(
                "社区规则贡献：SnowBall-Bqiu（MIT License）。",
                12.0,
                p.text_secondary,
            ));
            ui.label(text(
                "本工具 © 2026 Heylumen，MIT License。",
                12.0,
                p.brand_text,
            ));
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if button(ui, p, "字典主页", ButtonKind::Secondary, true).clicked() {
                    let _ = open::that(DICT_URL);
                }
                if button(ui, p, "项目主页", ButtonKind::Secondary, true).clicked() {
                    let _ = open::that(PROJECT_URL);
                }
            });
        });
    }
}

/// 安装路径行：宽版（≥900 逻辑宽）单行；中版/兜底拆成「标签行 → 输入行 → 按钮行」
/// （01 §4.6.2 / 02 §8 C3）。
fn path_row(ui: &mut Ui, p: &Palette, app: &mut App) {
    let browse_w = button_width(ui, "浏览");
    let detect_w = button_width(ui, "检测");
    let reveal_label = if app.path_reveal_full {
        "隐藏路径"
    } else {
        "查看完整"
    };
    let reveal_w = button_width(ui, reveal_label);
    let gap = ui.spacing().item_spacing.x;
    let screen_width = ui.ctx().input(|i| i.content_rect().width());
    // 需要容纳标签 + 输入框最小宽 + 三个按钮；放不下时自动换成上下行。
    let single_row = screen_width >= 900.0
        && ui.available_width()
            >= label_width(ui, "安装路径") + browse_w + detect_w + reveal_w + 4.0 * gap + 140.0;

    if single_row {
        ui.horizontal(|ui| {
            ui.label(text("安装路径", 12.0, p.text_secondary));
            let edit_w =
                (ui.available_width() - browse_w - detect_w - reveal_w - 3.0 * gap).max(120.0);
            path_input(ui, app, edit_w);
            path_action_buttons(ui, p, app, reveal_label);
        });
    } else {
        ui.label(text("安装路径", 12.0, p.text_secondary));
        ui.add_space(2.0);
        path_input(ui, app, ui.available_width());
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            path_action_buttons(ui, p, app, reveal_label);
        });
    }
}

fn path_action_buttons(ui: &mut Ui, p: &Palette, app: &mut App, reveal_label: &str) {
    if button_labeled(
        ui,
        p,
        "浏览",
        ButtonKind::Secondary,
        true,
        "浏览并选择安装目录",
    )
    .clicked()
    {
        app.browse();
    }
    if button_labeled(
        ui,
        p,
        "检测",
        ButtonKind::Secondary,
        true,
        "自动检测客户端安装",
    )
    .clicked()
    {
        app.detect();
    }
    if button_labeled(
        ui,
        p,
        reveal_label,
        ButtonKind::Ghost,
        true,
        if app.path_reveal_full {
            "隐藏完整安装路径"
        } else {
            "查看完整安装路径"
        },
    )
    .clicked()
    {
        app.path_reveal_full = !app.path_reveal_full;
    }
}

fn label_width(ui: &Ui, label: &str) -> f32 {
    layout_galley(ui, label, FontId::proportional(12.0), Color32::PLACEHOLDER)
        .size()
        .x
}

/// 路径输入框：非编辑状态默认隐去用户名；聚焦时显示完整路径供编辑；Enter 触发检测。
fn path_input(ui: &mut Ui, app: &mut App, width: f32) {
    const HINT: &str = "选择或拖入 GitHub Desktop.exe / resources/app 目录";
    let edit_id = ui.scope_id().with("install_path_edit");
    let has_focus = ui.memory(|m| m.has_focus(edit_id));
    let show_full = app.path_reveal_full || app.path_edit_reveal || has_focus;
    let edit_style = |w: f32| w;
    let response = if show_full {
        ui.add(
            TextEdit::singleline(&mut app.install_path)
                .id(edit_id)
                .desired_width(edit_style(width))
                .margin(egui::Margin::symmetric(10, 6))
                .hint_text(HINT),
        )
    } else {
        let mut display = mask_user_path(&app.install_path);
        ui.add(
            TextEdit::singleline(&mut display)
                .id(edit_id)
                .desired_width(edit_style(width))
                .margin(egui::Margin::symmetric(10, 6))
                .hint_text(HINT),
        )
    };
    // 掩码状态下屏幕阅读器也只读到掩码文本，不泄露完整用户名。
    let accessible_value = if show_full {
        app.install_path.clone()
    } else {
        mask_user_path(&app.install_path)
    };
    let mut info = egui::WidgetInfo::text_edit(true, "", &accessible_value, HINT);
    info.label = Some("安装路径".to_string());
    response.widget_info(|| info.clone());
    if response.gained_focus() {
        app.path_edit_reveal = true;
    }
    if response.lost_focus() {
        app.path_edit_reveal = false;
    }
    if response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
        app.detect();
    }
    if app.path_is_dirty() && !app.path_dirty_reported {
        app.path_dirty_reported = true;
        app.status = PATH_DIRTY_STATUS.to_string();
    }
}

fn page_header(ui: &mut Ui, p: &Palette, title: &str, subtitle: &str, drag_hover: Option<&str>) {
    let heading = ui.label(strong_text(title, 20.0, p.text_primary));
    heading.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, title));
    ui.label(text(subtitle, 13.0, p.text_secondary));
    // 拖入悬停提示（02 T1-D / A2）：内容层描边同时换成 accent。
    if let Some(name) = drag_hover {
        ui.label(text(&format!("松开以检测：{name}"), 13.0, p.accent_text));
    }
    ui.add_space(metrics_of(ui).header_gap);
}

/// 当前窗口逻辑尺寸下的内容层度量（01 §4.6.2）。
fn metrics_of(ui: &Ui) -> Metrics {
    let size = ui.ctx().input(|i| i.content_rect().size());
    metrics(size.x, size.y)
}

fn badge(ui: &mut Ui, p: &Palette, label: &str, kind: BadgeKind) {
    let (bg, fg) = match kind {
        BadgeKind::Success => (p.success_bg, p.success_text),
        BadgeKind::Warn => (p.warn_bg, p.warn_text),
        BadgeKind::Neutral => (p.well, p.text_secondary),
    };
    // 高对比度下徽标统一「黑底 + 1px 白边 + 语义色字」（01 §2.6）。
    let stroke_color = if p.high_contrast || matches!(kind, BadgeKind::Neutral) {
        p.hairline
    } else {
        Color32::TRANSPARENT
    };
    egui::Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0, stroke_color))
        .corner_radius(255)
        .inner_margin(egui::Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(strong_text(label, 12.0, fg));
        });
}

/// 章节容器（**替代卡片**，01 §6.4 / §5 S1）：内容层里只有章节与行，没有第二层带圆角的容器。
///
/// - 标题 14 semibold + 可选徽标（右对齐）；
/// - 章节之间 1px `hairline` 通栏分隔，**首个章节前不画**；
/// - 说明与行由 `add_contents` 提供（标题 → 说明 → 行）；
/// - 玻璃分支（Win11 DWM）下内容层保持 alpha：章节本身不铺底，不会出现「半透明叠半透明」。
///
/// 「首个章节」用 `ui.data_mut` 的临时计数判定；每个页面渲染入口先调用
/// [`reset_sections`]。同一次 `Ui` 遍历内调用即为同一页。
fn section<R>(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    badge_info: Option<(&str, BadgeKind)>,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> R {
    let m = metrics_of(ui);
    let index = next_section_index(ui);
    if index > 0 {
        ui.add_space(m.section_gap / 2.0);
        hairline(ui, p);
        ui.add_space(m.section_gap / 2.0);
    }
    let header = ui.horizontal(|ui| {
        ui.label(strong_text(title, 14.0, p.text_primary));
        if let Some((label, kind)) = badge_info {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                badge(ui, p, label, kind);
            });
        }
    });
    header
        .response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, title));
    ui.add_space(4.0);
    add_contents(ui)
}

const SECTION_INDEX_ID: &str = "gdzh.section.index";

/// 章节序号计数器复位（每个页面渲染入口调用一次）。
fn reset_sections(ui: &mut Ui) {
    ui.data_mut(|data| data.insert_temp(egui::Id::unique(SECTION_INDEX_ID), 0usize));
}

fn next_section_index(ui: &mut Ui) -> usize {
    ui.data_mut(|data| {
        let id = egui::Id::unique(SECTION_INDEX_ID);
        let index = data.get_temp::<usize>(id).unwrap_or(0);
        data.insert_temp(id, index + 1);
        index
    })
}

/// 通栏 1px 分隔线（章节之间）。
fn hairline(ui: &mut Ui, p: &Palette) {
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0.0, p.hairline);
}

/// InfoBar（01 §5 S4，纯色提示条）：整宽、radius 4、左侧 3px 强调条 + 字形 + 标题 + 说明。
///
/// **无关闭按钮**（条件解除才消失）；语义色 + 字形 + 位置三重编码，去掉颜色仍可判断。
/// `danger` / `warn` / `neutral` 三型，颜色全部取自现有语义 token，不引入新色相。
fn info_bar(ui: &mut Ui, p: &Palette, spec: InfoSpec) {
    let (bg, fg) = match spec.tone {
        InfoTone::Danger => (p.danger_bg, p.danger_tint_text),
        InfoTone::Warn => (p.warn_bg, p.warn_text),
        InfoTone::Neutral => (p.well, p.text_secondary),
    };
    // 高对比度下表面归零：靠 1px 白描边 + 语义色文字（01 §2.6）。
    let stroke_color = if p.high_contrast {
        p.hairline
    } else {
        match spec.tone {
            InfoTone::Neutral => p.hairline,
            _ => Color32::TRANSPARENT,
        }
    };
    let response = egui::Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0, stroke_color))
        .corner_radius(RADIUS_CONTROL)
        .inner_margin(egui::Margin {
            left: 14,
            right: 12,
            top: 10,
            bottom: 10,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                let glyph = ui.label(text(spec.tone.glyph(), 14.0, fg));
                glyph.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Label, true, spec.tone.glyph())
                });
                ui.vertical(|ui| {
                    ui.add(egui::Label::new(strong_text(&spec.title, 13.0, fg)).wrap());
                    ui.add(egui::Label::new(text(&spec.body, 12.0, fg)).wrap());
                });
            });
        })
        .response;
    // 左侧 3px 竖条（形状 + 位置编码，去掉颜色仍能看出这是一条提示）。
    let outer = response.rect;
    let bar = egui::Rect::from_min_size(
        egui::pos2(outer.left() + 1.0, outer.top() + 1.0),
        egui::vec2(3.0, (outer.height() - 2.0).max(0.0)),
    );
    ui.painter().rect_filled(
        bar,
        CornerRadius {
            nw: 2,
            sw: 2,
            ne: 0,
            se: 0,
        },
        fg,
    );
    let spoken = format!("{}：{}。{}", spec.tone.glyph(), spec.title, spec.body);
    let role = match spec.tone {
        InfoTone::Danger => egui::Role::Alert,
        _ => egui::Role::Label,
    };
    response.widget_info(|| egui::WidgetInfo::labeled(role, true, spoken.clone()));
}

/// 井（日志 / 只读块）：`surface.well` + hairline + 8px 圆角，纵向滚动不出现横向滚动。
fn well<R>(
    ui: &mut Ui,
    p: &Palette,
    max_height: f32,
    stick_to_bottom: bool,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> R {
    egui::Frame::new()
        .fill(p.well)
        .stroke(Stroke::new(1.0, p.hairline))
        .corner_radius(RADIUS_PANEL)
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ScrollArea::vertical()
                .max_height(max_height)
                .auto_shrink([false, true])
                .stick_to_bottom(stick_to_bottom)
                .show(ui, add_contents)
                .inner
        })
        .inner
}

fn button_width(ui: &Ui, label: &str) -> f32 {
    let galley = layout_galley(ui, label, FontId::proportional(13.0), Color32::PLACEHOLDER);
    galley.size().x + 28.0
}

fn button_text_color(p: &Palette, kind: ButtonKind, enabled: bool) -> Color32 {
    if !enabled {
        return p.text_disabled;
    }
    match kind {
        ButtonKind::Primary => p.brand_on,
        ButtonKind::Secondary => p.text_primary,
        ButtonKind::Ghost => p.text_secondary,
        ButtonKind::Danger => p.danger_text,
        ButtonKind::DangerSolid => p.danger_on,
    }
}

/// `(填充, 描边)`：01 §6.5 的四种按钮规格（危险实心只用于二次确认弹层，主界面没有）。
fn button_colors(
    p: &Palette,
    kind: ButtonKind,
    enabled: bool,
    hovered: bool,
    pressed: bool,
) -> (Color32, Color32) {
    if !enabled {
        return match kind {
            ButtonKind::Ghost => (Color32::TRANSPARENT, Color32::TRANSPARENT),
            _ => (p.well, p.hairline),
        };
    }
    match kind {
        ButtonKind::Primary => {
            let fill = if pressed {
                p.brand_fill_pressed
            } else if hovered {
                p.brand_fill_hover
            } else {
                p.brand_fill
            };
            (fill, fill)
        }
        ButtonKind::Secondary => {
            let fill = if pressed {
                p.pressed
            } else if hovered {
                p.hover
            } else {
                p.layer
            };
            (fill, p.stroke_control)
        }
        ButtonKind::Ghost => (Color32::TRANSPARENT, Color32::TRANSPARENT),
        ButtonKind::Danger => {
            let fill = if pressed {
                p.danger_pressed_soft
            } else if hovered {
                p.danger_bg
            } else {
                Color32::TRANSPARENT
            };
            (fill, p.danger_text)
        }
        ButtonKind::DangerSolid => {
            let fill = if pressed || hovered {
                p.danger_fill_hover
            } else {
                p.danger_fill
            };
            (fill, fill)
        }
    }
}

/// 自绘按钮：高 32、圆角 4、焦点环 2px、可访问名明确（01 §6.5 / §6.15，02 §7.5）。
fn button_labeled(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    kind: ButtonKind,
    enabled: bool,
    accessible_name: &str,
) -> egui::Response {
    let font = FontId::proportional(13.0);
    let width = button_width(ui, label);
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, CONTROL_H), sense);
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, accessible_name));
    if ui.is_rect_visible(rect) {
        let hovered = enabled && response.hovered();
        let pressed = enabled && response.is_pointer_button_down_on();
        let (fill, stroke) = button_colors(p, kind, enabled, hovered, pressed);
        let radius = CornerRadius::same(RADIUS_CONTROL);
        let mut color = button_text_color(p, kind, enabled);
        if enabled && kind == ButtonKind::Ghost && (hovered || pressed) {
            color = p.text_primary;
        }
        let galley = layout_galley(ui, label, font, color);
        let painter = ui.painter();
        if fill != Color32::TRANSPARENT {
            painter.rect_filled(rect, radius, fill);
        }
        if stroke != Color32::TRANSPARENT {
            painter.rect_stroke(
                rect,
                radius,
                Stroke::new(1.0, stroke),
                egui::StrokeKind::Inside,
            );
        }
        let pos = rect.center() - galley.size() / 2.0;
        painter.galley(pos, galley, color);
        if response.has_focus() {
            painter.rect_stroke(
                rect.expand(FOCUS_RING),
                CornerRadius::same(RADIUS_CONTROL + 2),
                Stroke::new(FOCUS_RING, p.focus_outer),
                egui::StrokeKind::Outside,
            );
            if matches!(
                kind,
                ButtonKind::Primary | ButtonKind::Danger | ButtonKind::DangerSolid
            ) {
                painter.rect_stroke(
                    rect,
                    radius,
                    Stroke::new(1.0, p.focus_inner),
                    egui::StrokeKind::Inside,
                );
            }
        }
    }
    response
}

fn button(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    kind: ButtonKind,
    enabled: bool,
) -> egui::Response {
    button_labeled(ui, p, label, kind, enabled, label)
}

/// 分段选择器单项（≤4 个版本时使用）：选中 = tint 底 + accent 1px + bold + ✓。
fn segment(ui: &mut Ui, p: &Palette, label: &str, selected: bool) -> egui::Response {
    let font = if selected {
        semibold(13.0)
    } else {
        FontId::proportional(13.0)
    };
    let check = if selected {
        Some(layout_galley(
            ui,
            "✓",
            FontId::proportional(12.0),
            p.accent_text,
        ))
    } else {
        None
    };
    let check_width = check
        .as_ref()
        .map(|galley| galley.size().x + 6.0)
        .unwrap_or(0.0);
    let galley = layout_galley(ui, label, font, p.text_primary);
    let width = 24.0 + check_width + galley.size().x;
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, CONTROL_H), egui::Sense::click());
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, label));
    if ui.is_rect_visible(rect) {
        let radius = CornerRadius::same(RADIUS_CONTROL);
        let painter = ui.painter();
        let fill = if selected {
            p.accent_tint
        } else if response.hovered() {
            p.hover
        } else {
            Color32::TRANSPARENT
        };
        if fill != Color32::TRANSPARENT {
            painter.rect_filled(rect, radius, fill);
        }
        let stroke = if selected {
            p.accent_fill
        } else {
            p.stroke_control
        };
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0, stroke),
            egui::StrokeKind::Inside,
        );
        let mut x = rect.left() + 12.0;
        if let Some(check) = check {
            let pos = egui::pos2(x, rect.center().y - check.size().y / 2.0);
            painter.galley(pos, check, p.accent_text);
            x += check_width;
        }
        let pos = egui::pos2(x, rect.center().y - galley.size().y / 2.0);
        painter.galley(pos, galley, p.text_primary);
        if response.has_focus() {
            painter.rect_stroke(
                rect.expand(FOCUS_RING),
                CornerRadius::same(RADIUS_CONTROL + 2),
                Stroke::new(FOCUS_RING, p.focus_outer),
                egui::StrokeKind::Outside,
            );
        }
    }
    response
}

/// 导航项：36px 单行、3px accent 药丸、hover 底、无副标题（说明进 tooltip/可访问描述）。
fn nav_item(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    description: &str,
    selected: bool,
) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, NAV_ITEM_H), egui::Sense::click());
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, selected, label));
    if ui.is_rect_visible(rect) {
        let radius = CornerRadius::same(RADIUS_CONTROL);
        let hovered = response.hovered();
        let painter = ui.painter();
        if selected {
            painter.rect_filled(rect, radius, p.accent_tint);
        } else if hovered {
            painter.rect_filled(rect, radius, p.hover);
        }
        if selected {
            // 三重编码里的「形状 + 位置」：3×16 药丸。
            let pill = egui::Rect::from_min_size(
                egui::pos2(rect.left(), rect.center().y - 8.0),
                egui::vec2(3.0, 16.0),
            );
            painter.rect_filled(pill, CornerRadius::same(2), p.accent_fill);
        }
        let color = if selected || hovered {
            p.text_primary
        } else {
            p.text_secondary
        };
        let font = if selected {
            semibold(13.0)
        } else {
            FontId::proportional(13.0)
        };
        let galley = layout_galley(ui, label, font, color);
        let pos = egui::pos2(rect.left() + 12.0, rect.center().y - galley.size().y / 2.0);
        painter.galley(pos, galley, color);
        if response.has_focus() {
            painter.rect_stroke(
                rect,
                radius,
                Stroke::new(FOCUS_RING, p.focus_outer),
                egui::StrokeKind::Outside,
            );
        }
    }
    response.on_hover_text(description)
}

/// 窗口控制键：46×32 命中区、圆角 4、关闭悬停红底；必须有中文可访问名（01 S5，02 §7.5）。
fn window_button(ui: &mut Ui, p: &Palette, kind: WinButton) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(WINBTN_SIZE, egui::Sense::click());
    let name = match kind {
        WinButton::Minimize => "最小化",
        WinButton::ToggleMaximize(false) => "最大化",
        WinButton::ToggleMaximize(true) => "还原",
        WinButton::Close => "关闭",
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let pressed = response.is_pointer_button_down_on();
        let is_close = matches!(kind, WinButton::Close);
        let fill = if is_close && (hovered || pressed) {
            Color32::from_rgb(0xC4, 0x2B, 0x1C)
        } else if pressed {
            p.pressed
        } else if hovered {
            p.hover
        } else {
            Color32::TRANSPARENT
        };
        let glyph_color = if is_close && (hovered || pressed) {
            Color32::WHITE
        } else {
            p.text_primary
        };
        let radius = CornerRadius::same(RADIUS_CONTROL);
        let painter = ui.painter();
        if fill != Color32::TRANSPARENT {
            painter.rect_filled(rect, radius, fill);
        }
        let center = rect.center();
        let half = 5.0;
        let stroke = Stroke::new(1.0, glyph_color);
        match kind {
            WinButton::Minimize => {
                painter.line_segment(
                    [
                        egui::pos2(center.x - half, center.y),
                        egui::pos2(center.x + half, center.y),
                    ],
                    stroke,
                );
            }
            WinButton::ToggleMaximize(false) => {
                painter.rect_stroke(
                    egui::Rect::from_center_size(center, egui::vec2(half * 2.0, half * 2.0)),
                    CornerRadius::ZERO,
                    stroke,
                    egui::StrokeKind::Inside,
                );
            }
            WinButton::ToggleMaximize(true) => {
                painter.rect_stroke(
                    egui::Rect::from_min_size(
                        egui::pos2(center.x - half + 2.0, center.y - half),
                        egui::vec2(half * 2.0 - 2.0, half * 2.0 - 2.0),
                    ),
                    CornerRadius::ZERO,
                    stroke,
                    egui::StrokeKind::Inside,
                );
                painter.rect_stroke(
                    egui::Rect::from_min_size(
                        egui::pos2(center.x - half, center.y - half + 2.0),
                        egui::vec2(half * 2.0 - 2.0, half * 2.0 - 2.0),
                    ),
                    CornerRadius::ZERO,
                    stroke,
                    egui::StrokeKind::Inside,
                );
            }
            WinButton::Close => {
                painter.line_segment(
                    [
                        egui::pos2(center.x - half, center.y - half),
                        egui::pos2(center.x + half, center.y + half),
                    ],
                    stroke,
                );
                painter.line_segment(
                    [
                        egui::pos2(center.x + half, center.y - half),
                        egui::pos2(center.x - half, center.y + half),
                    ],
                    stroke,
                );
            }
        }
        if response.has_focus() {
            painter.rect_stroke(
                rect.expand(FOCUS_RING),
                CornerRadius::same(RADIUS_CONTROL + 2),
                Stroke::new(FOCUS_RING, p.focus_outer),
                egui::StrokeKind::Outside,
            );
        }
    }
    response
}

fn run_self_test() -> Result<(), String> {
    let mut lines = Vec::new();
    let validation = validate_dictionaries();
    if !validation.ok {
        return Err(format!("内置字典校验失败：{:?}", validation.details));
    }
    lines.push("dictionary validation ok".to_string());
    let versions = list_versions();
    if versions.is_empty() {
        return Err("没有发现任何字典版本".to_string());
    }
    lines.push(format!("versions={}", versions.len()));

    // 材质判定只读探测（不打开窗口、不改系统设置）。
    let observation = glass::observe();
    let (state, reason) = glass::verdict(&observation);
    lines.push(format!(
        "material={:?} transparent_capable={} ({reason})",
        state,
        glass::viewport_can_be_transparent(&observation)
    ));

    let base = std::env::temp_dir().join(format!("gdzh-selftest-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let appdir = base.join("GitHubDesktop/app-3.6.10/resources/app");
    fs::create_dir_all(&appdir).map_err(|e| e.to_string())?;
    fs::write(appdir.join("main.js"), "\"About GitHub Desktop\"").map_err(|e| e.to_string())?;
    fs::write(appdir.join("renderer.js"), "\"Changes\"").map_err(|e| e.to_string())?;
    fs::write(appdir.join("package.json"), "{\"version\":\"3.6.10\"}")
        .map_err(|e| e.to_string())?;
    fs::write(base.join("GitHubDesktop/Update.exe"), "stub").map_err(|e| e.to_string())?;
    std::env::set_var("GITHUB_DESKTOP_ZH_LOCAL_DICT", base.join("local-dicts"));
    std::env::set_var("LOCALAPPDATA", base.join("localappdata"));
    let local = base.join("local-dicts/3.6.10");
    fs::create_dir_all(&local).map_err(|e| e.to_string())?;
    fs::write(local.join("main.js"), "\"关于\"").map_err(|e| e.to_string())?;
    fs::write(local.join("renderer.js"), "\"更改\"").map_err(|e| e.to_string())?;

    let applied = apply_version(appdir.to_string_lossy().as_ref(), "3.6.10", false);
    if !applied.ok {
        return Err(format!("apply failed: {:?}", applied.details));
    }
    if fs::read_to_string(appdir.join("main.js")).map_err(|e| e.to_string())? != "\"关于\"" {
        return Err("apply did not write dictionary main.js".to_string());
    }
    let restored = restore(appdir.to_string_lossy().as_ref());
    if !restored.ok {
        return Err(format!("restore failed: {:?}", restored.details));
    }
    if fs::read_to_string(appdir.join("main.js")).map_err(|e| e.to_string())?
        != "\"About GitHub Desktop\""
    {
        return Err("restore did not restore original main.js".to_string());
    }
    lines.push("apply/restore ok".to_string());

    let update = update_state(Some(appdir.to_string_lossy().as_ref()));
    if update["state"] != "enabled" {
        return Err(format!("unexpected update state: {update}"));
    }
    let disabled = set_auto_update_disabled(true, Some(appdir.to_string_lossy().as_ref()));
    if !disabled.ok {
        return Err(format!("disable update failed: {:?}", disabled.details));
    }
    let enabled = set_auto_update_disabled(false, Some(appdir.to_string_lossy().as_ref()));
    if !enabled.ok {
        return Err(format!("enable update failed: {:?}", enabled.details));
    }
    lines.push("updater toggle ok".to_string());

    let home = base.join("copilot");
    fs::create_dir_all(&home).map_err(|e| e.to_string())?;
    std::env::set_var("COPILOT_HOME", &home);
    fs::write(home.join("copilot-instructions.md"), "keep\n").map_err(|e| e.to_string())?;
    let saved = save_global_commit_instructions("使用中文提交说明", None)
        .map_err(|e| format!("copilot save failed: {e}"))?;
    if !saved.changed {
        return Err("copilot save reported no change".to_string());
    }
    let loaded =
        load_global_commit_instructions().map_err(|e| format!("copilot load failed: {e}"))?;
    if loaded.prompt != "使用中文提交说明" || !loaded.other_instructions.contains("keep") {
        return Err("copilot load mismatch".to_string());
    }
    lines.push("copilot ok".to_string());
    let _ = fs::remove_dir_all(&base);
    for line in &lines {
        println!("{line}");
    }
    println!("SELF-TEST OK");
    Ok(())
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("{} v{}", gdzh_core::APP_TITLE, gdzh_core::APP_VERSION);
        return Ok(());
    }
    if args.iter().any(|a| a == "--self-test") {
        match run_self_test() {
            Ok(()) => std::process::exit(0),
            Err(error) => {
                eprintln!("SELF-TEST FAILED: {error}");
                std::process::exit(1);
            }
        }
    }

    // 路线 B：只有 Win11 22H2+（build ≥ 22621）才创建透明窗口并尝试 DWM 系统背景；
    // Win10 全系与 Win11 21H2 保持不透明窗口，且运行期永不调用任何 DWM 材质 API。
    let observation = glass::observe();
    let (material, reason) = glass::verdict(&observation);

    // 启动居中：按**主屏工作区**（已排除任务栏）+ 有效 DPI 算逻辑坐标，
    // 而不是 NativeOptions::centered（它用整块 monitor.size()/2，既不含任务栏也不 clamp）。
    let layout = match window::primary_screen() {
        Some(screen) => window::layout_in_work_area(
            screen.work,
            screen.scale,
            DEFAULT_WINDOW,
            MIN_WINDOW,
            ENGINE_FLOOR,
            LAUNCH_MARGIN,
        ),
        None => LaunchLayout::fallback(DEFAULT_WINDOW, MIN_WINDOW),
    };

    let startup = Startup {
        material,
        reason,
        transparent: glass::viewport_can_be_transparent(&observation),
        layout,
    };
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("GitHub Desktop 汉化工具")
        .with_decorations(false)
        .with_resizable(true)
        .with_inner_size(layout.size)
        .with_min_inner_size(layout.min_size);
    if !layout.fallback {
        viewport = viewport.with_position(layout.position);
    }
    if let Some(icon) = decode_app_icon() {
        viewport = viewport.with_icon(icon);
    }
    if startup.transparent {
        // winit 的 with_transparent 只打开逐像素 alpha（内部用空 region 的
        // DwmEnableBlurBehindWindow），**不产生模糊**；真正的系统材质来自 DWM 背景。
        viewport = viewport.with_transparent(true);
    }
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        viewport,
        // 非 Windows / 读不到工作区时回落到 eframe 的整屏居中
        centered: layout.fallback,
        // 不记忆窗口位置/尺寸：每次启动都按工作区重新居中（persistence feature 未开启）
        persist_window: false,
        ..Default::default()
    };
    eframe::run_native(
        "GitHub Desktop 汉化工具",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(cc, startup)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- 首页 InfoBar 判定（02 §4.1 状态矩阵的纯函数部分） ----

    #[test]
    fn home_info_bar_is_silent_when_version_matches() {
        let spec = home_info_bar(
            false,
            None,
            "",
            Some("4.0.1"),
            Some("4.0.1"),
            false,
            false,
            true,
        );
        assert!(spec.is_none(), "版本匹配时不得出现 InfoBar");
    }

    #[test]
    fn home_info_bar_warns_when_selected_dictionary_is_local() {
        let spec = home_info_bar(
            false,
            None,
            "",
            Some("4.0.1"),
            Some("4.0.1"),
            true,
            false,
            true,
        )
        .expect("本地字典必须有来源提示");
        assert_eq!(spec.tone, InfoTone::Warn);
        assert!(spec.title.contains("本地"));
        assert!(spec.body.contains("可信"));
    }

    #[test]
    fn close_transition_and_gate_cover_modal_exit() {
        assert_eq!(
            confirm_close_transition(ConfirmAction::DiscardAndClose),
            (true, true)
        );
        assert_eq!(
            confirm_close_transition(ConfirmAction::SaveAndClose),
            (false, true)
        );
        assert_eq!(
            confirm_close_transition(ConfirmAction::Cancel),
            (false, false)
        );
        assert_eq!(
            confirm_close_transition(ConfirmAction::DisableUpdate),
            (false, false)
        );
        // 弹层关闭且草稿已复位/已保存后不再拦截系统关闭请求。
        assert!(!close_request_blocked(false, false));
        assert!(close_request_blocked(true, false));
        assert!(close_request_blocked(false, true));
    }

    #[test]
    fn home_info_bar_reports_dirty_path_as_warn() {
        let spec = home_info_bar(
            true,
            None,
            "",
            Some("4.0.1"),
            Some("4.0.1"),
            false,
            false,
            true,
        )
        .expect("路径脏态必须有 InfoBar");
        assert_eq!(spec.tone, InfoTone::Warn);
        assert!(spec.title.contains("路径已修改"));
        assert_eq!(spec.body, PATH_DIRTY_HINT);
    }

    #[test]
    fn home_info_bar_blocks_unwritable_install_as_danger() {
        // app.asar 单包 / 不完整安装：阻断信息不可隐藏在灰字里。
        for layout in ["asar", "incomplete"] {
            let spec = home_info_bar(
                false,
                Some(layout),
                "",
                Some("4.0.1"),
                Some("4.0.1"),
                false,
                false,
                true,
            )
            .expect("不可改写的安装必须有 InfoBar");
            assert_eq!(spec.tone, InfoTone::Danger, "{layout}");
            assert_eq!(spec.title, "当前安装不能写入");
            assert!(!spec.body.is_empty(), "{layout}: 必须给出原因");
        }
        // 具体原因（core 给的 errors）优先于兜底文案。
        let spec = home_info_bar(
            false,
            Some("incomplete"),
            "缺少 renderer.js",
            None,
            None,
            false,
            false,
            false,
        )
        .unwrap();
        assert_eq!(spec.body, "缺少 renderer.js");
    }

    #[test]
    fn home_info_bar_separates_mismatch_and_missing_dictionary() {
        // 客户端版本不在字典里 → warn（下一步：去字典页导入）。
        let missing = home_info_bar(
            false,
            None,
            "",
            Some("4.2.0"),
            Some("3.6.10"),
            false,
            false,
            false,
        )
        .unwrap();
        assert_eq!(missing.tone, InfoTone::Warn);
        assert!(missing.title.contains("4.2.0"));
        assert!(missing.body.contains("导入"));

        // 客户端版本在字典里但用户选了别的 → danger（下一步：切版本）。
        let mismatch = home_info_bar(
            false,
            None,
            "",
            Some("4.0.1"),
            Some("3.6.10"),
            false,
            false,
            true,
        )
        .unwrap();
        assert_eq!(mismatch.tone, InfoTone::Danger);
        assert_eq!(mismatch.title, "版本不匹配");
        assert!(mismatch.body.contains("4.0.1") && mismatch.body.contains("3.6.10"));
    }

    #[test]
    fn home_info_bar_warns_when_no_dictionary_and_stays_quiet_when_version_unknown() {
        let empty =
            home_info_bar(false, None, "", Some("4.0.1"), None, false, true, false).unwrap();
        assert_eq!(empty.tone, InfoTone::Warn);
        assert_eq!(empty.title, "还没有可用字典");

        // 版本未知：由章节内行内说明承担，不占用 InfoBar（02 §4.1）。
        assert!(home_info_bar(false, None, "", None, Some("4.0.1"), false, false, true).is_none());
        // 未检测到客户端：首屏不报警。
        assert!(home_info_bar(false, None, "", None, None, false, false, true).is_none());
    }

    #[test]
    fn dictionary_and_copilot_info_bar_predicates() {
        let versions = vec![
            ("4.0.1".to_string(), "内置".to_string()),
            ("3.6.10".to_string(), "内置".to_string()),
        ];
        assert!(!dictionary_has_local_source(&versions));
        let with_local = vec![
            ("4.0.1".to_string(), "内置".to_string()),
            ("3.5.0".to_string(), "本地".to_string()),
        ];
        assert!(dictionary_has_local_source(&with_local));

        // Copilot：只有「读取失败/保存失败」才是阻断条件。
        assert!(copilot_status_blocked("读取失败：拒绝访问"));
        assert!(copilot_status_blocked("保存失败：文件被占用"));
        assert!(!copilot_status_blocked("已读取全局指令文件"));
        assert!(!copilot_status_blocked("已保存受管提示词"));
        assert!(!copilot_status_blocked("已清空输入，保存后会移除受管区块"));
        assert!(!copilot_status_blocked(""));
    }

    // ---- 内容层度量（01 §4.6.2） ----

    #[test]
    fn metrics_follow_logical_width_and_height_tiers() {
        // 宽版 / 标准高（1000×680）
        let wide = metrics(1000.0, 680.0);
        assert_eq!(wide, metrics(1500.0, 900.0));
        assert_eq!(wide, metrics(1000.0, 600.0));
        assert_eq!(wide.pad_x, 24.0);
        assert_eq!(wide.pad_y, 20.0);
        assert_eq!(wide.section_gap, 24.0);
        assert_eq!(wide.well_height, 160.0);

        // 中版（720–899）
        let mid = metrics(800.0, 560.0);
        assert_eq!(mid.pad_x, 20.0);
        assert_eq!(mid.pad_y, 16.0);
        assert_eq!(mid.section_gap, 20.0);
        assert_eq!(mid.well_height, 140.0);

        // 兜底宽（<720）
        assert_eq!(metrics(640.0, 680.0).pad_x, 16.0);

        // 最紧凑高（<520）与兜底高（<380）只压纵向度量
        let tight = metrics(1000.0, 460.0);
        assert_eq!(tight.pad_x, 24.0);
        assert_eq!(tight.pad_y, 12.0);
        assert_eq!(tight.well_height, 120.0);
        let floor = metrics(1000.0, 360.0);
        assert_eq!(floor.pad_x, 24.0);
        assert_eq!(floor.pad_y, 12.0);
        assert_eq!(floor.well_height, 100.0);
    }

    // ---- 按钮 / 徽标的纯逻辑 ----

    #[test]
    fn danger_solid_button_only_used_in_confirm_dialogs() {
        // 危险实心：填充与文字取自 danger.fill / danger.on（弹层确认键专用）。
        for dark in [false, true] {
            let p = theme::solid_palette(dark);
            assert_eq!(
                button_text_color(&p, ButtonKind::DangerSolid, true),
                p.danger_on
            );
            let (fill, stroke) = button_colors(&p, ButtonKind::DangerSolid, true, false, false);
            assert_eq!(fill, p.danger_fill);
            assert_eq!(stroke, p.danger_fill);
            let (hover_fill, _) = button_colors(&p, ButtonKind::DangerSolid, true, true, false);
            assert_eq!(hover_fill, p.danger_fill_hover);
            // 禁用时与其它按钮一致：well 底 + hairline 边 + text.disabled。
            let (dis_fill, dis_stroke) =
                button_colors(&p, ButtonKind::DangerSolid, false, false, false);
            assert_eq!(dis_fill, p.well);
            assert_eq!(dis_stroke, p.hairline);
            assert_eq!(
                button_text_color(&p, ButtonKind::DangerSolid, false),
                p.text_disabled
            );
        }
    }

    #[test]
    fn editing_path_invalidates_detection_and_blocks_writes() {
        // 已检测到某个目录、版本匹配 → 可以应用。
        assert!(!path_is_dirty(
            Some("D:/GitHubDesktop/app-4.0.1/resources/app"),
            "D:/GitHubDesktop/app-4.0.1/resources/app"
        ));
        assert!(apply_allowed(false, true, true, true));

        // 用户把输入框改成另一个目录，但还没按 Enter / 点「检测」：结论必须立刻失效。
        let dirty = path_is_dirty(
            Some("D:/GitHubDesktop/app-4.0.1/resources/app"),
            "D:/GitHubDesktop/app-3.6.10/resources/app",
        );
        assert!(dirty, "编辑路径后必须标记为脏");
        assert!(
            !apply_allowed(dirty, true, true, true),
            "路径已编辑但未重新检测时禁止写入"
        );

        // 尾部空白与引号不算编辑（与 inspect_current 的规范化一致）。
        assert!(!path_is_dirty(
            Some("D:/GitHubDesktop/app-4.0.1/resources/app"),
            "  \"D:/GitHubDesktop/app-4.0.1/resources/app\"  ",
        ));
    }

    #[test]
    fn detection_after_edit_reenables_apply_only_when_matched() {
        // 重新检测后脏标记清零；只有版本匹配且目录可用时才允许应用。
        let dirty = path_is_dirty(Some("D:/x/resources/app"), "D:/x/resources/app");
        assert!(!dirty);
        assert!(apply_allowed(false, true, true, true));
        // 版本不匹配 / 版本未知（version_matched=false）仍然不允许。
        assert!(!apply_allowed(false, true, false, true));
        // 目录不可改写（asar / 不完整）。
        assert!(!apply_allowed(false, false, true, true));
        // 选中的版本不在字典目录里（例如本地字典被删）。
        assert!(!apply_allowed(false, true, true, false));
        // 没有任何检测结论时同样不允许。
        assert!(!path_is_dirty(None, "D:/whatever"));
        assert!(!apply_allowed(true, true, true, true));
    }

    #[test]
    fn nav_width_follows_logical_width_tiers() {
        assert_eq!(nav_width(1500.0), 208.0);
        assert_eq!(nav_width(900.0), 208.0);
        assert_eq!(nav_width(899.0), 192.0);
        assert_eq!(nav_width(720.0), 192.0);
        assert_eq!(nav_width(719.0), 148.0);
        assert_eq!(nav_width(640.0), 148.0);
    }

    #[test]
    fn minimum_window_contract_is_720x460() {
        // 01 §4.6.1 / 02 Q13：最小窗口 720×460（原 780×540）。
        assert_eq!(MIN_WINDOW, [720.0, 460.0]);
        assert_eq!(DEFAULT_WINDOW, [1000.0, 680.0]);
    }

    #[test]
    fn failure_status_messages_use_neutral_user_copy() {
        for code in [
            "version_mismatch",
            "target_missing",
            "appdir_missing",
            "dictionary_missing",
            "apply_failed",
            "restore_failed",
            "no_backup",
            "backup_incomplete",
            "unsupported_install",
            "update_missing",
            "update_inconsistent",
            "update_failed",
            "update_not_persisted",
            "dictionary_import_failed",
            "source_invalid",
            "version_unknown",
            "version_conflict",
            "manifest_missing",
            "manifest_invalid",
            "dictionary_mismatch",
            "unknown_future_code",
        ] {
            let text = failure_status_message(code);
            assert!(
                text.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)),
                "{code}"
            );
            assert!(
                !text.contains('_') && !text.contains(code),
                "{code} leaked into {text}"
            );
        }
    }

    #[test]
    fn path_mask_and_redaction_hide_windows_username() {
        let raw = r"C:\Users\AliceSmith\AppData\Local\GitHubDesktop\app-4.0.1\resources\app";
        let masked = mask_user_path(raw);
        assert!(
            !masked.contains("AliceSmith"),
            "mask leaked username: {masked}"
        );
        assert!(
            masked.contains("GitHubDesktop"),
            "mask lost context: {masked}"
        );
        let log = format!("目标安装：{raw}\n导入 C:/Users/AliceSmith/Downloads 失败");
        let redacted = redact_user_paths(&log);
        assert!(
            !redacted.contains("AliceSmith"),
            "redaction leaked username: {redacted}"
        );
        assert!(redacted.contains("<本机用户>"));
        assert!(redacted.contains("GitHubDesktop"));
    }

    #[test]
    fn copilot_other_summary_hides_original_lines() {
        let raw = "个人姓名和内部项目规则\n第二行私有约定";
        let summary = other_instructions_summary(raw);
        assert!(summary.contains('2'));
        assert!(!summary.contains("内部项目") && !summary.contains("私有约定"));
    }
}
