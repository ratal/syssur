use super::*;

// Formatting into String is infallible; ignored fmt results below are intentional.

pub(crate) fn emit_state_machine(
    ctx: &mut EmitCtx<'_>,
    el: &V1Element,
    local_v2: &str,
    qn: Option<String>,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    let regions: Vec<V1Element> = el
        .children_ids
        .iter()
        .filter_map(|cid| ctx.v1.get(cid).cloned())
        .filter(|c| c.kind == V1Kind::Region)
        .collect();
    let is_parallel = regions.len() >= 2;
    let par_kw = if is_parallel { " parallel" } else { "" };

    let _ = writeln!(out, "{indent}state def {local_v2}{par_kw} {{");
    let next_indent = format!("{indent}    ");
    ctx.emit_migration_source(out, &next_indent, el);

    // Pre-scan all transitions in this StateMachine to collect:
    // (a) referenced trigger signals not already declared in the model -> synthesize `item def <Sig>;`
    // (b) undeclared guard variables -> synthesize `attribute <var> : ScalarValues::Boolean;`
    let mut synth_signals: BTreeSet<String> = BTreeSet::new();
    let mut guard_vars: BTreeSet<String> = BTreeSet::new();
    let known_names: HashSet<String> = ctx
        .v1
        .elements
        .values()
        .filter(|e| {
            matches!(
                e.kind,
                V1Kind::Signal | V1Kind::Class | V1Kind::Property | V1Kind::Parameter
            )
        })
        .map(|e| e.name.clone())
        .collect();

    collect_sm_prereqs(ctx, el, &known_names, &mut synth_signals, &mut guard_vars);

    for sig in &synth_signals {
        let _ = writeln!(out, "{next_indent}item def {sig};");
    }
    for var in &guard_vars {
        let v2 = format_v2_name(var);
        let _ = writeln!(out, "{next_indent}attribute {v2} : ScalarValues::Real;");
    }

    if regions.is_empty() {
        // Handle degenerate StateMachines with direct child states/transitions (no explicit Region)
        emit_region_contents(ctx, el, &next_indent, current_file, out);
    } else if regions.len() == 1 {
        emit_region_contents(ctx, &regions[0], &next_indent, current_file, out);
        ctx.push_entry(
            &regions[0],
            MigrationVerdict::Mapped,
            qn.clone(),
            Some(current_file.to_string()),
            "Single StateMachine Region flattened into `state def`",
        );
    } else {
        let mut used_region_names = HashSet::new();
        for (idx, reg) in regions.iter().enumerate() {
            let raw_name = if reg.name.is_empty() {
                format!("region{}", idx + 1)
            } else {
                reg.name.clone()
            };
            let mut candidate = raw_name.clone();
            let mut n = 2usize;
            while !used_region_names.insert(candidate.clone()) {
                candidate = format!("{raw_name}_{n}");
                n += 1;
            }
            let r_v2 = format_v2_name(&candidate);
            let _ = writeln!(out, "{next_indent}state {r_v2} {{");
            let reg_indent = format!("{next_indent}    ");
            emit_region_contents(ctx, reg, &reg_indent, current_file, out);
            let _ = writeln!(out, "{next_indent}}}");
            ctx.push_entry(
                reg,
                MigrationVerdict::Mapped,
                qn.as_ref().map(|p| format!("{p}::{r_v2}")),
                Some(current_file.to_string()),
                "Orthogonal Region mapped to parallel sub-`state`",
            );
        }
    }

    let _ = writeln!(out, "{indent}}}");
    ctx.push_entry(
        el,
        MigrationVerdict::Mapped,
        qn,
        Some(current_file.to_string()),
        if is_parallel {
            "StateMachine with orthogonal regions mapped to `state def ... parallel`"
        } else {
            "StateMachine mapped to `state def` with states and transitions"
        },
    );
}

