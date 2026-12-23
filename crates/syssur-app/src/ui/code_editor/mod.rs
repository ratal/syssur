//! Modular SysML v2 code editor with AST syntax coloring, synchronized line-number
//! gutter, inline `sysmlv2-lint` diagnostics with hover tooltips & Quick Fixes,
//! auto-indent, and context-aware autocomplete.

pub mod autocomplete;
pub mod highlight;
pub mod sticky_scroll;

use self::autocomplete::{apply_completion, handle_autocomplete_keys, show_autocomplete_popup};
use self::highlight::{build_code_layout_job, find_code_matches, severity_color, CodeMatch};
use self::sticky_scroll::{
    compute_sticky_scopes, paint_sticky_scroll_overlay, StickyOverlayParams, StickyScope,
};
use crate::app::EditorSettings;
use crate::i18n::{tr, tr_args, FluentValue, Locale, TextKey};
use crate::ui::inspector::{InspectorAction, InspectorDraft, SelectedTarget};
use egui::{Color32, RichText, ScrollArea, TextEdit, Ui};
use std::collections::BTreeMap;
use syssur_collab::ProjectCollab;
use syssur_lang::completion::{complete_at, CompletionItem};
use syssur_lang::highlight::{highlight_sysml, HighlightSpan};
use syssur_lang::{stdlib_source, LibrarySymbol};
use syssur_model::{DefinitionGraph, DiagnosticItem, DiagnosticSeverity};

#[derive(Clone, Debug, Default)]
pub struct CodeEditorState {
    pub cached_file: String,
    pub cached_hash: u64,
    pub cached_spans: Vec<HighlightSpan>,
    pub cached_sticky_file: String,
    pub cached_sticky_hash: u64,
    pub cached_sticky_scopes: Vec<StickyScope>,
    pub pending_jump: Option<(String, usize, usize)>,
    pub ac_open: bool,
    pub ac_selected: usize,
    pub ac_items: Vec<CompletionItem>,
    pub ac_replace_start: usize,
    pub ac_replace_end: usize,
    pub ac_dismissed_cursor: Option<usize>,
    pub ac_last_cursor_byte: Option<usize>,
    pub last_seen_len: usize,
}

fn fnv1a64(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn char_to_byte_idx(s: &str, char_idx: usize) -> usize {
    if char_idx == 0 {
        return 0;
    }
    s.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}

fn byte_to_char_idx(s: &str, byte_idx: usize) -> usize {
    let mut clamped = byte_idx.min(s.len());
    while clamped > 0 && !s.is_char_boundary(clamped) {
        clamped -= 1;
    }
    s[..clamped].chars().count()
}

fn clamp_char_boundary(s: &str, idx: usize) -> usize {
    let mut b = idx.min(s.len());
    while b > 0 && !s.is_char_boundary(b) {
        b -= 1;
    }
    b
}

/// Converts a `[byte_start..byte_end]` jump span to a header-line selection `(char_start, char_end)`
/// when the span covers a multi-line declaration block, keeping single-line spans intact.
pub fn clamp_jump_selection_to_header_line(
    src: &str,
    byte_start: usize,
    byte_end: usize,
) -> (usize, usize) {
    let s = clamp_char_boundary(src, byte_start);
    let raw_e = clamp_char_boundary(src, byte_end.max(s));
    let e = match src[s..raw_e].find('\n') {
        Some(nl_off) => {
            let trimmed = src[s..s + nl_off].trim_end();
            s + trimmed.len()
        }
        None => raw_e,
    };
    (byte_to_char_idx(src, s), byte_to_char_idx(src, e))
}

fn line_col_1based(s: &str, byte_idx: usize) -> (usize, usize) {
    let clamped = byte_idx.min(s.len());
    let mut b = clamped;
    while b > 0 && !s.is_char_boundary(b) {
        b -= 1;
    }
    let prefix = &s[..b];
    let line = prefix.bytes().filter(|&x| x == b'\n').count() + 1;
    let col = prefix
        .rsplit('\n')
        .next()
        .map(|l| l.chars().count() + 1)
        .unwrap_or(1);
    (line, col)
}

fn update_cached_highlights<'a>(
    state: &'a mut CodeEditorState,
    file: &str,
    src: &str,
    enabled: bool,
) -> Option<&'a [HighlightSpan]> {
    if !enabled {
        return None;
    }
    let hash = fnv1a64(src);
    if state.cached_file != file || state.cached_hash != hash {
        state.cached_file = file.to_string();
        state.cached_hash = hash;
        state.cached_spans = highlight_sysml(src);
    }
    Some(&state.cached_spans)
}

