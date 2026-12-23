use super::*;

pub(super) struct EditorSurfaceContext<'a> {
    pub(super) draft: &'a mut InspectorDraft,
    pub(super) graph: &'a DefinitionGraph,
    pub(super) cached_lib_symbols: &'a BTreeMap<String, Vec<LibrarySymbol>>,
    pub(super) active_file: &'a str,
    pub(super) display_file: &'a str,
    pub(super) editor_settings: &'a EditorSettings,
    pub(super) is_read_only: bool,
    pub(super) text: String,
    pub(super) matches: &'a [CodeMatch],
    pub(super) editor_h: f32,
    pub(super) action: &'a mut Option<InspectorAction>,
}

pub(super) fn show(ui: &mut Ui, context: EditorSurfaceContext<'_>) {
    let EditorSurfaceContext {
        draft,
        graph,
        cached_lib_symbols,
        active_file,
        display_file,
        editor_settings,
        is_read_only,
        mut text,
        matches,
        editor_h,
        action,
    } = context;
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
        display_file,
        &text,
        editor_settings.syntax_highlighting,
    )
    .map(|s| s.to_vec());
    let sticky_scopes_owned: Vec<StickyScope> = if editor_settings.sticky_scroll {
        update_cached_sticky_scopes(&mut draft.code_editor, display_file, &text, true).to_vec()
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
                    let (gutter_rect, _) = ui
                        .allocate_exact_size(egui::vec2(gutter_w, gutter_h), egui::Sense::hover());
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
                        if y > ui.clip_rect().bottom() + row_h || y + row_h < ui.clip_rect().top() {
                            continue;
                        }
                        if let Some(&sev) = line_sevs.get(&line_no) {
                            let dot_center = egui::pos2(gutter_rect.left() + 7.0, y + row_h * 0.5);
                            painter.circle_filled(dot_center, 3.2, severity_color(sev, dark_mode));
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
                    let spans = if s.len() == syntax_text_len && fnv1a64(s) == syntax_text_hash {
                        syntax_spans_owned.as_deref()
                    } else {
                        None
                    };
                    let owned_fallback = if spans.is_none() && editor_settings.syntax_highlighting {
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
                        matches,
                        active_idx,
                        &super::super::highlight::CodeLayoutStyle {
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
                            if let Some(indented_char) =
                                try_auto_indent(&mut text, prev_len, cur_range.primary.index.into())
                            {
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
                if let Some((ref jfile, jstart, jend)) = draft.code_editor.pending_jump.clone() {
                    if jfile == display_file {
                        let (cstart, cend) =
                            super::super::clamp_jump_selection_to_header_line(&text, jstart, jend);
                        let cursor_rect = output
                            .galley
                            .pos_from_cursor(egui::text::CCursor::new(cstart))
                            .translate(output.galley_pos.to_vec2());
                        ui.scroll_to_rect(cursor_rect.expand(32.0), Some(egui::Align::Center));
                        output
                            .state
                            .cursor
                            .set_char_range(Some(egui::text::CCursorRange::two(
                                egui::text::CCursor::new(cstart),
                                egui::text::CCursor::new(cend),
                            )));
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
                        output
                            .state
                            .cursor
                            .set_char_range(Some(egui::text::CCursorRange::two(
                                egui::text::CCursor::new(m.char_start),
                                egui::text::CCursor::new(m.char_end),
                            )));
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
                    display_file,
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
                    display_file.to_string(),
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
                } else if key_ev.trigger_manual || res.trigger_auto || draft.code_editor.ac_open {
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
            if let Some(new_c) = apply_completion(&mut text, &mut draft.code_editor, clicked_idx) {
                changed = true;
                ac_accepted = true;
                draft.code_editor.pending_jump = Some((
                    display_file.to_string(),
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
                    egui::Event::Text(s) => s.contains(';') || s.contains('}') || s.contains('\n'),
                    egui::Event::Key {
                        key: egui::Key::Enter,
                        pressed: true,
                        ..
                    } => true,
                    _ => false,
                })
            });
        *action = Some(InspectorAction::EditFileText {
            file: active_file.to_string(),
            text,
            immediate,
        });
    }
}