pub(super) fn resolve_trigger_signal(
    ctx: &mut EmitCtx<'_>,
    tr: &V1Element,
    current_file: &str,
) -> Option<(String, bool)> {
    // Returns `(formatted_signal_ref, is_known_in_model)`
    if let Some(ev_id) = &tr.trigger_event_id {
        if let Some(ev) = ctx.v1.get(ev_id).cloned() {
            if let Some(sig_id) = &ev.signal_ref_id {
                ctx.record_cross_pkg_import(sig_id, current_file);
                if let Some(sig_qn) = ctx.names.qname.get(sig_id) {
                    return Some((sig_qn.clone(), true));
                }
            }
            if !ev.name.is_empty() {
                if let Some(s) = sanitize_signal_ident(&ev.name) {
                    return Some((s, false));
                }
            }
        }
        // Maybe trigger_event_id points directly to a Signal
        if let Some(sig) = ctx.v1.get(ev_id) {
            if sig.kind == V1Kind::Signal {
                ctx.record_cross_pkg_import(ev_id, current_file);
                if let Some(sig_qn) = ctx.names.qname.get(ev_id) {
                    return Some((sig_qn.clone(), true));
                }
            }
        }
    }
    if let Some(txt) = &tr.trigger_text {
        if let Some(s) = sanitize_signal_ident(txt) {
            // Check if a Signal with this exact name exists in the model
            if let Some(sig_el) = ctx
                .v1
                .elements
                .values()
                .find(|e| e.kind == V1Kind::Signal && e.name == txt.trim())
            {
                let sig_id = sig_el.xmi_id.clone();
                ctx.record_cross_pkg_import(&sig_id, current_file);
                if let Some(sig_qn) = ctx.names.qname.get(&sig_id) {
                    return Some((sig_qn.clone(), true));
                }
            }
            return Some((s, false));
        }
    }
    None
}

pub(super) fn collect_sm_prereqs(
    ctx: &mut EmitCtx<'_>,
    parent: &V1Element,
    known_names: &HashSet<String>,
    synth_signals: &mut BTreeSet<String>,
    guard_vars: &mut BTreeSet<String>,
) {
    let children: Vec<V1Element> = parent
        .children_ids
        .iter()
        .filter_map(|cid| ctx.v1.get(cid).cloned())
        .collect();
    for ch in children {
        if ch.kind == V1Kind::Transition {
            if let Some((sig, is_known)) = resolve_trigger_signal(ctx, &ch, "") {
                if !is_known && !known_names.contains(sig.trim_matches('\'')) {
                    synth_signals.insert(sig);
                }
            }
            if let Some(ref g) = ch.guard_expr {
                if let Some(clean_g) = sanitize_guard_expr(g) {
                    for id in collect_guard_identifiers(&clean_g) {
                        if !known_names.contains(&id) {
                            guard_vars.insert(id);
                        }
                    }
                }
            }
        } else if matches!(ch.kind, V1Kind::Region | V1Kind::State) {
            collect_sm_prereqs(ctx, &ch, known_names, synth_signals, guard_vars);
        }
    }
}

