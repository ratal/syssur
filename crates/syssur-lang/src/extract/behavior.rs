use crate::ast_util::{
    detect_feature_origin, end_target_display, extract_doc_from_members, extract_usage_ref_target,
    extract_usage_specializes, first_type_ref, format_expr, format_param_usage,
    format_payload_part, target_ref_display, target_ref_to_element_id, unwrap_paren_expr,
    usage_name,
};
use crate::extract::metadata::{extract_nested_metadata_from_body, extract_prefix_metadata};
use crate::extract::structure::{build_connection_edges, build_port_usage};
use std::collections::BTreeMap;
use sysmlv2_syntax::ast::{
    Expr, ExprKind, FeatureSpecialization, Member, MemberKind, StateSubactionKind, TriggerKind,
    Usage, UsageDetail, UsageKind,
};
use syssur_model::{
    ActionNode, ActionNodeKind, ConnectionEdge, DefinitionGraph, ElementId, FeatureOrigin,
    PortDirection, PortUsage, RelationshipKind, SequenceEvent, SequenceLifeline, SequenceMessage,
    SequenceOrder, Span, StateNode, SuccessionEdge, TransitionEdge,
};

pub(crate) struct ExtractedStateBody {
    pub(crate) children: Vec<StateNode>,
    pub(crate) entry_action: Option<String>,
    pub(crate) do_action: Option<String>,
    pub(crate) exit_action: Option<String>,
    pub(crate) owned_features: Vec<String>,
}

pub(crate) struct ExtractedSequenceBody {
    pub(crate) lifelines: Vec<SequenceLifeline>,
    pub(crate) messages: Vec<SequenceMessage>,
    pub(crate) orders: Vec<SequenceOrder>,
    pub(crate) gates: Vec<SequenceEvent>,
}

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

fn sequence_usage_name(u: &Usage) -> Option<String> {
    // Prefer redefined feature short name when explicit name is absent or when an event
    // references an action/behavior and redefines a specification event (`event a.b :>> ev`).
    if let Some(n) = usage_name(u) {
        return Some(n);
    }
    match detect_feature_origin(u) {
        FeatureOrigin::Redefined(t) | FeatureOrigin::Subsetted(t) => {
            Some(t.short_name().to_string())
        }
        FeatureOrigin::Owned | FeatureOrigin::Inherited(_) => {
            extract_usage_ref_target(u).map(|t| t.short_name().to_string())
        }
    }
}

fn sequence_event_name(ev: &Usage) -> Option<String> {
    if let Some(n) = usage_name(ev) {
        return Some(n);
    }
    for spec in &ev.declaration.specializations {
        if let FeatureSpecialization::Redefines(targets) = spec {
            if let Some(id) = targets.first().and_then(target_ref_to_element_id) {
                return Some(id.short_name().to_string());
            }
        }
    }
    extract_usage_ref_target(ev).map(|t| t.short_name().to_string())
}

fn extract_flow_end_endpoints(body: &[Member]) -> Option<(String, String)> {
    let mut source = None;
    let mut target = None;
    for m in body {
        let MemberKind::Usage(u) = &m.kind else {
            continue;
        };
        if !u.prefix.is_end {
            continue;
        }
        let mut role = usage_name(u);
        if role.is_none() {
            for spec in &u.declaration.specializations {
                if let FeatureSpecialization::Redefines(ts) | FeatureSpecialization::Subsets(ts) =
                    spec
                {
                    if let Some(id) = ts.first().and_then(target_ref_to_element_id) {
                        role = Some(id.short_name().to_string());
                        break;
                    }
                }
            }
        }
        let endpoint = u
            .declaration
            .specializations
            .iter()
            .find_map(|s| match s {
                FeatureSpecialization::References(t) => Some(target_ref_display(t)),
                _ => None,
            })
            .or_else(|| end_target_display(u));
        match (role.as_deref(), endpoint) {
            (Some("source"), Some(ep)) => source = Some(ep),
            (Some("target"), Some(ep)) => target = Some(ep),
            (_, Some(ep)) if source.is_none() => source = Some(ep),
            (_, Some(ep)) if target.is_none() => target = Some(ep),
            _ => {}
        }
    }
    Some((source?, target?))
}

