use super::*;

// Formatting into String is infallible; ignored fmt results below are intentional.

pub(crate) fn emit_interaction(
    ctx: &mut EmitCtx<'_>,
    el: &V1Element,
    local_v2: &str,
    qn: Option<String>,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    let _ = writeln!(out, "{indent}occurrence def {local_v2} {{");
    let next_indent = format!("{indent}    ");
    ctx.emit_migration_source(out, &next_indent, el);

    let children: Vec<V1Element> = el
        .children_ids
        .iter()
        .filter_map(|cid| ctx.v1.get(cid).cloned())
        .collect();

    // 1. Collect lifelines in declaration order with unique v2 names
    let lifelines: Vec<V1Element> = children
        .iter()
        .filter(|c| c.kind == V1Kind::Lifeline)
        .cloned()
        .collect();
    let mut ll_v2_by_id: HashMap<String, String> = HashMap::new();
    let mut used_ll = HashSet::new();
    for (idx, ll) in lifelines.iter().enumerate() {
        let base = if ll.name.is_empty() {
            format!("lifeline{}", idx + 1)
        } else {
            ll.name.clone()
        };
        let uniq = unique_name(&base, &mut used_ll);
        ll_v2_by_id.insert(ll.xmi_id.clone(), format_v2_name(&uniq));
    }

    // 2. Walk fragments (including inside CombinedFragment -> InteractionOperand) in order
    //    to collect per-lifeline event occurrences and CombinedFragment summaries.
    let mut collector = FragmentCollector {
        ll_v2_by_id: &ll_v2_by_id,
        events_per_ll: BTreeMap::new(),
        event_loc: HashMap::new(),
        used_ev_per_ll: HashMap::new(),
        cf_docs: Vec::new(),
        ev_seq: 1,
    };
    collect_interaction_fragments(ctx, el, &mut collector);

    // Emit CombinedFragment docs first so operator/operand guards are preserved cleanly
    for doc_line in &collector.cf_docs {
        let _ = writeln!(out, "{next_indent}doc /* {doc_line} */");
    }

    // 3. Emit each lifeline as `part <ll> [: <Type>] { event occurrence ...; then event occurrence ...; }`
    for ll in &lifelines {
        let ll_v2 = ll_v2_by_id
            .get(&ll.xmi_id)
            .cloned()
            .unwrap_or_else(|| format_v2_name(&ll.name));
        let ll_type = resolve_lifeline_type(ctx, ll, current_file)
            .map(|t| format!(" : {t}"))
            .unwrap_or_default();
        let evs = collector
            .events_per_ll
            .get(&ll.xmi_id)
            .cloned()
            .unwrap_or_default();

        if evs.is_empty() {
            let _ = writeln!(out, "{next_indent}part {ll_v2}{ll_type};");
        } else {
            let _ = writeln!(out, "{next_indent}part {ll_v2}{ll_type} {{");
            for (idx, (_, ev_v2)) in evs.iter().enumerate() {
                if idx == 0 {
                    let _ = writeln!(out, "{next_indent}    event occurrence {ev_v2};");
                } else {
                    let _ = writeln!(out, "{next_indent}    then event occurrence {ev_v2};");
                }
            }
            let _ = writeln!(out, "{next_indent}}}");
        }
        ctx.push_entry(
            ll,
            MigrationVerdict::Mapped,
            qn.as_ref().map(|p| format!("{p}::{ll_v2}")),
            Some(current_file.to_string()),
            "Lifeline mapped to `part` participant with ordered `event occurrence`s",
        );
    }

    // 4. Emit Messages (`message <name> [of <Payload>] from <src_ll>.<src_ev> to <dst_ll>.<dst_ev>;`)
    let mut msg_seq = 1usize;
    let mut used_msgs = HashSet::new();
    for ch in &children {
        if ch.kind != V1Kind::Message {
            continue;
        }
        let src_pair = ch
            .send_event_id
            .as_deref()
            .and_then(|id| collector.event_loc.get(id).cloned());
        let dst_pair = ch
            .receive_event_id
            .as_deref()
            .and_then(|id| collector.event_loc.get(id).cloned());
        let (Some((src_ll, src_ev)), Some((dst_ll, dst_ev))) = (src_pair, dst_pair) else {
            continue;
        };
        let base_name = if ch.name.is_empty() {
            let b = format!("msg{msg_seq}");
            msg_seq += 1;
            b
        } else {
            ch.name.clone()
        };
        let uniq_msg = unique_name(&base_name, &mut used_msgs);
        let msg_v2 = format_v2_name(&uniq_msg);
        let payload_part = ch
            .signal_ref_id
            .as_deref()
            .and_then(|sid| {
                ctx.record_cross_pkg_import(sid, current_file);
                ctx.names.qname.get(sid).map(|q| format!(" of {q}"))
            })
            .unwrap_or_default();
        let sort_comment = ch
            .message_sort
            .as_deref()
            .filter(|s| *s != "synchCall")
            .map(|s| format!(" // {s}"))
            .unwrap_or_default();
        let _ = writeln!(
            out,
            "{next_indent}message {msg_v2}{payload_part} from {src_ll}.{src_ev} to {dst_ll}.{dst_ev};{sort_comment}"
        );
        ctx.push_entry(
            ch,
            if sort_comment.is_empty() {
                MigrationVerdict::Mapped
            } else {
                MigrationVerdict::Approximated
            },
            qn.as_ref().map(|p| format!("{p}::{msg_v2}")),
            Some(current_file.to_string()),
            "Message mapped to SysML v2 `message`",
        );
    }

    let _ = writeln!(out, "{indent}}}");
    ctx.push_entry(
        el,
        MigrationVerdict::Mapped,
        qn,
        Some(current_file.to_string()),
        "Interaction mapped to `occurrence def` compatible with SequenceView",
    );
}

