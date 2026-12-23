use super::*;

pub(crate) fn parse_mcp_direction(raw: Option<&str>) -> SyncDirection {
    match raw
        .unwrap_or("bidirectional")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "pull" => SyncDirection::Pull,
        "push" => SyncDirection::Push,
        _ => SyncDirection::Bidirectional,
    }
}

pub(crate) fn parse_mcp_conflict(raw: Option<&str>) -> ConflictResolution {
    match raw.unwrap_or("skip").trim().to_ascii_lowercase().as_str() {
        "keep-local" | "keep_local" | "local" => ConflictResolution::KeepLocal,
        "take-remote" | "take_remote" | "remote" => ConflictResolution::TakeRemote,
        _ => ConflictResolution::Skip,
    }
}

pub(crate) fn collect_denied_packages(
    policy: &dyn AccessPolicy,
    graph: &syssur_model::DefinitionGraph,
) -> BTreeSet<String> {
    graph
        .packages
        .keys()
        .filter(|id| policy.package_visibility(id.as_str()) == PackageVisibility::Deny)
        .map(|id| id.as_str().to_string())
        .collect()
}

pub(crate) fn build_diffs_for_changed(
    before: &BTreeMap<String, String>,
    after: &BTreeMap<String, String>,
    changed: &[String],
) -> Vec<FileDiffEntry> {
    changed
        .iter()
        .map(|f| FileDiffEntry {
            file: f.clone(),
            unified_diff: unified_diff(
                f,
                before.get(f).map(String::as_str).unwrap_or(""),
                after.get(f).map(String::as_str).unwrap_or(""),
            ),
        })
        .collect()
}

