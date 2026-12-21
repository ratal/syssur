use super::*;

pub(crate) fn attach_usage_to_part_def(
    file: &str,
    _scope: Option<&ElementId>,
    parent_def_id: &ElementId,
    usage: &Usage,
    span: Span,
    graph: &mut DefinitionGraph,
) {
    if usage.kind == UsageKind::Part {
        if let Some(pu) = build_part_usage(file, parent_def_id, usage, span, graph) {
            if let Some(part_def) = graph.part_defs.get_mut(parent_def_id) {
                part_def.parts.push(pu);
            }
        }
    }
}

pub(crate) fn extract_top_level_usage(
    file: &str,
    scope: Option<&ElementId>,
    vis: Option<Visibility>,
    usage: &Usage,
    span: Span,
    graph: &mut DefinitionGraph,
) {
    let owner = scope.cloned().unwrap_or_else(|| ElementId::new(""));
    if let Some(name) = usage_name(usage) {
        let uid = if owner.as_str().is_empty() {
            ElementId::new(&name)
        } else {
            owner.child(&name)
        };
        graph
            .element_modifiers
            .insert(uid.clone(), usage_modifiers(vis, usage));
        extract_prefix_metadata(&usage.prefix.metadata, &uid, &span, graph);
    }

    match usage.kind {
        UsageKind::Part => {
            if let Some(pu) = build_part_usage(file, &owner, usage, span.clone(), graph) {
                extract_prefix_metadata(&usage.prefix.metadata, &pu.id, &span, graph);
                collect_nested_part_satisfies(file, &pu.id, usage.body.as_deref(), graph);
                if let Some(body) = &usage.body {
                    let seq = extract_sequence_body(file, &pu.id, body);
                    let has_sequence = !seq.messages.is_empty()
                        || !seq.orders.is_empty()
                        || !seq.gates.is_empty()
                        || seq.lifelines.iter().any(|l| !l.events.is_empty());
                    if has_sequence {
                        graph.sequences.insert(
                            pu.id.clone(),
                            SequenceNode {
                                id: pu.id.clone(),
                                name: pu.name.clone(),
                                is_def: false,
                                doc: extract_doc_from_members(Some(body)),
                                lifelines: seq.lifelines,
                                messages: seq.messages,
                                orders: seq.orders,
                                gates: seq.gates,
                                span: span.clone(),
                            },
                        );
                    }
                }
                graph.top_level_parts.insert(pu.id.clone(), pu);
            }
        }
        UsageKind::Requirement => {
            if let Some(name) = usage_name(usage) {
                let req_id = if owner.as_str().is_empty() {
                    ElementId::new(&name)
                } else {
                    owner.child(&name)
                };
                let short_id = usage
                    .declaration
                    .id
                    .short_name
                    .as_ref()
                    .map(|n| n.value.clone());
                let doc = extract_doc_from_members(usage.body.as_deref());
                let type_def = first_type_ref(usage).map(|(id, _)| id);
                let req_body =
                    extract_requirement_body(file, &req_id, usage.body.as_deref(), graph);
                graph.requirements.insert(
                    req_id.clone(),
                    RequirementNode {
                        id: req_id,
                        short_id,
                        name,
                        type_def,
                        subject: req_body.subject,
                        attributes: req_body.attributes,
                        assume_constraints: req_body.assume_constraints,
                        require_constraints: req_body.require_constraints,
                        actors: req_body.actors,
                        stakeholders: req_body.stakeholders,
                        framed_concerns: req_body.framed_concerns,
                        children: req_body.children,
                        doc,
                        is_usage: true,
                        span,
                    },
                );
            }
        }
        UsageKind::Action => {
            let synth_name = usage_name(usage).or_else(|| {
                if usage.body.as_ref().is_some_and(|b| !b.is_empty()) {
                    Some(format!("action_{}", span.start))
                } else {
                    None
                }
            });
            if let Some(name) = synth_name {
                let act_id = if owner.as_str().is_empty() {
                    ElementId::new(&name)
                } else {
                    owner.child(&name)
                };
                extract_nested_metadata_from_body(&act_id, usage.body.as_deref(), file, graph);
                let doc = extract_doc_from_members(usage.body.as_deref());
                let type_def = first_type_ref(usage).map(|(id, _)| id);
                let (children, params, return_param) =
                    extract_action_body(file, &act_id, usage.body.as_deref(), graph);
                graph.actions.insert(
                    act_id.clone(),
                    ActionNode {
                        id: act_id,
                        name,
                        kind: ActionNodeKind::Action,
                        is_def: false,
                        type_def,
                        specializes: vec![],
                        params,
                        detail: None,
                        return_param,
                        doc,
                        children,
                        span,
                    },
                );
            }
        }
        UsageKind::State | UsageKind::Exhibit => {
            let state_name = usage_name(usage).or_else(|| {
                first_type_ref(usage)
                    .map(|(id, _)| id.short_name().to_string())
                    .or_else(|| {
                        extract_usage_ref_target(usage).map(|id| id.short_name().to_string())
                    })
            });
            if let Some(name) = state_name {
                let state_id = if owner.as_str().is_empty() {
                    ElementId::new(&name)
                } else {
                    owner.child(&name)
                };
                extract_nested_metadata_from_body(&state_id, usage.body.as_deref(), file, graph);
                let doc = extract_doc_from_members(usage.body.as_deref());
                let type_def = first_type_ref(usage)
                    .map(|(id, _)| id)
                    .or_else(|| extract_usage_ref_target(usage));
                let st_body = extract_state_body(file, &state_id, usage.body.as_deref(), graph);
                graph.states.insert(
                    state_id.clone(),
                    StateNode {
                        id: state_id,
                        name,
                        is_def: false,
                        type_def,
                        specializes: extract_usage_specializes(usage),
                        is_parallel: usage.is_parallel,
                        entry_action: st_body.entry_action,
                        do_action: st_body.do_action,
                        exit_action: st_body.exit_action,
                        owned_features: st_body.owned_features,
                        doc,
                        children: st_body.children,
                        span,
                    },
                );
            }
        }
        UsageKind::View => {
            if let Some(name) = usage_name(usage) {
                let view_id = if owner.as_str().is_empty() {
                    ElementId::new(&name)
                } else {
                    owner.child(&name)
                };
                extract_nested_metadata_from_body(&view_id, usage.body.as_deref(), file, graph);
                let base_views = extract_view_base_views(usage);
                insert_view_def(
                    ViewDefInsert {
                        file,
                        view_id,
                        name,
                        is_usage: true,
                        base_views,
                        body: usage.body.as_deref(),
                        span,
                    },
                    graph,
                );
            }
        }
        UsageKind::Satisfy => {
            extract_satisfy_usage(&owner, usage, span, graph);
        }
        UsageKind::Metadata => {
            extract_metadata_usage(&owner, usage, span.clone(), graph);
            insert_metadata_element_if_anchored(&owner, usage, span, graph);
        }
        UsageKind::Extended => {
            let edges = build_connection_edges(&owner, usage, span.clone());
            if !edges.is_empty() {
                graph.connections.extend(edges);
            } else if let Some(name) = usage_name(usage) {
                let elem_id = if owner.as_str().is_empty() {
                    ElementId::new(&name)
                } else {
                    owner.child(&name)
                };
                let specializes = extract_usage_specializes(usage);
                let custom_keywords = all_custom_keywords(&usage.prefix.metadata);
                let custom_keyword = custom_keywords.first().cloned();
                extract_nested_metadata_from_body(&elem_id, usage.body.as_deref(), file, graph);
                if let Some(body) = &usage.body {
                    extract_body_verifications(file, &elem_id, body, graph);
                    extract_generic_body_members(file, &elem_id, body, graph);
                }
                let (members, result_expr) = extract_element_body_summary(
                    SysmlElementKind::Occurrence,
                    usage.body.as_deref(),
                );
                graph.generic_elements.insert(
                    elem_id.clone(),
                    SysmlElement {
                        id: elem_id,
                        name,
                        kind: SysmlElementKind::Occurrence,
                        is_def: false,
                        short_id: usage
                            .declaration
                            .id
                            .short_name
                            .as_ref()
                            .map(|n| n.value.clone()),
                        type_ref: first_type_ref(usage).map(|(t, _)| t),
                        specializes,
                        doc: extract_doc_from_members(usage.body.as_deref()),
                        is_anonymous: false,
                        annotated_elements: vec![],
                        locale: None,
                        language: None,
                        custom_keyword,
                        custom_keywords,
                        members,
                        result_expr,
                        span,
                    },
                );
            }
        }
        UsageKind::Connection
        | UsageKind::Connector
        | UsageKind::Interface
        | UsageKind::Flow
        | UsageKind::SuccessionFlow
        | UsageKind::Allocation
        | UsageKind::Binding => {
            graph
                .connections
                .extend(build_connection_edges(&owner, usage, span.clone()));
            if let Some(name) = usage_name(usage) {
                if let Some(elem_kind) =
                    map_usage_kind(usage.kind, usage.prefix.portion, usage.prefix.is_individual)
                {
                    let elem_id = if owner.as_str().is_empty() {
                        ElementId::new(&name)
                    } else {
                        owner.child(&name)
                    };
                    extract_nested_metadata_from_body(&elem_id, usage.body.as_deref(), file, graph);
                    let (members, result_expr) =
                        extract_element_body_summary(elem_kind, usage.body.as_deref());
                    graph.generic_elements.insert(
                        elem_id.clone(),
                        SysmlElement {
                            id: elem_id,
                            name,
                            kind: elem_kind,
                            is_def: false,
                            short_id: usage
                                .declaration
                                .id
                                .short_name
                                .as_ref()
                                .map(|n| n.value.clone()),
                            type_ref: first_type_ref(usage).map(|(t, _)| t),
                            specializes: vec![],
                            doc: extract_doc_from_members(usage.body.as_deref()),
                            is_anonymous: false,
                            annotated_elements: vec![],
                            locale: None,
                            language: None,
                            custom_keyword: None,
                            custom_keywords: vec![],
                            members,
                            result_expr,
                            span,
                        },
                    );
                }
            } else if let Some(body) = usage.body.as_deref() {
                if !body.is_empty() {
                    extract_generic_body_members(file, &owner, body, graph);
                }
            }
        }
        other_kind => {
            if matches!(
                other_kind,
                UsageKind::Item | UsageKind::Occurrence | UsageKind::Default
            ) {
                extract_geometry_from_usage(&owner, usage, span.clone(), false, graph);
            }
            if let Some(elem_kind) =
                map_usage_kind(other_kind, usage.prefix.portion, usage.prefix.is_individual)
            {
                let fallback_name = if elem_kind == SysmlElementKind::AssertConstraint {
                    usage_name(usage)
                        .or_else(|| first_type_ref(usage).map(|(t, _)| t.short_name().to_string()))
                        .or_else(|| {
                            extract_usage_ref_target(usage).map(|t| t.short_name().to_string())
                        })
                        .or_else(|| Some(format!("assert_{}", span.start)))
                } else if elem_kind == SysmlElementKind::Calc {
                    usage_name(usage).or_else(|| {
                        usage
                            .declaration
                            .specializations
                            .iter()
                            .find_map(|spec| match spec {
                                FeatureSpecialization::Redefines(ts)
                                | FeatureSpecialization::Subsets(ts) => ts
                                    .first()
                                    .and_then(target_ref_to_element_id)
                                    .map(|id| id.short_name().to_string()),
                                _ => None,
                            })
                    })
                } else if elem_kind == SysmlElementKind::Occurrence
                    && usage.body.as_ref().is_some_and(|b| !b.is_empty())
                {
                    usage_name(usage).or_else(|| {
                        first_type_ref(usage)
                            .map(|(t, _)| format!("{}_{}", t.short_name(), span.start))
                            .or_else(|| Some(format!("occurrence_{}", span.start)))
                    })
                } else {
                    usage_name(usage)
                };
                if let Some(name) = fallback_name {
                    let raw_elem_id = if owner.as_str().is_empty() {
                        ElementId::new(&name)
                    } else {
                        owner.child(&name)
                    };
                    let is_unnamed_assert = elem_kind == SysmlElementKind::AssertConstraint
                        && usage_name(usage).is_none();
                    let elem_id = if is_unnamed_assert
                        && graph.generic_elements.contains_key(&raw_elem_id)
                    {
                        let base_assert_id = if owner.as_str().is_empty() {
                            ElementId::new(format!("assert_{name}"))
                        } else {
                            owner.child(&format!("assert_{name}"))
                        };
                        if graph.generic_elements.contains_key(&base_assert_id) {
                            ElementId::new(format!("{}_{}", base_assert_id.as_str(), span.start))
                        } else {
                            base_assert_id
                        }
                    } else {
                        raw_elem_id
                    };
                    if is_unnamed_assert {
                        graph
                            .element_modifiers
                            .insert(elem_id.clone(), usage_modifiers(vis, usage));
                    }
                    let short_id = usage
                        .declaration
                        .id
                        .short_name
                        .as_ref()
                        .map(|n| n.value.clone());
                    let type_ref = first_type_ref(usage).map(|(t, _)| t);
                    let doc = extract_doc_from_members(usage.body.as_deref());
                    if let Some(body) = &usage.body {
                        extract_body_verifications(file, &elem_id, body, graph);
                        if other_kind == UsageKind::Analysis {
                            extract_trade_study(
                                file,
                                &elem_id,
                                &name,
                                type_ref.as_ref(),
                                Some(body),
                                span.clone(),
                                graph,
                            );
                        }
                        if other_kind == UsageKind::UseCase {
                            let has_ctrl = body.iter().any(|bm| {
                                matches!(
                                    &bm.kind,
                                    MemberKind::Usage(bu)
                                        if matches!(
                                            bu.kind,
                                            UsageKind::Fork
                                                | UsageKind::Join
                                                | UsageKind::Decide
                                                | UsageKind::Merge
                                                | UsageKind::Action
                                        )
                                )
                            });
                            if has_ctrl {
                                let (children, params, return_param) =
                                    extract_action_body(file, &elem_id, Some(body), graph);
                                graph.actions.insert(
                                    elem_id.clone(),
                                    ActionNode {
                                        id: elem_id.clone(),
                                        name: name.clone(),
                                        kind: ActionNodeKind::Action,
                                        is_def: false,
                                        type_def: type_ref.clone(),
                                        specializes: extract_usage_specializes(usage),
                                        params,
                                        detail: None,
                                        return_param,
                                        doc: doc.clone(),
                                        children,
                                        span: span.clone(),
                                    },
                                );
                            }
                        }
                        if other_kind == UsageKind::Occurrence {
                            let seq = extract_sequence_body(file, &elem_id, body);
                            let has_sequence = !seq.messages.is_empty()
                                || !seq.orders.is_empty()
                                || !seq.gates.is_empty()
                                || seq.lifelines.iter().any(|l| !l.events.is_empty());
                            if has_sequence {
                                graph.sequences.insert(
                                    elem_id.clone(),
                                    SequenceNode {
                                        id: elem_id.clone(),
                                        name: name.clone(),
                                        is_def: false,
                                        doc: doc.clone(),
                                        lifelines: seq.lifelines,
                                        messages: seq.messages,
                                        orders: seq.orders,
                                        gates: seq.gates,
                                        span: span.clone(),
                                    },
                                );
                            }
                        }
                        if matches!(
                            elem_kind,
                            SysmlElementKind::UseCase
                                | SysmlElementKind::IncludeUseCase
                                | SysmlElementKind::Case
                                | SysmlElementKind::AnalysisCase
                                | SysmlElementKind::VerificationCase
                                | SysmlElementKind::Calc
                                | SysmlElementKind::Concern
                                | SysmlElementKind::Viewpoint
                                | SysmlElementKind::Occurrence
                                | SysmlElementKind::Item
                                | SysmlElementKind::Timeslice
                                | SysmlElementKind::Snapshot
                        ) {
                            extract_generic_body_members(file, &elem_id, body, graph);
                        }
                    }
                    extract_nested_metadata_from_body(&elem_id, usage.body.as_deref(), file, graph);
                    let (members, mut result_expr) =
                        extract_element_body_summary(elem_kind, usage.body.as_deref());
                    if elem_kind == SysmlElementKind::AssertConstraint
                        && members.is_empty()
                        && result_expr.is_none()
                        && usage_name(usage).is_none()
                        && extract_usage_ref_target(usage).is_none()
                    {
                        result_expr = format_owned_part_feature(usage);
                    }
                    let custom_keywords = all_custom_keywords(&usage.prefix.metadata);
                    let custom_keyword = custom_keywords.first().cloned();
                    let specializes = extract_usage_specializes(usage);
                    graph.generic_elements.insert(
                        elem_id.clone(),
                        SysmlElement {
                            id: elem_id,
                            name,
                            kind: elem_kind,
                            is_def: false,
                            short_id,
                            type_ref,
                            specializes,
                            doc,
                            is_anonymous: false,
                            annotated_elements: vec![],
                            locale: None,
                            language: None,
                            custom_keyword,
                            custom_keywords,
                            members,
                            result_expr,
                            span,
                        },
                    );
                }
            }
        }
    }
}
