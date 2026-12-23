use crate::ui::icons::{paint_icon, UiIcon};
use crate::ui::theme::ThemePalette;
use egui::{vec2, Align2, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Ui};
use syssur_model::ViewKind;

pub(super) fn kind_short_label(kind: ViewKind) -> &'static str {
    match kind {
        ViewKind::General => "General",
        ViewKind::Interconnection => "Interconn.",
        ViewKind::ActionFlow => "Action",
        ViewKind::StateTransition => "State",
        ViewKind::Sequence => "Sequence",
        ViewKind::Geometry => "Geometry",
        ViewKind::Grid => "Grid",
        ViewKind::Browser => "Browser",
    }
}

pub(super) fn pill_button(
    ui: &mut Ui,
    id: egui::Id,
    icon: UiIcon,
    label: &str,
    is_open: bool,
    accent_style: bool,
    palette: &ThemePalette,
) -> egui::Response {
    let font = FontId::proportional(12.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), palette.text_primary);
    let w = (galley.size().x + 48.0).clamp(96.0, 220.0);
    let h = 24.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let _ = id;

    if ui.is_rect_visible(rect) {
        let fill = if accent_style || is_open {
            palette.accent_soft
        } else if resp.hovered() {
            palette.elevated_bg
        } else {
            palette.input_bg
        };
        let border = if accent_style || is_open {
            palette.accent
        } else if resp.hovered() {
            palette.text_muted.gamma_multiply(0.6)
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
        let icon_color = if accent_style || is_open {
            palette.accent
        } else {
            palette.text_muted
        };
        let icon_rect = Rect::from_min_size(
            Pos2::new(rect.left() + 6.0, rect.center().y - 7.0),
            vec2(14.0, 14.0),
        );
        paint_icon(ui.painter(), icon_rect, icon, icon_color);
        let text_max = (w - 46.0).max(36.0);
        let text_rect = Rect::from_min_max(
            Pos2::new(icon_rect.right() + 5.0, rect.top()),
            Pos2::new(icon_rect.right() + 5.0 + text_max, rect.bottom()),
        );
        ui.painter().with_clip_rect(text_rect).text(
            Pos2::new(text_rect.left(), rect.center().y),
            Align2::LEFT_CENTER,
            label,
            font,
            palette.text_primary,
        );
        let chev = if is_open { "▴" } else { "▾" };
        ui.painter().text(
            Pos2::new(rect.right() - 10.0, rect.center().y),
            Align2::CENTER_CENTER,
            chev,
            FontId::proportional(11.0),
            palette.text_muted,
        );
    }
    resp
}

pub(super) fn dynamic_popup_max_height(ctx: &egui::Context, anchor_rect: Rect) -> f32 {
    let vp = ctx.content_rect();
    let below = vp.bottom() - anchor_rect.bottom() - 24.0;
    let above = anchor_rect.top() - vp.top() - 24.0;
    below.max(above).clamp(220.0, 640.0)
}
