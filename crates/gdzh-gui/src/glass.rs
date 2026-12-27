//! 平台材质判定（**路线 B**）。
//!
//! 口径来源：`04-glass-style-v2.md` v3.0（路线 B 定稿）与 `03-implementation-map.md` §7.9。
//!
//! - **唯一**毛玻璃路径是 Windows 11 22H2+（build ≥ 22621）的官方 DWM 系统背景：
//!   `DwmSetWindowAttribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_TRANSIENTWINDOW)`；
//! - Windows 11 21H2（22000）与 Windows 10 全系一律 Fluent Solids 实色：
//!   **不**创建透明窗口、**不**调用任何 `Dwm*` 材质 API；
//! - 不引入 Windows App SDK / WinRT / `ContentIsland`；不使用
//!   `SetWindowCompositionAttribute` / `ACCENT_ENABLE_ACRYLICBLURBEHIND` /
//!   `DwmEnableBlurBehindWindow` 作为默认或降级兜底；
//! - 关闭“透明效果” / 高对比度 / 远程桌面 / 节能 / 探测失败 → 实色；
//! - DWM 调用返回非 `S_OK` → 实色 + 日志，**不重试、不改用其它 API**。
//!
//! ⚠ **Win11 DWM 路径尚未在真机验证**（开发机为 Windows 10 21H2 build 19044，
//! 按路线 B 本机恒为实色）。任何 UI / 文档都不得写“已支持 / 已验证毛玻璃”。

/// DWM 背景材质枚举（`DWMWA_SYSTEMBACKDROP_TYPE`）最低要求 Windows 11 build 22621。
pub const MIN_ACRYLIC_BUILD: u32 = 22621;
/// `DWMWA_SYSTEMBACKDROP_TYPE`
const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
/// `DWMSBT_NONE`（关闭系统背景）
const DWMSBT_NONE: i32 = 1;
/// `DWMSBT_TRANSIENTWINDOW`（Desktop Acrylic）
const DWMSBT_TRANSIENTWINDOW: i32 = 3;

/// 窗口材质状态。仅由系统策略与 OS build 决定，产品界面内不提供任何切换控件。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaterialState {
    /// Fluent Solids 实色（Win10 全系、Win11 21H2、所有受限场景）
    Solids,
    /// Win11 22H2+ 的 DWM 系统背景（Desktop Acrylic，待真机验证）
    Acrylic,
}

impl MaterialState {
    /// 日志用的短标签。措辞保持“待真机验证”，不声称已验证。
    pub fn label(self) -> &'static str {
        match self {
            Self::Solids => "Fluent Solids（实色）",
            Self::Acrylic => "Win11 DWM 系统背景（Desktop Acrylic，待 Win11 真机验证）",
        }
    }
}

/// 一次系统策略探测的结果（纯数据，可在测试中构造）。
///
/// [`Default`] 取"保守回退实色"的取值：未知 build、无透明、无高对比度、无远程、无电源信息。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Observation {
    /// `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\CurrentBuildNumber`；读取失败为 `None`
    pub build: Option<u32>,
    /// 系统“透明效果”开关（`EnableTransparency`）；键缺失时按系统默认视为开启
    pub transparency_enabled: bool,
    /// 高对比度（`HighContrast\Flags` bit0）
    pub high_contrast: bool,
    /// 远程桌面会话（`SM_REMOTESESSION`）
    pub remote_session: bool,
    /// 电池节能（`GetSystemPowerStatus` 的 `SystemStatusFlag & 1`）；API 失败为 `None`
    pub battery_saver: Option<bool>,
}

impl Default for Observation {
    /// 默认按“保守回退实色”构造：未知 build、无透明、无高对比度。
    fn default() -> Self {
        Self {
            build: None,
            transparency_enabled: false,
            high_contrast: false,
            remote_session: false,
            battery_saver: Some(true),
        }
    }
}

