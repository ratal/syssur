use super::*;

pub(super) fn render_modifiers_and_tech_cards(ui: &mut Ui, ctx: &mut DetailsCtx<'_>) {
    let DetailsCtx {
        info,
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
            palette,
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
                    palette,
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
                            palette,
                        ) {
                            *action = Some(InspectorAction::ApplyCommand(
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
                        palette,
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
                                palette,
                            ) {
                                let dir_str = chosen.map(|d| match d {
                                    PortDirection::In => "in".to_string(),
                                    PortDirection::Out => "out".to_string(),
                                    PortDirection::InOut => "inout".to_string(),
                                });
                                *action = Some(InspectorAction::ApplyCommand(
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
                            *action = Some(InspectorAction::ApplyCommand(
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
        palette,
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
                palette,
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
            if let Some(uuid_str) = graph.element_uuids.get(elem_id) {
                property_row(ui, 82.0, "UUID", palette, |ui| {
                    ui.horizontal(|ui| {
                        wrapped_label(ui, RichText::new(uuid_str).small().monospace().weak());
                        if mini_icon_button(
                            ui,
                            UiIcon::Copy,
                            None,
                            tr(locale, TextKey::InspCopyId),
                            palette,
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
                    palette,
                    |ui| {
                        wrapped_label(ui, RichText::new(&info.source_file).small().weak());
                    },
                );
            }
        },
    );
    ui.add_space(8.0);
}
