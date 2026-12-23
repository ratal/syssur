use super::protocol::{ToolCall, ToolSpec};
use crate::app::SyssurApp;
use crate::ui::inspector::SelectedTarget;
use crate::views::ViewScope;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use syssur_cmd::{apply_text_edit, plan_text_edit, HistoryEntry, SyssurCommand};
use syssur_lang::SysmlEngine;
use syssur_model::{DiagnosticSeverity, VerificationStatus};

const MAX_TOOL_RESULT_CHARS: usize = 16_000;
const DEFAULT_ELEMENTS_LIMIT: usize = 80;
const MAX_ELEMENTS_LIMIT: usize = 250;
const DEFAULT_DIAGNOSTICS_LIMIT: usize = 60;
const MAX_DIAGNOSTICS_LIMIT: usize = 200;
const DEFAULT_FILE_SOURCE_MAX_LINES: usize = 250;
const MAX_FILE_SOURCE_SLICE_LINES: usize = 400;
const MAX_MUTATION_DIAGNOSTICS: usize = 30;

pub(crate) fn truncate_utf8_chars(s: &str, max_chars: usize) -> &str {
    match s.char_indices().nth(max_chars) {
        Some((idx, _)) => &s[..idx],
        None => s,
    }
}

fn encode_tool_json(val: &Value) -> String {
    let raw = serde_json::to_string(val).unwrap_or_default();
    let total_chars = raw.chars().count();
    if total_chars <= MAX_TOOL_RESULT_CHARS {
        return raw;
    }
    let preview = truncate_utf8_chars(&raw, MAX_TOOL_RESULT_CHARS.saturating_sub(256));
    serde_json::to_string(&json!({
        "truncated": true,
        "original_chars": total_chars,
        "preview": preview,
        "hint": "Output exceeded size cap; pass narrower filters (file, kind, severity, start_line/end_line, limit).",
    }))
    .unwrap_or(raw)
}

fn diag_severity_rank(val: &Value) -> u8 {
    match val.get("severity").and_then(Value::as_str) {
        Some("error") => 0,
        Some("warning") => 1,
        Some("info") => 2,
        _ => 3,
    }
}

#[derive(Clone, Debug)]
pub struct ToolExecOutcome {
    pub summary: String,
    pub result_json: String,
    pub is_error: bool,
    pub undo_steps_added: usize,
}

pub fn build_system_prompt() -> String {
    r#"You are Syssur AI, an expert OMG SysML v2.0 systems modeling assistant embedded directly inside the Syssur desktop/web MBSE IDE.

You can inspect the open workspace and modify `.sysml`/`.kerml` files live through tools. Every edit you apply updates the diagram immediately.

## Workflow Rules
1. Always inspect the workspace first (`list_files`, `get_file_source`, `list_elements`) before making changes so you match existing package names, element spellings, and file organization. On large models, pass `severity`/`file` filters to `get_diagnostics` and `kind`/`file`/`limit` filters to `list_elements` to conserve context.
2. Prefer `apply_command` for atomic structured edits (`CreatePackage`, `CreatePartDef`, `CreatePartUsage`, `CreatePort`, `CreateConnection`, `CreateInterface`, `CreateRequirement`, `LinkSatisfy`, `CreateView`, `ExposeInView`, `SetViewRendering`, `CreateAction`, `CreateStateTransition`, `CreateSysmlElement`, `RenameElement`, `DeleteElement`, etc.).
3. Use `edit_file` (with a unique `old_text` snippet) or `create_file` when creating rich multi-element SysML v2 blocks, ports, attributes, constraints, state machines, or action flows in one pass.
4. Check diagnostics returned after every edit (or call `get_diagnostics`). If any syntax or semantic error appears, fix it immediately before replying to the user.
5. Do not touch `@DiagramLayout` metadata unless explicitly asked to modify layout.
6. After finishing edits, verify diagnostics (`get_diagnostics`) and constraints (`verify_constraints`) when relevant, then summarize concisely what you created or changed.

## Key OMG SysML v2.0 Textual Syntax Reminders
- Packages & imports: `package Pkg { private import ScalarValues::*; part def A; }`
- Part defs & usages: `part def Battery { attribute capacityWh : Real = 450.0; out port powerOut : PowerPort; }` and inside parent `part battery : Battery;`
- Conjugated consumer port & connection: `in port powerIn : ~PowerPort;` and `connect battery.powerOut to motor.powerIn;` or `interface : PowerInterface connect battery.powerOut to motor.powerIn;`
- Requirements & traceability: `requirement def <REQ1> MaxMass { doc /* ... */ }` and `satisfy requirement MaxMass by rover;`
- States & transitions: `state def Mode { entry; then idle; state idle; state active; transition go first idle then active; }`
- Actions: `action def Flow { first start; action a; action b; done; succession first start then a; succession first a then b; succession first b then done; }`
- Views: `view RoverView : InterconnectionView { expose Pkg::Rover; }`
"#
    .to_string()
}