fn update_cached_sticky_scopes<'a>(
    state: &'a mut CodeEditorState,
    file: &str,
    src: &str,
    enabled: bool,
) -> &'a [StickyScope] {
    if !enabled {
        return &[];
    }
    let hash = fnv1a64(src);
    if state.cached_sticky_file != file || state.cached_sticky_hash != hash {
        state.cached_sticky_file = file.to_string();
        state.cached_sticky_hash = hash;
        state.cached_sticky_scopes = compute_sticky_scopes(src);
    }
    &state.cached_sticky_scopes
}

fn try_auto_indent(text: &mut String, prev_len: usize, cursor_char: usize) -> Option<usize> {
    if text.len() != prev_len + 1 || cursor_char == 0 {
        return None;
    }
    let cursor_byte = char_to_byte_idx(text, cursor_char);
    if cursor_byte == 0 || text.as_bytes().get(cursor_byte - 1) != Some(&b'\n') {
        return None;
    }
    let before_nl = &text[..cursor_byte - 1];
    let prev_line = before_nl.rsplit('\n').next().unwrap_or("");
    let base_indent: String = prev_line
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    let extra = if prev_line.trim_end().ends_with('{') {
        "    "
    } else {
        ""
    };
    let indent = format!("{base_indent}{extra}");
    if indent.is_empty() {
        return None;
    }
    let added_chars = indent.chars().count();
    text.insert_str(cursor_byte, &indent);
    Some(cursor_char + added_chars)
}

