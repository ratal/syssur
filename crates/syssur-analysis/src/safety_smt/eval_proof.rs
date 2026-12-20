use super::*;

/// Evaluates ASIL decomposition proofs purely in Rust (used on WASM / fallback path).
pub fn evaluate_asil_decompositions_pure(graph: &DefinitionGraph) -> Vec<AsilDecompositionProof> {
    extract_asil_decomposition_specs(graph)
        .into_iter()
        .map(|spec| {
            let all_known = spec.direct_vars.iter().all(|(_, a)| a.is_some())
                && spec.leaf_vars.iter().all(|l| l.asil.is_some());
            let direct_sum: u16 = spec
                .direct_vars
                .iter()
                .filter_map(|(_, a)| a.map(|x| u16::from(x.rank())))
                .sum();
            let leaf_sum: u16 = spec
                .leaf_vars
                .iter()
                .filter_map(|l| l.asil.map(|x| u16::from(x.rank())))
                .sum();
            let req_rank = u16::from(spec.original_asil.rank());
            let nested_ok = spec.nested_constraints.iter().all(|sub| {
                let known = sub.child_vars.iter().all(|(_, a)| a.is_some());
                let sum: u16 = sub
                    .child_vars
                    .iter()
                    .filter_map(|(_, a)| a.map(|x| u16::from(x.rank())))
                    .sum();
                known && sum >= u16::from(sub.target_asil.rank())
            });

            let mut witnesses = Vec::new();
            let (algebraic_valid, algebraic_status) = if all_known {
                let ok = spec.declared_independent
                    && direct_sum >= req_rank
                    && leaf_sum >= req_rank
                    && nested_ok;
                let st = if ok { "Satisfied" } else { "Violated" };
                (ok, st.to_string())
            } else {
                // Pure interval witness for missing single slot.
                let missing: Vec<&(String, Option<AsilLevel>)> = spec
                    .direct_vars
                    .iter()
                    .filter(|(_, a)| a.is_none())
                    .collect();
                if missing.len() == 1 && spec.declared_independent {
                    let known_sum: u16 = spec
                        .direct_vars
                        .iter()
                        .filter_map(|(_, a)| a.map(|x| u16::from(x.rank())))
                        .sum();
                    let needed = req_rank.saturating_sub(known_sum).min(4) as u8;
                    let witness_asil = rank_to_asil(needed);
                    witnesses.push((
                        missing[0].0.clone(),
                        format!("{needed} ({})", witness_asil.short_label()),
                    ));
                    (true, "Synthesized".to_string())
                } else {
                    (false, "Undecided".to_string())
                }
            };

            let overall_valid = algebraic_valid && spec.independence.verified;
            AsilDecompositionProof {
                id: spec.id,
                source_element: spec.source_element,
                kind: spec.kind,
                original_asil: spec.original_asil,
                branches: spec.branches,
                formula: spec.formula,
                algebraic_status,
                algebraic_valid,
                smt_status: None,
                witnesses,
                independence: spec.independence,
                overall_valid,
            }
        })
        .collect()
}

