//! Centralized Dark & Light design system tokens, `egui::Visuals` / `egui_dock::Style`
//! configuration, modal backdrop scrim, and cross-platform theme persistence.

use egui::{Color32, CornerRadius, Margin, Shadow, Stroke, Visuals};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

impl ThemeMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }

    pub const fn is_dark(self) -> bool {
        matches!(self, Self::Dark)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ThemePalette {
    pub is_dark: bool,
    pub canvas_bg: Color32,
    pub canvas_dot: Color32,
    pub panel_bg: Color32,
    pub elevated_bg: Color32,
    pub input_bg: Color32,
    pub modal_bg: Color32,
    pub border_hairline: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub text_primary: Color32,
    pub text_muted: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub info: Color32,
    pub port_normal: Color32,
    pub port_conjugated: Color32,
    pub port_bg: Color32,
    pub selection_ring: Color32,
    pub backdrop_scrim: Color32,
}

impl ThemePalette {
    pub fn dark() -> Self {
        Self {
            is_dark: true,
            canvas_bg: Color32::from_rgb(14, 18, 24),
            canvas_dot: Color32::from_rgb(34, 43, 58),
            panel_bg: Color32::from_rgb(20, 25, 34),
            elevated_bg: Color32::from_rgb(27, 34, 46),
            input_bg: Color32::from_rgb(24, 30, 41),
            modal_bg: Color32::from_rgb(31, 39, 53),
            border_hairline: Color32::from_rgb(45, 56, 74),
            accent: Color32::from_rgb(76, 154, 255),
            accent_soft: Color32::from_rgba_premultiplied(28, 60, 102, 160),
            text_primary: Color32::from_rgb(228, 235, 245),
            text_muted: Color32::from_rgb(140, 152, 173),
            success: Color32::from_rgb(74, 210, 128),
            warning: Color32::from_rgb(240, 190, 82),
            danger: Color32::from_rgb(245, 108, 108),
            info: Color32::from_rgb(110, 200, 245),
            port_normal: Color32::from_rgb(100, 198, 248),
            port_conjugated: Color32::from_rgb(245, 165, 92),
            port_bg: Color32::from_rgb(22, 28, 38),
            selection_ring: Color32::from_rgb(255, 230, 115),
            backdrop_scrim: Color32::from_rgba_unmultiplied(6, 9, 14, 96),
        }
    }

    pub fn light() -> Self {
        Self {
            is_dark: false,
            canvas_bg: Color32::from_rgb(245, 247, 251),
            canvas_dot: Color32::from_rgb(212, 220, 232),
            panel_bg: Color32::from_rgb(236, 240, 247),
            elevated_bg: Color32::from_rgb(255, 255, 255),
            input_bg: Color32::from_rgb(255, 255, 255),
            modal_bg: Color32::from_rgb(255, 255, 255),
            border_hairline: Color32::from_rgb(203, 213, 226),
            accent: Color32::from_rgb(37, 99, 235),
            accent_soft: Color32::from_rgba_premultiplied(214, 228, 255, 255),
            text_primary: Color32::from_rgb(24, 33, 47),
            text_muted: Color32::from_rgb(91, 103, 122),
            success: Color32::from_rgb(21, 128, 61),
            warning: Color32::from_rgb(180, 105, 14),
            danger: Color32::from_rgb(205, 42, 42),
            info: Color32::from_rgb(3, 105, 161),
            port_normal: Color32::from_rgb(3, 105, 161),
            port_conjugated: Color32::from_rgb(194, 89, 10),
            port_bg: Color32::from_rgb(248, 250, 253),
            selection_ring: Color32::from_rgb(217, 119, 6),
            backdrop_scrim: Color32::from_rgba_unmultiplied(15, 23, 42, 72),
        }
    }

    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self::dark(),
            ThemeMode::Light => Self::light(),
        }
    }

    pub fn from_visuals(visuals: &Visuals) -> Self {
        if visuals.dark_mode {
            Self::dark()
        } else {
            Self::light()
        }
    }
}

