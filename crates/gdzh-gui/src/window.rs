//! 启动窗口几何：**主屏「工作区」居中**（纯函数 + 只读 Win32 读取）。
//!
//! 用户硬要求：程序首次启动默认居中于屏幕，任何用户缩放比 / 分辨率都居中。
//! `eframe::NativeOptions::centered` 只是把整块 `monitor.size() / 2` 当作中心：
//! 既**不含任务栏**（任务栏会吃掉底部空间，视觉上偏下），也**不 clamp** 比可用区更大的
//! 默认窗口（1000×680 在 1366×768@150% 下会顶出屏幕）。所以在 Windows 上改成自己算：
//!
//! 1. `MonitorFromPoint({0,0}, MONITOR_DEFAULTTOPRIMARY)` + `GetMonitorInfoW` 取主屏
//!    **工作区** `rcWork`（已排除任务栏），单位是物理像素；
//! 2. `GetDpiForMonitor(MDT_EFFECTIVE_DPI)`（失败回退 `GetDpiForSystem`）取有效缩放；
//! 3. 把 `rcWork` 换成逻辑像素，扣安全边距后取
//!    `size = min(默认窗口, 可用区)`，动态最小尺寸 = `min(最小窗口, 可用区)`；
//! 4. `pos = 工作区左上 + (工作区逻辑尺寸 - 窗口尺寸) / 2`，四舍五入到整数逻辑像素。
//!
//! 全部计算在 [`layout_in_work_area`] 里，是**纯函数**（可单测矩阵见文件末尾）；
//! Win32 读取在 [`primary_screen`]，只读、失败安全（返回 `None` 由调用方回落
//! `centered` + 默认尺寸）。启动后 [`LaunchLayout::correction`] 还提供一次「实际位置
//! 与目标中心偏差过大则纠正」的判据，用于首帧后复核（不同 DPI 下 winit 的逻辑→物理
//! 换算可能取整 1px）。
//!
//! 另一个用户硬要求：**无边框窗口也必须能拖动、能改大小**。
//! winit 的无边框窗口整块都是客户区（`WM_NCCALCSIZE` 抹掉非客户区），默认
//! `WM_NCHITTEST` 只会返回 `HTCLIENT`，于是既拖不动、边角也不能缩放。
//! 这里用 `SetWindowSubclass` 在 `WM_NCHITTEST` 上补回系统命中：
//! 顶部标题栏（40 逻辑像素，右上三个窗口按钮除外）→ `HTCAPTION`（系统拖动 +
//! 双击最大化/还原 + 右键系统菜单）；四边四角（8 逻辑像素，按 DPI 缩放）→
//! `HTLEFT/HTRIGHT/…`（系统缩放）。命中判定是纯函数 [`hit_test`]，有单测覆盖。

/// 安全边距（每侧逻辑像素）。两侧合计 8，与 `01-visual-direction.md` §4.6.1
/// 「可用区 = 屏幕逻辑尺寸 − 任务栏 − 8 边距」一致。
pub const LAUNCH_MARGIN: f32 = 4.0;

/// 工程兜底尺寸：可用区比它还小时，最小尺寸随可用区一起降（但不低于可用区），
/// 与 `01-visual-direction.md` §4.6.1 的「工程兜底 640×420」口径一致。
pub const ENGINE_FLOOR: [f32; 2] = [640.0, 420.0];

/// 工作区逻辑尺寸低于此值时认为读数不可信 → 回落 `centered`。
const MIN_USABLE_WORK: [f32; 2] = [320.0, 240.0];

// ---------------------------------------------------------------------------
// 无边框窗口的系统命中（拖动 / 缩放）
// ---------------------------------------------------------------------------

/// 可用于缩放窗口的边缘宽度（逻辑像素，按 DPI 放大）。
///
/// 取 8：内容层的横向内边距最小 16（兜底档），浮动的 6px 滚动条永远不会落进这条热区，
/// 因此拖滚动条不会被误判成缩放。
pub const RESIZE_BORDER: f32 = 8.0;
/// 标题栏高度（逻辑像素），与 `main.rs` 的 `TITLEBAR_H` 一致。
pub const TITLEBAR_HEIGHT: f32 = 40.0;
/// 右上角三个窗口按钮占位宽度（3 × 46 逻辑像素）——这段保持 `HTCLIENT`，否则点不到按钮。
pub const WINDOW_BUTTONS_WIDTH: f32 = 3.0 * 46.0;

