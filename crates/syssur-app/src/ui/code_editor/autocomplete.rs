//! Context-aware SysML v2 autocomplete popup and keyboard controller.

use super::CodeEditorState;
use crate::app::EditorSettings;
use egui::{Color32, Key, Modifiers, Pos2, RichText, ScrollArea, Ui};
use syssur_lang::completion::CompletionKind;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AutocompleteKeyEvents {
    pub trigger_manual: bool,
    pub accept_selected: bool,
    pub consumed_enter: bool,
}

fn kind_badge_color(kind: CompletionKind, dark_mode: bool) -> Color32 {
    if dark_mode {
        match kind {
            CompletionKind::Keyword => Color32::from_rgb(198, 134, 240),
            CompletionKind::Snippet => Color32::from_rgb(230, 175, 100),
            CompletionKind::Package => Color32::from_rgb(232, 198, 120),
            CompletionKind::Definition => Color32::from_rgb(104, 211, 200),
            CompletionKind::Usage => Color32::from_rgb(135, 190, 245),
            CompletionKind::Port => Color32::from_rgb(145, 220, 155),
            CompletionKind::Attribute => Color32::from_rgb(180, 205, 235),
            CompletionKind::Metadata => Color32::from_rgb(240, 145, 195),
            CompletionKind::Stdlib => Color32::from_rgb(140, 175, 240),
            CompletionKind::Library => Color32::from_rgb(165, 215, 190),
        }
    } else {
        match kind {
            CompletionKind::Keyword => Color32::from_rgb(135, 35, 165),
            CompletionKind::Snippet => Color32::from_rgb(175, 95, 15),
            CompletionKind::Package => Color32::from_rgb(150, 95, 10),
            CompletionKind::Definition => Color32::from_rgb(15, 125, 125),
            CompletionKind::Usage => Color32::from_rgb(35, 95, 180),
            CompletionKind::Port => Color32::from_rgb(35, 135, 65),
            CompletionKind::Attribute => Color32::from_rgb(65, 90, 135),
            CompletionKind::Metadata => Color32::from_rgb(175, 45, 120),
            CompletionKind::Stdlib => Color32::from_rgb(35, 80, 175),
            CompletionKind::Library => Color32::from_rgb(25, 125, 95),
        }
    }
}

/// Intercepts navigation/accept keys **before** `TextEdit::show` consumes them.
pub fn handle_autocomplete_keys(
    ctx: &egui::Context,
    state: &mut CodeEditorState,
    editor_has_focus: bool,
    settings: &EditorSettings,
) -> AutocompleteKeyEvents {
    let mut ev = AutocompleteKeyEvents::default();
    if !settings.autocomplete_enabled || !editor_has_focus {
        return ev;
    }

    ctx.input_mut(|i| {
        if i.consume_key(Modifiers::CTRL, Key::Space) {
            ev.trigger_manual = true;
            state.ac_dismissed_cursor = None;
        }
        if state.ac_open && !state.ac_items.is_empty() {
            if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
                state.ac_selected = (state.ac_selected + 1) % state.ac_items.len();
            } else if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                state.ac_selected = if state.ac_selected == 0 {
                    state.ac_items.len() - 1
                } else {
                    state.ac_selected - 1
                };
            } else if i.consume_key(Modifiers::NONE, Key::Escape) {
                state.ac_open = false;
                state.ac_dismissed_cursor = state.ac_last_cursor_byte;
            } else if i.consume_key(Modifiers::NONE, Key::Tab) {
                ev.accept_selected = true;
            } else if i.consume_key(Modifiers::NONE, Key::Enter) {
                ev.accept_selected = true;
                ev.consumed_enter = true;
            }
        }
    });

    ev
}