pub(crate) fn extract_sequence_body(
    file: &str,
    owner: &ElementId,
    body: &[Member],
) -> ExtractedSequenceBody {
    let mut lifelines = Vec::new();
    let mut messages = Vec::new();
    let mut flow_messages = Vec::new();
    let mut orders = Vec::new();
    let mut gates = Vec::new();
    let mut msg_starts: BTreeMap<String, (String, Span)> = BTreeMap::new();
    let mut msg_dones: BTreeMap<String, String> = BTreeMap::new();

    for m in body {
        let mspan = Span::new(file, m.span.start as usize, m.span.end as usize);
        let MemberKind::Usage(u) = &m.kind else {
            continue;
        };
        match u.kind {
            UsageKind::Part => {
                let Some(name) = sequence_usage_name(u) else {
                    continue;
                };
                let lifeline_id = owner.child(&name);
                let type_def = first_type_ref(u).map(|(id, _)| id);
                let mut events = Vec::new();
                let mut prev_ev: Option<String> = None;

                if let Some(part_body) = &u.body {
                    for ev_member in part_body {
                        let ev_span = Span::new(
                            file,
                            ev_member.span.start as usize,
                            ev_member.span.end as usize,
                        );
                        let MemberKind::Usage(ev) = &ev_member.kind else {
                            continue;
                        };
                        if matches!(ev.kind, UsageKind::Event | UsageKind::Occurrence) {
                            if let Some(ev_name) = sequence_event_name(ev) {
                                events.push(SequenceEvent {
                                    id: lifeline_id.child(&ev_name),
                                    name: ev_name.clone(),
                                    span: ev_span.clone(),
                                });
                                if let Some(val) = &ev.value {
                                    if let ExprKind::ChainStep { target, member } = &val.expr.kind {
                                        if let ExprKind::Ref(qn) = &target.kind {
                                            let msg_name = qn.to_display_string();
                                            let m_short = msg_name
                                                .rsplit("::")
                                                .next()
                                                .unwrap_or(&msg_name)
                                                .to_string();
                                            let prop = target_ref_display(member);
                                            let qualified_ev = format!("{name}.{ev_name}");
                                            if prop.eq_ignore_ascii_case("start") {
                                                msg_starts.insert(
                                                    m_short,
                                                    (qualified_ev, ev_span.clone()),
                                                );
                                            } else if prop.eq_ignore_ascii_case("done")
                                                || prop.eq_ignore_ascii_case("end")
                                            {
                                                msg_dones.insert(m_short, qualified_ev);
                                            }
                                        }
                                    }
                                }
                                if ev_member.leading_then {
                                    if let Some(ref prev) = prev_ev {
                                        orders.push(SequenceOrder {
                                            before: format!("{name}.{prev}"),
                                            after: format!("{name}.{ev_name}"),
                                            span: ev_span,
                                        });
                                    }
                                }
                                prev_ev = Some(ev_name);
                            }
                        } else if let UsageDetail::Succession { source, target } = &ev.detail {
                            let src_opt = source
                                .as_ref()
                                .map(|s| target_ref_display(&s.target))
                                .or_else(|| prev_ev.clone());
                            if let Some(src_raw) = src_opt {
                                let dst_raw = target_ref_display(&target.target);
                                let before = if src_raw.contains('.') {
                                    src_raw
                                } else {
                                    format!("{name}.{src_raw}")
                                };
                                let after = if dst_raw.contains('.') {
                                    dst_raw.clone()
                                } else {
                                    format!("{name}.{dst_raw}")
                                };
                                orders.push(SequenceOrder {
                                    before,
                                    after,
                                    span: ev_span,
                                });
                                prev_ev = Some(dst_raw);
                            }
                        }
                    }
                }

                lifelines.push(SequenceLifeline {
                    id: lifeline_id,
                    name,
                    type_def,
                    events,
                    span: mspan,
                });
            }
            UsageKind::Event => {
                if let Some(ev_name) = sequence_event_name(u) {
                    gates.push(SequenceEvent {
                        id: owner.child(&ev_name),
                        name: ev_name,
                        span: mspan,
                    });
                }
            }
            UsageKind::Message | UsageKind::Flow | UsageKind::SuccessionFlow => {
                let msg_name = sequence_usage_name(u);
                let target_vec = if u.kind == UsageKind::Message {
                    &mut messages
                } else {
                    &mut flow_messages
                };
                if let UsageDetail::Flow {
                    payload,
                    source,
                    target,
                } = &u.detail
                {
                    let ends = match (
                        source.as_ref().map(|fe| target_ref_display(&fe.target)),
                        target.as_ref().map(|fe| target_ref_display(&fe.target)),
                    ) {
                        (Some(s), Some(t)) => Some((s, t)),
                        _ => u.body.as_deref().and_then(extract_flow_end_endpoints),
                    };
                    if let Some((src, dst)) = ends {
                        target_vec.push(SequenceMessage {
                            id: owner.child(&format!("msg_{}", target_vec.len())),
                            name: msg_name,
                            payload: payload.as_deref().and_then(format_payload_part),
                            source: src,
                            target: dst,
                            span: mspan,
                        });
                    }
                } else if let Some((src, dst)) =
                    u.body.as_deref().and_then(extract_flow_end_endpoints)
                {
                    target_vec.push(SequenceMessage {
                        id: owner.child(&format!("msg_{}", target_vec.len())),
                        name: msg_name,
                        payload: None,
                        source: src,
                        target: dst,
                        span: mspan,
                    });
                }
            }
            _ => {
                if let UsageDetail::Succession {
                    source: Some(src),
                    target,
                } = &u.detail
                {
                    orders.push(SequenceOrder {
                        before: target_ref_display(&src.target),
                        after: target_ref_display(&target.target),
                        span: mspan,
                    });
                }
            }
        }
    }

    // Synthesize outside-bound messages (`event ev1 = msg.start;` / `event ev2 = msg.done;`)
    // when the message itself is inherited from a specialized sequence definition.
    for (msg_name, (src_ev, sp)) in msg_starts {
        let already = messages
            .iter()
            .any(|m| m.name.as_deref() == Some(msg_name.as_str()));
        if !already {
            if let Some(dst_ev) = msg_dones.get(&msg_name) {
                messages.push(SequenceMessage {
                    id: owner.child(&format!("msg_{}", messages.len())),
                    name: Some(msg_name),
                    payload: None,
                    source: src_ev,
                    target: dst_ev.clone(),
                    span: sp,
                });
            }
        }
    }

    // Include flow-realized messages (`flow :>> publish_message ...`) only when the block
    // genuinely defines an interaction sequence (lifeline events, explicit messages, or orders),
    // so ordinary structural part definitions with item flows are not misclassified as sequences.
    let is_interaction = !messages.is_empty()
        || !orders.is_empty()
        || !gates.is_empty()
        || lifelines.iter().any(|l| !l.events.is_empty());
    if is_interaction {
        for mut fm in flow_messages {
            fm.id = owner.child(&format!("msg_{}", messages.len()));
            messages.push(fm);
        }
    }

    ExtractedSequenceBody {
        lifelines,
        messages,
        orders,
        gates,
    }
}

