use super::*;

// Formatting into String is infallible; ignored fmt results below are intentional.

pub(crate) fn emit_activity(
    ctx: &mut EmitCtx<'_>,
    el: &V1Element,
    local_v2: &str,
    qn: Option<String>,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    let is_tc = is_testcase_el(el);
    let header_kw = if is_tc {
        "verification def"
    } else {
        "action def"
    };
    let _ = writeln!(out, "{indent}{header_kw} {local_v2} {{");
    let next_indent = format!("{indent}    ");
    ctx.emit_migration_source(out, &next_indent, el);

    if is_tc {
        if let Some(reqs) = ctx.verify_objectives.get(&el.xmi_id).cloned() {
            if !reqs.is_empty() {
                let _ = writeln!(out, "{next_indent}objective {{");
                for (_, req_qn) in reqs {
                    let _ = writeln!(out, "{next_indent}    verify {req_qn};");
                }
                let _ = writeln!(out, "{next_indent}}}");
            }
        }
    }

    let children: Vec<V1Element> = el
        .children_ids
        .iter()
        .filter_map(|cid| ctx.v1.get(cid).cloned())
        .collect();

    // 1. Parameters (`ownedParameter`)
    let mut declared_vars: HashSet<String> = HashSet::new();
    let mut param_names: HashMap<String, String> = HashMap::new();
    let mut used_names: HashSet<String> = HashSet::new();
    for ch in &children {
        if ch.kind == V1Kind::Parameter {
            let dir = match ch.direction.as_deref().unwrap_or("in") {
                "out" => "out",
                "inout" => "inout",
                "return" => "return",
                _ => "in",
            };
            let base = if ch.name.is_empty() {
                if dir == "return" {
                    "result".to_string()
                } else {
                    "param".to_string()
                }
            } else {
                ch.name.clone()
            };
            let uniq = unique_name(&base, &mut used_names);
            let p_v2 = format_v2_name(&uniq);
            declared_vars.insert(uniq.clone());
            param_names.insert(ch.xmi_id.clone(), p_v2.clone());
            let typ = ctx
                .type_expr(ch, current_file)
                .map(|t| format!(" : {t}"))
                .unwrap_or_default();
            let _ = writeln!(out, "{next_indent}{dir} {p_v2}{typ};");
        }
    }

    // Pre-scan ControlFlow/ObjectFlow guards for undeclared guard variables
    let mut synth_guard_vars: BTreeSet<String> = BTreeSet::new();
    for ch in &children {
        if matches!(ch.kind, V1Kind::ControlFlow | V1Kind::ObjectFlow) {
            if let Some(ref g) = ch.guard_expr {
                if let Some(clean_g) = sanitize_guard_expr(g) {
                    for id in collect_guard_identifiers(&clean_g) {
                        if !declared_vars.contains(&id) {
                            synth_guard_vars.insert(id);
                        }
                    }
                }
            }
        }
    }
    for var in &synth_guard_vars {
        let v2 = format_v2_name(var);
        let _ = writeln!(out, "{next_indent}attribute {v2} : ScalarValues::Real;");
    }

    // 2. Assign unique local names to Activity nodes (and pins -> owner.pin)
    let mut node_v2: HashMap<String, String> = HashMap::new();
    let mut initial_ids: HashSet<String> = HashSet::new();
    let mut final_ids: HashSet<String> = HashSet::new();
    let mut pin_path: HashMap<String, String> = HashMap::new();
    let mut node_seq = 1usize;

    for ch in &children {
        match ch.kind {
            V1Kind::InitialNode => {
                initial_ids.insert(ch.xmi_id.clone());
            }
            V1Kind::ActivityFinalNode | V1Kind::FlowFinalNode => {
                final_ids.insert(ch.xmi_id.clone());
            }
            V1Kind::ActivityParameterNode => {
                if let Some(ref pref) = ch.parameter_ref_id {
                    if let Some(pv2) = param_names.get(pref) {
                        node_v2.insert(ch.xmi_id.clone(), pv2.clone());
                        continue;
                    }
                }
                let base = if ch.name.is_empty() {
                    let b = format!("paramNode_{node_seq}");
                    node_seq += 1;
                    b
                } else {
                    ch.name.clone()
                };
                let uniq = unique_name(&base, &mut used_names);
                node_v2.insert(ch.xmi_id.clone(), format_v2_name(&uniq));
            }
            V1Kind::DecisionNode
            | V1Kind::MergeNode
            | V1Kind::ForkNode
            | V1Kind::JoinNode
            | V1Kind::CallBehaviorAction
            | V1Kind::CallOperationAction
            | V1Kind::OpaqueAction
            | V1Kind::AcceptEventAction
            | V1Kind::SendSignalAction => {
                let default_prefix = match ch.kind {
                    V1Kind::DecisionNode => "decide",
                    V1Kind::MergeNode => "merge",
                    V1Kind::ForkNode => "fork",
                    V1Kind::JoinNode => "join",
                    _ => "step",
                };
                let base = if ch.name.is_empty() {
                    let b = format!("{default_prefix}_{node_seq}");
                    node_seq += 1;
                    b
                } else {
                    ch.name.clone()
                };
                let uniq = unique_name(&base, &mut used_names);
                let v2 = format_v2_name(&uniq);
                node_v2.insert(ch.xmi_id.clone(), v2.clone());

                // Map child InputPin/OutputPin to `<action>.<pin>`
                let mut used_pins = HashSet::new();
                for pid in &ch.children_ids {
                    if let Some(pin) = ctx.v1.get(pid) {
                        if matches!(pin.kind, V1Kind::InputPin | V1Kind::OutputPin) {
                            let pbase = if pin.name.is_empty() {
                                if pin.kind == V1Kind::InputPin {
                                    "inPin".to_string()
                                } else {
                                    "outPin".to_string()
                                }
                            } else {
                                pin.name.clone()
                            };
                            let puniq = unique_name(&pbase, &mut used_pins);
                            let pv2 = format_v2_name(&puniq);
                            pin_path.insert(pin.xmi_id.clone(), format!("{v2}.{pv2}"));
                        }
                    }
                }
            }
            _ => {}
        }
    }

    // 3. Emit `first start;` if InitialNode is present
    if !initial_ids.is_empty() {
        let _ = writeln!(out, "{next_indent}first start;");
    }

    // 4. Emit control nodes & action nodes
    for ch in &children {
        match ch.kind {
            V1Kind::InitialNode => {
                ctx.push_entry(
                    ch,
                    MigrationVerdict::Mapped,
                    Some("start".to_string()),
                    Some(current_file.to_string()),
                    "InitialNode mapped to `start`",
                );
            }
            V1Kind::ActivityFinalNode | V1Kind::FlowFinalNode => {
                ctx.push_entry(
                    ch,
                    MigrationVerdict::Mapped,
                    Some("done".to_string()),
                    Some(current_file.to_string()),
                    "FinalNode mapped to `done`",
                );
            }
            V1Kind::DecisionNode => {
                if let Some(v2) = node_v2.get(&ch.xmi_id) {
                    let _ = writeln!(out, "{next_indent}decide {v2};");
                    ctx.push_entry(
                        ch,
                        MigrationVerdict::Mapped,
                        Some(v2.clone()),
                        Some(current_file.to_string()),
                        "DecisionNode mapped to `decide`",
                    );
                }
            }
            V1Kind::MergeNode => {
                if let Some(v2) = node_v2.get(&ch.xmi_id) {
                    let _ = writeln!(out, "{next_indent}merge {v2};");
                    ctx.push_entry(
                        ch,
                        MigrationVerdict::Mapped,
                        Some(v2.clone()),
                        Some(current_file.to_string()),
                        "MergeNode mapped to `merge`",
                    );
                }
            }
            V1Kind::ForkNode => {
                if let Some(v2) = node_v2.get(&ch.xmi_id) {
                    let _ = writeln!(out, "{next_indent}fork {v2};");
                    ctx.push_entry(
                        ch,
                        MigrationVerdict::Mapped,
                        Some(v2.clone()),
                        Some(current_file.to_string()),
                        "ForkNode mapped to `fork`",
                    );
                }
            }
            V1Kind::JoinNode => {
                if let Some(v2) = node_v2.get(&ch.xmi_id) {
                    let _ = writeln!(out, "{next_indent}join {v2};");
                    ctx.push_entry(
                        ch,
                        MigrationVerdict::Mapped,
                        Some(v2.clone()),
                        Some(current_file.to_string()),
                        "JoinNode mapped to `join`",
                    );
                }
            }
            V1Kind::CallBehaviorAction
            | V1Kind::CallOperationAction
            | V1Kind::OpaqueAction
            | V1Kind::AcceptEventAction
            | V1Kind::SendSignalAction => {
                if let Some(v2) = node_v2.get(&ch.xmi_id) {
                    emit_activity_action_node(
                        ctx,
                        ch,
                        v2,
                        &pin_path,
                        &next_indent,
                        current_file,
                        out,
                    );
                }
            }
            V1Kind::ActivityPartition => {
                let pname = if ch.name.is_empty() {
                    "Partition"
                } else {
                    ch.name.as_str()
                };
                let covered_names: Vec<String> = ch
                    .covered_ids
                    .iter()
                    .filter_map(|nid| node_v2.get(nid).cloned())
                    .collect();
                let clean = escape_block_comment(pname);
                if covered_names.is_empty() {
                    let _ = writeln!(out, "{next_indent}doc /* Swimlane partition: {clean} */");
                } else {
                    let _ = writeln!(
                        out,
                        "{next_indent}doc /* Swimlane partition {clean}: {} */",
                        covered_names.join(", ")
                    );
                }
                ctx.push_entry(
                    ch,
                    MigrationVerdict::Approximated,
                    Some(format!("partition:{pname}")),
                    Some(current_file.to_string()),
                    "ActivityPartition swimlane preserved as structured documentation",
                );
            }
            _ => {}
        }
    }

    // 5. Emit ControlFlow (`first ... [if ...] then ...;`) and ObjectFlow (`flow ... from ... to ...;`)
    for ch in &children {
        match ch.kind {
            V1Kind::ControlFlow => {
                let Some(src) = ch.source_id.as_deref().and_then(|id| {
                    resolve_act_endpoint(id, &node_v2, &pin_path, &initial_ids, &final_ids)
                }) else {
                    continue;
                };
                let Some(dst) = ch.target_id.as_deref().and_then(|id| {
                    resolve_act_endpoint(id, &node_v2, &pin_path, &initial_ids, &final_ids)
                }) else {
                    continue;
                };
                let mut approximated = false;
                if let Some(ref g) = ch.guard_expr {
                    if let Some(clean_g) = sanitize_guard_expr(g) {
                        let _ = writeln!(out, "{next_indent}first {src} if {clean_g} then {dst};");
                    } else {
                        approximated = true;
                        let _ = writeln!(
                            out,
                            "{next_indent}first {src} then {dst}; // guard: {}",
                            escape_block_comment(g)
                        );
                    }
                } else {
                    let _ = writeln!(out, "{next_indent}first {src} then {dst};");
                }
                ctx.push_entry(
                    ch,
                    if approximated {
                        MigrationVerdict::Approximated
                    } else {
                        MigrationVerdict::Mapped
                    },
                    Some(format!("{src} -> {dst}")),
                    Some(current_file.to_string()),
                    "ControlFlow mapped to SysML v2 `first ... then ...;`",
                );
            }
            V1Kind::ObjectFlow => {
                let Some(src) = ch.source_id.as_deref().and_then(|id| {
                    resolve_act_endpoint(id, &node_v2, &pin_path, &initial_ids, &final_ids)
                }) else {
                    continue;
                };
                let Some(dst) = ch.target_id.as_deref().and_then(|id| {
                    resolve_act_endpoint(id, &node_v2, &pin_path, &initial_ids, &final_ids)
                }) else {
                    continue;
                };
                let of_type = ctx
                    .type_expr(ch, current_file)
                    .map(|t| format!(" of {t}"))
                    .unwrap_or_default();
                let _ = writeln!(out, "{next_indent}flow{of_type} from {src} to {dst};");
                ctx.push_entry(
                    ch,
                    MigrationVerdict::Mapped,
                    Some(format!("flow {src} -> {dst}")),
                    Some(current_file.to_string()),
                    "ObjectFlow mapped to SysML v2 `flow ... from ... to ...;`",
                );
            }
            _ => {}
        }
    }

    let _ = writeln!(out, "{indent}}}");
    ctx.push_entry(
        el,
        MigrationVerdict::Mapped,
        qn,
        Some(current_file.to_string()),
        if is_tc {
            "«TestCase» Activity mapped to `verification def` with full action flow"
        } else {
            "Activity mapped to `action def` with nodes, control flows, and object flows"
        },
    );
}

