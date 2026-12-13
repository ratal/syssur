//! SysML v2 / KerML expression evaluation and interval + Z3 SMT constraint verification.
//! - `evaluate_expression` works on both Native and `wasm32-unknown-unknown`.
//! - `verify_workspace_with_solver` runs `sysmlv2-solve` (interval propagation + optional Z3)
//!   on Native (`cfg(not(target_arch = "wasm32"))`), exposed locally in `syssur-app` / `syssur-cli`
//!   and over HTTP (`POST /api/v1/verify`) by `syssur-server` for Browser/WASM clients.

use crate::interchange::run_with_large_stack;
use crate::prepared_standard_library;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use sysmlv2_model::json::ResolvedModel;
use sysmlv2_model::model::Model;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvalResult {
    pub expression: String,
    pub scope: Option<String>,
    pub value: String,
    pub approx: Option<String>,
    pub si_hint: Option<String>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmtConstraintOutcome {
    pub name: String,
    pub file: String,
    pub element_type: String,
    pub asserted: bool,
    pub eval_status: String,
    pub propagate_status: Option<String>,
    pub smt_status: Option<String>,
    pub witnesses: Vec<(String, String)>,
    pub bindings: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeatureDomainEntry {
    pub feature: String,
    pub range: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmtVerifyResponse {
    pub engine: String,
    pub z3_available: bool,
    pub z3_version: Option<String>,
    pub constraints: Vec<SmtConstraintOutcome>,
    pub narrowed_ranges: Vec<FeatureDomainEntry>,
    pub satisfied: usize,
    pub violated: usize,
    pub undecided: usize,
    #[serde(default)]
    pub asil_decompositions: Vec<crate::safety_smt::AsilDecompositionProof>,
}

fn build_workspace_model(
    files: &BTreeMap<String, String>,
    external_libraries: &BTreeMap<String, String>,
) -> Result<(Model, Vec<String>), String> {
    let mut model = Model::new();
    prepared_standard_library()
        .clone()
        .install(&mut model)
        .map_err(|e| format!("Failed to install OMG SysML v2 stdlib: {e}"))?;
    let mut unit_files = vec![String::new(); model.unit_count()];
    for (lib_name, lib_src) in external_libraries {
        model.add_library_source(lib_name.clone(), lib_src);
        unit_files.push(lib_name.clone());
    }
    for (file, src) in files {
        model.add_source(file.clone(), src);
        unit_files.push(file.clone());
    }
    Ok((model, unit_files))
}

/// Evaluates a SysML v2 / KerML expression against the workspace model (and stdlib)
/// in an optional qualified `scope_qn` (`Pkg` or `Pkg::PartDef`), returning exact,
/// approximate, and SI-hint renderings cleanly on both Native and WASM.
pub fn evaluate_expression(
    files: &BTreeMap<String, String>,
    external_libraries: &BTreeMap<String, String>,
    scope_qn: Option<&str>,
    expr_src: &str,
) -> EvalResult {
    let expr_trimmed = expr_src.trim().to_string();
    let scope_clean = scope_qn
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    if expr_trimmed.is_empty() {
        return EvalResult {
            expression: expr_trimmed,
            scope: scope_clean,
            value: String::new(),
            approx: None,
            si_hint: None,
            error: Some("Expression cannot be empty".to_string()),
        };
    }

    let files_owned = files.clone();
    let libs_owned = external_libraries.clone();
    let expr_owned = expr_trimmed.clone();
    let scope_owned = scope_clean.clone();

    run_with_large_stack(move || {
        let parsed_expr = sysmlv2_syntax::parser::parse_expression(&expr_owned);
        let fatal_diag = parsed_expr
            .diagnostics
            .iter()
            .find(|d| matches!(d.severity, sysmlv2_syntax::diag::Severity::Error))
            .map(|d| d.message.clone());

        let (mut model, _unit_files) = match build_workspace_model(&files_owned, &libs_owned) {
            Ok(v) => v,
            Err(err) => {
                return EvalResult {
                    expression: expr_owned,
                    scope: scope_owned,
                    value: String::new(),
                    approx: None,
                    si_hint: None,
                    error: Some(err),
                };
            }
        };

        // Ensure an SI-imported fallback scope is always available when no user file
        // explicitly imports `SI::*` at workspace root.
        let mut expr_scope_fallback_unit = false;
        if scope_owned.is_none() {
            model.add_source(
                "__syssur_eval_ctx.sysml".to_string(),
                "package __SyssurEvalCtx { import SI::*; import ScalarValues::*; }\n",
            );
            expr_scope_fallback_unit = true;
        }

        let mut resolved = ResolvedModel::build(&model);
        let target_scope = if let Some(ref qn) = scope_owned {
            match resolved
                .resolve_qualified(qn)
                .and_then(|elem| resolved.element_scope(elem))
            {
                Some(sc) => sc,
                None => {
                    let msg = format!("Unknown evaluation scope '{qn}'");
                    return EvalResult {
                        expression: expr_owned,
                        scope: scope_owned,
                        value: String::new(),
                        approx: None,
                        si_hint: None,
                        error: Some(msg),
                    };
                }
            }
        } else if expr_scope_fallback_unit {
            resolved
                .resolve_qualified("__SyssurEvalCtx")
                .and_then(|elem| resolved.element_scope(elem))
                .unwrap_or_else(|| resolved.root_scope())
        } else {
            resolved.root_scope()
        };

        let eval_res = match (&parsed_expr.expr, fatal_diag) {
            (Some(ast_expr), None) => match resolved.query(target_scope, ast_expr) {
                Ok(v) => Ok(v),
                Err(err) => {
                    if expr_owned.contains("::") {
                        resolved
                            .evaluate_qualified(&expr_owned)
                            .or(Err(format!("{err}")))
                    } else {
                        Err(format!("{err}"))
                    }
                }
            },
            (Some(ast_expr), Some(msg)) => resolved
                .query(target_scope, ast_expr)
                .map_err(|e| format!("{msg}; {e}")),
            (None, Some(msg)) => {
                if expr_owned.contains("::") {
                    resolved.evaluate_qualified(&expr_owned).map_err(|_| msg)
                } else {
                    Err(msg)
                }
            }
            (None, None) => Err("Failed to parse expression".to_string()),
        };

        match eval_res {
            Ok(val) => {
                let exact = val.to_string();
                let approx_str = val.to_approx_string();
                let approx = (approx_str != exact).then_some(approx_str);
                let si_hint = crate::units::parse_quantity_to_si_hint(&exact);
                EvalResult {
                    expression: expr_owned,
                    scope: scope_owned,
                    value: exact,
                    approx,
                    si_hint,
                    error: None,
                }
            }
            Err(err) => EvalResult {
                expression: expr_owned,
                scope: scope_owned,
                value: String::new(),
                approx: None,
                si_hint: None,
                error: Some(err),
            },
        }
    })
}

/// Runs interval constraint propagation and (when `use_z3` is enabled and `z3` is
/// available on `PATH`) Z3 SMT solving across the workspace.
#[cfg(not(target_arch = "wasm32"))]
pub fn verify_workspace_with_solver(
    files: &BTreeMap<String, String>,
    external_libraries: &BTreeMap<String, String>,
    use_z3: bool,
) -> SmtVerifyResponse {
    use sysmlv2_model::check::ConstraintVerdict;
    use sysmlv2_solve::{
        verify_constraints_with, z3_version, PropagateConfig, PropagateOutcome, SolveOutcome,
        SolverConfig,
    };

    let files_owned = files.clone();
    let libs_owned = external_libraries.clone();

    run_with_large_stack(move || {
        let solver_cfg = SolverConfig::default();
        let z3_ver = if use_z3 {
            z3_version(&solver_cfg).ok()
        } else {
            None
        };
        let z3_available = z3_ver.is_some();
        let active_solver = if z3_available {
            Some(&solver_cfg)
        } else {
            None
        };

        let parsed = crate::SysmlEngine::parse_workspace_with_options(
            &files_owned,
            &libs_owned,
            &crate::lint::LintOptions {
                enabled: false,
                config_json: None,
            },
        );
        let asil_specs = crate::safety_smt::extract_asil_decomposition_specs(&parsed.graph);
        let mut solver_files = files_owned.clone();
        if let Some(asil_unit) = crate::safety_smt::synthesize_asil_smt_unit(&asil_specs) {
            solver_files.insert(
                crate::safety_smt::ASIL_SMT_VIRTUAL_FILE.to_string(),
                asil_unit,
            );
        }

        let (model, unit_files) = match build_workspace_model(&solver_files, &libs_owned) {
            Ok(pair) => pair,
            Err(err) => {
                return SmtVerifyResponse {
                    engine: format!("error: {err}"),
                    z3_available,
                    z3_version: z3_ver,
                    constraints: Vec::new(),
                    narrowed_ranges: Vec::new(),
                    satisfied: 0,
                    violated: 0,
                    undecided: 0,
                    asil_decompositions: crate::safety_smt::evaluate_asil_decompositions_pure(
                        &parsed.graph,
                    ),
                };
            }
        };

        let prop_cfg = PropagateConfig::default();
        let mut resolved = ResolvedModel::build(&model);
        let report = match verify_constraints_with(&mut resolved, &model, active_solver, &prop_cfg)
        {
            Ok(rep) => rep,
            Err(_) => {
                // Retry interval-only if Z3 errored mid-run.
                verify_constraints_with(&mut resolved, &model, None, &prop_cfg)
                    .expect("interval-only verify_constraints_with cannot fail")
            }
        };

        #[derive(Clone)]
        struct AsilSolverOutcome {
            satisfied: bool,
            violated: bool,
            smt_status: Option<String>,
            witnesses: Vec<(String, String)>,
        }

        let mut constraints = Vec::with_capacity(report.constraints.len());
        let mut satisfied = 0usize;
        let mut violated = 0usize;
        let mut undecided = 0usize;
        let mut asil_outcomes: BTreeMap<String, AsilSolverOutcome> = BTreeMap::new();

        for c in report.constraints {
            let file = unit_files
                .get(c.unit)
                .cloned()
                .unwrap_or_else(|| "<workspace>".to_string());
            if file.is_empty() {
                continue;
            }
            let eval_status = match &c.verdict {
                ConstraintVerdict::Satisfied => "Satisfied".to_string(),
                ConstraintVerdict::Violated => "Violated".to_string(),
                ConstraintVerdict::Undecided(reason) => format!("Undecided ({reason})"),
            };

            let propagate_status = c.propagate.as_ref().map(|p| match p {
                PropagateOutcome::Satisfied => "Satisfied (interval)".to_string(),
                PropagateOutcome::Violated => "Violated (interval)".to_string(),
                PropagateOutcome::Unsatisfiable => "Unsatisfiable (empty domain)".to_string(),
                PropagateOutcome::Undecided => "Undecided (contingent)".to_string(),
                PropagateOutcome::Unsupported(r) => format!("Unsupported ({r})"),
                other => format!("{other:?}"),
            });

            let mut witnesses: Vec<(String, String)> = Vec::new();
            let smt_status = c.solve.as_ref().map(|s| match s {
                SolveOutcome::Valid => "Valid (for all assignments)".to_string(),
                SolveOutcome::Satisfiable(w) => {
                    for (feat, val) in w {
                        witnesses.push((feat.clone(), val.to_string()));
                    }
                    "Satisfiable (witness found)".to_string()
                }
                SolveOutcome::Unsatisfiable => "Unsatisfiable (provably violated)".to_string(),
                SolveOutcome::Unknown(r) => format!("Unknown ({r})"),
                other => format!("{other:?}"),
            });

            let is_sat = matches!(c.verdict, ConstraintVerdict::Satisfied)
                || matches!(c.propagate, Some(PropagateOutcome::Satisfied))
                || matches!(c.solve, Some(SolveOutcome::Valid));
            let is_viol = matches!(c.verdict, ConstraintVerdict::Violated)
                || matches!(
                    c.propagate,
                    Some(PropagateOutcome::Violated | PropagateOutcome::Unsatisfiable)
                )
                || matches!(c.solve, Some(SolveOutcome::Unsatisfiable));

            if file == crate::safety_smt::ASIL_SMT_VIRTUAL_FILE {
                let pkg_prefix = format!("{}::", crate::safety_smt::ASIL_SMT_PACKAGE);
                let key = c
                    .bindings
                    .iter()
                    .find_map(|b| {
                        b.feature
                            .strip_prefix(&pkg_prefix)
                            .and_then(|rest| rest.split("::").next())
                            .map(ToString::to_string)
                    })
                    .unwrap_or_else(|| {
                        let raw_name = c.name.clone().unwrap_or_default();
                        raw_name
                            .strip_prefix(&pkg_prefix)
                            .unwrap_or(&raw_name)
                            .split("::")
                            .next()
                            .unwrap_or(&raw_name)
                            .to_string()
                    });
                let effective_smt = smt_status.or(propagate_status);
                asil_outcomes.insert(
                    key,
                    AsilSolverOutcome {
                        satisfied: is_sat,
                        violated: is_viol,
                        smt_status: effective_smt,
                        witnesses,
                    },
                );
                continue;
            }

            if is_sat {
                satisfied += 1;
            } else if is_viol {
                violated += 1;
            } else {
                undecided += 1;
            }

            let bindings = c
                .bindings
                .into_iter()
                .map(|b| {
                    let rendered = b.value.unwrap_or_else(|| "<unbound>".to_string());
                    (b.feature, rendered)
                })
                .collect();

            constraints.push(SmtConstraintOutcome {
                name: c.name.unwrap_or_else(|| c.element_type.to_string()),
                file,
                element_type: c.element_type.to_string(),
                asserted: c.asserted,
                eval_status,
                propagate_status,
                smt_status,
                witnesses,
                bindings,
            });
        }

        let asil_prefix = format!("{}::", crate::safety_smt::ASIL_SMT_PACKAGE);
        let mut narrowed_ranges = Vec::new();
        let mut asil_narrowed_ranges: Vec<(String, String)> = Vec::new();
        for r in report.ranges {
            if !r.narrowed {
                continue;
            }
            let range_str = match (r.as_written, r.unit) {
                (Some(wr), _) => format!("{} [{}] ({} SI)", wr.range, wr.unit, r.range),
                (None, Some(u)) => format!("{} [{u}]", r.range),
                (None, None) => r.range,
            };
            if r.feature.starts_with(&asil_prefix) {
                asil_narrowed_ranges.push((r.feature, range_str));
            } else {
                narrowed_ranges.push(FeatureDomainEntry {
                    feature: r.feature,
                    range: range_str,
                });
            }
        }

        let asil_decompositions = asil_specs
            .into_iter()
            .enumerate()
            .map(|(idx, spec)| {
                let req_name = format!("asil_decomp_{idx}");
                let outcome = asil_outcomes
                    .remove(&req_name)
                    .or_else(|| {
                        asil_outcomes
                            .iter()
                            .find(|(k, _)| k.contains(&req_name))
                            .map(|(_, v)| v.clone())
                    })
                    .unwrap_or(AsilSolverOutcome {
                        satisfied: false,
                        violated: false,
                        smt_status: None,
                        witnesses: Vec::new(),
                    });
                crate::safety_smt::finalize_spec_with_solver(
                    &req_name,
                    spec,
                    outcome.satisfied,
                    outcome.violated,
                    outcome.smt_status,
                    outcome.witnesses,
                    &asil_narrowed_ranges,
                )
            })
            .collect();

        let engine = if z3_available {
            "Interval Propagation + Z3 SMT".to_string()
        } else {
            "Interval Propagation (Z3 binary not detected)".to_string()
        };

        SmtVerifyResponse {
            engine,
            z3_available,
            z3_version: z3_ver,
            constraints,
            narrowed_ranges,
            satisfied,
            violated,
            undecided,
            asil_decompositions,
        }
    })
}