fn format_diagnostic_line(
    diag: &DiagnosticItem,
    collab: &ProjectCollab,
) -> (String, String, String) {
    let tag = match diag.severity {
        DiagnosticSeverity::Error => "ERR",
        DiagnosticSeverity::Warning => "WARN",
        DiagnosticSeverity::Info => "INFO",
        DiagnosticSeverity::Hint => "HINT",
    };
    let loc = collab
        .files
        .get(&diag.span.file)
        .map(|doc| {
            let t = doc.text();
            let (l, c) = line_col_1based(&t, diag.span.start);
            format!("{}:{l}:{c}", diag.span.file)
        })
        .unwrap_or_else(|| diag.span.file.clone());
    let rule_tag = diag
        .rule
        .as_deref()
        .map(|r| format!(" [{r}]"))
        .unwrap_or_default();
    let tag_and_loc = format!("[{tag}]{rule_tag} [{loc}]");
    let full_line = format!("{tag_and_loc} {}", diag.message);
    (tag_and_loc, full_line, loc)
}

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

    ui.horizontal_wrapped(|ui| {
        let filenames: Vec<String> = collab.files.keys().cloned().collect();
        for fname in filenames {
            let is_active = library_view.is_none() && active_file == fname;
            if ui.selectable_label(is_active, &fname).clicked() {
                if !draft.code_search.is_empty() {
                    draft.code_search_index = 0;
                    draft.code_search_scroll_pending = true;
                }
                draft.code_editor.ac_open = false;
                action = Some(InspectorAction::SelectFile(fname));
            }
        }
        if library_view.is_none() && ui.button(tr(locale, TextKey::Format)).clicked() {
            action = Some(InspectorAction::FormatFile {
                file: active_file.to_string(),
            });
        }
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

    if let Some(mut text) = file_text {
        let dark_mode = ui.visuals().dark_mode;
        let mono_font = ui
            .style()
            .text_styles
            .get(&egui::TextStyle::Monospace)
            .cloned()
            .unwrap_or_else(|| egui::FontId::monospace(13.0));
        let default_fg = ui.visuals().text_color();

        let editor_id = ui.make_persistent_id("sysml_code_editor_text");
        let had_focus = ui.memory(|m| m.has_focus(editor_id));
        let key_ev = if !is_read_only {
            handle_autocomplete_keys(ui.ctx(), &mut draft.code_editor, had_focus, editor_settings)
        } else {
            Default::default()
        };

        let mut changed = false;
        let mut new_cursor_char: Option<usize> = None;

        // If user pressed Tab/Enter while autocomplete is open, apply completion before TextEdit renders.
        if !is_read_only && key_ev.accept_selected {
            let sel = draft.code_editor.ac_selected;
            if let Some(c) = apply_completion(&mut text, &mut draft.code_editor, sel) {
                changed = true;
                new_cursor_char = Some(c);
            }
        }

        let prev_len = if draft.code_editor.cached_file == display_file {
            draft.code_editor.last_seen_len
        } else {
            text.len()
        };

        let file_diags: Vec<&DiagnosticItem> = if is_read_only {
            Vec::new()
        } else {
            graph
                .diagnostics
                .iter()
                .filter(|d| d.span.file == display_file)
                .collect()
        };

        // Precompute cached AST syntax spans cleanly outside the TextEdit closure.
        let syntax_text_len = text.len();
        let syntax_text_hash = fnv1a64(&text);
        let syntax_spans_owned: Option<Vec<HighlightSpan>> = update_cached_highlights(
            &mut draft.code_editor,
            &display_file,
            &text,
            editor_settings.syntax_highlighting,
        )
        .map(|s| s.to_vec());
        let sticky_scopes_owned: Vec<StickyScope> = if editor_settings.sticky_scroll {
            update_cached_sticky_scopes(&mut draft.code_editor, &display_file, &text, true).to_vec()
        } else {
            Vec::new()
        };

        let active_idx = if matches.is_empty() {
            0
        } else {
            draft.code_search_index % matches.len()
        };

        // Per-line highest severity for the line-number gutter.
        let line_count = text.bytes().filter(|&b| b == b'\n').count() + 1;
        let mut line_sevs: BTreeMap<usize, DiagnosticSeverity> = BTreeMap::new();
        for d in &file_diags {
            let (line, _) = line_col_1based(&text, d.span.start);
            line_sevs
                .entry(line)
                .and_modify(|cur| {
                    if d.severity < *cur {
                        *cur = d.severity;
                    }
                })
                .or_insert(d.severity);
        }

        let row_h = ui.fonts_mut(|f| f.row_height(&mono_font));
        let gutter_digits = line_count.to_string().len().max(2);
        let gutter_w = if editor_settings.show_line_numbers {
            (gutter_digits as f32 * (mono_font.size * 0.62) + 22.0).max(38.0)
        } else {
            0.0
        };

        let mut caret_anchor: Option<egui::Pos2> = None;
        let mut editor_output_cursor_byte: Option<usize> = None;
        let mut editor_text_changed = false;
        let mut code_origin_x: Option<f32> = None;
        let mut code_origin_y: Option<f32> = None;

        let scroll_out = ScrollArea::both()
            .id_salt("code_editor_scroll")
            .auto_shrink([false, false])
            .max_height(editor_h)
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    if editor_settings.show_line_numbers {
                        let gutter_h = (line_count as f32 * row_h + 12.0).max(editor_h.max(160.0));
                        let (gutter_rect, _) = ui.allocate_exact_size(
                            egui::vec2(gutter_w, gutter_h),
                            egui::Sense::hover(),
                        );
                        let gutter_bg = if dark_mode {
                            Color32::from_rgb(24, 27, 34)
                        } else {
                            Color32::from_rgb(238, 241, 246)
                        };
                        let num_color = if dark_mode {
                            Color32::from_rgb(108, 118, 136)
                        } else {
                            Color32::from_rgb(120, 130, 145)
                        };
                        ui.painter().rect_filled(gutter_rect, 0.0, gutter_bg);
                        let right_border_x = gutter_rect.right() - 1.0;
                        ui.painter().line_segment(
                            [
                                egui::pos2(right_border_x, gutter_rect.top()),
                                egui::pos2(right_border_x, gutter_rect.bottom()),
                            ],
                            egui::Stroke::new(
                                1.0,
                                if dark_mode {
                                    Color32::from_rgb(45, 50, 62)
                                } else {
                                    Color32::from_rgb(208, 214, 224)
                                },
                            ),
                        );

                        // Top margin of TextEdit is ~4px by default in egui; match it cleanly.
                        let top_pad = ui.style().spacing.button_padding.y;
                        let painter = ui.painter().with_clip_rect(gutter_rect);
                        for line_no in 1..=line_count {
                            let y = gutter_rect.top() + top_pad + (line_no - 1) as f32 * row_h;
                            if y > ui.clip_rect().bottom() + row_h
                                || y + row_h < ui.clip_rect().top()
                            {
                                continue;
                            }
                            if let Some(&sev) = line_sevs.get(&line_no) {
                                let dot_center =
                                    egui::pos2(gutter_rect.left() + 7.0, y + row_h * 0.5);
                                painter.circle_filled(
                                    dot_center,
                                    3.2,
                                    severity_color(sev, dark_mode),
                                );
                            }
                            painter.text(
                                egui::pos2(gutter_rect.right() - 6.0, y),
                                egui::Align2::RIGHT_TOP,
                                format!("{line_no}"),
                                mono_font.clone(),
                                num_color,
                            );
                        }
                    }

                    let use_nowrap = editor_settings.show_line_numbers;
                    let editor_avail_w = ui.available_width().max(240.0);
                    let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, wrap_width: f32| {
                        let s = buf.as_str();
                        let spans = if s.len() == syntax_text_len && fnv1a64(s) == syntax_text_hash
                        {
                            syntax_spans_owned.as_deref()
                        } else {
                            None
                        };
                        let owned_fallback =
                            if spans.is_none() && editor_settings.syntax_highlighting {
                                Some(highlight_sysml(s))
                            } else {
                                None
                            };
                        let effective_spans = spans.or(owned_fallback.as_deref());
                        let eff_wrap = if use_nowrap {
                            f32::INFINITY
                        } else {
                            wrap_width
                        };
                        let job = build_code_layout_job(
                            s,
                            effective_spans,
                            &file_diags,
                            &matches,
                            active_idx,
                            &self::highlight::CodeLayoutStyle {
                                mono_font: &mono_font,
                                default_fg,
                                dark_mode,
                                wrap_width: eff_wrap,
                            },
                        );
                        ui.fonts_mut(|f| f.layout_job(job))
                    };

                    let mut edit_widget = TextEdit::multiline(&mut text)
                        .id(editor_id)
                        .code_editor()
                        .desired_width(editor_avail_w)
                        .min_size(egui::vec2(editor_avail_w, editor_h.max(160.0)))
                        .layouter(&mut layouter);
                    if is_read_only {
                        edit_widget = edit_widget.interactive(false);
                    }
                    let mut output = edit_widget.show(ui);
                    code_origin_x = Some(output.galley_pos.x);
                    code_origin_y = Some(output.galley_pos.y);

                    if output.response.changed() {
                        changed = true;
                        editor_text_changed = true;
                        if editor_settings.auto_indent && !is_read_only && !key_ev.consumed_enter {
                            if let Some(cur_range) = output.state.cursor.char_range() {
                                if let Some(indented_char) = try_auto_indent(
                                    &mut text,
                                    prev_len,
                                    cur_range.primary.index.into(),
                                ) {
                                    new_cursor_char = Some(indented_char);
                                }
                            }
                        }
                    }

                    if let Some(c_idx) = new_cursor_char {
                        output
                            .state
                            .cursor
                            .set_char_range(Some(egui::text::CCursorRange::one(
                                egui::text::CCursor::new(c_idx),
                            )));
                        output.state.clone().store(ui.ctx(), output.response.id);
                    }

                    // Pending jump from search bar, Details "Open in .sysml Code", or clicking a diagnostic row.
                    if let Some((ref jfile, jstart, jend)) = draft.code_editor.pending_jump.clone()
                    {
                        if jfile == &display_file {
                            let (cstart, cend) =
                                clamp_jump_selection_to_header_line(&text, jstart, jend);
                            let cursor_rect = output
                                .galley
                                .pos_from_cursor(egui::text::CCursor::new(cstart))
                                .translate(output.galley_pos.to_vec2());
                            ui.scroll_to_rect(cursor_rect.expand(32.0), Some(egui::Align::Center));
                            output.state.cursor.set_char_range(Some(
                                egui::text::CCursorRange::two(
                                    egui::text::CCursor::new(cstart),
                                    egui::text::CCursor::new(cend),
                                ),
                            ));
                            output.state.clone().store(ui.ctx(), output.response.id);
                            output.response.request_focus();
                            ui.ctx().request_repaint();
                            draft.code_editor.pending_jump = None;
                        }
                    } else if draft.code_search_scroll_pending {
                        if let Some(m) = matches.get(active_idx) {
                            let cursor_rect = output
                                .galley
                                .pos_from_cursor(egui::text::CCursor::new(m.char_start))
                                .translate(output.galley_pos.to_vec2());
                            ui.scroll_to_rect(cursor_rect.expand(24.0), Some(egui::Align::Center));
                            output.state.cursor.set_char_range(Some(
                                egui::text::CCursorRange::two(
                                    egui::text::CCursor::new(m.char_start),
                                    egui::text::CCursor::new(m.char_end),
                                ),
                            ));
                            output.state.clone().store(ui.ctx(), output.response.id);
                        }
                        draft.code_search_scroll_pending = false;
                    }

                    // Inline diagnostic hover tooltip over underlined spans.
                    if !file_diags.is_empty() && output.response.hovered() {
                        if let Some(pointer) = ui.ctx().pointer_hover_pos() {
                            let local = pointer - output.galley_pos;
                            let ccursor = output.galley.cursor_from_pos(local);
                            let hover_byte = char_to_byte_idx(&text, ccursor.index.into());
                            let hovered_diags: Vec<&&DiagnosticItem> = file_diags
                                .iter()
                                .filter(|d| {
                                    let s = d.span.start.min(text.len());
                                    let e = d.span.end.max(s + 1).min(text.len());
                                    hover_byte >= s && hover_byte <= e
                                })
                                .collect();
                            if !hovered_diags.is_empty() {
                                <egui::Response as Clone>::clone(&output.response)
                                    .on_hover_ui_at_pointer(|ui| {
                                        for d in hovered_diags {
                                            let rule_str = d
                                                .rule
                                                .as_deref()
                                                .map(|r| format!(" · {r}"))
                                                .unwrap_or_default();
                                            let sev_tag = match d.severity {
                                                DiagnosticSeverity::Error => "ERR",
                                                DiagnosticSeverity::Warning => "WARN",
                                                DiagnosticSeverity::Info => "INFO",
                                                DiagnosticSeverity::Hint => "HINT",
                                            };
                                            ui.label(
                                                RichText::new(format!(
                                                    "[{sev_tag}{rule_str}] {}",
                                                    d.message
                                                ))
                                                .color(severity_color(d.severity, dark_mode))
                                                .small(),
                                            );
                                        }
                                    });
                            }
                        }
                    }

                    if !is_read_only && (output.response.has_focus() || had_focus) {
                        if let Some(cur) = output.state.cursor.char_range() {
                            let cbyte = char_to_byte_idx(&text, cur.primary.index.into());
                            editor_output_cursor_byte = Some(cbyte);
                            let crect = output
                                .galley
                                .pos_from_cursor(cur.primary)
                                .translate(output.galley_pos.to_vec2());
                            caret_anchor = Some(egui::pos2(crect.left(), crect.bottom() + 4.0));
                        }
                    }
                });
            });

        if editor_settings.sticky_scroll {
            if let (Some(origin_x), Some(origin_y)) = (code_origin_x, code_origin_y) {
                let clicked_scope = paint_sticky_scroll_overlay(
                    ui,
                    &StickyOverlayParams {
                        display_file: &display_file,
                        text: &text,
                        scopes: &sticky_scopes_owned,
                        syntax_spans: syntax_spans_owned.as_deref(),
                        line_sevs: &line_sevs,
                        viewport: scroll_out.inner_rect,
                        code_origin_x: origin_x,
                        code_origin_y: origin_y,
                        row_h,
                        gutter_w,
                        show_line_numbers: editor_settings.show_line_numbers,
                        mono_font: &mono_font,
                        default_fg,
                        dark_mode,
                    },
                );
                if let Some(scope) = clicked_scope {
                    draft.code_editor.pending_jump = Some((
                        display_file.clone(),
                        scope.header_byte_start,
                        scope.header_byte_end,
                    ));
                    ui.ctx().request_repaint();
                }
            }
        }

        draft.code_editor.last_seen_len = text.len();

        // Refresh autocomplete candidates when text changed, Ctrl+Space was pressed, or popup is already open.
        if !is_read_only && editor_settings.autocomplete_enabled {
            if let Some(cbyte) = editor_output_cursor_byte {
                draft.code_editor.ac_last_cursor_byte = Some(cbyte);
                let should_query = key_ev.trigger_manual
                    || (editor_text_changed && editor_settings.autocomplete_auto_trigger)
                    || (draft.code_editor.ac_open
                        && cbyte != draft.code_editor.ac_dismissed_cursor.unwrap_or(usize::MAX));
                if should_query {
                    let res = complete_at(
                        &text,
                        cbyte,
                        graph,
                        cached_lib_symbols,
                        editor_settings.autocomplete_include_stdlib,
                    );
                    if res.items.is_empty() {
                        draft.code_editor.ac_open = false;
                        draft.code_editor.ac_items.clear();
                    } else if key_ev.trigger_manual || res.trigger_auto || draft.code_editor.ac_open
                    {
                        draft.code_editor.ac_open = true;
                        draft.code_editor.ac_items = res.items;
                        draft.code_editor.ac_replace_start = res.replace_start;
                        draft.code_editor.ac_replace_end = res.replace_end;
                        draft.code_editor.ac_selected = draft
                            .code_editor
                            .ac_selected
                            .min(draft.code_editor.ac_items.len().saturating_sub(1));
                    }
                }
            } else if !had_focus {
                draft.code_editor.ac_open = false;
            }
        } else {
            draft.code_editor.ac_open = false;
        }

        let mut ac_accepted = false;
        if let (Some(anchor), true) = (caret_anchor, draft.code_editor.ac_open) {
            if let Some(clicked_idx) = show_autocomplete_popup(ui, anchor, &mut draft.code_editor) {
                if let Some(new_c) =
                    apply_completion(&mut text, &mut draft.code_editor, clicked_idx)
                {
                    changed = true;
                    ac_accepted = true;
                    draft.code_editor.pending_jump = Some((
                        display_file.clone(),
                        char_to_byte_idx(&text, new_c),
                        char_to_byte_idx(&text, new_c),
                    ));
                }
            }
        }

        if changed {
            let immediate = ac_accepted
                || key_ev.consumed_enter
                || text.len().abs_diff(syntax_text_len) > 1
                || ui.input(|i| {
                    i.events.iter().any(|ev| match ev {
                        egui::Event::Paste(_) => true,
                        egui::Event::Text(s) => {
                            s.contains(';') || s.contains('}') || s.contains('\n')
                        }
                        egui::Event::Key {
                            key: egui::Key::Enter,
                            pressed: true,
                            ..
                        } => true,
                        _ => false,
                    })
                });
            action = Some(InspectorAction::EditFileText {
                file: active_file.to_string(),
                text,
                immediate,
            });
        }
    }

    if has_diags {
        let dark_mode = ui.visuals().dark_mode;
        let (splitter_rect, splitter_resp) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), splitter_h),
            egui::Sense::drag(),
        );
        if splitter_resp.hovered() || splitter_resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
        }
        if splitter_resp.dragged() {
            draft.diag_panel_height =
                (diag_h - splitter_resp.drag_delta().y).clamp(min_diag_h, max_diag_h);
        }
        let bar_color = if splitter_resp.dragged() {
            Color32::from_rgb(130, 185, 255)
        } else if splitter_resp.hovered() {
            Color32::from_gray(170)
        } else {
            Color32::from_gray(95)
        };
        let y = splitter_rect.center().y;
        ui.painter().line_segment(
            [
                egui::pos2(splitter_rect.left() + 4.0, y),
                egui::pos2(splitter_rect.right() - 4.0, y),
            ],
            egui::Stroke::new(2.0, bar_color),
        );
        splitter_resp.on_hover_text(tr(locale, TextKey::EditorDragResizeDiags));

        let error_count = graph
            .diagnostics
            .iter()
            .filter(|d| d.severity == DiagnosticSeverity::Error)
            .count();
        let warning_count = graph
            .diagnostics
            .iter()
            .filter(|d| d.severity == DiagnosticSeverity::Warning)
            .count();
        let info_hint_count = graph
            .diagnostics
            .iter()
            .filter(|d| {
                matches!(
                    d.severity,
                    DiagnosticSeverity::Info | DiagnosticSeverity::Hint
                )
            })
            .count();
        ui.horizontal(|ui| {
            let err_lbl = tr_args(
                locale,
                "editor-diag-errors",
                &[("count", FluentValue::from(error_count))],
            );
            ui.label(
                RichText::new(err_lbl)
                    .color(if error_count > 0 {
                        Color32::from_rgb(245, 115, 115)
                    } else {
                        Color32::from_rgb(100, 210, 145)
                    })
                    .small()
                    .strong(),
            );
            let warn_lbl = tr_args(
                locale,
                "editor-diag-warnings",
                &[("count", FluentValue::from(warning_count))],
            );
            ui.label(
                RichText::new(warn_lbl)
                    .color(if warning_count > 0 {
                        Color32::from_rgb(240, 190, 85)
                    } else {
                        Color32::from_rgb(150, 155, 165)
                    })
                    .small(),
            );
            if info_hint_count > 0 {
                let info_lbl = tr_args(
                    locale,
                    "editor-diag-info-hints",
                    &[("count", FluentValue::from(info_hint_count))],
                );
                ui.label(
                    RichText::new(info_lbl)
                        .color(Color32::from_rgb(120, 185, 240))
                        .small(),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .small_button(tr(locale, TextKey::EditorCopyAll))
                    .on_hover_text(tr(locale, TextKey::EditorCopyAllTip))
                    .clicked()
                {
                    let all_text: String = graph
                        .diagnostics
                        .iter()
                        .map(|d| format_diagnostic_line(d, collab).1)
                        .collect::<Vec<_>>()
                        .join("\n");
                    ui.ctx().copy_text(all_text);
                }
            });
        });
        ScrollArea::vertical()
            .id_salt("code_diags_scroll")
            .auto_shrink([false, false])
            .max_height((diag_h - 26.0).max(48.0))
            .show(ui, |ui| {
                for diag in graph.diagnostics.iter().take(200) {
                    let color = severity_color(diag.severity, dark_mode);
                    let (tag_and_loc, full_line, _loc) = format_diagnostic_line(diag, collab);

                    ui.horizontal_wrapped(|ui| {
                        let jump_resp = ui.add(
                            egui::Button::new(
                                RichText::new(&tag_and_loc).color(color).small().monospace(),
                            )
                            .frame(false),
                        );
                        if jump_resp
                            .on_hover_text(tr(locale, TextKey::EditorJumpDiagTip))
                            .clicked()
                            && collab.files.contains_key(&diag.span.file)
                        {
                            action = Some(InspectorAction::JumpToSpan {
                                file: diag.span.file.clone(),
                                start: diag.span.start,
                                end: diag.span.end,
                            });
                        }

                        let msg_resp = ui
                            .add(
                                egui::Label::new(
                                    RichText::new(&diag.message)
                                        .color(color)
                                        .small()
                                        .monospace(),
                                )
                                .selectable(true),
                            )
                            .on_hover_text(tr(locale, TextKey::EditorDiagMsgTip));
                        let full_for_menu = full_line.clone();
                        let msg_for_menu = diag.message.clone();
                        msg_resp.context_menu(move |ui| {
                            if ui.button(tr(locale, TextKey::EditorCopyDiag)).clicked() {
                                ui.ctx().copy_text(full_for_menu.clone());
                                ui.close();
                            }
                            if ui.button(tr(locale, TextKey::EditorCopyMsg)).clicked() {
                                ui.ctx().copy_text(msg_for_menu.clone());
                                ui.close();
                            }
                        });

                        if ui
                            .small_button(tr(locale, TextKey::EditorCopy))
                            .on_hover_text(tr(locale, TextKey::EditorCopyDiagTip))
                            .clicked()
                        {
                            ui.ctx().copy_text(full_line.clone());
                        }

                        for fix in &diag.fixes {
                            let fix_lbl = tr_args(
                                locale,
                                "editor-quick-fix",
                                &[("label", FluentValue::from(fix.label.as_str()))],
                            );
                            let btn_text = RichText::new(fix_lbl).small().color(if fix.deletes {
                                Color32::from_rgb(245, 165, 105)
                            } else {
                                Color32::from_rgb(125, 220, 165)
                            });
                            let tip = if fix.deletes {
                                tr(locale, TextKey::EditorQuickFixDeleteTip)
                            } else {
                                tr(locale, TextKey::EditorQuickFixTip)
                            };
                            if ui.small_button(btn_text).on_hover_text(tip).clicked() {
                                action = Some(InspectorAction::ApplyDiagnosticFix(fix.clone()));
                            }
                        }
                    });
                }
            });
    }

    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_jump_selection_trims_multiline_block_to_header_line() {
        let src = "package Demo {\n    part def Vehicle {\n        part wheel;\n    }\n    part car : Vehicle;\n}\n";
        let v_start = src.find("part def Vehicle").unwrap();
        let v_end = src.find("    }\n    part car").unwrap() + 5;
        let (cs, ce) = clamp_jump_selection_to_header_line(src, v_start, v_end);
        let selected: String = src.chars().skip(cs).take(ce - cs).collect();
        assert_eq!(selected, "part def Vehicle {");

        let car_start = src.find("part car : Vehicle;").unwrap();
        let car_end = car_start + "part car : Vehicle;".len();
        let (cs2, ce2) = clamp_jump_selection_to_header_line(src, car_start, car_end);
        let selected2: String = src.chars().skip(cs2).take(ce2 - cs2).collect();
        assert_eq!(selected2, "part car : Vehicle;");
    }

    #[test]
    fn format_diagnostic_line_includes_severity_location_and_message() {
        let mut collab = ProjectCollab::default();
        collab
            .open_file("vehicle.sysml", "package Vehicle {\n    part car;\n}\n")
            .unwrap();
        let diag = DiagnosticItem {
            severity: DiagnosticSeverity::Warning,
            message: "unresolved reference `DiagramLayout`".to_string(),
            span: syssur_model::Span::new("vehicle.sysml", 22, 26),
            rule: None,
            is_lint: false,
            fixes: Vec::new(),
        };
        let (tag_and_loc, full_line, loc) = format_diagnostic_line(&diag, &collab);
        assert_eq!(loc, "vehicle.sysml:2:5");
        assert_eq!(tag_and_loc, "[WARN] [vehicle.sysml:2:5]");
        assert_eq!(
            full_line,
            "[WARN] [vehicle.sysml:2:5] unresolved reference `DiagramLayout`"
        );
    }
}
