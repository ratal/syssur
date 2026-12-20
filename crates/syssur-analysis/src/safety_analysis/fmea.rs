use super::*;

/// Derives an FMEA / FMECA report from the expanded SysML v2 instance tree, actions, and `@FailureMode` metadata.
pub fn generate_fmea(graph: &DefinitionGraph) -> FmeaReport {
    let fm_specs = collect_failure_modes(graph);
    let hara_rows = extract_hara_rows(graph);
    let root_nodes = expand_workspace_roots(graph);
    let conn_map = DownstreamMap::build(graph);

    struct FmeaWalkCtx<'a> {
        graph: &'a DefinitionGraph,
        fm_specs: &'a [FailureModeSpec],
        hara_rows: &'a [HaraRow],
        conn_map: &'a DownstreamMap,
        visited_actions: BTreeSet<ElementId>,
        rows: Vec<FmeaRow>,
    }

    fn walk_inst(ctx: &mut FmeaWalkCtx<'_>, inst: &InstanceNode) {
        let inst_elem_id = inst
            .path
            .0
            .last()
            .cloned()
            .unwrap_or_else(|| ElementId::new(&inst.label));
        let resolved_def = inst
            .type_def
            .as_ref()
            .and_then(|td| ctx.graph.resolve_part_def(td));
        let def_id = resolved_def.map(|d| &d.id).or(inst.type_def.as_ref());
        let inst_path = inst.path.to_string();
        let inst_type = resolved_def
            .map(|d| d.name.clone())
            .or_else(|| inst.type_def.as_ref().map(|t| t.short_name().to_string()));
        let inst_asil = resolve_element_asil(ctx.graph, &inst_elem_id, def_id, &inst.attributes);

        let assoc_actions = collect_actions_for_instance(ctx.graph, &inst_elem_id, resolved_def);
        let direct_specs = matching_failure_modes(ctx.fm_specs, &inst_elem_id, def_id);

        for act in &assoc_actions {
            if let Some(ref aid) = act.action_id {
                ctx.visited_actions.insert(aid.clone());
            }
            let mut act_specs = Vec::new();
            if let Some(ref aid) = act.action_id {
                act_specs.extend(matching_failure_modes(
                    ctx.fm_specs,
                    aid,
                    act.type_def.as_ref(),
                ));
            } else if let Some(ref td) = act.type_def {
                act_specs.extend(matching_failure_modes(ctx.fm_specs, td, None));
            }
            let target_elem = act
                .action_id
                .clone()
                .unwrap_or_else(|| inst_elem_id.clone());
            let act_asil = act
                .action_id
                .as_ref()
                .and_then(|id| asil_from_annotations(ctx.graph, id))
                .or_else(|| {
                    act.type_def
                        .as_ref()
                        .and_then(|td| asil_from_annotations(ctx.graph, td))
                })
                .or(inst_asil);

            let should_infer = inst.children.is_empty()
                && direct_specs.is_empty()
                && is_safety_relevant(act_asil, ctx.conn_map, &inst_elem_id);
            if !act_specs.is_empty() || should_infer {
                let entry_meta = FmeaEntryMeta {
                    instance_path: format!("{inst_path}::{}", act.name),
                    element_id: target_elem,
                    element_name: inst.label.clone(),
                    element_type: inst_type.clone(),
                    function_or_action: format!("Action: {}", act.name),
                    asil: act_asil,
                };
                push_rows_for_entry(
                    &mut ctx.rows,
                    &entry_meta,
                    &act_specs,
                    ctx.hara_rows,
                    ctx.conn_map,
                );
            }
        }

        let should_emit_part = !direct_specs.is_empty()
            || (assoc_actions.is_empty()
                && inst.children.is_empty()
                && is_safety_relevant(inst_asil, ctx.conn_map, &inst_elem_id));
        if should_emit_part {
            let fn_label = match &inst_type {
                Some(ty) => format!("Component role ({ty})"),
                None => format!("Component {}", inst.label),
            };
            let entry_meta = FmeaEntryMeta {
                instance_path: inst_path,
                element_id: inst_elem_id,
                element_name: inst.label.clone(),
                element_type: inst_type,
                function_or_action: fn_label,
                asil: inst_asil,
            };
            push_rows_for_entry(
                &mut ctx.rows,
                &entry_meta,
                &direct_specs,
                ctx.hara_rows,
                ctx.conn_map,
            );
        }

        for child in &inst.children {
            walk_inst(ctx, child);
        }
    }

    let mut ctx = FmeaWalkCtx {
        graph,
        fm_specs: &fm_specs,
        hara_rows: &hara_rows,
        conn_map: &conn_map,
        visited_actions: BTreeSet::new(),
        rows: Vec::new(),
    };

    for root in &root_nodes {
        walk_inst(&mut ctx, root);
    }

    // Standalone safety actions with explicit @FailureMode or non-QM @Asil.
    let mut action_ids: Vec<ElementId> = graph.actions.keys().cloned().collect();
    action_ids.sort();
    for aid in action_ids {
        if ctx.visited_actions.contains(&aid) {
            continue;
        }
        let Some(act) = graph.actions.get(&aid) else {
            continue;
        };
        if act.is_def {
            continue;
        }
        let specs = matching_failure_modes(&fm_specs, &aid, act.type_def.as_ref());
        let act_asil = asil_from_annotations(graph, &aid).or_else(|| {
            act.type_def
                .as_ref()
                .and_then(|td| asil_from_annotations(graph, td))
        });
        if specs.is_empty() && act_asil.is_none_or(|a| a == AsilLevel::Qm) {
            continue;
        }
        let entry_meta = FmeaEntryMeta {
            instance_path: aid.as_str().to_string(),
            element_id: aid.clone(),
            element_name: act.name.clone(),
            element_type: act.type_def.as_ref().map(|t| t.short_name().to_string()),
            function_or_action: format!("Action: {}", act.name),
            asil: act_asil,
        };
        push_rows_for_entry(&mut ctx.rows, &entry_meta, &specs, &hara_rows, &conn_map);
    }

    summarize_fmea_rows(ctx.rows)
}

