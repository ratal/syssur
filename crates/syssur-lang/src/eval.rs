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

        let (model, unit_files) = match build_workspace_model(&files_owned, &libs_owned) {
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

        let mut constraints = Vec::with_capacity(report.constraints.len());
        let mut satisfied = 0usize;
        let mut violated = 0usize;
        let mut undecided = 0usize;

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

        let narrowed_ranges = report
            .ranges
            .into_iter()
            .filter(|r| r.narrowed)
            .map(|r| {
                let range_str = match (r.as_written, r.unit) {
                    (Some(wr), _) => format!("{} [{}] ({} SI)", wr.range, wr.unit, r.range),
                    (None, Some(u)) => format!("{} [{u}]", r.range),
                    (None, None) => r.range,
                };
                FeatureDomainEntry {
                    feature: r.feature,
                    range: range_str,
                }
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
        }
    })
}