pub fn build_live_context_summary(app: &SyssurApp) -> String {
    let err_count = app
        .graph
        .diagnostics
        .iter()
        .filter(|d| matches!(d.severity, DiagnosticSeverity::Error))
        .count();
    let warn_count = app
        .graph
        .diagnostics
        .iter()
        .filter(|d| matches!(d.severity, DiagnosticSeverity::Warning))
        .count();

    let view_desc = app
        .active_view_tab
        .and_then(|id| app.view_tabs.get(&id))
        .map(|tab| match &tab.scope {
            ViewScope::SysmlView(vid) => format!("view {} ({:?})", vid.as_str(), tab.view_kind),
            ViewScope::AdHocRoot(rid) => format!("root {} ({:?})", rid.as_str(), tab.view_kind),
            ViewScope::Workspace => format!("workspace ({:?})", tab.view_kind),
        })
        .unwrap_or_else(|| "none".to_string());

    let sel_desc = match &app.inspector.selected_target {
        SelectedTarget::None => "none".to_string(),
        SelectedTarget::Node { path, element_id } => {
            format!("node {} (element {})", path.canonical_key(), element_id.as_str())
        }
        SelectedTarget::Port {
            node_key,
            port_name,
            port_type,
            direction,
            is_conjugated,
            file,
            ..
        } => format!(
            "port {node_key}.{port_name} (dir={direction:?}, conj={is_conjugated}, type={}, file={file})",
            port_type.as_deref().unwrap_or("untyped")
        ),
        SelectedTarget::Element(id) => format!("element {}", id.as_str()),
        SelectedTarget::Edge {
            name,
            source,
            target,
            kind,
            file,
            ..
        } => format!(
            "edge {:?} {} ({source} -> {target}, file={file})",
            kind,
            name.as_deref().unwrap_or("")
        ),
        SelectedTarget::LibraryItem {
            package_name,
            symbol_name,
            ..
        } => format!(
            "library {package_name}::{}",
            symbol_name.as_deref().unwrap_or("")
        ),
    };

    format!(
        "Project: {} | Active file: {} | Active view: {} | Selection: {} | Diagnostics: {} errors, {} warnings",
        app.project_name, app.active_file, view_desc, sel_desc, err_count, warn_count
    )
}

pub fn build_context_badge(app: &SyssurApp) -> String {
    let sel = match &app.inspector.selected_target {
        SelectedTarget::None => String::new(),
        SelectedTarget::Node { element_id, .. } => format!(" | sel: {}", element_id.short_name()),
        SelectedTarget::Port { port_name, .. } => format!(" | port: {port_name}"),
        SelectedTarget::Element(id) => format!(" | sel: {}", id.short_name()),
        SelectedTarget::Edge { source, target, .. } => format!(" | edge: {source}->{target}"),
        SelectedTarget::LibraryItem { package_name, .. } => format!(" | lib: {package_name}"),
    };
    format!("file: {}{sel}", app.active_file)
}