pub(super) struct FragmentCollector<'a> {
    pub(super) ll_v2_by_id: &'a HashMap<String, String>,
    pub(super) events_per_ll: BTreeMap<String, Vec<(String, String)>>,
    pub(super) event_loc: HashMap<String, (String, String)>,
    pub(super) used_ev_per_ll: HashMap<String, HashSet<String>>,
    pub(super) cf_docs: Vec<String>,
    pub(super) ev_seq: usize,
}

pub(super) fn collect_interaction_fragments(
    ctx: &EmitCtx<'_>,
    parent: &V1Element,
    collector: &mut FragmentCollector<'_>,
) {
    let children: Vec<V1Element> = parent
        .children_ids
        .iter()
        .filter_map(|cid| ctx.v1.get(cid).cloned())
        .collect();
    for ch in children {
        match ch.kind {
            V1Kind::MessageOccurrenceSpecification => {
                if let Some(ll_id) = ch.covered_ids.first() {
                    if let Some(ll_v2) = collector.ll_v2_by_id.get(ll_id) {
                        let base = if ch.name.is_empty() {
                            let b = format!("ev{}", collector.ev_seq);
                            collector.ev_seq += 1;
                            b
                        } else {
                            ch.name.clone()
                        };
                        let used = collector.used_ev_per_ll.entry(ll_id.clone()).or_default();
                        let uniq = unique_name(&base, used);
                        let ev_v2 = format_v2_name(&uniq);
                        collector
                            .events_per_ll
                            .entry(ll_id.clone())
                            .or_default()
                            .push((ch.xmi_id.clone(), ev_v2.clone()));
                        collector
                            .event_loc
                            .insert(ch.xmi_id.clone(), (ll_v2.clone(), ev_v2));
                    }
                }
            }
            V1Kind::CombinedFragment => {
                let op = ch.interaction_operator.as_deref().unwrap_or("opt");
                let mut operand_guards = Vec::new();
                for oid in &ch.children_ids {
                    if let Some(oper) = ctx.v1.get(oid) {
                        if oper.kind == V1Kind::InteractionOperand {
                            if let Some(ref g) = oper.guard_expr {
                                operand_guards.push(escape_block_comment(g));
                            }
                            collect_interaction_fragments(ctx, oper, collector);
                        }
                    }
                }
                if operand_guards.is_empty() {
                    collector.cf_docs.push(format!("CombinedFragment ({op})"));
                } else {
                    collector.cf_docs.push(format!(
                        "CombinedFragment ({op}): [{}]",
                        operand_guards.join(" | ")
                    ));
                }
            }
            V1Kind::InteractionOperand => {
                collect_interaction_fragments(ctx, &ch, collector);
            }
            _ => {}
        }
    }
}

