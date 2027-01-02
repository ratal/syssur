use super::super::folding::{FoldControl, FoldedProjection, FoldedTextBuffer};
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
    pub(super) active_match_index: Option<usize>,
    pub(super) editor_h: f32,
    pub(super) action: &'a mut Option<InspectorAction>,
}

fn projected_diagnostics(
    source: &str,
    projection: &FoldedProjection,
    diagnostics: &[&DiagnosticItem],
) -> Vec<DiagnosticItem> {
    let mut projected = Vec::new();
    for diagnostic in diagnostics {
        for range in projection.project_source_byte_ranges(
            source,
            diagnostic.span.start,
            diagnostic.span.end,
        ) {
            let mut diagnostic = (*diagnostic).clone();
            diagnostic.span.start = range.start;
            diagnostic.span.end = range.end;
            projected.push(diagnostic);
        }
    }
    projected
}

fn projected_highlights(
    source: &str,
    projection: &FoldedProjection,
    highlights: &[HighlightSpan],
) -> Vec<HighlightSpan> {
    highlights
        .iter()
        .flat_map(|highlight| {
            projection
                .project_source_byte_ranges(source, highlight.start, highlight.end)
                .into_iter()
                .map(|range| HighlightSpan {
                    start: range.start,
                    end: range.end,
                    kind: highlight.kind,
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

fn projected_matches(
    projection: &FoldedProjection,
    source: &str,
    matches: &[CodeMatch],
    active_idx: usize,
) -> (Vec<CodeMatch>, usize) {
    let mut projected = Vec::new();
    let mut projected_active = 0;
    let mut found_active = false;
    for (original_idx, code_match) in matches.iter().enumerate() {
        for range in projection.project_source_byte_ranges(
            source,
            code_match.byte_start,
            code_match.byte_end,
        ) {
            if original_idx == active_idx && !found_active {
                projected_active = projected.len();
                found_active = true;
            }
            let display = projection.text();
            projected.push(CodeMatch {
                byte_start: range.start,
                byte_end: range.end,
                char_start: display[..range.start].chars().count(),
                char_end: display[..range.end].chars().count(),
                line: code_match.line,
            });
        }
    }
    (projected, projected_active)
}

fn paint_fold_chevron(ui: &Ui, rect: egui::Rect, openness: f32, color: Color32) {
    let angle = openness * std::f32::consts::FRAC_PI_2;
    let (sin, cos) = angle.sin_cos();
    let rotate = |point: egui::Vec2| {
        egui::vec2(point.x * cos - point.y * sin, point.x * sin + point.y * cos)
    };
    let center = rect.center();
    let points = [
        egui::vec2(-2.2, -3.5),
        egui::vec2(1.5, 0.0),
        egui::vec2(-2.2, 3.5),
    ]
    .map(|point| center + rotate(point));
    ui.painter()
        .line_segment([points[0], points[1]], egui::Stroke::new(1.35, color));
    ui.painter()
        .line_segment([points[1], points[2]], egui::Stroke::new(1.35, color));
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
        active_match_index,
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
    let sticky_scopes_owned: Vec<StickyScope> =
        update_cached_sticky_scopes(&mut draft.code_editor, display_file, &text, true).to_vec();

    let active_idx = if matches.is_empty() {
        0
    } else {
        active_match_index
            .unwrap_or(0)
            .min(matches.len().saturating_sub(1))
    };
    let mut navigation_unfolded = false;
    if let Some((ref jump_file, jump_start, _)) = draft.code_editor.pending_jump.clone() {
        if jump_file == display_file {
            let (line, _) = line_col_1based(&text, jump_start);
            navigation_unfolded |= draft.code_editor.expand_folds_containing_line(
                display_file,
                &sticky_scopes_owned,
                line,
            );
        }
    }
    if draft.code_search_scroll_pending {
        if let Some(code_match) = matches.get(active_idx) {
            navigation_unfolded |= draft.code_editor.expand_folds_containing_line(
                display_file,
                &sticky_scopes_owned,
                code_match.line,
            );
        }
    }

    let reconciliation_reset =
        draft
            .code_editor
            .reconcile_folds(display_file, syntax_text_hash, &sticky_scopes_owned);
    let folds_reset = navigation_unfolded || reconciliation_reset;

    let folded_keys = draft.code_editor.folded_keys(display_file);
    let frame_projection = FoldedProjection::build(&text, &sticky_scopes_owned, &folded_keys);
    let projected_sticky_scopes = frame_projection.remap_sticky_scopes(&sticky_scopes_owned);
    let projected_file_diags = projected_diagnostics(&text, &frame_projection, &file_diags);
    let projected_file_diag_refs: Vec<&DiagnosticItem> = projected_file_diags.iter().collect();
    let (projected_search_matches, projected_active_idx) =
        projected_matches(&frame_projection, &text, matches, active_idx);
    let display_text_len = frame_projection.text().len();
    let display_text_hash = fnv1a64(frame_projection.text());
    let projected_syntax_spans: Option<Vec<HighlightSpan>> = if editor_settings.syntax_highlighting
    {
        if frame_projection.has_folds() {
            Some(
                syntax_spans_owned
                    .as_deref()
                    .map(|spans| projected_highlights(&text, &frame_projection, spans))
                    .unwrap_or_default(),
            )
        } else {
            syntax_spans_owned.clone()
        }
    } else {
        None
    };

    // Per-line highest severity for the line-number gutter.
    let source_line_count = text.bytes().filter(|&b| b == b'\n').count() + 1;
    let line_count = frame_projection.line_numbers().len();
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

    let font_row_h = ui.fonts_mut(|f| f.row_height(&mono_font));
    let row_h = font_row_h + ui.spacing().extra_text_line_spacing;
    let gutter_digits = source_line_count.to_string().len().max(2);
    let fold_gutter_w = if frame_projection.controls().is_empty() {
        0.0
    } else {
        18.0
    };
    let number_gutter_w = if editor_settings.show_line_numbers {
        (gutter_digits as f32 * (mono_font.size * 0.62) + 22.0).max(38.0)
    } else {
        0.0
    };
    let gutter_w = number_gutter_w + fold_gutter_w;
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
    let gutter_border = if dark_mode {
        Color32::from_rgb(45, 50, 62)
    } else {
        Color32::from_rgb(208, 214, 224)
    };

    let mut caret_anchor: Option<egui::Pos2> = None;
    let mut editor_output_cursor_byte: Option<usize> = None;
    let mut editor_text_changed = false;
    let mut code_origin_x: Option<f32> = None;
    let mut code_origin_y: Option<f32> = None;
    let mut fold_clicked: Option<super::super::folding::FoldKey> = None;
    let mut cursor_repositioned = false;

    let scroll_out = ScrollArea::both()
        .id_salt("code_editor_scroll")
        .auto_shrink([false, false])
        .max_height(editor_h)
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                let gutter_rect = if gutter_w > 0.0 {
                    let gutter_h = (line_count as f32 * row_h + 12.0).max(editor_h.max(160.0));
                    let (rect, _) = ui
                        .allocate_exact_size(egui::vec2(gutter_w, gutter_h), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 0.0, gutter_bg);
                    let right_border_x = rect.right() - 1.0;
                    ui.painter().line_segment(
                        [
                            egui::pos2(right_border_x, rect.top()),
                            egui::pos2(right_border_x, rect.bottom()),
                        ],
                        egui::Stroke::new(1.0, gutter_border),
                    );
                    Some(rect)
                } else {
                    None
                };

                let use_nowrap = gutter_w > 0.0;
                let editor_avail_w = ui.available_width().max(240.0);
                let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, wrap_width: f32| {
                    let s = buf.as_str();
                    let same_projection =
                        s.len() == display_text_len && fnv1a64(s) == display_text_hash;
                    let spans = if same_projection {
                        projected_syntax_spans.as_deref()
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
                    let diagnostics: &[&DiagnosticItem] = if same_projection {
                        &projected_file_diag_refs
                    } else {
                        &[]
                    };
                    let search_matches: &[CodeMatch] = if same_projection {
                        &projected_search_matches
                    } else {
                        &[]
                    };
                    let active_search_idx = if same_projection {
                        projected_active_idx
                    } else {
                        0
                    };
                    let job = build_code_layout_job(
                        s,
                        effective_spans,
                        diagnostics,
                        search_matches,
                        active_search_idx,
                        &super::super::highlight::CodeLayoutStyle {
                            mono_font: &mono_font,
                            default_fg,
                            dark_mode,
                            wrap_width: eff_wrap,
                            line_height: row_h,
                        },
                    );
                    ui.fonts_mut(|f| f.layout_job(job))
                };

                let mut folded_buffer =
                    FoldedTextBuffer::new(&mut text, frame_projection.clone(), !is_read_only);
                let mut edit_widget = TextEdit::multiline(&mut folded_buffer)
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

                if let Some(source_cursor) = folded_buffer.edit_cursor_source() {
                    new_cursor_char = Some(source_cursor);
                }
                let source_changed = folded_buffer.source_changed();
                let expanded_on_edit = folded_buffer.expanded_on_edit();
                let mut output_projection = folded_buffer.projection().clone();
                drop(folded_buffer);

                if let Some(gutter_rect) = gutter_rect {
                    let controls_by_line: BTreeMap<usize, &FoldControl> = output_projection
                        .controls()
                        .iter()
                        .map(|control| (control.display_line, control))
                        .collect();
                    let painter = ui.painter().with_clip_rect(gutter_rect);

                    for (display_idx, (placed_row, &source_line)) in output
                        .galley
                        .rows
                        .iter()
                        .zip(output_projection.line_numbers())
                        .enumerate()
                    {
                        let display_line = display_idx + 1;
                        let row_rect = placed_row.rect().translate(output.galley_pos.to_vec2());
                        if row_rect.top() > ui.clip_rect().bottom() + row_h
                            || row_rect.bottom() < ui.clip_rect().top()
                        {
                            continue;
                        }

                        if editor_settings.show_line_numbers {
                            if let Some(&severity) = line_sevs.get(&source_line) {
                                painter.circle_filled(
                                    egui::pos2(gutter_rect.left() + 7.0, row_rect.center().y),
                                    3.2,
                                    severity_color(severity, dark_mode),
                                );
                            }
                            let text_top =
                                row_rect.top() + (row_rect.height() - font_row_h).max(0.0) * 0.5;
                            painter.text(
                                egui::pos2(gutter_rect.right() - fold_gutter_w - 6.0, text_top),
                                egui::Align2::RIGHT_TOP,
                                format!("{source_line}"),
                                mono_font.clone(),
                                num_color,
                            );
                        }

                        let Some(control) = controls_by_line.get(&display_line).copied() else {
                            continue;
                        };
                        let fold_rect = egui::Rect::from_min_size(
                            egui::pos2(gutter_rect.right() - fold_gutter_w, row_rect.top()),
                            egui::vec2(fold_gutter_w, row_rect.height()),
                        );
                        let fold_id =
                            ui.make_persistent_id(("sysml_code_fold", display_file, control.key));
                        let response = ui.interact(fold_rect, fold_id, egui::Sense::click());
                        if response.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            painter.rect_filled(
                                fold_rect.shrink(1.0),
                                3.0,
                                if dark_mode {
                                    Color32::from_rgba_unmultiplied(160, 175, 200, 20)
                                } else {
                                    Color32::from_rgba_unmultiplied(70, 85, 110, 16)
                                },
                            );
                        }
                        let openness = ui
                            .ctx()
                            .animate_bool_responsive(fold_id, !control.collapsed);
                        paint_fold_chevron(
                            ui,
                            fold_rect,
                            openness,
                            if response.hovered() {
                                default_fg
                            } else {
                                num_color
                            },
                        );
                        if response.clicked() {
                            fold_clicked = Some(control.key);
                            ui.ctx().request_repaint();
                        }
                    }
                }

                if output.response.changed() && source_changed {
                    changed = true;
                    editor_text_changed = true;
                    if editor_settings.auto_indent && !is_read_only && !key_ev.consumed_enter {
                        if let Some(cur_range) = output.state.cursor.char_range() {
                            let source_cursor = output_projection
                                .display_char_to_source_char(cur_range.primary.index.into());
                            if let Some(indented_char) =
                                try_auto_indent(&mut text, prev_len, source_cursor)
                            {
                                let inserted_chars = indented_char.saturating_sub(source_cursor);
                                output_projection.apply_source_edit(
                                    &text,
                                    source_cursor,
                                    source_cursor,
                                    inserted_chars,
                                );
                                new_cursor_char = Some(indented_char);
                            }
                        }
                    }
                }

                if expanded_on_edit {
                    draft.code_editor.clear_folds(display_file);
                    ui.ctx().request_repaint();
                }

                if let Some(c_idx) = new_cursor_char {
                    let display_idx = output_projection.source_char_to_display_char(c_idx);
                    output
                        .state
                        .cursor
                        .set_char_range(Some(egui::text::CCursorRange::one(
                            egui::text::CCursor::new(display_idx),
                        )));
                    output.state.clone().store(ui.ctx(), output.response.id);
                    cursor_repositioned = true;
                }

                // Pending jump from search bar, Details "Open in .sysml Code", or clicking a diagnostic row.
                if let Some((ref jfile, jstart, jend)) = draft.code_editor.pending_jump.clone() {
                    if jfile == display_file {
                        let (cstart, cend) =
                            super::super::clamp_jump_selection_to_header_line(&text, jstart, jend);
                        let display_start = output_projection.source_char_to_display_char(cstart);
                        let display_end = output_projection.source_char_to_display_char(cend);
                        let cursor_rect = output
                            .galley
                            .pos_from_cursor(egui::text::CCursor::new(display_start))
                            .translate(output.galley_pos.to_vec2());
                        ui.scroll_to_rect(cursor_rect.expand(32.0), Some(egui::Align::Center));
                        output
                            .state
                            .cursor
                            .set_char_range(Some(egui::text::CCursorRange::two(
                                egui::text::CCursor::new(display_start),
                                egui::text::CCursor::new(display_end),
                            )));
                        output.state.clone().store(ui.ctx(), output.response.id);
                        output.response.request_focus();
                        cursor_repositioned = true;
                        ui.ctx().request_repaint();
                        draft.code_editor.pending_jump = None;
                    }
                } else if draft.code_search_scroll_pending {
                    if let Some(m) = matches.get(active_idx) {
                        let display_start =
                            output_projection.source_char_to_display_char(m.char_start);
                        let display_end = output_projection.source_char_to_display_char(m.char_end);
                        let cursor_rect = output
                            .galley
                            .pos_from_cursor(egui::text::CCursor::new(display_start))
                            .translate(output.galley_pos.to_vec2());
                        ui.scroll_to_rect(cursor_rect.expand(24.0), Some(egui::Align::Center));
                        output
                            .state
                            .cursor
                            .set_char_range(Some(egui::text::CCursorRange::two(
                                egui::text::CCursor::new(display_start),
                                egui::text::CCursor::new(display_end),
                            )));
                        output.state.clone().store(ui.ctx(), output.response.id);
                        cursor_repositioned = true;
                    }
                    draft.code_search_scroll_pending = false;
                }

                // Inline diagnostic hover tooltip over underlined spans.
                if !file_diags.is_empty() && output.response.hovered() {
                    if let Some(pointer) = ui.ctx().pointer_hover_pos() {
                        let local = pointer - output.galley_pos;
                        let ccursor = output.galley.cursor_from_pos(local);
                        let hover_char =
                            output_projection.display_char_to_source_char(ccursor.index.into());
                        let hover_byte = char_to_byte_idx(&text, hover_char);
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
                        let source_char =
                            output_projection.display_char_to_source_char(cur.primary.index.into());
                        let cbyte = char_to_byte_idx(&text, source_char);
                        editor_output_cursor_byte = Some(cbyte);
                        let crect = output
                            .galley
                            .pos_from_cursor(cur.primary)
                            .translate(output.galley_pos.to_vec2());
                        caret_anchor = Some(egui::pos2(crect.left(), crect.bottom() + 4.0));
                    }
                }

                if folds_reset
                    || fold_clicked.is_some()
                    || expanded_on_edit
                    || (source_changed && frame_projection.has_folds())
                {
                    output.state.clear_undoer();
                    if fold_clicked.is_some()
                        || (reconciliation_reset && !cursor_repositioned)
                        || (source_changed && frame_projection.has_folds())
                        || (navigation_unfolded && !cursor_repositioned)
                    {
                        output.state.cursor.set_char_range(None);
                    }
                    output.state.store(ui.ctx(), output.response.id);
                }
                if let Some(key) = fold_clicked {
                    draft.code_editor.toggle_fold(display_file, key);
                    fold_clicked = None;
                    ui.ctx().request_repaint();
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
                    scopes: &projected_sticky_scopes,
                    line_numbers: frame_projection.line_numbers(),
                    syntax_spans: syntax_spans_owned.as_deref(),
                    line_sevs: &line_sevs,
                    viewport: scroll_out.inner_rect,
                    code_origin_x: origin_x,
                    code_origin_y: origin_y,
                    row_h,
                    gutter_w,
                    fold_gutter_w,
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
