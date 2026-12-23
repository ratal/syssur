use super::*;

pub(super) async fn call(
    state: &McpServerState,
    session: &mut WorkspaceSession,
    name: &str,
    args: Value,
) -> ToolResult {
    match name {
        "list_suspect_links" => {
            let fmt = args.get("format").and_then(Value::as_str).unwrap_or("json");
            let rep = syssur_analysis::suspect::analyze_suspect_links(&session.graph);
            match fmt {
                "csv" => hybrid_ok(json!({
                    "format": "csv",
                    "content": syssur_analysis::suspect::format_suspect_csv(&rep),
                })),
                "markdown" => hybrid_ok(json!({
                    "format": "markdown",
                    "content": syssur_analysis::suspect::format_suspect_markdown(&rep),
                })),
                _ => hybrid_ok(serde_json::to_value(rep).unwrap_or(Value::Null)),
            }
        }
        "baseline_suspect_links" => {
            let actor = args
                .get("actor")
                .and_then(Value::as_str)
                .unwrap_or("syssur-mcp");
            let dry_run = args
                .get("dry_run")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let ts = syssur_analysis::suspect::utc_timestamp_now();
            let updates = syssur_analysis::suspect::plan_baseline_edits(
                &session.files,
                &session.graph,
                actor,
                &ts,
            );
            commit_or_preview_multi_files(session, &*state.policy, updates, dry_run).await
        }
        "acknowledge_suspect_link" => {
            let all = args.get("all").and_then(Value::as_bool).unwrap_or(false);
            let mut link_ids: Vec<String> = args
                .get("link_ids")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            if all {
                let rep = syssur_analysis::suspect::analyze_suspect_links(&session.graph);
                link_ids = rep
                    .links
                    .iter()
                    .filter(|l| l.status.is_suspect())
                    .map(|l| l.id.clone())
                    .collect();
            }
            if link_ids.is_empty() {
                return hybrid_ok(json!({
                    "committed": false,
                    "message": "No matching suspect links to acknowledge",
                    "diffs": [],
                }));
            }
            let reviewer = args
                .get("reviewer")
                .and_then(Value::as_str)
                .unwrap_or("syssur-mcp");
            let rationale = args
                .get("rationale")
                .and_then(Value::as_str)
                .unwrap_or("Reviewed and verified downstream consistency");
            let dry_run = args
                .get("dry_run")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let ts = syssur_analysis::suspect::utc_timestamp_now();
            let updates = syssur_analysis::suspect::plan_acknowledge_edits(
                &session.files,
                &session.graph,
                &link_ids,
                reviewer,
                &ts,
                rationale,
            );
            commit_or_preview_multi_files(session, &*state.policy, updates, dry_run).await
        }
        "check_requirements" => {
            let fmt = args.get("format").and_then(Value::as_str).unwrap_or("json");
            let rep = syssur_analysis::req_engineering::analyze_requirements(&session.graph);
            match fmt {
                "csv" => hybrid_ok(json!({
                    "format": "csv",
                    "content": syssur_analysis::req_engineering::format_req_analysis_csv(&rep),
                })),
                "markdown" => hybrid_ok(json!({
                    "format": "markdown",
                    "content": syssur_analysis::req_engineering::format_req_analysis_markdown(&rep),
                })),
                _ => hybrid_ok(serde_json::to_value(rep).unwrap_or(Value::Null)),
            }
        }
        "assign_requirement_ids" => {
            let fix_dups = args
                .get("fix_duplicates")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let dry_run = args
                .get("dry_run")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let mut updates = syssur_analysis::req_engineering::plan_assign_missing_ids(
                &session.files,
                &session.graph,
            );
            if fix_dups {
                let mut staged = session.files.clone();
                for (f, c) in &updates {
                    staged.insert(f.clone(), c.clone());
                }
                let next_graph = session.parse_files(&staged);
                let dup_updates =
                    syssur_analysis::req_engineering::plan_fix_duplicate_ids(&staged, &next_graph);
                for (f, c) in dup_updates {
                    updates.insert(f, c);
                }
            }
            commit_or_preview_multi_files(session, &*state.policy, updates, dry_run).await
        }
        "formalize_requirement" => {
            let Some(req_query) = args.get("requirement").and_then(Value::as_str) else {
                return hybrid_err("Missing required 'requirement'");
            };
            let apply = args.get("apply").and_then(Value::as_bool).unwrap_or(false);
            let dry_run = args
                .get("dry_run")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let rep = syssur_analysis::req_engineering::analyze_requirements(&session.graph);
            let Some(item) = rep.items.iter().find(|it| {
                it.name.eq_ignore_ascii_case(req_query)
                    || it
                        .short_id
                        .as_deref()
                        .is_some_and(|s| s.eq_ignore_ascii_case(req_query))
                    || it.id.as_str().eq_ignore_ascii_case(req_query)
            }) else {
                return hybrid_err(format!("Requirement '{req_query}' not found"));
            };
            if apply {
                let Some(sug) = item.suggestions.first() else {
                    return hybrid_err(format!(
                        "No quantitative constraint suggestion found for '{}'",
                        item.name
                    ));
                };
                let updates = syssur_analysis::req_engineering::plan_insert_formalized_constraint(
                    &session.files,
                    &session.graph,
                    &item.id,
                    sug,
                );
                return commit_or_preview_multi_files(session, &*state.policy, updates, dry_run)
                    .await;
            }
            hybrid_ok(json!({
                "requirement": item.name,
                "short_id": item.short_id,
                "quality_score": item.quality_score,
                "matched_glossary_terms": item.matched_glossary_terms,
                "suggestions": item.suggestions,
            }))
        }
        _ => hybrid_err(format!("Unknown tool '{name}'")),
    }
}
