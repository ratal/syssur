use super::resolve::ResolvedDetails;
use super::view_editor::render_view_editor;
use super::widgets::{
    collapsible_section_card, kind_badge_color, pill_badge, property_row, section_card,
    segmented_tabs, singleline_commit_field, sub_card, subtle_action_pill, SectionCardHeader,
};
use super::{wrapped_label, InspectorAction, InspectorDraft};
use crate::i18n::{tr, tr_args, Locale, TextKey};
use crate::ui::icons::{header_icon_button, mini_icon_button, UiIcon};
use crate::ui::theme::ThemePalette;
use crate::views::annotations_for_element;
use egui::{Color32, CornerRadius, Key, Margin, RichText, ScrollArea, Stroke, TextEdit, Ui};
use syssur_cmd::SyssurCommand;
use syssur_lang::units::parse_quantity_to_si_hint;
use syssur_layout::{LayoutOutput, PortPlacement, PortSide};
use syssur_model::{DefinitionGraph, ElementId, PortDirection};

fn sync_draft_if_needed(
    draft: &mut InspectorDraft,
    info: &ResolvedDetails,
    graph: &DefinitionGraph,
) {
    if draft.synced_key == info.key {
        return;
    }
    draft.synced_key = info.key.clone();
    draft.name = info.short_name.clone();
    draft.short_id = info.short_id.clone().unwrap_or_default();
    draft.doc = info.doc.clone().unwrap_or_default();
    draft.doc_expanded = !draft.doc.is_empty();
    draft.type_name = info.type_name.clone().unwrap_or_default();
    draft.multiplicity = info.multiplicity.map(|m| m.to_string()).unwrap_or_default();
    draft.value_expr = info.modifiers.value_expr.clone().unwrap_or_default();
    draft.attr_drafts.clear();
    draft.editing_attr = None;
    draft.adding_attr = false;
    draft.adding_port = false;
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

pub(super) fn render_element_details(
    ui: &mut Ui,
    resolved: Option<ResolvedDetails>,
    draft: &mut InspectorDraft,
    graph: &DefinitionGraph,
    active_layout: Option<&LayoutOutput>,
    panel_w: f32,
    locale: Locale,
) -> Option<InspectorAction> {
    let palette = ThemePalette::from_visuals(ui.visuals());
    let Some(info) = resolved else {
        ui.add_space(16.0);
        egui::Frame::NONE
            .fill(palette.elevated_bg)
            .stroke(Stroke::new(1.0, palette.border_hairline))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.set_min_width((panel_w - 30.0).max(160.0));
                wrapped_label(
                    ui,
                    RichText::new(tr(locale, TextKey::DetailsSelectHint)).weak(),
                );
            });
        return None;
    };

    sync_draft_if_needed(draft, &info, graph);

    let mut action: Option<InspectorAction> = None;
    let badge_col = kind_badge_color(&info.kind_label, info.kind_hint.as_deref(), &palette);
    let elem_id = ElementId::new(&info.qualified_name);

    // 1. Pinned Full-Width Header Card (fixed above vertical scroll)
    egui::Frame::NONE
        .fill(palette.elevated_bg)
        .stroke(Stroke::new(1.0, palette.border_hairline))
        .corner_radius(CornerRadius::same(7))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_min_width((panel_w - 22.0).max(160.0));
            ui.horizontal(|ui| {
                pill_badge(
                    ui,
                    &info.kind_label.to_uppercase(),
                    badge_col,
                    badge_col.gamma_multiply(0.16),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if header_icon_button(
                        ui,
                        UiIcon::Trash,
                        Some(palette.danger),
                        tr(locale, TextKey::DeleteElement),
                        &palette,
                    )
                    .clicked()
                    {
                        action = Some(InspectorAction::ApplyCommand(
                            SyssurCommand::DeleteElement {
                                file: info.source_file.clone(),
                                kind_hint: info.kind_hint.clone(),
                                name: info.short_name.clone(),
                            },
                        ));
                    }
                    if header_icon_button(
                        ui,
                        UiIcon::Copy,
                        None,
                        tr(locale, TextKey::InspCopyId),
                        &palette,
                    )
                    .clicked()
                    {
                        ui.ctx().copy_text(info.qualified_name.clone());
                    }
                    if !info.source_file.is_empty()
                        && header_icon_button(
                            ui,
                            UiIcon::Code,
                            None,
                            tr(locale, TextKey::OpenInCode),
                            &palette,
                        )
                        .clicked()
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
                    if info.supports_def_usage
                        && header_icon_button(
                            ui,
                            UiIcon::Swap,
                            Some(palette.accent),
                            "Def <-> Usage",
                            &palette,
                        )
                        .clicked()
                    {
                        action = Some(InspectorAction::ApplyCommand(
                            SyssurCommand::ToggleDefUsage {
                                file: info.source_file.clone(),
                                element_name: info.short_name.clone(),
                            },
                        ));
                    }
                });
            });

            ui.add_space(5.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(&info.short_name)
                        .size(15.5)
                        .strong()
                        .color(palette.text_primary),
                );
                if let Some(ref sid) = info.short_id {
                    pill_badge(ui, &format!("<{sid}>"), palette.info, palette.panel_bg);
                }
            });
            ui.add_space(2.0);
            wrapped_label(
                ui,
                RichText::new(info.qualified_name.replace("::", " › "))
                    .small()
                    .monospace()
                    .color(palette.text_muted),
            );
            if !info.source_file.is_empty() {
                ui.add_space(2.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(&info.source_file)
                            .small()
                            .color(palette.text_muted.gamma_multiply(0.85)),
                    )
                    .truncate(),
                )
                .on_hover_text(&info.source_file);
            }
            if let Some(ref origin) = info.origin_label {
                ui.add_space(3.0);
                pill_badge(ui, origin, palette.info, palette.info.gamma_multiply(0.14));
            }
        });
    ui.add_space(6.0);

    // 2. Vertical Scroll Body (Modular Section Cards)
    ScrollArea::vertical()
        .id_salt("inspector_element_body_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // --- Card: Identity ---
            section_card(
                ui,
                &palette,
                tr(locale, TextKey::InspSectionIdentity),
                None,
                |_| {},
                |ui| {
                    property_row(ui, 82.0, tr(locale, TextKey::FieldName), &palette, |ui| {
                        if let Some(new_name) = singleline_commit_field(
                            ui,
                            &mut draft.name,
                            &info.short_name,
                            "name",
                            &palette,
                        ) {
                            if !new_name.is_empty() && new_name != info.short_name {
                                action = Some(InspectorAction::ApplyCommand(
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
                        property_row(
                            ui,
                            82.0,
                            tr(locale, TextKey::FieldShortId),
                            &palette,
                            |ui| {
                                if let Some(new_sid) = singleline_commit_field(
                                    ui,
                                    &mut draft.short_id,
                                    cur_sid,
                                    "REQ-01",
                                    &palette,
                                ) {
                                    if new_sid != cur_sid {
                                        action = Some(InspectorAction::ApplyCommand(
                                            SyssurCommand::UpdateElementShortId {
                                                file: info.source_file.clone(),
                                                element_name: info.short_name.clone(),
                                                new_short_id: new_sid,
                                            },
                                        ));
                                    }
                                }
                            },
                        );
                    }

                    if info.supports_type {
                        let cur_type = info.type_name.as_deref().unwrap_or("");
                        let cur_mult = info.multiplicity.map(|m| m.to_string()).unwrap_or_default();
                        property_row(ui, 82.0, tr(locale, TextKey::FieldType), &palette, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                let dirty = draft.type_name.trim() != cur_type
                                    || draft.multiplicity.trim() != cur_mult;
                                let extra_btns = if dirty { 46.0 } else { 0.0 };
                                let mult_w = 48.0;
                                let type_w =
                                    (ui.available_width() - mult_w - 8.0 - extra_btns).max(60.0);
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
                                        &palette,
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
                                        &palette,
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
                        });
                    }

                    if let Some(ref blk) = info.block_editor {
                        if blk.is_part_def {
                            property_row(
                                ui,
                                82.0,
                                tr(locale, TextKey::InspSpecializes),
                                &palette,
                                |ui| {
                                    if let Some(new_spec) = singleline_commit_field(
                                        ui,
                                        &mut draft.specializes,
                                        &blk.specializes,
                                        "BasePartDef",
                                        &palette,
                                    ) {
                                        if new_spec != blk.specializes {
                                            action = Some(InspectorAction::ApplyCommand(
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
                            &palette,
                            |ui| {
                                if let Some(new_val) = singleline_commit_field(
                                    ui,
                                    &mut draft.value_expr,
                                    cur_val,
                                    "0.0 [unit]",
                                    &palette,
                                ) {
                                    if new_val != cur_val {
                                        action = Some(InspectorAction::ApplyCommand(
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
                            property_row(ui, 82.0, "", &palette, |ui| {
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
                        &palette,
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
                        &palette,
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
                                    &palette,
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
                                    &palette,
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
                                    && ui.input(|i| {
                                        i.modifiers.command && i.key_pressed(Key::Enter)
                                    }))
                                    || resp.lost_focus())
                            {
                                action = Some(InspectorAction::ApplyCommand(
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
                            action = Some(InspectorAction::ApplyCommand(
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
            if let Some(view) = graph.views.get(&elem_id) {
                ui.add_space(6.0);
                if let Some(view_act) = render_view_editor(ui, view, draft, graph, locale, &palette)
                {
                    action = Some(view_act);
                }
            }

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
                    &palette,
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
                            &palette,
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
                            let entry =
                                draft
                                    .attr_drafts
                                    .entry(attr.name.clone())
                                    .or_insert_with(|| {
                                        (
                                            committed_name.clone(),
                                            committed_type.clone(),
                                            committed_val.clone(),
                                        )
                                    });

                            let is_editing =
                                draft.editing_attr.as_deref() == Some(attr.name.as_str());

                            ui.push_id(&attr.name, |ui| {
                                sub_card(ui, &palette, |ui| {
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
                                                        &palette,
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
                                            &palette,
                                            |ui| {
                                                if singleline_commit_field(
                                                    ui,
                                                    &mut entry.0,
                                                    &committed_name,
                                                    "name",
                                                    &palette,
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
                                            &palette,
                                            |ui| {
                                                if singleline_commit_field(
                                                    ui,
                                                    &mut entry.1,
                                                    &committed_type,
                                                    "Real",
                                                    &palette,
                                                )
                                                .is_some()
                                                {
                                                    save_full = true;
                                                }
                                            },
                                        );
                                        property_row(ui, 68.0, "Value", &palette, |ui| {
                                            if singleline_commit_field(
                                                ui,
                                                &mut entry.2,
                                                &committed_val,
                                                "0.0",
                                                &palette,
                                            )
                                            .is_some()
                                            {
                                                save_full = true;
                                            }
                                        });
                                        if save_full && !entry.0.trim().is_empty() {
                                            draft.editing_attr = None;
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
                                                            &palette,
                                                        )
                                                        .clicked()
                                                    {
                                                        action =
                                                            Some(InspectorAction::ApplyCommand(
                                                                SyssurCommand::DeleteAttribute {
                                                                    file: info.source_file.clone(),
                                                                    owner_name: blk
                                                                        .owner_name
                                                                        .clone(),
                                                                    attr_name: attr.name.clone(),
                                                                },
                                                            ));
                                                    }
                                                    if mini_icon_button(
                                                        ui,
                                                        UiIcon::Edit,
                                                        None,
                                                        "Edit name / type / value",
                                                        &palette,
                                                    )
                                                    .clicked()
                                                    {
                                                        draft.editing_attr =
                                                            Some(attr.name.clone());
                                                    }
                                                },
                                            );
                                        });
                                        if let Some(new_val) = singleline_commit_field(
                                            ui,
                                            &mut entry.2,
                                            &committed_val,
                                            "= value (Enter)",
                                            &palette,
                                        ) {
                                            if !entry.0.trim().is_empty() {
                                                action = Some(InspectorAction::ApplyCommand(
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
                            sub_card(ui, &palette, |ui| {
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
                                                &palette,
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
                                        TextEdit::singleline(&mut draft.new_attr_type)
                                            .hint_text("Real"),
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
                    &palette,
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
                            &palette,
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
                            let positioned = pnode
                                .and_then(|pn| pn.ports.iter().find(|pp| pp.name == port.name));
                            let cur_side = positioned.map(|pp| pp.side);
                            let cur_off = positioned.map(|pp| pp.offset).unwrap_or(0.5);
                            let port_col = if port.is_conjugated {
                                palette.port_conjugated
                            } else {
                                palette.port_normal
                            };

                            ui.push_id(&port.name, |ui| {
                                sub_card(ui, &palette, |ui| {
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
                                                    &palette,
                                                )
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
                                                if ui
                                                    .selectable_label(port.is_conjugated, "~")
                                                    .on_hover_text(tr(
                                                        locale,
                                                        TextKey::CanvasPortToggleConj,
                                                    ))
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
                                            },
                                        );
                                    });

                                    ui.add_space(4.0);
                                    property_row(
                                        ui,
                                        64.0,
                                        tr(locale, TextKey::CanvasPortDirection),
                                        &palette,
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
                                                    &palette,
                                                ) {
                                                    let kw = match d {
                                                        PortDirection::In => "in",
                                                        PortDirection::Out => "out",
                                                        PortDirection::InOut => "inout",
                                                    };
                                                    action = Some(InspectorAction::ApplyCommand(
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
                                                        &palette,
                                                    )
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
                                            &palette,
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
                                                    &palette,
                                                ) {
                                                    action = Some(InspectorAction::MovePort {
                                                        node_key: nk.clone(),
                                                        port_name: port.name.clone(),
                                                        placement: chosen.map(|side| {
                                                            PortPlacement {
                                                                side,
                                                                offset: cur_off,
                                                            }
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
                            sub_card(ui, &palette, |ui| {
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
                                                &palette,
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
                                        TextEdit::singleline(&mut draft.new_port_type)
                                            .hint_text("PortDef"),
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
                                            if ui
                                                .small_button(tr(locale, TextKey::InspAdd))
                                                .clicked()
                                            {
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
                                    action = Some(InspectorAction::ApplyCommand(
                                        SyssurCommand::CreatePort {
                                            file: info.source_file.clone(),
                                            owner_def: blk.owner_name.clone(),
                                            name: draft.new_port_name.trim().to_string(),
                                            port_def: pdef,
                                            conjugated: draft.new_port_conjugated,
                                        },
                                    ));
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

            // --- Package Metadata ---
            if let Some(pkg) = graph.packages.get(&elem_id) {
                ui.add_space(6.0);
                section_card(
                    ui,
                    &palette,
                    &format!("{} {}", pkg.stereotype(), pkg.name),
                    None,
                    |_| {},
                    |ui| {
                        ui.horizontal_wrapped(|ui| {
                            if ui.selectable_label(pkg.is_library, "library").clicked() {
                                action = Some(InspectorAction::ApplyCommand(
                                    SyssurCommand::ToggleModifier {
                                        file: info.source_file.clone(),
                                        element_name: pkg.name.clone(),
                                        modifier: "library".to_string(),
                                    },
                                ));
                            }
                            if ui.selectable_label(pkg.is_standard, "standard").clicked() {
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
                            ui.add_space(4.0);
                            for mid in &pkg.filtered_members {
                                wrapped_label(ui, RichText::new(format!("• {mid}")).small());
                            }
                        }
                    },
                );
            }

            // --- State / Action / Requirement / Features ---
            if let Some(st) = graph.resolve_state(&elem_id) {
                if st.is_parallel
                    || st.entry_action.is_some()
                    || st.do_action.is_some()
                    || st.exit_action.is_some()
                {
                    ui.add_space(6.0);
                    section_card(
                        ui,
                        &palette,
                        "State Behavior",
                        None,
                        |_| {},
                        |ui| {
                            if st.is_parallel {
                                pill_badge(ui, "parallel", palette.accent, palette.accent_soft);
                            }
                            if let Some(ref e) = st.entry_action {
                                property_row(ui, 60.0, "entry", &palette, |ui| {
                                    wrapped_label(ui, RichText::new(e).monospace().small());
                                });
                            }
                            if let Some(ref d) = st.do_action {
                                property_row(ui, 60.0, "do", &palette, |ui| {
                                    wrapped_label(ui, RichText::new(d).monospace().small());
                                });
                            }
                            if let Some(ref x) = st.exit_action {
                                property_row(ui, 60.0, "exit", &palette, |ui| {
                                    wrapped_label(ui, RichText::new(x).monospace().small());
                                });
                            }
                        },
                    );
                }
            }

            if let Some(act) = graph.resolve_action(&elem_id) {
                if act.detail.is_some() || act.return_param.is_some() {
                    ui.add_space(6.0);
                    section_card(
                        ui,
                        &palette,
                        "Action Signature",
                        None,
                        |_| {},
                        |ui| {
                            if let Some(ref d) = act.detail {
                                property_row(ui, 60.0, "do", &palette, |ui| {
                                    wrapped_label(ui, RichText::new(d).monospace().small());
                                });
                            }
                            if let Some(ref r) = act.return_param {
                                property_row(ui, 60.0, "return", &palette, |ui| {
                                    wrapped_label(ui, RichText::new(r).monospace().small());
                                });
                            }
                        },
                    );
                }
            }

            if let Some(req) = graph.resolve_requirement(&elem_id) {
                if !req.assume_constraints.is_empty()
                    || !req.require_constraints.is_empty()
                    || !req.actors.is_empty()
                    || !req.stakeholders.is_empty()
                    || !req.framed_concerns.is_empty()
                {
                    ui.add_space(6.0);
                    section_card(
                        ui,
                        &palette,
                        "Requirement Clauses",
                        None,
                        |_| {},
                        |ui| {
                            for a in &req.actors {
                                wrapped_label(ui, RichText::new(format!("actor {a}")).small());
                            }
                            for s in &req.stakeholders {
                                wrapped_label(
                                    ui,
                                    RichText::new(format!("stakeholder {s}")).small(),
                                );
                            }
                            for c in &req.assume_constraints {
                                wrapped_label(ui, RichText::new(c).monospace().small());
                            }
                            for c in &req.require_constraints {
                                wrapped_label(ui, RichText::new(c).monospace().small());
                            }
                            for fc in &req.framed_concerns {
                                wrapped_label(
                                    ui,
                                    RichText::new(format!("frame {}", fc.short_name())).small(),
                                );
                            }
                        },
                    );
                }
            }

            if let Some(pd) = graph.resolve_part_def(&elem_id) {
                if !pd.owned_features.is_empty() {
                    ui.add_space(6.0);
                    let heading = tr_args(
                        locale,
                        "insp-owned-features",
                        &[("count", pd.owned_features.len().into())],
                    );
                    collapsible_section_card(
                        ui,
                        &palette,
                        SectionCardHeader {
                            id_salt: "insp_card_owned_feats",
                            title: &heading,
                            default_open: false,
                            force_open: false,
                            count: Some(pd.owned_features.len()),
                            summary_pills: &[],
                        },
                        |_| {},
                        |ui| {
                            for feat in &pd.owned_features {
                                wrapped_label(ui, RichText::new(format!("• {feat}")).small());
                            }
                        },
                    );
                }
            }

            if let Some(pdef) = graph.resolve_port_def(&elem_id) {
                if !pdef.features.is_empty() {
                    ui.add_space(6.0);
                    let heading = tr_args(
                        locale,
                        "insp-port-features",
                        &[("count", pdef.features.len().into())],
                    );
                    collapsible_section_card(
                        ui,
                        &palette,
                        SectionCardHeader {
                            id_salt: "insp_card_port_feats",
                            title: &heading,
                            default_open: true,
                            force_open: false,
                            count: Some(pdef.features.len()),
                            summary_pills: &[],
                        },
                        |_| {},
                        |ui| {
                            for feat in &pdef.features {
                                wrapped_label(ui, RichText::new(format!("• {feat}")).small());
                            }
                        },
                    );
                }
            }

            if let Some(elem) = graph.generic_elements.get(&elem_id) {
                if !elem.members.is_empty()
                    || elem.result_expr.is_some()
                    || !elem.annotated_elements.is_empty()
                {
                    ui.add_space(6.0);
                    section_card(
                        ui,
                        &palette,
                        "Members & Context",
                        None,
                        |_| {},
                        |ui| {
                            for m in &elem.members {
                                wrapped_label(ui, RichText::new(format!("• {m}")).small());
                            }
                            if let Some(ref res) = elem.result_expr {
                                wrapped_label(
                                    ui,
                                    tr_args(
                                        locale,
                                        "insp-result",
                                        &[("value", res.as_str().into())],
                                    ),
                                );
                            }
                            if !elem.annotated_elements.is_empty() {
                                let joined = elem
                                    .annotated_elements
                                    .iter()
                                    .map(|t| t.as_str())
                                    .collect::<Vec<_>>()
                                    .join(", ");
                                wrapped_label(
                                    ui,
                                    tr_args(
                                        locale,
                                        "insp-about",
                                        &[("value", joined.as_str().into())],
                                    ),
                                );
                            }
                        },
                    );
                }
            }

            let anns = annotations_for_element(graph, &elem_id);
            if !anns.is_empty() {
                ui.add_space(6.0);
                let heading = tr_args(
                    locale,
                    "insp-domain-metadata",
                    &[("count", anns.len().into())],
                );
                collapsible_section_card(
                    ui,
                    &palette,
                    SectionCardHeader {
                        id_salt: "insp_card_metadata",
                        title: &heading,
                        default_open: true,
                        force_open: false,
                        count: Some(anns.len()),
                        summary_pills: &[],
                    },
                    |_| {},
                    |ui| {
                        for ann in anns {
                            let prefix_sym = if ann.is_prefix { "#" } else { "@" };
                            ui.label(
                                RichText::new(format!("{prefix_sym}{}", ann.metaclass))
                                    .strong()
                                    .small()
                                    .color(palette.warning),
                            );
                            for (k, v) in &ann.properties {
                                wrapped_label(ui, RichText::new(format!("  {k} = {v}")).small());
                            }
                        }
                    },
                );
            }

            let owned_geoms: Vec<_> = graph
                .geometry_items
                .values()
                .filter(|g| g.owner_id == elem_id || g.id == elem_id)
                .collect();
            if !owned_geoms.is_empty() {
                ui.add_space(6.0);
                let heading = tr_args(
                    locale,
                    "insp-geometry-items",
                    &[("count", owned_geoms.len().into())],
                );
                collapsible_section_card(
                    ui,
                    &palette,
                    SectionCardHeader {
                        id_salt: "insp_card_geometry",
                        title: &heading,
                        default_open: false,
                        force_open: false,
                        count: Some(owned_geoms.len()),
                        summary_pills: &[],
                    },
                    |_| {},
                    |ui| {
                        for g in owned_geoms {
                            ui.label(
                                RichText::new(format!("{} ({:?})", g.name, g.shape_kind))
                                    .small()
                                    .strong(),
                            );
                            for (dk, dv) in &g.raw_dimensions {
                                let si = parse_quantity_to_si_hint(dv)
                                    .map(|s| format!(" ({s})"))
                                    .unwrap_or_default();
                                wrapped_label(
                                    ui,
                                    RichText::new(format!("  {dk} = {dv}{si}")).small(),
                                );
                            }
                        }
                    },
                );
            }

            if let Some(ts) = graph.trade_studies.get(&elem_id) {
                ui.add_space(6.0);
                let heading = tr_args(
                    locale,
                    "insp-trade-studies",
                    &[("count", ts.alternatives.len().into())],
                );
                collapsible_section_card(
                    ui,
                    &palette,
                    SectionCardHeader {
                        id_salt: "insp_card_trade_studies",
                        title: &heading,
                        default_open: true,
                        force_open: false,
                        count: Some(ts.alternatives.len()),
                        summary_pills: &[],
                    },
                    |_| {},
                    |ui| {
                        if let Some(ref obj) = ts.objective {
                            wrapped_label(
                                ui,
                                tr_args(
                                    locale,
                                    "insp-objective",
                                    &[("value", obj.as_str().into())],
                                ),
                            );
                        }
                        for alt in &ts.alternatives {
                            ui.label(RichText::new(&alt.name).small().strong());
                            for (k, v) in &alt.attributes {
                                wrapped_label(ui, RichText::new(format!("  {k} = {v}")).small());
                            }
                        }
                    },
                );
            }

            let alm_links: Vec<_> = graph
                .metadata_annotations
                .iter()
                .filter(|ann| ann.target == elem_id)
                .filter_map(syssur_alm::AlmItemMeta::from_annotation)
                .collect();
            if !alm_links.is_empty() {
                ui.add_space(6.0);
                section_card(
                    ui,
                    &palette,
                    tr(locale, TextKey::InspAlmLinkHeading),
                    Some(alm_links.len()),
                    |_| {},
                    |ui| {
                        for alm in alm_links {
                            sub_card(ui, &palette, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    pill_badge(
                                        ui,
                                        &format!("[{}] {}", alm.provider, alm.id),
                                        palette.accent,
                                        palette.accent_soft,
                                    );
                                    if !alm.status.is_empty() {
                                        ui.label(RichText::new(&alm.status).small().weak());
                                    }
                                });
                                if !alm.tracker.is_empty() {
                                    wrapped_label(
                                        ui,
                                        RichText::new(format!(
                                            "{} {}",
                                            tr(locale, TextKey::InspAlmTracker),
                                            alm.tracker
                                        ))
                                        .small(),
                                    );
                                }
                                if !alm.version.is_empty() {
                                    wrapped_label(
                                        ui,
                                        RichText::new(format!(
                                            "{} {}",
                                            tr(locale, TextKey::InspAlmVersion),
                                            alm.version
                                        ))
                                        .small(),
                                    );
                                }
                                if !alm.url.is_empty()
                                    && ui
                                        .small_button(tr(locale, TextKey::InspAlmOpenRemote))
                                        .clicked()
                                {
                                    ui.ctx().open_url(egui::OpenUrl::new_tab(&alm.url));
                                }
                            });
                        }
                    },
                );
            }

            // --- Card: SysML v2 Modifiers & Visibility (auto-collapsed; active pills on header) ---
            if info.supports_modifiers {
                ui.add_space(6.0);
                let mut active_pills: Vec<(&str, Color32)> = Vec::new();
                if let Some(ref v) = info.modifiers.visibility {
                    active_pills.push((v.as_str(), palette.info));
                }
                if let Some(d) = info.modifiers.direction {
                    active_pills.push((
                        match d {
                            PortDirection::In => "in",
                            PortDirection::Out => "out",
                            PortDirection::InOut => "inout",
                        },
                        palette.port_normal,
                    ));
                }
                for (kw, on) in [
                    ("abstract", info.modifiers.is_abstract),
                    ("variation", info.modifiers.is_variation),
                    ("variant", info.modifiers.is_variant),
                    ("individual", info.modifiers.is_individual),
                    ("ref", info.modifiers.is_ref),
                    ("derived", info.modifiers.is_derived),
                    ("constant", info.modifiers.is_constant),
                    ("parallel", info.modifiers.is_parallel),
                ] {
                    if on {
                        active_pills.push((kw, palette.accent));
                    }
                }

                collapsible_section_card(
                    ui,
                    &palette,
                    SectionCardHeader {
                        id_salt: "insp_card_modifiers",
                        title: tr(locale, TextKey::InspModifiersSection),
                        default_open: false,
                        force_open: false,
                        count: (!active_pills.is_empty()).then_some(active_pills.len()),
                        summary_pills: &active_pills,
                    },
                    |_| {},
                    |ui| {
                        let cur_vis = info.modifiers.visibility.as_deref();
                        let mut vis_sel = cur_vis;
                        let def_lbl = tr(locale, TextKey::InspDefault);
                        property_row(
                            ui,
                            72.0,
                            tr(locale, TextKey::InspVisibility),
                            &palette,
                            |ui| {
                                if let Some(chosen) = segmented_tabs(
                                    ui,
                                    &mut vis_sel,
                                    &[
                                        (None, def_lbl, None),
                                        (Some("public"), "public", None),
                                        (Some("private"), "private", None),
                                        (Some("protected"), "protected", None),
                                    ],
                                    &palette,
                                ) {
                                    action = Some(InspectorAction::ApplyCommand(
                                        SyssurCommand::SetVisibility {
                                            file: info.source_file.clone(),
                                            element_name: info.short_name.clone(),
                                            visibility: chosen.map(str::to_string),
                                        },
                                    ));
                                }
                            },
                        );

                        if !info
                            .kind_hint
                            .as_deref()
                            .is_some_and(|k| k.ends_with(" def"))
                        {
                            let mut dir_sel = info.modifiers.direction;
                            let none_lbl = tr(locale, TextKey::InspNone);
                            property_row(
                                ui,
                                72.0,
                                tr(locale, TextKey::InspDirection),
                                &palette,
                                |ui| {
                                    if let Some(chosen) = segmented_tabs(
                                        ui,
                                        &mut dir_sel,
                                        &[
                                            (None, none_lbl, None),
                                            (Some(PortDirection::In), "in", None),
                                            (Some(PortDirection::Out), "out", None),
                                            (Some(PortDirection::InOut), "inout", None),
                                        ],
                                        &palette,
                                    ) {
                                        let dir_str = chosen.map(|d| match d {
                                            PortDirection::In => "in".to_string(),
                                            PortDirection::Out => "out".to_string(),
                                            PortDirection::InOut => "inout".to_string(),
                                        });
                                        action = Some(InspectorAction::ApplyCommand(
                                            SyssurCommand::SetDirection {
                                                file: info.source_file.clone(),
                                                owner_name: None,
                                                element_name: info.short_name.clone(),
                                                direction: dir_str,
                                            },
                                        ));
                                    }
                                },
                            );
                        }

                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            for (kw, active, tip) in [
                                (
                                    "abstract",
                                    info.modifiers.is_abstract,
                                    "Cannot be directly instantiated",
                                ),
                                (
                                    "variation",
                                    info.modifiers.is_variation,
                                    "Variability variation point",
                                ),
                                (
                                    "variant",
                                    info.modifiers.is_variant,
                                    "Selectable variant alternative",
                                ),
                                (
                                    "individual",
                                    info.modifiers.is_individual,
                                    "Distinct persisted identity over time",
                                ),
                                (
                                    "ref",
                                    info.modifiers.is_ref,
                                    "Reference feature (non-composite)",
                                ),
                                (
                                    "derived",
                                    info.modifiers.is_derived,
                                    "Computed / derived value feature",
                                ),
                                (
                                    "constant",
                                    info.modifiers.is_constant,
                                    "Immutable feature value",
                                ),
                                (
                                    "parallel",
                                    info.modifiers.is_parallel,
                                    "Concurrent orthogonal state region",
                                ),
                            ] {
                                if ui.selectable_label(active, kw).on_hover_text(tip).clicked() {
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
                    },
                );
            }

            // --- Card: Technical Info (collapsed by default; no duplicate header actions) ---
            ui.add_space(6.0);
            collapsible_section_card(
                ui,
                &palette,
                SectionCardHeader {
                    id_salt: "insp_card_technical",
                    title: tr(locale, TextKey::InspSectionTechnical),
                    default_open: false,
                    force_open: false,
                    count: None,
                    summary_pills: &[],
                },
                |_| {},
                |ui| {
                    property_row(
                        ui,
                        82.0,
                        tr(locale, TextKey::FieldQualifiedName),
                        &palette,
                        |ui| {
                            wrapped_label(
                                ui,
                                RichText::new(&info.qualified_name)
                                    .small()
                                    .monospace()
                                    .weak(),
                            );
                        },
                    );
                    if let Some(uuid_str) = graph.element_uuids.get(&elem_id) {
                        property_row(ui, 82.0, "UUID", &palette, |ui| {
                            ui.horizontal(|ui| {
                                wrapped_label(
                                    ui,
                                    RichText::new(uuid_str).small().monospace().weak(),
                                );
                                if mini_icon_button(
                                    ui,
                                    UiIcon::Copy,
                                    None,
                                    tr(locale, TextKey::InspCopyId),
                                    &palette,
                                )
                                .clicked()
                                {
                                    ui.ctx().copy_text(uuid_str.clone());
                                }
                            });
                        });
                    }
                    if !info.source_file.is_empty() {
                        property_row(
                            ui,
                            82.0,
                            tr(locale, TextKey::FieldSourceFile),
                            &palette,
                            |ui| {
                                wrapped_label(ui, RichText::new(&info.source_file).small().weak());
                            },
                        );
                    }
                },
            );
            ui.add_space(8.0);
        });

    action
}
