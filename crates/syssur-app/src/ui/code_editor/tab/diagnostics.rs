use super::*;

pub(super) struct DiagnosticsContext<'a> {
    pub(super) draft: &'a mut InspectorDraft,
    pub(super) graph: &'a DefinitionGraph,
    pub(super) collab: &'a ProjectCollab,
    pub(super) locale: Locale,
    pub(super) splitter_h: f32,
    pub(super) diag_h: f32,
    pub(super) min_diag_h: f32,
    pub(super) max_diag_h: f32,
    pub(super) action: &'a mut Option<InspectorAction>,
}

pub(super) fn show(ui: &mut Ui, context: DiagnosticsContext<'_>) {
    let DiagnosticsContext {
        draft,
        graph,
        collab,
        locale,
        splitter_h,
        diag_h,
        min_diag_h,
        max_diag_h,
        action,
    } = context;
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
                        *action = Some(InspectorAction::JumpToSpan {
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
                            *action = Some(InspectorAction::ApplyDiagnosticFix(fix.clone()));
                        }
                    }
                });
            }
        });
}
