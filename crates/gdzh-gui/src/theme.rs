//! 路线 B 色板与 egui 主题应用。
//!
//! 两套取值共用一个 [`Palette`] 结构：
//! - `MaterialState::Solids`：`01-visual-direction.md` v1.1 的 Fluent Solids（Win10 全系、
//!   Win11 21H2 与所有回退场景的实际取值）；
//! - `MaterialState::Acrylic`：`04-glass-style-v2.md` §3.2 的 glass tokens（仅 Win11 22H2+
//!   DWM 系统背景生效时使用，**待 Win11 真机校准**）。
//!
//! 高对比度（HCM）始终走独立色板：黑底、白字、黄强调、描边全白、无阴影、动效 0。
//!
//! 任何文字都从本模块的 token 取色，界面里不写裸色值。

use crate::glass::MaterialState;
use egui::{Color32, CornerRadius, Shadow, Stroke, Visuals};

/// 语义化的颜色令牌集合。字段命名对齐 `03-implementation-map.md` §3.1 的映射表。
///
/// 少数令牌（`stroke_strong`、`danger_fill` / `danger_on` 等）在第一步里还没有消费方
/// （二次确认弹层、输入底边等属后续阶段），但它们是设计系统的一部分，先随色板落地。
#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    /// 系统高对比度是否生效（徽标描边、阴影、动效分支用）
    pub high_contrast: bool,
    /// 窗口底 / 标题栏 / 导航 / 状态栏 / 内容区底色（`surface.base`）
    pub base: Color32,
    /// 内容层与卡片、次按钮底（`surface.layer`）
    pub layer: Color32,
    /// 内嵌井：日志、只读块、禁用按钮底（`surface.well`）
    pub well: Color32,
    /// 行/按钮悬停底（`surface.hover`）
    pub hover: Color32,
    /// 行/按钮按下底（`surface.pressed`）
    pub pressed: Color32,
    /// 输入框填充（`input.fill`）
    pub input: Color32,
    /// 弹层/菜单填充（玻璃分支为 `glass.popup`）
    pub popup: Color32,
    /// 装饰性分隔线（`stroke.hairline`）
    pub hairline: Color32,
    /// 次按钮/下拉/输入全边框（`stroke.control`）
    pub stroke_control: Color32,
    /// 输入底边、开关轨道（`stroke.strong`，唯一需 ≥3:1 的描边）
    pub stroke_strong: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_disabled: Color32,
    pub accent_fill: Color32,
    pub accent_fill_hover: Color32,
    pub accent_on: Color32,
    pub accent_text: Color32,
    pub accent_tint: Color32,
    pub brand_fill: Color32,
    pub brand_fill_hover: Color32,
    pub brand_fill_pressed: Color32,
    pub brand_on: Color32,
    pub brand_text: Color32,
    pub focus_outer: Color32,
    pub focus_inner: Color32,
    pub success_bg: Color32,
    pub success_text: Color32,
    pub warn_bg: Color32,
    pub warn_text: Color32,
    pub danger_bg: Color32,
    pub danger_text: Color32,
    /// `danger.text.onTint`：徽标在 `danger.bg` 上的文字
    pub danger_tint_text: Color32,
    pub danger_fill: Color32,
    pub danger_fill_hover: Color32,
    pub danger_on: Color32,
    /// 危险按钮按下底（浅 `#F7D2D5` / 深 `#53292C`）
    pub danger_pressed_soft: Color32,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// 取 glass token 的 `rgba(...)` 写法（未预乘 alpha）。
const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied_const(r, g, b, a)
}

/// 按明暗、高对比度与材质取色板。
pub fn palette(dark: bool, high_contrast: bool, material: MaterialState) -> Palette {
    if high_contrast {
        high_contrast_palette()
    } else {
        match material {
            MaterialState::Solids => solid_palette(dark),
            MaterialState::Acrylic => glass_palette(dark),
        }
    }
}