/// Converts a solved constraint outcome + narrowed ranges back into `AsilDecompositionProof`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn finalize_spec_with_solver(
    smt_req_name: &str,
    spec: AsilDecompositionSpec,
    eval_satisfied: bool,
    eval_violated: bool,
    smt_status: Option<String>,
    solver_witnesses: Vec<(String, String)>,
    narrowed_ranges: &[(String, String)],
) -> AsilDecompositionProof {
    let prefix = format!("{ASIL_SMT_PACKAGE}::{smt_req_name}::");
    let mut witnesses: Vec<(String, String)> = Vec::new();

    for (feat, val) in solver_witnesses {
        let short_feat = feat.strip_prefix(&prefix).unwrap_or(&feat).to_string();
        if let Some(formatted) = format_rank_witness(&short_feat, &val) {
            witnesses.push((short_feat, formatted));
        } else {
            witnesses.push((short_feat, val));
        }
    }

    // If Z3 wasn't available or didn't populate a witness, check narrowed ranges on unbound slots.
    if witnesses.is_empty() {
        for (var_name, opt_asil) in &spec.direct_vars {
            if opt_asil.is_some() {
                continue;
            }
            let fq = format!("{prefix}{var_name}");
            if let Some((_, range)) = narrowed_ranges.iter().find(|(f, _)| *f == fq) {
                if let Some(min_rank) = parse_min_rank_from_range(range) {
                    let lvl = rank_to_asil(min_rank);
                    witnesses.push((
                        var_name.clone(),
                        format!("{range} -> min {}", lvl.short_label()),
                    ));
                }
            }
        }
    }

    let mut interval_unsatisfiable = false;
    if witnesses.is_empty() && !eval_violated && spec.declared_independent {
        let missing: Vec<&str> = spec
            .direct_vars
            .iter()
            .filter_map(|(v, a)| a.is_none().then_some(v.as_str()))
            .collect();
        if !missing.is_empty() {
            let known_sum: u16 = spec
                .direct_vars
                .iter()
                .filter_map(|(_, a)| a.map(|x| u16::from(x.rank())))
                .sum();
            let mut remaining = u16::from(spec.original_asil.rank()).saturating_sub(known_sum);
            if remaining > (missing.len() as u16) * 4 {
                interval_unsatisfiable = true;
            } else {
                for var_name in missing {
                    let take = remaining.min(4);
                    remaining = remaining.saturating_sub(take);
                    let lvl = rank_to_asil(take as u8);
                    witnesses.push((
                        var_name.to_string(),
                        format!("{take} ({})", lvl.short_label()),
                    ));
                }
            }
        }
    }

    let has_missing = spec.direct_vars.iter().any(|(_, a)| a.is_none())
        || spec.leaf_vars.iter().any(|l| l.asil.is_none());

    let (algebraic_valid, algebraic_status) = if eval_violated || interval_unsatisfiable {
        (false, "Violated".to_string())
    } else if eval_satisfied && !has_missing {
        (true, "Satisfied".to_string())
    } else if !witnesses.is_empty() || eval_satisfied {
        (true, "Synthesized".to_string())
    } else if let Some(st) = &smt_status {
        if st.starts_with("Satisfiable") || st.starts_with("Valid") {
            (true, "Synthesized".to_string())
        } else if st.starts_with("Unsatisfiable") {
            (false, "Violated".to_string())
        } else {
            (false, "Undecided".to_string())
        }
    } else {
        (false, "Undecided".to_string())
    };

    let overall_valid = algebraic_valid && spec.independence.verified;
    AsilDecompositionProof {
        id: spec.id,
        source_element: spec.source_element,
        kind: spec.kind,
        original_asil: spec.original_asil,
        branches: spec.branches,
        formula: spec.formula,
        algebraic_status,
        algebraic_valid,
        smt_status,
        witnesses,
        independence: spec.independence,
        overall_valid,
    }
}

