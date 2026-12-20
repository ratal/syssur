use super::transport::splice_config_into_sysml;
use super::*;

pub(crate) async fn call_hybrid_tool(state: &McpServerState, name: &str, args: Value) -> Value {
    let mut session = state.session.lock().await;
    match name {
        "list_packages" => {
            let mut pkgs = Vec::new();
            for p in session.graph.packages.values() {
                let vis = state.policy.package_visibility(p.id.as_str());
                if vis == PackageVisibility::Deny {
                    continue;
                }
                pkgs.push(json!({
                    "id": p.id.as_str(),
                    "name": p.name,
                    "is_library": p.is_library,
                    "file": p.span.file,
                    "visibility": match vis {
                        PackageVisibility::WhiteBox => "white-box",
                        PackageVisibility::BlackBox => "black-box",
                        PackageVisibility::Deny => "deny",
                    }
                }));
            }
            tool_ok(json!({ "packages": pkgs }))
        }
        "get_sysml_source" => {
            let Some(file) = args.get("file").and_then(Value::as_str) else {
                return tool_err("Missing required 'file'");
            };
            if !session.files.contains_key(file) {
                return tool_err(format!("File '{file}' not found"));
            }
            match file_read_visibility(&*state.policy, &session.graph, file) {
                Ok(PackageVisibility::WhiteBox) => tool_ok(
                    json!({ "file": file, "visibility": "white-box", "content": session.files[file] }),
                ),
                Ok(PackageVisibility::BlackBox) => {
                    let mut text = String::new();
                    for pkg_id in packages_in_file(&session.graph, file) {
                        if state.policy.can_read_package(&pkg_id) {
                            text.push_str(&black_box_package_summary(&session.graph, &pkg_id));
                            text.push('\n');
                        }
                    }
                    tool_ok(json!({ "file": file, "visibility": "black-box", "content": text }))
                }
                Ok(PackageVisibility::Deny) => {
                    tool_err(format!("Permission denied reading '{file}'"))
                }
                Err(e) => tool_err(e),
            }
        }
        "query_traceability" => {
            let kind = args.get("kind").and_then(Value::as_str);
            let rep = traceability_report(&session.graph, &*state.policy, kind, None, None);
            tool_ok(serde_json::to_value(rep).unwrap_or(Value::Null))
        }
        "get_diagnostics" => {
            let deny_warnings = args
                .get("deny_warnings")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let rep = lint_report(
                &session.files,
                &session.graph,
                &*state.policy,
                deny_warnings,
            );
            tool_ok(serde_json::to_value(rep).unwrap_or(Value::Null))
        }
        "impact_analysis" => {
            let Some(target) = args.get("target").and_then(Value::as_str) else {
                return tool_err("Missing required 'target'");
            };
            let depth = args.get("max_depth").and_then(Value::as_u64).unwrap_or(4) as usize;
            match impact_analysis(&session.graph, &*state.policy, target, depth) {
                Ok(rep) => tool_ok(serde_json::to_value(rep).unwrap_or(Value::Null)),
                Err(e) => tool_err(e),
            }
        }
        "verify_asil_decompositions" => {
            let use_z3 = args.get("use_z3").and_then(Value::as_bool).unwrap_or(true);
            let rep = syssur_analysis::eval::verify_workspace_with_solver(
                &session.files,
                &session.external_libraries,
                use_z3,
            );
            let passed = rep
                .asil_decompositions
                .iter()
                .filter(|d| d.overall_valid)
                .count();
            let total = rep.asil_decompositions.len();
            let failed = total.saturating_sub(passed);
            tool_ok(json!({
                "engine": rep.engine,
                "z3_available": rep.z3_available,
                "z3_version": rep.z3_version,
                "total": total,
                "passed": passed,
                "failed": failed,
                "decompositions": rep.asil_decompositions,
            }))
        }
        "generate_fmea" => {
            let fmt = args.get("format").and_then(Value::as_str).unwrap_or("json");
            let rep = syssur_analysis::safety_analysis::generate_fmea(&session.graph);
            match fmt {
                "csv" => tool_ok(json!({
                    "format": "csv",
                    "rows": rep.rows.len(),
                    "content": syssur_analysis::safety_analysis::format_fmea_csv(&rep),
                })),
                "markdown" => tool_ok(json!({
                    "format": "markdown",
                    "rows": rep.rows.len(),
                    "content": syssur_analysis::safety_analysis::format_fmea_markdown(&rep),
                })),
                _ => tool_ok(serde_json::to_value(rep).unwrap_or(Value::Null)),
            }
        }
        "generate_fta" => {
            let fmt = args.get("format").and_then(Value::as_str).unwrap_or("json");
            let mission_hours = args
                .get("mission_hours")
                .and_then(Value::as_f64)
                .unwrap_or(syssur_analysis::safety_analysis::DEFAULT_MISSION_HOURS);
            let top_filter = args.get("top_event").and_then(Value::as_str);
            let mut rep =
                syssur_analysis::safety_analysis::generate_fta(&session.graph, mission_hours);
            if let Some(q) = top_filter {
                let ql = q.to_ascii_lowercase();
                rep.trees.retain(|t| {
                    t.top_event_name.to_ascii_lowercase().contains(&ql)
                        || t.top_event_id.as_str().to_ascii_lowercase().contains(&ql)
                });
            }
            match fmt {
                "mermaid" => {
                    let rendered: Vec<Value> = rep
                        .trees
                        .iter()
                        .map(|t| {
                            json!({
                                "top_event": t.top_event_name,
                                "mermaid": syssur_analysis::safety_analysis::format_fta_mermaid(t),
                            })
                        })
                        .collect();
                    tool_ok(json!({ "format": "mermaid", "trees": rendered }))
                }
                "svg" => {
                    let rendered: Vec<Value> = rep
                        .trees
                        .iter()
                        .map(|t| {
                            json!({
                                "top_event": t.top_event_name,
                                "svg": syssur_analysis::safety_analysis::format_fta_svg(t),
                            })
                        })
                        .collect();
                    tool_ok(json!({ "format": "svg", "trees": rendered }))
                }
                "openpsa" => {
                    let rendered: Vec<Value> = rep
                        .trees
                        .iter()
                        .map(|t| {
                            json!({
                                "top_event": t.top_event_name,
                                "xml": syssur_analysis::safety_analysis::format_fta_open_psa_xml(t),
                            })
                        })
                        .collect();
                    tool_ok(json!({ "format": "openpsa", "trees": rendered }))
                }
                _ => tool_ok(serde_json::to_value(rep).unwrap_or(Value::Null)),
            }
        }
        "generate_tara" => {
            let fmt = args.get("format").and_then(Value::as_str).unwrap_or("json");
            let rep = syssur_analysis::cyber::generate_tara(&session.graph);
            match fmt {
                "csv" => tool_ok(json!({
                    "format": "csv",
                    "threats": rep.threats.len(),
                    "content": syssur_analysis::cyber::format_tara_csv(&rep),
                })),
                "markdown" => tool_ok(json!({
                    "format": "markdown",
                    "threats": rep.threats.len(),
                    "content": syssur_analysis::cyber::format_tara_markdown(&rep),
                })),
                _ => tool_ok(serde_json::to_value(rep).unwrap_or(Value::Null)),
            }
        }
        "generate_attack_paths" => {
            let fmt = args.get("format").and_then(Value::as_str).unwrap_or("json");
            let target = args.get("target").and_then(Value::as_str);
            let mut rep = syssur_analysis::cyber::generate_attack_paths(&session.graph);
            if let Some(q) = target {
                let ql = q.to_ascii_lowercase();
                rep.trees.retain(|t| {
                    t.target_asset.to_ascii_lowercase().contains(&ql)
                        || t.title.to_ascii_lowercase().contains(&ql)
                });
                rep.multi_hop_paths.retain(|p| {
                    p.target_asset.to_ascii_lowercase().contains(&ql)
                        || p.entry_asset.to_ascii_lowercase().contains(&ql)
                });
            }
            match fmt {
                "mermaid" => {
                    let rendered: Vec<Value> = rep
                        .trees
                        .iter()
                        .map(|t| {
                            json!({
                                "title": t.title,
                                "mermaid": syssur_analysis::cyber::format_attack_tree_mermaid(t),
                            })
                        })
                        .collect();
                    tool_ok(json!({ "format": "mermaid", "trees": rendered }))
                }
                "svg" => {
                    let rendered: Vec<Value> = rep
                        .trees
                        .iter()
                        .map(|t| {
                            json!({
                                "title": t.title,
                                "svg": syssur_analysis::cyber::format_attack_tree_svg(t),
                            })
                        })
                        .collect();
                    tool_ok(json!({ "format": "svg", "trees": rendered }))
                }
                _ => tool_ok(serde_json::to_value(rep).unwrap_or(Value::Null)),
            }
        }
        "check_iso21434" => {
            let fmt = args.get("format").and_then(Value::as_str).unwrap_or("json");
            let rep = syssur_analysis::cyber::generate_compliance_report(&session.graph);
            match fmt {
                "markdown" => tool_ok(json!({
                    "format": "markdown",
                    "compliance_pct": rep.compliance_pct,
                    "content": syssur_analysis::cyber::format_compliance_markdown(&rep),
                })),
                _ => tool_ok(serde_json::to_value(rep).unwrap_or(Value::Null)),
            }
        }
        "list_variations" => {
            let fmt = args.get("format").and_then(Value::as_str).unwrap_or("json");
            let model = syssur_analysis::variability::extract_variability_model(&session.graph);
            let empty = BTreeMap::new();
            let eval = syssur_analysis::variability::evaluate_configuration(&model, &empty);
            match fmt {
                "csv" => tool_ok(json!({
                    "format": "csv",
                    "content": syssur_analysis::variability::format_variability_csv(&model, &eval, &empty),
                })),
                "markdown" => tool_ok(json!({
                    "format": "markdown",
                    "content": syssur_analysis::variability::format_variability_markdown(&model, &eval, &empty),
                })),
                _ => tool_ok(serde_json::to_value(model).unwrap_or(Value::Null)),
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
            tool_ok(json!({
                "selections": selections,
                "evaluation": eval,
                "z3_verification": z3,
            }))
        }
        "materialize_variant" => {
            let Some(config_name) = args.get("name").and_then(Value::as_str) else {
                return tool_err("Missing required 'name'");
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
                return tool_err(format!(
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
                    return tool_err(format!("File '{file}' not found"));
                }
                if let Err(e) = check_file_write_policy(&*state.policy, &session.graph, file) {
                    return tool_err(e);
                }
                let dry_run = args
                    .get("dry_run")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let before = session.files[file].clone();
                let after = splice_config_into_sysml(&before, &snippet);
                return commit_or_preview_single_file(
                    &mut session,
                    &*state.policy,
                    file.to_string(),
                    before,
                    after,
                    dry_run,
                )
                .await;
            }
            tool_ok(json!({
                "name": config_name,
                "sysml": snippet,
            }))
        }
        "list_suspect_links" => {
            let fmt = args.get("format").and_then(Value::as_str).unwrap_or("json");
            let rep = syssur_analysis::suspect::analyze_suspect_links(&session.graph);
            match fmt {
                "csv" => tool_ok(json!({
                    "format": "csv",
                    "content": syssur_analysis::suspect::format_suspect_csv(&rep),
                })),
                "markdown" => tool_ok(json!({
                    "format": "markdown",
                    "content": syssur_analysis::suspect::format_suspect_markdown(&rep),
                })),
                _ => tool_ok(serde_json::to_value(rep).unwrap_or(Value::Null)),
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
            commit_or_preview_multi_files(&mut session, &*state.policy, updates, dry_run).await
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
                return tool_ok(json!({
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
            commit_or_preview_multi_files(&mut session, &*state.policy, updates, dry_run).await
        }
        "check_requirements" => {
            let fmt = args.get("format").and_then(Value::as_str).unwrap_or("json");
            let rep = syssur_analysis::req_engineering::analyze_requirements(&session.graph);
            match fmt {
                "csv" => tool_ok(json!({
                    "format": "csv",
                    "content": syssur_analysis::req_engineering::format_req_analysis_csv(&rep),
                })),
                "markdown" => tool_ok(json!({
                    "format": "markdown",
                    "content": syssur_analysis::req_engineering::format_req_analysis_markdown(&rep),
                })),
                _ => tool_ok(serde_json::to_value(rep).unwrap_or(Value::Null)),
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
            commit_or_preview_multi_files(&mut session, &*state.policy, updates, dry_run).await
        }
        "formalize_requirement" => {
            let Some(req_query) = args.get("requirement").and_then(Value::as_str) else {
                return tool_err("Missing required 'requirement'");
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
                return tool_err(format!("Requirement '{req_query}' not found"));
            };
            if apply {
                let Some(sug) = item.suggestions.first() else {
                    return tool_err(format!(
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
                return commit_or_preview_multi_files(
                    &mut session,
                    &*state.policy,
                    updates,
                    dry_run,
                )
                .await;
            }
            tool_ok(json!({
                "requirement": item.name,
                "short_id": item.short_id,
                "quality_score": item.quality_score,
                "matched_glossary_terms": item.matched_glossary_terms,
                "suggestions": item.suggestions,
            }))
        }
        "export_arxml" => {
            let platform = args
                .get("platform")
                .and_then(Value::as_str)
                .and_then(syssur_autosar::ArxmlPlatform::parse_str)
                .unwrap_or(syssur_autosar::ArxmlPlatform::Classic);
            let version = args
                .get("version")
                .and_then(Value::as_str)
                .and_then(syssur_autosar::ArxmlVersion::parse_str)
                .unwrap_or(syssur_autosar::ArxmlVersion::R23_11);
            let split_by_ecu = args
                .get("split_by_ecu")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let name = args
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("syssur_autosar")
                .to_string();
            let filtered = crate::analysis::policy_filtered_graph(
                &session.files,
                &session.external_libraries,
                &session.graph,
                &*state.policy,
            );
            let opts = syssur_autosar::ArxmlExportOptions {
                platform,
                version,
                split_by_ecu,
                root_package_name: name,
            };
            match syssur_autosar::export_arxml(filtered.as_ref(), &opts) {
                Ok(res) => tool_ok(json!(res)),
                Err(e) => tool_err(e),
            }
        }
        "generate_document" => {
            let format = args
                .get("format")
                .and_then(Value::as_str)
                .and_then(syssur_docgen::DocOutputFormat::from_str_loose)
                .unwrap_or(syssur_docgen::DocOutputFormat::Docx);
            let preset = args
                .get("preset")
                .and_then(Value::as_str)
                .and_then(syssur_docgen::DocPreset::from_id)
                .unwrap_or(syssur_docgen::DocPreset::Sdd);
            let locale = args
                .get("locale")
                .and_then(Value::as_str)
                .map(syssur_docgen::DocLocale::from_code)
                .unwrap_or(syssur_docgen::DocLocale::EnUs);

            let mut spec = if let Some(raw_spec) = args.get("spec_json").and_then(Value::as_str) {
                match syssur_docgen::DocumentSpec::from_json(raw_spec) {
                    Ok(s) => s,
                    Err(e) => return tool_err(e),
                }
            } else {
                syssur_docgen::DocumentSpec::from_preset(preset, "SysML v2 Model", locale)
            };

            if let Some(t) = args.get("title").and_then(Value::as_str) {
                spec.title = t.to_string();
            }
            if let Some(id) = args.get("doc_id").and_then(Value::as_str) {
                spec.doc_id = id.to_string();
            }
            if let Some(v) = args.get("version").and_then(Value::as_str) {
                spec.version = v.to_string();
            }
            if let Some(a) = args.get("author").and_then(Value::as_str) {
                spec.author = a.to_string();
            }
            if let Some(arr) = args.get("packages").and_then(Value::as_array) {
                spec.scope.packages = arr
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect();
            }

            let resolve_p = |raw: &str| -> PathBuf {
                let p = PathBuf::from(raw);
                if p.is_absolute() {
                    p
                } else if let Some(root) = workspace_root_from_source(&session.source) {
                    root.join(p)
                } else {
                    p
                }
            };
            let docx_template = match args.get("template_path").and_then(Value::as_str) {
                Some(tp) => match std::fs::read(resolve_p(tp)) {
                    Ok(b) => Some(b),
                    Err(e) => return tool_err(format!("Failed to read template_path: {e}")),
                },
                None => None,
            };
            let logo_png = match args.get("logo_path").and_then(Value::as_str) {
                Some(lp) => match std::fs::read(resolve_p(lp)) {
                    Ok(b) => Some(b),
                    Err(e) => return tool_err(format!("Failed to read logo_path: {e}")),
                },
                None => None,
            };

            let filtered = crate::analysis::policy_filtered_graph(
                &session.files,
                &session.external_libraries,
                &session.graph,
                &*state.policy,
            );
            let assets = syssur_docgen::GenerateAssets {
                logo_png,
                docx_template,
                cjk_font_bytes: None,
            };
            let generated =
                match syssur_docgen::generate_document(filtered.as_ref(), &spec, format, &assets) {
                    Ok(g) => g,
                    Err(e) => return tool_err(e.to_string()),
                };

            if let Some(op) = args.get("out_path").and_then(Value::as_str) {
                let dest = resolve_p(op);
                if let Some(parent) = dest.parent().filter(|d| !d.as_os_str().is_empty()) {
                    let _ = std::fs::create_dir_all(parent);
                }
                if let Err(e) = std::fs::write(&dest, &generated.bytes) {
                    return tool_err(format!("Failed to write {}: {e}", dest.display()));
                }
                tool_ok(json!({
                    "written_to": dest.display().to_string(),
                    "format": generated.format.extension(),
                    "bytes": generated.bytes.len(),
                    "outline": generated.outline,
                }))
            } else if matches!(
                format,
                syssur_docgen::DocOutputFormat::Html | syssur_docgen::DocOutputFormat::Markdown
            ) {
                tool_ok(json!({
                    "format": generated.format.extension(),
                    "bytes": generated.bytes.len(),
                    "content": String::from_utf8_lossy(&generated.bytes),
                    "outline": generated.outline,
                }))
            } else {
                tool_ok(json!({
                    "format": generated.format.extension(),
                    "mime_type": generated.format.mime_type(),
                    "bytes": generated.bytes.len(),
                    "base64": base64::engine::general_purpose::STANDARD.encode(&generated.bytes),
                    "outline": generated.outline,
                }))
            }
        }
        "sim_execute_behavior" => {
            let filtered = crate::analysis::policy_filtered_graph(
                &session.files,
                &session.external_libraries,
                &session.graph,
                &*state.policy,
            );
            let target_q = args.get("target").and_then(Value::as_str);
            let steps = args.get("steps").and_then(Value::as_u64).unwrap_or(10) as usize;
            let dt = args.get("dt").and_then(Value::as_f64).unwrap_or(0.5);
            let fmt = args.get("format").and_then(Value::as_str).unwrap_or("json");
            let targets = syssur_sim::behavior::list_executable_behaviors(filtered.as_ref());
            let chosen = if let Some(q) = target_q {
                targets.into_iter().find(|t| {
                    t.element_id().short_name().eq_ignore_ascii_case(q)
                        || t.element_id().as_str().eq_ignore_ascii_case(q)
                })
            } else {
                targets.into_iter().next()
            };
            let Some(chosen) = chosen else {
                return tool_ok(json!({
                    "executed": false,
                    "message": "No executable Action, State, or Sequence behavior found in workspace"
                }));
            };
            let mut eng = syssur_sim::behavior::SysmlBehaviorEngine::new(filtered.as_ref(), chosen);
            if let Some(arr) = args.get("triggers").and_then(Value::as_array) {
                for s in arr.iter().filter_map(Value::as_str) {
                    eng.inject_signal(s);
                }
            }
            eng.run_until_breakpoint(filtered.as_ref(), steps, dt);
            match fmt {
                "sysml" => {
                    tool_ok(json!({ "format": "sysml", "content": eng.export_sysml_snapshots() }))
                }
                "csv" => tool_ok(json!({ "format": "csv", "content": eng.export_csv() })),
                _ => tool_ok(json!({
                    "target": eng.target.display_label(),
                    "steps": eng.step,
                    "sim_time_s": eng.sim_time_s,
                    "active_nodes": eng.active_nodes.iter().map(|i| i.as_str()).collect::<Vec<_>>(),
                    "occurrences": eng.occurrences,
                })),
            }
        }
        "sim_run_fmu" => {
            let filtered = crate::analysis::policy_filtered_graph(
                &session.files,
                &session.external_libraries,
                &session.graph,
                &*state.policy,
            );
            if let Some(b64) = args.get("fmu_base64").and_then(Value::as_str) {
                use base64::Engine as _;
                let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64.trim()) else {
                    return tool_err("Invalid base64 in 'fmu_base64'");
                };
                let cfg = syssur_sim::fmi::FmuRunConfig {
                    mode: args
                        .get("mode")
                        .and_then(Value::as_str)
                        .and_then(syssur_sim::fmi::archive::FmiMode::parse_str)
                        .unwrap_or(syssur_sim::fmi::archive::FmiMode::ModelExchange),
                    ode_method: args
                        .get("ode")
                        .and_then(Value::as_str)
                        .and_then(syssur_sim::fmi::ode::OdeMethod::parse_str)
                        .unwrap_or(syssur_sim::fmi::ode::OdeMethod::Rk4),
                    duration_s: args.get("duration").and_then(Value::as_f64).unwrap_or(5.0),
                    step_size_s: args.get("dt").and_then(Value::as_f64).unwrap_or(0.25),
                    parameters: BTreeMap::new(),
                };
                match syssur_sim::fmi::run_fmu_bytes(&bytes, &cfg) {
                    Ok(res) => tool_ok(json!(res)),
                    Err(e) => tool_err(e),
                }
            } else {
                let script = args
                    .get("script")
                    .and_then(Value::as_str)
                    .unwrap_or(syssur_sim::rhai_sil::DEFAULT_EV_SIL_RHAI_SCRIPT);
                let res = syssur_sim::rhai_sil::run_rhai_sil_script(filtered.as_ref(), script);
                if res.success {
                    tool_ok(json!(res))
                } else {
                    tool_err(res.error.unwrap_or_else(|| "Rhai SIL failed".to_string()))
                }
            }
        }
        "sim_run_trade_study" => {
            let filtered = crate::analysis::policy_filtered_graph(
                &session.files,
                &session.external_libraries,
                &session.graph,
                &*state.policy,
            );
            let study = args.get("study").and_then(Value::as_str);
            let fmt = args.get("format").and_then(Value::as_str).unwrap_or("json");
            let rep =
                syssur_sim::study::run_trade_study(filtered.as_ref(), study, &[], &BTreeMap::new());
            match fmt {
                "markdown" => {
                    tool_ok(json!({ "format": "markdown", "content": rep.to_markdown() }))
                }
                "csv" => tool_ok(json!({ "format": "csv", "content": rep.to_csv() })),
                _ => tool_ok(json!(rep)),
            }
        }
        "sim_run_monte_carlo" => {
            let filtered = crate::analysis::policy_filtered_graph(
                &session.files,
                &session.external_libraries,
                &session.graph,
                &*state.policy,
            );
            let mut cfg = syssur_sim::study::default_monte_carlo_from_graph(filtered.as_ref());
            cfg.samples = args.get("samples").and_then(Value::as_u64).unwrap_or(200) as usize;
            cfg.seed = args.get("seed").and_then(Value::as_u64).unwrap_or(42);
            cfg.latin_hypercube = args.get("lhs").and_then(Value::as_bool).unwrap_or(true);
            let fmt = args.get("format").and_then(Value::as_str).unwrap_or("json");
            match syssur_sim::study::run_monte_carlo(&cfg) {
                Ok(rep) => match fmt {
                    "markdown" => {
                        tool_ok(json!({ "format": "markdown", "content": rep.to_markdown() }))
                    }
                    "csv" => tool_ok(json!({ "format": "csv", "content": rep.to_csv() })),
                    _ => tool_ok(json!(rep)),
                },
                Err(e) => tool_err(e),
            }
        }
        "sim_eval_solver" => {
            if args
                .get("probe_only")
                .and_then(Value::as_bool)
                .unwrap_or(false)
                || args.get("backend").is_none()
            {
                return tool_ok(json!({
                    "solvers": syssur_sim::solvers::probe_solver_capabilities()
                }));
            }
            let Some(bk_str) = args.get("backend").and_then(Value::as_str) else {
                return tool_err("Missing 'backend'");
            };
            let Some(bk) = syssur_sim::solvers::SolverBackend::parse_str(bk_str) else {
                return tool_err(format!("Unknown backend '{bk_str}'"));
            };
            let req = syssur_sim::solvers::SolverRequest {
                backend: bk,
                script_or_expression: args
                    .get("script")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                inputs: BTreeMap::new(),
                endpoint_url: args
                    .get("endpoint_url")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                timeout_ms: 15_000,
            };
            tool_ok(json!(syssur_sim::solvers::evaluate_external_solver(&req)))
        }
        "apply_command" => {
            let Some(cmd_val) = args.get("command").cloned() else {
                return tool_err("Missing required 'command' object");
            };
            let dry_run = args
                .get("dry_run")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let cmd = match parse_command_from_json(cmd_val) {
                Ok(c) => c,
                Err(e) => return tool_err(e),
            };
            if let Err(e) = check_command_policy(&*state.policy, &session.graph, &cmd) {
                return tool_err(e);
            }
            let file = cmd.target_file().to_string();
            let Some(before) = session.files.get(&file).cloned() else {
                return tool_err(format!("File '{file}' not found"));
            };
            let edit = match plan_text_edit(&cmd, &before) {
                Ok(e) => e,
                Err(e) => return tool_err(e.to_string()),
            };
            let after = apply_text_edit(&before, &edit);
            commit_or_preview_single_file(
                &mut session,
                &*state.policy,
                file,
                before,
                after,
                dry_run,
            )
            .await
        }
        "propose_sysml_edit" => {
            let Some(file) = args.get("file").and_then(Value::as_str) else {
                return tool_err("Missing required 'file'");
            };
            let Some(content) = args.get("content").and_then(Value::as_str) else {
                return tool_err("Missing required 'content'");
            };
            let dry_run = args
                .get("dry_run")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if !session.files.contains_key(file) {
                return tool_err(format!("File '{file}' not found"));
            }
            if let Err(e) = check_file_write_policy(&*state.policy, &session.graph, file) {
                return tool_err(e);
            }
            let before = session.files[file].clone();
            commit_or_preview_single_file(
                &mut session,
                &*state.policy,
                file.to_string(),
                before,
                content.to_string(),
                dry_run,
            )
            .await
        }
        _ => tool_err(format!("Unknown tool '{name}'")),
    }
}

pub(crate) async fn commit_or_preview_single_file(
    session: &mut WorkspaceSession,
    policy: &dyn AccessPolicy,
    file: String,
    before: String,
    after: String,
    dry_run: bool,
) -> Value {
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
        return tool_ok(json!({
            "committed": false,
            "dry_run": true,
            "diffs": [FileDiffEntry { file, unified_diff: diff }],
            "diagnostics": diag_report,
        }));
    }
    if after_errs > before_errs {
        return tool_err(
            serde_json::to_string_pretty(&json!({
                "committed": false,
                "rolled_back": true,
                "error": "Edit introduced SysML syntax/semantic errors and was rolled back",
                "diffs": [FileDiffEntry { file, unified_diff: diff }],
                "diagnostics": diag_report,
            }))
            .unwrap_or_default(),
        );
    }
    if let Err(e) = session
        .commit_files(staged, std::slice::from_ref(&file))
        .await
    {
        return tool_err(e);
    }
    tool_ok(json!({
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
) -> Value {
    if updates.is_empty() {
        return tool_ok(json!({
            "committed": false,
            "dry_run": dry_run,
            "diffs": [],
            "message": "No file edits needed",
        }));
    }
    for file in updates.keys() {
        if let Err(e) = check_file_write_policy(policy, &session.graph, file) {
            return tool_err(e);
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
        return tool_ok(json!({
            "committed": false,
            "dry_run": true,
            "diffs": diffs,
            "diagnostics": diag_report,
        }));
    }
    let changed: Vec<String> = updates.keys().cloned().collect();
    if let Err(e) = session.commit_files(staged, &changed).await {
        return tool_err(e);
    }
    tool_ok(json!({
        "committed": true,
        "dry_run": false,
        "diffs": diffs,
        "diagnostics": diag_report,
    }))
}