/// **纯函数**判定材质，并给出可写进日志的原因。
pub fn verdict(obs: &Observation) -> (MaterialState, String) {
    let Some(build) = obs.build else {
        return (
            MaterialState::Solids,
            "无法读取 Windows build，保守回退实色".to_string(),
        );
    };
    if build < MIN_ACRYLIC_BUILD {
        return (
            MaterialState::Solids,
            format!("build {build} < {MIN_ACRYLIC_BUILD}：不开透明窗口、不调用 DWM"),
        );
    }
    if !obs.transparency_enabled {
        return (MaterialState::Solids, "系统已关闭“透明效果”".to_string());
    }
    if obs.high_contrast {
        return (MaterialState::Solids, "系统高对比度开启".to_string());
    }
    if obs.remote_session {
        return (MaterialState::Solids, "远程桌面会话".to_string());
    }
    match obs.battery_saver {
        None => (
            MaterialState::Solids,
            "电源状态读取失败，保守回退实色".to_string(),
        ),
        Some(true) => (
            MaterialState::Solids,
            "电池节能模式（系统会关闭 Acrylic）".to_string(),
        ),
        Some(false) => (
            MaterialState::Acrylic,
            "Win11 22H2+ DWM 系统背景（Desktop Acrylic；待 Win11 真机验证）".to_string(),
        ),
    }
}

/// **纯函数**：材质状态（不含原因）。
#[allow(dead_code)]
// 纯函数 API：由单元测试与后续调用方使用；界面侧取 `verdict` 以便同时拿到日志原因。
pub fn decide_material(obs: &Observation) -> MaterialState {
    verdict(obs).0
}

/// **纯函数**：是否允许创建支持逐像素透明的窗口。
///
/// 只有 build ≥ 22621 才允许；Win10 / Win11 21H2 恒为不透明窗口
/// （透明窗口在没有系统材质的平台上只会得到黑底或半透明残影）。
pub fn viewport_can_be_transparent(obs: &Observation) -> bool {
    obs.build.is_some_and(|build| build >= MIN_ACRYLIC_BUILD)
}

/// 只读探测当前系统策略。任一读取失败按保守值处理（见 [`verdict`]）。
pub fn observe() -> Observation {
    #[cfg(windows)]
    {
        Observation {
            build: read_build_number(),
            transparency_enabled: read_transparency_enabled().unwrap_or(true),
            high_contrast: read_high_contrast(),
            remote_session: read_remote_session(),
            battery_saver: read_battery_saver(),
        }
    }
    #[cfg(not(windows))]
    {
        Observation::default()
    }
}