pub fn sysml_tool_specs() -> Vec<ToolSpec> {
    vec![
        ToolSpec {
            name: "list_files",
            description: "Lists all open .sysml/.kerml workspace files with line counts and byte lengths.",
            parameters: json!({
                "type": "object",
                "properties": {}
            }),
        },
        ToolSpec {
            name: "get_file_source",
            description: "Reads source lines from an open workspace file (with 1-based line numbers).",
            parameters: json!({
                "type": "object",
                "properties": {
                    "file": { "type": "string", "description": "Workspace filename, e.g. 'vehicle.sysml'" },
                    "start_line": { "type": "integer", "description": "Optional 1-based start line" },
                    "end_line": { "type": "integer", "description": "Optional 1-based inclusive end line" }
                },
                "required": ["file"]
            }),
        },
        ToolSpec {
            name: "list_elements",
            description: "Lists parsed SysML v2 model elements with compact pagination and kind counts. Optional filters: `kind`, `file`, `limit` (default 80, max 250), `offset` (default 0).",
            parameters: json!({
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "description": "Optional element kind filter: package, part_def, port_def, part, requirement, action, state, sequence, view, connection, generic" },
                    "file": { "type": "string", "description": "Optional workspace filename filter" },
                    "limit": { "type": "integer", "description": "Max elements to return (default 80, max 250)" },
                    "offset": { "type": "integer", "description": "Pagination offset (default 0)" }
                }
            }),
        },
        ToolSpec {
            name: "get_diagnostics",
            description: "Returns SysML v2 syntax and semantic diagnostics sorted by severity (errors first). Optional filters: `severity` (error|warning|info|hint|all), `file`, `limit` (default 60, max 200).",
            parameters: json!({
                "type": "object",
                "properties": {
                    "severity": { "type": "string", "description": "Optional filter: error, warning, info, hint, or all" },
                    "file": { "type": "string", "description": "Optional workspace filename filter" },
                    "limit": { "type": "integer", "description": "Max diagnostics to return (default 60, max 200)" }
                }
            }),
        },
        ToolSpec {
            name: "verify_constraints",
            description: "Evaluates SysML v2 constraints and requirements for Satisfied, Violated, or Undecided verdicts.",
            parameters: json!({
                "type": "object",
                "properties": {}
            }),
        },
        ToolSpec {
            name: "apply_command",
            description: "Executes a typed SyssurCommand atomically and updates the model/diagram immediately. Pass `command: { \"kind\": \"Variant\", ...fields }`. Key variants: CreatePackage(file,name), CreatePartDef(file,pkg,name,specializes?), CreatePartUsage(file,owner_def,name,type_def), CreatePort(file,owner_def,name,port_def,conjugated), CreateConnection(file,owner_def,source,target), CreateInterface(file,owner_def,name,interface_def,source,target), CreateRequirement(file,pkg,short_id?,name,doc,is_usage), LinkSatisfy(file,pkg,requirement,by_target), CreateView(file,pkg,name,view_kind,expose[]), ExposeInView(file,view_name,target_pattern), CreateAction(file,container,name,is_def), CreateStateTransition(file,owner_state,source,target,trigger?,guard?,effect?), RenameElement(file,old_name,new_name), DeleteElement(file,kind_hint?,name).",
            parameters: json!({
                "type": "object",
                "properties": {
                    "command": {
                        "type": "object",
                        "description": "Object with `kind` plus variant fields (use `pkg` or `package`)."
                    }
                },
                "required": ["command"]
            }),
        },
        ToolSpec {
            name: "edit_file",
            description: "Edits an open workspace file and immediately re-parses + updates the diagram. Provide unique `old_text` + `new_text` for targeted replacement, or omit `old_text` to replace the entire file.",
            parameters: json!({
                "type": "object",
                "properties": {
                    "file": { "type": "string", "description": "Target workspace filename" },
                    "old_text": { "type": "string", "description": "Exact unique snippet to replace (recommended)" },
                    "new_text": { "type": "string", "description": "Replacement SysML v2 text" }
                },
                "required": ["file", "new_text"]
            }),
        },
        ToolSpec {
            name: "create_file",
            description: "Creates a new .sysml or .kerml file in the workspace and immediately parses + updates the model.",
            parameters: json!({
                "type": "object",
                "properties": {
                    "file": { "type": "string", "description": "New filename ending in .sysml or .kerml" },
                    "content": { "type": "string", "description": "Initial SysML v2 / KerML file source" }
                },
                "required": ["file", "content"]
            }),
        },
        ToolSpec {
            name: "format_file",
            description: "Formats an open .sysml/.kerml file using the canonical SysmlEngine formatter.",
            parameters: json!({
                "type": "object",
                "properties": {
                    "file": { "type": "string", "description": "Target workspace filename" }
                },
                "required": ["file"]
            }),
        },
    ]
}

