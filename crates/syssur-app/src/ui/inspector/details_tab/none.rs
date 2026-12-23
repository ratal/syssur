use super::super::InspectorAction;
use super::super::{pill_badge, wrapped_label};
use crate::i18n::{tr, Locale, TextKey};
use crate::ui::icons::UiIcon;
use crate::ui::theme::ThemePalette;
use egui::{CornerRadius, Margin, RichText, Stroke, Ui};

pub(super) fn show(ui: &mut Ui, locale: Locale) -> Option<InspectorAction> {
    let action = None;
    let panel_w = ui.available_width().max(200.0);
    let palette = ThemePalette::from_visuals(ui.visuals());

    ui.add_space(16.0);
    egui::Frame::NONE
        .fill(palette.elevated_bg)
        .stroke(Stroke::new(1.0, palette.border_hairline))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_min_width((panel_w - 30.0).max(160.0));
            ui.vertical_centered(|ui| {
                let (irec, _) =
                    ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::hover());
                crate::ui::icons::paint_icon(
                    ui.painter(),
                    irec,
                    UiIcon::Inspector,
                    palette.text_muted,
                );
                ui.add_space(6.0);
                wrapped_label(
                    ui,
                    RichText::new(tr(locale, TextKey::DetailsSelectHint)).color(palette.text_muted),
                );
                ui.add_space(6.0);
                pill_badge(
                    ui,
                    "Ctrl+K",
                    palette.accent,
                    palette.accent_soft.gamma_multiply(0.5),
                );
            });
        });
    action
}
