use crate::ui::icons::{mini_icon_button, UiIcon};
use crate::ui::theme::ThemePalette;
use egui::{Color32, CornerRadius, Key, Margin, RichText, Sense, Stroke, TextEdit, Ui};

/// Semantic accent color for SysML v2 element & relationship kind badges.
pub(super) fn kind_badge_color(
    kind_label: &str,
    kind_hint: Option<&str>,
    palette: &ThemePalette,
) -> Color32 {
    let hint = kind_hint.unwrap_or("");
    let lower = kind_label.to_ascii_lowercase();
    if lower.contains("view") || hint.starts_with("view") {
        if palette.is_dark {
            Color32::from_rgb(168, 128, 250)
        } else {
            Color32::from_rgb(124, 58, 237)
        }
    } else if lower.contains("port") || hint.starts_with("port") {
        palette.port_normal
    } else if lower.contains("requirement") || hint.starts_with("requirement") {
        palette.warning
    } else if lower.contains("part def") || hint == "part def" || lower.ends_with("definition") {
        palette.accent
    } else if lower.contains("part usage") || hint == "part" {
        palette.success
    } else {
        palette.info
    }
}

/// Compact rounded pill badge used for element kinds, counts, origin tags, and active modifiers.
pub(super) fn pill_badge(ui: &mut Ui, text: &str, fg: Color32, bg: Color32) {
    egui::Frame::NONE
        .fill(bg)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(10.5).strong().color(fg));
        });
}

/// Full-width or inline segmented button group sharing one crisp outer border.
pub(super) fn segmented_tabs<T: Copy + PartialEq>(
    ui: &mut Ui,
    current: &mut T,
    items: &[(T, &str, Option<&str>)],
    palette: &ThemePalette,
) -> Option<T> {
    let mut clicked_val = None;
    egui::Frame::NONE
        .fill(palette.input_bg)
        .stroke(Stroke::new(1.0, palette.border_hairline))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for &(val, label, tip) in items {
                    let selected = *current == val;
                    let fill = if selected {
                        palette.accent_soft
                    } else {
                        Color32::TRANSPARENT
                    };
                    let fg = if selected {
                        if palette.is_dark {
                            Color32::WHITE
                        } else {
                            palette.accent
                        }
                    } else {
                        palette.text_muted
                    };
                    let btn = egui::Button::new(RichText::new(label).small().strong().color(fg))
                        .fill(fill)
                        .stroke(if selected {
                            Stroke::new(1.0, palette.accent.gamma_multiply(0.5))
                        } else {
                            Stroke::NONE
                        })
                        .corner_radius(CornerRadius::same(4));
                    let mut resp = ui.add(btn);
                    if let Some(t) = tip {
                        resp = resp.on_hover_text(t);
                    }
                    if resp.clicked() {
                        *current = val;
                        clicked_val = Some(val);
                    }
                }
            });
        });
    clicked_val
}

/// Full-width elevated section card with an uppercase muted title, optional count badge, and right slot.
pub(super) fn section_card<R>(
    ui: &mut Ui,
    palette: &ThemePalette,
    title: &str,
    count: Option<usize>,
    header_right: impl FnOnce(&mut Ui) -> R,
    body: impl FnOnce(&mut Ui),
) -> R {
    let avail = ui.available_width();
    egui::Frame::NONE
        .fill(palette.elevated_bg)
        .stroke(Stroke::new(1.0, palette.border_hairline))
        .corner_radius(CornerRadius::same(7))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_min_width((avail - 22.0).max(120.0));
            let hdr_res = ui
                .horizontal(|ui| {
                    ui.label(
                        RichText::new(title.to_uppercase())
                            .size(10.5)
                            .strong()
                            .color(palette.text_muted),
                    );
                    if let Some(c) = count {
                        pill_badge(ui, &c.to_string(), palette.text_muted, palette.panel_bg);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        header_right(ui)
                    })
                    .inner
                })
                .inner;
            ui.add_space(5.0);
            body(ui);
            hdr_res
        })
        .inner
}

pub(super) struct SectionCardHeader<'a> {
    pub id_salt: &'a str,
    pub title: &'a str,
    pub default_open: bool,
    pub force_open: bool,
    pub count: Option<usize>,
    pub summary_pills: &'a [(&'a str, Color32)],
}

/// Collapsible section card that remembers open/closed state and displays summary pills when collapsed.
pub(super) fn collapsible_section_card(
    ui: &mut Ui,
    palette: &ThemePalette,
    header: SectionCardHeader<'_>,
    header_right: impl FnOnce(&mut Ui),
    body: impl FnOnce(&mut Ui),
) {
    let SectionCardHeader {
        id_salt,
        title,
        default_open,
        force_open,
        count,
        summary_pills,
    } = header;
    let id = ui.make_persistent_id(id_salt);
    let mut is_open = ui
        .data_mut(|d| d.get_temp::<bool>(id))
        .unwrap_or(default_open);
    if force_open {
        is_open = true;
    }

    let avail = ui.available_width();
    egui::Frame::NONE
        .fill(palette.elevated_bg)
        .stroke(Stroke::new(1.0, palette.border_hairline))
        .corner_radius(CornerRadius::same(7))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_min_width((avail - 22.0).max(120.0));
            ui.horizontal(|ui| {
                let chevron = if is_open { "▾" } else { "▸" };
                let toggle_resp = ui
                    .add(
                        egui::Button::new(
                            RichText::new(format!("{chevron} {}", title.to_uppercase()))
                                .size(10.5)
                                .strong()
                                .color(palette.text_muted),
                        )
                        .frame(false),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if toggle_resp.clicked() {
                    is_open = !is_open;
                }
                if let Some(c) = count {
                    pill_badge(ui, &c.to_string(), palette.text_muted, palette.panel_bg);
                }
                if !is_open && !summary_pills.is_empty() {
                    for &(txt, col) in summary_pills.iter().take(3) {
                        pill_badge(ui, txt, col, col.gamma_multiply(0.16));
                    }
                    if summary_pills.len() > 3 {
                        pill_badge(
                            ui,
                            &format!("+{}", summary_pills.len() - 3),
                            palette.text_muted,
                            palette.panel_bg,
                        );
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    header_right(ui);
                });
            });
            if is_open {
                ui.add_space(5.0);
                body(ui);
            }
        });

    ui.data_mut(|d| d.insert_temp(id, is_open));
}

