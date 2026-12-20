use super::*;

pub(super) fn render_attributes_and_ports_cards(ui: &mut Ui, ctx: &mut DetailsCtx<'_>) {
    let DetailsCtx {
        info,
        draft,
        active_layout,
        palette,
        locale,
        action,
        ..
    } = ctx;
    let locale = *locale;
    let action: &mut Option<InspectorAction> = action;
    let active_layout = *active_layout;
    let palette: &ThemePalette = palette;
    let info: &ResolvedDetails = info;
    // --- Card: Attributes & Ports (when BlockEditContext exists) ---
    if let Some(ref blk) = info.block_editor {
        ui.add_space(6.0);
        let attrs_heading = tr_args(
            locale,
            "insp-attributes-heading",
            &[("count", blk.attributes.len().into())],
        );
        let mut add_attr_clicked = false;
        collapsible_section_card(
            ui,
            palette,
            SectionCardHeader {
                id_salt: "insp_card_attributes",
                title: &attrs_heading,
                default_open: !blk.attributes.is_empty(),
                force_open: draft.adding_attr,
                count: Some(blk.attributes.len()),
                summary_pills: &[],
            },
            |ui| {
                if mini_icon_button(
                    ui,
                    UiIcon::Plus,
                    Some(palette.accent),
                    tr(locale, TextKey::InspAddAttribute),
                    palette,
                )
                .clicked()
                {
                    add_attr_clicked = true;
                }
            },
            |ui| {
                for (attr, is_inherited) in &blk.attributes {
                    let committed_name = attr.name.clone();
                    let committed_type = attr.type_name.clone().unwrap_or_default();
                    let committed_val = attr.value_expr.clone().unwrap_or_default();
                    let entry = draft
                        .attr_drafts
                        .entry(attr.name.clone())
                        .or_insert_with(|| {
                            (
                                committed_name.clone(),
                                committed_type.clone(),
                                committed_val.clone(),
                            )
                        });

                    let is_editing = draft.editing_attr.as_deref() == Some(attr.name.as_str());

                    ui.push_id(&attr.name, |ui| {
                        sub_card(ui, palette, |ui| {
                            if is_editing {
                                // Full 3-field expanded editor (no horizontal clipping!)
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(&attr.name)
                                            .small()
                                            .strong()
                                            .color(palette.accent),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if mini_icon_button(
                                                ui,
                                                UiIcon::Reset,
                                                None,
                                                tr(locale, TextKey::InspRevert),
                                                palette,
                                            )
                                            .clicked()
                                            {
                                                *entry = (
                                                    committed_name.clone(),
                                                    committed_type.clone(),
                                                    committed_val.clone(),
                                                );
                                                draft.editing_attr = None;
                                            }
                                        },
                                    );
                                });
                                let mut save_full = false;
                                property_row(
                                    ui,
                                    68.0,
                                    tr(locale, TextKey::FieldName),
                                    palette,
                                    |ui| {
                                        if singleline_commit_field(
                                            ui,
                                            &mut entry.0,
                                            &committed_name,
                                            "name",
                                            palette,
                                        )
                                        .is_some()
                                        {
                                            save_full = true;
                                        }
                                    },
                                );
                                property_row(
                                    ui,
                                    68.0,
                                    tr(locale, TextKey::FieldType),
                                    palette,
                                    |ui| {
                                        if singleline_commit_field(
                                            ui,
                                            &mut entry.1,
                                            &committed_type,
                                            "Real",
                                            palette,
                                        )
                                        .is_some()
                                        {
                                            save_full = true;
                                        }
                                    },
                                );
                                property_row(ui, 68.0, "Value", palette, |ui| {
                                    if singleline_commit_field(
                                        ui,
                                        &mut entry.2,
                                        &committed_val,
                                        "0.0",
                                        palette,
                                    )
                                    .is_some()
                                    {
                                        save_full = true;
                                    }
                                });
                                if save_full && !entry.0.trim().is_empty() {
                                    draft.editing_attr = None;
                                    *action = Some(InspectorAction::ApplyCommand(
                                        SyssurCommand::UpdateAttribute {
                                            file: info.source_file.clone(),
                                            owner_name: blk.owner_name.clone(),
                                            old_name: attr.name.clone(),
                                            new_name: entry.0.trim().to_string(),
                                            type_name: (!entry.1.trim().is_empty())
                                                .then(|| entry.1.trim().to_string()),
                                            value_expr: (!entry.2.trim().is_empty())
                                                .then(|| entry.2.trim().to_string()),
                                        },
                                    ));
                                }
                            } else {
                                // Clean readable header line + inline Enter-to-commit value line
                                ui.horizontal(|ui| {
                                    if *is_inherited {
                                        pill_badge(
                                            ui,
                                            "^",
                                            palette.info,
                                            palette.info.gamma_multiply(0.16),
                                        );
                                    }
                                    ui.label(
                                        RichText::new(&attr.name)
                                            .strong()
                                            .color(palette.text_primary),
                                    );
                                    if !committed_type.is_empty() {
                                        ui.label(
                                            RichText::new(format!(": {committed_type}"))
                                                .monospace()
                                                .small()
                                                .color(palette.text_muted),
                                        );
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if !*is_inherited
                                                && mini_icon_button(
                                                    ui,
                                                    UiIcon::Trash,
                                                    Some(palette.danger),
                                                    tr(locale, TextKey::DeleteElement),
                                                    palette,
                                                )
                                                .clicked()
                                            {
                                                *action = Some(InspectorAction::ApplyCommand(
                                                    SyssurCommand::DeleteAttribute {
                                                        file: info.source_file.clone(),
                                                        owner_name: blk.owner_name.clone(),
                                                        attr_name: attr.name.clone(),
                                                    },
                                                ));
                                            }
                                            if mini_icon_button(
                                                ui,
                                                UiIcon::Edit,
                                                None,
                                                "Edit name / type / value",
                                                palette,
                                            )
                                            .clicked()
                                            {
                                                draft.editing_attr = Some(attr.name.clone());
                                            }
                                        },
                                    );
                                });
                                if let Some(new_val) = singleline_commit_field(
                                    ui,
                                    &mut entry.2,
                                    &committed_val,
                                    "= value (Enter)",
                                    palette,
                                ) {
                                    if !entry.0.trim().is_empty() {
                                        *action = Some(InspectorAction::ApplyCommand(
                                            SyssurCommand::UpdateAttribute {
                                                file: info.source_file.clone(),
                                                owner_name: blk.owner_name.clone(),
                                                old_name: attr.name.clone(),
                                                new_name: committed_name.clone(),
                                                type_name: (!committed_type.is_empty())
                                                    .then_some(committed_type.clone()),
                                                value_expr: (!new_val.is_empty())
                                                    .then_some(new_val),
                                            },
                                        ));
                                    }
                                }
                            }

                            if let Some(si_hint) = parse_quantity_to_si_hint(&entry.2) {
                                ui.label(
                                    RichText::new(format!("SI: {si_hint}"))
                                        .small()
                                        .color(palette.info),
                                );
                            }
                        });
                    });
                    ui.add_space(4.0);
                }

                if draft.adding_attr {
                    sub_card(ui, palette, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(tr(locale, TextKey::InspAddAttribute))
                                    .small()
                                    .strong()
                                    .color(palette.accent),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if mini_icon_button(
                                        ui,
                                        UiIcon::Reset,
                                        None,
                                        tr(locale, TextKey::InspRevert),
                                        palette,
                                    )
                                    .clicked()
                                    {
                                        draft.adding_attr = false;
                                        draft.new_attr_name.clear();
                                        draft.new_attr_type.clear();
                                        draft.new_attr_value.clear();
                                    }
                                },
                            );
                        });
                        let w = ((ui.available_width() - 6.0) * 0.5).max(70.0);
                        let mut submit = false;
                        ui.horizontal(|ui| {
                            let r1 = ui.add_sized(
                                egui::vec2(w, 22.0),
                                TextEdit::singleline(&mut draft.new_attr_name)
                                    .hint_text("attrName"),
                            );
                            let r2 = ui.add_sized(
                                egui::vec2(w, 22.0),
                                TextEdit::singleline(&mut draft.new_attr_type).hint_text("Real"),
                            );
                            if (r1.has_focus() || r2.has_focus())
                                && ui.input(|i| i.key_pressed(Key::Enter))
                            {
                                submit = true;
                            }
                        });
                        ui.horizontal(|ui| {
                            let vw = (ui.available_width() - 56.0).max(70.0);
                            let r3 = ui.add_sized(
                                egui::vec2(vw, 22.0),
                                TextEdit::singleline(&mut draft.new_attr_value)
                                    .hint_text("0.0 (Enter to add)"),
                            );
                            if r3.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                                submit = true;
                            }
                            if ui.small_button(tr(locale, TextKey::InspAdd)).clicked() {
                                submit = true;
                            }
                        });
                        if submit && !draft.new_attr_name.trim().is_empty() {
                            *action = Some(InspectorAction::ApplyCommand(
                                SyssurCommand::CreateAttribute {
                                    file: info.source_file.clone(),
                                    owner_name: blk.owner_name.clone(),
                                    name: draft.new_attr_name.trim().to_string(),
                                    type_name: (!draft.new_attr_type.trim().is_empty())
                                        .then(|| draft.new_attr_type.trim().to_string()),
                                    value_expr: (!draft.new_attr_value.trim().is_empty())
                                        .then(|| draft.new_attr_value.trim().to_string()),
                                },
                            ));
                            draft.new_attr_name.clear();
                            draft.new_attr_type.clear();
                            draft.new_attr_value.clear();
                            draft.adding_attr = false;
                        }
                    });
                }
            },
        );
        if add_attr_clicked {
            draft.adding_attr = !draft.adding_attr;
        }

        // --- Card: Ports ---
        ui.add_space(6.0);
        let ports_heading = tr_args(
            locale,
            "insp-ports-heading",
            &[("count", blk.ports.len().into())],
        );
        let mut add_port_clicked = false;
        collapsible_section_card(
            ui,
            palette,
            SectionCardHeader {
                id_salt: "insp_card_ports",
                title: &ports_heading,
                default_open: !blk.ports.is_empty(),
                force_open: draft.adding_port,
                count: Some(blk.ports.len()),
                summary_pills: &[],
            },
            |ui| {
                if mini_icon_button(
                    ui,
                    UiIcon::Plus,
                    Some(palette.accent),
                    tr(locale, TextKey::InspAddPort),
                    palette,
                )
                .clicked()
                {
                    add_port_clicked = true;
                }
            },
            |ui| {
                let pnode = blk
                    .node_key
                    .as_ref()
                    .and_then(|k| active_layout.and_then(|l| l.nodes.get(k)));
                for port in &blk.ports {
                    let positioned =
                        pnode.and_then(|pn| pn.ports.iter().find(|pp| pp.name == port.name));
                    let cur_side = positioned.map(|pp| pp.side);
                    let cur_off = positioned.map(|pp| pp.offset).unwrap_or(0.5);
                    let port_col = if port.is_conjugated {
                        palette.port_conjugated
                    } else {
                        palette.port_normal
                    };

                    ui.push_id(&port.name, |ui| {
                        sub_card(ui, palette, |ui| {
                            ui.horizontal(|ui| {
                                let sig = match port.type_name.as_deref() {
                                    Some(tn) if port.is_conjugated => {
                                        format!("{} : ~{tn}", port.name)
                                    }
                                    Some(tn) => format!("{} : {tn}", port.name),
                                    None => format!("{} ({:?})", port.name, port.direction),
                                };
                                pill_badge(
                                    ui,
                                    if port.is_conjugated { "~" } else { "●" },
                                    port_col,
                                    port_col.gamma_multiply(0.16),
                                );
                                ui.label(
                                    RichText::new(sig)
                                        .monospace()
                                        .strong()
                                        .color(palette.text_primary),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if mini_icon_button(
                                            ui,
                                            UiIcon::Trash,
                                            Some(palette.danger),
                                            tr(locale, TextKey::CanvasPortDelete),
                                            palette,
                                        )
                                        .clicked()
                                        {
                                            *action = Some(InspectorAction::ApplyCommand(
                                                SyssurCommand::DeleteElement {
                                                    file: info.source_file.clone(),
                                                    kind_hint: Some("port".to_string()),
                                                    name: port.name.clone(),
                                                },
                                            ));
                                        }
                                        if ui
                                            .selectable_label(port.is_conjugated, "~")
                                            .on_hover_text(tr(
                                                locale,
                                                TextKey::CanvasPortToggleConj,
                                            ))
                                            .clicked()
                                        {
                                            *action = Some(InspectorAction::ApplyCommand(
                                                SyssurCommand::TogglePortConjugation {
                                                    file: port.decl_file.clone(),
                                                    owner_name: port.decl_owner.clone(),
                                                    port_name: port.name.clone(),
                                                },
                                            ));
                                        }
                                    },
                                );
                            });

                            ui.add_space(4.0);
                            property_row(
                                ui,
                                64.0,
                                tr(locale, TextKey::CanvasPortDirection),
                                palette,
                                |ui| {
                                    ui.horizontal(|ui| {
                                        let mut cur_dir = port.direction;
                                        if let Some(d) = segmented_tabs(
                                            ui,
                                            &mut cur_dir,
                                            &[
                                                (PortDirection::In, "in", None),
                                                (PortDirection::Out, "out", None),
                                                (PortDirection::InOut, "inout", None),
                                            ],
                                            palette,
                                        ) {
                                            let kw = match d {
                                                PortDirection::In => "in",
                                                PortDirection::Out => "out",
                                                PortDirection::InOut => "inout",
                                            };
                                            *action = Some(InspectorAction::ApplyCommand(
                                                SyssurCommand::SetDirection {
                                                    file: port.decl_file.clone(),
                                                    owner_name: port.decl_owner.clone(),
                                                    element_name: port.name.clone(),
                                                    direction: Some(kw.to_string()),
                                                },
                                            ));
                                        }
                                        if port.explicit_direction.is_some()
                                            && port.type_name.is_some()
                                            && mini_icon_button(
                                                ui,
                                                UiIcon::Reset,
                                                None,
                                                tr(locale, TextKey::CanvasPortInherit),
                                                palette,
                                            )
                                            .clicked()
                                        {
                                            *action = Some(InspectorAction::ApplyCommand(
                                                SyssurCommand::SetDirection {
                                                    file: port.decl_file.clone(),
                                                    owner_name: port.decl_owner.clone(),
                                                    element_name: port.name.clone(),
                                                    direction: None,
                                                },
                                            ));
                                        }
                                    });
                                },
                            );

                            if let Some(ref nk) = blk.node_key {
                                let mut sel_side = cur_side;
                                let tip_t = tr(locale, TextKey::CanvasPortTop);
                                let tip_r = tr(locale, TextKey::CanvasPortRight);
                                let tip_b = tr(locale, TextKey::CanvasPortBottom);
                                let tip_l = tr(locale, TextKey::CanvasPortLeft);
                                let tip_a = tr(locale, TextKey::CanvasPortReset);
                                property_row(
                                    ui,
                                    64.0,
                                    tr(locale, TextKey::InspBorderSide),
                                    palette,
                                    |ui| {
                                        if let Some(chosen) = segmented_tabs(
                                            ui,
                                            &mut sel_side,
                                            &[
                                                (Some(PortSide::Top), "T", Some(tip_t)),
                                                (Some(PortSide::Right), "R", Some(tip_r)),
                                                (Some(PortSide::Bottom), "B", Some(tip_b)),
                                                (Some(PortSide::Left), "L", Some(tip_l)),
                                                (None, "Auto", Some(tip_a)),
                                            ],
                                            palette,
                                        ) {
                                            *action = Some(InspectorAction::MovePort {
                                                node_key: nk.clone(),
                                                port_name: port.name.clone(),
                                                placement: chosen.map(|side| PortPlacement {
                                                    side,
                                                    offset: cur_off,
                                                }),
                                            });
                                        }
                                    },
                                );
                            }
                        });
                    });
                    ui.add_space(4.0);
                }

                if draft.adding_port {
                    sub_card(ui, palette, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(tr(locale, TextKey::InspAddPort))
                                    .small()
                                    .strong()
                                    .color(palette.accent),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if mini_icon_button(
                                        ui,
                                        UiIcon::Reset,
                                        None,
                                        tr(locale, TextKey::InspRevert),
                                        palette,
                                    )
                                    .clicked()
                                    {
                                        draft.adding_port = false;
                                        draft.new_port_name.clear();
                                        draft.new_port_type.clear();
                                    }
                                },
                            );
                        });
                        let w = ((ui.available_width() - 6.0) * 0.5).max(70.0);
                        let mut submit = false;
                        ui.horizontal(|ui| {
                            let r1 = ui.add_sized(
                                egui::vec2(w, 22.0),
                                TextEdit::singleline(&mut draft.new_port_name)
                                    .hint_text("portName"),
                            );
                            let r2 = ui.add_sized(
                                egui::vec2(w, 22.0),
                                TextEdit::singleline(&mut draft.new_port_type).hint_text("PortDef"),
                            );
                            if (r1.has_focus() || r2.has_focus())
                                && ui.input(|i| i.key_pressed(Key::Enter))
                            {
                                submit = true;
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut draft.new_port_conjugated, "~ conjugated");
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.small_button(tr(locale, TextKey::InspAdd)).clicked() {
                                        submit = true;
                                    }
                                },
                            );
                        });
                        if submit && !draft.new_port_name.trim().is_empty() {
                            let pdef = if draft.new_port_type.trim().is_empty() {
                                "Port".to_string()
                            } else {
                                draft.new_port_type.trim().to_string()
                            };
                            *action =
                                Some(InspectorAction::ApplyCommand(SyssurCommand::CreatePort {
                                    file: info.source_file.clone(),
                                    owner_def: blk.owner_name.clone(),
                                    name: draft.new_port_name.trim().to_string(),
                                    port_def: pdef,
                                    conjugated: draft.new_port_conjugated,
                                }));
                            draft.new_port_name.clear();
                            draft.adding_port = false;
                        }
                    });
                }
            },
        );
        if add_port_clicked {
            draft.adding_port = !draft.adding_port;
        }
    }
}
