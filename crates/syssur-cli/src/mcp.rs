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
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::IntoResponse;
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
use syssur_cmd::{apply_text_edit, plan_text_edit};
use syssur_migrate::{
    migrate_bytes_with_notation, plan_workspace_merge, CollisionStrategy, ImportMode,
    MigrateOptions, SourceDialect,
};
use syssur_model::DiagnosticSeverity;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::Mutex;
use tracing::{info, warn};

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

fn build_tools_list(mode: McpMode) -> Vec<Value> {
    let mut tools = vec![
        json!({
            "name": "search_api",
            "description": "Search the Rhai Code Mode `syssur.*` API methods, syntax tips, and SyssurCommand schemas before calling execute.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "Optional substring filter (e.g. 'part', 'trace', 'command', 'diff'). Omit to list all APIs."
                    }
                }
            }
        }),
        json!({
            "name": "execute",
            "description": "Execute a sandboxed Rhai script with a prebound `syssur` API object for batch queries, verification, impact analysis, and transactional SysML v2 model mutations.",
            "inputSchema": {
                "type": "object",
                "required": ["code"],
                "properties": {
                    "code": {
                        "type": "string",
                        "description": "Rhai script using `syssur.*` methods. Final expression value is returned as JSON."
                    },
                    "dry_run": {
                        "type": "boolean",
                        "description": "If true, stages edits and returns diffs + diagnostics without committing.",
                        "default": false
                    },
                    "allow_errors": {
                        "type": "boolean",
                        "description": "If true, allows committing even if new SysML diagnostics were introduced.",
                        "default": false
                    }
                }
            }
        }),
    ];

    if mode == McpMode::Hybrid {
        tools.extend([
            json!({
                "name": "alm_diff",
                "description": "Compute a 3-way dry-run diff between workspace SysML v2 requirements/constraints and configured ALM trackers (.syssur/alm.json).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "connection": { "type": "string", "description": "Optional connection profile name from .syssur/alm.json." },
                        "tracker": { "type": "string", "description": "Optional tracker ID or name filter." },
                        "direction": { "type": "string", "enum": ["pull", "push", "bidirectional"], "default": "bidirectional" }
                    }
                }
            }),
            json!({
                "name": "alm_sync",
                "description": "Synchronize SysML v2 requirements/constraints with configured ALM trackers (Codebeamer/OSLC/ReqIF) using 3-way conflict resolution and RBAC policy checks.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "connection": { "type": "string" },
                        "tracker": { "type": "string" },
                        "direction": { "type": "string", "enum": ["pull", "push", "bidirectional"], "default": "bidirectional" },
                        "conflict_strategy": { "type": "string", "enum": ["skip", "keep-local", "take-remote"], "default": "skip" },
                        "dry_run": { "type": "boolean", "default": true }
                    }
                }
            }),
            json!({
                "name": "reqif_import",
                "description": "Import requirements and constraints from a .reqif/.reqifz file path or inline ReqIF XML string into a SysML v2 target package.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Path to .reqif or .reqifz file." },
                        "content_xml": { "type": "string", "description": "Inline ReqIF XML string (alternative to path)." },
                        "target_file": { "type": "string", "default": "requirements.sysml" },
                        "target_package": { "type": "string", "default": "Requirements" },
                        "item_kind": { "type": "string", "enum": ["requirement", "constraint"], "default": "requirement" },
                        "dry_run": { "type": "boolean", "default": false }
                    }
                }
            }),
            json!({
                "name": "reqif_export",
                "description": "Export workspace requirements and constraints (respecting RBAC visibility) as OMG ReqIF 1.2 XML or .reqifz archive.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "out_path": { "type": "string", "description": "Optional output file path (.reqif or .reqifz). Omit to return inline XML/base64." },
                        "format": { "type": "string", "enum": ["reqif", "reqifz"], "default": "reqif" },
                        "title": { "type": "string", "default": "Syssur SysML v2 Export" },
                        "package_filter": { "type": "string" }
                    }
                }
            }),
            json!({
                "name": "migrate_sysml_v1",
                "description": "Import and migrate a SysML v1 model (.xmi, Papyrus .uml, Cameo .mdzip, Enterprise Architect XMI) into SysML v2 files with validation and Migration Report.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "Path to .xmi, .uml, .mdzip, .zip, or .xml file." },
                        "notation_path": { "type": "string", "description": "Optional path to a Papyrus .notation file (auto-detected alongside .uml when omitted)." },
                        "notation_xml": { "type": "string", "description": "Optional inline Papyrus .notation XML string." },
                        "content_xml": { "type": "string", "description": "Inline SysML v1 XMI/XML string (alternative to path)." },
                        "content_base64": { "type": "string", "description": "Base64-encoded .mdzip, .zip, or XMI bytes (alternative to path)." },
                        "filename": { "type": "string", "default": "model.xmi" },
                        "mode": { "type": "string", "enum": ["extend", "new"], "default": "extend" },
                        "collision": { "type": "string", "enum": ["rename", "merge", "skip"], "default": "rename" },
                        "dialect": { "type": "string", "enum": ["auto", "omg-xmi", "papyrus", "cameo", "ea"], "default": "auto" },
                        "single_file": { "type": "boolean", "default": false },
                        "trace_ids": { "type": "boolean", "default": false },
                        "include_diagrams": { "type": "boolean", "default": true },
                        "include_layouts": { "type": "boolean", "default": true },
                        "dry_run": { "type": "boolean", "default": true }
                    }
                }
            }),
            json!({
                "name": "list_packages",
                "description": "List readable SysML v2 packages and their visibility.",
                "inputSchema": { "type": "object", "properties": {} }
            }),
            json!({
                "name": "get_sysml_source",
                "description": "Read .sysml source for a workspace file (black-box projection if restricted by policy).",
                "inputSchema": {
                    "type": "object",
                    "required": ["file"],
                    "properties": {
                        "file": { "type": "string" }
                    }
                }
            }),
            json!({
                "name": "query_traceability",
                "description": "Query requirement satisfaction and verification traceability links and coverage.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "kind": { "type": "string" }
                    }
                }
            }),
            json!({
                "name": "get_diagnostics",
                "description": "Run SysML v2 syntax and semantic diagnostics across visible files.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "deny_warnings": { "type": "boolean", "default": false }
                    }
                }
            }),
            json!({
                "name": "impact_analysis",
                "description": "Compute transitive upstream/downstream impact graph from a target element.",
                "inputSchema": {
                    "type": "object",
                    "required": ["target"],
                    "properties": {
                        "target": { "type": "string" },
                        "max_depth": { "type": "integer", "default": 4 }
                    }
                }
            }),
            json!({
                "name": "verify_asil_decompositions",
                "description": "Verify ISO 26262-9 ASIL decompositions via SMT algebraic solver and architectural Freedom From Interference (FFI/CCF) analysis.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "use_z3": { "type": "boolean", "default": true }
                    }
                }
            }),
            json!({
                "name": "generate_fmea",
                "description": "Derive an ISO 26262 / AIAG-VDA FMEA/FMECA grid from SysML v2 instances, actions, connections, and @FailureMode metadata.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "format": { "type": "string", "enum": ["json", "csv", "markdown"], "default": "json" }
                    }
                }
            }),
            json!({
                "name": "generate_fta",
                "description": "Derive Fault Trees (FTA) with AND/OR gates, Minimal Cut Sets (SPF/DPF), and ISO 26262-5 PMHF metrics.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "format": { "type": "string", "enum": ["json", "mermaid", "svg", "openpsa"], "default": "json" },
                        "mission_hours": { "type": "number", "default": 10000.0 },
                        "top_event": { "type": "string" }
                    }
                }
            }),
            json!({
                "name": "generate_tara",
                "description": "Derive ISO/SAE 21434 TARA risk matrix (assets, STRIDE, UNECE R155, Impact S/F/O/P, Attack Potential, Risk 1..5, CAL).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "format": { "type": "string", "enum": ["json", "csv", "markdown"], "default": "json" }
                    }
                }
            }),
            json!({
                "name": "generate_attack_paths",
                "description": "Derive MITRE CWE attack trees and discover multi-hop architectural attack paths across connections.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "format": { "type": "string", "enum": ["json", "mermaid", "svg"], "default": "json" },
                        "target": { "type": "string" }
                    }
                }
            }),
            json!({
                "name": "check_iso21434",
                "description": "Evaluate ISO/SAE 21434 compliance rules and UNECE R155 Annex 5 threat coverage.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "format": { "type": "string", "enum": ["json", "markdown"], "default": "json" }
                    }
                }
            }),
            json!({
                "name": "list_variations",
                "description": "List SysML v2 variation points grouped by discipline, named configurations, and inter-variation constraints.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "format": { "type": "string", "enum": ["json", "csv", "markdown"], "default": "json" }
                    }
                }
            }),
            json!({
                "name": "solve_configuration",
                "description": "Evaluate partial/full variant selections, report blocked options, auto-complete via CSP/SAT, and optionally verify via Z3.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "selections": { "type": "object", "additionalProperties": { "type": "string" } },
                        "autocomplete": { "type": "boolean", "default": false },
                        "verify_z3": { "type": "boolean", "default": false }
                    }
                }
            }),
            json!({
                "name": "materialize_variant",
                "description": "Generate concrete SysML v2 specialization code for a product configuration, optionally splicing into a workspace file.",
                "inputSchema": {
                    "type": "object",
                    "required": ["name", "selections"],
                    "properties": {
                        "name": { "type": "string" },
                        "base_def": { "type": "string", "default": "" },
                        "selections": { "type": "object", "additionalProperties": { "type": "string" } },
                        "file": { "type": "string" },
                        "dry_run": { "type": "boolean", "default": false }
                    }
                }
            }),
            json!({
                "name": "list_suspect_links",
                "description": "Analyze Satisfy, Verify, Refine, and Derive links for direct or transitive upstream drift against @SuspectBaseline.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "format": { "type": "string", "enum": ["json", "csv", "markdown"], "default": "json" }
                    }
                }
            }),
            json!({
                "name": "baseline_suspect_links",
                "description": "Write or refresh @SuspectBaseline annotations on all upstream traceability elements.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "actor": { "type": "string", "default": "syssur-mcp" },
                        "dry_run": { "type": "boolean", "default": false }
                    }
                }
            }),
            json!({
                "name": "acknowledge_suspect_link",
                "description": "Write @LinkReview acknowledgements on downstream elements for specified link IDs (or all suspect links).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "link_ids": { "type": "array", "items": { "type": "string" } },
                        "all": { "type": "boolean", "default": false },
                        "reviewer": { "type": "string", "default": "syssur-mcp" },
                        "rationale": { "type": "string", "default": "Reviewed and verified downstream consistency" },
                        "dry_run": { "type": "boolean", "default": false }
                    }
                }
            }),
            json!({
                "name": "check_requirements",
                "description": "Audit requirement ID uniqueness, INCOSE/EARS textual quality scores, domain glossary matches, and formalization suggestions.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "format": { "type": "string", "enum": ["json", "csv", "markdown"], "default": "json" }
                    }
                }
            }),
            json!({
                "name": "assign_requirement_ids",
                "description": "Assign unique requirement short IDs to requirements missing IDs (preserving existing IDs) and optionally resolve duplicates.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "fix_duplicates": { "type": "boolean", "default": false },
                        "dry_run": { "type": "boolean", "default": false }
                    }
                }
            }),
            json!({
                "name": "formalize_requirement",
                "description": "Synthesize (and optionally insert) a SysML v2 `require constraint { ... }` for a requirement using the glossary and quantitative analysis.",
                "inputSchema": {
                    "type": "object",
                    "required": ["requirement"],
                    "properties": {
                        "requirement": { "type": "string" },
                        "apply": { "type": "boolean", "default": false },
                        "dry_run": { "type": "boolean", "default": false }
                    }
                }
            }),
            json!({
                "name": "export_arxml",
                "description": "Export explicitly annotated AUTOSAR ECUs, SWCs, ports, interfaces, runnables, and connectors (`@Ecu`, `@SwComponent`, `@SenderReceiver`, `@ClientServer`, `@ServiceInterface`, `@Runnable`) to strict XSD-validated AUTOSAR Classic or Adaptive ARXML.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "platform": { "type": "string", "enum": ["classic", "adaptive"], "default": "classic" },
                        "version": { "type": "string", "enum": ["R22-11", "R23-11", "R24-11"], "default": "R23-11" },
                        "split_by_ecu": { "type": "boolean", "default": false },
                        "name": { "type": "string", "default": "syssur_autosar" }
                    }
                }
            }),
            json!({
                "name": "generate_document",
                "description": "Generate a configurable Word (.docx with native vector SVG), vector PDF (.pdf with CJK/Korean/Japanese support), standalone HTML, or Markdown engineering report (SDD, SRS, ICD, V&V, ISO 26262 Safety Case, ISO 21434 Cyber TARA, Full Model Book) with optional corporate .docx template.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "format": { "type": "string", "enum": ["docx", "pdf", "html", "md"], "default": "docx" },
                        "preset": { "type": "string", "enum": ["sdd", "srs", "icd", "vv", "safety", "cyber", "full"], "default": "sdd" },
                        "spec_json": { "type": "string", "description": "Optional full .syssur-doc.json specification string." },
                        "template_path": { "type": "string", "description": "Optional corporate .docx template path." },
                        "logo_path": { "type": "string", "description": "Optional PNG logo path." },
                        "out_path": { "type": "string", "description": "Optional output file path; omit to return inline content/base64." },
                        "title": { "type": "string" },
                        "doc_id": { "type": "string" },
                        "version": { "type": "string" },
                        "author": { "type": "string" },
                        "locale": { "type": "string", "default": "en-US" },
                        "packages": { "type": "array", "items": { "type": "string" } }
                    }
                }
            }),
            json!({
                "name": "sim_execute_behavior",
                "description": "Execute a native SysML v2 / KerML Action, State, or Sequence behavior step-by-step and return Occurrences, Snapshots, or SysML v2 snapshot trace.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "target": { "type": "string" },
                        "steps": { "type": "integer", "default": 10 },
                        "dt": { "type": "number", "default": 0.5 },
                        "triggers": { "type": "array", "items": { "type": "string" } },
                        "format": { "type": "string", "enum": ["json", "csv", "sysml"], "default": "json" }
                    }
                }
            }),
            json!({
                "name": "sim_run_fmu",
                "description": "Run an FMI 2.0/3.0 Co-Simulation or Model Exchange FMU (base64 `.fmu` archive) or a sandboxed Rhai SIL co-simulation script.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "fmu_base64": { "type": "string" },
                        "script": { "type": "string" },
                        "mode": { "type": "string", "enum": ["cs", "me"], "default": "me" },
                        "ode": { "type": "string", "enum": ["euler", "rk4", "rk45"], "default": "rk4" },
                        "duration": { "type": "number", "default": 5.0 },
                        "dt": { "type": "number", "default": 0.25 }
                    }
                }
            }),
            json!({
                "name": "sim_run_trade_study",
                "description": "Evaluate SysML v2 TradeStudy alternatives with weighted scoring, 2D Pareto frontier, and Tornado sensitivity.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "study": { "type": "string" },
                        "format": { "type": "string", "enum": ["json", "markdown", "csv"], "default": "json" }
                    }
                }
            }),
            json!({
                "name": "sim_run_monte_carlo",
                "description": "Run deterministic Monte-Carlo uncertainty propagation (Random or Latin Hypercube Sampling) with P5/P50/P95 quantiles and requirement satisfaction probabilities.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "samples": { "type": "integer", "default": 500 },
                        "seed": { "type": "integer", "default": 42 },
                        "lhs": { "type": "boolean", "default": true },
                        "format": { "type": "string", "enum": ["json", "markdown", "csv"], "default": "json" }
                    }
                }
            }),
            json!({
                "name": "sim_eval_solver",
                "description": "Probe or invoke an external multiphysics solver adapter (OpenModelica, MATLAB/Simulink, Mathematica, HTTP/JSON).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "probe_only": { "type": "boolean", "default": false },
                        "backend": { "type": "string", "enum": ["openmodelica", "matlab", "mathematica", "http"] },
                        "script": { "type": "string" },
                        "endpoint_url": { "type": "string" }
                    }
                }
            }),
            json!({
                "name": "apply_command",
                "description": "Apply a single typed SyssurCommand atomically to the workspace.",
                "inputSchema": {
                    "type": "object",
                    "required": ["command"],
                    "properties": {
                        "command": { "type": "object" },
                        "dry_run": { "type": "boolean", "default": false }
                    }
                }
            }),
            json!({
                "name": "propose_sysml_edit",
                "description": "Replace file content transactionally and return unified diff + diagnostics (optional dry_run).",
                "inputSchema": {
                    "type": "object",
                    "required": ["file", "content"],
                    "properties": {
                        "file": { "type": "string" },
                        "content": { "type": "string" },
                        "dry_run": { "type": "boolean", "default": false }
                    }
                }
            }),
        ]);
    }

    tools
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
                    let val = serde_json::to_value(&outcome).unwrap_or(Value::Null);
                    if is_err {
                        let text = serde_json::to_string_pretty(&val).unwrap_or_default();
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
        other if state.mode == McpMode::Hybrid => call_hybrid_tool(state, other, args).await,
        other => tool_err(format!("Unknown tool '{other}' in {:?} mode", state.mode)),
    }
}

