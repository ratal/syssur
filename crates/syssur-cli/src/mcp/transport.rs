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

/// Access rules for the Streamable HTTP transport.
#[derive(Clone, Debug, Default)]
pub struct McpHttpAccess {
    pub origins: OriginPolicy,
    /// Bearer token required on `/mcp`.
    pub token: Option<String>,
}

pub fn mcp_http_router(state: Arc<McpServerState>, access: McpHttpAccess) -> Router {
    Router::new()
        .route("/health", get(http_health))
        .route("/mcp", post(http_mcp_post))
        .layer(axum::middleware::from_fn_with_state(
            Arc::new(access),
            enforce_http_access,
        ))
        .with_state(state)
}

async fn enforce_http_access(
    State(access): State<Arc<McpHttpAccess>>,
    req: Request,
    next: Next,
) -> Response {
    match check_http_access(&access, req.headers(), req.uri().path()) {
        Ok(()) => next.run(req).await,
        Err(rejection) => rejection.into_response(),
    }
}

/// Validates `Origin` as the MCP Streamable HTTP transport requires, then the bearer token.
fn check_http_access(
    access: &McpHttpAccess,
    headers: &HeaderMap,
    path: &str,
) -> Result<(), (StatusCode, String)> {
    let header = |name| headers.get(name).map(|value| value.to_str().unwrap_or(""));
    access
        .origins
        .check(header(header::ORIGIN), header(header::HOST))
        .map_err(|message| {
            warn!(%message, "rejected untrusted MCP request");
            (StatusCode::FORBIDDEN, message.to_string())
        })?;
    let Some(expected) = access.token.as_deref().filter(|_| path == "/mcp") else {
        return Ok(());
    };
    let provided = header(header::AUTHORIZATION)
        .and_then(|value| value.strip_prefix("Bearer "))
        .unwrap_or("");
    if tokens_match(expected, provided) {
        Ok(())
    } else {
        Err((
            StatusCode::UNAUTHORIZED,
            "missing or invalid bearer token".to_string(),
        ))
    }
}

/// Compares without stopping at the first difference, so timing reveals only the length.
fn tokens_match(expected: &str, provided: &str) -> bool {
    expected.len() == provided.len()
        && expected
            .bytes()
            .zip(provided.bytes())
            .fold(0, |diff, (a, b)| diff | (a ^ b))
            == 0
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

/// Serves MCP over HTTP. A non-loopback `addr` requires `token`.
pub async fn run_http(
    state: Arc<McpServerState>,
    addr: &str,
    token: Option<String>,
) -> Result<(), String> {
    let sock: SocketAddr = addr
        .parse()
        .map_err(|e| format!("Invalid bind address '{addr}': {e}"))?;
    let token = token
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty());
    if token.is_none() && !sock.ip().is_loopback() {
        return Err(format!(
            "Refusing to serve the workspace on {addr} without authentication: set SYSSUR_MCP_TOKEN or bind to 127.0.0.1"
        ));
    }
    let access = McpHttpAccess {
        origins: OriginPolicy::from_env()?.requiring_known_host(token.is_none()),
        token,
    };
    let listener = tokio::net::TcpListener::bind(sock)
        .await
        .map_err(|e| format!("Failed to bind {addr}: {e}"))?;
    let local = listener.local_addr().map_err(|e| e.to_string())?;
    info!("syssur-mcp listening on http://{local}/mcp");
    if let Err(e) = axum::serve(listener, mcp_http_router(state, access)).await {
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