/// `WM_NCHITTEST` 的命中结论（只覆盖我们需要改写的几类）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HitZone {
    /// 交给 egui 正常处理点击
    Client,
    /// 标题栏空白/文字：交给系统拖动（含双击最大化、右键系统菜单）
    Caption,
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl HitZone {
    /// `HT*` 常量值（`windows_sys::Win32::UI::WindowsAndMessaging::HT*`）。
    pub fn ht_code(self) -> isize {
        match self {
            Self::Client => 1,       // HTCLIENT
            Self::Caption => 2,      // HTCAPTION
            Self::Left => 10,        // HTLEFT
            Self::Right => 11,       // HTRIGHT
            Self::Top => 12,         // HTTOP
            Self::TopLeft => 13,     // HTTOPLEFT
            Self::TopRight => 14,    // HTTOPRIGHT
            Self::Bottom => 15,      // HTBOTTOM
            Self::BottomLeft => 16,  // HTBOTTOMLEFT
            Self::BottomRight => 17, // HTBOTTOMRIGHT
        }
    }
}

/// **纯函数**：客户区坐标（物理像素）→ 系统命中的区域。
///
/// - 非最大化时先判四边四角（宽 `border = RESIZE_BORDER × scale`，按 DPI 放大）；
/// - 再判标题栏（高 `TITLEBAR_HEIGHT × scale`），右上三个窗口按钮那段返回 `Client`；
/// - 其余（含最大化的边角）返回 `Client`，让 egui 正常处理点击。
///
/// 允许坐标略微超出客户区（拖动缩放时指针会在窗口外），超过一个热区宽度之后返回 `Client`。
pub fn hit_test(x: f32, y: f32, width: f32, height: f32, scale: f32, maximized: bool) -> HitZone {
    if !(width > 0.0 && height > 0.0) {
        return HitZone::Client;
    }
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let border = RESIZE_BORDER * scale;
    if x < -border || y < -border || x > width + border || y > height + border {
        return HitZone::Client;
    }
    if !maximized {
        let left = x < border;
        let right = x > width - border;
        let top = y < border;
        let bottom = y > height - border;
        match (left, right, top, bottom) {
            (true, _, true, _) => return HitZone::TopLeft,
            (_, true, true, _) => return HitZone::TopRight,
            (true, _, _, true) => return HitZone::BottomLeft,
            (_, true, _, true) => return HitZone::BottomRight,
            (true, _, _, _) => return HitZone::Left,
            (_, true, _, _) => return HitZone::Right,
            (_, _, true, _) => return HitZone::Top,
            (_, _, _, true) => return HitZone::Bottom,
            _ => {}
        }
    }
    let caption_h = TITLEBAR_HEIGHT * scale;
    let buttons_w = (WINDOW_BUTTONS_WIDTH * scale).min(width);
    if y < caption_h && x < width - buttons_w {
        return HitZone::Caption;
    }
    HitZone::Client
}

/// 给顶层窗口装 `WM_NCHITTEST` 子类（幂等；子类随窗口销毁自动摘除，`comctl32` 负责）。
///
/// 返回 `true` 表示本次安装成功（重复调用时 `SetWindowSubclass` 也会成功，用
/// [`HitTestGuard`] 记录「已安装」避免重复安装）。
#[cfg(windows)]
pub fn install_hit_test(hwnd: isize) -> bool {
    use windows_sys::Win32::UI::Shell::SetWindowSubclass;
    if hwnd == 0 {
        return false;
    }
    // SAFETY: hwnd 来自 eframe/winit 的顶层窗口；回调是本模块的静态函数，refdata 为 0。
    let ok = unsafe {
        SetWindowSubclass(
            hwnd as windows_sys::Win32::Foundation::HWND,
            Some(hit_test_proc),
            HIT_TEST_SUBCLASS_ID,
            0,
        )
    };
    ok != 0
}

/// 子类 id（'gdzh'）。
#[cfg(windows)]
const HIT_TEST_SUBCLASS_ID: usize = 0x6764_7A68;

