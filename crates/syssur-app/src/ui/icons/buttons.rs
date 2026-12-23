use super::super::theme::ThemePalette;
use super::{paint_icon, UiIcon};
use egui::{pos2, vec2, Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui};

pub fn rail_button(
    ui: &mut Ui,
    icon: UiIcon,
    active: bool,
    tooltip: &str,
    palette: &ThemePalette,
) -> egui::Response {
    let size = vec2(32.0, 32.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        if active {
            ui.painter().rect_filled(rect, 6.0, palette.accent_soft);
            let bar = Rect::from_min_max(
                pos2(rect.left() - 3.0, rect.top() + 5.0),
                pos2(rect.left(), rect.bottom() - 5.0),
            );
            ui.painter().rect_filled(bar, 1.5, palette.accent);
        } else if resp.hovered() {
            ui.painter().rect_filled(rect, 6.0, palette.elevated_bg);
        }
        let color = if active {
            palette.accent
        } else if resp.hovered() {
            palette.text_primary
        } else {
            palette.text_muted
        };
        paint_icon(ui.painter(), rect.shrink(6.0), icon, color);
    }
    resp.on_hover_text(tooltip)
}

pub fn icon_button(
    ui: &mut Ui,
    icon: UiIcon,
    active: bool,
    enabled: bool,
    tooltip: &str,
    palette: &ThemePalette,
) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(26.0, 24.0), sense);
    if ui.is_rect_visible(rect) {
        if active && enabled {
            ui.painter().rect_filled(rect, 4.0, palette.accent_soft);
        } else if resp.hovered() && enabled {
            ui.painter().rect_filled(rect, 4.0, palette.elevated_bg);
        }
        let color = if !enabled {
            palette.text_muted.gamma_multiply(0.45)
        } else if active {
            palette.accent
        } else if resp.hovered() {
            palette.text_primary
        } else {
            palette.text_muted
        };
        paint_icon(ui.painter(), rect.shrink(3.0), icon, color);
    }
    resp.on_hover_text(tooltip)
}

/// Prominent icon button for inspector header action toolbars (Def<->Usage, Code, Copy, Delete).
pub fn header_icon_button(
    ui: &mut Ui,
    icon: UiIcon,
    tint: Option<Color32>,
    tooltip: &str,
    palette: &ThemePalette,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0, 26.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let fill = if resp.hovered() {
            match tint {
                Some(c) if c == palette.danger => palette.danger.gamma_multiply(0.22),
                _ => palette.accent_soft.gamma_multiply(0.75),
            }
        } else {
            palette.panel_bg.gamma_multiply(0.7)
        };
        let border = if resp.hovered() {
            tint.unwrap_or(palette.accent).gamma_multiply(0.6)
        } else {
            palette.border_hairline
        };
        ui.painter().rect(
            rect,
            CornerRadius::same(5),
            fill,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        let color = if resp.hovered() {
            tint.unwrap_or(palette.text_primary)
        } else {
            tint.unwrap_or(palette.text_primary.gamma_multiply(0.85))
        };
        paint_icon(ui.painter(), rect.shrink(3.5), icon, color);
    }
    resp.on_hover_text(tooltip)
}

pub fn mini_icon_button(
    ui: &mut Ui,
    icon: UiIcon,
    tint: Option<Color32>,
    tooltip: &str,
    palette: &ThemePalette,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(24.0, 22.0), Sense::click());
    if ui.is_rect_visible(rect) {
        if resp.hovered() {
            let hover_fill = match tint {
                Some(c) if c == palette.danger => palette.danger.gamma_multiply(0.18),
                _ => palette.accent_soft.gamma_multiply(0.6),
            };
            ui.painter().rect_filled(rect, 4.0, hover_fill);
        }
        let color = if resp.hovered() {
            tint.unwrap_or(palette.text_primary)
        } else {
            tint.map(|c| c.gamma_multiply(0.88))
                .unwrap_or(palette.text_muted)
        };
        paint_icon(ui.painter(), rect.shrink(3.0), icon, color);
    }
    resp.on_hover_text(tooltip)
}