fn parse_mcp_direction(raw: Option<&str>) -> SyncDirection {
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

fn parse_mcp_conflict(raw: Option<&str>) -> ConflictResolution {
    match raw.unwrap_or("skip").trim().to_ascii_lowercase().as_str() {
        "keep-local" | "keep_local" | "local" => ConflictResolution::KeepLocal,
        "take-remote" | "take_remote" | "remote" => ConflictResolution::TakeRemote,
        _ => ConflictResolution::Skip,
    }
}

fn collect_denied_packages(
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

fn build_diffs_for_changed(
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

async fn call_alm_mcp_tool(state: &McpServerState, name: &str, args: Value) -> Value {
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
                                return tool_err(err);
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
                            return tool_err(err);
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
                    return tool_err(e);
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

async fn call_migrate_mcp_tool(state: &McpServerState, args: Value) -> Value {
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
                    std::fs::read_to_string(&sibling).ok()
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
            return tool_err(err);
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
                return tool_err(err);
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

async fn call_hybrid_tool(state: &McpServerState, name: &str, args: Value) -> Value {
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
            let rep = syssur_lang::eval::verify_workspace_with_solver(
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
            let rep = syssur_lang::safety_analysis::generate_fmea(&session.graph);
            match fmt {
                "csv" => tool_ok(json!({
                    "format": "csv",
                    "rows": rep.rows.len(),
                    "content": syssur_lang::safety_analysis::format_fmea_csv(&rep),
                })),
                "markdown" => tool_ok(json!({
                    "format": "markdown",
                    "rows": rep.rows.len(),
                    "content": syssur_lang::safety_analysis::format_fmea_markdown(&rep),
                })),
                _ => tool_ok(serde_json::to_value(rep).unwrap_or(Value::Null)),
            }
        }
        "generate_fta" => {
            let fmt = args.get("format").and_then(Value::as_str).unwrap_or("json");
            let mission_hours = args
                .get("mission_hours")
                .and_then(Value::as_f64)
                .unwrap_or(syssur_lang::safety_analysis::DEFAULT_MISSION_HOURS);
            let top_filter = args.get("top_event").and_then(Value::as_str);
            let mut rep = syssur_lang::safety_analysis::generate_fta(&session.graph, mission_hours);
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
                                "mermaid": syssur_lang::safety_analysis::format_fta_mermaid(t),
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
                                "svg": syssur_lang::safety_analysis::format_fta_svg(t),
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
                                "xml": syssur_lang::safety_analysis::format_fta_open_psa_xml(t),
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
            let rep = syssur_lang::cyber::generate_tara(&session.graph);
            match fmt {
                "csv" => tool_ok(json!({
                    "format": "csv",
                    "threats": rep.threats.len(),
                    "content": syssur_lang::cyber::format_tara_csv(&rep),
                })),
                "markdown" => tool_ok(json!({
                    "format": "markdown",
                    "threats": rep.threats.len(),
                    "content": syssur_lang::cyber::format_tara_markdown(&rep),
                })),
                _ => tool_ok(serde_json::to_value(rep).unwrap_or(Value::Null)),
            }
        }
        "generate_attack_paths" => {
            let fmt = args.get("format").and_then(Value::as_str).unwrap_or("json");
            let target = args.get("target").and_then(Value::as_str);
            let mut rep = syssur_lang::cyber::generate_attack_paths(&session.graph);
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
                                "mermaid": syssur_lang::cyber::format_attack_tree_mermaid(t),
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
                                "svg": syssur_lang::cyber::format_attack_tree_svg(t),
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
            let rep = syssur_lang::cyber::generate_compliance_report(&session.graph);
            match fmt {
                "markdown" => tool_ok(json!({
                    "format": "markdown",
                    "compliance_pct": rep.compliance_pct,
                    "content": syssur_lang::cyber::format_compliance_markdown(&rep),
                })),
                _ => tool_ok(serde_json::to_value(rep).unwrap_or(Value::Null)),
            }
        }
        "list_variations" => {
            let fmt = args.get("format").and_then(Value::as_str).unwrap_or("json");
            let model = syssur_lang::variability::extract_variability_model(&session.graph);
            let empty = BTreeMap::new();
            let eval = syssur_lang::variability::evaluate_configuration(&model, &empty);
            match fmt {
                "csv" => tool_ok(json!({
                    "format": "csv",
                    "content": syssur_lang::variability::format_variability_csv(&model, &eval, &empty),
                })),
                "markdown" => tool_ok(json!({
                    "format": "markdown",
                    "content": syssur_lang::variability::format_variability_markdown(&model, &eval, &empty),
                })),
                _ => tool_ok(serde_json::to_value(model).unwrap_or(Value::Null)),
            }
        }
        "solve_configuration" => {
            let model = syssur_lang::variability::extract_variability_model(&session.graph);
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
                    syssur_lang::variability::autocomplete_configuration(&model, &selections)
                {
                    selections = completed;
                }
            }
            let eval = syssur_lang::variability::evaluate_configuration(&model, &selections);
            let z3 = if args
                .get("verify_z3")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                Some(syssur_lang::variability::verify_configuration_with_z3(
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
            let model = syssur_lang::variability::extract_variability_model(&session.graph);
            let eval = syssur_lang::variability::evaluate_configuration(&model, &selections);
            if !eval.is_consistent {
                return tool_err(format!(
                    "Cannot materialize inconsistent configuration: {}",
                    eval.unsat_core.join("; ")
                ));
            }
            let snippet = syssur_lang::variability::materialize_configuration_sysml(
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
            let rep = syssur_lang::suspect::analyze_suspect_links(&session.graph);
            match fmt {
                "csv" => tool_ok(json!({
                    "format": "csv",
                    "content": syssur_lang::suspect::format_suspect_csv(&rep),
                })),
                "markdown" => tool_ok(json!({
                    "format": "markdown",
                    "content": syssur_lang::suspect::format_suspect_markdown(&rep),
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
            let ts = syssur_lang::suspect::utc_timestamp_now();
            let updates = syssur_lang::suspect::plan_baseline_edits(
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
                let rep = syssur_lang::suspect::analyze_suspect_links(&session.graph);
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
            let ts = syssur_lang::suspect::utc_timestamp_now();
            let updates = syssur_lang::suspect::plan_acknowledge_edits(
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
            let rep = syssur_lang::req_engineering::analyze_requirements(&session.graph);
            match fmt {
                "csv" => tool_ok(json!({
                    "format": "csv",
                    "content": syssur_lang::req_engineering::format_req_analysis_csv(&rep),
                })),
                "markdown" => tool_ok(json!({
                    "format": "markdown",
                    "content": syssur_lang::req_engineering::format_req_analysis_markdown(&rep),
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
            let mut updates = syssur_lang::req_engineering::plan_assign_missing_ids(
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
                    syssur_lang::req_engineering::plan_fix_duplicate_ids(&staged, &next_graph);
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
            let rep = syssur_lang::req_engineering::analyze_requirements(&session.graph);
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
                let updates = syssur_lang::req_engineering::plan_insert_formalized_constraint(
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

async fn commit_or_preview_single_file(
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

async fn commit_or_preview_multi_files(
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

async fn list_resources(state: &McpServerState) -> Vec<Value> {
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

async fn read_resource(state: &McpServerState, uri: &str) -> Result<Vec<Value>, String> {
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
            "text": serde_json::to_string_pretty(&readable).unwrap_or_default()
        })]);
    }
    if uri == "sysml://diagnostics" {
        let rep = lint_report(&session.files, &session.graph, &*state.policy, false);
        return Ok(vec![json!({
            "uri": uri,
            "mimeType": "application/json",
            "text": serde_json::to_string_pretty(&rep).unwrap_or_default()
        })]);
    }
    if uri == "sysml://api-docs" {
        return Ok(vec![json!({
            "uri": uri,
            "mimeType": "application/json",
            "text": serde_json::to_string_pretty(&search_api(None)).unwrap_or_default()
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
                let out_line = serde_json::to_string(&err_resp).unwrap_or_default();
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
            let out_line = serde_json::to_string(&resp).unwrap_or_default();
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

async fn http_health() -> Json<Value> {
    Json(json!({
        "status": "ok",
        "service": "syssur-mcp",
        "version": syssur_model::version::APP_VERSION,
        "git_sha": syssur_model::version::GIT_SHA,
    }))
}

async fn http_mcp_post(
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

fn splice_config_into_sysml(source: &str, config_block: &str) -> String {
    if let Some(last_brace) = source.rfind('}') {
        let (head, tail) = source.split_at(last_brace);
        let sep = if head.ends_with('\n') { "" } else { "\n" };
        format!("{head}{sep}\n{config_block}\n{tail}")
    } else {
        format!("{source}\n{config_block}\n")
    }
}