pub(crate) fn format_action_usage_detail(usage: &Usage) -> Option<String> {
    match &usage.detail {
        UsageDetail::Accept {
            payload,
            trigger,
            via,
        } => {
            let what = if let Some(trig) = trigger {
                let kw = match trig.kind {
                    TriggerKind::At => "at",
                    TriggerKind::After => "after",
                    TriggerKind::When => "when",
                };
                format!("{kw} {}", format_expr(&trig.expr))
            } else {
                format_trigger_detail(&usage.detail).unwrap_or_else(|| {
                    payload
                        .id
                        .name
                        .as_ref()
                        .map(|n| n.value.clone())
                        .unwrap_or_else(|| "signal".to_string())
                })
            };
            let via_str = via
                .as_deref()
                .map(|v| format!(" via {}", format_expr(v)))
                .unwrap_or_default();
            Some(format!("accept {what}{via_str}"))
        }
        UsageDetail::Send { payload, via, to } => {
            let via_s = via
                .as_deref()
                .map(|v| format!(" via {}", format_expr(v)))
                .unwrap_or_default();
            let to_s = to
                .as_deref()
                .map(|t| format!(" to {}", format_expr(t)))
                .unwrap_or_default();
            if let Some(p) = payload.as_deref() {
                Some(format!("send {}{via_s}{to_s}", format_expr(p)))
            } else if !via_s.is_empty() || !to_s.is_empty() {
                Some(format!("send{via_s}{to_s}"))
            } else {
                None
            }
        }
        UsageDetail::Assign { target, value } => Some(format!(
            "assign {} := {}",
            format_expr(target),
            format_expr(value)
        )),
        UsageDetail::IfNode { cond, .. } => Some(format!("if {}", format_expr(cond))),
        UsageDetail::WhileLoop { cond, until, .. } => {
            let head = cond
                .as_deref()
                .map(|c| format!("while {}", format_expr(c)))
                .unwrap_or_else(|| "loop".to_string());
            let tail = until
                .as_deref()
                .map(|u| format!(" until {}", format_expr(u)))
                .unwrap_or_default();
            Some(format!("{head}{tail}"))
        }
        UsageDetail::ForLoop { var, seq, .. } => {
            let vname = var
                .id
                .name
                .as_ref()
                .or(var.id.short_name.as_ref())
                .map(|n| n.value.as_str())
                .unwrap_or("item");
            Some(format!("for {vname} in {}", format_expr(seq)))
        }
        _ if usage.kind == UsageKind::Perform => {
            let tgt = usage_name(usage)
                .or_else(|| first_type_ref(usage).map(|(t, _)| t.short_name().to_string()))
                .or_else(|| extract_usage_ref_target(usage).map(|t| t.short_name().to_string()))?;
            Some(format!("perform {tgt}"))
        }
        _ => None,
    }
}