#[cfg(windows)]
unsafe extern "system" fn hit_test_proc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
    _id: usize,
    _refdata: usize,
) -> windows_sys::Win32::Foundation::LRESULT {
    use windows_sys::Win32::UI::Shell::DefSubclassProc;
    use windows_sys::Win32::UI::WindowsAndMessaging::WM_NCHITTEST;
    if msg == WM_NCHITTEST {
        // SAFETY: 先让默认/下层过程算一遍，只改写它本来判成 HTCLIENT 的点，
        // 不破坏滚动条、按钮、输入框等既有命中。
        let default = unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
        if default == HitZone::Client.ht_code() {
            // SAFETY: lparam 是 WM_NCHITTEST 的屏幕坐标打包，hwnd 有效。
            let zone = unsafe { hit_zone_at(hwnd, lparam) };
            if zone != HitZone::Client {
                return zone.ht_code();
            }
        }
        return default;
    }
    // SAFETY: 其他消息原样传给下层窗口过程。
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

/// 读取窗口状态并算出命中区域（物理像素坐标）。
#[cfg(windows)]
unsafe fn hit_zone_at(
    hwnd: windows_sys::Win32::Foundation::HWND,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> HitZone {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
    use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetClientRect, IsZoomed};

    // lparam 低 16 位是 x、高 16 位是 y（屏幕坐标，有符号）。
    let sx = (lparam & 0xFFFF) as u16 as i16 as i32;
    let sy = ((lparam >> 16) & 0xFFFF) as u16 as i16 as i32;
    let mut pt = POINT { x: sx, y: sy };
    // SAFETY: pt 是本地有效指针；hwnd 有效。
    if unsafe { ScreenToClient(hwnd, &mut pt) } == 0 {
        return HitZone::Client;
    }
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: rc 是本地有效指针；hwnd 有效。
    if unsafe { GetClientRect(hwnd, &mut rc) } == 0 {
        return HitZone::Client;
    }
    // SAFETY: 只读查询。
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    let scale = if dpi >= 48 { dpi as f32 / 96.0 } else { 1.0 };
    // SAFETY: 只读查询。
    let maximized = unsafe { IsZoomed(hwnd) } != 0;
    hit_test(
        pt.x as f32,
        pt.y as f32,
        (rc.right - rc.left) as f32,
        (rc.bottom - rc.top) as f32,
        scale,
        maximized,
    )
}

/// 物理像素矩形（`GetMonitorInfoW` 的 `rcWork`）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorkArea {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl WorkArea {
    pub fn width(self) -> f32 {
        self.right - self.left
    }

    pub fn height(self) -> f32 {
        self.bottom - self.top
    }
}

/// 启动布局结果（全部是**逻辑像素**，除 `work_physical` 保留原始物理读数便于写日志）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaunchLayout {
    /// 启动时窗口内尺寸
    pub size: [f32; 2],
    /// 启动时最小内尺寸（只在工作区装不下最小窗口时才会低于 720×460）
    pub min_size: [f32; 2],
    /// 启动时窗口左上角（逻辑坐标，主屏原点为 0）
    pub position: [f32; 2],
    pub scale: f32,
    /// 工作区逻辑尺寸
    pub work_logical: [f32; 2],
    /// 工作区左上角（逻辑坐标；任务栏在左侧时为正值）
    pub work_origin: [f32; 2],
    /// 工作区物理读数 `[left, top, right, bottom]`，只用于日志
    pub work_physical: [f32; 4],
    /// 最小尺寸被降低过（工作区确实容纳不下 720×460）
    pub min_lowered: bool,
    /// 读不到工作区：调用方应回落 `centered: true` + 默认尺寸
    pub fallback: bool,
}

impl LaunchLayout {
    /// 读不到工作区时的保守回退（eframe `centered` + 默认尺寸与最小尺寸）。
    pub fn fallback(desired: [f32; 2], min_size: [f32; 2]) -> Self {
        Self {
            size: desired,
            min_size,
            position: [0.0, 0.0],
            scale: 1.0,
            work_logical: [0.0, 0.0],
            work_origin: [0.0, 0.0],
            work_physical: [0.0; 4],
            min_lowered: false,
            fallback: true,
        }
    }

    /// 工作区中心（逻辑坐标）。
    pub fn work_center(&self) -> [f32; 2] {
        [
            self.work_origin[0] + self.work_logical[0] / 2.0,
            self.work_origin[1] + self.work_logical[1] / 2.0,
        ]
    }

    /// 窗口实际中心（逻辑坐标）偏离工作区中心超过 `tolerance` 时，返回应当发送的
    /// 目标位置；否则返回 `None`（已经居中，不再打扰用户）。
    pub fn correction(&self, window_center: [f32; 2], tolerance: f32) -> Option<[f32; 2]> {
        if self.fallback {
            return None;
        }
        let target = self.work_center();
        if (window_center[0] - target[0]).abs() > tolerance
            || (window_center[1] - target[1]).abs() > tolerance
        {
            Some(self.position)
        } else {
            None
        }
    }

    /// 日志用的单行几何摘要（`win=… pos=… work=… scale=…`）。
    pub fn log_line(&self) -> String {
        format!(
            "启动几何：win={:.0}x{:.0} pos=({:.0},{:.0}) min={:.0}x{:.0}{} work={:.0}x{:.0} work_phys=({:.0},{:.0})-({:.0},{:.0}) scale={:.2}{}",
            self.size[0],
            self.size[1],
            self.position[0],
            self.position[1],
            self.min_size[0],
            self.min_size[1],
            if self.min_lowered { "（已按可用区降低）" } else { "" },
            self.work_logical[0],
            self.work_logical[1],
            self.work_physical[0],
            self.work_physical[1],
            self.work_physical[2],
            self.work_physical[3],
            self.scale,
            if self.fallback {
                "（工作区读取失败，回落 eframe centered）"
            } else {
                ""
            }
        )
    }
}

