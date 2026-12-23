use super::*;

pub(super) fn extract_part(ctx: DefinitionContext<'_>) {
    let DefinitionContext {
        file,
        def,
        span,
        id: def_id,
        name,
        graph,
        ..
    } = ctx;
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
            let mspan = Span::new(file, member.span.start as usize, member.span.end as usize);
            match &member.kind {
                MemberKind::Usage(usage) => match usage.kind {
                    UsageKind::Part => {
                        if let Some(pu) = build_part_usage(file, &def_id, usage, mspan, graph) {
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
                        if let Some(port) = build_port_usage(&def_id, usage, mspan.clone(), graph) {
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
                        if let Some(attr) = build_attribute_usage(&def_id, usage, mspan.clone()) {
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
                        extract_geometry_from_usage(&def_id, usage, mspan.clone(), true, graph);
                        if usage.prefix.portion.is_some() || usage.kind == UsageKind::Occurrence {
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
                                if let Some(body_expr) = usage.body.as_deref().and_then(|ms| {
                                    ms.iter().find_map(|m| match &m.kind {
                                        MemberKind::Result(e) => Some(format_expr(e)),
                                        _ => None,
                                    })
                                }) {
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
                            extract_prefix_metadata(&usage.prefix.metadata, &sid, &mspan, graph);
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
                            let st_body =
                                extract_state_body(file, &sid, usage.body.as_deref(), graph);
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
                                let (children, params, return_param) =
                                    extract_action_body(file, &aid, usage.body.as_deref(), graph);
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