fn expr_as_feature_ref(expr: &Expr) -> Option<String> {
    let e = unwrap_paren_expr(expr);
    match &e.kind {
        ExprKind::Ref(qn) => Some(qn.to_display_string()),
        ExprKind::ChainStep { target, member } => {
            let base = expr_as_feature_ref(target)?;
            Some(format!("{base}.{}", target_ref_display(member)))
        }
        _ => None,
    }
}

fn collect_param_value_bindings(
    child_name: &str,
    body: Option<&[Member]>,
    file: &str,
    out: &mut Vec<(String, String, Span)>,
) {
    let Some(members) = body else {
        return;
    };
    for m in members {
        let MemberKind::Usage(u) = &m.kind else {
            continue;
        };
        if u.prefix.direction.is_none()
            || matches!(
                &u.detail,
                UsageDetail::Flow { .. }
                    | UsageDetail::Succession { .. }
                    | UsageDetail::Transition { .. }
                    | UsageDetail::Connector { .. }
                    | UsageDetail::Binding { .. }
            )
        {
            continue;
        }
        let Some(val) = &u.value else {
            continue;
        };
        let Some(rhs_ref) = expr_as_feature_ref(&val.expr) else {
            continue;
        };
        if rhs_ref == "this" {
            continue;
        }
        let param_name = usage_name(u).or_else(|| match detect_feature_origin(u) {
            FeatureOrigin::Redefined(t) | FeatureOrigin::Subsetted(t) => {
                Some(t.short_name().to_string())
            }
            _ => None,
        });
        if let Some(pname) = param_name {
            let cspan = Span::new(file, m.span.start as usize, m.span.end as usize);
            out.push((rhs_ref, format!("{child_name}.{pname}"), cspan));
        }
    }
}