pub(super) fn resolve_lifeline_type(
    ctx: &mut EmitCtx<'_>,
    ll: &V1Element,
    current_file: &str,
) -> Option<String> {
    let rep_id = ll.represents_id.as_deref()?;
    let rep = ctx.v1.get(rep_id)?.clone();
    if matches!(rep.kind, V1Kind::Property | V1Kind::Port) {
        ctx.type_expr(&rep, current_file)
    } else if matches!(rep.kind, V1Kind::Class | V1Kind::Actor) {
        ctx.record_cross_pkg_import(rep_id, current_file);
        ctx.names.qname.get(rep_id).cloned()
    } else {
        None
    }
}

// ============================================================================
// 4. Operation -> typed `action`
// ============================================================================

pub(crate) fn emit_operation(
    ctx: &mut EmitCtx<'_>,
    el: &V1Element,
    local_v2: &str,
    qn: Option<String>,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    let params: Vec<V1Element> = el
        .children_ids
        .iter()
        .filter_map(|cid| ctx.v1.get(cid).cloned())
        .filter(|c| c.kind == V1Kind::Parameter)
        .collect();

    if params.is_empty() && !ctx.options.trace_ids {
        let _ = writeln!(out, "{indent}action def {local_v2};");
    } else {
        let _ = writeln!(out, "{indent}action def {local_v2} {{");
        let next = format!("{indent}    ");
        ctx.emit_migration_source(out, &next, el);
        let mut used = HashSet::new();
        for p in &params {
            let dir = match p.direction.as_deref().unwrap_or("in") {
                "out" | "return" => "out",
                "inout" => "inout",
                _ => "in",
            };
            let base = if p.name.is_empty() {
                if p.direction.as_deref() == Some("return") {
                    "result".to_string()
                } else {
                    "param".to_string()
                }
            } else {
                p.name.clone()
            };
            let pv2 = format_v2_name(&unique_name(&base, &mut used));
            let typ = ctx
                .type_expr(p, current_file)
                .map(|t| format!(" : {t}"))
                .unwrap_or_default();
            let _ = writeln!(out, "{next}{dir} {pv2}{typ};");
        }
        let _ = writeln!(out, "{indent}}}");
    }

    ctx.push_entry(
        el,
        MigrationVerdict::Mapped,
        qn,
        Some(current_file.to_string()),
        "Operation mapped to typed SysML v2 `action def`",
    );
}

// ============================================================================
// 5. UseCase -> `use case def` (`actor`, `include use case`, `extend`)
// ============================================================================