/// `01-visual-direction.md` §2.3 / §2.4 的 Fluent Solids 实面色板。
pub fn solid_palette(dark: bool) -> Palette {
    if dark {
        Palette {
            high_contrast: false,
            base: rgb(0x20, 0x20, 0x20),
            layer: rgb(0x28, 0x28, 0x28),
            well: rgb(0x1F, 0x1F, 0x1F),
            hover: rgb(0x33, 0x33, 0x33),
            pressed: rgb(0x26, 0x26, 0x26),
            input: rgb(0x28, 0x28, 0x28),
            popup: rgb(0x28, 0x28, 0x28),
            hairline: rgb(0x3A, 0x3A, 0x3A),
            stroke_control: rgb(0x56, 0x56, 0x56),
            stroke_strong: rgb(0x9A, 0x9A, 0x9A),
            text_primary: rgb(0xF2, 0xF2, 0xF2),
            text_secondary: rgb(0xB0, 0xB0, 0xB0),
            text_disabled: rgb(0x7A, 0x7A, 0x7A),
            accent_fill: rgb(0x4C, 0xC2, 0xFF),
            accent_fill_hover: rgb(0x6B, 0xCD, 0xFF),
            accent_on: rgb(0x08, 0x15, 0x1F),
            accent_text: rgb(0x6C, 0xCB, 0xFF),
            accent_tint: rgb(0x22, 0x38, 0x4A),
            brand_fill: rgb(0x23, 0xAB, 0x97),
            brand_fill_hover: rgb(0x2B, 0xB6, 0xA1),
            brand_fill_pressed: rgb(0x1E, 0x95, 0x85),
            brand_on: rgb(0x04, 0x14, 0x0F),
            brand_text: rgb(0x4F, 0xD1, 0xBB),
            focus_outer: rgb(0xF2, 0xF2, 0xF2),
            focus_inner: rgb(0x1B, 0x1B, 0x1B),
            success_bg: rgb(0x1F, 0x3A, 0x22),
            success_text: rgb(0x8F, 0xE0, 0x8F),
            warn_bg: rgb(0x3D, 0x2E, 0x00),
            warn_text: rgb(0xFF, 0xD1, 0x66),
            danger_bg: rgb(0x44, 0x2A, 0x2A),
            danger_text: rgb(0xFF, 0x9A, 0x9A),
            danger_tint_text: rgb(0xFF, 0x9A, 0x9A),
            danger_fill: rgb(0xB3, 0x26, 0x1E),
            danger_fill_hover: rgb(0x9A, 0x20, 0x19),
            danger_on: rgb(0xFF, 0xFF, 0xFF),
            danger_pressed_soft: rgb(0x53, 0x29, 0x2C),
        }
    } else {
        Palette {
            high_contrast: false,
            base: rgb(0xF3, 0xF3, 0xF3),
            layer: rgb(0xFF, 0xFF, 0xFF),
            well: rgb(0xF7, 0xF7, 0xF7),
            hover: rgb(0xED, 0xED, 0xED),
            pressed: rgb(0xE3, 0xE3, 0xE3),
            input: rgb(0xFF, 0xFF, 0xFF),
            popup: rgb(0xFF, 0xFF, 0xFF),
            hairline: rgb(0xE6, 0xE6, 0xE6),
            stroke_control: rgb(0xC6, 0xC6, 0xC6),
            stroke_strong: rgb(0x8C, 0x8C, 0x8C),
            text_primary: rgb(0x1B, 0x1B, 0x1B),
            text_secondary: rgb(0x5C, 0x5C, 0x5C),
            text_disabled: rgb(0x8C, 0x8C, 0x8C),
            accent_fill: rgb(0x00, 0x67, 0xC0),
            accent_fill_hover: rgb(0x00, 0x5B, 0xA8),
            accent_on: rgb(0xFF, 0xFF, 0xFF),
            accent_text: rgb(0x00, 0x5F, 0xB8),
            accent_tint: rgb(0xE8, 0xF1, 0xFB),
            brand_fill: rgb(0x0B, 0x6A, 0x5B),
            brand_fill_hover: rgb(0x09, 0x5A, 0x4D),
            brand_fill_pressed: rgb(0x07, 0x47, 0x3D),
            brand_on: rgb(0xFF, 0xFF, 0xFF),
            brand_text: rgb(0x0B, 0x6A, 0x5B),
            focus_outer: rgb(0x1A, 0x1A, 0x1A),
            focus_inner: rgb(0xFF, 0xFF, 0xFF),
            success_bg: rgb(0xDF, 0xF6, 0xDD),
            success_text: rgb(0x0B, 0x5A, 0x0B),
            warn_bg: rgb(0xFF, 0xF4, 0xCE),
            warn_text: rgb(0x6B, 0x4B, 0x00),
            danger_bg: rgb(0xFD, 0xE7, 0xE9),
            danger_text: rgb(0xC4, 0x2B, 0x1C),
            danger_tint_text: rgb(0xA4, 0x26, 0x2C),
            danger_fill: rgb(0xC4, 0x2B, 0x1C),
            danger_fill_hover: rgb(0xA4, 0x26, 0x2C),
            danger_on: rgb(0xFF, 0xFF, 0xFF),
            danger_pressed_soft: rgb(0xF7, 0xD2, 0xD5),
        }
    }
}

