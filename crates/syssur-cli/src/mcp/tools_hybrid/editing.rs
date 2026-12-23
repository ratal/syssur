use super::*;

pub(super) async fn call(
    state: &McpServerState,
    session: &mut WorkspaceSession,
    name: &str,
    args: Value,
) -> ToolResult {
    match name {
        "apply_command" => {
            let Some(cmd_val) = args.get("command").cloned() else {
                return hybrid_err("Missing required 'command' object");
            };
            let dry_run = args
                .get("dry_run")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let cmd = match parse_command_from_json(cmd_val) {
                Ok(c) => c,
                Err(e) => return hybrid_err(e),
            };
            if let Err(e) = check_command_policy(&*state.policy, &session.graph, &cmd) {
                return hybrid_err(e.to_string());
            }
            let file = cmd.target_file().to_string();
            let Some(before) = session.files.get(&file).cloned() else {
                return hybrid_err(format!("File '{file}' not found"));
            };
            let edit = match plan_text_edit(&cmd, &before) {
                Ok(e) => e,
                Err(e) => return hybrid_err(e.to_string()),
            };
            let after = apply_text_edit(&before, &edit);
            commit_or_preview_single_file(session, &*state.policy, file, before, after, dry_run)
                .await
        }
        "propose_sysml_edit" => {
            let Some(file) = args.get("file").and_then(Value::as_str) else {
                return hybrid_err("Missing required 'file'");
            };
            let Some(content) = args.get("content").and_then(Value::as_str) else {
                return hybrid_err("Missing required 'content'");
            };
            let dry_run = args
                .get("dry_run")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if !session.files.contains_key(file) {
                return hybrid_err(format!("File '{file}' not found"));
            }
            if let Err(e) = check_file_write_policy(&*state.policy, &session.graph, file) {
                return hybrid_err(e);
            }
            let before = session.files[file].clone();
            commit_or_preview_single_file(
                session,
                &*state.policy,
                file.to_string(),
                before,
                content.to_string(),
                dry_run,
            )
            .await
        }
        _ => hybrid_err(format!("Unknown tool '{name}'")),
    }
}
