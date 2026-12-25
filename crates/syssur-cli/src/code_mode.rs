use crate::analysis::{
    black_box_package_summary, impact_analysis, lint_report, policy_filtered_graph,
    traceability_report, verify_report,
};
use crate::policy::{
    check_command_policy, check_file_write_policy, file_read_visibility, packages_in_file,
    AccessPolicy, PackageVisibility, WriteScope,
};
use crate::workspace::{unified_diff, WorkspaceSession};
use rhai::module_resolvers::DummyModuleResolver;
use rhai::serde::{from_dynamic, to_dynamic};
use rhai::{Array, Dynamic, Engine, EvalAltResult, Map, Scope};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use syssur_cmd::{apply_text_edit, plan_text_edit, SyssurCommand};
use syssur_export::{
    build_scene_for_scope_with_direction, export_mermaid, export_plantuml, export_png, export_svg,
    resolve_view_scope, ExportTheme, LayoutDirection, PngOptions, SvgOptions,
};
use syssur_lang::interchange::{
    export_compact_json, export_full_json, export_json_ld, export_rdf_turtle, export_xmi,
};
use syssur_lang::SysmlEngine;
use syssur_model::{DefinitionGraph, DiagnosticSeverity};

#[derive(Clone, Debug)]
pub struct CodeModeLimits {
    pub max_operations: u64,
    pub max_call_levels: usize,
    pub max_expr_depth: usize,
    pub max_string_size: usize,
    pub max_array_size: usize,
    pub max_map_size: usize,
    pub timeout_ms: u64,
}