/// `04-glass-style-v2.md` §3.2 的 glass tokens（**仅 Win11 22H2+ Acrylic 生效时**）。
///
/// ⚠ 与规范表格的两处**保守偏离**（都写在 README「未验证项」里，需在 Win11 真机校准时回调）：
/// 1. 窗口着色层（`glass.window`）与窗口装饰面（标题栏/导航/状态栏）的 alpha 由 `.36` 提到
///    `.75`：04 §3.2「对比度保护」硬规则要求正文/次级文字在最坏壁纸（纯黑/纯白）下仍 ≥4.5:1，
///    而 `.36` 在纯黑壁纸上只有约 3.3:1。alpha 更高 = 更保守、更可读，等真机校准时再降。
/// 2. 浅色玻璃的 `hairline` 改用低 alpha 深色：规范给的 `rgba(255,255,255,.46)` 亮边在浅色
///    玻璃底上看不见，无法承担「内容层边界」。
pub fn glass_palette(dark: bool) -> Palette {
    if dark {
        Palette {
            high_contrast: false,
            base: rgba(22, 25, 32, 191),
            layer: rgba(36, 40, 48, 204),
            well: rgba(20, 23, 29, 173),
            hover: rgba(255, 255, 255, 26),
            pressed: rgba(255, 255, 255, 15),
            input: rgba(24, 27, 34, 168),
            popup: rgba(40, 44, 53, 230),
            hairline: rgba(255, 255, 255, 36),
            stroke_control: rgba(255, 255, 255, 71),
            stroke_strong: rgba(255, 255, 255, 140),
            text_primary: rgb(0xF4, 0xF6, 0xF9),
            text_secondary: rgb(0xD5, 0xDA, 0xE2),
            text_disabled: rgb(0xAA, 0xB4, 0xC0),
            accent_fill: rgb(0x4C, 0xC2, 0xFF),
            accent_fill_hover: rgb(0x6B, 0xCD, 0xFF),
            accent_on: rgb(0x08, 0x15, 0x1F),
            accent_text: rgb(0x6C, 0xCB, 0xFF),
            accent_tint: rgba(0x4C, 0xC2, 0xFF, 46),
            brand_fill: rgb(0x23, 0xAB, 0x97),
            brand_fill_hover: rgb(0x2B, 0xB6, 0xA1),
            brand_fill_pressed: rgb(0x1E, 0x95, 0x85),
            brand_on: rgb(0x04, 0x14, 0x0F),
            brand_text: rgb(0x4F, 0xD1, 0xBB),
            focus_outer: rgb(0xF2, 0xF2, 0xF2),
            focus_inner: rgb(0x1B, 0x1B, 0x1B),
            success_bg: rgb(0x1F, 0x3A, 0x22),
            success_text: rgb(0x8F, 0xE0, 0x8F),
            warn_bg: rgb(0x3D, 0x2E, 0x00),
            warn_text: rgb(0xFF, 0xD1, 0x66),
            danger_bg: rgb(0x44, 0x2A, 0x2A),
            danger_text: rgb(0xFF, 0x9A, 0x9A),
            danger_tint_text: rgb(0xFF, 0x9A, 0x9A),
            danger_fill: rgb(0xB3, 0x26, 0x1E),
            danger_fill_hover: rgb(0x9A, 0x20, 0x19),
            danger_on: rgb(0xFF, 0xFF, 0xFF),
            danger_pressed_soft: rgb(0x53, 0x29, 0x2C),
        }
    } else {
        Palette {
            high_contrast: false,
            base: rgba(242, 245, 249, 191),
            layer: rgba(255, 255, 255, 204),
            well: rgba(246, 248, 251, 168),
            hover: rgba(255, 255, 255, 128),
            pressed: rgba(222, 228, 236, 158),
            input: rgba(255, 255, 255, 163),
            popup: rgba(255, 255, 255, 224),
            hairline: rgba(0x0, 0x0, 0x0, 30),
            stroke_control: rgba(0x0, 0x0, 0x0, 56),
            stroke_strong: rgba(0x0, 0x0, 0x0, 115),
            text_primary: rgb(0x16, 0x20, 0x2B),
            text_secondary: rgb(0x39, 0x46, 0x57),
            text_disabled: rgb(0x5E, 0x6C, 0x7D),
            accent_fill: rgb(0x00, 0x67, 0xC0),
            accent_fill_hover: rgb(0x00, 0x5B, 0xA8),
            accent_on: rgb(0xFF, 0xFF, 0xFF),
            accent_text: rgb(0x00, 0x5F, 0xB8),
            accent_tint: rgba(0x00, 0x67, 0xC0, 36),
            brand_fill: rgb(0x0B, 0x6A, 0x5B),
            brand_fill_hover: rgb(0x09, 0x5A, 0x4D),
            brand_fill_pressed: rgb(0x07, 0x47, 0x3D),
            brand_on: rgb(0xFF, 0xFF, 0xFF),
            brand_text: rgb(0x0B, 0x6A, 0x5B),
            focus_outer: rgb(0x1A, 0x1A, 0x1A),
            focus_inner: rgb(0xFF, 0xFF, 0xFF),
            success_bg: rgb(0xDF, 0xF6, 0xDD),
            success_text: rgb(0x0B, 0x5A, 0x0B),
            warn_bg: rgb(0xFF, 0xF4, 0xCE),
            warn_text: rgb(0x6B, 0x4B, 0x00),
            danger_bg: rgb(0xFD, 0xE7, 0xE9),
            danger_text: rgb(0xC4, 0x2B, 0x1C),
            danger_tint_text: rgb(0xA4, 0x26, 0x2C),
            danger_fill: rgb(0xC4, 0x2B, 0x1C),
            danger_fill_hover: rgb(0xA4, 0x26, 0x2C),
            danger_on: rgb(0xFF, 0xFF, 0xFF),
            danger_pressed_soft: rgb(0xF7, 0xD2, 0xD5),
        }
    }
}

