//! ISO 26262-9 ASIL decomposition algebraic SMT verification and architectural
//! Freedom From Interference (FFI) checks.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use syssur_model::{
    ConnectionEdge, DefinitionGraph, ElementId, PartDef, PartUsage, PortDirection,
    RelationshipKind, RequirementNode,
};

use crate::safety::{
    asil_from_annotations, clean_value_token, is_fsr, is_safety_goal, is_tsr, req_attr_value,
    AsilLevel,
};

#[cfg(not(target_arch = "wasm32"))]
pub const ASIL_SMT_VIRTUAL_FILE: &str = "__syssur_asil_smt.sysml";
#[cfg(not(target_arch = "wasm32"))]
pub const ASIL_SMT_PACKAGE: &str = "__SyssurAsilSmt";

/// One branch of an ASIL decomposition (from `@AsilDecomposition` or requirement tree).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AsilBranchInfo {
    pub label: String,
    pub allocated_asil: Option<AsilLevel>,
    pub allocated_element: Option<String>,
    pub effective_asil_text: String,
}

/// Architectural Freedom From Interference (FFI / CCF) verification result.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StructuralIndependenceReport {
    pub declared_independent: bool,
    pub verified: bool,
    pub elements_resolved: Vec<String>,
    pub findings: Vec<String>,
    pub ffi_justifications: Vec<String>,
}

/// Combined algebraic SMT + structural FFI proof for a single ASIL decomposition.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AsilDecompositionProof {
    pub id: String,
    pub source_element: String,
    pub kind: String,
    pub original_asil: AsilLevel,
    pub branches: Vec<AsilBranchInfo>,
    pub formula: String,
    pub algebraic_status: String,
    pub algebraic_valid: bool,
    pub smt_status: Option<String>,
    pub witnesses: Vec<(String, String)>,
    pub independence: StructuralIndependenceReport,
    pub overall_valid: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct AsilLeafSpec {
    pub asil: Option<AsilLevel>,
}

#[derive(Clone, Debug)]
pub(crate) struct SubDecompositionFormula {
    pub target_asil: AsilLevel,
    pub child_vars: Vec<(String, Option<AsilLevel>)>,
}

#[derive(Clone, Debug)]
pub(crate) struct AsilDecompositionSpec {
    pub id: String,
    pub source_element: String,
    pub kind: String,
    pub original_asil: AsilLevel,
    pub branches: Vec<AsilBranchInfo>,
    pub formula: String,
    pub declared_independent: bool,
    pub independence: StructuralIndependenceReport,
    /// Direct children rank requirements for the root decomposition.
    pub direct_vars: Vec<(String, Option<AsilLevel>)>,
    /// Recursive sub-decompositions inside child requirements (if any).
    pub nested_constraints: Vec<SubDecompositionFormula>,
    /// Flattened leaf ASIL slots across multi-level requirement hierarchies.
    pub leaf_vars: Vec<AsilLeafSpec>,
}

