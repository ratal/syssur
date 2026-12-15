//! OMG SysML v2.1 Part 2b behavioral emitters:
//! - `uml:StateMachine` -> `state def` (regions, parallel regions, states, pseudostates,
//!   entry/do/exit actions, transitions with accept/if/do/then, and auto-synthesized signals)
//! - `uml:Activity` -> `action def` / `verification def` (parameters, action nodes,
//!   start/done/fork/join/decide/merge, ControlFlow, ObjectFlow, ActivityPartition)
//! - `uml:Interaction` -> `occurrence def` (lifelines, ordered event occurrences,
//!   messages, CombinedFragment)
//! - `uml:Operation` -> typed `action` with `in`/`out`/`inout`/`return` parameters
//! - `uml:UseCase` -> `use case def` with `actor`, `include use case`, and `extend`

use crate::report::MigrationVerdict;
use crate::transform::{escape_block_comment, format_v2_name, is_testcase_el, EmitCtx};
use crate::v1_ir::{V1Element, V1Kind};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;

/// Checks whether a UML guard expression is safe to emit directly in SysML v2 `if <guard>`
/// syntax (simple boolean/comparison expression with valid tokens, no unparsed prose).
fn sanitize_guard_expr(raw: &str) -> Option<String> {
    let trimmed = raw
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("else") {
        return None;
    }
    if trimmed.contains(';')
        || trimmed.contains('{')
        || trimmed.contains('}')
        || trimmed.contains('\n')
    {
        return None;
    }
    // Reject obvious multi-word prose sentences (two consecutive identifier words without operator).
    let words: Vec<&str> = trimmed.split_whitespace().collect();
    let is_word = |w: &str| {
        !w.is_empty()
            && w.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
            && !matches!(
                w,
                "and" | "or" | "not" | "xor" | "implies" | "true" | "false"
            )
    };
    for pair in words.windows(2) {
        if is_word(pair[0]) && is_word(pair[1]) {
            return None;
        }
    }
    // Normalize single `=` (not `==`, `!=`, `<=`, `>=`) to `==` for SysML v2 boolean equality.
    let mut normalized = String::with_capacity(trimmed.len() + 4);
    let chars: Vec<char> = trimmed.chars().collect();
    for i in 0..chars.len() {
        let c = chars[i];
        if c == '=' {
            let prev = i.checked_sub(1).and_then(|p| chars.get(p).copied());
            let next = chars.get(i + 1).copied();
            if !matches!(prev, Some('=' | '!' | '<' | '>')) && next != Some('=') {
                normalized.push_str("==");
                continue;
            }
        }
        normalized.push(c);
    }
    Some(normalized)
}

/// Collects simple identifier references inside a guard expression so undeclared guard variables
/// can be declared locally as attributes and avoid unresolved-reference warnings.
fn collect_guard_identifiers(expr: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in expr.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            cur.push(ch);
        } else {
            if !cur.is_empty() {
                push_if_var(&cur, &mut out);
                cur.clear();
            }
        }
    }
    if !cur.is_empty() {
        push_if_var(&cur, &mut out);
    }
    out
}

fn push_if_var(tok: &str, out: &mut Vec<String>) {
    let Some(first) = tok.chars().next() else {
        return;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return;
    }
    if matches!(
        tok,
        "true" | "false" | "null" | "and" | "or" | "not" | "xor" | "implies"
    ) {
        return;
    }
    if !out.iter().any(|s| s == tok) {
        out.push(tok.to_string());
    }
}

fn sanitize_signal_ident(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Strip trailing call parens like `start()` -> `start`
    let base = trimmed.split('(').next().unwrap_or(trimmed).trim();
    if base.is_empty() {
        return None;
    }
    Some(format_v2_name(base))
}

fn sanitize_behavior_action_name(raw: &str, fallback: &str) -> (String, Option<String>) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return (fallback.to_string(), None);
    }
    // If it looks like a short identifier/label without statement syntax, use it as the action name.
    if !trimmed.contains(';')
        && !trimmed.contains('\n')
        && !trimmed.contains('=')
        && !trimmed.contains('(')
        && trimmed.len() <= 48
    {
        (format_v2_name(trimmed), None)
    } else {
        (fallback.to_string(), Some(escape_block_comment(trimmed)))
    }
}

// ============================================================================
// 1. StateMachine -> `state def`
// ============================================================================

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

fn resolve_trigger_signal(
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

fn collect_sm_prereqs(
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

fn emit_region_contents(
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
                        MigrationVerdict::Mapped,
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
                        format!("Pseudostate ({pkind}) mapped to state node"),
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
        if let Some(doc_txt) = trailing_doc {
            let _ = writeln!(out, "{clause} {{");
            let _ = writeln!(out, "{indent}    doc /* {doc_txt} */");
            let _ = writeln!(out, "{indent}}}");
        } else {
            let _ = writeln!(out, "{clause};");
        }

        ctx.push_entry(
            tr,
            MigrationVerdict::Mapped,
            Some(format!("{src_v2} -> {dst_v2}")),
            Some(current_file.to_string()),
            "Transition mapped to SysML v2 `transition`",
        );
    }
}

fn resolve_state_endpoint(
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

fn emit_state_node(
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
        MigrationVerdict::Mapped,
        ctx.names.qname.get(&st.xmi_id).cloned(),
        Some(current_file.to_string()),
        "State mapped to SysML v2 `state`",
    );
}

fn emit_subaction_line(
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
                    MigrationVerdict::Mapped,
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
                if let Some(ref g) = ch.guard_expr {
                    if let Some(clean_g) = sanitize_guard_expr(g) {
                        let _ = writeln!(out, "{next_indent}first {src} if {clean_g} then {dst};");
                    } else {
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
                    MigrationVerdict::Mapped,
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

fn resolve_act_endpoint(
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

fn emit_activity_action_node(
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
        MigrationVerdict::Mapped,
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
            MigrationVerdict::Mapped,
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

struct FragmentCollector<'a> {
    ll_v2_by_id: &'a HashMap<String, String>,
    events_per_ll: BTreeMap<String, Vec<(String, String)>>,
    event_loc: HashMap<String, (String, String)>,
    used_ev_per_ll: HashMap<String, HashSet<String>>,
    cf_docs: Vec<String>,
    ev_seq: usize,
}

fn collect_interaction_fragments(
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

fn resolve_lifeline_type(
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
        let _ = writeln!(out, "{indent}action {local_v2};");
    } else {
        let _ = writeln!(out, "{indent}action {local_v2} {{");
        let next = format!("{indent}    ");
        ctx.emit_migration_source(out, &next, el);
        let mut used = HashSet::new();
        for p in &params {
            let dir = match p.direction.as_deref().unwrap_or("in") {
                "out" => "out",
                "inout" => "inout",
                "return" => "return",
                _ => "in",
            };
            let base = if p.name.is_empty() {
                if dir == "return" {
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
        "Operation mapped to typed SysML v2 `action`",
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
                    MigrationVerdict::Mapped,
                    Some(format!("extend {target_qn}")),
                    Some(current_file.to_string()),
                    "UseCase Extend preserved in `use case def`",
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

fn unique_name(base: &str, used: &mut HashSet<String>) -> String {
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