pub(super) fn emit_region_contents(
    ctx: &mut EmitCtx<'_>,
    container: &V1Element,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    let children: Vec<V1Element> = container
        .children_ids
        .iter()
        .filter_map(|cid| ctx.v1.get(cid).cloned())
        .collect();

    // Assign stable unique local names to every vertex in this region.
    let mut vertex_names: HashMap<String, String> = HashMap::new();
    let mut initial_ids: HashSet<String> = HashSet::new();
    let mut final_ids: HashSet<String> = HashSet::new();
    let mut used_names: HashSet<String> = HashSet::new();
    let mut pseudo_seq = 1usize;

    for ch in &children {
        match ch.kind {
            V1Kind::Pseudostate => {
                let pkind = ch.pseudostate_kind.as_deref().unwrap_or("initial");
                if pkind.eq_ignore_ascii_case("initial") {
                    initial_ids.insert(ch.xmi_id.clone());
                } else {
                    let base = if ch.name.is_empty() {
                        let b = format!("{pkind}_{pseudo_seq}");
                        pseudo_seq += 1;
                        b
                    } else {
                        ch.name.clone()
                    };
                    let uniq = unique_name(&base, &mut used_names);
                    vertex_names.insert(ch.xmi_id.clone(), format_v2_name(&uniq));
                }
            }
            V1Kind::FinalState => {
                final_ids.insert(ch.xmi_id.clone());
            }
            V1Kind::State => {
                let base = if ch.name.is_empty() {
                    let b = format!("state_{pseudo_seq}");
                    pseudo_seq += 1;
                    b
                } else {
                    ch.name.clone()
                };
                let uniq = unique_name(&base, &mut used_names);
                vertex_names.insert(ch.xmi_id.clone(), format_v2_name(&uniq));
            }
            _ => {}
        }
    }

    let transitions: Vec<&V1Element> = children
        .iter()
        .filter(|c| c.kind == V1Kind::Transition)
        .collect();

    // Emit initial transitions (`entry; then <target>;`) from Initial pseudostates
    let mut consumed_initial_trans: HashSet<String> = HashSet::new();
    for tr in &transitions {
        if let (Some(src), Some(dst)) = (&tr.source_id, &tr.target_id) {
            if initial_ids.contains(src) {
                if let Some(dst_v2) = vertex_names.get(dst) {
                    let _ = writeln!(out, "{indent}entry; then {dst_v2};");
                    consumed_initial_trans.insert(tr.xmi_id.clone());
                    ctx.push_entry(
                        tr,
                        MigrationVerdict::Mapped,
                        Some(format!("entry; then {dst_v2}")),
                        Some(current_file.to_string()),
                        "Initial pseudostate transition mapped to `entry; then ...;`",
                    );
                }
            }
        }
    }

    // Emit states and non-initial pseudostates
    for ch in &children {
        match ch.kind {
            V1Kind::State => {
                let s_v2 = vertex_names
                    .get(&ch.xmi_id)
                    .cloned()
                    .unwrap_or_else(|| format_v2_name(&ch.name));
                emit_state_node(ctx, ch, &s_v2, indent, current_file, out);
            }
            V1Kind::Pseudostate => {
                if initial_ids.contains(&ch.xmi_id) {
                    ctx.push_entry(
                        ch,
                        MigrationVerdict::Approximated,
                        Some("entry".to_string()),
                        Some(current_file.to_string()),
                        "Initial pseudostate mapped to `entry;`",
                    );
                } else if let Some(p_v2) = vertex_names.get(&ch.xmi_id) {
                    let pkind = ch.pseudostate_kind.as_deref().unwrap_or("junction");
                    let _ = writeln!(out, "{indent}state {p_v2} {{");
                    let _ = writeln!(out, "{indent}    doc /* UML Pseudostate ({pkind}) */");
                    let _ = writeln!(out, "{indent}}}");
                    ctx.push_entry(
                        ch,
                        MigrationVerdict::Mapped,
                        ctx.names.qname.get(&ch.xmi_id).cloned(),
                        Some(current_file.to_string()),
                        format!(
                            "Pseudostate ({pkind}) represented by a generic state node plus documentation"
                        ),
                    );
                }
            }
            V1Kind::FinalState => {
                ctx.push_entry(
                    ch,
                    MigrationVerdict::Mapped,
                    Some("done".to_string()),
                    Some(current_file.to_string()),
                    "FinalState mapped to built-in `done`",
                );
            }
            _ => {}
        }
    }

    // Emit transitions
    let mut trans_seq = 1usize;
    for tr in &transitions {
        if consumed_initial_trans.contains(&tr.xmi_id) {
            continue;
        }
        let Some(src_id) = &tr.source_id else {
            continue;
        };
        let Some(dst_id) = &tr.target_id else {
            continue;
        };
        let Some(src_v2) = resolve_state_endpoint(src_id, &vertex_names, &initial_ids, &final_ids)
        else {
            continue;
        };
        let Some(dst_v2) = resolve_state_endpoint(dst_id, &vertex_names, &initial_ids, &final_ids)
        else {
            continue;
        };

        let tr_name_part = if tr.name.is_empty() {
            let auto_name = format!("t{trans_seq}");
            trans_seq += 1;
            format!(" {auto_name}")
        } else {
            format!(" {}", format_v2_name(&tr.name))
        };

        let mut clause = format!("{indent}transition{tr_name_part} first {src_v2}");
        if let Some((sig_ref, _)) = resolve_trigger_signal(ctx, tr, current_file) {
            let _ = write!(clause, " accept {sig_ref}");
        }
        let mut trailing_doc: Option<String> = None;
        if let Some(ref g) = tr.guard_expr {
            if let Some(clean_g) = sanitize_guard_expr(g) {
                let _ = write!(clause, " if {clean_g}");
            } else {
                trailing_doc = Some(format!("guard: {}", escape_block_comment(g)));
            }
        }
        if let Some(ref eff) = tr.effect_text {
            let (eff_name, eff_doc) = sanitize_behavior_action_name(eff, "doEffect");
            let _ = write!(clause, " do action {eff_name}");
            if let Some(d) = eff_doc {
                trailing_doc = Some(match trailing_doc {
                    Some(prev) => format!("{prev}; effect: {d}"),
                    None => format!("effect: {d}"),
                });
            }
        }
        let _ = write!(clause, " then {dst_v2}");
        if let Some(ref doc_txt) = trailing_doc {
            let _ = writeln!(out, "{clause} {{");
            let _ = writeln!(out, "{indent}    doc /* {doc_txt} */");
            let _ = writeln!(out, "{indent}}}");
        } else {
            let _ = writeln!(out, "{clause};");
        }

        ctx.push_entry(
            tr,
            if trailing_doc.is_some() {
                MigrationVerdict::Approximated
            } else {
                MigrationVerdict::Mapped
            },
            Some(format!("{src_v2} -> {dst_v2}")),
            Some(current_file.to_string()),
            "Transition mapped to SysML v2 `transition`",
        );
    }
}