/// Builds the FFI + algebraic specification list from a parsed `DefinitionGraph`.
pub(crate) fn extract_asil_decomposition_specs(
    graph: &DefinitionGraph,
) -> Vec<AsilDecompositionSpec> {
    let arch = ArchIndex::build(graph);
    let mut specs = Vec::new();

    // 1. `@AsilDecomposition` annotations.
    for ann in &graph.metadata_annotations {
        let short = ann.metaclass.rsplit("::").next().unwrap_or(&ann.metaclass);
        if !short.eq_ignore_ascii_case("AsilDecomposition") {
            continue;
        }
        let Some(orig) = ann
            .properties
            .get("original")
            .and_then(|s| AsilLevel::parse_str(s))
        else {
            continue;
        };
        let part_a = ann
            .properties
            .get("partA")
            .and_then(|s| AsilLevel::parse_str(s));
        let part_b = ann
            .properties
            .get("partB")
            .and_then(|s| AsilLevel::parse_str(s));
        let raw_elem_a = ann
            .properties
            .get("elementA")
            .map(|s| clean_value_token(s))
            .filter(|s| !s.is_empty());
        let raw_elem_b = ann
            .properties
            .get("elementB")
            .map(|s| clean_value_token(s))
            .filter(|s| !s.is_empty());
        let elem_a = if raw_elem_a.is_none() && raw_elem_b.is_some() && arch.has_node(&ann.target) {
            Some(ann.target.short_name().to_string())
        } else {
            raw_elem_a
        };
        let declared_independent = ann
            .properties
            .get("independent")
            .is_none_or(|v| !v.trim().eq_ignore_ascii_case("false"));

        let branches = vec![
            make_branch_info("partA", part_a, orig, elem_a),
            make_branch_info("partB", part_b, orig, raw_elem_b),
        ];
        let independence = arch.check_independence(
            graph,
            orig,
            &branches,
            declared_independent,
            Some(&ann.target),
        );

        let formula = format_formula(orig, &branches, None);
        let direct_vars = vec![
            ("branch_0".to_string(), part_a),
            ("branch_1".to_string(), part_b),
        ];
        let leaf_vars = direct_vars
            .iter()
            .map(|(_, a)| AsilLeafSpec { asil: *a })
            .collect();

        specs.push(AsilDecompositionSpec {
            id: format!("ann:{}:{}", ann.target.as_str(), specs.len() + 1),
            source_element: ann.target.as_str().to_string(),
            kind: "Annotation".to_string(),
            original_asil: orig,
            branches,
            formula,
            declared_independent,
            independence,
            direct_vars,
            nested_constraints: Vec::new(),
            leaf_vars,
        });
    }

    // 2. Recursive requirement hierarchy decompositions (`SafetyGoal` / `FSR` -> derived children).
    let mut req_ids: Vec<ElementId> = graph.requirements.keys().cloned().collect();
    req_ids.sort();
    for req_id in req_ids {
        let Some(req) = graph.requirements.get(&req_id) else {
            continue;
        };
        if !is_safety_goal(graph, req) && !is_fsr(graph, req) && !is_tsr(graph, req) {
            continue;
        }
        let Some(orig_asil) = requirement_asil(graph, req) else {
            continue;
        };
        if orig_asil == AsilLevel::Qm {
            continue;
        }
        let children = direct_child_requirements(graph, req);
        if children.len() < 2 {
            continue;
        }

        let is_decomposition = children.iter().any(|c| {
            let child_asil = requirement_asil(graph, c);
            let has_decomposed_from = req_attr_value(c, "decomposedFrom").is_some()
                || decomposed_from_annotation(graph, &c.id).is_some();
            has_decomposed_from || child_asil.is_some_and(|ca| ca.rank() < orig_asil.rank())
        });
        if !is_decomposition {
            continue;
        }

        let branches: Vec<AsilBranchInfo> = children
            .iter()
            .map(|c| {
                let c_asil = requirement_asil(graph, c);
                let allocs = leaf_allocated_elements(graph, c);
                let alloc = (!allocs.is_empty()).then(|| allocs.join(", "));
                let lbl = match &c.short_id {
                    Some(s) => format!("{s} ({})", c.name),
                    None => c.name.clone(),
                };
                make_branch_info(&lbl, c_asil, orig_asil, alloc)
            })
            .collect();

        let independence =
            arch.check_independence(graph, orig_asil, &branches, true, Some(&req.id));

        let direct_vars: Vec<(String, Option<AsilLevel>)> = branches
            .iter()
            .enumerate()
            .map(|(i, b)| (format!("branch_{i}"), b.allocated_asil))
            .collect();

        let mut leaf_vars = Vec::new();
        let mut nested_constraints = Vec::new();
        let mut leaf_labels = Vec::new();
        for c in &children {
            collect_recursive_leaves(
                graph,
                c,
                &mut leaf_vars,
                &mut nested_constraints,
                &mut leaf_labels,
            );
        }

        let nested_note = (!nested_constraints.is_empty())
            .then(|| format!("leaves: {}", leaf_labels.join(" + ")));
        let formula = format_formula(orig_asil, &branches, nested_note.as_deref());

        let source_label = match &req.short_id {
            Some(s) => format!("{s}::{}", req.name),
            None => req.name.clone(),
        };

        specs.push(AsilDecompositionSpec {
            id: format!("req:{}", req.id.as_str()),
            source_element: source_label,
            kind: "RequirementHierarchy".to_string(),
            original_asil: orig_asil,
            branches,
            formula,
            declared_independent: true,
            independence,
            direct_vars,
            nested_constraints,
            leaf_vars,
        });
    }

    specs
}

fn collect_recursive_leaves(
    graph: &DefinitionGraph,
    node: &RequirementNode,
    leaf_vars: &mut Vec<AsilLeafSpec>,
    nested_constraints: &mut Vec<SubDecompositionFormula>,
    leaf_labels: &mut Vec<String>,
) {
    let node_asil = requirement_asil(graph, node);
    let children = direct_child_requirements(graph, node);
    let is_sub_decomp = children.len() >= 2
        && children.iter().any(|c| {
            let ca = requirement_asil(graph, c);
            req_attr_value(c, "decomposedFrom").is_some()
                || decomposed_from_annotation(graph, &c.id).is_some()
                || (node_asil.is_some() && ca.is_some_and(|x| x.rank() < node_asil.unwrap().rank()))
        });

    if is_sub_decomp {
        if let Some(target_asil) = node_asil {
            let sub_idx = nested_constraints.len();
            let mut sub_vars = Vec::new();
            for (i, c) in children.iter().enumerate() {
                sub_vars.push((format!("sub_{sub_idx}_{i}"), requirement_asil(graph, c)));
            }
            nested_constraints.push(SubDecompositionFormula {
                target_asil,
                child_vars: sub_vars,
            });
        }
        for c in children {
            collect_recursive_leaves(graph, c, leaf_vars, nested_constraints, leaf_labels);
        }
    } else {
        let lbl = node_asil
            .map(AsilLevel::short_label)
            .unwrap_or("?")
            .to_string();
        leaf_labels.push(lbl);
        leaf_vars.push(AsilLeafSpec { asil: node_asil });
    }
}