pub(crate) async fn call_alm_mcp_tool(state: &McpServerState, name: &str, args: Value) -> Value {
    let mut session = state.session.lock().await;
    let denied_pkgs = collect_denied_packages(&*state.policy, &session.graph);

    match name {
        "alm_diff" => {
            let ws_root = workspace_root_from_source(&session.source);
            let graph = session.graph.clone();
            let connection = args
                .get("connection")
                .and_then(Value::as_str)
                .map(str::to_string);
            let tracker = args
                .get("tracker")
                .and_then(Value::as_str)
                .map(str::to_string);
            let direction = parse_mcp_direction(args.get("direction").and_then(Value::as_str));

            match tokio::task::spawn_blocking(move || {
                mcp_alm_diff_blocking(ws_root, graph, denied_pkgs, connection, tracker, direction)
            })
            .await
            {
                Ok(Ok(val)) => tool_ok(val),
                Ok(Err(err)) => tool_err(err),
                Err(err) => tool_err(format!("ALM diff task error: {err}")),
            }
        }
        "alm_sync" => {
            let ws_root = workspace_root_from_source(&session.source);
            let connection = args
                .get("connection")
                .and_then(Value::as_str)
                .map(str::to_string);
            let tracker = args
                .get("tracker")
                .and_then(Value::as_str)
                .map(str::to_string);
            let direction = parse_mcp_direction(args.get("direction").and_then(Value::as_str));
            let conflict_strategy =
                parse_mcp_conflict(args.get("conflict_strategy").and_then(Value::as_str));
            let dry_run = args.get("dry_run").and_then(Value::as_bool).unwrap_or(true);

            if !dry_run {
                if let Some(ref root) = ws_root {
                    let cfg = match AlmWorkspaceConfig::load_from_workspace(root) {
                        Ok(c) => c,
                        Err(e) => return tool_err(e.to_string()),
                    };
                    for prof in &cfg.connections {
                        if connection.as_deref().is_some_and(|c| c != prof.name) {
                            continue;
                        }
                        for mapping in &prof.trackers {
                            if tracker.as_deref().is_some_and(|tf| {
                                mapping.tracker_id != tf
                                    && !mapping.tracker_name.eq_ignore_ascii_case(tf)
                            }) {
                                continue;
                            }
                            if let Err(err) = state.policy.can_write(
                                Some(&mapping.target_package),
                                WriteScope::VerificationOnly,
                            ) {
                                return tool_err(err.to_string());
                            }
                        }
                    }
                }
            }

            let before_files = session.files.clone();
            let before_c = before_files.clone();
            match tokio::task::spawn_blocking(move || {
                mcp_alm_sync_blocking(crate::alm::McpAlmSyncRequest {
                    ws_root,
                    files: before_c,
                    denied_pkgs,
                    connection,
                    tracker,
                    direction,
                    conflict_strategy,
                    dry_run,
                })
            })
            .await
            {
                Ok(Ok((mut summary, next_files, changed))) => {
                    let diffs = build_diffs_for_changed(&before_files, &next_files, &changed);
                    let next_graph = session.parse_files(&next_files);
                    let diag_report = lint_report(&next_files, &next_graph, &*state.policy, false);
                    if !dry_run && !changed.is_empty() {
                        if let Err(err) = session.commit_files(next_files, &changed).await {
                            return tool_err(err.to_string());
                        }
                    }
                    if let Some(obj) = summary.as_object_mut() {
                        obj.insert("diffs".to_string(), json!(diffs));
                        obj.insert("diagnostics".to_string(), json!(diag_report));
                    }
                    tool_ok(summary)
                }
                Ok(Err(err)) => tool_err(err),
                Err(err) => tool_err(format!("ALM sync task error: {err}")),
            }
        }
        "reqif_import" => {
            let target_file = args
                .get("target_file")
                .and_then(Value::as_str)
                .unwrap_or("requirements.sysml");
            let target_package = args
                .get("target_package")
                .and_then(Value::as_str)
                .unwrap_or("Requirements");
            let item_kind = match args.get("item_kind").and_then(Value::as_str) {
                Some("constraint") => AlmItemKind::Constraint,
                _ => AlmItemKind::Requirement,
            };
            let dry_run = args
                .get("dry_run")
                .and_then(Value::as_bool)
                .unwrap_or(false);

            if !dry_run {
                if let Err(err) = state
                    .policy
                    .can_write(Some(target_package), WriteScope::VerificationOnly)
                {
                    return tool_err(err);
                }
            }

            let (filename, bytes): (String, Vec<u8>) =
                if let Some(xml) = args.get("content_xml").and_then(Value::as_str) {
                    ("inline.reqif".to_string(), xml.as_bytes().to_vec())
                } else if let Some(path_str) = args.get("path").and_then(Value::as_str) {
                    let p = PathBuf::from(path_str);
                    let resolved = if p.is_absolute() {
                        p
                    } else if let Some(root) = workspace_root_from_source(&session.source) {
                        root.join(p)
                    } else {
                        p
                    };
                    match std::fs::read(&resolved) {
                        Ok(b) => (resolved.display().to_string(), b),
                        Err(e) => {
                            return tool_err(format!("Failed to read {}: {e}", resolved.display()))
                        }
                    }
                } else {
                    return tool_err("reqif_import requires either 'path' or 'content_xml'");
                };

            let before_files = session.files.clone();
            let (imported_count, next_files, changed) = match mcp_reqif_import_staged(
                &before_files,
                &session.graph,
                &bytes,
                &filename,
                target_file,
                target_package,
                item_kind,
            ) {
                Ok(res) => res,
                Err(e) => return tool_err(e),
            };
            let diffs = build_diffs_for_changed(&before_files, &next_files, &changed);
            let next_graph = session.parse_files(&next_files);
            let diag_report = lint_report(&next_files, &next_graph, &*state.policy, false);
            if !dry_run && !changed.is_empty() {
                if let Err(e) = session.commit_files(next_files, &changed).await {
                    return tool_err(e.to_string());
                }
            }
            tool_ok(json!({
                "committed": !dry_run,
                "dry_run": dry_run,
                "imported": imported_count,
                "diffs": diffs,
                "diagnostics": diag_report,
            }))
        }
        "reqif_export" => {
            let out_path = args.get("out_path").and_then(Value::as_str);
            let fmt = args
                .get("format")
                .and_then(Value::as_str)
                .unwrap_or("reqif");
            let as_reqifz = fmt.eq_ignore_ascii_case("reqifz")
                || out_path.is_some_and(|p| p.to_ascii_lowercase().ends_with(".reqifz"));
            let title = args
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("Syssur SysML v2 Export");
            let package_filter = args.get("package_filter").and_then(Value::as_str);

            let records =
                collect_reqif_export_records(&session.graph, &denied_pkgs, package_filter);
            let bytes = match export_reqif_bytes(&records, title, as_reqifz) {
                Ok(b) => b,
                Err(e) => return tool_err(e.to_string()),
            };

            if let Some(p_str) = out_path {
                let p = PathBuf::from(p_str);
                let resolved = if p.is_absolute() {
                    p
                } else if let Some(root) = workspace_root_from_source(&session.source) {
                    root.join(p)
                } else {
                    p
                };
                if let Some(parent) = resolved.parent().filter(|d| !d.as_os_str().is_empty()) {
                    if let Err(e) = std::fs::create_dir_all(parent) {
                        return tool_err(format!("Failed to create dir {}: {e}", parent.display()));
                    }
                }
                if let Err(e) = std::fs::write(&resolved, &bytes) {
                    return tool_err(format!("Failed to write {}: {e}", resolved.display()));
                }
                tool_ok(json!({
                    "exported": records.len(),
                    "path": resolved.display().to_string(),
                    "bytes": bytes.len(),
                    "format": if as_reqifz { "reqifz" } else { "reqif" },
                }))
            } else if as_reqifz {
                let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
                tool_ok(json!({
                    "exported": records.len(),
                    "format": "reqifz",
                    "bytes": bytes.len(),
                    "content_base64": b64,
                }))
            } else {
                tool_ok(json!({
                    "exported": records.len(),
                    "format": "reqif",
                    "bytes": bytes.len(),
                    "content_xml": String::from_utf8_lossy(&bytes).into_owned(),
                }))
            }
        }
        _ => tool_err(format!("Unknown ALM tool: {name}")),
    }
}