pub(crate) fn extract_action_body(
    file: &str,
    owner_action: &ElementId,
    body: Option<&[Member]>,
    graph: &mut DefinitionGraph,
) -> (Vec<ActionNode>, Vec<PortUsage>, Option<String>) {
    let Some(members) = body else {
        return (Vec::new(), Vec::new(), None);
    };
    let mut children = Vec::new();
    let mut params = Vec::new();
    let mut return_param: Option<String> = None;
    let mut prev_node: Option<String> = None;
    let mut prev_is_branching = false;
    let mut has_start = false;
    let mut has_done = false;
    let mut synthetic_start_span = Span::new(file, 0, 0);
    let mut synthetic_done_span = Span::new(file, 0, 0);
    let mut implicit_bindings: Vec<(String, String, Span)> = Vec::new();

    for m in members {
        let mspan = Span::new(file, m.span.start as usize, m.span.end as usize);
        match &m.kind {
            MemberKind::Return(r) => {
                if return_param.is_none() {
                    return_param = format_param_usage(r);
                }
                if let Some(mut param) = build_port_usage(owner_action, r, mspan, graph) {
                    param.direction = PortDirection::Out;
                    params.push(param);
                }
            }
            MemberKind::InitialNode(qn) => {
                let target_name = qn.to_display_string();
                if target_name == "start" {
                    has_start = true;
                    synthetic_start_span = mspan.clone();
                    prev_node = Some("start".to_string());
                    prev_is_branching = false;
                } else {
                    has_start = true;
                    synthetic_start_span = mspan.clone();
                    graph.successions.push(SuccessionEdge {
                        id: owner_action.child(&format!("succ_start_{}", graph.successions.len())),
                        owner_scope: owner_action.clone(),
                        source: "start".to_string(),
                        target: target_name.clone(),
                        guard: None,
                        span: mspan,
                    });
                    prev_node = Some(target_name);
                    prev_is_branching = false;
                }
            }
            MemberKind::Usage(u) => {
                let kind_opt = match u.kind {
                    UsageKind::Action => Some(ActionNodeKind::Action),
                    UsageKind::Calc => Some(ActionNodeKind::Action),
                    UsageKind::Perform => Some(ActionNodeKind::Perform),
                    UsageKind::Accept => Some(ActionNodeKind::Accept),
                    UsageKind::Send => Some(ActionNodeKind::Send),
                    UsageKind::Assign => Some(ActionNodeKind::Assign),
                    UsageKind::IfNode => Some(ActionNodeKind::If),
                    UsageKind::WhileLoop => Some(ActionNodeKind::WhileLoop),
                    UsageKind::ForLoop => Some(ActionNodeKind::ForLoop),
                    UsageKind::Fork => Some(ActionNodeKind::Fork),
                    UsageKind::Join => Some(ActionNodeKind::Join),
                    UsageKind::Decide => Some(ActionNodeKind::Decide),
                    UsageKind::Merge => Some(ActionNodeKind::Merge),
                    UsageKind::Terminate => Some(ActionNodeKind::Terminate),
                    _ => None,
                };
                if let Some(nk) = kind_opt {
                    let detail = format_action_usage_detail(u);
                    let name = usage_name(u)
                        .or_else(|| {
                            if nk == ActionNodeKind::Perform {
                                extract_usage_ref_target(u)
                                    .or_else(|| first_type_ref(u).map(|(id, _)| id))
                                    .map(|id| id.short_name().to_string())
                            } else {
                                None
                            }
                        })
                        .or_else(|| detail.clone())
                        .unwrap_or_else(|| format!("{nk:?}_{}", children.len()));
                    let child_id = owner_action.child(&name);
                    let umods = crate::ast_util::usage_modifiers(None, u);
                    if umods.is_variation || umods.is_variant {
                        graph.element_modifiers.insert(child_id.clone(), umods);
                    }
                    extract_prefix_metadata(&u.prefix.metadata, &child_id, &mspan, graph);
                    extract_nested_metadata_from_body(&child_id, u.body.as_deref(), file, graph);
                    let doc = extract_doc_from_members(u.body.as_deref());
                    let type_def = if matches!(nk, ActionNodeKind::Action | ActionNodeKind::Perform)
                    {
                        first_type_ref(u)
                            .map(|(id, _)| id)
                            .or_else(|| extract_usage_ref_target(u))
                    } else {
                        None
                    };
                    let (mut nested, mut child_params, child_ret) = match &u.detail {
                        UsageDetail::IfNode {
                            then_body,
                            else_body,
                            ..
                        } => {
                            let (mut then_nodes, then_params, then_ret) = extract_action_body(
                                file,
                                &child_id.child("then"),
                                then_body.body.as_deref(),
                                graph,
                            );
                            if let Some(eb) = else_body {
                                let (else_nodes, _, _) = extract_action_body(
                                    file,
                                    &child_id.child("else"),
                                    eb.body.as_deref(),
                                    graph,
                                );
                                then_nodes.extend(else_nodes);
                            }
                            (then_nodes, then_params, then_ret)
                        }
                        UsageDetail::WhileLoop { body, .. } | UsageDetail::ForLoop { body, .. } => {
                            extract_action_body(file, &child_id, body.body.as_deref(), graph)
                        }
                        _ => extract_action_body(file, &child_id, u.body.as_deref(), graph),
                    };
                    if matches!(
                        &u.detail,
                        UsageDetail::IfNode { .. }
                            | UsageDetail::WhileLoop { .. }
                            | UsageDetail::ForLoop { .. }
                    ) {
                        if let Some(ref b) = u.body {
                            let (extra, extra_p, _) =
                                extract_action_body(file, &child_id, Some(b), graph);
                            if nested.is_empty() {
                                nested = extra;
                            }
                            if child_params.is_empty() {
                                child_params = extra_p;
                            }
                        }
                    }
                    collect_param_value_bindings(
                        &name,
                        u.body.as_deref(),
                        file,
                        &mut implicit_bindings,
                    );
                    if let UsageDetail::Send { payload, to, .. } = &u.detail {
                        if let Some(p_ref) = payload.as_deref().and_then(expr_as_feature_ref) {
                            if p_ref != "this" {
                                implicit_bindings.push((
                                    p_ref,
                                    format!("{name}.payload"),
                                    mspan.clone(),
                                ));
                            }
                        }
                        if let Some(t_ref) = to.as_deref().and_then(expr_as_feature_ref) {
                            if t_ref != "this" {
                                implicit_bindings.push((
                                    t_ref,
                                    format!("{name}.receiver"),
                                    mspan.clone(),
                                ));
                            }
                        }
                    }
                    if m.leading_then {
                        if let Some(ref prev) = prev_node {
                            graph.successions.push(SuccessionEdge {
                                id: owner_action
                                    .child(&format!("succ_{}", graph.successions.len())),
                                owner_scope: owner_action.clone(),
                                source: prev.clone(),
                                target: name.clone(),
                                guard: None,
                                span: mspan.clone(),
                            });
                        }
                    }
                    children.push(ActionNode {
                        id: child_id,
                        name: name.clone(),
                        kind: nk,
                        is_def: false,
                        type_def,
                        specializes: vec![],
                        params: child_params,
                        detail,
                        return_param: child_ret,
                        doc,
                        children: nested,
                        span: mspan,
                    });
                    prev_node = Some(name);
                    prev_is_branching = matches!(nk, ActionNodeKind::Fork | ActionNodeKind::Decide);
                    continue;
                }

                if matches!(u.kind, UsageKind::AssertConstraint | UsageKind::Constraint) {
                    crate::extract::extract_top_level_usage(
                        file,
                        Some(owner_action),
                        m.visibility,
                        u,
                        mspan,
                        graph,
                    );
                    continue;
                }

                if u.prefix.direction.is_some()
                    && !matches!(
                        &u.detail,
                        UsageDetail::Flow { .. }
                            | UsageDetail::Succession { .. }
                            | UsageDetail::Transition { .. }
                            | UsageDetail::Connector { .. }
                            | UsageDetail::Binding { .. }
                    )
                {
                    if let Some(param) = build_port_usage(owner_action, u, mspan.clone(), graph) {
                        extract_prefix_metadata(&u.prefix.metadata, &param.id, &mspan, graph);
                        params.push(param);
                        continue;
                    }
                }

                match &u.detail {
                    UsageDetail::Succession { source, target } => {
                        let src_name = source
                            .as_ref()
                            .map(|s| target_ref_display(&s.target))
                            .or_else(|| prev_node.clone());
                        let dst_name = target_ref_display(&target.target);
                        if let Some(src) = src_name {
                            if src == "start" {
                                has_start = true;
                                synthetic_start_span = mspan.clone();
                            }
                            if dst_name == "done" {
                                has_done = true;
                                synthetic_done_span = mspan.clone();
                            }
                            graph.successions.push(SuccessionEdge {
                                id: owner_action
                                    .child(&format!("succ_{}", graph.successions.len())),
                                owner_scope: owner_action.clone(),
                                source: src,
                                target: dst_name.clone(),
                                guard: None,
                                span: mspan,
                            });
                            if !(source.is_none() && prev_is_branching) {
                                prev_node = Some(dst_name);
                                prev_is_branching = false;
                            }
                        }
                    }
                    UsageDetail::Transition {
                        source,
                        guard,
                        target,
                        ..
                    } => {
                        let src_name = source
                            .as_ref()
                            .map(target_ref_display)
                            .or_else(|| prev_node.clone());
                        if let (Some(src), Some(tgt)) = (src_name, target) {
                            let dst_name = target_ref_display(&tgt.target);
                            if src == "start" {
                                has_start = true;
                                synthetic_start_span = mspan.clone();
                            }
                            if dst_name == "done" {
                                has_done = true;
                                synthetic_done_span = mspan.clone();
                            }
                            let guard_text = guard.as_deref().map(format_expr);
                            graph.successions.push(SuccessionEdge {
                                id: owner_action
                                    .child(&format!("succ_{}", graph.successions.len())),
                                owner_scope: owner_action.clone(),
                                source: src,
                                target: dst_name.clone(),
                                guard: guard_text,
                                span: mspan,
                            });
                            if !(source.is_none() && prev_is_branching) {
                                prev_node = Some(dst_name);
                                prev_is_branching = false;
                            }
                        }
                    }
                    UsageDetail::Flow { .. }
                    | UsageDetail::Connector { .. }
                    | UsageDetail::Binding { .. } => {
                        graph
                            .connections
                            .extend(build_connection_edges(owner_action, u, mspan));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    if has_start && !children.iter().any(|c| c.kind == ActionNodeKind::Start) {
        children.insert(
            0,
            ActionNode {
                id: owner_action.child("start"),
                name: "start".to_string(),
                kind: ActionNodeKind::Start,
                is_def: false,
                type_def: None,
                specializes: vec![],
                params: Vec::new(),
                detail: None,
                return_param: None,
                doc: None,
                children: Vec::new(),
                span: synthetic_start_span,
            },
        );
    }
    if has_done && !children.iter().any(|c| c.kind == ActionNodeKind::Done) {
        children.push(ActionNode {
            id: owner_action.child("done"),
            name: "done".to_string(),
            kind: ActionNodeKind::Done,
            is_def: false,
            type_def: None,
            specializes: vec![],
            params: Vec::new(),
            detail: None,
            return_param: None,
            doc: None,
            children: Vec::new(),
            span: synthetic_done_span,
        });
    }

    for (idx, (src_ref, dst_ref, bspan)) in implicit_bindings.into_iter().enumerate() {
        let already_exists = graph.connections.iter().any(|c| {
            c.owner_scope == *owner_action
                && c.kind == RelationshipKind::Binding
                && ((c.source_path == src_ref && c.target_path == dst_ref)
                    || (c.source_path == dst_ref && c.target_path == src_ref))
        });
        if !already_exists {
            graph.connections.push(ConnectionEdge {
                id: owner_action.child(&format!("param_bind_{idx}")),
                name: None,
                kind: RelationshipKind::Binding,
                interface_def: None,
                owner_scope: owner_action.clone(),
                source_path: src_ref,
                target_path: dst_ref,
                end_labels: None,
                is_definition: false,
                span: bspan,
            });
        }
    }

    (children, params, return_param)
}
