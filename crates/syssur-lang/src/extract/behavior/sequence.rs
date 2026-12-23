use super::*;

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
