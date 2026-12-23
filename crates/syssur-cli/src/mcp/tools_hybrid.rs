use super::transport::splice_config_into_sysml;
use super::*;

mod editing;
mod export;
mod quality;
mod read;
mod risk;
mod simulation;
mod variability;

fn hybrid_ok(payload: Value) -> ToolResult {
    Ok(payload)
}

fn hybrid_err(message: impl Into<String>) -> ToolResult {
    Err(ToolError::new(message))
}

pub(crate) async fn call_hybrid_tool(
    state: &McpServerState,
    name: &str,
    args: Value,
) -> ToolResult {
    let mut session = state.session.lock().await;
    match name {
        "list_packages"
        | "get_sysml_source"
        | "query_traceability"
        | "get_diagnostics"
        | "impact_analysis"
        | "verify_asil_decompositions" => read::call(state, &mut session, name, args).await,
        "generate_fmea"
        | "generate_fta"
        | "generate_tara"
        | "generate_attack_paths"
        | "check_iso21434" => risk::call(state, &mut session, name, args).await,
        "list_variations" | "solve_configuration" | "materialize_variant" => {
            variability::call(state, &mut session, name, args).await
        }
        "list_suspect_links"
        | "baseline_suspect_links"
        | "acknowledge_suspect_link"
        | "check_requirements"
        | "assign_requirement_ids"
        | "formalize_requirement" => quality::call(state, &mut session, name, args).await,
        "export_arxml" | "generate_document" => export::call(state, &mut session, name, args).await,
        "sim_execute_behavior"
        | "sim_run_fmu"
        | "sim_run_trade_study"
        | "sim_run_monte_carlo"
        | "sim_eval_solver" => simulation::call(state, &mut session, name, args).await,
        "apply_command" | "propose_sysml_edit" => {
            editing::call(state, &mut session, name, args).await
        }
        _ => hybrid_err(format!("Unknown tool '{name}'")),
    }
}

pub(crate) async fn commit_or_preview_single_file(
    session: &mut WorkspaceSession,
    policy: &dyn AccessPolicy,
    file: String,
    before: String,
    after: String,
    dry_run: bool,
) -> ToolResult {
    let diff = unified_diff(&file, &before, &after);
    let mut staged = session.files.clone();
    staged.insert(file.clone(), after);
    let next_graph = session.parse_files(&staged);
    let diag_report = lint_report(&staged, &next_graph, policy, false);

    let before_errs = session
        .graph
        .diagnostics
        .iter()
        .filter(|d| matches!(d.severity, DiagnosticSeverity::Error) && d.span.file == file)
        .count();
    let after_errs = next_graph
        .diagnostics
        .iter()
        .filter(|d| matches!(d.severity, DiagnosticSeverity::Error) && d.span.file == file)
        .count();

    if dry_run {
        return hybrid_ok(json!({
            "committed": false,
            "dry_run": true,
            "diffs": [FileDiffEntry { file, unified_diff: diff }],
            "diagnostics": diag_report,
        }));
    }
    if after_errs > before_errs {
        let rollback = match serde_json::to_string_pretty(&json!({
            "committed": false,
            "rolled_back": true,
            "error": "Edit introduced SysML syntax/semantic errors and was rolled back",
            "diffs": [FileDiffEntry { file, unified_diff: diff }],
            "diagnostics": diag_report,
        })) {
            Ok(output) => output,
            Err(e) => return hybrid_err(format!("Serialize rollback result failed: {e}")),
        };
        return hybrid_err(rollback);
    }
    if let Err(e) = session
        .commit_files(staged, std::slice::from_ref(&file))
        .await
    {
        return hybrid_err(e.to_string());
    }
    hybrid_ok(json!({
        "committed": true,
        "dry_run": false,
        "diffs": [FileDiffEntry { file, unified_diff: diff }],
        "diagnostics": diag_report,
    }))
}

pub(crate) async fn commit_or_preview_multi_files(
    session: &mut WorkspaceSession,
    policy: &dyn AccessPolicy,
    updates: BTreeMap<String, String>,
    dry_run: bool,
) -> ToolResult {
    if updates.is_empty() {
        return hybrid_ok(json!({
            "committed": false,
            "dry_run": dry_run,
            "diffs": [],
            "message": "No file edits needed",
        }));
    }
    for file in updates.keys() {
        if let Err(e) = check_file_write_policy(policy, &session.graph, file) {
            return hybrid_err(e);
        }
    }
    let mut diffs = Vec::with_capacity(updates.len());
    let mut staged = session.files.clone();
    for (file, after) in &updates {
        let before = session.files.get(file).cloned().unwrap_or_default();
        diffs.push(FileDiffEntry {
            file: file.clone(),
            unified_diff: unified_diff(file, &before, after),
        });
        staged.insert(file.clone(), after.clone());
    }
    let next_graph = session.parse_files(&staged);
    let diag_report = lint_report(&staged, &next_graph, policy, false);
    if dry_run {
        return hybrid_ok(json!({
            "committed": false,
            "dry_run": true,
            "diffs": diffs,
            "diagnostics": diag_report,
        }));
    }
    let changed: Vec<String> = updates.keys().cloned().collect();
    if let Err(e) = session.commit_files(staged, &changed).await {
        return hybrid_err(e.to_string());
    }
    hybrid_ok(json!({
        "committed": true,
        "dry_run": false,
        "diffs": diffs,
        "diagnostics": diag_report,
    }))
}