/// Nested subtle card used inside Attributes / Ports sections.
pub(super) fn sub_card(ui: &mut Ui, palette: &ThemePalette, body: impl FnOnce(&mut Ui)) {
    let avail = ui.available_width();
    egui::Frame::NONE
        .fill(palette.panel_bg)
        .stroke(Stroke::new(1.0, palette.border_hairline))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_min_width((avail - 18.0).max(100.0));
            body(ui);
        });
}

/// Aligned 2-column property row (`label_w` fixed left column + fluid remaining control column).
pub(super) fn property_row(
    ui: &mut Ui,
    label_w: f32,
    label: &str,
    palette: &ThemePalette,
    add_control: impl FnOnce(&mut Ui),
) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(label_w, 20.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.label(RichText::new(label).small().color(palette.text_muted));
            },
        );
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            add_control(ui);
        });
    });
}

/// Borderless-when-clean single-line field that commits on `Enter` or blur when dirty,
/// reverts on `Escape`, and shows subtle inline `✓` / `↩` icons ONLY while edited.
pub(super) fn singleline_commit_field(
    ui: &mut Ui,
    buf: &mut String,
    committed: &str,
    hint: &str,
    palette: &ThemePalette,
) -> Option<String> {
    let is_dirty = buf.trim() != committed.trim();
    let mut committed_val = None;

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        let reserved = if is_dirty { 48.0 } else { 0.0 };
        let field_w = (ui.available_width() - reserved).max(40.0);
        let resp = ui.add_sized(
            egui::vec2(field_w, 22.0),
            TextEdit::singleline(buf).hint_text(hint),
        );
        if is_dirty {
            ui.painter().rect_stroke(
                resp.rect,
                CornerRadius::same(3),
                Stroke::new(1.0, palette.accent.gamma_multiply(0.75)),
                egui::StrokeKind::Inside,
            );
        }

        if resp.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
            *buf = committed.to_string();
            return;
        }
        let enter_pressed =
            (resp.has_focus() || resp.lost_focus()) && ui.input(|i| i.key_pressed(Key::Enter));
        let blur_dirty = resp.lost_focus() && is_dirty;
        if enter_pressed || blur_dirty {
            committed_val = Some(buf.trim().to_string());
        }

        if is_dirty {
            if mini_icon_button(
                ui,
                UiIcon::Check,
                Some(palette.success),
                "Commit (Enter)",
                palette,
            )
            .clicked()
            {
                committed_val = Some(buf.trim().to_string());
            }
            if mini_icon_button(
                ui,
                UiIcon::Reset,
                Some(palette.text_muted),
                "Revert (Esc)",
                palette,
            )
            .clicked()
            {
                *buf = committed.to_string();
                committed_val = None;
            }
        }
    });

    committed_val
}

/// Removable monospace chip pill used for View `expose`, `filter`, and `viewpoint` items.
pub(super) fn removable_chip(
    ui: &mut Ui,
    text: &str,
    remove_tip: &str,
    palette: &ThemePalette,
) -> bool {
    let mut removed = false;
    egui::Frame::NONE
        .fill(palette.panel_bg)
        .stroke(Stroke::new(1.0, palette.border_hairline))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(
                    RichText::new(text)
                        .monospace()
                        .small()
                        .color(palette.text_primary),
                );
                let resp = ui
                    .add(
                        egui::Button::new(
                            RichText::new("×")
                                .small()
                                .strong()
                                .color(palette.text_muted),
                        )
                        .frame(false),
                    )
                    .on_hover_text(remove_tip)
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if resp.clicked() {
                    removed = true;
                }
            });
        });
    removed
}

/// Clickable monospace pill for element breadcrumb / copy / quick triggers.
pub(super) fn subtle_action_pill(
    ui: &mut Ui,
    icon: UiIcon,
    label: &str,
    tooltip: &str,
    palette: &ThemePalette,
) -> bool {
    let mut clicked = false;
    let resp = egui::Frame::NONE
        .fill(palette.panel_bg)
        .stroke(Stroke::new(1.0, palette.border_hairline))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let (irec, _) = ui.allocate_exact_size(egui::vec2(13.0, 13.0), Sense::hover());
                crate::ui::icons::paint_icon(ui.painter(), irec, icon, palette.accent);
                ui.label(RichText::new(label).small().color(palette.text_primary));
            });
        })
        .response
        .interact(Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip);
    if resp.clicked() {
        clicked = true;
    }
    clicked
}
