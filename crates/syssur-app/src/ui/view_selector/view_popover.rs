use super::options::{ViewOption, BEHAVIOURAL_OPTIONS, INSIGHT_OPTIONS, STRUCTURAL_OPTIONS};
use super::widgets::{dynamic_popup_max_height, pill_button};
use super::{view_mode_meta, ViewSelectorUiState};
use crate::i18n::{tr, Locale, TextKey};
use crate::ui::icons::{paint_icon, UiIcon};
use crate::ui::theme::ThemePalette;
use crate::views::TabViewMode;
use egui::{vec2, Align2, Color32, FontId, Pos2, Rect, ScrollArea, Sense, Ui};

struct CategorySection<'a> {
    header_key: TextKey,
    cat_icon: UiIcon,
    accent: Color32,
    options: &'a [ViewOption],
}

fn render_category_section(
    ui: &mut Ui,
    section: &CategorySection<'_>,
    is_open: &mut bool,
    current_mode: TabViewMode,
    locale: Locale,
    palette: &ThemePalette,
) -> Option<TabViewMode> {
    let header_key = section.header_key;
    let cat_icon = section.cat_icon;
    let accent = section.accent;
    let options = section.options;
    let mut picked = None;
    let w = ui.available_width().max(280.0);
    let (hrect, hresp) = ui.allocate_exact_size(vec2(w, 22.0), Sense::click());
    if ui.is_rect_visible(hrect) {
        if hresp.hovered() {
            ui.painter().rect_filled(hrect, 4.0, palette.elevated_bg);
        }
        let arrow = if *is_open { "▾" } else { "▸" };
        ui.painter().text(
            Pos2::new(hrect.left() + 8.0, hrect.center().y),
            Align2::LEFT_CENTER,
            arrow,
            FontId::proportional(10.5),
            palette.text_muted,
        );
        let ir = Rect::from_min_size(
            Pos2::new(hrect.left() + 20.0, hrect.center().y - 6.0),
            vec2(12.0, 12.0),
        );
        paint_icon(ui.painter(), ir, cat_icon, accent);
        ui.painter().text(
            Pos2::new(ir.right() + 6.0, hrect.center().y),
            Align2::LEFT_CENTER,
            tr(locale, header_key).to_ascii_uppercase(),
            FontId::proportional(10.5),
            palette.text_muted,
        );
        ui.painter().text(
            Pos2::new(hrect.right() - 10.0, hrect.center().y),
            Align2::RIGHT_CENTER,
            options.len().to_string(),
            FontId::proportional(10.5),
            palette.text_muted,
        );
    }
    if hresp.clicked() {
        *is_open = !*is_open;
    }

    if *is_open {
        for opt in options {
            let active = opt.mode == current_mode;
            let (rect, resp) = ui.allocate_exact_size(vec2(w, 38.0), Sense::click());
            if ui.is_rect_visible(rect) {
                if active {
                    ui.painter().rect_filled(rect, 5.0, palette.accent_soft);
                } else if resp.hovered() {
                    ui.painter().rect_filled(rect, 5.0, palette.elevated_bg);
                }
                let ir = Rect::from_min_size(
                    Pos2::new(rect.left() + 14.0, rect.center().y - 8.0),
                    vec2(16.0, 16.0),
                );
                paint_icon(
                    ui.painter(),
                    ir,
                    opt.icon,
                    if active {
                        palette.accent
                    } else {
                        palette.text_muted
                    },
                );
                ui.painter().text(
                    Pos2::new(ir.right() + 9.0, rect.top() + 12.0),
                    Align2::LEFT_CENTER,
                    tr(locale, opt.title_key),
                    FontId::proportional(12.5),
                    if active {
                        palette.accent
                    } else {
                        palette.text_primary
                    },
                );
                ui.painter().text(
                    Pos2::new(ir.right() + 9.0, rect.top() + 27.0),
                    Align2::LEFT_CENTER,
                    tr(locale, opt.desc_key),
                    FontId::proportional(10.5),
                    palette.text_muted,
                );
                if active {
                    ui.painter().circle_filled(
                        Pos2::new(rect.right() - 12.0, rect.center().y),
                        3.2,
                        palette.accent,
                    );
                }
            }
            if resp.clicked() {
                picked = Some(opt.mode);
                ui.close();
            }
        }
    }
    picked
}

/// Renders the categorized View Selector popover trigger (`[ icon View ▾ ]`).
pub(crate) fn show_view_selector_popover(
    ui: &mut Ui,
    tab_id: usize,
    current_mode: TabViewMode,
    selector_state: &mut ViewSelectorUiState,
    locale: Locale,
    palette: &ThemePalette,
) -> Option<TabViewMode> {
    let (active_icon, active_key) = view_mode_meta(current_mode);
    let popup_id = ui.scope_id().with(("view_selector_popup", tab_id));
    let is_open = egui::Popup::is_id_open(ui.ctx(), popup_id);
    let btn = pill_button(
        ui,
        popup_id,
        active_icon,
        tr(locale, active_key),
        is_open,
        true,
        palette,
    );
    let max_popup_h = dynamic_popup_max_height(ui.ctx(), btn.rect);
    let mut picked = None;

    egui::Popup::from_toggle_button_response(&btn)
        .id(popup_id)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .width(318.0)
        .show(|ui| {
            ScrollArea::vertical()
                .min_scrolled_height(max_popup_h)
                .max_height(max_popup_h)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    if let Some(m) = render_category_section(
                        ui,
                        &CategorySection {
                            header_key: TextKey::ViewCatStructural,
                            cat_icon: UiIcon::ViewGeneral,
                            accent: palette.accent,
                            options: STRUCTURAL_OPTIONS,
                        },
                        &mut selector_state.structural_open,
                        current_mode,
                        locale,
                        palette,
                    ) {
                        picked = Some(m);
                    }
                    ui.separator();
                    if let Some(m) = render_category_section(
                        ui,
                        &CategorySection {
                            header_key: TextKey::ViewCatBehavioural,
                            cat_icon: UiIcon::ViewActionFlow,
                            accent: palette.success,
                            options: BEHAVIOURAL_OPTIONS,
                        },
                        &mut selector_state.behavioural_open,
                        current_mode,
                        locale,
                        palette,
                    ) {
                        picked = Some(m);
                    }
                    ui.separator();
                    if let Some(m) = render_category_section(
                        ui,
                        &CategorySection {
                            header_key: TextKey::ViewCatInsight,
                            cat_icon: UiIcon::ViewAnalytics,
                            accent: palette.warning,
                            options: INSIGHT_OPTIONS,
                        },
                        &mut selector_state.insight_open,
                        current_mode,
                        locale,
                        palette,
                    ) {
                        picked = Some(m);
                    }
                });
        });

    picked
}
