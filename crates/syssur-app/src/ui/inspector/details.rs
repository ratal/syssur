use super::resolve::ResolvedDetails;
use super::view_editor::render_view_editor;
use super::{wrapped_label, InspectorAction, InspectorDraft};
use crate::i18n::{tr, tr_args, Locale, TextKey};
use crate::ui::theme::ThemePalette;
use crate::views::annotations_for_element;
use egui::{CornerRadius, RichText, Stroke, TextEdit, Ui};
use syssur_cmd::SyssurCommand;
use syssur_lang::units::parse_quantity_to_si_hint;
use syssur_layout::{LayoutOutput, PortPlacement, PortSide};
use syssur_model::{DefinitionGraph, ElementId, PortDirection};

pub(super) fn render_element_details(
    ui: &mut Ui,
    resolved: Option<ResolvedDetails>,
    draft: &mut InspectorDraft,
    graph: &DefinitionGraph,
    active_layout: Option<&LayoutOutput>,
    panel_w: f32,
    locale: Locale,
) -> Option<InspectorAction> {
    let Some(info) = resolved else {
        ui.scope(|ui| {
            ui.set_max_width((panel_w - 16.0).max(160.0));
            wrapped_label(ui, RichText::new(tr(locale, TextKey::DetailsSelectHint)).weak());
        });
        return None;
    };
    let mut action = None;

    if draft.synced_key != info.key {
        draft.synced_key = info.key.clone();
        draft.name = info.short_name.clone();
        draft.short_id = info.short_id.clone().unwrap_or_default();
        draft.doc = info.doc.clone().unwrap_or_default();
        draft.type_name = info.type_name.clone().unwrap_or_default();
        draft.multiplicity = info
            .multiplicity
            .map(|m| m.to_string())
            .unwrap_or_default();
        draft.value_expr = info.modifiers.value_expr.clone().unwrap_or_default();
        draft.attr_drafts.clear();
        if let Some(ref blk) = info.block_editor {
            draft.specializes = blk.specializes.clone();
            for (attr, _) in &blk.attributes {
                draft.attr_drafts.insert(
                    attr.name.clone(),
                    (
                        attr.name.clone(),
                        attr.type_name.clone().unwrap_or_default(),
                        attr.value_expr.clone().unwrap_or_default(),
                    ),
                );
            }
        } else {
            draft.specializes.clear();
        }
        if let Some(view) = graph.views.get(&ElementId::new(&info.qualified_name)) {
            draft.view_base = view
                .base_views
                .first()
                .map(|b| b.as_str().to_string())
                .unwrap_or_default();
            draft.view_rendering = view.rendering.clone().unwrap_or_default();
        } else {
            draft.view_base.clear();
            draft.view_rendering.clear();
        }
        draft.new_expose.clear();
        draft.new_filter.clear();
        draft.new_viewpoint.clear();
    }

    let palette = ThemePalette::from_visuals(ui.visuals());

    // Sticky Element Header Card
    egui::Frame::NONE
        .fill(palette.elevated_bg)
        .stroke(Stroke::new(1.0, palette.border_hairline))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(&info.kind_label)
                        .small()
                        .strong()
                        .color(palette.accent),
                );
                if info.supports_def_usage {
                    if ui.small_button("Def <-> Usage").clicked() {
                        action =
                            Some(InspectorAction::ApplyCommand(SyssurCommand::ToggleDefUsage {
                                file: info.source_file.clone(),
                                element_name: info.short_name.clone(),
                            }));
                    }
                }
            });
            ui.label(
                RichText::new(&info.short_name)
                    .size(15.0)
                    .strong()
                    .color(palette.text_primary),
            );
            wrapped_label(
                ui,
                RichText::new(&info.qualified_name)
                    .small()
                    .monospace()
                    .color(palette.text_muted),
            );
            if let Some(ref origin) = info.origin_label {
                wrapped_label(ui, RichText::new(origin).small().weak());
            }
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if !info.source_file.is_empty()
                    && ui.small_button(tr(locale, TextKey::OpenInCode)).clicked()
                {
                    action = Some(match info.source_span {
                        Some((start, end)) => InspectorAction::JumpToSpan {
                            file: info.source_file.clone(),
                            start,
                            end,
                        },
                        None => InspectorAction::JumpToCode(info.source_file.clone()),
                    });
                }
                if ui.small_button(tr(locale, TextKey::InspCopyId)).clicked() {
                    ui.ctx().copy_text(info.qualified_name.clone());
                }
                if ui
                    .small_button(
                        RichText::new(tr(locale, TextKey::DeleteElement)).color(palette.danger),
                    )
                    .clicked()
                {
                    action = Some(InspectorAction::ApplyCommand(SyssurCommand::DeleteElement {
                        file: info.source_file.clone(),
                        kind_hint: info.kind_hint.clone(),
                        name: info.short_name.clone(),
                    }));
                }
            });
        });
    ui.add_space(6.0);

    // Name (auto-commit on Enter or focus lost when edited)
    ui.label(RichText::new(tr(locale, TextKey::FieldName)).strong());
    ui.horizontal(|ui| {
        let resp = ui.add(
            TextEdit::singleline(&mut draft.name)
                .desired_width((panel_w - 86.0).max(80.0)),
        );
        let commit = ui.button(tr(locale, TextKey::Apply)).clicked() || resp.lost_focus();
        if commit
            && !draft.name.trim().is_empty()
            && draft.name.trim() != info.short_name
        {
            action = Some(InspectorAction::ApplyCommand(SyssurCommand::RenameElement {
                file: info.source_file.clone(),
                old_name: info.short_name.clone(),
                new_name: draft.name.trim().to_string(),
            }));
        }
    });

    // Short Name / ID
    if info.supports_short_id {
        ui.add_space(4.0);
        ui.label(RichText::new(tr(locale, TextKey::FieldShortId)).strong());
        ui.horizontal(|ui| {
            let resp = ui.add(
                TextEdit::singleline(&mut draft.short_id)
                    .desired_width((panel_w - 86.0).max(80.0)),
            );
            let cur_sid = info.short_id.as_deref().unwrap_or("");
            let commit = ui.button(tr(locale, TextKey::Apply)).clicked()
                || (resp.lost_focus() && draft.short_id.trim() != cur_sid);
            if commit && draft.short_id.trim() != cur_sid {
                action = Some(InspectorAction::ApplyCommand(
                    SyssurCommand::UpdateElementShortId {
                        file: info.source_file.clone(),
                        element_name: info.short_name.clone(),
                        new_short_id: draft.short_id.trim().to_string(),
                    },
                ));
            }
        });
    }

    // Type & Multiplicity
    if info.supports_type {
        ui.add_space(4.0);
        ui.label(RichText::new(tr(locale, TextKey::FieldType)).strong());
        let type_resp = ui.add(
            TextEdit::singleline(&mut draft.type_name)
                .desired_width((panel_w - 18.0).max(120.0)),
        );
        ui.label(RichText::new(tr(locale, TextKey::FieldMultiplicity)).strong());
        ui.horizontal(|ui| {
            let mult_resp = ui.add(TextEdit::singleline(&mut draft.multiplicity).desired_width(72.0));
            let cur_type = info.type_name.as_deref().unwrap_or("");
            let cur_mult = info.multiplicity.map(|m| m.to_string()).unwrap_or_default();
            let changed = draft.type_name.trim() != cur_type || draft.multiplicity.trim() != cur_mult;
            let commit = ui.button(tr(locale, TextKey::Apply)).clicked()
                || ((type_resp.lost_focus() || mult_resp.lost_focus()) && changed);
            if commit && changed {
                let mult = draft.multiplicity.trim().parse::<u32>().ok();
                action = Some(InspectorAction::ApplyCommand(
                    SyssurCommand::UpdatePartUsageType {
                        file: info.source_file.clone(),
                        part_name: info.short_name.clone(),
                        new_type: draft.type_name.trim().to_string(),
                        multiplicity: mult,
                    },
                ));
            }
        });
    }

    // Feature Value (= expr)
    if info.supports_modifiers {
        ui.add_space(4.0);
        ui.label(RichText::new(tr(locale, TextKey::InspValueExpr)).strong());
        ui.horizontal(|ui| {
            let resp = ui.add(
                TextEdit::singleline(&mut draft.value_expr)
                    .desired_width((panel_w - 86.0).max(80.0)),
            );
            let cur_val = info.modifiers.value_expr.as_deref().unwrap_or("");
            let changed = draft.value_expr != cur_val;
            let commit =
                ui.button(tr(locale, TextKey::Apply)).clicked() || (resp.lost_focus() && changed);
            if commit && changed {
                action = Some(InspectorAction::ApplyCommand(
                    SyssurCommand::SetFeatureValue {
                        file: info.source_file.clone(),
                        element_name: info.short_name.clone(),
                        value_expr: draft.value_expr.clone(),
                    },
                ));
            }
        });
        if let Some(si_hint) = parse_quantity_to_si_hint(&draft.value_expr) {
            ui.label(
                RichText::new(tr_args(
                    locale,
                    "insp-si-equivalent",
                    &[("si", si_hint.into())],
                ))
                .small()
                .color(palette.info),
            );
        }
    }

    // Clause 7 Modifiers, Visibility & Direction
    if info.supports_modifiers {
        ui.add_space(4.0);
        ui.collapsing(tr(locale, TextKey::InspModifiersSection), |ui| {
            ui.horizontal(|ui| {
                ui.label(tr(locale, TextKey::InspVisibility));
                let cur_vis = info.modifiers.visibility.as_deref().unwrap_or("default");
                for (key_lbl, vis_id, val) in [
                    (tr(locale, TextKey::InspDefault), "default", None),
                    ("public", "public", Some("public")),
                    ("private", "private", Some("private")),
                    ("protected", "protected", Some("protected")),
                ] {
                    if ui.selectable_label(cur_vis == vis_id, key_lbl).clicked() {
                        action = Some(InspectorAction::ApplyCommand(SyssurCommand::SetVisibility {
                            file: info.source_file.clone(),
                            element_name: info.short_name.clone(),
                            visibility: val.map(str::to_string),
                        }));
                    }
                }
            });

            if !info
                .kind_hint
                .as_deref()
                .is_some_and(|k| k.ends_with(" def"))
            {
                ui.horizontal(|ui| {
                    ui.label(tr(locale, TextKey::InspDirection));
                    for (btn_lbl, kw, dir_opt) in [
                        (tr(locale, TextKey::InspNone), "none", None),
                        ("in", "in", Some(PortDirection::In)),
                        ("out", "out", Some(PortDirection::Out)),
                        ("inout", "inout", Some(PortDirection::InOut)),
                    ] {
                        if ui
                            .selectable_label(info.modifiers.direction == dir_opt, btn_lbl)
                            .clicked()
                        {
                            action = Some(InspectorAction::ApplyCommand(
                                SyssurCommand::SetDirection {
                                    file: info.source_file.clone(),
                                    owner_name: None,
                                    element_name: info.short_name.clone(),
                                    direction: dir_opt.map(|_| kw.to_string()),
                                },
                            ));
                        }
                    }
                });
            }

            ui.horizontal_wrapped(|ui| {
                for (kw, active) in [
                    ("abstract", info.modifiers.is_abstract),
                    ("variation", info.modifiers.is_variation),
                    ("variant", info.modifiers.is_variant),
                    ("individual", info.modifiers.is_individual),
                    ("ref", info.modifiers.is_ref),
                    ("derived", info.modifiers.is_derived),
                    ("constant", info.modifiers.is_constant),
                    ("parallel", info.modifiers.is_parallel),
                ] {
                    if ui.selectable_label(active, kw).clicked() {
                        action = Some(InspectorAction::ApplyCommand(
                            SyssurCommand::ToggleModifier {
                                file: info.source_file.clone(),
                                element_name: info.short_name.clone(),
                                modifier: kw.to_string(),
                            },
                        ));
                    }
                }
            });
        });
    }

    // Documentation / Requirement text
    if info.supports_doc {
        ui.add_space(4.0);
        ui.label(RichText::new(tr(locale, TextKey::FieldDoc)).strong());
        ui.add_sized(
            [(panel_w - 18.0).max(120.0), 82.0],
            TextEdit::multiline(&mut draft.doc),
        );
        if ui.button(tr(locale, TextKey::Apply)).clicked() {
            action = Some(InspectorAction::ApplyCommand(
                SyssurCommand::UpdateElementDoc {
                    file: info.source_file.clone(),
                    element_name: info.short_name.clone(),
                    new_doc: draft.doc.clone(),
                },
            ));
        }
    }

    // Block Properties, Attributes, Specialization & Port Repositioning
    if let Some(ref blk) = info.block_editor {
        if blk.is_part_def {
            ui.add_space(4.0);
            ui.label(RichText::new(tr(locale, TextKey::InspSpecializes)).strong());
            ui.horizontal(|ui| {
                let resp = ui.add(
                    TextEdit::singleline(&mut draft.specializes)
                        .hint_text("BasePartDef")
                        .desired_width((panel_w - 86.0).max(80.0)),
                );
                let changed = draft.specializes != blk.specializes;
                let commit = ui.button(tr(locale, TextKey::Apply)).clicked()
                    || (resp.lost_focus() && changed);
                if commit && changed {
                    action = Some(InspectorAction::ApplyCommand(
                        SyssurCommand::UpdatePartDefSpecializes {
                            file: info.source_file.clone(),
                            def_name: blk.owner_name.clone(),
                            specializes: draft.specializes.clone(),
                        },
                    ));
                }
            });
        }

        ui.add_space(4.0);
        let attrs_heading = tr_args(
            locale,
            "insp-attributes-heading",
            &[("count", blk.attributes.len().into())],
        );
        egui::CollapsingHeader::new(attrs_heading)
            .default_open(true)
            .show(ui, |ui| {
                for (attr, is_inherited) in &blk.attributes {
                    let entry = draft
                        .attr_drafts
                        .entry(attr.name.clone())
                        .or_insert_with(|| {
                            (
                                attr.name.clone(),
                                attr.type_name.clone().unwrap_or_default(),
                                attr.value_expr.clone().unwrap_or_default(),
                            )
                        });
                    ui.push_id(&attr.name, |ui| {
                        ui.horizontal(|ui| {
                            if *is_inherited {
                                ui.label(RichText::new("^").small().color(palette.info));
                            }
                            ui.add(TextEdit::singleline(&mut entry.0).desired_width(72.0).hint_text("name"));
                            ui.label(":");
                            ui.add(TextEdit::singleline(&mut entry.1).desired_width(64.0).hint_text("Type"));
                            ui.label("=");
                            ui.add(TextEdit::singleline(&mut entry.2).desired_width(64.0).hint_text("val"));
                            if ui.small_button(tr(locale, TextKey::Apply)).clicked()
                                && !entry.0.trim().is_empty()
                            {
                                action = Some(InspectorAction::ApplyCommand(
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
                            if !*is_inherited
                                && ui
                                    .small_button(RichText::new("×").color(palette.danger))
                                    .clicked()
                            {
                                action = Some(InspectorAction::ApplyCommand(
                                    SyssurCommand::DeleteAttribute {
                                        file: info.source_file.clone(),
                                        owner_name: blk.owner_name.clone(),
                                        attr_name: attr.name.clone(),
                                    },
                                ));
                            }
                        });
                        if let Some(si_hint) = parse_quantity_to_si_hint(&entry.2) {
                            ui.label(
                                RichText::new(format!("  SI: {si_hint}"))
                                    .small()
                                    .color(palette.info),
                            );
                        }
                    });
                }

                ui.separator();
                ui.horizontal(|ui| {
                    ui.add(TextEdit::singleline(&mut draft.new_attr_name).desired_width(72.0).hint_text("newAttr"));
                    ui.add(TextEdit::singleline(&mut draft.new_attr_type).desired_width(64.0).hint_text("Real"));
                    ui.add(TextEdit::singleline(&mut draft.new_attr_value).desired_width(56.0).hint_text("0.0"));
                    if ui.small_button(tr(locale, TextKey::InspAdd)).clicked()
                        && !draft.new_attr_name.trim().is_empty()
                    {
                        action = Some(InspectorAction::ApplyCommand(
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
                    }
                });
            });

        ui.add_space(4.0);
        let ports_heading = tr_args(
            locale,
            "insp-ports-heading",
            &[("count", blk.ports.len().into())],
        );
        egui::CollapsingHeader::new(ports_heading)
            .default_open(!blk.ports.is_empty())
            .show(ui, |ui| {
                let pnode = blk
                    .node_key
                    .as_ref()
                    .and_then(|k| active_layout.and_then(|l| l.nodes.get(k)));
                for port in &blk.ports {
                    let positioned = pnode.and_then(|pn| pn.ports.iter().find(|pp| pp.name == port.name));
                    let cur_side = positioned.map(|pp| pp.side).unwrap_or(PortSide::Right);
                    let cur_off = positioned.map(|pp| pp.offset).unwrap_or(0.5);

                    ui.push_id(&port.name, |ui| {
                        ui.horizontal(|ui| {
                            let title = match port.type_name.as_deref() {
                                Some(tn) if port.is_conjugated => format!("{} : ~{tn}", port.name),
                                Some(tn) => format!("{} : {tn}", port.name),
                                None => format!("{} ({:?})", port.name, port.direction),
                            };
                            ui.label(RichText::new(title).monospace());
                            for (lbl, dir) in [
                                ("in", PortDirection::In),
                                ("out", PortDirection::Out),
                                ("inout", PortDirection::InOut),
                            ] {
                                let active = port.direction == dir;
                                if ui.selectable_label(active, lbl).clicked() {
                                    action = Some(InspectorAction::ApplyCommand(
                                        SyssurCommand::SetDirection {
                                            file: port.decl_file.clone(),
                                            owner_name: port.decl_owner.clone(),
                                            element_name: port.name.clone(),
                                            direction: Some(lbl.to_string()),
                                        },
                                    ));
                                }
                            }
                            if port.explicit_direction.is_some() && port.type_name.is_some() {
                                if ui
                                    .small_button("↺")
                                    .on_hover_text(tr(locale, TextKey::CanvasPortInherit))
                                    .clicked()
                                {
                                    action = Some(InspectorAction::ApplyCommand(
                                        SyssurCommand::SetDirection {
                                            file: port.decl_file.clone(),
                                            owner_name: port.decl_owner.clone(),
                                            element_name: port.name.clone(),
                                            direction: None,
                                        },
                                    ));
                                }
                            }
                            if ui
                                .small_button("~")
                                .on_hover_text(tr(locale, TextKey::CanvasPortToggleConj))
                                .clicked()
                            {
                                action = Some(InspectorAction::ApplyCommand(
                                    SyssurCommand::TogglePortConjugation {
                                        file: port.decl_file.clone(),
                                        owner_name: port.decl_owner.clone(),
                                        port_name: port.name.clone(),
                                    },
                                ));
                            }
                            if ui
                                .small_button(RichText::new("×").color(palette.danger))
                                .on_hover_text(tr(locale, TextKey::CanvasPortDelete))
                                .clicked()
                            {
                                action = Some(InspectorAction::ApplyCommand(
                                    SyssurCommand::DeleteElement {
                                        file: info.source_file.clone(),
                                        kind_hint: Some("port".to_string()),
                                        name: port.name.clone(),
                                    },
                                ));
                            }
                        });

                        if let Some(ref nk) = blk.node_key {
                            ui.horizontal(|ui| {
                                for (lbl, side) in [
                                    ("T", PortSide::Top),
                                    ("R", PortSide::Right),
                                    ("B", PortSide::Bottom),
                                    ("L", PortSide::Left),
                                ] {
                                    if ui.selectable_label(cur_side == side, lbl).clicked() {
                                        action = Some(InspectorAction::MovePort {
                                            node_key: nk.clone(),
                                            port_name: port.name.clone(),
                                            placement: Some(PortPlacement {
                                                side,
                                                offset: cur_off,
                                            }),
                                        });
                                    }
                                }
                                if ui.small_button("Auto").clicked() {
                                    action = Some(InspectorAction::MovePort {
                                        node_key: nk.clone(),
                                        port_name: port.name.clone(),
                                        placement: None,
                                    });
                                }
                            });
                        }
                    });
                }

                ui.separator();
                ui.horizontal(|ui| {
                    ui.add(TextEdit::singleline(&mut draft.new_port_name).desired_width(72.0).hint_text("portName"));
                    ui.add(TextEdit::singleline(&mut draft.new_port_type).desired_width(68.0).hint_text("PortDef"));
                    ui.checkbox(&mut draft.new_port_conjugated, "~");
                    if ui.small_button(tr(locale, TextKey::InspAdd)).clicked()
                        && !draft.new_port_name.trim().is_empty()
                    {
                        let pdef = if draft.new_port_type.trim().is_empty() {
                            "Port".to_string()
                        } else {
                            draft.new_port_type.trim().to_string()
                        };
                        action = Some(InspectorAction::ApplyCommand(SyssurCommand::CreatePort {
                            file: info.source_file.clone(),
                            owner_def: blk.owner_name.clone(),
                            name: draft.new_port_name.trim().to_string(),
                            port_def: pdef,
                            conjugated: draft.new_port_conjugated,
                        }));
                        draft.new_port_name.clear();
                    }
                });
            });
    }

    // Chapter 9 Model Library Metadata, Package Library Status, Geometry & Trade Study Info
    let elem_id = ElementId::new(&info.qualified_name);
    if let Some(pkg) = graph.packages.get(&elem_id) {
        ui.separator();
        ui.label(
            RichText::new(format!("{} {}", pkg.stereotype(), pkg.name))
                .strong()
                .color(palette.info),
        );
        ui.horizontal_wrapped(|ui| {
            if ui
                .selectable_label(pkg.is_library, "library")
                .clicked()
            {
                action = Some(InspectorAction::ApplyCommand(
                    SyssurCommand::ToggleModifier {
                        file: info.source_file.clone(),
                        element_name: pkg.name.clone(),
                        modifier: "library".to_string(),
                    },
                ));
            }
            if ui
                .selectable_label(pkg.is_standard, "standard")
                .clicked()
            {
                action = Some(InspectorAction::ApplyCommand(
                    SyssurCommand::ToggleModifier {
                        file: info.source_file.clone(),
                        element_name: pkg.name.clone(),
                        modifier: "standard".to_string(),
                    },
                ));
            }
        });
        if !pkg.filtered_members.is_empty() {
            egui::CollapsingHeader::new(format!(
                "Filtered Members ({})",
                pkg.filtered_members.len()
            ))
            .default_open(true)
            .show(ui, |ui| {
                for mid in &pkg.filtered_members {
                    wrapped_label(ui, format!("  • {mid}"));
                }
            });
        }
    }

    if let Some(view) = graph.views.get(&elem_id) {
        if let Some(view_act) = render_view_editor(ui, view, draft, graph, locale, &palette) {
            action = Some(view_act);
        }
    }

    if let Some(st) = graph.resolve_state(&elem_id) {
        if st.is_parallel
            || st.entry_action.is_some()
            || st.do_action.is_some()
            || st.exit_action.is_some()
        {
            ui.separator();
            if st.is_parallel {
                ui.label(
                    RichText::new("parallel state")
                        .strong()
                        .color(palette.accent),
                );
            }
            if let Some(ref e) = st.entry_action {
                wrapped_label(ui, format!("entry / {e}"));
            }
            if let Some(ref d) = st.do_action {
                wrapped_label(ui, format!("do / {d}"));
            }
            if let Some(ref x) = st.exit_action {
                wrapped_label(ui, format!("exit / {x}"));
            }
        }
    }

    if let Some(act) = graph.resolve_action(&elem_id) {
        if act.detail.is_some() || act.return_param.is_some() {
            ui.separator();
            if let Some(ref d) = act.detail {
                wrapped_label(ui, format!("do: {d}"));
            }
            if let Some(ref r) = act.return_param {
                wrapped_label(ui, format!("return: {r}"));
            }
        }
    }

    if let Some(req) = graph.resolve_requirement(&elem_id) {
        if !req.assume_constraints.is_empty()
            || !req.require_constraints.is_empty()
            || !req.actors.is_empty()
            || !req.stakeholders.is_empty()
            || !req.framed_concerns.is_empty()
        {
            ui.separator();
            for a in &req.actors {
                wrapped_label(ui, format!("actor {a}"));
            }
            for s in &req.stakeholders {
                wrapped_label(ui, format!("stakeholder {s}"));
            }
            for c in &req.assume_constraints {
                wrapped_label(ui, c.clone());
            }
            for c in &req.require_constraints {
                wrapped_label(ui, c.clone());
            }
            for fc in &req.framed_concerns {
                wrapped_label(ui, format!("frame {}", fc.short_name()));
            }
        }
    }

    if let Some(pd) = graph.resolve_part_def(&elem_id) {
        if !pd.owned_features.is_empty() {
            ui.separator();
            let heading = tr_args(
                locale,
                "insp-owned-features",
                &[("count", pd.owned_features.len().into())],
            );
            egui::CollapsingHeader::new(heading)
                .default_open(true)
                .show(ui, |ui| {
                    for feat in &pd.owned_features {
                        wrapped_label(ui, format!("  • {feat}"));
                    }
                });
        }
    }

    if let Some(pdef) = graph.resolve_port_def(&elem_id) {
        if !pdef.features.is_empty() {
            ui.separator();
            let heading = tr_args(
                locale,
                "insp-port-features",
                &[("count", pdef.features.len().into())],
            );
            egui::CollapsingHeader::new(heading)
                .default_open(true)
                .show(ui, |ui| {
                    for feat in &pdef.features {
                        wrapped_label(ui, format!("  • {feat}"));
                    }
                });
        }
    }

    if let Some(elem) = graph.generic_elements.get(&elem_id) {
        if !elem.members.is_empty() || elem.result_expr.is_some() {
            ui.separator();
            for m in &elem.members {
                wrapped_label(ui, format!("  • {m}"));
            }
            if let Some(ref res) = elem.result_expr {
                wrapped_label(
                    ui,
                    tr_args(locale, "insp-result", &[("value", res.as_str().into())]),
                );
            }
        }
        if !elem.annotated_elements.is_empty() {
            ui.separator();
            let targets: Vec<_> = elem
                .annotated_elements
                .iter()
                .map(|t| t.as_str())
                .collect();
            let joined = targets.join(", ");
            wrapped_label(
                ui,
                tr_args(locale, "insp-about", &[("value", joined.as_str().into())]),
            );
        }
        if let Some(sm) = graph.semantic_metadata_defs.get(&elem_id) {
            if sm.base_type.is_some() || !sm.annotated_element_types.is_empty() {
                ui.separator();
                if let Some(ref bt) = sm.base_type {
                    wrapped_label(ui, format!("SemanticMetadata baseType: {bt}"));
                }
                if !sm.annotated_element_types.is_empty() {
                    wrapped_label(
                        ui,
                        format!("annotatedElement: {}", sm.annotated_element_types.join(", ")),
                    );
                }
            }
        }
        let keywords: Vec<&str> = if !elem.custom_keywords.is_empty() {
            elem.custom_keywords.iter().map(String::as_str).collect()
        } else if let Some(ref kw) = elem.custom_keyword {
            vec![kw.as_str()]
        } else {
            Vec::new()
        };
        if !keywords.is_empty() {
            ui.separator();
            let kw_line = keywords
                .iter()
                .map(|k| format!("#{k}"))
                .collect::<Vec<_>>()
                .join(" ");
            ui.label(
                RichText::new(tr_args(
                    locale,
                    "insp-user-keyword",
                    &[("value", kw_line.as_str().into())],
                ))
                .strong()
                .color(palette.accent),
            );
            for kw in keywords {
                if let Some(sm) = graph.semantic_metadata_defs.values().find(|d| {
                    d.name.eq_ignore_ascii_case(kw)
                        || d.short_name
                            .as_deref()
                            .is_some_and(|s| s.eq_ignore_ascii_case(kw))
                }) {
                    if let Some(ref bt) = sm.base_type {
                        wrapped_label(ui, format!("SemanticMetadata baseType (#{kw}): {bt}"));
                    }
                    if !sm.annotated_element_types.is_empty() {
                        wrapped_label(
                            ui,
                            format!(
                                "annotatedElement (#{kw}): {}",
                                sm.annotated_element_types.join(", ")
                            ),
                        );
                    }
                }
            }
        }
    }

    let anns = annotations_for_element(graph, &elem_id);
    if !anns.is_empty() {
        ui.separator();
        let heading = tr_args(
            locale,
            "insp-domain-metadata",
            &[("count", anns.len().into())],
        );
        egui::CollapsingHeader::new(heading)
            .default_open(true)
            .show(ui, |ui| {
                for ann in anns {
                    let prefix_sym = if ann.is_prefix { "#" } else { "@" };
                    ui.label(
                        RichText::new(format!("{prefix_sym}{}", ann.metaclass))
                            .strong()
                            .color(palette.warning),
                    );
                    for (k, v) in &ann.properties {
                        wrapped_label(ui, format!("  {k} = {v}"));
                    }
                }
            });
    }

    let owned_geoms: Vec<_> = graph
        .geometry_items
        .values()
        .filter(|g| g.owner_id == elem_id || g.id == elem_id)
        .collect();
    if !owned_geoms.is_empty() {
        ui.separator();
        let heading = tr_args(
            locale,
            "insp-geometry-items",
            &[("count", owned_geoms.len().into())],
        );
        egui::CollapsingHeader::new(heading)
            .default_open(true)
            .show(ui, |ui| {
                for g in owned_geoms {
                    ui.label(RichText::new(format!("{} ({:?})", g.name, g.shape_kind)).strong());
                    for (dk, dv) in &g.raw_dimensions {
                        let si = parse_quantity_to_si_hint(dv)
                            .map(|s| format!(" ({s})"))
                            .unwrap_or_default();
                        wrapped_label(ui, format!("  {dk} = {dv}{si}"));
                    }
                }
            });
    }

    if let Some(ts) = graph.trade_studies.get(&elem_id) {
        ui.separator();
        let heading = tr_args(
            locale,
            "insp-trade-studies",
            &[("count", ts.alternatives.len().into())],
        );
        egui::CollapsingHeader::new(heading)
            .default_open(true)
            .show(ui, |ui| {
                if let Some(ref obj) = ts.objective {
                    wrapped_label(
                        ui,
                        tr_args(locale, "insp-objective", &[("value", obj.as_str().into())]),
                    );
                }
                for alt in &ts.alternatives {
                    ui.label(RichText::new(&alt.name).strong());
                    for (k, v) in &alt.attributes {
                        wrapped_label(ui, format!("  {k} = {v}"));
                    }
                }
            });
    }

    let alm_links: Vec<_> = graph
        .metadata_annotations
        .iter()
        .filter(|ann| ann.target == elem_id)
        .filter_map(syssur_alm::AlmItemMeta::from_annotation)
        .collect();
    if !alm_links.is_empty() {
        ui.separator();
        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(tr(locale, TextKey::InspAlmLinkHeading)).strong());
            for alm in alm_links {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!("[{}] {}", alm.provider, alm.id))
                            .strong()
                            .color(palette.accent),
                    );
                    if !alm.status.is_empty() {
                        ui.label(RichText::new(&alm.status).small().weak());
                    }
                });
                if !alm.tracker.is_empty() {
                    wrapped_label(
                        ui,
                        format!("{} {}", tr(locale, TextKey::InspAlmTracker), alm.tracker),
                    );
                }
                if !alm.version.is_empty() {
                    wrapped_label(
                        ui,
                        format!("{} {}", tr(locale, TextKey::InspAlmVersion), alm.version),
                    );
                }
                if !alm.url.is_empty() && ui.small_button(tr(locale, TextKey::InspAlmOpenRemote)).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(&alm.url));
                }
            }
        });
    }

    ui.separator();
    ui.scope(|ui| {
        ui.set_max_width((panel_w - 16.0).max(160.0));
        wrapped_label(
            ui,
            RichText::new(format!(
                "{}: {}",
                tr(locale, TextKey::FieldQualifiedName),
                info.qualified_name
            ))
            .small()
            .weak(),
        );
        if let Some(uuid_str) = graph.element_uuids.get(&elem_id) {
            ui.horizontal(|ui| {
                wrapped_label(
                    ui,
                    RichText::new(format!("UUID: {uuid_str}")).small().weak().monospace(),
                );
                if ui.small_button(tr(locale, TextKey::InspCopyId)).clicked() {
                    ui.ctx().copy_text(uuid_str.clone());
                }
            });
        }
        wrapped_label(
            ui,
            RichText::new(format!(
                "{}: {}",
                tr(locale, TextKey::FieldSourceFile),
                info.source_file
            ))
            .small()
            .weak(),
        );
    });
    ui.horizontal_wrapped(|ui| {
        if !info.source_file.is_empty() && ui.button(tr(locale, TextKey::OpenInCode)).clicked() {
            action = Some(match info.source_span {
                Some((start, end)) => InspectorAction::JumpToSpan {
                    file: info.source_file.clone(),
                    start,
                    end,
                },
                None => InspectorAction::JumpToCode(info.source_file.clone()),
            });
        }
        if ui
            .button(RichText::new(tr(locale, TextKey::DeleteElement)).color(palette.danger))
            .clicked()
        {
            action = Some(InspectorAction::ApplyCommand(SyssurCommand::DeleteElement {
                file: info.source_file.clone(),
                kind_hint: info.kind_hint.clone(),
                name: info.short_name.clone(),
            }));
        }
    });

    action
}