/// **纯函数**：在主屏工作区里居中的启动布局。
///
/// - `work`：物理像素工作区（`rcWork`，已排除任务栏）；
/// - `scale`：有效缩放（物理像素 / 逻辑像素，例如 125% = 1.25）；
/// - `desired` / `min_size`：默认窗口与最小窗口（逻辑像素）；
/// - `floor`：工程兜底（逻辑像素）；
/// - `margin`：每侧安全边距（逻辑像素）。
///
/// 不变式（见文件末尾单测）：`min_size ≤ size ≤ 可用区 ≤ 工作区`，窗口中心 == 工作区中心。
pub fn layout_in_work_area(
    work: WorkArea,
    scale: f32,
    desired: [f32; 2],
    min_size: [f32; 2],
    floor: [f32; 2],
    margin: f32,
) -> LaunchLayout {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let work_logical = [work.width() / scale, work.height() / scale];
    if !(work.width() > 0.0 && work.height() > 0.0)
        || work_logical[0] < MIN_USABLE_WORK[0]
        || work_logical[1] < MIN_USABLE_WORK[1]
    {
        return LaunchLayout::fallback(desired, min_size);
    }
    let origin = [work.left / scale, work.top / scale];
    let margin = margin.max(0.0);
    let avail = [
        (work_logical[0] - 2.0 * margin).max(1.0),
        (work_logical[1] - 2.0 * margin).max(1.0),
    ];

    let mut size = [0.0f32; 2];
    let mut min = [0.0f32; 2];
    for axis in 0..2 {
        // 动态最小尺寸：平时就是 720×460；只有工作区装不下时才降到可用区。
        let floor_here = floor[axis].min(avail[axis]);
        min[axis] = min_size[axis].min(avail[axis]).max(floor_here);
        // 启动尺寸：默认窗口与可用区取小者，且永不低于（动态）最小尺寸、永不超出可用区。
        size[axis] = desired[axis]
            .min(avail[axis])
            .max(min[axis])
            .min(avail[axis]);
    }

    let position = [
        (origin[0] + (work_logical[0] - size[0]) / 2.0).round(),
        (origin[1] + (work_logical[1] - size[1]) / 2.0).round(),
    ];

    LaunchLayout {
        size,
        min_size: min,
        position,
        scale,
        work_logical,
        work_origin: origin,
        work_physical: [work.left, work.top, work.right, work.bottom],
        min_lowered: min[0] < min_size[0] - 0.01 || min[1] < min_size[1] - 0.01,
        fallback: false,
    }
}

/// 主屏工作区 + 有效缩放（只读 Win32）。任一读取失败 → `None`。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PrimaryScreen {
    pub work: WorkArea,
    pub scale: f32,
}
/// 只读：主屏工作区与有效 DPI 缩放。**不**改任何系统设置、不创建窗口。
#[cfg(windows)]
pub fn primary_screen() -> Option<PrimaryScreen> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
    };
    // SAFETY: 全是只读查询；POINT 是栈上值，MONITORINFO 由本函数提供有效指针。
    unsafe {
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        if monitor.is_null() {
            return None;
        }
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return None;
        }
        let work = WorkArea {
            left: info.rcWork.left as f32,
            top: info.rcWork.top as f32,
            right: info.rcWork.right as f32,
            bottom: info.rcWork.bottom as f32,
        };
        let dpi = monitor_dpi(monitor);
        Some(PrimaryScreen {
            work,
            scale: (dpi as f32) / 96.0,
        })
    }
}

/// `GetDpiForMonitor(MDT_EFFECTIVE_DPI)` → 失败回退 `GetDpiForSystem()` → 再失败 96。
#[cfg(windows)]
fn monitor_dpi(monitor: windows_sys::Win32::Graphics::Gdi::HMONITOR) -> u32 {
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForSystem, MDT_EFFECTIVE_DPI};
    let mut dpi_x: u32 = 0;
    let mut dpi_y: u32 = 0;
    // SAFETY: 传入有效的 HMONITOR 与两个栈上 u32 指针。
    let hr = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
    if hr >= 0 && dpi_x >= 48 {
        return dpi_x;
    }
    // SAFETY: 无参数只读查询。
    let system_dpi = unsafe { GetDpiForSystem() };
    if system_dpi >= 48 {
        system_dpi
    } else {
        96
    }
}