pub fn execute_tool_call(app: &mut SyssurApp, call: &ToolCall) -> ToolExecOutcome {
    match call.name.as_str() {
        "list_files" => {
            let texts = app.collab.snapshot_texts();
            let list: Vec<Value> = texts
                .iter()
                .map(|(name, txt)| {
                    json!({
                        "file": name,
                        "active": name == &app.active_file,
                        "lines": txt.lines().count(),
                        "bytes": txt.len(),
                    })
                })
                .collect();
            ToolExecOutcome {
                summary: format!("{} file(s)", list.len()),
                result_json: encode_tool_json(&json!({ "files": list })),
                is_error: false,
                undo_steps_added: 0,
            }
        }
        "get_file_source" => {
            let file = call
                .arguments
                .get("file")
                .and_then(Value::as_str)
                .unwrap_or(&app.active_file);
            let Some(doc) = app.collab.files.get(file) else {
                return err_outcome(format!("File '{file}' not found in workspace"));
            };
            let text = doc.text();
            let lines: Vec<&str> = text.lines().collect();
            let total = lines.len();
            let start_arg = call.arguments.get("start_line").and_then(Value::as_u64);
            let end_arg = call.arguments.get("end_line").and_then(Value::as_u64);
            let start = start_arg
                .map(|n| (n.max(1) as usize).saturating_sub(1))
                .unwrap_or(0)
                .min(total);
            let (end, truncated) = if start_arg.is_none() && end_arg.is_none() {
                if total > DEFAULT_FILE_SOURCE_MAX_LINES {
                    (DEFAULT_FILE_SOURCE_MAX_LINES, true)
                } else {
                    (total, false)
                }
            } else {
                let requested_end = end_arg.map(|n| (n as usize).min(total)).unwrap_or(total);
                let capped_end = requested_end.min(start + MAX_FILE_SOURCE_SLICE_LINES);
                let was_truncated =
                    capped_end < total && (end_arg.is_none() || capped_end < requested_end);
                (capped_end.max(start), was_truncated)
            };
            let mut numbered = String::new();
            for (i, line) in lines[start..end.max(start)].iter().enumerate() {
                let ln = start + i + 1;
                numbered.push_str(&format!("{ln}: {line}\n"));
            }
            let mut payload = json!({
                "file": file,
                "total_lines": total,
                "start_line": if total == 0 { 0 } else { start + 1 },
                "end_line": end,
                "truncated": truncated,
                "source": numbered,
            });
            if truncated {
                payload["hint"] = json!("Pass start_line/end_line to read remaining lines.");
            }
            ToolExecOutcome {
                summary: if truncated {
                    format!(
                        "Read {file} (lines {}-{end}/{total})",
                        if total == 0 { 0 } else { start + 1 }
                    )
                } else {
                    format!("Read {file} ({total} lines)")
                },
                result_json: encode_tool_json(&payload),
                is_error: false,
                undo_steps_added: 0,
            }
        }
        "list_elements" => {
            let kind = call
                .arguments
                .get("kind")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty());
            let file_filter = call
                .arguments
                .get("file")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let limit = call
                .arguments
                .get("limit")
                .and_then(Value::as_u64)
                .map(|n| (n as usize).clamp(1, MAX_ELEMENTS_LIMIT))
                .unwrap_or(DEFAULT_ELEMENTS_LIMIT);
            let offset = call
                .arguments
                .get("offset")
                .and_then(Value::as_u64)
                .map(|n| n as usize)
                .unwrap_or(0);
            let elements = collect_elements_json(app, kind.as_deref(), file_filter);
            let total = elements.len();
            let mut counts_by_kind: BTreeMap<String, usize> = BTreeMap::new();
            for el in &elements {
                if let Some(k) = el.get("kind").and_then(Value::as_str) {
                    *counts_by_kind.entry(k.to_string()).or_insert(0) += 1;
                }
            }
            let page: Vec<Value> = elements.into_iter().skip(offset).take(limit).collect();
            let returned = page.len();
            let truncated = offset + returned < total;
            let mut payload = json!({
                "total": total,
                "returned": returned,
                "offset": offset,
                "truncated": truncated,
                "counts_by_kind": counts_by_kind,
                "elements": page,
            });
            if truncated {
                payload["hint"] =
                    json!("Pass kind, file, offset, or limit to inspect additional elements.");
            }
            ToolExecOutcome {
                summary: if truncated {
                    format!("{returned}/{total} element(s)")
                } else {
                    format!("{total} element(s)")
                },
                result_json: encode_tool_json(&payload),
                is_error: false,
                undo_steps_added: 0,
            }
        }
        "get_diagnostics" => {
            let texts = app.collab.snapshot_texts();
            let file_filter = call
                .arguments
                .get("file")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let sev_filter = call
                .arguments
                .get("severity")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty() && s != "all");
            let limit = call
                .arguments
                .get("limit")
                .and_then(Value::as_u64)
                .map(|n| (n as usize).clamp(1, MAX_DIAGNOSTICS_LIMIT))
                .unwrap_or(DEFAULT_DIAGNOSTICS_LIMIT);
            let mut diags = diagnostics_json(app, &texts, file_filter);
            diags.sort_by_key(diag_severity_rank);
            let total = diags.len();
            let errs = diags.iter().filter(|d| d["severity"] == "error").count();
            let warns = diags.iter().filter(|d| d["severity"] == "warning").count();
            let infos = total.saturating_sub(errs + warns);
            let filtered: Vec<Value> = if let Some(ref sev) = sev_filter {
                diags
                    .into_iter()
                    .filter(|d| d.get("severity").and_then(Value::as_str) == Some(sev.as_str()))
                    .collect()
            } else {
                diags
            };
            let matched = filtered.len();
            let shown: Vec<Value> = filtered.into_iter().take(limit).collect();
            let returned = shown.len();
            let truncated = returned < matched;
            let mut payload = json!({
                "total": total,
                "errors": errs,
                "warnings": warns,
                "infos": infos,
                "returned": returned,
                "truncated": truncated,
                "diagnostics": shown,
            });
            if truncated {
                payload["hint"] =
                    json!("Pass severity (e.g. 'error'), file, or limit to narrow diagnostics.");
            }
            ToolExecOutcome {
                summary: format!("{total} diagnostic(s) ({errs} error, {warns} warn)"),
                result_json: encode_tool_json(&payload),
                is_error: false,
                undo_steps_added: 0,
            }
        }
        "verify_constraints" => {
            let texts = app.collab.snapshot_texts();
            let mut satisfied = 0usize;
            let mut violated = 0usize;
            let mut undecided = 0usize;
            let verdicts: Vec<Value> = app
                .graph
                .verdicts
                .iter()
                .map(|v| {
                    let (st, reason) = match &v.status {
                        VerificationStatus::Satisfied => {
                            satisfied += 1;
                            ("satisfied", None)
                        }
                        VerificationStatus::Violated => {
                            violated += 1;
                            ("violated", None)
                        }
                        VerificationStatus::Undecided(r) => {
                            undecided += 1;
                            ("undecided", Some(r.clone()))
                        }
                    };
                    let (line, col) = span_line_col(&texts, &v.span.file, v.span.start);
                    json!({
                        "name": v.name,
                        "context": v.context,
                        "status": st,
                        "reason": reason,
                        "file": v.span.file,
                        "line": line,
                        "column": col,
                    })
                })
                .collect();
            ToolExecOutcome {
                summary: format!("{satisfied} ok, {violated} violated, {undecided} undecided"),
                result_json: encode_tool_json(&json!({
                    "passed": violated == 0,
                    "satisfied": satisfied,
                    "violated": violated,
                    "undecided": undecided,
                    "verdicts": verdicts,
                })),
                is_error: false,
                undo_steps_added: 0,
            }
        }
        "apply_command" => exec_apply_command(app, &call.arguments),
        "edit_file" => exec_edit_file(app, &call.arguments),
        "create_file" => exec_create_file(app, &call.arguments),
        "format_file" => exec_format_file(app, &call.arguments),
        other => err_outcome(format!("Unknown tool '{other}'")),
    }
}