/// Generates a synthetic SysML v2 constraint package for `sysmlv2-solve` / Z3.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn synthesize_asil_smt_unit(specs: &[AsilDecompositionSpec]) -> Option<String> {
    if specs.is_empty() {
        return None;
    }

    let mut out = String::new();
    out.push_str(&format!("package {ASIL_SMT_PACKAGE} {{\n"));
    out.push_str("    private import ScalarValues::*;\n");

    for (idx, spec) in specs.iter().enumerate() {
        out.push_str(&format!("    requirement asil_decomp_{idx} {{\n"));
        out.push_str(&format!(
            "        attribute origRank : Integer = {};\n",
            spec.original_asil.rank()
        ));
        out.push_str(&format!(
            "        attribute ffiOk : Boolean = {};\n",
            spec.independence.declared_independent
        ));

        let mut terms: Vec<String> = Vec::new();
        terms.push("ffiOk".to_string());

        let mut direct_sum_parts = Vec::new();
        for (var_name, opt_asil) in &spec.direct_vars {
            match opt_asil {
                Some(a) => out.push_str(&format!(
                    "        attribute {var_name} : Integer = {};\n",
                    a.rank()
                )),
                None => out.push_str(&format!("        attribute {var_name} : Integer;\n")),
            }
            terms.push(format!("{var_name} >= 0 and {var_name} <= 4"));
            direct_sum_parts.push(var_name.clone());
        }
        if !direct_sum_parts.is_empty() {
            terms.push(format!("({}) >= origRank", direct_sum_parts.join(" + ")));
        }

        if !spec.nested_constraints.is_empty() {
            for (sub_idx, sub) in spec.nested_constraints.iter().enumerate() {
                let target_var = format!("sub_{sub_idx}_target");
                out.push_str(&format!(
                    "        attribute {target_var} : Integer = {};\n",
                    sub.target_asil.rank()
                ));
                let mut sub_parts = Vec::new();
                for (cv, ca) in &sub.child_vars {
                    match ca {
                        Some(a) => out.push_str(&format!(
                            "        attribute {cv} : Integer = {};\n",
                            a.rank()
                        )),
                        None => out.push_str(&format!("        attribute {cv} : Integer;\n")),
                    }
                    terms.push(format!("{cv} >= 0 and {cv} <= 4"));
                    sub_parts.push(cv.clone());
                }
                if !sub_parts.is_empty() {
                    terms.push(format!("({}) >= {target_var}", sub_parts.join(" + ")));
                }
            }

            let mut leaf_parts = Vec::new();
            for (leaf_idx, leaf) in spec.leaf_vars.iter().enumerate() {
                let var_name = format!("leaf_{leaf_idx}");
                match leaf.asil {
                    Some(a) => out.push_str(&format!(
                        "        attribute {var_name} : Integer = {};\n",
                        a.rank()
                    )),
                    None => {
                        out.push_str(&format!("        attribute {var_name} : Integer;\n"));
                    }
                }
                terms.push(format!("{var_name} >= 0 and {var_name} <= 4"));
                leaf_parts.push(var_name);
            }
            if !leaf_parts.is_empty() {
                terms.push(format!("({}) >= origRank", leaf_parts.join(" + ")));
            }
        }

        out.push_str(&format!(
            "        require constraint asil_decomp_{idx} {{ {} }}\n",
            terms.join(" and ")
        ));
        out.push_str("    }\n");
    }

    out.push_str("}\n");
    Some(out)
}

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
fn format_rank_witness(var_name: &str, raw_val: &str) -> Option<String> {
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
fn parse_min_rank_from_range(range: &str) -> Option<u8> {
    let trimmed = range.trim().trim_start_matches('[').trim_start_matches('(');
    let first_num = trimmed.split([',', '.']).next()?.trim();
    let val = first_num.parse::<f64>().ok()?;
    let ceil = val.ceil().clamp(0.0, 4.0) as u8;
    Some(ceil)
}

fn make_branch_info(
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

fn format_formula(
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

fn requirement_asil(graph: &DefinitionGraph, req: &RequirementNode) -> Option<AsilLevel> {
    req_attr_value(req, "asil")
        .and_then(|v| AsilLevel::parse_str(&v))
        .or_else(|| asil_from_annotations(graph, &req.id))
}

fn decomposed_from_annotation(graph: &DefinitionGraph, id: &ElementId) -> Option<AsilLevel> {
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

fn requirement_allocated_element(graph: &DefinitionGraph, req: &RequirementNode) -> Option<String> {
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

fn leaf_allocated_elements(graph: &DefinitionGraph, req: &RequirementNode) -> Vec<String> {
    if let Some(direct) = requirement_allocated_element(graph, req) {
        return vec![direct];
    }
    let mut out = Vec::new();
    for child in direct_child_requirements(graph, req) {
        out.extend(leaf_allocated_elements(graph, child));
    }
    out
}

fn direct_child_requirements<'a>(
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

#[derive(Clone, Debug)]
struct ArchNode {
    id: ElementId,
    name: String,
    type_def: Option<ElementId>,
    parent: Option<ElementId>,
    children: Vec<ElementId>,
    ports: BTreeMap<String, syssur_model::PortUsage>,
    asil: Option<AsilLevel>,
}

#[derive(Clone, Debug)]
struct ArchEdge {
    from_node: ElementId,
    to_node: ElementId,
    source_path: String,
    target_path: String,
    edge_id: ElementId,
}

#[derive(Clone, Debug)]
struct FfiJustification {
    target_id: ElementId,
    between_a: Option<String>,
    between_b: Option<String>,
    mechanism: Option<String>,
}

struct ArchIndex {
    nodes: BTreeMap<ElementId, ArchNode>,
    part_defs: BTreeMap<ElementId, PartDef>,
    edges: Vec<ArchEdge>,
    ffi_notes: Vec<FfiJustification>,
}

impl ArchIndex {
    fn build(graph: &DefinitionGraph) -> Self {
        let mut nodes: BTreeMap<ElementId, ArchNode> = BTreeMap::new();
        let part_defs = graph.part_defs.clone();

        for pdef in part_defs.values() {
            let asil = element_asil(graph, &pdef.id, None, &pdef.attribute_usages);
            let mut ports = BTreeMap::new();
            for p in &pdef.ports {
                ports.insert(p.name.to_ascii_lowercase(), p.clone());
            }
            nodes.insert(
                pdef.id.clone(),
                ArchNode {
                    id: pdef.id.clone(),
                    name: pdef.name.clone(),
                    type_def: None,
                    parent: None,
                    children: pdef.parts.iter().map(|c| c.id.clone()).collect(),
                    ports,
                    asil,
                },
            );
            for child in &pdef.parts {
                insert_part_usage(graph, &part_defs, &mut nodes, child, Some(&pdef.id));
            }
        }

        for top in graph.top_level_parts.values() {
            if !nodes.contains_key(&top.id) {
                insert_part_usage(graph, &part_defs, &mut nodes, top, None);
            }
        }

        let mut index = Self {
            nodes,
            part_defs,
            edges: Vec::new(),
            ffi_notes: Self::collect_ffi_notes(graph),
        };

        for conn in &graph.connections {
            if let Some(edge) = index.build_edge(conn) {
                index.edges.push(edge);
            }
        }

        index
    }

    fn has_node(&self, id: &ElementId) -> bool {
        self.nodes.contains_key(id)
    }

    fn collect_ffi_notes(graph: &DefinitionGraph) -> Vec<FfiJustification> {
        let mut notes = Vec::new();
        for ann in &graph.metadata_annotations {
            let short = ann.metaclass.rsplit("::").next().unwrap_or(&ann.metaclass);
            if !short.eq_ignore_ascii_case("FreedomFromInterference") {
                continue;
            }
            let between_a = ann
                .properties
                .get("betweenA")
                .map(|s| clean_value_token(s))
                .filter(|s| !s.is_empty());
            let between_b = ann
                .properties
                .get("betweenB")
                .map(|s| clean_value_token(s))
                .filter(|s| !s.is_empty());
            let mechanism = ann
                .properties
                .get("mechanism")
                .map(|s| clean_value_token(s))
                .filter(|s| !s.is_empty());
            notes.push(FfiJustification {
                target_id: ann.target.clone(),
                between_a,
                between_b,
                mechanism,
            });
        }
        notes
    }

    fn build_edge(&self, conn: &ConnectionEdge) -> Option<ArchEdge> {
        let (src_node_id, src_port_name) =
            self.resolve_endpoint(&conn.owner_scope, &conn.source_path)?;
        let (dst_node_id, dst_port_name) =
            self.resolve_endpoint(&conn.owner_scope, &conn.target_path)?;

        let src_inward = src_port_name
            .as_deref()
            .and_then(|p| self.port_is_inward(&src_node_id, p))
            .unwrap_or(false);
        let dst_inward = dst_port_name
            .as_deref()
            .and_then(|p| self.port_is_inward(&dst_node_id, p))
            .unwrap_or(false);

        let (from_node, to_node) = if src_inward && !dst_inward {
            (dst_node_id, src_node_id)
        } else {
            (src_node_id, dst_node_id)
        };

        Some(ArchEdge {
            from_node,
            to_node,
            source_path: conn.source_path.clone(),
            target_path: conn.target_path.clone(),
            edge_id: conn.id.clone(),
        })
    }

    fn port_is_inward(&self, node_id: &ElementId, port_name: &str) -> Option<bool> {
        let node = self.nodes.get(node_id)?;
        let key = port_name.to_ascii_lowercase();
        if let Some(p) = node.ports.get(&key) {
            return Some(p.is_conjugated || p.direction == PortDirection::In);
        }
        if let Some(td) = &node.type_def {
            if let Some(pdef) = self.part_defs.get(td) {
                if let Some(p) = pdef
                    .ports
                    .iter()
                    .find(|p| p.name.eq_ignore_ascii_case(port_name))
                {
                    return Some(p.is_conjugated || p.direction == PortDirection::In);
                }
            }
        }
        None
    }

    fn resolve_endpoint(
        &self,
        owner: &ElementId,
        path: &str,
    ) -> Option<(ElementId, Option<String>)> {
        let segs: Vec<&str> = path
            .split('.')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if segs.is_empty() {
            return None;
        }
        if segs.len() == 1 {
            if let Some(n) = self.resolve_part_ref(segs[0], Some(owner)) {
                return Some((n, None));
            }
            return Some((owner.clone(), Some(segs[0].to_string())));
        }

        let port_name = segs.last().copied().map(ToString::to_string);
        let mut cur = self.resolve_part_ref(segs[0], Some(owner))?;
        for seg in &segs[1..segs.len() - 1] {
            if let Some(child) = self.find_direct_child(&cur, seg) {
                cur = child;
            }
        }
        Some((cur, port_name))
    }

    fn find_direct_child(&self, parent: &ElementId, name: &str) -> Option<ElementId> {
        let node = self.nodes.get(parent)?;
        for cid in &node.children {
            if self
                .nodes
                .get(cid)
                .is_some_and(|c| c.name.eq_ignore_ascii_case(name))
            {
                return Some(cid.clone());
            }
        }
        None
    }

    fn resolve_part_ref(&self, query: &str, scope_hint: Option<&ElementId>) -> Option<ElementId> {
        let cleaned = clean_value_token(query);
        if cleaned.is_empty() {
            return None;
        }
        let direct_id = ElementId::new(&cleaned);
        if self.nodes.contains_key(&direct_id) {
            return Some(direct_id);
        }

        let short = cleaned.rsplit("::").next().unwrap_or(&cleaned);
        let dot_tail = short.rsplit('.').next().unwrap_or(short);

        // 1. Prefer node scoped under hint's parent or matching hint.
        if let Some(hint) = scope_hint {
            let hint_parent = self.nodes.get(hint).and_then(|n| n.parent.as_ref());
            for node in self.nodes.values() {
                if node.type_def.is_some()
                    && (node.name.eq_ignore_ascii_case(dot_tail)
                        || node.name.eq_ignore_ascii_case(short))
                    && (node.parent.as_ref() == Some(hint)
                        || (hint_parent.is_some() && node.parent.as_ref() == hint_parent))
                {
                    return Some(node.id.clone());
                }
            }
        }

        // 2. Match any PartUsage by name.
        if let Some(node) = self.nodes.values().find(|n| {
            n.type_def.is_some()
                && (n.name.eq_ignore_ascii_case(dot_tail) || n.name.eq_ignore_ascii_case(short))
        }) {
            return Some(node.id.clone());
        }

        // 3. Match a PartUsage typed by `PartDef` matching `query` (e.g. "RadarChannel" -> `radar`).
        if let Some(node) = self.nodes.values().find(|n| {
            n.type_def.as_ref().is_some_and(|td| {
                td.as_str() == cleaned || td.short_name().eq_ignore_ascii_case(short)
            })
        }) {
            return Some(node.id.clone());
        }

        // 4. Match a PartDef directly.
        self.nodes
            .values()
            .find(|n| n.name.eq_ignore_ascii_case(short) || n.id.as_str() == cleaned)
            .map(|n| n.id.clone())
    }

    fn collect_subtree(&self, root: &ElementId) -> BTreeSet<ElementId> {
        let mut set = BTreeSet::new();
        let mut stack = vec![root.clone()];
        while let Some(cur) = stack.pop() {
            if !set.insert(cur.clone()) {
                continue;
            }
            if let Some(node) = self.nodes.get(&cur) {
                for cid in &node.children {
                    stack.push(cid.clone());
                }
            }
        }
        set
    }

    fn ancestors_of(&self, node_id: &ElementId) -> BTreeSet<ElementId> {
        let mut set = BTreeSet::new();
        let mut cur = self.nodes.get(node_id).and_then(|n| n.parent.clone());
        while let Some(p) = cur {
            if !set.insert(p.clone()) {
                break;
            }
            cur = self.nodes.get(&p).and_then(|n| n.parent.clone());
        }
        set
    }

    fn has_ffi_for_pair(&self, a: &ElementId, b: &ElementId) -> Option<String> {
        let an = self
            .nodes
            .get(a)
            .map(|n| n.name.as_str())
            .unwrap_or(a.short_name());
        let bn = self
            .nodes
            .get(b)
            .map(|n| n.name.as_str())
            .unwrap_or(b.short_name());
        let matches_endpoint = |spec: &str, id: &ElementId, name: &str| -> bool {
            let s = clean_value_token(spec);
            s == id.as_str()
                || s.eq_ignore_ascii_case(name)
                || s.rsplit("::")
                    .next()
                    .is_some_and(|t| t.eq_ignore_ascii_case(name))
        };
        for note in &self.ffi_notes {
            let mech = note
                .mechanism
                .clone()
                .unwrap_or_else(|| "FFI partition".to_string());
            if let (Some(ba), Some(bb)) = (&note.between_a, &note.between_b) {
                let forward = matches_endpoint(ba, a, an) && matches_endpoint(bb, b, bn);
                let reverse = matches_endpoint(ba, b, bn) && matches_endpoint(bb, a, an);
                if forward || reverse {
                    return Some(mech);
                }
            }
            if note.between_a.is_none()
                && note.between_b.is_none()
                && (note.target_id == *a || note.target_id == *b)
            {
                return Some(mech);
            }
        }
        None
    }

    fn has_ffi_for_resource(&self, res: &ElementId, branches: &[&ElementId]) -> Option<String> {
        for note in &self.ffi_notes {
            let mech = note
                .mechanism
                .clone()
                .unwrap_or_else(|| "FFI partition".to_string());
            if note.target_id == *res && note.between_a.is_none() && note.between_b.is_none() {
                return Some(mech);
            }
        }
        if branches
            .iter()
            .all(|b| self.has_ffi_for_pair(res, b).is_some())
        {
            return self.has_ffi_for_pair(res, branches[0]);
        }
        None
    }

    fn check_independence(
        &self,
        graph: &DefinitionGraph,
        original_asil: AsilLevel,
        branches: &[AsilBranchInfo],
        declared_independent: bool,
        scope_hint: Option<&ElementId>,
    ) -> StructuralIndependenceReport {
        let mut findings = Vec::new();
        let mut ffi_justifications = Vec::new();

        if !declared_independent {
            findings.push(
                "Decomposition explicitly declares independent = false (FFI violated)".to_string(),
            );
        }

        let mut resolved_branches: Vec<(usize, Vec<ElementId>, BTreeSet<ElementId>)> = Vec::new();
        let mut elements_resolved = Vec::new();
        let any_elem_specified = branches.iter().any(|b| b.allocated_element.is_some());

        for (idx, br) in branches.iter().enumerate() {
            if let Some(raw) = &br.allocated_element {
                let mut branch_ids = Vec::new();
                let mut branch_sub = BTreeSet::new();
                let mut names = Vec::new();
                for part_tok in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    if let Some(node_id) = self.resolve_part_ref(part_tok, scope_hint) {
                        branch_sub.extend(self.collect_subtree(&node_id));
                        names.push(node_id.short_name().to_string());
                        branch_ids.push(node_id);
                    } else {
                        names.push(format!("{part_tok} (unresolved)"));
                        findings.push(format!(
                            "Branch `{}` references unknown architectural element `{part_tok}`",
                            br.label
                        ));
                    }
                }
                if !names.is_empty() {
                    elements_resolved.push(format!("{}: {}", br.label, names.join(", ")));
                }
                if !branch_ids.is_empty() {
                    resolved_branches.push((idx, branch_ids, branch_sub));
                }
            }
        }

        if any_elem_specified && resolved_branches.len() < branches.len() && findings.is_empty() {
            findings.push(
                "Not all branches specify an allocated element for FFI verification".to_string(),
            );
        }

        if !any_elem_specified && declared_independent {
            ffi_justifications.push(
                "No architectural elements allocated (elementA/elementB omitted); FFI accepted as declared".to_string(),
            );
        }

        // Pairwise separation + direct edge checks.
        for i in 0..resolved_branches.len() {
            for j in (i + 1)..resolved_branches.len() {
                let (idx_a, ref ids_a, ref sub_a) = resolved_branches[i];
                let (idx_b, ref ids_b, ref sub_b) = resolved_branches[j];
                let lbl_a = &branches[idx_a].label;
                let lbl_b = &branches[idx_b].label;

                let mut separated = true;
                for id_a in ids_a {
                    for id_b in ids_b {
                        if id_a == id_b || sub_a.contains(id_b) || sub_b.contains(id_a) {
                            findings.push(format!(
                                "Branch `{lbl_a}` (`{}`) and branch `{lbl_b}` (`{}`) are not structurally separated (same or nested element)",
                                id_a.short_name(),
                                id_b.short_name()
                            ));
                            separated = false;
                        }
                    }
                }
                if !separated {
                    continue;
                }

                for edge in &self.edges {
                    let a_to_b = sub_a.contains(&edge.from_node) && sub_b.contains(&edge.to_node);
                    let b_to_a = sub_b.contains(&edge.from_node) && sub_a.contains(&edge.to_node);
                    if a_to_b || b_to_a {
                        let edge_justified = self
                            .ffi_notes
                            .iter()
                            .find(|n| n.target_id == edge.edge_id)
                            .and_then(|n| n.mechanism.clone())
                            .or_else(|| {
                                ids_a.iter().find_map(|id_a| {
                                    ids_b
                                        .iter()
                                        .find_map(|id_b| self.has_ffi_for_pair(id_a, id_b))
                                })
                            });
                        if let Some(mech) = edge_justified {
                            ffi_justifications.push(format!(
                                "Direct connection `{} -> {}` justified by @FreedomFromInterference ({mech})",
                                edge.source_path, edge.target_path
                            ));
                        } else {
                            findings.push(format!(
                                "Unisolated direct connection `{} -> {}` couples `{}` and `{}`",
                                edge.source_path,
                                edge.target_path,
                                edge.from_node.short_name(),
                                edge.to_node.short_name()
                            ));
                        }
                    }
                }
            }
        }

        // Shared upstream resource (CCF) vs qualified downstream voter check.
        if resolved_branches.len() >= 2 {
            let mut common_ancestors = self.ancestors_of(&resolved_branches[0].1[0]);
            for (_, ids, _) in &resolved_branches {
                for id in ids {
                    let anc = self.ancestors_of(id);
                    common_ancestors.retain(|a| anc.contains(a));
                }
            }
            let branch_union: BTreeSet<ElementId> = resolved_branches
                .iter()
                .flat_map(|(_, _, sub)| sub.iter().cloned())
                .collect();

            let mut external_nodes: BTreeSet<ElementId> = BTreeSet::new();
            for edge in &self.edges {
                if branch_union.contains(&edge.from_node) && !branch_union.contains(&edge.to_node) {
                    external_nodes.insert(edge.to_node.clone());
                }
                if branch_union.contains(&edge.to_node) && !branch_union.contains(&edge.from_node) {
                    external_nodes.insert(edge.from_node.clone());
                }
            }

            for ext_id in external_nodes {
                if common_ancestors.contains(&ext_id) {
                    continue;
                }
                let mut upstream_to: Vec<usize> = Vec::new();
                let mut downstream_from: Vec<usize> = Vec::new();
                for (b_pos, (_, _, sub)) in resolved_branches.iter().enumerate() {
                    if self
                        .edges
                        .iter()
                        .any(|e| e.from_node == ext_id && sub.contains(&e.to_node))
                    {
                        upstream_to.push(b_pos);
                    }
                    if self
                        .edges
                        .iter()
                        .any(|e| e.to_node == ext_id && sub.contains(&e.from_node))
                    {
                        downstream_from.push(b_pos);
                    }
                }

                let ext_name = self
                    .nodes
                    .get(&ext_id)
                    .map(|n| n.name.as_str())
                    .unwrap_or(ext_id.short_name());
                let touched_ids: Vec<&ElementId> = resolved_branches
                    .iter()
                    .flat_map(|(_, ids, _)| ids.iter())
                    .collect();
                let ext_asil = self
                    .nodes
                    .get(&ext_id)
                    .and_then(|n| n.asil)
                    .or_else(|| asil_from_annotations(graph, &ext_id));

                if upstream_to.len() >= 2 {
                    if let Some(mech) = self.has_ffi_for_resource(&ext_id, &touched_ids) {
                        ffi_justifications.push(format!(
                            "Shared upstream `{ext_name}` justified by @FreedomFromInterference ({mech})"
                        ));
                    } else {
                        findings.push(format!(
                            "Common Cause Failure (CCF): shared upstream `{ext_name}` feeds {} independent branches without @FreedomFromInterference",
                            upstream_to.len()
                        ));
                    }
                } else if downstream_from.len() >= 2 {
                    if ext_asil.is_some_and(|a| a.rank() >= original_asil.rank()) {
                        ffi_justifications.push(format!(
                            "Downstream `{ext_name}` qualified at {} >= {}",
                            ext_asil.unwrap().short_label(),
                            original_asil.short_label()
                        ));
                    } else if let Some(mech) = self.has_ffi_for_resource(&ext_id, &touched_ids) {
                        ffi_justifications.push(format!(
                            "Downstream `{ext_name}` isolated by @FreedomFromInterference ({mech})"
                        ));
                    } else {
                        let got = ext_asil
                            .map(AsilLevel::short_label)
                            .unwrap_or("unassigned ASIL");
                        findings.push(format!(
                            "Downstream merging element `{ext_name}` ({got}) is below required {}",
                            original_asil.short_label()
                        ));
                    }
                } else if upstream_to.len() + downstream_from.len() >= 2 {
                    if let Some(mech) = self.has_ffi_for_resource(&ext_id, &touched_ids) {
                        ffi_justifications.push(format!(
                            "Shared interface `{ext_name}` justified by @FreedomFromInterference ({mech})"
                        ));
                    } else {
                        findings.push(format!(
                            "Shared element `{ext_name}` couples multiple decomposed branches without @FreedomFromInterference"
                        ));
                    }
                }
            }
        }

        let verified = findings.is_empty();
        StructuralIndependenceReport {
            declared_independent,
            verified,
            elements_resolved,
            findings,
            ffi_justifications,
        }
    }
}

fn resolve_part_def<'a>(
    part_defs: &'a BTreeMap<ElementId, PartDef>,
    td: &ElementId,
) -> Option<&'a PartDef> {
    part_defs.get(td).or_else(|| {
        let short = td.short_name();
        part_defs
            .values()
            .find(|d| d.id.as_str() == td.as_str() || d.name.eq_ignore_ascii_case(short))
    })
}

fn insert_part_usage(
    graph: &DefinitionGraph,
    part_defs: &BTreeMap<ElementId, PartDef>,
    nodes: &mut BTreeMap<ElementId, ArchNode>,
    usage: &PartUsage,
    parent: Option<&ElementId>,
) {
    let resolved_def = usage
        .type_def
        .as_ref()
        .and_then(|td| resolve_part_def(part_defs, td));
    let resolved_def_id = resolved_def.map(|d| &d.id).or(usage.type_def.as_ref());
    let type_attrs = resolved_def.map(|d| d.attribute_usages.as_slice());
    let asil = element_asil(graph, &usage.id, resolved_def_id, &usage.attributes).or_else(|| {
        type_attrs
            .and_then(|attrs| resolved_def_id.and_then(|td| element_asil(graph, td, None, attrs)))
    });

    let mut ports = BTreeMap::new();
    for p in &usage.ports {
        ports.insert(p.name.to_ascii_lowercase(), p.clone());
    }
    if let Some(pdef) = resolved_def {
        for p in &pdef.ports {
            ports
                .entry(p.name.to_ascii_lowercase())
                .or_insert_with(|| p.clone());
        }
    }

    let mut children: Vec<ElementId> = usage.nested_parts.iter().map(|c| c.id.clone()).collect();
    if children.is_empty() {
        if let Some(pdef) = resolved_def {
            children = pdef.parts.iter().map(|c| c.id.clone()).collect();
        }
    }

    nodes.insert(
        usage.id.clone(),
        ArchNode {
            id: usage.id.clone(),
            name: usage.name.clone(),
            type_def: resolved_def_id.cloned(),
            parent: parent.cloned(),
            children,
            ports,
            asil,
        },
    );

    for child in &usage.nested_parts {
        insert_part_usage(graph, part_defs, nodes, child, Some(&usage.id));
    }
}

fn element_asil(
    graph: &DefinitionGraph,
    elem_id: &ElementId,
    type_def: Option<&ElementId>,
    attrs: &[syssur_model::AttributeUsage],
) -> Option<AsilLevel> {
    if let Some(lvl) = asil_from_annotations(graph, elem_id) {
        return Some(lvl);
    }
    for attr in attrs {
        let key = attr.name.trim().trim_start_matches(":>>").trim();
        if key.eq_ignore_ascii_case("asil") {
            if let Some(val) = attr.value_expr.as_deref() {
                if let Some(lvl) = AsilLevel::parse_str(val) {
                    return Some(lvl);
                }
            }
        }
    }
    type_def.and_then(|td| asil_from_annotations(graph, td))
}