pub(crate) async fn call_migrate_mcp_tool(state: &McpServerState, args: Value) -> Value {
    let mut session = state.session.lock().await;
    let mode = match args.get("mode").and_then(Value::as_str).unwrap_or("extend") {
        "new" | "new-workspace" => ImportMode::NewWorkspace,
        _ => ImportMode::ExtendWorkspace,
    };
    let collision = match args
        .get("collision")
        .and_then(Value::as_str)
        .unwrap_or("rename")
    {
        "merge" => CollisionStrategy::Merge,
        "skip" => CollisionStrategy::Skip,
        _ => CollisionStrategy::Rename,
    };
    let dialect = match args
        .get("dialect")
        .and_then(Value::as_str)
        .unwrap_or("auto")
    {
        "omg-xmi" => SourceDialect::OmgXmi,
        "papyrus" => SourceDialect::Papyrus,
        "cameo" => SourceDialect::Cameo,
        "ea" => SourceDialect::EnterpriseArchitect,
        _ => SourceDialect::Auto,
    };
    let single_file = args
        .get("single_file")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let trace_ids = args
        .get("trace_ids")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let include_diagrams = args
        .get("include_diagrams")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let include_layouts = args
        .get("include_layouts")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let dry_run = args.get("dry_run").and_then(Value::as_bool).unwrap_or(true);

    let default_name = args
        .get("filename")
        .and_then(Value::as_str)
        .unwrap_or("model.xmi");
    let mut resolved_input_path: Option<PathBuf> = None;
    let (filename, bytes): (String, Vec<u8>) = if let Some(xml) =
        args.get("content_xml").and_then(Value::as_str)
    {
        (default_name.to_string(), xml.as_bytes().to_vec())
    } else if let Some(b64) = args.get("content_base64").and_then(Value::as_str) {
        match base64::engine::general_purpose::STANDARD.decode(b64.trim()) {
            Ok(b) => (default_name.to_string(), b),
            Err(e) => return tool_err(format!("Invalid content_base64: {e}")),
        }
    } else if let Some(path_str) = args.get("path").and_then(Value::as_str) {
        let p = PathBuf::from(path_str);
        let resolved = if p.is_absolute() {
            p
        } else if let Some(root) = workspace_root_from_source(&session.source) {
            root.join(p)
        } else {
            p
        };
        let fname = resolved
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(default_name)
            .to_string();
        match std::fs::read(&resolved) {
            Ok(b) => {
                resolved_input_path = Some(resolved);
                (fname, b)
            }
            Err(e) => return tool_err(format!("Failed to read {}: {e}", resolved.display())),
        }
    } else {
        return tool_err("migrate_sysml_v1 requires 'path', 'content_xml', or 'content_base64'");
    };

    let notation_xml: Option<String> =
        if let Some(nx) = args.get("notation_xml").and_then(Value::as_str) {
            Some(nx.to_string())
        } else if let Some(np_str) = args.get("notation_path").and_then(Value::as_str) {
            let np = PathBuf::from(np_str);
            let resolved_np = if np.is_absolute() {
                np
            } else if let Some(root) = workspace_root_from_source(&session.source) {
                root.join(np)
            } else {
                np
            };
            match std::fs::read_to_string(&resolved_np) {
                Ok(s) => Some(s),
                Err(e) => {
                    return tool_err(format!(
                        "Failed to read notation file {}: {e}",
                        resolved_np.display()
                    ));
                }
            }
        } else if let Some(ref inp) = resolved_input_path {
            if inp
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("uml"))
            {
                let sibling = inp.with_extension("notation");
                if sibling.is_file() {
                    match std::fs::read_to_string(&sibling) {
                        Ok(raw) => Some(raw),
                        Err(e) => {
                            return tool_err(format!(
                                "Failed to read discovered notation file {}: {e}",
                                sibling.display()
                            ));
                        }
                    }
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };

    let opts = MigrateOptions {
        dialect,
        single_file,
        trace_ids,
        include_diagrams,
        include_layouts,
        ..Default::default()
    };
    let result =
        match migrate_bytes_with_notation(&filename, &bytes, notation_xml.as_deref(), &opts) {
            Ok(r) => r,
            Err(e) => return tool_err(e.to_string()),
        };

    let before_files = session.files.clone();
    let (next_files, changed, collisions, skipped_files) = if mode == ImportMode::NewWorkspace {
        let next = result.files.clone();
        let mut ch: Vec<String> = next.keys().cloned().collect();
        for old in before_files.keys() {
            if !next.contains_key(old) {
                ch.push(old.clone());
            }
        }
        (next, ch, Vec::new(), Vec::new())
    } else {
        let plan = plan_workspace_merge(&before_files, &result.files, collision);
        let mut next = before_files.clone();
        let mut ch = Vec::new();
        for (fname, body) in &plan.files_to_write {
            ch.push(fname.clone());
            next.insert(fname.clone(), body.clone());
        }
        (next, ch, plan.collisions, plan.skipped_files)
    };

    let next_graph = session.parse_files(&next_files);
    if !dry_run {
        if let Err(err) = state.policy.can_write(None, WriteScope::General) {
            return tool_err(err.to_string());
        }
        for fname in &changed {
            if next_files.contains_key(fname) {
                if let Err(err) = check_file_write_policy(&*state.policy, &next_graph, fname) {
                    return tool_err(err);
                }
            }
        }
        if !changed.is_empty() {
            if let Err(err) = session.commit_files(next_files.clone(), &changed).await {
                return tool_err(err.to_string());
            }
        }
    }

    let diffs = build_diffs_for_changed(&before_files, &next_files, &changed);
    let diag_report = lint_report(&next_files, &next_graph, &*state.policy, false);
    tool_ok(json!({
        "committed": !dry_run,
        "dry_run": dry_run,
        "detected_dialect": result.detected_dialect.as_str(),
        "files": result.files,
        "collisions": collisions,
        "skipped_files": skipped_files,
        "diffs": diffs,
        "report": result.report,
        "diagnostics": diag_report,
    }))
}