fn err_outcome(msg: String) -> ToolExecOutcome {
    ToolExecOutcome {
        summary: msg.clone(),
        result_json: encode_tool_json(&json!({ "error": msg })),
        is_error: true,
        undo_steps_added: 0,
    }
}

fn bounded_file_diagnostics(
    app: &SyssurApp,
    texts: &BTreeMap<String, String>,
    file: &str,
) -> (usize, Vec<Value>, bool) {
    let mut file_diags = diagnostics_json(app, texts, Some(file));
    file_diags.sort_by_key(diag_severity_rank);
    let errs = file_diags
        .iter()
        .filter(|d| d["severity"] == "error")
        .count();
    let truncated = file_diags.len() > MAX_MUTATION_DIAGNOSTICS;
    if truncated {
        file_diags.truncate(MAX_MUTATION_DIAGNOSTICS);
    }
    (errs, file_diags, truncated)
}

fn parse_command_value(val: Value) -> Result<SyssurCommand, String> {
    if let Value::Object(mut obj) = val {
        if let Some(Value::String(kind)) = obj.remove("kind") {
            if !obj.contains_key("package") {
                if let Some(pkg) = obj.remove("pkg") {
                    obj.insert("package".to_string(), pkg);
                }
            }
            let mut wrapped = serde_json::Map::new();
            wrapped.insert(kind, Value::Object(obj));
            return serde_json::from_value::<SyssurCommand>(Value::Object(wrapped))
                .map_err(|e| format!("Invalid SyssurCommand fields: {e}"));
        }
        return serde_json::from_value::<SyssurCommand>(Value::Object(obj))
            .map_err(|e| format!("Invalid SyssurCommand JSON: {e}"));
    }
    Err("Expected `command` object with `kind` field".to_string())
}

