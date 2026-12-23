use super::*;

pub(crate) async fn list_resources(state: &McpServerState) -> Vec<Value> {
    let session = state.session.lock().await;
    let mut out = vec![
        json!({
            "uri": "sysml://files",
            "name": "Workspace Files",
            "mimeType": "application/json",
            "description": "Readable .sysml/.kerml files in workspace"
        }),
        json!({
            "uri": "sysml://diagnostics",
            "name": "Workspace Diagnostics",
            "mimeType": "application/json",
            "description": "Current SysML v2 syntax & semantic diagnostics"
        }),
        json!({
            "uri": "sysml://api-docs",
            "name": "Code Mode API Reference",
            "mimeType": "application/json",
            "description": "Rhai `syssur.*` API methods and SyssurCommand documentation"
        }),
    ];
    for file in session.files.keys() {
        if file_read_visibility(&*state.policy, &session.graph, file).is_ok() {
            out.push(json!({
                "uri": format!("sysml://file/{file}"),
                "name": file,
                "mimeType": "text/plain",
                "description": format!("SysML v2 source for {file}")
            }));
        }
    }
    out
}

pub(crate) async fn read_resource(state: &McpServerState, uri: &str) -> Result<Vec<Value>, String> {
    let session = state.session.lock().await;
    if uri == "sysml://files" {
        let mut readable = BTreeSet::new();
        for f in session.files.keys() {
            if file_read_visibility(&*state.policy, &session.graph, f).is_ok() {
                readable.insert(f.clone());
            }
        }
        return Ok(vec![json!({
            "uri": uri,
            "mimeType": "application/json",
            "text": serde_json::to_string_pretty(&readable)
                .map_err(|e| format!("Serialize MCP resources failed: {e}"))?
        })]);
    }
    if uri == "sysml://diagnostics" {
        let rep = lint_report(&session.files, &session.graph, &*state.policy, false);
        return Ok(vec![json!({
            "uri": uri,
            "mimeType": "application/json",
            "text": serde_json::to_string_pretty(&rep)
                .map_err(|e| format!("Serialize MCP diagnostics failed: {e}"))?
        })]);
    }
    if uri == "sysml://api-docs" {
        return Ok(vec![json!({
            "uri": uri,
            "mimeType": "application/json",
            "text": serde_json::to_string_pretty(&search_api(None))
                .map_err(|e| format!("Serialize MCP API docs failed: {e}"))?
        })]);
    }
    if let Some(file) = uri.strip_prefix("sysml://file/") {
        if !session.files.contains_key(file) {
            return Err(format!("Resource file not found: {file}"));
        }
        let text = match file_read_visibility(&*state.policy, &session.graph, file)? {
            PackageVisibility::WhiteBox => session.files[file].clone(),
            PackageVisibility::BlackBox => {
                let mut combined = String::new();
                for pkg_id in packages_in_file(&session.graph, file) {
                    if state.policy.can_read_package(&pkg_id) {
                        combined.push_str(&black_box_package_summary(&session.graph, &pkg_id));
                        combined.push('\n');
                    }
                }
                combined
            }
            PackageVisibility::Deny => return Err(format!("Permission denied for {file}")),
        };
        return Ok(vec![json!({
            "uri": uri,
            "mimeType": "text/plain",
            "text": text
        })]);
    }
    Err(format!("Unknown resource URI: {uri}"))
}

/// Runs MCP server over NDJSON stdin/stdout (logs go exclusively to stderr).
pub async fn run_stdio(state: Arc<McpServerState>) -> Result<(), String> {
    let stdin = tokio::io::stdin();
    let mut lines = BufReader::new(stdin).lines();
    let mut stdout = tokio::io::stdout();

    while let Some(line) = lines
        .next_line()
        .await
        .map_err(|e| format!("MCP stdin read error: {e}"))?
    {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let val: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let err_resp = jsonrpc_err(Value::Null, -32700, format!("Parse error: {e}"));
                let out_line = serde_json::to_string(&err_resp)
                    .map_err(|e| format!("MCP parse-error serialization failed: {e}"))?;
                stdout
                    .write_all(out_line.as_bytes())
                    .await
                    .map_err(|err| format!("MCP stdout write error: {err}"))?;
                stdout
                    .write_all(b"\n")
                    .await
                    .map_err(|err| format!("MCP stdout write error: {err}"))?;
                stdout
                    .flush()
                    .await
                    .map_err(|err| format!("MCP stdout flush error: {err}"))?;
                continue;
            }
        };

        if let Some(resp) = handle_jsonrpc(&state, val).await {
            let out_line = serde_json::to_string(&resp)
                .map_err(|e| format!("MCP response serialization failed: {e}"))?;
            stdout
                .write_all(out_line.as_bytes())
                .await
                .map_err(|e| format!("MCP stdout write error: {e}"))?;
            stdout
                .write_all(b"\n")
                .await
                .map_err(|e| format!("MCP stdout write error: {e}"))?;
            stdout
                .flush()
                .await
                .map_err(|e| format!("MCP stdout flush error: {e}"))?;
        }
    }
    Ok(())
}

pub fn mcp_http_router(state: Arc<McpServerState>) -> Router {
    Router::new()
        .route("/health", get(http_health))
        .route("/mcp", post(http_mcp_post))
        .with_state(state)
}

pub(crate) async fn http_health() -> Json<Value> {
    Json(json!({
        "status": "ok",
        "service": "syssur-mcp",
        "version": syssur_model::version::APP_VERSION,
        "git_sha": syssur_model::version::GIT_SHA,
    }))
}

pub(crate) async fn http_mcp_post(
    State(state): State<Arc<McpServerState>>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let mut headers = HeaderMap::new();
    if let Ok(hv) = HeaderValue::from_str(&state.session_id) {
        headers.insert("mcp-session-id", hv);
    }

    match handle_jsonrpc(&state, body).await {
        Some(resp) => (StatusCode::OK, headers, Json(resp)).into_response(),
        None => (StatusCode::ACCEPTED, headers).into_response(),
    }
}

pub async fn run_http(state: Arc<McpServerState>, addr: &str) -> Result<(), String> {
    let sock: SocketAddr = addr
        .parse()
        .map_err(|e| format!("Invalid bind address '{addr}': {e}"))?;
    let listener = tokio::net::TcpListener::bind(sock)
        .await
        .map_err(|e| format!("Failed to bind {addr}: {e}"))?;
    let local = listener.local_addr().map_err(|e| e.to_string())?;
    info!("syssur-mcp listening on http://{local}/mcp");
    if let Err(e) = axum::serve(listener, mcp_http_router(state)).await {
        warn!("MCP HTTP server exited with error: {e}");
        return Err(e.to_string());
    }
    Ok(())
}

pub(crate) fn splice_config_into_sysml(source: &str, config_block: &str) -> String {
    if let Some(last_brace) = source.rfind('}') {
        let (head, tail) = source.split_at(last_brace);
        let sep = if head.ends_with('\n') { "" } else { "\n" };
        format!("{head}{sep}\n{config_block}\n{tail}")
    } else {
        format!("{source}\n{config_block}\n")
    }
}
