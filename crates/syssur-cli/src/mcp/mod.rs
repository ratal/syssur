use crate::alm::{
    collect_reqif_export_records, mcp_alm_diff_blocking, mcp_alm_sync_blocking,
    mcp_reqif_import_staged, workspace_root_from_source,
};
use crate::analysis::{
    black_box_package_summary, impact_analysis, lint_report, traceability_report,
};
use crate::code_mode::{
    execute_script, parse_command_from_json, search_api, CodeModeLimits, FileDiffEntry,
};
use crate::policy::{
    check_command_policy, check_file_write_policy, file_read_visibility, packages_in_file,
    AccessPolicy, PackageVisibility, WriteScope,
};
use crate::workspace::{unified_diff, WorkspaceSession};
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine as _;
use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use syssur_alm::{
    export_reqif_bytes, AlmItemKind, AlmWorkspaceConfig, ConflictResolution, SyncDirection,
};
use syssur_auth::OriginPolicy;
use syssur_cmd::{apply_text_edit, plan_text_edit};
use syssur_migrate::{
    migrate_bytes_with_notation, plan_workspace_merge, CollisionStrategy, ImportMode,
    MigrateOptions, SourceDialect,
};
use syssur_model::DiagnosticSeverity;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::Mutex;
use tracing::{info, warn};

mod schema;
mod tools_alm_migrate;
mod tools_hybrid;
mod transport;

use self::schema::build_tools_list;
use self::tools_alm_migrate::{call_alm_mcp_tool, call_migrate_mcp_tool};
use self::tools_hybrid::call_hybrid_tool;
use self::transport::{list_resources, read_resource};
pub use self::transport::{mcp_http_router, run_http, run_stdio, McpHttpAccess};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub enum McpMode {
    #[default]
    Code,
    Hybrid,
}

pub struct McpServerState {
    pub session: Mutex<WorkspaceSession>,
    pub policy: Arc<dyn AccessPolicy>,
    pub mode: McpMode,
    pub limits: CodeModeLimits,
    pub session_id: String,
}

impl McpServerState {
    pub fn new(
        session: WorkspaceSession,
        policy: Arc<dyn AccessPolicy>,
        mode: McpMode,
        limits: CodeModeLimits,
    ) -> Self {
        Self {
            session: Mutex::new(session),
            policy,
            mode,
            limits,
            session_id: format!("syssur-{}", std::process::id()),
        }
    }
}

fn jsonrpc_ok(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    })
}

fn jsonrpc_err(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message.into()
        }
    })
}

fn tool_ok(payload: Value) -> Value {
    let text = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| payload.to_string());
    json!({
        "content": [{ "type": "text", "text": text }],
        "isError": false
    })
}

fn tool_err(message: impl Into<String>) -> Value {
    json!({
        "content": [{ "type": "text", "text": message.into() }],
        "isError": true
    })
}

#[derive(Debug)]
pub(super) struct ToolError(String);

impl ToolError {
    pub(super) fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

pub(super) type ToolResult = Result<Value, ToolError>;

fn render_tool_result(result: ToolResult) -> Value {
    match result {
        Ok(payload) => tool_ok(payload),
        Err(error) => tool_err(error.0),
    }
}

pub async fn handle_jsonrpc(state: &McpServerState, req: Value) -> Option<Value> {
    let id = req.get("id").cloned();
    let Some(method) = req.get("method").and_then(Value::as_str) else {
        return id
            .map(|req_id| jsonrpc_err(req_id, -32600, "Invalid JSON-RPC request: missing method"));
    };

    // Notifications (no id) require no response.
    let req_id = id?;

    let params = req.get("params").cloned().unwrap_or(Value::Null);

    let resp = match method {
        "initialize" => jsonrpc_ok(
            req_id,
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {
                    "tools": { "listChanged": false },
                    "resources": { "subscribe": false, "listChanged": false }
                },
                "serverInfo": {
                    "name": "syssur-mcp",
                    "version": env!("CARGO_PKG_VERSION")
                },
                "instructions": "Syssur SysML v2 MCP server (Code Mode). Call search_api to discover the sandboxed Rhai `syssur.*` SDK and SyssurCommand schemas, then call execute with a Rhai script to query, analyze, or transactionally mutate SysML v2 models."
            }),
        ),
        "ping" => jsonrpc_ok(req_id, json!({})),
        "tools/list" => jsonrpc_ok(req_id, json!({ "tools": build_tools_list(state.mode) })),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let res = call_tool(state, name, args).await;
            jsonrpc_ok(req_id, res)
        }
        "resources/list" => {
            let resources = list_resources(state).await;
            jsonrpc_ok(req_id, json!({ "resources": resources }))
        }
        "resources/read" => {
            let uri = params.get("uri").and_then(Value::as_str).unwrap_or("");
            match read_resource(state, uri).await {
                Ok(contents) => jsonrpc_ok(req_id, json!({ "contents": contents })),
                Err(msg) => jsonrpc_err(req_id, -32602, msg),
            }
        }
        other => jsonrpc_err(req_id, -32601, format!("Method not found: {other}")),
    };

    Some(resp)
}

async fn call_tool(state: &McpServerState, name: &str, args: Value) -> Value {
    match name {
        "search_api" => {
            let query = args.get("query").and_then(Value::as_str);
            tool_ok(search_api(query))
        }
        "execute" => {
            let Some(code) = args.get("code").and_then(Value::as_str) else {
                return tool_err("Missing required string argument 'code'");
            };
            let dry_run = args
                .get("dry_run")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let allow_errors = args
                .get("allow_errors")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let mut session = state.session.lock().await;
            match execute_script(
                &mut session,
                state.policy.clone(),
                code,
                dry_run,
                allow_errors,
                &state.limits,
            )
            .await
            {
                Ok(outcome) => {
                    let is_err = outcome.rolled_back || outcome.error.is_some();
                    let val = match serde_json::to_value(&outcome) {
                        Ok(value) => value,
                        Err(e) => return tool_err(format!("Serialize execution outcome: {e}")),
                    };
                    if is_err {
                        let text = match serde_json::to_string_pretty(&val) {
                            Ok(text) => text,
                            Err(e) => {
                                return tool_err(format!("Serialize execution error: {e}"));
                            }
                        };
                        json!({ "content": [{ "type": "text", "text": text }], "isError": true })
                    } else {
                        tool_ok(val)
                    }
                }
                Err(err) => tool_err(err),
            }
        }
        "alm_diff" | "alm_sync" | "reqif_import" | "reqif_export" => {
            call_alm_mcp_tool(state, name, args).await
        }
        "migrate_sysml_v1" => call_migrate_mcp_tool(state, args).await,
        other if state.mode == McpMode::Hybrid => {
            render_tool_result(call_hybrid_tool(state, other, args).await)
        }
        other => tool_err(format!("Unknown tool '{other}' in {:?} mode", state.mode)),
    }
}