/// `01-visual-direction.md` §2.6：表面阶梯归零、白描边、黄强调、语义色文字。
pub fn high_contrast_palette() -> Palette {
    const BLACK: Color32 = rgb(0, 0, 0);
    const WHITE: Color32 = rgb(255, 255, 255);
    const YELLOW: Color32 = rgb(255, 255, 0);
    Palette {
        high_contrast: true,
        base: BLACK,
        layer: BLACK,
        well: BLACK,
        hover: BLACK,
        pressed: BLACK,
        input: BLACK,
        popup: BLACK,
        hairline: WHITE,
        stroke_control: WHITE,
        stroke_strong: WHITE,
        text_primary: WHITE,
        text_secondary: WHITE,
        text_disabled: rgb(0xA6, 0xA6, 0xA6),
        accent_fill: YELLOW,
        accent_fill_hover: YELLOW,
        accent_on: BLACK,
        accent_text: YELLOW,
        accent_tint: BLACK,
        brand_fill: YELLOW,
        brand_fill_hover: YELLOW,
        brand_fill_pressed: YELLOW,
        brand_on: BLACK,
        brand_text: YELLOW,
        focus_outer: YELLOW,
        focus_inner: BLACK,
        success_bg: BLACK,
        success_text: rgb(0x7C, 0xFF, 0x7C),
        warn_bg: BLACK,
        warn_text: YELLOW,
        danger_bg: BLACK,
        danger_text: rgb(0xFF, 0x6B, 0x6B),
        danger_tint_text: rgb(0xFF, 0x6B, 0x6B),
        danger_fill: YELLOW,
        danger_fill_hover: YELLOW,
        danger_on: BLACK,
        danger_pressed_soft: BLACK,
    }
}