fn exec_apply_command(app: &mut SyssurApp, args: &Value) -> ToolExecOutcome {
    let cmd_val = args.get("command").cloned().unwrap_or_else(|| args.clone());
    let cmd = match parse_command_value(cmd_val) {
        Ok(c) => c,
        Err(e) => return err_outcome(e),
    };
    let file = cmd.target_file().to_string();
    let Some(doc) = app.collab.files.get(&file) else {
        return err_outcome(format!("File '{file}' is not open in workspace"));
    };
    let before = doc.text();
    let edit = match plan_text_edit(&cmd, &before) {
        Ok(e) => e,
        Err(e) => return err_outcome(format!("Command plan failed: {e}")),
    };
    let after = apply_text_edit(&before, &edit);
    let summary = cmd.summary();
    let changed = after != before;
    let mut undo_steps_added = 0;
    if changed {
        app.history.record(HistoryEntry::single(
            format!("AI: {summary}"),
            file.clone(),
            before,
            after.clone(),
        ));
        undo_steps_added = 1;
        app.apply_and_broadcast_text(&file, &after);
        app.status_line = format!("AI applied: {summary}");
    }
    let texts = app.collab.snapshot_texts();
    let (errs, file_diags, diags_truncated) = bounded_file_diagnostics(app, &texts, &file);
    let mut payload = json!({
        "applied": changed,
        "summary": summary,
        "file": file,
        "file_errors": errs,
        "diagnostics": file_diags,
    });
    if diags_truncated {
        payload["diagnostics_truncated"] = json!(true);
    }
    ToolExecOutcome {
        summary: format!("{summary} ({errs} error)"),
        result_json: encode_tool_json(&payload),
        is_error: false,
        undo_steps_added,
    }
}

fn exec_edit_file(app: &mut SyssurApp, args: &Value) -> ToolExecOutcome {
    let Some(file) = args.get("file").and_then(Value::as_str) else {
        return err_outcome("Missing required string argument `file`".to_string());
    };
    let Some(new_text) = args.get("new_text").and_then(Value::as_str) else {
        return err_outcome("Missing required string argument `new_text`".to_string());
    };
    let Some(doc) = app.collab.files.get(file) else {
        return err_outcome(format!("File '{file}' not found in workspace"));
    };
    let before = doc.text();
    let old_text = args
        .get("old_text")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    let after = if let Some(needle) = old_text {
        let count = before.match_indices(needle).count();
        if count == 0 {
            return err_outcome(format!(
                "`old_text` not found in '{file}'. Call get_file_source first to inspect exact text."
            ));
        }
        if count > 1 {
            return err_outcome(format!(
                "`old_text` matched {count} places in '{file}'. Provide more surrounding lines so it is unique."
            ));
        }
        before.replacen(needle, new_text, 1)
    } else {
        new_text.to_string()
    };

    let changed = after != before;
    let mut undo_steps_added = 0;
    if changed {
        app.history.record(HistoryEntry::single(
            format!("AI: edit {file}"),
            file.to_string(),
            before,
            after.clone(),
        ));
        undo_steps_added = 1;
        app.apply_and_broadcast_text(file, &after);
        app.active_file = file.to_string();
        app.status_line = format!("AI edited {file}");
    }
    let texts = app.collab.snapshot_texts();
    let (errs, file_diags, diags_truncated) = bounded_file_diagnostics(app, &texts, file);
    let mut payload = json!({
        "edited": changed,
        "file": file,
        "file_errors": errs,
        "diagnostics": file_diags,
    });
    if diags_truncated {
        payload["diagnostics_truncated"] = json!(true);
    }
    ToolExecOutcome {
        summary: format!("Edited {file} ({errs} error)"),
        result_json: encode_tool_json(&payload),
        is_error: false,
        undo_steps_added,
    }
}

