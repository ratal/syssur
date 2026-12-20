use super::*;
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

pub(crate) fn collect_recursive_leaves(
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