pub(crate) struct FmeaEntryMeta {
    pub(super) instance_path: String,
    pub(super) element_id: ElementId,
    pub(super) element_name: String,
    pub(super) element_type: Option<String>,
    pub(super) function_or_action: String,
    pub(super) asil: Option<AsilLevel>,
}

pub(crate) fn is_safety_relevant(
    asil: Option<AsilLevel>,
    conn_map: &DownstreamMap,
    elem_id: &ElementId,
) -> bool {
    asil.is_some_and(|a| a != AsilLevel::Qm) || conn_map.is_connected(elem_id.short_name())
}

pub(crate) fn push_rows_for_entry(
    out: &mut Vec<FmeaRow>,
    meta: &FmeaEntryMeta,
    specs: &[FailureModeSpec],
    hara_rows: &[HaraRow],
    conn_map: &DownstreamMap,
) {
    let inferred_local = {
        let down = conn_map.downstream_targets(&meta.element_name);
        if down.is_empty() {
            None
        } else {
            Some(format!("Corrupted output to {}", down.join(" -> ")))
        }
    };
    let matching_hara = hara_rows
        .iter()
        .find(|h| {
            h.safety_goal_name.is_some() && meta.asil.is_some_and(|a| h.effective_asil() == Some(a))
        })
        .or_else(|| hara_rows.first());

    if specs.is_empty() {
        let seq = out.len() + 1;
        let system_effect = matching_hara.map(|h| {
            let sg = h.safety_goal_name.as_deref().unwrap_or(&h.event_name);
            format!("Potential violation of {sg} ({})", h.event_name)
        });
        let related_hazard = matching_hara.map(|h| {
            h.event_short_id
                .clone()
                .unwrap_or_else(|| h.event_name.clone())
        });
        out.push(FmeaRow {
            id: format!("FMEA-{seq:03}"),
            instance_path: meta.instance_path.clone(),
            element_id: meta.element_id.clone(),
            element_name: meta.element_name.clone(),
            element_type: meta.element_type.clone(),
            function_or_action: meta.function_or_action.clone(),
            asil: meta.asil,
            failure_mode: "Loss of intended function".to_string(),
            category: Some("LossOfFunction".to_string()),
            cause: Some(format!("Internal fault in {}", meta.element_name)),
            local_effect: inferred_local,
            system_effect,
            detection_mechanism: None,
            severity: None,
            occurrence: None,
            detection: None,
            rpn: None,
            action_priority: None,
            fit_rate: None,
            diagnostic_coverage: None,
            residual_fit: None,
            related_hazard,
            inferred: true,
        });
        return;
    }

    for spec in specs {
        let seq = out.len() + 1;
        let rpn = match (spec.severity, spec.occurrence, spec.detection_rating) {
            (Some(s), Some(o), Some(d)) => Some(u16::from(s) * u16::from(o) * u16::from(d)),
            _ => None,
        };
        let action_priority = match (spec.severity, spec.occurrence, spec.detection_rating) {
            (Some(s), Some(o), Some(d)) => Some(compute_action_priority(s, o, d)),
            _ => None,
        };
        let system_effect = spec.system_effect.clone().or_else(|| {
            spec.related_hazard.as_ref().and_then(|rh| {
                hara_rows
                    .iter()
                    .find(|h| {
                        h.event_name.eq_ignore_ascii_case(rh)
                            || h.event_short_id
                                .as_deref()
                                .is_some_and(|s| s.eq_ignore_ascii_case(rh))
                    })
                    .map(|h| format!("Hazard {}: {}", rh, h.event_name))
            })
        });
        out.push(FmeaRow {
            id: format!("FMEA-{seq:03}"),
            instance_path: meta.instance_path.clone(),
            element_id: meta.element_id.clone(),
            element_name: meta.element_name.clone(),
            element_type: meta.element_type.clone(),
            function_or_action: meta.function_or_action.clone(),
            asil: meta.asil,
            failure_mode: spec.mode.clone(),
            category: spec.category.clone(),
            cause: spec.cause.clone(),
            local_effect: spec.local_effect.clone().or_else(|| inferred_local.clone()),
            system_effect,
            detection_mechanism: spec.detection.clone(),
            severity: spec.severity,
            occurrence: spec.occurrence,
            detection: spec.detection_rating,
            rpn,
            action_priority,
            fit_rate: spec.fit_rate,
            diagnostic_coverage: spec.diagnostic_coverage,
            residual_fit: spec.residual_fit,
            related_hazard: spec.related_hazard.clone(),
            inferred: false,
        });
    }
}

pub(crate) fn summarize_fmea_rows(rows: Vec<FmeaRow>) -> FmeaReport {
    let mut high_ap_count = 0usize;
    let mut medium_ap_count = 0usize;
    let mut low_ap_count = 0usize;
    let mut max_rpn: Option<u16> = None;
    let mut fit_sum = 0.0f64;
    let mut has_fit = false;

    for r in &rows {
        match r.action_priority {
            Some(ActionPriority::High) => high_ap_count += 1,
            Some(ActionPriority::Medium) => medium_ap_count += 1,
            Some(ActionPriority::Low) => low_ap_count += 1,
            None => {}
        }
        if let Some(rpn) = r.rpn {
            max_rpn = Some(max_rpn.map_or(rpn, |m| m.max(rpn)));
        }
        if let Some(rf) = r.residual_fit {
            fit_sum += rf;
            has_fit = true;
        }
    }

    FmeaReport {
        rows,
        high_ap_count,
        medium_ap_count,
        low_ap_count,
        max_rpn,
        total_residual_fit: has_fit.then_some(fit_sum),
    }
}