pub(super) fn resolve_state_endpoint(
    id: &str,
    vertex_names: &HashMap<String, String>,
    initial_ids: &HashSet<String>,
    final_ids: &HashSet<String>,
) -> Option<String> {
    if let Some(v2) = vertex_names.get(id) {
        Some(v2.clone())
    } else if final_ids.contains(id) {
        Some("done".to_string())
    } else if initial_ids.contains(id) {
        Some("start".to_string())
    } else {
        None
    }
}

pub(super) fn emit_state_node(
    ctx: &mut EmitCtx<'_>,
    st: &V1Element,
    s_v2: &str,
    indent: &str,
    current_file: &str,
    out: &mut String,
) {
    let sub_regions: Vec<V1Element> = st
        .children_ids
        .iter()
        .filter_map(|cid| ctx.v1.get(cid).cloned())
        .filter(|c| c.kind == V1Kind::Region)
        .collect();
    let has_behaviors =
        st.entry_behavior.is_some() || st.do_behavior.is_some() || st.exit_behavior.is_some();
    let preserves_behavior_as_text = st
        .entry_behavior
        .iter()
        .chain(st.do_behavior.iter())
        .chain(st.exit_behavior.iter())
        .any(|behavior| {
            sanitize_behavior_action_name(behavior, "fallback")
                .1
                .is_some()
        });
    let has_body = !sub_regions.is_empty() || has_behaviors || ctx.options.trace_ids;

    if !has_body {
        let _ = writeln!(out, "{indent}state {s_v2};");
    } else {
        let par_kw = if sub_regions.len() >= 2 {
            " parallel"
        } else {
            ""
        };
        let _ = writeln!(out, "{indent}state {s_v2}{par_kw} {{");
        let next_indent = format!("{indent}    ");
        ctx.emit_migration_source(out, &next_indent, st);
        if let Some(ref e) = st.entry_behavior {
            let (name, doc) = sanitize_behavior_action_name(e, "entryAction");
            emit_subaction_line(out, &next_indent, "entry", &name, doc.as_deref());
        }
        if let Some(ref d) = st.do_behavior {
            let (name, doc) = sanitize_behavior_action_name(d, "doAction");
            emit_subaction_line(out, &next_indent, "do", &name, doc.as_deref());
        }
        if let Some(ref x) = st.exit_behavior {
            let (name, doc) = sanitize_behavior_action_name(x, "exitAction");
            emit_subaction_line(out, &next_indent, "exit", &name, doc.as_deref());
        }
        if sub_regions.len() == 1 {
            emit_region_contents(ctx, &sub_regions[0], &next_indent, current_file, out);
        } else if sub_regions.len() >= 2 {
            let mut used = HashSet::new();
            for (idx, reg) in sub_regions.iter().enumerate() {
                let raw = if reg.name.is_empty() {
                    format!("region{}", idx + 1)
                } else {
                    reg.name.clone()
                };
                let r_v2 = format_v2_name(&unique_name(&raw, &mut used));
                let _ = writeln!(out, "{next_indent}state {r_v2} {{");
                let r_indent = format!("{next_indent}    ");
                emit_region_contents(ctx, reg, &r_indent, current_file, out);
                let _ = writeln!(out, "{next_indent}}}");
            }
        }
        let _ = writeln!(out, "{indent}}}");
    }

    ctx.push_entry(
        st,
        if preserves_behavior_as_text {
            MigrationVerdict::Approximated
        } else {
            MigrationVerdict::Mapped
        },
        ctx.names.qname.get(&st.xmi_id).cloned(),
        Some(current_file.to_string()),
        "State mapped to SysML v2 `state`",
    );
}

pub(super) fn emit_subaction_line(
    out: &mut String,
    indent: &str,
    slot: &str,
    action_name: &str,
    doc: Option<&str>,
) {
    if let Some(d) = doc {
        let _ = writeln!(out, "{indent}{slot} action {action_name} {{");
        let _ = writeln!(out, "{indent}    doc /* {d} */");
        let _ = writeln!(out, "{indent}}}");
    } else {
        let _ = writeln!(out, "{indent}{slot} action {action_name};");
    }
}

// ============================================================================
// 2. Activity -> `action def` (or `verification def` when «TestCase»)
// ============================================================================