pub(crate) fn rank_to_asil(rank: u8) -> AsilLevel {
    match rank {
        0 => AsilLevel::Qm,
        1 => AsilLevel::A,
        2 => AsilLevel::B,
        3 => AsilLevel::C,
        _ => AsilLevel::D,
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn format_rank_witness(var_name: &str, raw_val: &str) -> Option<String> {
    if !(var_name.starts_with("branch_")
        || var_name.starts_with("leaf_")
        || var_name.starts_with("sub_"))
    {
        return None;
    }
    let parsed = raw_val.trim().parse::<i64>().ok()?;
    if !(0..=4).contains(&parsed) {
        return None;
    }
    let lvl = rank_to_asil(parsed as u8);
    Some(format!("{parsed} ({})", lvl.short_label()))
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn parse_min_rank_from_range(range: &str) -> Option<u8> {
    let trimmed = range.trim().trim_start_matches('[').trim_start_matches('(');
    let first_num = trimmed.split([',', '.']).next()?.trim();
    let val = first_num.parse::<f64>().ok()?;
    let ceil = val.ceil().clamp(0.0, 4.0) as u8;
    Some(ceil)
}

pub(crate) fn make_branch_info(
    label: &str,
    allocated_asil: Option<AsilLevel>,
    original_asil: AsilLevel,
    allocated_element: Option<String>,
) -> AsilBranchInfo {
    let effective_asil_text = match allocated_asil {
        Some(AsilLevel::Qm) => format!("QM({})", original_asil.letter()),
        Some(lvl) if lvl.rank() < original_asil.rank() => {
            format!("{}({})", lvl.short_label(), original_asil.letter())
        }
        Some(lvl) => lvl.short_label().to_string(),
        None => format!("?({})", original_asil.letter()),
    };
    AsilBranchInfo {
        label: label.to_string(),
        allocated_asil,
        allocated_element,
        effective_asil_text,
    }
}

pub(crate) fn format_formula(
    orig: AsilLevel,
    branches: &[AsilBranchInfo],
    extra_note: Option<&str>,
) -> String {
    let rhs: Vec<String> = branches
        .iter()
        .map(|b| match b.allocated_asil {
            Some(a) => format!("{}({})", a.rank(), b.effective_asil_text),
            None => "?(?)".to_string(),
        })
        .collect();
    match extra_note {
        Some(note) => format!(
            "{}({}) <= {} [{}]",
            orig.rank(),
            orig.short_label(),
            rhs.join(" + "),
            note
        ),
        None => format!(
            "{}({}) <= {}",
            orig.rank(),
            orig.short_label(),
            rhs.join(" + ")
        ),
    }
}

pub(crate) fn requirement_asil(
    graph: &DefinitionGraph,
    req: &RequirementNode,
) -> Option<AsilLevel> {
    req_attr_value(req, "asil")
        .and_then(|v| AsilLevel::parse_str(&v))
        .or_else(|| asil_from_annotations(graph, &req.id))
}

pub(crate) fn decomposed_from_annotation(
    graph: &DefinitionGraph,
    id: &ElementId,
) -> Option<AsilLevel> {
    for ann in &graph.metadata_annotations {
        if ann.target != *id {
            continue;
        }
        let short = ann.metaclass.rsplit("::").next().unwrap_or(&ann.metaclass);
        if short.eq_ignore_ascii_case("Asil") {
            if let Some(df) = ann.properties.get("decomposedFrom") {
                if let Some(lvl) = AsilLevel::parse_str(df) {
                    return Some(lvl);
                }
            }
        }
    }
    None
}

pub(crate) fn requirement_allocated_element(
    graph: &DefinitionGraph,
    req: &RequirementNode,
) -> Option<String> {
    if let Some(alloc) = req_attr_value(req, "allocatedElement") {
        return Some(alloc);
    }
    if let Some(alloc) = req_attr_value(req, "allocatedTo") {
        return Some(alloc);
    }
    if let Some(subj) = &req.subject {
        if let Some(expr) = &subj.value_expr {
            let c = clean_value_token(expr);
            if !c.is_empty() {
                return Some(c);
            }
        } else if let Some(td) = &subj.type_def {
            return Some(td.as_str().to_string());
        }
    }
    for link in &graph.trace_links {
        if (link.target == req.id.as_str()
            || link.target == req.name
            || req.short_id.as_deref().is_some_and(|s| link.target == s))
            && matches!(
                link.kind,
                syssur_model::RelationshipKind::Satisfy | syssur_model::RelationshipKind::Allocate
            )
        {
            return Some(link.requirement.as_str().to_string());
        }
        if link.requirement == req.id
            && matches!(link.kind, syssur_model::RelationshipKind::Allocate)
        {
            return Some(link.target.clone());
        }
    }
    None
}

pub(crate) fn leaf_allocated_elements(
    graph: &DefinitionGraph,
    req: &RequirementNode,
) -> Vec<String> {
    if let Some(direct) = requirement_allocated_element(graph, req) {
        return vec![direct];
    }
    let mut out = Vec::new();
    for child in direct_child_requirements(graph, req) {
        out.extend(leaf_allocated_elements(graph, child));
    }
    out
}

pub(crate) fn direct_child_requirements<'a>(
    graph: &'a DefinitionGraph,
    parent: &RequirementNode,
) -> Vec<&'a RequirementNode> {
    let matches_parent = |val: &str| -> bool {
        let c = clean_value_token(val);
        let c_short = c.rsplit("::").next().unwrap_or(&c);
        c == parent.id.as_str()
            || c == parent.name
            || c_short == parent.name
            || parent
                .short_id
                .as_deref()
                .is_some_and(|sid| c == sid || c_short == sid)
    };

    let mut out = Vec::new();
    for req in graph.requirements.values() {
        if req.id == parent.id || !req.is_usage {
            continue;
        }
        let is_child = parent.children.contains(&req.id)
            || req_attr_value(req, "parentGoal")
                .as_deref()
                .is_some_and(matches_parent)
            || req_attr_value(req, "parentFsr")
                .as_deref()
                .is_some_and(matches_parent)
            || req_attr_value(req, "allocatedFrom")
                .as_deref()
                .is_some_and(matches_parent)
            || graph.trace_links.iter().any(|l| {
                (l.requirement == req.id || l.requirement.short_name() == req.name)
                    && matches!(
                        l.kind,
                        RelationshipKind::Dependency
                            | RelationshipKind::Specialization
                            | RelationshipKind::FeatureTyping
                            | RelationshipKind::Subsetting
                    )
                    && matches_parent(&l.target)
            });
        if is_child {
            out.push(req);
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}