pub(crate) fn emit_use_case(
    ctx: &mut EmitCtx<'_>,
    el: &V1Element,
    local_v2: &str,
    qn: Option<String>,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    let children: Vec<V1Element> = el
        .children_ids
        .iter()
        .filter_map(|cid| ctx.v1.get(cid).cloned())
        .collect();
    let includes: Vec<&V1Element> = children
        .iter()
        .filter(|c| c.kind == V1Kind::Include)
        .collect();
    let extends: Vec<&V1Element> = children
        .iter()
        .filter(|c| c.kind == V1Kind::Extend)
        .collect();

    // Find Actors associated with this UseCase via UML Association ends
    let mut actor_ids: Vec<String> = Vec::new();
    for assoc in ctx.v1.elements.values() {
        if assoc.kind != V1Kind::Association {
            continue;
        }
        let end_types: Vec<String> = assoc
            .children_ids
            .iter()
            .filter_map(|cid| ctx.v1.get(cid))
            .filter_map(|p| p.type_ref.clone())
            .collect();
        if end_types.iter().any(|t| t == &el.xmi_id) {
            for t in &end_types {
                if t != &el.xmi_id
                    && ctx.v1.get(t).is_some_and(|e| e.kind == V1Kind::Actor)
                    && !actor_ids.contains(t)
                {
                    actor_ids.push(t.clone());
                }
            }
        }
    }

    let has_body = !includes.is_empty()
        || !extends.is_empty()
        || !actor_ids.is_empty()
        || ctx.options.trace_ids;

    if !has_body {
        let _ = writeln!(out, "{indent}use case def {local_v2};");
    } else {
        let _ = writeln!(out, "{indent}use case def {local_v2} {{");
        let next = format!("{indent}    ");
        ctx.emit_migration_source(out, &next, el);

        let mut used_actors = HashSet::new();
        for aid in &actor_ids {
            if let Some(a_el) = ctx.v1.get(aid).cloned() {
                let raw = if a_el.name.is_empty() {
                    "actor".to_string()
                } else {
                    let mut chars = a_el.name.chars();
                    match chars.next() {
                        Some(first) => format!("{}{}", first.to_ascii_lowercase(), chars.as_str()),
                        None => "actor".to_string(),
                    }
                };
                let av2 = format_v2_name(&unique_name(&raw, &mut used_actors));
                let _ = writeln!(out, "{next}actor {av2};");
            }
        }

        let mut used_inc = HashSet::new();
        for inc in &includes {
            if let Some(add_id) = &inc.behavior_ref_id {
                ctx.record_cross_pkg_import(add_id, current_file);
                if let Some(target_qn) = ctx.names.qname.get(add_id).cloned() {
                    let raw = if inc.name.is_empty() {
                        target_qn
                            .rsplit("::")
                            .next()
                            .unwrap_or("included")
                            .trim_matches('\'')
                            .to_string()
                    } else {
                        inc.name.clone()
                    };
                    let inc_v2 = format_v2_name(&unique_name(&raw, &mut used_inc));
                    let _ = writeln!(out, "{next}include use case {inc_v2} : {target_qn};");
                    ctx.push_entry(
                        inc,
                        MigrationVerdict::Mapped,
                        Some(format!("include {target_qn}")),
                        Some(current_file.to_string()),
                        "UseCase Include mapped to `include use case`",
                    );
                }
            }
        }

        for ext in &extends {
            if let Some(ext_id) = &ext.behavior_ref_id {
                ctx.record_cross_pkg_import(ext_id, current_file);
                let target_qn = ctx
                    .names
                    .qname
                    .get(ext_id)
                    .cloned()
                    .unwrap_or_else(|| ext_id.clone());
                let _ = writeln!(
                    out,
                    "{next}doc /* extends use case {} */",
                    escape_block_comment(&target_qn)
                );
                ctx.push_entry(
                    ext,
                    MigrationVerdict::Approximated,
                    Some(format!("extend {target_qn}")),
                    Some(current_file.to_string()),
                    "UseCase Extend preserved as documentation in `use case def`",
                );
            }
        }

        let _ = writeln!(out, "{indent}}}");
    }

    ctx.push_entry(
        el,
        MigrationVerdict::Mapped,
        qn,
        Some(current_file.to_string()),
        "UseCase mapped to `use case def` with actors, includes, and extends",
    );
}

pub(super) fn unique_name(base: &str, used: &mut HashSet<String>) -> String {
    if used.insert(base.to_string()) {
        return base.to_string();
    }
    let mut n = 2usize;
    loop {
        let cand = format!("{base}_{n}");
        if used.insert(cand.clone()) {
            return cand;
        }
        n += 1;
    }
}