pub(super) fn resolve_act_endpoint(
    id: &str,
    node_v2: &HashMap<String, String>,
    pin_path: &HashMap<String, String>,
    initial_ids: &HashSet<String>,
    final_ids: &HashSet<String>,
) -> Option<String> {
    if let Some(p) = pin_path.get(id) {
        Some(p.clone())
    } else if let Some(n) = node_v2.get(id) {
        Some(n.clone())
    } else if initial_ids.contains(id) {
        Some("start".to_string())
    } else if final_ids.contains(id) {
        Some("done".to_string())
    } else {
        None
    }
}

pub(super) fn emit_activity_action_node(
    ctx: &mut EmitCtx<'_>,
    ch: &V1Element,
    v2: &str,
    pin_path: &HashMap<String, String>,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    let type_suffix = if ch.kind == V1Kind::CallBehaviorAction {
        ch.behavior_ref_id.as_deref().and_then(|bid| {
            ctx.record_cross_pkg_import(bid, current_file);
            ctx.names.qname.get(bid).map(|qn| format!(" : {qn}"))
        })
    } else {
        None
    }
    .unwrap_or_default();

    let pins: Vec<V1Element> = ch
        .children_ids
        .iter()
        .filter_map(|pid| ctx.v1.get(pid).cloned())
        .filter(|p| matches!(p.kind, V1Kind::InputPin | V1Kind::OutputPin))
        .collect();

    let mut docs: Vec<String> = Vec::new();
    if let Some(ref b) = ch.body_text {
        docs.push(escape_block_comment(b));
    }
    if ch.kind == V1Kind::CallOperationAction {
        if let Some(op_id) = &ch.behavior_ref_id {
            if let Some(op_qn) = ctx.names.qname.get(op_id) {
                docs.push(format!("calls operation {op_qn}"));
            }
        }
    }
    if ch.kind == V1Kind::AcceptEventAction {
        if let Some((sig, _)) = resolve_trigger_signal(ctx, ch, current_file) {
            docs.push(format!("accept event {sig}"));
        }
    }
    if ch.kind == V1Kind::SendSignalAction {
        if let Some(sig_id) = &ch.signal_ref_id {
            if let Some(sig_qn) = ctx.names.qname.get(sig_id) {
                docs.push(format!("send signal {sig_qn}"));
            }
        }
    }

    if pins.is_empty() && docs.is_empty() && !ctx.options.trace_ids {
        let _ = writeln!(out, "{indent}action {v2}{type_suffix};");
    } else {
        let _ = writeln!(out, "{indent}action {v2}{type_suffix} {{");
        let next = format!("{indent}    ");
        ctx.emit_migration_source(out, &next, ch);
        for d in docs {
            let _ = writeln!(out, "{next}doc /* {d} */");
        }
        for pin in &pins {
            let dir = if pin.kind == V1Kind::InputPin {
                "in"
            } else {
                "out"
            };
            let local_pin = pin_path
                .get(&pin.xmi_id)
                .and_then(|p| p.rsplit('.').next())
                .map(str::to_string)
                .unwrap_or_else(|| format_v2_name(&pin.name));
            let typ = ctx
                .type_expr(pin, current_file)
                .map(|t| format!(" : {t}"))
                .unwrap_or_default();
            let _ = writeln!(out, "{next}{dir} {local_pin}{typ};");
        }
        let _ = writeln!(out, "{indent}}}");
    }

    ctx.push_entry(
        ch,
        if ch.body_text.is_some()
            || matches!(
                ch.kind,
                V1Kind::CallOperationAction | V1Kind::AcceptEventAction | V1Kind::SendSignalAction
            )
        {
            MigrationVerdict::Approximated
        } else {
            MigrationVerdict::Mapped
        },
        ctx.names
            .qname
            .get(&ch.xmi_id)
            .cloned()
            .or_else(|| Some(v2.to_string())),
        Some(current_file.to_string()),
        format!("{} mapped to `action` usage", ch.kind.label()),
    );
}

// ============================================================================
// 3. Interaction -> `occurrence def` (SequenceView & syssur-sim compatible)
// ============================================================================
