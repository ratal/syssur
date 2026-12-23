use super::*;

pub(super) async fn call(
    state: &McpServerState,
    session: &mut WorkspaceSession,
    name: &str,
    args: Value,
) -> ToolResult {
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
            hybrid_ok(json!({ "packages": pkgs }))
        }
        "get_sysml_source" => {
            let Some(file) = args.get("file").and_then(Value::as_str) else {
                return hybrid_err("Missing required 'file'");
            };
            if !session.files.contains_key(file) {
                return hybrid_err(format!("File '{file}' not found"));
            }
            match file_read_visibility(&*state.policy, &session.graph, file) {
                Ok(PackageVisibility::WhiteBox) => hybrid_ok(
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
                    hybrid_ok(json!({ "file": file, "visibility": "black-box", "content": text }))
                }
                Ok(PackageVisibility::Deny) => {
                    hybrid_err(format!("Permission denied reading '{file}'"))
                }
                Err(e) => hybrid_err(e),
            }
        }
        "query_traceability" => {
            let kind = args.get("kind").and_then(Value::as_str);
            let rep = traceability_report(&session.graph, &*state.policy, kind, None, None);
            hybrid_ok(serde_json::to_value(rep).unwrap_or(Value::Null))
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
            hybrid_ok(serde_json::to_value(rep).unwrap_or(Value::Null))
        }
        "impact_analysis" => {
            let Some(target) = args.get("target").and_then(Value::as_str) else {
                return hybrid_err("Missing required 'target'");
            };
            let depth = args.get("max_depth").and_then(Value::as_u64).unwrap_or(4) as usize;
            match impact_analysis(&session.graph, &*state.policy, target, depth) {
                Ok(rep) => hybrid_ok(serde_json::to_value(rep).unwrap_or(Value::Null)),
                Err(e) => hybrid_err(e),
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
            hybrid_ok(json!({
                "engine": rep.engine,
                "z3_available": rep.z3_available,
                "z3_version": rep.z3_version,
                "total": total,
                "passed": passed,
                "failed": failed,
                "decompositions": rep.asil_decompositions,
            }))
        }
        _ => hybrid_err(format!("Unknown tool '{name}'")),
    }
}
