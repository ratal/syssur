use super::*;

pub(crate) fn format_state_subaction(
    kind: StateSubactionKind,
    action: Option<&Usage>,
) -> Option<String> {
    let u = action?;
    let label = usage_name(u)
        .or_else(|| first_type_ref(u).map(|(t, _)| t.short_name().to_string()))
        .or_else(|| extract_usage_ref_target(u).map(|t| t.short_name().to_string()))
        .or_else(|| format_action_usage_detail(u))
        .unwrap_or_else(|| match kind {
            StateSubactionKind::Entry => "entry".to_string(),
            StateSubactionKind::Do => "do".to_string(),
            StateSubactionKind::Exit => "exit".to_string(),
        });
    Some(label)
}

pub(crate) fn extract_state_body(
    file: &str,
    owner_state: &ElementId,
    body: Option<&[Member]>,
    graph: &mut DefinitionGraph,
) -> ExtractedStateBody {
    let Some(members) = body else {
        return ExtractedStateBody {
            children: Vec::new(),
            entry_action: None,
            do_action: None,
            exit_action: None,
            owned_features: Vec::new(),
        };
    };
    let mut children = Vec::new();
    let mut entry_action = None;
    let mut do_action = None;
    let mut exit_action = None;
    let mut owned_features = Vec::new();
    let mut prev_state: Option<String> = None;

    for m in members {
        let mspan = Span::new(file, m.span.start as usize, m.span.end as usize);
        match &m.kind {
            MemberKind::StateSubaction { kind, action } => {
                let lbl = format_state_subaction(*kind, action.as_ref());
                match kind {
                    StateSubactionKind::Entry => {
                        entry_action = lbl.or_else(|| Some("entry".to_string()));
                        prev_state = Some("start".to_string());
                    }
                    StateSubactionKind::Do => {
                        if lbl.is_some() {
                            do_action = lbl;
                        }
                    }
                    StateSubactionKind::Exit => {
                        if lbl.is_some() {
                            exit_action = lbl;
                        }
                    }
                }
            }
            MemberKind::InitialNode(qn) => {
                let target_name = qn.to_display_string();
                if target_name != "start" {
                    graph.transitions.push(TransitionEdge {
                        id: owner_state.child(&format!("trans_{}", graph.transitions.len())),
                        owner_scope: owner_state.clone(),
                        name: None,
                        source: "start".to_string(),
                        target: target_name.clone(),
                        trigger: None,
                        guard: None,
                        effect: None,
                        span: mspan,
                    });
                }
                prev_state = Some(target_name);
            }
            MemberKind::Usage(u) => {
                if u.kind == UsageKind::State {
                    let name = usage_name(u).unwrap_or_else(|| "state".to_string());
                    let child_id = owner_state.child(&name);
                    extract_prefix_metadata(&u.prefix.metadata, &child_id, &mspan, graph);
                    extract_nested_metadata_from_body(&child_id, u.body.as_deref(), file, graph);
                    let doc = extract_doc_from_members(u.body.as_deref());
                    let type_def = first_type_ref(u)
                        .map(|(id, _)| id)
                        .or_else(|| extract_usage_ref_target(u));
                    let nested = extract_state_body(file, &child_id, u.body.as_deref(), graph);
                    children.push(StateNode {
                        id: child_id,
                        name: name.clone(),
                        is_def: false,
                        type_def,
                        specializes: extract_usage_specializes(u),
                        is_parallel: u.is_parallel,
                        entry_action: nested.entry_action,
                        do_action: nested.do_action,
                        exit_action: nested.exit_action,
                        owned_features: nested.owned_features,
                        doc,
                        children: nested.children,
                        span: mspan.clone(),
                    });
                    if m.leading_then {
                        if let Some(ref src) = prev_state {
                            graph.transitions.push(TransitionEdge {
                                id: owner_state
                                    .child(&format!("trans_{}", graph.transitions.len())),
                                owner_scope: owner_state.clone(),
                                name: None,
                                source: src.clone(),
                                target: name.clone(),
                                trigger: None,
                                guard: None,
                                effect: None,
                                span: mspan,
                            });
                        }
                    }
                    prev_state = Some(name);
                } else if let UsageDetail::Succession { source, target } = &u.detail {
                    let src_name = source
                        .as_deref()
                        .map(|s| target_ref_display(&s.target))
                        .or_else(|| prev_state.clone());
                    if let Some(src) = src_name {
                        let dst_name = target_ref_display(&target.target);
                        graph.transitions.push(TransitionEdge {
                            id: owner_state.child(&format!("trans_{}", graph.transitions.len())),
                            owner_scope: owner_state.clone(),
                            name: usage_name(u),
                            source: src,
                            target: dst_name.clone(),
                            trigger: None,
                            guard: None,
                            effect: None,
                            span: mspan,
                        });
                        prev_state = Some(dst_name);
                    }
                } else if let UsageDetail::Transition {
                    source,
                    trigger,
                    guard,
                    effect,
                    target,
                    ..
                } = &u.detail
                {
                    let src_name = source
                        .as_ref()
                        .map(target_ref_display)
                        .or_else(|| prev_state.clone());
                    if let (Some(src), Some(tgt)) = (src_name, target) {
                        let dst_name = target_ref_display(&tgt.target);
                        let trigger_str = trigger.as_deref().and_then(format_trigger_detail);
                        let guard_str = guard.as_deref().map(format_expr);
                        let effect_str = effect.as_deref().and_then(format_effect_usage);
                        graph.transitions.push(TransitionEdge {
                            id: owner_state.child(&format!("trans_{}", graph.transitions.len())),
                            owner_scope: owner_state.clone(),
                            name: usage_name(u),
                            source: src,
                            target: dst_name.clone(),
                            trigger: trigger_str,
                            guard: guard_str,
                            effect: effect_str,
                            span: mspan,
                        });
                        prev_state = Some(dst_name);
                    }
                } else {
                    match u.kind {
                        UsageKind::Attribute => {
                            if let Some(attr) = crate::extract::structure::build_attribute_usage(
                                owner_state,
                                u,
                                mspan,
                            ) {
                                owned_features.push(attr.display_label());
                            }
                        }
                        UsageKind::Send | UsageKind::Accept => {
                            if let Some(lbl) =
                                format_action_usage_detail(u).or_else(|| usage_name(u))
                            {
                                owned_features.push(lbl);
                            }
                        }
                        UsageKind::Ref
                        | UsageKind::Item
                        | UsageKind::Occurrence
                        | UsageKind::Action
                        | UsageKind::Perform
                        | UsageKind::Constraint
                        | UsageKind::AssertConstraint
                        | UsageKind::Default => {
                            if let Some(lbl) = crate::ast_util::format_owned_part_feature(u) {
                                owned_features.push(lbl);
                            } else if matches!(
                                u.kind,
                                UsageKind::Constraint | UsageKind::AssertConstraint
                            ) {
                                if let Some(body_expr) = u.body.as_deref().and_then(|ms| {
                                    ms.iter().find_map(|cm| match &cm.kind {
                                        MemberKind::Result(e) => Some(format_expr(e)),
                                        _ => None,
                                    })
                                }) {
                                    owned_features.push(format!("constraint {{ {body_expr} }}"));
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    ExtractedStateBody {
        children,
        entry_action,
        do_action,
        exit_action,
        owned_features,
    }
}

pub(crate) fn format_trigger_detail(detail: &UsageDetail) -> Option<String> {
    let UsageDetail::Accept {
        payload, trigger, ..
    } = detail
    else {
        return None;
    };
    if let Some(trig) = trigger {
        let kw = match trig.kind {
            TriggerKind::At => "at",
            TriggerKind::After => "after",
            TriggerKind::When => "when",
        };
        return Some(format!("{kw} {}", format_expr(&trig.expr)));
    }
    let name = payload
        .id
        .name
        .as_ref()
        .or(payload.id.short_name.as_ref())
        .map(|n| n.value.clone());
    let ty = payload.specializations.iter().find_map(|s| match s {
        FeatureSpecialization::TypedBy(refs) => refs
            .first()
            .and_then(|r| target_ref_to_element_id(&r.target)),
        _ => None,
    });
    match (name, ty) {
        (Some(n), Some(t)) => Some(format!("{n} : {}", t.short_name())),
        (Some(n), None) => Some(n),
        (None, Some(t)) => Some(t.short_name().to_string()),
        (None, None) => None,
    }
}

pub(crate) fn format_effect_usage(u: &Usage) -> Option<String> {
    usage_name(u).or_else(|| first_type_ref(u).map(|(id, _)| id.short_name().to_string()))
}