impl Default for CodeModeLimits {
    fn default() -> Self {
        Self {
            max_operations: 250_000,
            max_call_levels: 32,
            max_expr_depth: 64,
            max_string_size: 2_097_152,
            max_array_size: 10_000,
            max_map_size: 2_000,
            timeout_ms: 5_000,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FileDiffEntry {
    pub file: String,
    pub unified_diff: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExecuteOutcome {
    pub committed: bool,
    pub rolled_back: bool,
    pub dry_run: bool,
    pub value: Value,
    pub logs: Vec<String>,
    pub diffs: Vec<FileDiffEntry>,
    pub diagnostics: crate::analysis::LintReport,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

struct TransactionState {
    files: BTreeMap<String, String>,
    external_libraries: BTreeMap<String, String>,
    graph: DefinitionGraph,
    dirty_graph: bool,
    modified_files: BTreeSet<String>,
    policy: Arc<dyn AccessPolicy>,
}

impl TransactionState {
    fn ensure_graph(&mut self) {
        if self.dirty_graph {
            self.graph = syssur_analysis::parse_and_analyze_workspace(
                &self.files,
                &self.external_libraries,
                &syssur_lang::lint::LintOptions::default(),
            )
            .graph;
            self.dirty_graph = false;
        }
    }

    fn ensure_policy_graph(&mut self) {
        if !self.policy.has_unrestricted_package_writes() {
            self.ensure_graph();
        }
    }
}

#[derive(Clone)]
pub struct SyssurApiHandle {
    state: Arc<Mutex<TransactionState>>,
}

fn rhai_err(msg: impl Into<String>) -> Box<EvalAltResult> {
    Box::new(EvalAltResult::ErrorRuntime(
        Dynamic::from(msg.into()),
        rhai::Position::NONE,
    ))
}

mod api;

pub fn parse_command_from_rhai_map(cmd_map: Map) -> Result<SyssurCommand, String> {
    let val: Value =
        from_dynamic(&Dynamic::from(cmd_map)).map_err(|e| format!("Invalid command map: {e}"))?;
    parse_command_from_json(val)
}

pub fn parse_command_from_json(val: Value) -> Result<SyssurCommand, String> {
    if let Value::Object(mut obj) = val {
        if let Some(Value::String(kind)) = obj.remove("kind") {
            if !obj.contains_key("package") {
                if let Some(pkg_val) = obj.remove("pkg") {
                    obj.insert("package".to_string(), pkg_val);
                }
            }
            let wrapped = Value::Object({
                let mut m = serde_json::Map::new();
                m.insert(kind, Value::Object(obj));
                m
            });
            return serde_json::from_value::<SyssurCommand>(wrapped)
                .map_err(|e| format!("Invalid SyssurCommand fields: {e}"));
        }
        return serde_json::from_value::<SyssurCommand>(Value::Object(obj))
            .map_err(|e| format!("Invalid SyssurCommand JSON: {e}"));
    }
    Err("Expected a map/object describing SyssurCommand".to_string())
}

fn build_sandboxed_rhai_engine(
    limits: &CodeModeLimits,
    baseline_files: Arc<BTreeMap<String, String>>,
    logs: Arc<Mutex<Vec<String>>>,
) -> Engine {
    let mut engine = Engine::new();
    engine.set_max_operations(limits.max_operations);
    engine.set_max_call_levels(limits.max_call_levels);
    engine.set_max_expr_depths(limits.max_expr_depth, limits.max_expr_depth);
    engine.set_max_string_size(limits.max_string_size);
    engine.set_max_array_size(limits.max_array_size);
    engine.set_max_map_size(limits.max_map_size);
    engine.set_module_resolver(DummyModuleResolver::new());
    engine.disable_symbol("eval");

    let start = std::time::Instant::now();
    let timeout = std::time::Duration::from_millis(limits.timeout_ms);
    engine.on_progress(move |_ops| {
        if start.elapsed() > timeout {
            Some(Dynamic::from(format!(
                "Code Mode execution timed out after {}ms",
                timeout.as_millis()
            )))
        } else {
            None
        }
    });

    let print_logs = logs.clone();
    engine.on_print(move |s| {
        if let Ok(mut buf) = print_logs.lock() {
            buf.push(s.to_string());
        }
    });
    let debug_logs = logs;
    engine.on_debug(move |s, _src, _pos| {
        if let Ok(mut buf) = debug_logs.lock() {
            buf.push(format!("[debug] {s}"));
        }
    });

    engine
        .register_type_with_name::<SyssurApiHandle>("SyssurApi")
        .register_fn("list_files", |api: &mut SyssurApiHandle| api.list_files())
        .register_fn("list_packages", |api: &mut SyssurApiHandle| {
            api.list_packages()
        })
        .register_fn("get_source", |api: &mut SyssurApiHandle, file: &str| {
            api.get_source(file)
        })
        .register_fn("list_elements", |api: &mut SyssurApiHandle| {
            api.list_elements(None)
        })
        .register_fn("list_elements", |api: &mut SyssurApiHandle, kind: &str| {
            api.list_elements(Some(kind))
        })
        .register_fn("get_element", |api: &mut SyssurApiHandle, id: &str| {
            api.get_element(id)
        })
        .register_fn("get_diagnostics", |api: &mut SyssurApiHandle| {
            api.get_diagnostics()
        })
        .register_fn("query_traceability", |api: &mut SyssurApiHandle| {
            api.query_traceability(None)
        })
        .register_fn(
            "query_traceability",
            |api: &mut SyssurApiHandle, kind: &str| api.query_traceability(Some(kind)),
        )
        .register_fn("verify_constraints", |api: &mut SyssurApiHandle| {
            api.verify_constraints()
        })
        .register_fn(
            "impact_analysis",
            |api: &mut SyssurApiHandle, target: &str| api.impact_analysis(target, 4),
        )
        .register_fn(
            "impact_analysis",
            |api: &mut SyssurApiHandle, target: &str, depth: i64| {
                api.impact_analysis(target, depth)
            },
        )
        .register_fn(
            "export_interchange",
            |api: &mut SyssurApiHandle, format: &str| api.export_interchange(format),
        )
        .register_fn(
            "export_diagram",
            |api: &mut SyssurApiHandle, format: &str| api.export_diagram(format, None),
        )
        .register_fn(
            "export_diagram",
            |api: &mut SyssurApiHandle, format: &str, opts: Map| {
                api.export_diagram(format, Some(opts))
            },
        )
        .register_fn(
            "generate_document",
            |api: &mut SyssurApiHandle, format: &str| api.generate_document(format, None),
        )
        .register_fn(
            "generate_document",
            |api: &mut SyssurApiHandle, format: &str, opts: Map| {
                api.generate_document(format, Some(opts))
            },
        )
        .register_fn(
            "apply_command",
            |api: &mut SyssurApiHandle, cmd_map: Map| api.apply_command(cmd_map),
        )
        .register_fn(
            "propose_edit",
            |api: &mut SyssurApiHandle, file: &str, content: &str| api.propose_edit(file, content),
        )
        .register_fn(
            "create_file",
            |api: &mut SyssurApiHandle, file: &str, content: &str| api.create_file(file, content),
        )
        .register_fn("format_file", |api: &mut SyssurApiHandle, file: &str| {
            api.format_file(file)
        })
        .register_fn("diff", move |api: &mut SyssurApiHandle| {
            api.diff(&baseline_files)
        });

    engine
}

/// Executes a Rhai Code Mode script transactionally against `session`.
pub async fn execute_script(
    session: &mut WorkspaceSession,
    policy: Arc<dyn AccessPolicy>,
    code: &str,
    dry_run: bool,
    allow_errors: bool,
    limits: &CodeModeLimits,
) -> Result<ExecuteOutcome, String> {
    let baseline_files = Arc::new(session.files.clone());
    let before_graph = session.graph.clone();
    let tx_state = Arc::new(Mutex::new(TransactionState {
        files: session.files.clone(),
        external_libraries: session.external_libraries.clone(),
        graph: before_graph.clone(),
        dirty_graph: false,
        modified_files: BTreeSet::new(),
        policy: policy.clone(),
    }));
    let api_handle = SyssurApiHandle {
        state: tx_state.clone(),
    };
    let logs = Arc::new(Mutex::new(Vec::<String>::new()));
    let mut engine = build_sandboxed_rhai_engine(limits, baseline_files.clone(), logs.clone());
    let _sil_cap = syssur_sim::rhai_sil::register_sil_functions(&mut engine, before_graph.clone());

    let mut scope = Scope::new();
    scope.push("syssur", api_handle);

    let eval_res = engine.eval_with_scope::<Dynamic>(&mut scope, code);
    let captured_logs = logs
        .lock()
        .map(|l| l.clone())
        .map_err(|_| "Rhai log capture state was poisoned".to_string())?;

    let dyn_val = match eval_res {
        Ok(v) => v,
        Err(err) => {
            return Err(if captured_logs.is_empty() {
                format!("Rhai execution failed (rolled back): {err}")
            } else {
                format!(
                    "Rhai execution failed (rolled back): {err}\nLogs:\n{}",
                    captured_logs.join("\n")
                )
            });
        }
    };

    let json_val: Value =
        from_dynamic(&dyn_val).unwrap_or_else(|_| Value::String(dyn_val.to_string()));

    let (staged_files, modified_list, final_graph) = {
        let mut st = tx_state.lock().expect("tx lock");
        st.ensure_graph();
        let mods: Vec<String> = st.modified_files.iter().cloned().collect();
        (st.files.clone(), mods, st.graph.clone())
    };

    let mut diffs = Vec::new();
    for f in &modified_list {
        let before = baseline_files.get(f).map(String::as_str).unwrap_or("");
        let after = staged_files.get(f).map(String::as_str).unwrap_or("");
        let udiff = unified_diff(f, before, after);
        if !udiff.is_empty() {
            diffs.push(FileDiffEntry {
                file: f.clone(),
                unified_diff: udiff,
            });
        }
    }

    let diag_report = lint_report(&staged_files, &final_graph, &*policy, false);

    // Check if edits introduced new syntax/semantic errors in modified files or overall.
    let before_errs = before_graph
        .diagnostics
        .iter()
        .filter(|d| matches!(d.severity, DiagnosticSeverity::Error))
        .count();
    let after_errs = final_graph
        .diagnostics
        .iter()
        .filter(|d| matches!(d.severity, DiagnosticSeverity::Error))
        .count();
    let modified_set: BTreeSet<String> = modified_list.iter().cloned().collect();
    let errs_in_modified = final_graph
        .diagnostics
        .iter()
        .filter(|d| {
            matches!(d.severity, DiagnosticSeverity::Error) && modified_set.contains(&d.span.file)
        })
        .count();
    let before_errs_in_modified = before_graph
        .diagnostics
        .iter()
        .filter(|d| {
            matches!(d.severity, DiagnosticSeverity::Error) && modified_set.contains(&d.span.file)
        })
        .count();

    let introduced_errors = !modified_list.is_empty()
        && (errs_in_modified > before_errs_in_modified || after_errs > before_errs);

    if dry_run || modified_list.is_empty() {
        return Ok(ExecuteOutcome {
            committed: false,
            rolled_back: false,
            dry_run,
            value: json_val,
            logs: captured_logs,
            diffs,
            diagnostics: diag_report,
            error: None,
        });
    }

    if introduced_errors && !allow_errors {
        return Ok(ExecuteOutcome {
            committed: false,
            rolled_back: true,
            dry_run: false,
            value: json_val,
            logs: captured_logs,
            diffs,
            diagnostics: diag_report,
            error: Some(
                "Transaction rolled back because edits introduced SysML errors (pass allow_errors: true to override)"
                    .to_string(),
            ),
        });
    }

    session
        .commit_files_with_graph(staged_files, &modified_list, final_graph)
        .await
        .map_err(|e| e.to_string())?;

    Ok(ExecuteOutcome {
        committed: true,
        rolled_back: false,
        dry_run: false,
        value: json_val,
        logs: captured_logs,
        diffs,
        diagnostics: diag_report,
        error: None,
    })
}

mod catalog;
pub use catalog::search_api;

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}
