use super::*;

pub(super) async fn call(
    state: &McpServerState,
    session: &mut WorkspaceSession,
    name: &str,
    args: Value,
) -> ToolResult {
    match name {
        "list_variations" => {
            let fmt = args.get("format").and_then(Value::as_str).unwrap_or("json");
            let model = syssur_analysis::variability::extract_variability_model(&session.graph);
            let empty = BTreeMap::new();
            let eval = syssur_analysis::variability::evaluate_configuration(&model, &empty);
            match fmt {
                "csv" => hybrid_ok(json!({
                    "format": "csv",
                    "content": syssur_analysis::variability::format_variability_csv(&model, &eval, &empty),
                })),
                "markdown" => hybrid_ok(json!({
                    "format": "markdown",
                    "content": syssur_analysis::variability::format_variability_markdown(&model, &eval, &empty),
                })),
                _ => hybrid_ok(serde_json::to_value(model).unwrap_or(Value::Null)),
            }
        }
        "solve_configuration" => {
            let model = syssur_analysis::variability::extract_variability_model(&session.graph);
            let mut selections = BTreeMap::new();
            if let Some(obj) = args.get("selections").and_then(Value::as_object) {
                for (k, v) in obj {
                    if let Some(s) = v.as_str() {
                        selections.insert(k.clone(), s.to_string());
                    }
                }
            }
            let autocomplete = args
                .get("autocomplete")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if autocomplete {
                if let Some(completed) =
                    syssur_analysis::variability::autocomplete_configuration(&model, &selections)
                {
                    selections = completed;
                }
            }
            let eval = syssur_analysis::variability::evaluate_configuration(&model, &selections);
            let z3 = if args
                .get("verify_z3")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                Some(syssur_analysis::variability::verify_configuration_with_z3(
                    &model,
                    &selections,
                ))
            } else {
                None
            };
            hybrid_ok(json!({
                "selections": selections,
                "evaluation": eval,
                "z3_verification": z3,
            }))
        }
        "materialize_variant" => {
            let Some(config_name) = args.get("name").and_then(Value::as_str) else {
                return hybrid_err("Missing required 'name'");
            };
            let base_def = args.get("base_def").and_then(Value::as_str).unwrap_or("");
            let mut selections = BTreeMap::new();
            if let Some(obj) = args.get("selections").and_then(Value::as_object) {
                for (k, v) in obj {
                    if let Some(s) = v.as_str() {
                        selections.insert(k.clone(), s.to_string());
                    }
                }
            }
            let model = syssur_analysis::variability::extract_variability_model(&session.graph);
            let eval = syssur_analysis::variability::evaluate_configuration(&model, &selections);
            if !eval.is_consistent {
                return hybrid_err(format!(
                    "Cannot materialize inconsistent configuration: {}",
                    eval.unsat_core.join("; ")
                ));
            }
            let snippet = syssur_analysis::variability::materialize_configuration_sysml(
                &model,
                config_name,
                base_def,
                &selections,
            );
            if let Some(file) = args.get("file").and_then(Value::as_str) {
                if !session.files.contains_key(file) {
                    return hybrid_err(format!("File '{file}' not found"));
                }
                if let Err(e) = check_file_write_policy(&*state.policy, &session.graph, file) {
                    return hybrid_err(e.to_string());
                }
                let dry_run = args
                    .get("dry_run")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let before = session.files[file].clone();
                let after = splice_config_into_sysml(&before, &snippet);
                return commit_or_preview_single_file(
                    session,
                    &*state.policy,
                    file.to_string(),
                    before,
                    after,
                    dry_run,
                )
                .await;
            }
            hybrid_ok(json!({
                "name": config_name,
                "sysml": snippet,
            }))
        }
        _ => hybrid_err(format!("Unknown tool '{name}'")),
    }
}