fn read_build_number() -> Option<u32> {
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_LOCAL_MACHINE;
        use winreg::RegKey;
        let key = RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion")
            .ok()?;
        let raw: String = key.get_value("CurrentBuildNumber").ok()?;
        raw.trim().parse::<u32>().ok()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// 读取系统“透明效果”。键缺失时按系统默认视为开启（调用方记录日志）。
fn read_transparency_enabled() -> Option<bool> {
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;
        let key = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize")
            .ok()?;
        Some(
            key.get_value::<u32, _>("EnableTransparency")
                .map(|value| value != 0)
                .unwrap_or(true),
        )
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// 读取系统高对比度（`Control Panel\Accessibility\HighContrast\Flags` bit0）。
pub fn read_high_contrast() -> bool {
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;
        let Ok(key) = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey("Control Panel\\Accessibility\\HighContrast")
        else {
            return false;
        };
        let flags = key
            .get_value::<String, _>("Flags")
            .ok()
            .and_then(|s| s.trim().parse::<u32>().ok())
            .or_else(|| key.get_value::<u32, _>("Flags").ok())
            .unwrap_or(0);
        flags & 1 != 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn read_remote_session() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_REMOTESESSION};
        // SAFETY: GetSystemMetrics 只读查询，无指针参数。
        unsafe { GetSystemMetrics(SM_REMOTESESSION) != 0 }
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn read_battery_saver() -> Option<bool> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
        let mut status: SYSTEM_POWER_STATUS =
            // SAFETY: SYSTEM_POWER_STATUS 全是整数字段，全零是合法初值。
            unsafe { std::mem::zeroed() };
        // SAFETY: 传入指向本地结构的有效指针；函数只写该结构。
        let ok = unsafe { GetSystemPowerStatus(&mut status) };
        if ok == 0 {
            None
        } else {
            Some(status.SystemStatusFlag & 1 != 0)
        }
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// 把 DWM 系统背景写成 `state`。返回 `Err(HRESULT)` 时调用方必须回退实色。
///
/// **只有** Win11 22H2+（已创建透明窗口）才允许调用本函数；Win10 全系不调用。
#[cfg(windows)]
pub fn set_backdrop(hwnd: isize, state: MaterialState) -> Result<(), i32> {
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    let value: i32 = match state {
        MaterialState::Acrylic => DWMSBT_TRANSIENTWINDOW,
        MaterialState::Solids => DWMSBT_NONE,
    };
    // SAFETY: hwnd 来自 eframe/winit 的窗口句柄；value 是栈上的 i32，长度按字节给出。
    let hr = unsafe {
        DwmSetWindowAttribute(
            hwnd as windows_sys::Win32::Foundation::HWND,
            DWMWA_SYSTEMBACKDROP_TYPE,
            std::ptr::from_ref(&value).cast(),
            std::mem::size_of::<i32>() as u32,
        )
    };
    if hr == 0 {
        Ok(())
    } else {
        Err(hr)
    }
}

#[cfg(not(windows))]
pub fn set_backdrop(_hwnd: isize, _state: MaterialState) -> Result<(), i32> {
    Err(-1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Win11 22H2+、无任何限制的基线。
    fn acrylic_baseline() -> Observation {
        Observation {
            build: Some(22621),
            transparency_enabled: true,
            high_contrast: false,
            remote_session: false,
            battery_saver: Some(false),
        }
    }

    #[test]
    fn build_below_22621_is_always_solid() {
        for build in [None, Some(7601), Some(17763), Some(19044), Some(22000)] {
            let obs = Observation {
                build,
                ..acrylic_baseline()
            };
            assert_eq!(
                decide_material(&obs),
                MaterialState::Solids,
                "build={build:?} 必须是实色（路线 B）"
            );
            assert!(!viewport_can_be_transparent(&obs));
        }
    }

    #[test]
    fn win11_22h2_and_newer_without_blockers_is_acrylic() {
        for build in [22621, 22631, 26100] {
            let obs = Observation {
                build: Some(build),
                ..acrylic_baseline()
            };
            assert_eq!(verdict(&obs).0, MaterialState::Acrylic, "build={build}");
            assert!(viewport_can_be_transparent(&obs));
        }
    }

    #[test]
    fn blockers_fall_back_to_solid_on_win11_22h2() {
        let base = acrylic_baseline();
        let cases: [(&str, Observation); 5] = [
            (
                "关闭透明效果",
                Observation {
                    transparency_enabled: false,
                    ..base
                },
            ),
            (
                "高对比度",
                Observation {
                    high_contrast: true,
                    ..base
                },
            ),
            (
                "远程桌面",
                Observation {
                    remote_session: true,
                    ..base
                },
            ),
            (
                "节能模式",
                Observation {
                    battery_saver: Some(true),
                    ..base
                },
            ),
            (
                "电源状态读取失败",
                Observation {
                    battery_saver: None,
                    ..base
                },
            ),
        ];
        for (name, obs) in cases {
            let (state, reason) = verdict(&obs);
            assert_eq!(state, MaterialState::Solids, "{name} 应回退实色");
            assert!(!reason.is_empty(), "{name} 需要给出日志原因");
            // 透明窗口能力仍由 build 决定，不受策略影响（否则运行中无法恢复 Acrylic）。
            assert!(viewport_can_be_transparent(&obs), "{name}");
        }
    }

    #[test]
    fn transparency_key_default_keeps_acrylic_enabled() {
        // `EnableTransparency` 缺失时按系统默认视为开启（`observe` 里 unwrap_or(true)），
        // 也就是不会因为读不到该键而误关 Win11 的 Acrylic。
        let obs = Observation {
            build: Some(22621),
            transparency_enabled: true,
            ..acrylic_baseline()
        };
        assert_eq!(decide_material(&obs), MaterialState::Acrylic);
    }

    #[test]
    fn verdict_reasons_are_never_empty() {
        for obs in [
            Observation::default(),
            acrylic_baseline(),
            Observation {
                build: Some(22000),
                ..acrylic_baseline()
            },
            Observation {
                transparency_enabled: false,
                ..acrylic_baseline()
            },
        ] {
            assert!(!verdict(&obs).1.is_empty());
            assert!(!decide_material(&obs).label().is_empty());
        }
    }
}
