use super::*;

pub(crate) fn extract_definition(
    file: &str,
    scope: Option<&ElementId>,
    vis: Option<Visibility>,
    def: &Definition,
    span: Span,
    graph: &mut DefinitionGraph,
) {
    let Some(name_node) = def.id.name.as_ref().or(def.id.short_name.as_ref()) else {
        return;
    };
    let name = name_node.value.clone();
    let def_id = match scope {
        Some(parent) => parent.child(&name),
        None => ElementId::new(&name),
    };
    graph
        .element_modifiers
        .insert(def_id.clone(), def_modifiers(vis, def));
    extract_prefix_metadata(&def.prefix.metadata, &def_id, &span, graph);

    match def.kind {
        DefKind::Part => {
            let specializes = def
                .specializes
                .iter()
                .filter_map(target_ref_to_element_id)
                .collect();
            let mut part_def = PartDef {
                id: def_id.clone(),
                name,
                specializes,
                ports: Vec::new(),
                parts: Vec::new(),
                attributes: Vec::new(),
                attribute_usages: Vec::new(),
                owned_features: Vec::new(),
                doc: extract_doc_from_members(def.body.as_deref()),
                span,
            };

            if let Some(body) = &def.body {
                for member in body {
                    let mspan =
                        Span::new(file, member.span.start as usize, member.span.end as usize);
                    match &member.kind {
                        MemberKind::Usage(usage) => match usage.kind {
                            UsageKind::Part => {
                                if let Some(pu) =
                                    build_part_usage(file, &def_id, usage, mspan, graph)
                                {
                                    collect_nested_part_satisfies(
                                        file,
                                        &pu.id,
                                        usage.body.as_deref(),
                                        graph,
                                    );
                                    part_def.parts.push(pu);
                                }
                            }
                            UsageKind::Port => {
                                if let Some(port) =
                                    build_port_usage(&def_id, usage, mspan.clone(), graph)
                                {
                                    extract_prefix_metadata(
                                        &usage.prefix.metadata,
                                        &port.id,
                                        &mspan,
                                        graph,
                                    );
                                    part_def.ports.push(port);
                                }
                            }
                            UsageKind::Attribute => {
                                if let Some(attr) =
                                    build_attribute_usage(&def_id, usage, mspan.clone())
                                {
                                    let amods = crate::ast_util::usage_modifiers(None, usage);
                                    if amods.is_variation || amods.is_variant {
                                        graph.element_modifiers.insert(attr.id.clone(), amods);
                                    }
                                    extract_prefix_metadata(
                                        &usage.prefix.metadata,
                                        &attr.id,
                                        &mspan,
                                        graph,
                                    );
                                    part_def.attributes.push(attr.display_label());
                                    part_def.attribute_usages.push(attr);
                                }
                            }
                            UsageKind::Metadata => {
                                extract_metadata_usage(&def_id, usage, mspan.clone(), graph);
                                insert_metadata_element_if_anchored(&def_id, usage, mspan, graph);
                            }
                            UsageKind::Item | UsageKind::Occurrence | UsageKind::Default => {
                                extract_geometry_from_usage(
                                    &def_id,
                                    usage,
                                    mspan.clone(),
                                    true,
                                    graph,
                                );
                                if usage.prefix.portion.is_some()
                                    || usage.kind == UsageKind::Occurrence
                                {
                                    extract_generic_body_members(
                                        file,
                                        &def_id,
                                        std::slice::from_ref(member),
                                        graph,
                                    );
                                }
                                if let Some(lbl) = format_owned_part_feature(usage) {
                                    part_def.owned_features.push(lbl);
                                }
                            }
                            UsageKind::Ref
                            | UsageKind::Event
                            | UsageKind::Constraint
                            | UsageKind::AssertConstraint => {
                                if let Some(mut lbl) = format_owned_part_feature(usage) {
                                    if matches!(
                                        usage.kind,
                                        UsageKind::Constraint | UsageKind::AssertConstraint
                                    ) {
                                        if let Some(body_expr) =
                                            usage.body.as_deref().and_then(|ms| {
                                                ms.iter().find_map(|m| match &m.kind {
                                                    MemberKind::Result(e) => Some(format_expr(e)),
                                                    _ => None,
                                                })
                                            })
                                        {
                                            if !lbl.contains(&body_expr) {
                                                lbl = format!("{lbl} {{ {body_expr} }}");
                                            }
                                        }
                                    }
                                    part_def.owned_features.push(lbl);
                                }
                            }
                            UsageKind::Connection
                            | UsageKind::Connector
                            | UsageKind::Interface
                            | UsageKind::Flow
                            | UsageKind::SuccessionFlow
                            | UsageKind::Allocation
                            | UsageKind::Binding
                            | UsageKind::Extended => {
                                let edges = build_connection_edges(&def_id, usage, mspan.clone());
                                if edges.is_empty() && usage.kind == UsageKind::Extended {
                                    if let Some(lbl) = format_owned_part_feature(usage) {
                                        part_def.owned_features.push(lbl);
                                    }
                                } else {
                                    for edge in &edges {
                                        extract_prefix_metadata(
                                            &usage.prefix.metadata,
                                            &edge.id,
                                            &mspan,
                                            graph,
                                        );
                                    }
                                    graph.connections.extend(edges);
                                }
                            }
                            UsageKind::Satisfy => {
                                extract_satisfy_usage(&def_id, usage, mspan, graph);
                            }
                            UsageKind::Exhibit | UsageKind::State => {
                                if let Some(lbl) = format_owned_part_feature(usage) {
                                    part_def.owned_features.push(lbl);
                                }
                                let state_target = usage_name(usage).or_else(|| {
                                    first_type_ref(usage)
                                        .map(|(id, _)| id.short_name().to_string())
                                        .or_else(|| {
                                            extract_usage_ref_target(usage)
                                                .map(|id| id.short_name().to_string())
                                        })
                                });
                                if let Some(sname) = state_target {
                                    let sid = def_id.child(&sname);
                                    extract_prefix_metadata(
                                        &usage.prefix.metadata,
                                        &sid,
                                        &mspan,
                                        graph,
                                    );
                                    extract_nested_metadata_from_body(
                                        &sid,
                                        usage.body.as_deref(),
                                        file,
                                        graph,
                                    );
                                    let doc = extract_doc_from_members(usage.body.as_deref());
                                    let type_def = first_type_ref(usage)
                                        .map(|(id, _)| id)
                                        .or_else(|| extract_usage_ref_target(usage));
                                    let st_body = extract_state_body(
                                        file,
                                        &sid,
                                        usage.body.as_deref(),
                                        graph,
                                    );
                                    graph.states.insert(
                                        sid.clone(),
                                        StateNode {
                                            id: sid,
                                            name: sname,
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
                                            span: mspan,
                                        },
                                    );
                                }
                            }
                            UsageKind::Perform | UsageKind::Action => {
                                if let Some(lbl) = format_owned_part_feature(usage) {
                                    part_def.owned_features.push(lbl);
                                }
                                if usage.body.as_ref().is_some_and(|b| !b.is_empty()) {
                                    if let Some(aname) = usage_name(usage) {
                                        let aid = def_id.child(&aname);
                                        extract_prefix_metadata(
                                            &usage.prefix.metadata,
                                            &aid,
                                            &mspan,
                                            graph,
                                        );
                                        extract_nested_metadata_from_body(
                                            &aid,
                                            usage.body.as_deref(),
                                            file,
                                            graph,
                                        );
                                        let doc = extract_doc_from_members(usage.body.as_deref());
                                        let type_def = first_type_ref(usage).map(|(id, _)| id);
                                        let (children, params, return_param) = extract_action_body(
                                            file,
                                            &aid,
                                            usage.body.as_deref(),
                                            graph,
                                        );
                                        graph.actions.insert(
                                            aid.clone(),
                                            ActionNode {
                                                id: aid,
                                                name: aname,
                                                kind: if usage.kind == UsageKind::Perform {
                                                    ActionNodeKind::Perform
                                                } else {
                                                    ActionNodeKind::Action
                                                },
                                                is_def: false,
                                                type_def,
                                                specializes: vec![],
                                                params,
                                                detail: None,
                                                return_param,
                                                doc,
                                                children,
                                                span: mspan,
                                            },
                                        );
                                    }
                                }
                            }
                            UsageKind::Requirement
                            | UsageKind::Concern
                            | UsageKind::Include
                            | UsageKind::Calc
                            | UsageKind::Case
                            | UsageKind::Analysis
                            | UsageKind::Verification
                            | UsageKind::UseCase => {
                                if let Some(lbl) = format_owned_part_feature(usage) {
                                    part_def.owned_features.push(lbl);
                                }
                                extract_top_level_usage(
                                    file,
                                    Some(&def_id),
                                    member.visibility,
                                    usage,
                                    mspan,
                                    graph,
                                );
                            }
                            _ => {}
                        },
                        MemberKind::Definition(nested_def) => {
                            extract_definition(
                                file,
                                Some(&def_id),
                                member.visibility,
                                nested_def,
                                mspan,
                                graph,
                            );
                        }
                        MemberKind::RequirementVerification(u) => {
                            extract_verify_usage(Some(&def_id), u, mspan, graph);
                        }
                        MemberKind::Comment(_)
                        | MemberKind::Alias(_)
                        | MemberKind::TextualRep(_)
                        | MemberKind::Dependency(_)
                        | MemberKind::Package(_) => {
                            extract_members(
                                file,
                                Some(&def_id),
                                Some(&def_id),
                                std::slice::from_ref(member),
                                graph,
                            );
                        }
                        MemberKind::Import(_)
                        | MemberKind::Doc(_)
                        | MemberKind::Filter(_)
                        | MemberKind::InitialNode(_)
                        | MemberKind::Subject(_)
                        | MemberKind::Actor(_)
                        | MemberKind::Stakeholder(_)
                        | MemberKind::Objective(_)
                        | MemberKind::RequirementConstraint { .. }
                        | MemberKind::FramedConcern(_)
                        | MemberKind::StateSubaction { .. }
                        | MemberKind::Expose(_)
                        | MemberKind::Render(_)
                        | MemberKind::Return(_)
                        | MemberKind::Result(_)
                        | MemberKind::Relationship(_)
                        | MemberKind::MultiplicityDecl(_) => {
                            // Handled separately (doc/metadata) or non-graphical inside part def.
                        }
                    }
                }
                let seq = extract_sequence_body(file, &def_id, body);
                let has_sequence = !seq.messages.is_empty()
                    || !seq.orders.is_empty()
                    || !seq.gates.is_empty()
                    || seq.lifelines.iter().any(|l| !l.events.is_empty());
                if has_sequence {
                    graph.sequences.insert(
                        def_id.clone(),
                        SequenceNode {
                            id: def_id.clone(),
                            name: part_def.name.clone(),
                            is_def: true,
                            doc: extract_doc_from_members(Some(body)),
                            lifelines: seq.lifelines,
                            messages: seq.messages,
                            orders: seq.orders,
                            gates: seq.gates,
                            span: part_def.span.clone(),
                        },
                    );
                }
            }
            graph.part_defs.insert(def_id, part_def);
        }
        DefKind::Port => {
            let mut direction = PortDirection::InOut;
            let mut item_type = None;
            let mut has_dir = false;
            let mut features = Vec::new();
            let mut nested_ports = Vec::new();
            if let Some(body) = &def.body {
                for member in body {
                    let mspan =
                        Span::new(file, member.span.start as usize, member.span.end as usize);
                    if let MemberKind::Usage(usage) = &member.kind {
                        if usage.kind == UsageKind::Port {
                            if let Some(np) = build_port_usage(&def_id, usage, mspan.clone(), graph)
                            {
                                extract_prefix_metadata(
                                    &usage.prefix.metadata,
                                    &np.id,
                                    &mspan,
                                    graph,
                                );
                                let conj = if np.is_conjugated { "~" } else { "" };
                                let ty = np
                                    .port_def
                                    .as_ref()
                                    .map(|t| format!(" : {conj}{}", t.short_name()))
                                    .unwrap_or_default();
                                features.push(format!("port {}{ty}", np.name));
                                nested_ports.push(np);
                                continue;
                            }
                        }
                        let dir_prefix = usage
                            .prefix
                            .direction
                            .map(|d| match map_direction(d) {
                                PortDirection::In => "in ",
                                PortDirection::Out => "out ",
                                PortDirection::InOut => "inout ",
                            })
                            .unwrap_or("");
                        if let Some(dir) = usage.prefix.direction {
                            let mapped = map_direction(dir);
                            if !has_dir {
                                direction = mapped;
                                has_dir = true;
                            } else if direction != mapped {
                                direction = PortDirection::InOut;
                            }
                        }
                        let ty_ref = first_type_ref(usage);
                        if item_type.is_none() {
                            item_type = ty_ref.as_ref().map(|(id, _)| id.0.clone());
                        }
                        let kw = match usage.kind {
                            UsageKind::Attribute => "attribute ",
                            UsageKind::Ref => "ref ",
                            UsageKind::Item => "item ",
                            _ => "",
                        };
                        let name = usage_name(usage).unwrap_or_else(|| "item".to_string());
                        let ty_lbl = ty_ref
                            .as_ref()
                            .map(|(id, conj)| {
                                format!(" : {}{}", if *conj { "~" } else { "" }, id.short_name())
                            })
                            .unwrap_or_default();
                        features.push(format!("{dir_prefix}{kw}{name}{ty_lbl}"));
                        if usage.kind == UsageKind::Ref {
                            if let Some(sub_body) = usage.body.as_deref() {
                                if !sub_body.is_empty() {
                                    extract_generic_body_members(
                                        file,
                                        &def_id.child(&name),
                                        sub_body,
                                        graph,
                                    );
                                }
                            }
                        }
                    }
                }
            }
            extract_nested_metadata_from_body(&def_id, def.body.as_deref(), file, graph);
            let specializes: Vec<ElementId> = def
                .specializes
                .iter()
                .filter_map(target_ref_to_element_id)
                .collect();
            let doc = extract_doc_from_members(def.body.as_deref());
            graph.port_defs.insert(
                def_id.clone(),
                PortDef {
                    id: def_id,
                    name,
                    specializes,
                    direction,
                    item_type,
                    features,
                    nested_ports,
                    doc,
                    span,
                },
            );
        }
        DefKind::Requirement => {
            let short_id = def.id.short_name.as_ref().map(|n| n.value.clone());
            let doc = extract_doc_from_members(def.body.as_deref());
            let req_body = extract_requirement_body(file, &def_id, def.body.as_deref(), graph);
            graph.requirements.insert(
                def_id.clone(),
                RequirementNode {
                    id: def_id,
                    short_id,
                    name,
                    type_def: None,
                    subject: req_body.subject,
                    attributes: req_body.attributes,
                    assume_constraints: req_body.assume_constraints,
                    require_constraints: req_body.require_constraints,
                    actors: req_body.actors,
                    stakeholders: req_body.stakeholders,
                    framed_concerns: req_body.framed_concerns,
                    children: req_body.children,
                    doc,
                    is_usage: false,
                    span,
                },
            );
        }
        DefKind::Action => {
            let doc = extract_doc_from_members(def.body.as_deref());
            let amods = def_modifiers(None, def);
            if amods.is_individual || amods.is_abstract || amods.is_variation || amods.is_variant {
                graph.element_modifiers.insert(def_id.clone(), amods);
            }
            extract_nested_metadata_from_body(&def_id, def.body.as_deref(), file, graph);
            let (children, params, return_param) =
                extract_action_body(file, &def_id, def.body.as_deref(), graph);
            let specializes: Vec<ElementId> = def
                .specializes
                .iter()
                .filter_map(target_ref_to_element_id)
                .collect();
            graph.actions.insert(
                def_id.clone(),
                ActionNode {
                    id: def_id,
                    name,
                    kind: ActionNodeKind::Action,
                    is_def: true,
                    type_def: None,
                    specializes,
                    params,
                    detail: None,
                    return_param,
                    doc,
                    children,
                    span,
                },
            );
        }
        DefKind::State => {
            let doc = extract_doc_from_members(def.body.as_deref());
            extract_nested_metadata_from_body(&def_id, def.body.as_deref(), file, graph);
            let st_body = extract_state_body(file, &def_id, def.body.as_deref(), graph);
            let specializes: Vec<ElementId> = def
                .specializes
                .iter()
                .filter_map(target_ref_to_element_id)
                .collect();
            graph.states.insert(
                def_id.clone(),
                StateNode {
                    id: def_id,
                    name,
                    is_def: true,
                    type_def: None,
                    specializes,
                    is_parallel: def.is_parallel,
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
        DefKind::View => {
            extract_nested_metadata_from_body(&def_id, def.body.as_deref(), file, graph);
            let base_views: Vec<ElementId> = def
                .specializes
                .iter()
                .filter_map(target_ref_to_element_id)
                .collect();
            insert_view_def(
                ViewDefInsert {
                    file,
                    view_id: def_id,
                    name,
                    is_usage: false,
                    base_views,
                    body: def.body.as_deref(),
                    span,
                },
                graph,
            );
        }
        DefKind::Extended => {
            let short_id = def.id.short_name.as_ref().map(|n| n.value.clone());
            let specializes: Vec<ElementId> = def
                .specializes
                .iter()
                .filter_map(target_ref_to_element_id)
                .collect();
            let doc = extract_doc_from_members(def.body.as_deref());
            let custom_keywords = all_custom_keywords(&def.prefix.metadata);
            let custom_keyword = custom_keywords.first().cloned();
            extract_nested_metadata_from_body(&def_id, def.body.as_deref(), file, graph);
            if let Some(body) = &def.body {
                extract_body_verifications(file, &def_id, body, graph);
            }
            let (members, result_expr) =
                extract_element_body_summary(SysmlElementKind::Occurrence, def.body.as_deref());
            graph.generic_elements.insert(
                def_id.clone(),
                SysmlElement {
                    id: def_id,
                    name,
                    kind: SysmlElementKind::Occurrence,
                    is_def: true,
                    short_id,
                    type_ref: None,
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
        other_kind => {
            if let Some(elem_kind) = map_def_kind(other_kind) {
                let short_id = def.id.short_name.as_ref().map(|n| n.value.clone());
                let specializes: Vec<ElementId> = def
                    .specializes
                    .iter()
                    .filter_map(target_ref_to_element_id)
                    .collect();
                let doc = extract_doc_from_members(def.body.as_deref());
                let custom_keywords = all_custom_keywords(&def.prefix.metadata);
                let custom_keyword = custom_keywords.first().cloned();
                if other_kind == DefKind::Metadata {
                    extract_semantic_metadata_def(
                        &def_id,
                        &name,
                        short_id.clone(),
                        &specializes,
                        def.body.as_deref(),
                        span.clone(),
                        graph,
                    );
                }
                extract_nested_metadata_from_body(&def_id, def.body.as_deref(), file, graph);
                if let Some(body) = &def.body {
                    extract_body_verifications(file, &def_id, body, graph);
                    if matches!(other_kind, DefKind::Occurrence | DefKind::Individual) {
                        let seq = extract_sequence_body(file, &def_id, body);
                        let has_sequence = !seq.messages.is_empty()
                            || !seq.orders.is_empty()
                            || !seq.gates.is_empty()
                            || seq.lifelines.iter().any(|l| !l.events.is_empty());
                        if has_sequence {
                            graph.sequences.insert(
                                def_id.clone(),
                                SequenceNode {
                                    id: def_id.clone(),
                                    name: name.clone(),
                                    is_def: true,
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
                    if elem_kind == SysmlElementKind::AnalysisCase {
                        extract_trade_study(
                            file,
                            &def_id,
                            &name,
                            def.specializes
                                .first()
                                .and_then(target_ref_to_element_id)
                                .as_ref(),
                            Some(body),
                            span.clone(),
                            graph,
                        );
                    }
                    if matches!(
                        elem_kind,
                        SysmlElementKind::UseCase
                            | SysmlElementKind::Case
                            | SysmlElementKind::AnalysisCase
                            | SysmlElementKind::VerificationCase
                            | SysmlElementKind::Concern
                            | SysmlElementKind::Viewpoint
                            | SysmlElementKind::Occurrence
                            | SysmlElementKind::Item
                            | SysmlElementKind::Timeslice
                            | SysmlElementKind::Snapshot
                    ) {
                        extract_generic_body_members(file, &def_id, body, graph);
                    }
                }
                let (members, result_expr) =
                    extract_element_body_summary(elem_kind, def.body.as_deref());
                if other_kind == DefKind::Connection {
                    let owner_scope = scope.cloned().unwrap_or_else(|| ElementId::new(""));
                    graph.connections.extend(
                        crate::extract::structure::build_connection_def_edges(
                            &owner_scope,
                            &def_id,
                            &name,
                            def.body.as_deref(),
                            span.clone(),
                        ),
                    );
                }
                graph.generic_elements.insert(
                    def_id.clone(),
                    SysmlElement {
                        id: def_id,
                        name,
                        kind: elem_kind,
                        is_def: true,
                        short_id,
                        type_ref: None,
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