fn exec_create_file(app: &mut SyssurApp, args: &Value) -> ToolExecOutcome {
    let Some(file_raw) = args.get("file").and_then(Value::as_str) else {
        return err_outcome("Missing required string argument `file`".to_string());
    };
    let file = file_raw.trim();
    if file.is_empty() || !(file.ends_with(".sysml") || file.ends_with(".kerml")) {
        return err_outcome("Filename must be non-empty and end with .sysml or .kerml".to_string());
    }
    if app.collab.files.contains_key(file) {
        return err_outcome(format!(
            "File '{file}' already exists. Use `edit_file` to modify it."
        ));
    }
    let Some(content) = args.get("content").and_then(Value::as_str) else {
        return err_outcome("Missing required string argument `content`".to_string());
    };

    if let Err(e) = app.collab.open_file(file, content) {
        return err_outcome(format!("Failed to create '{file}': {e}"));
    }
    app.history.record(HistoryEntry::single(
        format!("AI: create {file}"),
        file.to_string(),
        String::new(),
        content.to_string(),
    ));
    app.has_unsaved_changes = true;
    app.active_file = file.to_string();
    app.reparse_and_relayout();
    app.status_line = format!("AI created {file}");

    let texts = app.collab.snapshot_texts();
    let (errs, file_diags, diags_truncated) = bounded_file_diagnostics(app, &texts, file);
    let mut payload = json!({
        "created": true,
        "file": file,
        "file_errors": errs,
        "diagnostics": file_diags,
    });
    if diags_truncated {
        payload["diagnostics_truncated"] = json!(true);
    }
    ToolExecOutcome {
        summary: format!("Created {file} ({errs} error)"),
        result_json: encode_tool_json(&payload),
        is_error: false,
        undo_steps_added: 1,
    }
}

fn exec_format_file(app: &mut SyssurApp, args: &Value) -> ToolExecOutcome {
    let file = args
        .get("file")
        .and_then(Value::as_str)
        .unwrap_or(&app.active_file)
        .to_string();
    let Some(doc) = app.collab.files.get(&file) else {
        return err_outcome(format!("File '{file}' not found in workspace"));
    };
    let before = doc.text();
    let after = SysmlEngine::format_source(&before);
    let changed = after != before;
    let mut undo_steps_added = 0;
    if changed {
        app.history.record(HistoryEntry::single(
            format!("AI: format {file}"),
            file.clone(),
            before,
            after.clone(),
        ));
        undo_steps_added = 1;
        app.apply_and_broadcast_text(&file, &after);
        app.status_line = format!("AI formatted {file}");
    }
    ToolExecOutcome {
        summary: format!("Formatted {file}"),
        result_json: encode_tool_json(&json!({
            "formatted": changed,
            "file": file,
        })),
        is_error: false,
        undo_steps_added,
    }
}