pub fn apply_theme(ctx: &egui::Context, mode: ThemeMode) {
    let p = ThemePalette::for_mode(mode);
    let mut visuals = if mode.is_dark() {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    visuals.panel_fill = p.panel_bg;
    visuals.window_fill = p.modal_bg;
    visuals.window_stroke = Stroke::new(1.0, p.border_hairline);
    visuals.window_corner_radius = CornerRadius::same(8);
    visuals.window_shadow = Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_rgba_unmultiplied(0, 0, 0, if p.is_dark { 130 } else { 42 }),
    };
    visuals.popup_shadow = Shadow {
        offset: [0, 4],
        blur: 12,
        spread: 0,
        color: Color32::from_rgba_unmultiplied(0, 0, 0, if p.is_dark { 115 } else { 32 }),
    };

    visuals.extreme_bg_color = p.input_bg;
    visuals.faint_bg_color = p.elevated_bg;
    visuals.override_text_color = None;
    visuals.warn_fg_color = p.warning;
    visuals.error_fg_color = p.danger;
    visuals.hyperlink_color = p.accent;

    visuals.selection.bg_fill = p.accent_soft;
    visuals.selection.stroke = Stroke::new(1.0, p.accent);

    let cr = CornerRadius::same(5);
    visuals.widgets.noninteractive.bg_fill = p.panel_bg;
    visuals.widgets.noninteractive.weak_bg_fill = p.panel_bg;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border_hairline);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.noninteractive.corner_radius = cr;

    visuals.widgets.inactive.bg_fill = p.elevated_bg;
    visuals.widgets.inactive.weak_bg_fill = p.elevated_bg;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, p.border_hairline);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.inactive.corner_radius = cr;

    let hover_bg = if p.is_dark {
        Color32::from_rgb(38, 48, 65)
    } else {
        Color32::from_rgb(228, 235, 246)
    };
    visuals.widgets.hovered.bg_fill = hover_bg;
    visuals.widgets.hovered.weak_bg_fill = hover_bg;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, p.accent);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.hovered.corner_radius = cr;

    let active_bg = if p.is_dark {
        Color32::from_rgb(46, 62, 86)
    } else {
        Color32::from_rgb(213, 224, 243)
    };
    visuals.widgets.active.bg_fill = active_bg;
    visuals.widgets.active.weak_bg_fill = active_bg;
    visuals.widgets.active.bg_stroke = Stroke::new(1.2, p.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.active.corner_radius = cr;

    visuals.widgets.open.bg_fill = hover_bg;
    visuals.widgets.open.weak_bg_fill = hover_bg;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, p.border_hairline);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.open.corner_radius = cr;

    ctx.set_visuals(visuals);
    ctx.global_style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(6.0, 5.0);
        style.spacing.button_padding = egui::vec2(8.0, 4.0);
        style.spacing.window_margin = Margin::same(12);
    });
}

pub fn dock_style(mode: ThemeMode, egui_style: &egui::Style) -> egui_dock::Style {
    let p = ThemePalette::for_mode(mode);
    let mut style = egui_dock::Style::from_egui(egui_style);

    style.main_surface_border_stroke = Stroke::new(1.0, p.border_hairline);
    style.main_surface_border_rounding = CornerRadius::ZERO;

    style.separator.width = 1.0;
    style.separator.color_idle = p.border_hairline;
    style.separator.color_hovered = p.accent;
    style.separator.color_dragged = p.accent;

    style.tab_bar.bg_fill = p.panel_bg;
    style.tab_bar.height = 28.0;
    style.tab_bar.hline_color = p.border_hairline;

    style.tab.tab_body.bg_fill = p.canvas_bg;
    style.tab.tab_body.stroke = Stroke::NONE;
    style.tab.tab_body.inner_margin = Margin::same(6);
    style.tab.hline_below_active_tab_name = true;
    style.tab.spacing = 2.0;

    style.tab.active.bg_fill = p.elevated_bg;
    style.tab.active.text_color = p.text_primary;
    style.tab.active.outline_color = p.border_hairline;
    style.tab.active.corner_radius = CornerRadius {
        nw: 5,
        ne: 5,
        sw: 0,
        se: 0,
    };

    style.tab.focused.bg_fill = p.elevated_bg;
    style.tab.focused.text_color = p.accent;
    style.tab.focused.outline_color = p.accent;
    style.tab.focused.corner_radius = style.tab.active.corner_radius;

    style.tab.inactive.bg_fill = p.panel_bg;
    style.tab.inactive.text_color = p.text_muted;
    style.tab.inactive.outline_color = Color32::TRANSPARENT;
    style.tab.inactive.corner_radius = style.tab.active.corner_radius;

    style.tab.hovered.bg_fill = p.elevated_bg;
    style.tab.hovered.text_color = p.text_primary;
    style.tab.hovered.outline_color = p.border_hairline;
    style.tab.hovered.corner_radius = style.tab.active.corner_radius;

    style
}