/// 半粗体家族名。`main.rs` 的 `install_fonts` 负责注册该家族。
pub fn semibold_family() -> egui::FontFamily {
    egui::FontFamily::Name("semibold".into())
}

/// 把色板与度量写入 egui。**两套明暗 style 同时写**，避免主题切换时出现半套色。
///
/// 不重建窗口、不动 `pixels_per_point`、不重建字体；调用方负责在 `dark` /
/// `high_contrast` / `material` 变化时重新调用本函数。
pub fn apply_theme(ctx: &egui::Context, dark: bool, high_contrast: bool, material: MaterialState) {
    let p = palette(dark, high_contrast, material);
    let mut visuals = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    visuals.dark_mode = dark;
    // 01 §2.3 / §6.7：不给全局 override_text_color，各控件显式取色（禁用色不承载信息）。
    visuals.override_text_color = None;
    visuals.weak_text_color = Some(p.text_secondary);
    visuals.panel_fill = p.base;
    visuals.window_fill = p.popup;
    visuals.faint_bg_color = p.well;
    visuals.extreme_bg_color = p.input;
    visuals.text_edit_bg_color = Some(p.input);
    visuals.hyperlink_color = p.accent_text;
    visuals.selection.bg_fill = p.accent_tint;
    visuals.selection.stroke = Stroke::new(1.0, p.accent_fill);
    visuals.window_stroke = Stroke::new(1.0, p.hairline);
    visuals.window_corner_radius = CornerRadius::same(8);
    // 01 §4.4：仅浮层允许一层低 alpha 投影；高对比度取消。
    visuals.popup_shadow = if high_contrast {
        Shadow::NONE
    } else {
        Shadow {
            offset: [0, 4],
            blur: 16,
            spread: 0,
            color: Color32::from_black_alpha(36),
        }
    };
    visuals.window_shadow = Shadow::NONE;

    visuals.widgets.noninteractive = egui::style::WidgetVisuals {
        bg_fill: p.layer,
        weak_bg_fill: p.layer,
        bg_stroke: Stroke::new(1.0, p.hairline),
        fg_stroke: Stroke::new(1.0, p.text_primary),
        corner_radius: CornerRadius::same(8),
        expansion: 0.0,
    };
    let inactive = egui::style::WidgetVisuals {
        bg_fill: p.layer,
        weak_bg_fill: p.layer,
        bg_stroke: Stroke::new(1.0, p.stroke_control),
        fg_stroke: Stroke::new(1.0, p.text_primary),
        corner_radius: CornerRadius::same(4),
        expansion: 0.0,
    };
    visuals.widgets.inactive = inactive;
    visuals.widgets.hovered = egui::style::WidgetVisuals {
        bg_fill: p.hover,
        weak_bg_fill: p.hover,
        bg_stroke: Stroke::new(1.0, p.stroke_control),
        fg_stroke: Stroke::new(1.0, p.text_primary),
        corner_radius: CornerRadius::same(4),
        expansion: 0.0,
    };
    visuals.widgets.active = egui::style::WidgetVisuals {
        bg_fill: p.pressed,
        weak_bg_fill: p.pressed,
        bg_stroke: Stroke::new(1.0, p.stroke_control),
        fg_stroke: Stroke::new(1.0, p.text_primary),
        corner_radius: CornerRadius::same(4),
        expansion: 0.0,
    };
    visuals.widgets.open = inactive;

    // 只跟系统：不设 set_theme，读不到系统主题时回落浅色（01 R17）。
    ctx.options_mut(|options| {
        options.theme_preference = egui::ThemePreference::System;
        options.fallback_theme = egui::Theme::Light;
        // 02 W-01：界面不允许缩放快捷键改 pixels_per_point。
        options.zoom_with_keyboard = false;
    });
    ctx.set_visuals_of(egui::Theme::Light, visuals.clone());
    ctx.set_visuals_of(egui::Theme::Dark, visuals);
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(14.0, 6.0);
        style.spacing.interact_size = egui::vec2(32.0, 32.0);
        style.spacing.scroll.bar_width = 6.0;
        style.spacing.scroll.floating = true;
        style.animation_time = if high_contrast { 0.0 } else { 0.10 };
        style.text_styles.insert(
            egui::TextStyle::Heading,
            egui::FontId::new(20.0, semibold_family()),
        );
        style
            .text_styles
            .insert(egui::TextStyle::Body, egui::FontId::proportional(13.0));
        style
            .text_styles
            .insert(egui::TextStyle::Button, egui::FontId::proportional(13.0));
        style
            .text_styles
            .insert(egui::TextStyle::Small, egui::FontId::proportional(12.0));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: Color32) -> f32 {
        fn channel(v: u8) -> f32 {
            let s = v as f32 / 255.0;
            if s <= 0.03928 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
    }

    fn contrast(a: Color32, b: Color32) -> f32 {
        let la = luminance(a);
        let lb = luminance(b);
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    /// 把 `top`（可带 alpha）合成到不透明底 `bottom` 上，返回不透明色。
    fn over(top: Color32, bottom: Color32) -> Color32 {
        let [tr, tg, tb, ta] = top.to_srgba_unmultiplied();
        let a = ta as f32 / 255.0;
        let mix = |t: u8, b: u8| -> u8 {
            (t as f32 * a + b as f32 * (1.0 - a))
                .round()
                .clamp(0.0, 255.0) as u8
        };
        Color32::from_rgb(
            mix(tr, bottom.r()),
            mix(tg, bottom.g()),
            mix(tb, bottom.b()),
        )
    }

    const WHITE_BG: Color32 = rgb(255, 255, 255);
    const BLACK_BG: Color32 = rgb(0, 0, 0);

    fn assert_contrast(label: &str, fg: Color32, bg: Color32, min: f32) {
        let ratio = contrast(fg, bg);
        assert!(
            ratio >= min,
            "{label} contrast={ratio:.2} < {min} (fg={fg:?}, bg={bg:?})"
        );
    }

    /// Fluent Solids：01 §2.7 的关键 pair（正文/次文字/主按钮/危险/徽标/描边）。
    #[test]
    fn solid_palette_meets_contrast_targets() {
        for dark in [false, true] {
            let p = solid_palette(dark);
            let tag = if dark { "dark" } else { "light" };
            assert_contrast(&format!("{tag} text on base"), p.text_primary, p.base, 7.0);
            assert_contrast(
                &format!("{tag} text on layer"),
                p.text_primary,
                p.layer,
                7.0,
            );
            assert_contrast(&format!("{tag} text on well"), p.text_primary, p.well, 7.0);
            assert_contrast(
                &format!("{tag} secondary on base"),
                p.text_secondary,
                p.base,
                4.5,
            );
            assert_contrast(
                &format!("{tag} secondary on layer"),
                p.text_secondary,
                p.layer,
                4.5,
            );
            assert_contrast(
                &format!("{tag} secondary on well"),
                p.text_secondary,
                p.well,
                4.5,
            );
            assert_contrast(
                &format!("{tag} secondary on hover"),
                p.text_secondary,
                p.hover,
                4.5,
            );
            assert_contrast(
                &format!("{tag} accent_on on accent_fill"),
                p.accent_on,
                p.accent_fill,
                4.5,
            );
            assert_contrast(
                &format!("{tag} accent_text on layer"),
                p.accent_text,
                p.layer,
                4.5,
            );
            assert_contrast(
                &format!("{tag} accent_text on accent_tint"),
                p.accent_text,
                p.accent_tint,
                4.5,
            );
            assert_contrast(
                &format!("{tag} brand_on on brand_fill"),
                p.brand_on,
                p.brand_fill,
                4.5,
            );
            assert_contrast(
                &format!("{tag} brand_on on brand_fill_hover"),
                p.brand_on,
                p.brand_fill_hover,
                4.5,
            );
            assert_contrast(
                &format!("{tag} brand_on on brand_fill_pressed"),
                p.brand_on,
                p.brand_fill_pressed,
                4.5,
            );
            assert_contrast(
                &format!("{tag} brand_text on layer"),
                p.brand_text,
                p.layer,
                4.5,
            );
            assert_contrast(
                &format!("{tag} success_text on success_bg"),
                p.success_text,
                p.success_bg,
                4.5,
            );
            assert_contrast(
                &format!("{tag} warn_text on warn_bg"),
                p.warn_text,
                p.warn_bg,
                4.5,
            );
            assert_contrast(
                &format!("{tag} danger_text on layer"),
                p.danger_text,
                p.layer,
                4.5,
            );
            assert_contrast(
                &format!("{tag} danger_tint_text on danger_bg"),
                p.danger_tint_text,
                p.danger_bg,
                4.5,
            );
            assert_contrast(
                &format!("{tag} danger_on on danger_fill"),
                p.danger_on,
                p.danger_fill,
                4.5,
            );
            // 描边：只有 stroke_strong 需要 ≥3:1（01 §4.3）。
            assert_contrast(
                &format!("{tag} stroke_strong on layer"),
                p.stroke_strong,
                p.layer,
                3.0,
            );
            assert_contrast(
                &format!("{tag} focus_outer on base"),
                p.focus_outer,
                p.base,
                3.0,
            );
        }
    }

    /// Glass：按最坏壁纸（纯黑 / 纯白）合成后再算对比度（04 §3.2 保护规则 2）。
    #[test]
    fn glass_palette_keeps_contrast_on_worst_case_wallpaper() {
        for dark in [false, true] {
            let p = glass_palette(dark);
            let tag = if dark { "dark" } else { "light" };
            // 该主题最“对抗”的壁纸：浅色主题压在纯黑壁纸上，深色主题压在纯白壁纸上。
            let hostile = if dark { WHITE_BG } else { BLACK_BG };
            let friendly = if dark { BLACK_BG } else { WHITE_BG };
            for (name, desktop) in [("hostile", hostile), ("friendly", friendly)] {
                let base = over(p.base, desktop);
                let layer = over(p.layer, base);
                let well = over(p.well, layer);
                let input = over(p.input, layer);
                assert_contrast(
                    &format!("{tag}/{name} text_primary on base"),
                    p.text_primary,
                    base,
                    4.5,
                );
                assert_contrast(
                    &format!("{tag}/{name} text_secondary on base"),
                    p.text_secondary,
                    base,
                    4.5,
                );
                assert_contrast(
                    &format!("{tag}/{name} text_primary on layer"),
                    p.text_primary,
                    layer,
                    7.0,
                );
                assert_contrast(
                    &format!("{tag}/{name} text_secondary on layer"),
                    p.text_secondary,
                    layer,
                    4.5,
                );
                assert_contrast(
                    &format!("{tag}/{name} text_primary on well"),
                    p.text_primary,
                    well,
                    7.0,
                );
                assert_contrast(
                    &format!("{tag}/{name} text_secondary on well"),
                    p.text_secondary,
                    well,
                    4.5,
                );
                assert_contrast(
                    &format!("{tag}/{name} text_primary on input"),
                    p.text_primary,
                    input,
                    7.0,
                );
                assert_contrast(
                    &format!("{tag}/{name} accent_text on layer"),
                    p.accent_text,
                    layer,
                    4.5,
                );
                assert_contrast(
                    &format!("{tag}/{name} danger_text on layer"),
                    p.danger_text,
                    layer,
                    4.5,
                );
                assert_contrast(
                    &format!("{tag}/{name} brand_text on layer"),
                    p.brand_text,
                    layer,
                    4.5,
                );
                // 选中行：accent_tint 叠在装饰面（base）上。
                let tinted = over(p.accent_tint, base);
                assert_contrast(
                    &format!("{tag}/{name} text_primary on accent_tint/base"),
                    p.text_primary,
                    tinted,
                    4.5,
                );
                assert_contrast(
                    &format!("{tag}/{name} focus_outer on base"),
                    p.focus_outer,
                    base,
                    3.0,
                );
            }
            // 主题自然壁纸下正文与次文字都要 ≥7 / ≥4.5 的更高目标。
            let base_natural = over(p.base, friendly);
            assert_contrast(
                &format!("{tag}/natural text_primary on base"),
                p.text_primary,
                base_natural,
                7.0,
            );
            assert_contrast(
                &format!("{tag}/natural text_secondary on base"),
                p.text_secondary,
                base_natural,
                4.5,
            );
            // 不透明的品牌/语义色与实色分支完全一致。
            assert_contrast(
                &format!("{tag} brand_on on brand_fill"),
                p.brand_on,
                p.brand_fill,
                4.5,
            );
            assert_contrast(
                &format!("{tag} success_text on success_bg"),
                p.success_text,
                p.success_bg,
                4.5,
            );
            assert_contrast(
                &format!("{tag} warn_text on warn_bg"),
                p.warn_text,
                p.warn_bg,
                4.5,
            );
            assert_contrast(
                &format!("{tag} danger_on on danger_fill"),
                p.danger_on,
                p.danger_fill,
                4.5,
            );
        }
    }

    #[test]
    fn high_contrast_palette_is_readable() {
        let p = high_contrast_palette();
        assert!(p.high_contrast);
        assert_contrast("hc text on base", p.text_primary, p.base, 7.0);
        assert_contrast("hc secondary on base", p.text_secondary, p.base, 7.0);
        assert_contrast("hc accent_text on base", p.accent_text, p.base, 7.0);
        assert_contrast(
            "hc accent_on on accent_fill",
            p.accent_on,
            p.accent_fill,
            7.0,
        );
        assert_contrast("hc brand_on on brand_fill", p.brand_on, p.brand_fill, 7.0);
        assert_contrast("hc success on base", p.success_text, p.base, 7.0);
        assert_contrast("hc warn on base", p.warn_text, p.base, 7.0);
        assert_contrast("hc danger on base", p.danger_text, p.base, 7.0);
        assert_contrast("hc stroke_strong on base", p.stroke_strong, p.base, 7.0);
        assert_contrast("hc focus_outer on base", p.focus_outer, p.base, 7.0);
        // 表面阶梯归零：所有承载面都是纯黑。
        for surface in [p.base, p.layer, p.well, p.input, p.popup] {
            assert_eq!(surface, Color32::BLACK);
        }
    }

    #[test]
    fn palette_selection_routes_by_material_and_high_contrast() {
        for dark in [false, true] {
            let solid = palette(dark, false, MaterialState::Solids);
            let glass = palette(dark, false, MaterialState::Acrylic);
            let hc = palette(dark, true, MaterialState::Solids);
            assert_eq!(solid.base.a(), 255, "实色分支必须完全不透明");
            assert!(glass.base.a() < 255, "玻璃分支底色必须带 alpha");
            assert!(hc.high_contrast);
            // 高对比度不受明暗与材质影响。
            assert_eq!(hc.base, Color32::BLACK);
            assert_eq!(hc.base, palette(dark, true, MaterialState::Acrylic).base);
        }
    }

    /// 旧的青黑深色底（`#0B1E1B`）已按 01 §9.1-3 移除：深色必须是中性灰。
    #[test]
    fn dark_solid_surfaces_are_neutral_gray() {
        let p = solid_palette(true);
        for surface in [p.base, p.layer, p.well] {
            assert_eq!(surface.r(), surface.g(), "深色表面 {surface:?} 应为中性灰");
            assert_eq!(surface.g(), surface.b(), "深色表面 {surface:?} 应为中性灰");
        }
        assert_eq!(p.base, rgb(0x20, 0x20, 0x20));
        assert_eq!(p.layer, rgb(0x28, 0x28, 0x28));
        assert_eq!(p.well, rgb(0x1F, 0x1F, 0x1F));
    }
}