/// Applies `state.ac_items[idx]` to `text`, returning the new UTF-8 char cursor offset.
pub fn apply_completion(
    text: &mut String,
    state: &mut CodeEditorState,
    idx: usize,
) -> Option<usize> {
    let item = state.ac_items.get(idx)?.clone();
    let start = state.ac_replace_start.min(text.len());
    let end = state.ac_replace_end.min(text.len());
    if start > end || !text.is_char_boundary(start) || !text.is_char_boundary(end) {
        state.ac_open = false;
        return None;
    }

    text.replace_range(start..end, &item.insert_text);
    let new_byte = start + item.insert_text.len();
    let new_char = text[..new_byte].chars().count();

    state.ac_open = false;
    state.ac_items.clear();
    state.ac_selected = 0;
    state.ac_dismissed_cursor = Some(new_byte);
    state.ac_last_cursor_byte = Some(new_byte);

    Some(new_char)
}

/// Renders the floating autocomplete popup anchored beneath the text caret.
/// Returns `Some(index)` if the user clicked a completion item.
pub fn show_autocomplete_popup(
    ui: &Ui,
    anchor_pos: Pos2,
    state: &mut CodeEditorState,
) -> Option<usize> {
    if !state.ac_open || state.ac_items.is_empty() {
        return None;
    }

    let dark_mode = ui.visuals().dark_mode;
    let bg = if dark_mode {
        Color32::from_rgb(26, 30, 38)
    } else {
        Color32::from_rgb(248, 250, 252)
    };
    let border = if dark_mode {
        Color32::from_rgb(72, 82, 102)
    } else {
        Color32::from_rgb(185, 195, 210)
    };
    let sel_bg = if dark_mode {
        Color32::from_rgb(48, 72, 110)
    } else {
        Color32::from_rgb(212, 228, 248)
    };

    let mut clicked_idx = None;
    let clamped_idx = state.ac_selected.min(state.ac_items.len() - 1);
    state.ac_selected = clamped_idx;

    egui::Area::new(ui.make_persistent_id("sysml_autocomplete_popup"))
        .order(egui::Order::Foreground)
        .fixed_pos(anchor_pos)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style())
                .fill(bg)
                .stroke(egui::Stroke::new(1.0, border))
                .inner_margin(egui::Margin::same(4))
                .show(ui, |ui| {
                    ui.set_min_width(250.0);
                    ui.set_max_width(430.0);
                    ScrollArea::vertical()
                        .id_salt("sysml_autocomplete_scroll")
                        .max_height(210.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for (idx, item) in state.ac_items.iter().enumerate() {
                                let is_sel = idx == clamped_idx;
                                let row_resp = egui::Frame::new()
                                    .fill(if is_sel { sel_bg } else { Color32::TRANSPARENT })
                                    .corner_radius(3.0)
                                    .inner_margin(egui::Margin::symmetric(6, 3))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(item.kind.badge())
                                                    .color(kind_badge_color(item.kind, dark_mode))
                                                    .monospace()
                                                    .small()
                                                    .strong(),
                                            );
                                            ui.label(
                                                RichText::new(&item.label)
                                                    .monospace()
                                                    .strong()
                                                    .small(),
                                            );
                                            if let Some(ref detail) = item.detail {
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
                                                        ui.label(
                                                            RichText::new(detail)
                                                                .weak()
                                                                .small(),
                                                        );
                                                    },
                                                );
                                            }
                                        });
                                    })
                                    .response;

                                if is_sel {
                                    row_resp.scroll_to_me(Some(egui::Align::Center));
                                }
                                let click = ui.interact(
                                    row_resp.rect,
                                    ui.scope_id().with(("ac_row", idx)),
                                    egui::Sense::click(),
                                );
                                if click.hovered() {
                                    state.ac_selected = idx;
                                }
                                if click.clicked() {
                                    clicked_idx = Some(idx);
                                }
                            }
                        });
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Tab/Enter: accept · ↑↓: navigate · Esc: close")
                                .weak()
                                .small(),
                        );
                    });
                });
        });

    clicked_idx
}