/// Paints a soft translucent scrim behind open floating modal windows so foreground
/// controls stand apart cleanly from complex diagrams underneath.
pub fn paint_modal_backdrop(ctx: &egui::Context, mode: ThemeMode) {
    let p = ThemePalette::for_mode(mode);
    let rect = ctx.content_rect();
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Middle,
        egui::Id::unique("syssur_modal_backdrop_scrim"),
    ));
    painter.rect_filled(rect, 0.0, p.backdrop_scrim);
}

#[derive(Serialize, Deserialize)]
struct PersistedTheme {
    mode: ThemeMode,
}

#[cfg(not(target_arch = "wasm32"))]
fn theme_config_path() -> Option<std::path::PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
        let p = std::path::PathBuf::from(xdg);
        if !p.as_os_str().is_empty() {
            return Some(p.join("syssur").join("theme.json"));
        }
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(
        std::path::PathBuf::from(home)
            .join(".config")
            .join("syssur")
            .join("theme.json"),
    )
}

#[cfg(target_arch = "wasm32")]
const WASM_THEME_KEY: &str = "syssur_theme_v1";

pub fn load_theme_mode() -> ThemeMode {
    if cfg!(test) {
        return ThemeMode::Dark;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let Some(path) = theme_config_path() else {
            return ThemeMode::Dark;
        };
        let Ok(raw) = std::fs::read_to_string(&path) else {
            return ThemeMode::Dark;
        };
        serde_json::from_str::<PersistedTheme>(&raw)
            .map(|t| t.mode)
            .unwrap_or(ThemeMode::Dark)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) else {
            return ThemeMode::Dark;
        };
        let Ok(Some(raw)) = storage.get_item(WASM_THEME_KEY) else {
            return ThemeMode::Dark;
        };
        serde_json::from_str::<PersistedTheme>(&raw)
            .map(|t| t.mode)
            .unwrap_or(ThemeMode::Dark)
    }
}

pub fn save_theme_mode(
    mode: ThemeMode,
) -> Result<(), crate::app::settings_store::SettingsPersistenceError> {
    if cfg!(test) {
        return Ok(());
    }
    let json = serde_json::to_string_pretty(&PersistedTheme { mode })?;
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Some(path) = theme_config_path() {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| {
                    crate::app::settings_store::SettingsPersistenceError::Write {
                        path: parent.to_path_buf(),
                        message: format!("create theme config directory: {e}"),
                    }
                })?;
            }
            std::fs::write(&path, json).map_err(|e| {
                crate::app::settings_store::SettingsPersistenceError::Write {
                    path,
                    message: e.to_string(),
                }
            })?;
            return Ok(());
        }
        Err(
            crate::app::settings_store::SettingsPersistenceError::Unavailable(
                "could not determine theme config directory".to_string(),
            ),
        )
    }
    #[cfg(target_arch = "wasm32")]
    {
        let storage = web_sys::window()
            .and_then(|w| w.local_storage().ok().flatten())
            .ok_or_else(|| {
                crate::app::settings_store::SettingsPersistenceError::Unavailable(
                    "browser localStorage".to_string(),
                )
            })?;
        storage.set_item(WASM_THEME_KEY, &json).map_err(|_| {
            crate::app::settings_store::SettingsPersistenceError::Unavailable(
                "writing theme browser localStorage".to_string(),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_palettes_and_dock_style_build_for_dark_and_light() {
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            let ctx = egui::Context::default();
            apply_theme(&ctx, mode);
            let palette = ThemePalette::for_mode(mode);
            assert_eq!(palette.is_dark, mode.is_dark());
            let dock = dock_style(mode, &ctx.global_style());
            assert_eq!(dock.tab_bar.bg_fill, palette.panel_bg);
            assert_eq!(dock.tab.tab_body.bg_fill, palette.canvas_bg);
            assert_ne!(palette.canvas_bg, palette.panel_bg);
        }
        assert_eq!(ThemeMode::Dark.toggle(), ThemeMode::Light);
        assert_eq!(ThemeMode::Light.toggle(), ThemeMode::Dark);
    }
}
