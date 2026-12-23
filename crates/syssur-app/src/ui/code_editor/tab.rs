use super::autocomplete::{apply_completion, handle_autocomplete_keys, show_autocomplete_popup};
use super::files::{adaptive_file_tabs, duplicate_file_labels, file_tab_width, show_quick_open};
use super::highlight::{build_code_layout_job, find_code_matches, severity_color, CodeMatch};
use super::sticky_scroll::{paint_sticky_scroll_overlay, StickyOverlayParams, StickyScope};
use super::text::{
    char_to_byte_idx, fnv1a64, format_diagnostic_line, line_col_1based, try_auto_indent,
    update_cached_highlights, update_cached_sticky_scopes,
};
use crate::app::EditorSettings;
use crate::i18n::{tr, tr_args, FluentValue, Locale, TextKey};
use crate::ui::inspector::{InspectorAction, InspectorDraft, SelectedTarget};
use egui::{Color32, RichText, ScrollArea, TextEdit, Ui};
use std::collections::BTreeMap;
use syssur_collab::ProjectCollab;
use syssur_lang::completion::complete_at;
use syssur_lang::highlight::{highlight_sysml, HighlightSpan};
use syssur_lang::{stdlib_source, LibrarySymbol};
use syssur_model::{DefinitionGraph, DiagnosticItem, DiagnosticSeverity};

mod diagnostics;
mod surface;

pub struct CodeTabContext<'a> {
    pub selected: &'a SelectedTarget,
    pub graph: &'a DefinitionGraph,
    pub collab: &'a ProjectCollab,
    pub external_libraries: &'a BTreeMap<String, String>,
    pub cached_lib_symbols: &'a BTreeMap<String, Vec<LibrarySymbol>>,
    pub active_file: &'a str,
    pub editor_settings: &'a EditorSettings,
    pub locale: Locale,
}