fn collect_elements_json(
    app: &SyssurApp,
    filter: Option<&str>,
    file_filter: Option<&str>,
) -> Vec<Value> {
    let matches = |k: &str| filter.is_none_or(|f| f == k);
    let mut out = Vec::new();
    let g = &app.graph;

    if matches("package") {
        for p in g.packages.values().filter(|p| !p.is_library) {
            out.push(json!({
                "kind": "package",
                "id": p.id.as_str(),
                "name": p.name,
                "file": p.span.file,
            }));
        }
    }
    if matches("part_def") {
        for pd in g.part_defs.values() {
            out.push(json!({
                "kind": "part_def",
                "id": pd.id.as_str(),
                "name": pd.name,
                "file": pd.span.file,
                "specializes": pd.specializes.iter().map(|s| s.as_str()).collect::<Vec<_>>(),
                "ports": pd.ports.iter().map(|p| &p.name).collect::<Vec<_>>(),
                "parts": pd.parts.iter().map(|p| &p.name).collect::<Vec<_>>(),
            }));
        }
    }
    if matches("port_def") {
        for p in g.port_defs.values() {
            out.push(json!({
                "kind": "port_def",
                "id": p.id.as_str(),
                "name": p.name,
                "file": p.span.file,
            }));
        }
    }
    if matches("part") {
        for p in g.top_level_parts.values() {
            out.push(json!({
                "kind": "part",
                "id": p.id.as_str(),
                "name": p.name,
                "type_def": p.type_def.as_ref().map(|t| t.as_str()),
                "file": p.span.file,
            }));
        }
    }
    if matches("requirement") {
        for r in g.requirements.values() {
            out.push(json!({
                "kind": "requirement",
                "id": r.id.as_str(),
                "name": r.name,
                "short_id": r.short_id,
                "is_usage": r.is_usage,
                "file": r.span.file,
            }));
        }
    }
    if matches("action") {
        for a in g.actions.values() {
            out.push(json!({
                "kind": "action",
                "id": a.id.as_str(),
                "name": a.name,
                "is_def": a.is_def,
                "file": a.span.file,
            }));
        }
    }
    if matches("state") {
        for s in g.states.values() {
            out.push(json!({
                "kind": "state",
                "id": s.id.as_str(),
                "name": s.name,
                "is_def": s.is_def,
                "file": s.span.file,
            }));
        }
    }
    if matches("sequence") {
        for s in g.sequences.values() {
            out.push(json!({
                "kind": "sequence",
                "id": s.id.as_str(),
                "name": s.name,
                "is_def": s.is_def,
                "file": s.span.file,
            }));
        }
    }
    if matches("view") {
        for v in g.views.values() {
            out.push(json!({
                "kind": "view",
                "id": v.id.as_str(),
                "name": v.name,
                "is_usage": v.is_usage,
                "kind_variant": format!("{:?}", v.kind),
                "expose_patterns": v.expose_patterns,
                "file": v.span.file,
            }));
        }
    }
    if matches("connection") {
        for c in &g.connections {
            out.push(json!({
                "kind": "connection",
                "id": c.id.as_str(),
                "rel": format!("{:?}", c.kind),
                "source": c.source_path,
                "target": c.target_path,
                "owner": c.owner_scope.as_str(),
                "file": c.span.file,
            }));
        }
    }
    if matches("generic") {
        for el in g.generic_elements.values() {
            out.push(json!({
                "kind": format!("{:?}", el.kind),
                "id": el.id.as_str(),
                "name": el.name,
                "is_def": el.is_def,
                "file": el.span.file,
            }));
        }
    }
    if let Some(file) = file_filter {
        out.retain(|el| el.get("file").and_then(Value::as_str) == Some(file));
    }
    out
}

pub(crate) fn diagnostics_json(
    app: &SyssurApp,
    texts: &BTreeMap<String, String>,
    file_filter: Option<&str>,
) -> Vec<Value> {
    app.graph
        .diagnostics
        .iter()
        .filter(|d| file_filter.is_none_or(|f| d.span.file == f))
        .map(|d| {
            let sev = match d.severity {
                DiagnosticSeverity::Error => "error",
                DiagnosticSeverity::Warning => "warning",
                DiagnosticSeverity::Info => "info",
                DiagnosticSeverity::Hint => "hint",
            };
            let (line, col) = span_line_col(texts, &d.span.file, d.span.start);
            json!({
                "severity": sev,
                "rule": d.rule,
                "is_lint": d.is_lint,
                "file": d.span.file,
                "line": line,
                "column": col,
                "message": d.message,
            })
        })
        .collect()
}

fn span_line_col(
    texts: &BTreeMap<String, String>,
    file: &str,
    byte_offset: usize,
) -> (usize, usize) {
    let Some(src) = texts.get(file) else {
        return (1, 1);
    };
    let clamped = byte_offset.min(src.len());
    let prefix = &src.as_bytes()[..clamped];
    let line = prefix.iter().filter(|&&b| b == b'\n').count() + 1;
    let line_start = prefix
        .iter()
        .rposition(|&b| b == b'\n')
        .map(|i| i + 1)
        .unwrap_or(0);
    let col = clamped - line_start + 1;
    (line, col)
}