#[cfg(not(windows))]
pub fn primary_screen() -> Option<PrimaryScreen> {
    // 非 Windows 平台没有 Win32 工作区概念：交给 eframe 的 centered 兜底。
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESIRED: [f32; 2] = [1000.0, 680.0];
    const MIN: [f32; 2] = [720.0, 460.0];

    /// 任务栏高度随缩放放大：48 逻辑像素 ≈ 48 × scale 物理像素。
    fn work_area(screen_w: f32, screen_h: f32, scale: f32) -> WorkArea {
        WorkArea {
            left: 0.0,
            top: 0.0,
            right: screen_w,
            bottom: screen_h - 48.0 * scale,
        }
    }

    fn layout(screen_w: f32, screen_h: f32, scale: f32) -> LaunchLayout {
        layout_in_work_area(
            work_area(screen_w, screen_h, scale),
            scale,
            DESIRED,
            MIN,
            ENGINE_FLOOR,
            LAUNCH_MARGIN,
        )
    }

    /// 每个场景都必须成立的不变式。
    fn assert_invariants(
        tag: &str,
        layout: LaunchLayout,
        screen_w: f32,
        screen_h: f32,
        scale: f32,
    ) {
        let work = work_area(screen_w, screen_h, scale);
        let avail = [
            work.width() / scale - 2.0 * LAUNCH_MARGIN,
            work.height() / scale - 2.0 * LAUNCH_MARGIN,
        ];
        assert!(!layout.fallback, "{tag}: 不应回落");
        assert_eq!(layout.scale, scale, "{tag}: scale");
        // 尺寸：≤ 可用区（永不超出工作区），≥ 动态最小尺寸。
        for axis in 0..2 {
            assert!(
                layout.size[axis] <= avail[axis] + 0.001,
                "{tag}: axis{axis} size={} 超出可用区 {}",
                layout.size[axis],
                avail[axis]
            );
            assert!(
                layout.min_size[axis] <= layout.size[axis] + 0.001,
                "{tag}: axis{axis} min={} > size={}",
                layout.min_size[axis],
                layout.size[axis]
            );
            assert!(
                layout.min_size[axis] > 0.0,
                "{tag}: axis{axis} 动态最小尺寸必须为正"
            );
            // 启动尺寸 = min(默认窗口, 可用区)（且被动态最小尺寸托底）。
            let expected = DESIRED[axis]
                .min(avail[axis])
                .max(layout.min_size[axis])
                .min(avail[axis]);
            assert!(
                (layout.size[axis] - expected).abs() < 0.001,
                "{tag}: axis{axis} size={} != {expected}",
                layout.size[axis]
            );
        }
        // 最小尺寸：要么就是 720×460，要么被工作区压低（并打上标记）。
        for axis in 0..2 {
            let expect_min = MIN[axis]
                .min(avail[axis])
                .max(ENGINE_FLOOR[axis].min(avail[axis]));
            assert!(
                (layout.min_size[axis] - expect_min).abs() < 0.001,
                "{tag}: axis{axis} min={} != {expect_min}",
                layout.min_size[axis]
            );
        }
        // 居中：窗口中心 == 工作区中心（±1 逻辑像素，允许取整）。
        let center = [
            layout.position[0] + layout.size[0] / 2.0,
            layout.position[1] + layout.size[1] / 2.0,
        ];
        let target = layout.work_center();
        assert!(
            (center[0] - target[0]).abs() <= 1.0,
            "{tag}: 水平未居中 center={} target={}",
            center[0],
            target[0]
        );
        assert!(
            (center[1] - target[1]).abs() <= 1.0,
            "{tag}: 垂直未居中 center={} target={}",
            center[1],
            target[1]
        );
        // 窗口完全落在工作区内。
        assert!(
            layout.position[0] >= layout.work_origin[0] - 0.001,
            "{tag}: 越出左边界"
        );
        assert!(
            layout.position[1] >= layout.work_origin[1] - 0.001,
            "{tag}: 越出上边界"
        );
        assert!(
            layout.position[0] + layout.size[0]
                <= layout.work_origin[0] + layout.work_logical[0] + 0.001,
            "{tag}: 越出右边界"
        );
        assert!(
            layout.position[1] + layout.size[1]
                <= layout.work_origin[1] + layout.work_logical[1] + 0.001,
            "{tag}: 越出下边界"
        );
    }

    /// 1920×1080 @ 100 / 125 / 150 / 200
    #[test]
    fn centers_on_1080p_across_scales() {
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            let tag = format!("1920x1080@{scale}");
            let l = layout(1920.0, 1080.0, scale);
            assert_invariants(&tag, l, 1920.0, 1080.0, scale);
            // 01 §4.6.3 的实测表：100% → 1000×680；150% → 1000×664；200% → 952×484。
            match scale {
                1.0 | 1.25 => {
                    assert_eq!(l.size, [1000.0, 680.0], "{tag}: 默认尺寸应完整容纳");
                }
                1.5 => {
                    assert_eq!(l.size, [1000.0, 664.0], "{tag}: 高度被可用区 clamp");
                }
                _ => {
                    assert_eq!(l.size, [952.0, 484.0], "{tag}: 宽高都被可用区 clamp");
                }
            }
        }
    }

    /// 1366×768 @ 100 / 125 / 150（150% 是「兜底区间」，窗口会比最小窗口小）
    #[test]
    fn centers_on_768p_across_scales() {
        for scale in [1.0f32, 1.25, 1.5] {
            let tag = format!("1366x768@{scale}");
            let l = layout(1366.0, 768.0, scale);
            assert_invariants(&tag, l, 1366.0, 768.0, scale);
            match scale {
                1.0 => assert_eq!(l.size, [1000.0, 680.0], "{tag}"),
                // 01 §4.6.3 的表按整数记录为 1000×558；精确值是 566.4−8 = 558.4。
                1.25 => {
                    assert_eq!(l.size[0], 1000.0, "{tag}");
                    assert!(
                        (l.size[1] - 558.4).abs() < 0.6,
                        "{tag}: 高度 = 可用区 = 558.4，实测 {}",
                        l.size[1]
                    );
                    assert_eq!(l.min_size, MIN, "{tag}: 最小尺寸仍是 720×460");
                }
                _ => {
                    assert!(
                        l.size[0] <= 902.7 && l.size[0] > 900.0,
                        "{tag}: {}",
                        l.size[0]
                    );
                    assert!(
                        l.size[1] <= 456.0 && l.size[1] > 455.0,
                        "{tag}: {}",
                        l.size[1]
                    );
                    // 工作区装不下 720×460 → 高度方向的最小尺寸被降低并打上标记。
                    assert!(l.min_lowered, "{tag}: 应记录最小尺寸被降低");
                    assert_eq!(l.min_size, [720.0, l.size[1]], "{tag}: 最小尺寸");
                    assert_eq!(l.min_size[1], l.size[1], "{tag}: 高度方向顶满可用区");
                }
            }
        }
    }

    /// 2560×1440 @ 150 / 200
    #[test]
    fn centers_on_1440p_across_scales() {
        for scale in [1.5f32, 2.0] {
            let tag = format!("2560x1440@{scale}");
            let l = layout(2560.0, 1440.0, scale);
            assert_invariants(&tag, l, 2560.0, 1440.0, scale);
            if scale == 1.5 {
                assert_eq!(l.size, [1000.0, 680.0], "{tag}");
            } else {
                assert_eq!(l.size, [1000.0, 664.0], "{tag}");
            }
        }
    }

    /// 3840×2160 @ 200
    #[test]
    fn centers_on_4k_at_200_percent() {
        let l = layout(3840.0, 2160.0, 2.0);
        assert_invariants("3840x2160@2.0", l, 3840.0, 2160.0, 2.0);
        assert_eq!(l.size, [1000.0, 680.0]);
        assert_eq!(l.min_size, MIN);
        assert!(!l.min_lowered);
    }

    /// 奇数分辨率 + 任务栏在左侧（工作区左上角不为 0）
    #[test]
    fn centers_when_work_area_is_offset() {
        let work = WorkArea {
            left: 60.0,
            top: 0.0,
            right: 1600.0,
            bottom: 852.0,
        };
        let l = layout_in_work_area(work, 1.25, DESIRED, MIN, ENGINE_FLOOR, LAUNCH_MARGIN);
        assert!(!l.fallback);
        let center = [
            l.position[0] + l.size[0] / 2.0,
            l.position[1] + l.size[1] / 2.0,
        ];
        assert!((center[0] - l.work_center()[0]).abs() <= 1.0);
        assert!((center[1] - l.work_center()[1]).abs() <= 1.0);
        assert!(l.position[0] >= l.work_origin[0]);
    }

    /// 工作区比最小窗口还小得多：尺寸与最小尺寸一起降到可用区，仍居中且不越界。
    #[test]
    fn degrades_safely_on_tiny_work_area() {
        for (screen_w, screen_h, scale) in [(800.0f32, 600.0f32, 2.0f32), (640.0, 480.0, 1.0)] {
            let tag = format!("{screen_w}x{screen_h}@{scale}");
            let l = layout(screen_w, screen_h, scale);
            assert_invariants(&tag, l, screen_w, screen_h, scale);
            assert!(l.min_lowered, "{tag}: 极小工作区必须降低最小尺寸");
            assert!(
                l.min_size[0] <= 720.0 && l.min_size[1] <= 460.0,
                "{tag}: 动态最小尺寸"
            );
        }
    }

    /// 读数不可信（零尺寸 / 负数 / 缩放非法）→ 回落 centered。
    #[test]
    fn invalid_work_area_falls_back_to_centered() {
        let zero = WorkArea {
            left: 0.0,
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
        };
        let l = layout_in_work_area(zero, 1.0, DESIRED, MIN, ENGINE_FLOOR, LAUNCH_MARGIN);
        assert!(l.fallback);
        assert_eq!(l.size, DESIRED);
        assert_eq!(l.min_size, MIN);
        // 缩放为 0 / NaN / 负数都按 100% 处理，不 panic。
        for scale in [0.0f32, f32::NAN, -1.5] {
            let l = layout_in_work_area(
                work_area(1920.0, 1080.0, 1.0),
                scale,
                DESIRED,
                MIN,
                ENGINE_FLOOR,
                LAUNCH_MARGIN,
            );
            assert!(!l.fallback);
            assert_eq!(l.scale, 1.0);
            assert_eq!(l.size, [1000.0, 680.0]);
        }
        // 逻辑工作区小于 320×240（例如 200×200 物理）→ 不可信。
        let tiny = WorkArea {
            left: 0.0,
            top: 0.0,
            right: 200.0,
            bottom: 200.0,
        };
        assert!(layout_in_work_area(tiny, 1.0, DESIRED, MIN, ENGINE_FLOOR, LAUNCH_MARGIN).fallback);
    }

    /// 首帧复核：实际中心偏离超过容差才纠正；已经居中时不再打扰。
    #[test]
    fn correction_only_when_off_center() {
        let l = layout(1920.0, 1080.0, 1.0);
        let target = l.work_center();
        assert_eq!(l.correction(target, 2.0), None);
        assert_eq!(l.correction([target[0] + 1.0, target[1] - 1.5], 2.0), None);
        assert_eq!(
            l.correction([target[0] + 40.0, target[1]], 2.0),
            Some(l.position)
        );
        // 回退布局不做纠正（没有可用工作区读数）。
        assert_eq!(
            LaunchLayout::fallback(DESIRED, MIN).correction([0.0, 0.0], 1.0),
            None
        );
    }

    #[test]
    fn log_line_contains_required_fields() {
        let line = layout(1920.0, 1080.0, 1.25).log_line();
        for field in ["win=", "pos=", "work=", "scale="] {
            assert!(line.contains(field), "日志缺少 {field}: {line}");
        }
    }

    // ---- 无边框窗口的系统命中（拖动 / 缩放） ----

    #[test]
    fn hit_test_gives_caption_only_on_the_title_bar() {
        // 1000×680 @100%
        assert_eq!(
            hit_test(500.0, 20.0, 1000.0, 680.0, 1.0, false),
            HitZone::Caption
        );
        assert_eq!(
            hit_test(20.0, 20.0, 1000.0, 680.0, 1.0, false),
            HitZone::Caption
        );
        assert_eq!(
            hit_test(500.0, 45.0, 1000.0, 680.0, 1.0, false),
            HitZone::Client
        );
        assert_eq!(
            hit_test(500.0, 300.0, 1000.0, 680.0, 1.0, false),
            HitZone::Client
        );
        // 右上三个窗口按钮（3 × 46 = 138 宽）必须保持 HTCLIENT，否则点不到。
        assert_eq!(
            hit_test(999.0, 20.0, 1000.0, 680.0, 1.0, false),
            HitZone::Right
        );
        assert_eq!(
            hit_test(900.0, 20.0, 1000.0, 680.0, 1.0, false),
            HitZone::Client
        );
        assert_eq!(
            hit_test(862.0, 20.0, 1000.0, 680.0, 1.0, false),
            HitZone::Client
        );
        assert_eq!(
            hit_test(861.0, 20.0, 1000.0, 680.0, 1.0, false),
            HitZone::Caption
        );
    }

    #[test]
    fn hit_test_maps_edges_and_corners_to_resize_zones() {
        let (w, h) = (1000.0, 680.0);
        assert_eq!(hit_test(3.0, 300.0, w, h, 1.0, false), HitZone::Left);
        assert_eq!(hit_test(997.0, 300.0, w, h, 1.0, false), HitZone::Right);
        assert_eq!(hit_test(500.0, 3.0, w, h, 1.0, false), HitZone::Top);
        assert_eq!(hit_test(500.0, 678.0, w, h, 1.0, false), HitZone::Bottom);
        assert_eq!(hit_test(3.0, 3.0, w, h, 1.0, false), HitZone::TopLeft);
        assert_eq!(hit_test(997.0, 3.0, w, h, 1.0, false), HitZone::TopRight);
        assert_eq!(hit_test(3.0, 677.0, w, h, 1.0, false), HitZone::BottomLeft);
        assert_eq!(
            hit_test(997.0, 677.0, w, h, 1.0, false),
            HitZone::BottomRight
        );
        // 热区正好 8 逻辑像素：跨过 1px 就不再是缩放，而是客户区/标题栏。
        assert_eq!(hit_test(9.0, 300.0, w, h, 1.0, false), HitZone::Client);
        assert_eq!(hit_test(991.0, 300.0, w, h, 1.0, false), HitZone::Client);
        assert_eq!(hit_test(500.0, 671.0, w, h, 1.0, false), HitZone::Client);
        // 顶部 8px 之下仍是标题栏（拖动），不是缩放。
        assert_eq!(hit_test(500.0, 9.0, w, h, 1.0, false), HitZone::Caption);
    }

    #[test]
    fn hit_test_scales_with_dpi() {
        // 200%：2000×1360 物理像素，热区 16 物理像素，标题栏 80 物理像素。
        let (w, h) = (2000.0, 1360.0);
        assert_eq!(hit_test(10.0, 600.0, w, h, 2.0, false), HitZone::Left);
        assert_eq!(hit_test(17.0, 600.0, w, h, 2.0, false), HitZone::Client);
        assert_eq!(hit_test(1000.0, 40.0, w, h, 2.0, false), HitZone::Caption);
        assert_eq!(hit_test(1000.0, 100.0, w, h, 2.0, false), HitZone::Client);
        // 窗口按钮也跟着放大（3×46×2 = 276 物理像素 → 2000−276 = 1724）。
        assert_eq!(hit_test(1730.0, 40.0, w, h, 2.0, false), HitZone::Client);
        assert_eq!(hit_test(1720.0, 40.0, w, h, 2.0, false), HitZone::Caption);
        // 150% 下同样按比例放大（12 / 60）。
        assert_eq!(
            hit_test(10.0, 60.0, 1500.0, 1020.0, 1.5, false),
            HitZone::Left
        );
        assert_eq!(
            hit_test(500.0, 55.0, 1500.0, 1020.0, 1.5, false),
            HitZone::Caption
        );
        assert_eq!(
            hit_test(500.0, 65.0, 1500.0, 1020.0, 1.5, false),
            HitZone::Client
        );
        // 缩放比例非法时按 100% 处理，不 panic。
        assert_eq!(
            hit_test(3.0, 300.0, 1000.0, 680.0, f32::NAN, false),
            HitZone::Left
        );
    }

    #[test]
    fn hit_test_disables_resize_borders_when_maximized_but_keeps_caption() {
        let (w, h) = (1000.0, 680.0);
        // 最大化：四边四角不再是缩放热区（它们落进标题栏的算标题栏，落进正文的算客户区）。
        for (x, y) in [
            (2.0, 300.0),
            (998.0, 300.0),
            (2.0, 200.0),
            (998.0, 200.0),
            (500.0, 678.0),
        ] {
            assert_eq!(
                hit_test(x, y, w, h, 1.0, true),
                HitZone::Client,
                "最大化时 ({x},{y}) 不应是缩放热区"
            );
        }
        assert_eq!(
            hit_test(2.0, 2.0, w, h, 1.0, true),
            HitZone::Caption,
            "最大化时左边缘也算标题栏（可拖动还原）"
        );
        // 最大化后标题栏仍可拖动（拖下来即还原）。
        assert_eq!(hit_test(500.0, 20.0, w, h, 1.0, true), HitZone::Caption);
        // 按钮区仍是客户区。
        assert_eq!(hit_test(950.0, 20.0, w, h, 1.0, true), HitZone::Client);
    }

    #[test]
    fn hit_test_ignores_points_far_outside_and_degenerate_sizes() {
        // 拖动缩放时指针会跑到窗口外；只在热区宽度内仍算命中，跑远了交回客户区。
        assert_eq!(
            hit_test(-5.0, 300.0, 1000.0, 680.0, 1.0, false),
            HitZone::Left
        );
        assert_eq!(
            hit_test(-40.0, 300.0, 1000.0, 680.0, 1.0, false),
            HitZone::Client
        );
        assert_eq!(
            hit_test(1030.0, 300.0, 1000.0, 680.0, 1.0, false),
            HitZone::Client
        );
        // 零尺寸 / 负尺寸不 panic。
        assert_eq!(hit_test(0.0, 0.0, 0.0, 0.0, 1.0, false), HitZone::Client);
        assert_eq!(
            hit_test(10.0, 10.0, -5.0, 680.0, 1.0, false),
            HitZone::Client
        );
        // 最小窗口 720×460 下标题栏与按钮区仍成立。
        assert_eq!(
            hit_test(300.0, 20.0, 720.0, 460.0, 1.0, false),
            HitZone::Caption
        );
        assert_eq!(
            hit_test(650.0, 20.0, 720.0, 460.0, 1.0, false),
            HitZone::Client
        );
        assert_eq!(
            hit_test(715.0, 300.0, 720.0, 460.0, 1.0, false),
            HitZone::Right
        );
    }

    #[test]
    fn hit_zone_codes_match_win32_ht_constants() {
        assert_eq!(HitZone::Client.ht_code(), 1);
        assert_eq!(HitZone::Caption.ht_code(), 2);
        assert_eq!(HitZone::Left.ht_code(), 10);
        assert_eq!(HitZone::Right.ht_code(), 11);
        assert_eq!(HitZone::Top.ht_code(), 12);
        assert_eq!(HitZone::TopLeft.ht_code(), 13);
        assert_eq!(HitZone::TopRight.ht_code(), 14);
        assert_eq!(HitZone::Bottom.ht_code(), 15);
        assert_eq!(HitZone::BottomLeft.ht_code(), 16);
        assert_eq!(HitZone::BottomRight.ht_code(), 17);
    }
}
