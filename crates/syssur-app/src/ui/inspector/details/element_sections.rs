use super::*;

pub(super) fn render_element_specific_cards(ui: &mut Ui, ctx: &mut DetailsCtx<'_>) {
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
    // --- Package Metadata ---
    if let Some(pkg) = graph.packages.get(elem_id) {
        ui.add_space(6.0);
        section_card(
            ui,
            palette,
            &format!("{} {}", pkg.stereotype(), pkg.name),
            None,
            |_| {},
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.selectable_label(pkg.is_library, "library").clicked() {
                        *action = Some(InspectorAction::ApplyCommand(
                            SyssurCommand::ToggleModifier {
                                file: info.source_file.clone(),
                                element_name: pkg.name.clone(),
                                modifier: "library".to_string(),
                            },
                        ));
                    }
                    if ui.selectable_label(pkg.is_standard, "standard").clicked() {
                        *action = Some(InspectorAction::ApplyCommand(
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
    if let Some(st) = graph.resolve_state(elem_id) {
        if st.is_parallel
            || st.entry_action.is_some()
            || st.do_action.is_some()
            || st.exit_action.is_some()
        {
            ui.add_space(6.0);
            section_card(
                ui,
                palette,
                "State Behavior",
                None,
                |_| {},
                |ui| {
                    if st.is_parallel {
                        pill_badge(ui, "parallel", palette.accent, palette.accent_soft);
                    }
                    if let Some(ref e) = st.entry_action {
                        property_row(ui, 60.0, "entry", palette, |ui| {
                            wrapped_label(ui, RichText::new(e).monospace().small());
                        });
                    }
                    if let Some(ref d) = st.do_action {
                        property_row(ui, 60.0, "do", palette, |ui| {
                            wrapped_label(ui, RichText::new(d).monospace().small());
                        });
                    }
                    if let Some(ref x) = st.exit_action {
                        property_row(ui, 60.0, "exit", palette, |ui| {
                            wrapped_label(ui, RichText::new(x).monospace().small());
                        });
                    }
                },
            );
        }
    }

    if let Some(act) = graph.resolve_action(elem_id) {
        if act.detail.is_some() || act.return_param.is_some() {
            ui.add_space(6.0);
            section_card(
                ui,
                palette,
                "Action Signature",
                None,
                |_| {},
                |ui| {
                    if let Some(ref d) = act.detail {
                        property_row(ui, 60.0, "do", palette, |ui| {
                            wrapped_label(ui, RichText::new(d).monospace().small());
                        });
                    }
                    if let Some(ref r) = act.return_param {
                        property_row(ui, 60.0, "return", palette, |ui| {
                            wrapped_label(ui, RichText::new(r).monospace().small());
                        });
                    }
                },
            );
        }
    }

    if let Some(req) = graph.resolve_requirement(elem_id) {
        if !req.assume_constraints.is_empty()
            || !req.require_constraints.is_empty()
            || !req.actors.is_empty()
            || !req.stakeholders.is_empty()
            || !req.framed_concerns.is_empty()
        {
            ui.add_space(6.0);
            section_card(
                ui,
                palette,
                "Requirement Clauses",
                None,
                |_| {},
                |ui| {
                    for a in &req.actors {
                        wrapped_label(ui, RichText::new(format!("actor {a}")).small());
                    }
                    for s in &req.stakeholders {
                        wrapped_label(ui, RichText::new(format!("stakeholder {s}")).small());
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

    if let Some(pd) = graph.resolve_part_def(elem_id) {
        if !pd.owned_features.is_empty() {
            ui.add_space(6.0);
            let heading = tr_args(
                locale,
                "insp-owned-features",
                &[("count", pd.owned_features.len().into())],
            );
            collapsible_section_card(
                ui,
                palette,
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

    if let Some(pdef) = graph.resolve_port_def(elem_id) {
        if !pdef.features.is_empty() {
            ui.add_space(6.0);
            let heading = tr_args(
                locale,
                "insp-port-features",
                &[("count", pdef.features.len().into())],
            );
            collapsible_section_card(
                ui,
                palette,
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

    if let Some(elem) = graph.generic_elements.get(elem_id) {
        if !elem.members.is_empty()
            || elem.result_expr.is_some()
            || !elem.annotated_elements.is_empty()
        {
            ui.add_space(6.0);
            section_card(
                ui,
                palette,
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
                            tr_args(locale, "insp-result", &[("value", res.as_str().into())]),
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
                            tr_args(locale, "insp-about", &[("value", joined.as_str().into())]),
                        );
                    }
                },
            );
        }
    }

    let anns = annotations_for_element(graph, elem_id);
    if !anns.is_empty() {
        ui.add_space(6.0);
        let heading = tr_args(
            locale,
            "insp-domain-metadata",
            &[("count", anns.len().into())],
        );
        collapsible_section_card(
            ui,
            palette,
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
        .filter(|g| g.owner_id == *elem_id || g.id == *elem_id)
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
            palette,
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
                    if !g.source_type.is_empty() {
                        wrapped_label(
                            ui,
                            RichText::new(format!("  type = {}", g.source_type)).small(),
                        );
                    }
                    for (dk, dv) in &g.raw_dimensions {
                        let si = parse_quantity_to_si_hint(dv)
                            .map(|s| format!(" ({s})"))
                            .unwrap_or_default();
                        wrapped_label(ui, RichText::new(format!("  {dk} = {dv}{si}")).small());
                    }
                    for (name, value_um) in [
                        ("semiMajorAxis", g.parameters.semi_major_axis_um),
                        ("semiMinorAxis", g.parameters.semi_minor_axis_um),
                        ("xoffset", g.parameters.x_offset_um),
                        ("yoffset", g.parameters.y_offset_um),
                        ("focalDistance", g.parameters.focal_distance_um),
                        ("transverseAxis", g.parameters.transverse_axis_um),
                        ("conjugateAxis", g.parameters.conjugate_axis_um),
                        ("semiAxis1", g.parameters.semi_axis1_um),
                        ("semiAxis2", g.parameters.semi_axis2_um),
                        ("semiAxis3", g.parameters.semi_axis3_um),
                        ("revolutionRadius", g.parameters.revolution_radius_um),
                        ("majorRadius", g.parameters.major_radius_um),
                        ("minorRadius", g.parameters.minor_radius_um),
                        ("rectangleLength", g.parameters.rectangle_length_um),
                        ("rectangleWidth", g.parameters.rectangle_width_um),
                        ("baseLength", g.parameters.base_length_um),
                        ("baseWidth", g.parameters.base_width_um),
                    ] {
                        if let Some(value_um) = value_um {
                            wrapped_label(
                                ui,
                                RichText::new(format!("  {name} = {value_um} um")).small(),
                            );
                        }
                    }
                    if !g.topology.members.is_empty()
                        || !g.topology.bindings.is_empty()
                        || !g.topology.connections.is_empty()
                    {
                        wrapped_label(
                            ui,
                            RichText::new(format!(
                                "  topology = {} members, {} bindings, {} connections",
                                g.topology.members.len(),
                                g.topology.bindings.len(),
                                g.topology.connections.len()
                            ))
                            .small(),
                        );
                    }
                }
            },
        );
    }

    if let Some(ts) = graph.trade_studies.get(elem_id) {
        ui.add_space(6.0);
        let heading = tr_args(
            locale,
            "insp-trade-studies",
            &[("count", ts.alternatives.len().into())],
        );
        collapsible_section_card(
            ui,
            palette,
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
                        tr_args(locale, "insp-objective", &[("value", obj.as_str().into())]),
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
        .filter(|ann| ann.target == *elem_id)
        .filter_map(syssur_alm::AlmItemMeta::from_annotation)
        .collect();
    if !alm_links.is_empty() {
        ui.add_space(6.0);
        section_card(
            ui,
            palette,
            tr(locale, TextKey::InspAlmLinkHeading),
            Some(alm_links.len()),
            |_| {},
            |ui| {
                for alm in alm_links {
                    sub_card(ui, palette, |ui| {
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
}
