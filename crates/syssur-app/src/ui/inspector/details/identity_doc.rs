use super::*;

pub(super) fn render_identity_doc_and_view_cards(ui: &mut Ui, ctx: &mut DetailsCtx<'_>) {
    let DetailsCtx {
        info,
        draft,
        graph,
        elem_id,
        palette,
        locale,
        action,
        ..
    } = ctx;
    let locale = *locale;
    let action: &mut Option<InspectorAction> = action;
    let palette: &ThemePalette = palette;
    let info: &ResolvedDetails = info;
    let graph: &DefinitionGraph = graph;
    let elem_id: &ElementId = elem_id;
    // --- Card: Identity ---
    section_card(
        ui,
        palette,
        tr(locale, TextKey::InspSectionIdentity),
        None,
        |_| {},
        |ui| {
            property_row(ui, 82.0, tr(locale, TextKey::FieldName), palette, |ui| {
                if let Some(new_name) =
                    singleline_commit_field(ui, &mut draft.name, &info.short_name, "name", palette)
                {
                    if !new_name.is_empty() && new_name != info.short_name {
                        *action = Some(InspectorAction::ApplyCommand(
                            SyssurCommand::RenameElement {
                                file: info.source_file.clone(),
                                old_name: info.short_name.clone(),
                                new_name,
                            },
                        ));
                    }
                }
            });

            if info.supports_short_id {
                let cur_sid = info.short_id.as_deref().unwrap_or("");
                property_row(ui, 82.0, tr(locale, TextKey::FieldShortId), palette, |ui| {
                    if let Some(new_sid) =
                        singleline_commit_field(ui, &mut draft.short_id, cur_sid, "REQ-01", palette)
                    {
                        if new_sid != cur_sid {
                            *action = Some(InspectorAction::ApplyCommand(
                                SyssurCommand::UpdateElementShortId {
                                    file: info.source_file.clone(),
                                    element_name: info.short_name.clone(),
                                    new_short_id: new_sid,
                                },
                            ));
                        }
                    }
                });
            }

            if info.supports_type {
                let cur_type = info.type_name.as_deref().unwrap_or("");
                let cur_mult = info.multiplicity.map(|m| m.to_string()).unwrap_or_default();
                property_row(ui, 82.0, tr(locale, TextKey::FieldType), palette, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let dirty = draft.type_name.trim() != cur_type
                            || draft.multiplicity.trim() != cur_mult;
                        let extra_btns = if dirty { 46.0 } else { 0.0 };
                        let mult_w = 48.0;
                        let type_w = (ui.available_width() - mult_w - 8.0 - extra_btns).max(60.0);
                        let type_resp = ui.add_sized(
                            egui::vec2(type_w, 22.0),
                            TextEdit::singleline(&mut draft.type_name).hint_text("PartDef"),
                        );
                        let mult_resp = ui.add_sized(
                            egui::vec2(mult_w, 22.0),
                            TextEdit::singleline(&mut draft.multiplicity).hint_text("[*]"),
                        );

                        if (type_resp.has_focus() || mult_resp.has_focus())
                            && ui.input(|i| i.key_pressed(Key::Escape))
                        {
                            draft.type_name = cur_type.to_string();
                            draft.multiplicity = cur_mult.clone();
                            return;
                        }

                        let enter = (type_resp.has_focus()
                            || mult_resp.has_focus()
                            || type_resp.lost_focus()
                            || mult_resp.lost_focus())
                            && ui.input(|i| i.key_pressed(Key::Enter));
                        let blur_dirty =
                            (type_resp.lost_focus() || mult_resp.lost_focus()) && dirty;
                        let mut should_commit = enter || blur_dirty;

                        if dirty {
                            ui.painter().rect_stroke(
                                type_resp.rect,
                                CornerRadius::same(3),
                                Stroke::new(1.0, palette.accent.gamma_multiply(0.75)),
                                egui::StrokeKind::Inside,
                            );
                            if mini_icon_button(
                                ui,
                                UiIcon::Check,
                                Some(palette.success),
                                "Commit (Enter)",
                                palette,
                            )
                            .clicked()
                            {
                                should_commit = true;
                            }
                            if mini_icon_button(
                                ui,
                                UiIcon::Reset,
                                Some(palette.text_muted),
                                tr(locale, TextKey::InspRevert),
                                palette,
                            )
                            .clicked()
                            {
                                draft.type_name = cur_type.to_string();
                                draft.multiplicity = cur_mult.clone();
                                should_commit = false;
                            }
                        }

                        if should_commit && dirty {
                            let mult = draft.multiplicity.trim().parse::<u32>().ok();
                            *action = Some(InspectorAction::ApplyCommand(
                                SyssurCommand::UpdatePartUsageType {
                                    file: info.source_file.clone(),
                                    part_name: info.short_name.clone(),
                                    new_type: draft.type_name.trim().to_string(),
                                    multiplicity: mult,
                                },
                            ));
                        }
                    });
                });
            }

            if let Some(ref blk) = info.block_editor {
                if blk.is_part_def {
                    property_row(
                        ui,
                        82.0,
                        tr(locale, TextKey::InspSpecializes),
                        palette,
                        |ui| {
                            if let Some(new_spec) = singleline_commit_field(
                                ui,
                                &mut draft.specializes,
                                &blk.specializes,
                                "BasePartDef",
                                palette,
                            ) {
                                if new_spec != blk.specializes {
                                    *action = Some(InspectorAction::ApplyCommand(
                                        SyssurCommand::UpdatePartDefSpecializes {
                                            file: info.source_file.clone(),
                                            def_name: blk.owner_name.clone(),
                                            specializes: new_spec,
                                        },
                                    ));
                                }
                            }
                        },
                    );
                }
            }

            if info.supports_value {
                let cur_val = info.modifiers.value_expr.as_deref().unwrap_or("");
                property_row(
                    ui,
                    82.0,
                    tr(locale, TextKey::InspValueExpr),
                    palette,
                    |ui| {
                        if let Some(new_val) = singleline_commit_field(
                            ui,
                            &mut draft.value_expr,
                            cur_val,
                            "0.0 [unit]",
                            palette,
                        ) {
                            if new_val != cur_val {
                                *action = Some(InspectorAction::ApplyCommand(
                                    SyssurCommand::SetFeatureValue {
                                        file: info.source_file.clone(),
                                        element_name: info.short_name.clone(),
                                        value_expr: new_val,
                                    },
                                ));
                            }
                        }
                    },
                );
                if let Some(si_hint) = parse_quantity_to_si_hint(&draft.value_expr) {
                    property_row(ui, 82.0, "", palette, |ui| {
                        ui.label(
                            RichText::new(tr_args(
                                locale,
                                "insp-si-equivalent",
                                &[("si", si_hint.into())],
                            ))
                            .small()
                            .color(palette.info),
                        );
                    });
                }
            }
        },
    );

    // --- Card: Documentation (auto-collapsed when empty) ---
    if info.supports_doc {
        ui.add_space(6.0);
        let cur_doc = info.doc.as_deref().unwrap_or("");
        let is_empty_and_collapsed =
            cur_doc.is_empty() && draft.doc.trim().is_empty() && !draft.doc_expanded;
        if is_empty_and_collapsed {
            if subtle_action_pill(
                ui,
                UiIcon::Plus,
                tr(locale, TextKey::InspAddDocPlaceholder),
                tr(locale, TextKey::FieldDoc),
                palette,
            ) {
                draft.doc_expanded = true;
            }
        } else {
            let doc_dirty = draft.doc.trim() != cur_doc.trim();
            enum DocHdrClick {
                None,
                Revert,
                Save,
            }
            let doc_hdr = section_card(
                ui,
                palette,
                tr(locale, TextKey::FieldDoc),
                None,
                |ui| {
                    let mut res = DocHdrClick::None;
                    if doc_dirty {
                        if mini_icon_button(
                            ui,
                            UiIcon::Reset,
                            None,
                            tr(locale, TextKey::InspRevert),
                            palette,
                        )
                        .clicked()
                        {
                            res = DocHdrClick::Revert;
                        }
                        if mini_icon_button(
                            ui,
                            UiIcon::Check,
                            Some(palette.success),
                            "Save (Ctrl+Enter)",
                            palette,
                        )
                        .clicked()
                        {
                            res = DocHdrClick::Save;
                        }
                    }
                    res
                },
                |ui| {
                    let w = ui.available_width().max(120.0);
                    let resp = ui.add(
                        TextEdit::multiline(&mut draft.doc)
                            .desired_width(w)
                            .desired_rows(3)
                            .hint_text("Write SysML v2 doc /* ... */"),
                    );
                    if resp.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                        draft.doc = cur_doc.to_string();
                        if cur_doc.is_empty() {
                            draft.doc_expanded = false;
                        }
                    } else if doc_dirty
                        && ((resp.has_focus()
                            && ui.input(|i| i.modifiers.command && i.key_pressed(Key::Enter)))
                            || resp.lost_focus())
                    {
                        *action = Some(InspectorAction::ApplyCommand(
                            SyssurCommand::UpdateElementDoc {
                                file: info.source_file.clone(),
                                element_name: info.short_name.clone(),
                                new_doc: draft.doc.clone(),
                            },
                        ));
                    }
                },
            );
            match doc_hdr {
                DocHdrClick::Revert => {
                    draft.doc = cur_doc.to_string();
                    if cur_doc.is_empty() {
                        draft.doc_expanded = false;
                    }
                }
                DocHdrClick::Save => {
                    *action = Some(InspectorAction::ApplyCommand(
                        SyssurCommand::UpdateElementDoc {
                            file: info.source_file.clone(),
                            element_name: info.short_name.clone(),
                            new_doc: draft.doc.clone(),
                        },
                    ));
                }
                DocHdrClick::None => {}
            }
        }
    }

    // --- Card: View Specification (when selecting view / view def) ---
    if let Some(view) = graph.views.get(elem_id) {
        ui.add_space(6.0);
        if let Some(view_act) = render_view_editor(ui, view, draft, graph, locale, palette) {
            *action = Some(view_act);
        }
    }
}