pub fn show_code_tab(
    ui: &mut Ui,
    draft: &mut InspectorDraft,
    code_ctx: &CodeTabContext<'_>,
) -> Option<InspectorAction> {
    let CodeTabContext {
        selected,
        graph,
        collab,
        external_libraries,
        cached_lib_symbols,
        active_file,
        editor_settings,
        locale,
    } = *code_ctx;
    let mut action = None;

    let library_view = match selected {
        SelectedTarget::LibraryItem {
            rel_path,
            package_name,
            ..
        } => stdlib_source(rel_path)
            .map(|s| (rel_path.clone(), package_name.clone(), s.to_string()))
            .or_else(|| {
                external_libraries
                    .get(rel_path)
                    .map(|s| (rel_path.clone(), package_name.clone(), s.clone()))
            }),
        _ => None,
    };

    let filenames: Vec<String> = collab.files.keys().cloned().collect();
    draft
        .code_editor
        .reconcile_recent_files(&filenames, active_file);
    let file_labels = duplicate_file_labels(&filenames);
    let (visible_files, hidden_files) = adaptive_file_tabs(
        &draft.code_editor.recent_files,
        active_file,
        &file_labels,
        ui.available_width(),
    );

    ui.horizontal(|ui| {
        for fname in &visible_files {
            let is_active = library_view.is_none() && active_file == fname;
            let label = file_labels
                .get(fname)
                .cloned()
                .unwrap_or_else(|| fname.clone());
            let response = ui.add_sized(
                [file_tab_width(&label), 24.0],
                egui::Button::new(label).frame(false).selected(is_active),
            );
            response.clone().on_hover_text(fname);
            if response.clicked() {
                if !draft.code_search.is_empty() {
                    draft.code_search_index = 0;
                    draft.code_search_scroll_pending = true;
                }
                draft.code_editor.ac_open = false;
                draft.code_editor.promote_recent_file(fname);
                action = Some(InspectorAction::SelectFile(fname.clone()));
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if library_view.is_none()
                && ui
                    .small_button("{ }")
                    .on_hover_text(tr(locale, TextKey::Format))
                    .clicked()
            {
                action = Some(InspectorAction::FormatFile {
                    file: active_file.to_string(),
                });
            }
            let quick_open = ui
                .small_button("⌕")
                .on_hover_text(tr(locale, TextKey::EditorQuickOpen));
            if quick_open.clicked() {
                draft.code_editor.quick_open = true;
                draft.code_editor.quick_open_query.clear();
                draft.code_editor.quick_open_selected = 0;
                draft.code_editor.quick_open_focus_requests = 2;
            }
            if !hidden_files.is_empty() {
                ui.menu_button(
                    tr_args(
                        locale,
                        "editor-more-files",
                        &[("count", FluentValue::from(hidden_files.len()))],
                    ),
                    |ui| {
                        ui.set_min_width(240.0);
                        for fname in &hidden_files {
                            let label = file_labels
                                .get(fname)
                                .cloned()
                                .unwrap_or_else(|| fname.clone());
                            let response = ui.selectable_label(active_file == fname, label);
                            response.clone().on_hover_text(fname);
                            if response.clicked() {
                                draft.code_editor.promote_recent_file(fname);
                                action = Some(InspectorAction::SelectFile(fname.clone()));
                                ui.close();
                            }
                        }
                    },
                );
            }
        });
    });

    if let Some(file) = show_quick_open(ui, draft, &filenames, locale) {
        action = Some(InspectorAction::SelectFile(file));
    }

    ui.horizontal(|ui| {
        if library_view.is_none() {
            for peer in collab.presences.values() {
                if peer.active_file.as_deref() == Some(active_file) {
                    let [pr, pg, pb] = if peer.color_rgb == [0, 0, 0] {
                        syssur_collab::color_for_user_id(&peer.user_id)
                    } else {
                        peer.color_rgb
                    };
                    let col = Color32::from_rgb(pr, pg, pb);
                    egui::Frame::NONE
                        .fill(Color32::from_rgba_unmultiplied(pr, pg, pb, 36))
                        .stroke(egui::Stroke::new(1.0, col))
                        .corner_radius(8.0)
                        .inner_margin(egui::Margin::symmetric(6, 1))
                        .show(ui, |ui| {
                            let peer_tip = tr_args(
                                locale,
                                "editor-peer-editing",
                                &[
                                    ("file", FluentValue::from(active_file)),
                                    (
                                        "selected",
                                        FluentValue::from(
                                            peer.selected_instance.as_deref().unwrap_or("-"),
                                        ),
                                    ),
                                ],
                            );
                            ui.label(
                                RichText::new(format!("● {}", peer.display_name))
                                    .small()
                                    .color(col),
                            )
                            .on_hover_text(peer_tip);
                        });
                }
            }
        }
    });
    if let Some((ref lib_path, ref lib_pkg, _)) = library_view {
        let banner = tr_args(
            locale,
            "editor-readonly-library",
            &[
                ("pkg", FluentValue::from(lib_pkg.as_str())),
                ("path", FluentValue::from(lib_path.as_str())),
            ],
        );
        ui.label(
            RichText::new(banner)
                .small()
                .color(Color32::from_rgb(130, 210, 195)),
        );
    }
    ui.separator();

    if ui.input_mut(|i| {
        i.consume_shortcut(&egui::KeyboardShortcut::new(
            egui::Modifiers::COMMAND,
            egui::Key::F,
        ))
    }) {
        draft.code_search_focus_req = true;
    }
    let f3_prev = ui.input_mut(|i| {
        i.consume_shortcut(&egui::KeyboardShortcut::new(
            egui::Modifiers::SHIFT,
            egui::Key::F3,
        ))
    });
    let f3_next = !f3_prev
        && ui.input_mut(|i| {
            i.consume_shortcut(&egui::KeyboardShortcut::new(
                egui::Modifiers::NONE,
                egui::Key::F3,
            ))
        });

    let is_read_only = library_view.is_some();
    let display_file = library_view
        .as_ref()
        .map(|(p, _, _)| p.clone())
        .unwrap_or_else(|| active_file.to_string());
    let file_text = library_view
        .map(|(_, _, src)| src)
        .or_else(|| collab.files.get(active_file).map(|d| d.text()));
    let mut matches: Vec<CodeMatch> = file_text
        .as_deref()
        .map(|src| find_code_matches(src, &draft.code_search, draft.code_search_case_sensitive))
        .unwrap_or_default();
    if !matches.is_empty() {
        if f3_prev {
            draft.code_search_index = (draft.code_search_index + matches.len() - 1) % matches.len();
            draft.code_search_scroll_pending = true;
        } else if f3_next {
            draft.code_search_index = (draft.code_search_index + 1) % matches.len();
            draft.code_search_scroll_pending = true;
        }
    }

    ui.horizontal_wrapped(|ui| {
        let search_id = ui.make_persistent_id("code_search_input");
        let search_resp = ui.add(
            TextEdit::singleline(&mut draft.code_search)
                .id(search_id)
                .hint_text(tr(locale, TextKey::EditorSearchHint))
                .desired_width(175.0),
        );
        if draft.code_search_focus_req {
            search_resp.request_focus();
            draft.code_search_focus_req = false;
        }
        if search_resp.changed() {
            matches = file_text
                .as_deref()
                .map(|src| {
                    find_code_matches(src, &draft.code_search, draft.code_search_case_sensitive)
                })
                .unwrap_or_default();
            draft.code_search_index = 0;
            draft.code_search_scroll_pending = !draft.code_search.is_empty();
        }
        if search_resp.has_focus() {
            let (enter, shift, esc) = ui.input(|i| {
                (
                    i.key_pressed(egui::Key::Enter),
                    i.modifiers.shift,
                    i.key_pressed(egui::Key::Escape),
                )
            });
            if esc {
                draft.code_search.clear();
                draft.code_search_index = 0;
                draft.code_search_scroll_pending = false;
                matches.clear();
            } else if enter && !matches.is_empty() {
                if shift {
                    draft.code_search_index =
                        (draft.code_search_index + matches.len() - 1) % matches.len();
                } else {
                    draft.code_search_index = (draft.code_search_index + 1) % matches.len();
                }
                draft.code_search_scroll_pending = true;
                search_resp.request_focus();
            }
        }

        if ui
            .selectable_label(draft.code_search_case_sensitive, "Aa")
            .on_hover_text(tr(locale, TextKey::EditorMatchCase))
            .clicked()
        {
            draft.code_search_case_sensitive = !draft.code_search_case_sensitive;
            matches = file_text
                .as_deref()
                .map(|src| {
                    find_code_matches(src, &draft.code_search, draft.code_search_case_sensitive)
                })
                .unwrap_or_default();
            draft.code_search_index = 0;
            draft.code_search_scroll_pending = !draft.code_search.is_empty();
        }

        let has_matches = !matches.is_empty();
        if ui
            .add_enabled(has_matches, egui::Button::new("▲").small())
            .on_hover_text(tr(locale, TextKey::EditorPrevMatch))
            .clicked()
        {
            draft.code_search_index = (draft.code_search_index + matches.len() - 1) % matches.len();
            draft.code_search_scroll_pending = true;
        }
        if ui
            .add_enabled(has_matches, egui::Button::new("▼").small())
            .on_hover_text(tr(locale, TextKey::EditorNextMatch))
            .clicked()
        {
            draft.code_search_index = (draft.code_search_index + 1) % matches.len();
            draft.code_search_scroll_pending = true;
        }
        if !draft.code_search.is_empty() {
            if has_matches {
                let cur = draft.code_search_index % matches.len();
                ui.label(
                    RichText::new(format!(
                        "{}/{} (L{})",
                        cur + 1,
                        matches.len(),
                        matches[cur].line
                    ))
                    .color(Color32::from_rgb(130, 205, 245))
                    .small(),
                );
            } else {
                ui.label(
                    RichText::new("0/0")
                        .color(Color32::from_rgb(245, 115, 115))
                        .small(),
                );
            }
            if ui
                .small_button("✕")
                .on_hover_text(tr(locale, TextKey::EditorClearSearch))
                .clicked()
            {
                draft.code_search.clear();
                draft.code_search_index = 0;
                draft.code_search_scroll_pending = false;
                matches.clear();
            }
        }
    });
    ui.separator();

    if draft.diag_panel_height <= 0.0 {
        draft.diag_panel_height = 220.0;
    }

    let has_diags = !graph.diagnostics.is_empty();
    let total_h = ui.available_height();
    let splitter_h = 8.0;
    let min_editor_h = 100.0;
    let min_diag_h = 80.0;
    let max_diag_h = (total_h - min_editor_h - splitter_h).max(min_diag_h);
    let diag_h = draft.diag_panel_height.clamp(min_diag_h, max_diag_h);
    let editor_h = if has_diags {
        (total_h - diag_h - splitter_h).max(min_editor_h)
    } else {
        total_h.max(160.0)
    };

    if let Some(text) = file_text {
        surface::show(
            ui,
            surface::EditorSurfaceContext {
                draft,
                graph,
                cached_lib_symbols,
                active_file,
                display_file: &display_file,
                editor_settings,
                is_read_only,
                text,
                matches: &matches,
                editor_h,
                action: &mut action,
            },
        );
    }

    if has_diags {
        diagnostics::show(
            ui,
            diagnostics::DiagnosticsContext {
                draft,
                graph,
                collab,
                locale,
                splitter_h,
                diag_h,
                min_diag_h,
                max_diag_h,
                action: &mut action,
            },
        );
    }
    action
}
