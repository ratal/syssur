use super::config::{LlmConfig, LlmProviderPreset};
use super::protocol::LlmMessage;
use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;
use std::sync::Arc;

#[cfg(any(not(target_arch = "wasm32"), test))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CliInvocation {
    pub program: String,
    pub args: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CliAgentOutput {
    pub assistant_text: String,
    pub session_id: Option<String>,
    pub modified_files: Vec<(String, String)>,
    pub created_files: Vec<(String, String)>,
    pub stderr_note: Option<String>,
}

#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
#[derive(Clone, Debug)]
pub enum CliStreamEvent {
    Started {
        command_preview: String,
        mirror_dir: String,
    },
    StdoutLine(String),
    StderrLine(String),
    Finished(Result<CliAgentOutput, String>),
}

/// Builds a concise prompt instructing the CLI agent to work directly inside
/// the mirrored workspace directory without pausing for interactive confirmation.
pub fn build_cli_prompt(
    user_prompt: &str,
    context_summary: Option<&str>,
    file_names: &[String],
    history: &[LlmMessage],
    has_session: bool,
) -> String {
    let mut out = String::from(
        "You are Syssur AI working directly inside a SysML v2 workspace directory.\n\
         Proceed autonomously without asking clarifying questions: modify existing `.sysml`/`.kerml` files or create new `.sysml` files directly in this working directory when requested.\n\
         Preserve valid OMG SysML v2.0 syntax cleanly and briefly summarize what you created or updated.\n\n",
    );
    if !file_names.is_empty() {
        out.push_str("Workspace files:\n");
        for f in file_names {
            out.push_str("- ");
            out.push_str(f);
            out.push('\n');
        }
        out.push('\n');
    }
    if let Some(ctx) = context_summary.filter(|s| !s.trim().is_empty()) {
        out.push_str("[Live Workspace Context]\n");
        out.push_str(ctx);
        out.push_str("\n\n");
    }
    if !has_session && history.len() > 1 {
        let prior = &history[..history.len() - 1];
        let recent_start = prior.len().saturating_sub(6);
        out.push_str("[Recent Conversation]\n");
        for msg in &prior[recent_start..] {
            match msg {
                LlmMessage::User(t) => {
                    out.push_str("User: ");
                    out.push_str(t.trim());
                    out.push('\n');
                }
                LlmMessage::Assistant { text, .. } if !text.trim().is_empty() => {
                    out.push_str("Assistant: ");
                    out.push_str(text.trim());
                    out.push('\n');
                }
                _ => {}
            }
        }
        out.push('\n');
    }
    out.push_str("[User Request]\n");
    out.push_str(user_prompt.trim());
    out
}

#[cfg(any(not(target_arch = "wasm32"), test))]
pub fn build_cli_invocation(
    cfg: &LlmConfig,
    prompt: &str,
    mirror_dir: &str,
    session_id: Option<&str>,
) -> Result<CliInvocation, String> {
    if !cfg.preset.is_cli_agent() {
        return Err(format!(
            "{} is not a local CLI agent preset",
            cfg.preset.display_name()
        ));
    }
    let configured_program = {
        let custom = cfg.cli_command.trim();
        if !custom.is_empty() {
            custom.to_string()
        } else {
            cfg.preset
                .cli_binary_name()
                .ok_or_else(|| "Missing CLI binary name".to_string())?
                .to_string()
        }
    };
    let (program, mut args) = copilot_node_launcher(&configured_program);

    let model = cfg.model.trim();
    let extra: Vec<String> = cfg
        .cli_extra_args
        .split_whitespace()
        .map(str::to_string)
        .collect();

    match cfg.preset {
        LlmProviderPreset::AntigravityCli => {
            args.extend([
                "-p".to_string(),
                prompt.to_string(),
                "--output-format".to_string(),
                "stream-json".to_string(),
                "--mode".to_string(),
                "accept-edits".to_string(),
                "--dangerously-skip-permissions".to_string(),
            ]);
            if !model.is_empty() {
                args.push("--model".to_string());
                args.push(model.to_string());
            }
            if let Some(sid) = session_id.filter(|s| !s.trim().is_empty()) {
                args.push("--resume".to_string());
                args.push(sid.to_string());
            }
            args.extend(extra);
        }
        LlmProviderPreset::ClaudeCli => {
            args.extend([
                "-p".to_string(),
                prompt.to_string(),
                "--output-format".to_string(),
                "stream-json".to_string(),
                "--verbose".to_string(),
                "--permission-mode".to_string(),
                "acceptEdits".to_string(),
            ]);
            if !model.is_empty() {
                args.push("--model".to_string());
                args.push(model.to_string());
            }
            if let Some(sid) = session_id.filter(|s| !s.trim().is_empty()) {
                args.push("--resume".to_string());
                args.push(sid.to_string());
            }
            args.extend(extra);
        }
        LlmProviderPreset::GeminiCli => {
            args.extend([
                "-p".to_string(),
                prompt.to_string(),
                "--output-format".to_string(),
                "stream-json".to_string(),
                "--skip-trust".to_string(),
                "--yolo".to_string(),
            ]);
            if !model.is_empty() {
                args.push("-m".to_string());
                args.push(model.to_string());
            }
            args.extend(extra);
        }
        LlmProviderPreset::CodexCli => {
            args.extend([
                "exec".to_string(),
                "--full-auto".to_string(),
                "--skip-git-repo-check".to_string(),
                "--json".to_string(),
                "-C".to_string(),
                mirror_dir.to_string(),
            ]);
            if !model.is_empty() {
                args.push("-m".to_string());
                args.push(model.to_string());
            }
            args.extend(extra);
            args.push(prompt.to_string());
        }
        LlmProviderPreset::CopilotCli => {
            args.extend([
                "-p".to_string(),
                prompt.to_string(),
                "--output-format".to_string(),
                "json".to_string(),
                "--allow-all-tools".to_string(),
                "--add-dir".to_string(),
                mirror_dir.to_string(),
            ]);
            if !model.is_empty() {
                args.push("--model".to_string());
                args.push(model.to_string());
            }
            if let Some(sid) = session_id.filter(|s| !s.trim().is_empty()) {
                args.push("--resume".to_string());
                args.push(sid.to_string());
            }
            args.extend(extra);
        }
        LlmProviderPreset::OpenCodeCli => {
            args.push("run".to_string());
            if !model.is_empty() {
                args.push("-m".to_string());
                args.push(model.to_string());
            }
            args.extend(extra);
            args.push(prompt.to_string());
        }
        _ => unreachable!(),
    }

    Ok(CliInvocation { program, args })
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn copilot_node_launcher(configured_program: &str) -> (String, Vec<String>) {
    let path = std::path::Path::new(configured_program);
    if path.file_name().and_then(|name| name.to_str()) != Some("index.js") {
        return (configured_program.to_string(), Vec::new());
    }
    let Some(package) = path.parent() else {
        return (configured_program.to_string(), Vec::new());
    };
    let Some(scope) = package.parent() else {
        return (configured_program.to_string(), Vec::new());
    };
    let Some(node_modules) = scope.parent() else {
        return (configured_program.to_string(), Vec::new());
    };
    let Some(server) = node_modules.parent() else {
        return (configured_program.to_string(), Vec::new());
    };
    let node = server.join("node");
    if node.is_file() {
        (
            node.to_string_lossy().into_owned(),
            vec![configured_program.to_string()],
        )
    } else {
        (configured_program.to_string(), Vec::new())
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod invocation_tests {
    use super::copilot_node_launcher;

    #[test]
    fn copilot_embedded_index_uses_vs_code_server_node() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system time before Unix epoch")
            .as_nanos();
        let server = std::env::temp_dir().join(format!("syssur-copilot-node-{unique}"));
        let package = server
            .join("node_modules")
            .join("@github")
            .join("copilot-linux-x64");
        std::fs::create_dir_all(&package).expect("create package directory");
        let node = server.join("node");
        let launcher = package.join("index.js");
        std::fs::write(&node, "#!/bin/sh\n").expect("write node");
        std::fs::write(&launcher, "#!/usr/bin/env node\n").expect("write launcher");

        let (program, prefix) = copilot_node_launcher(launcher.to_str().unwrap());

        assert_eq!(program, node.to_string_lossy());
        assert_eq!(prefix, [launcher.to_string_lossy().to_string()]);

        std::fs::remove_dir_all(server).expect("remove test server");
    }
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn parse_json_object_tolerant(s: &str) -> Option<serde_json::Value> {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(s) {
        return Some(v);
    }
    let start = s.find('{')?;
    let end = s.rfind('}')?;
    (end >= start).then(|| serde_json::from_str::<serde_json::Value>(&s[start..=end]).ok())?
}

#[cfg(any(not(target_arch = "wasm32"), test))]
pub(crate) fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            for nc in chars.by_ref() {
                if ('@'..='~').contains(&nc) {
                    break;
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// Surfaces transient API retry/rate-limit notices from CLI stderr onto the live spinner.
pub fn parse_stderr_status(preset: LlmProviderPreset, line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    let name = preset.display_name();
    if lower.contains("status 503")
        || lower.contains("\"code\":503")
        || lower.contains("unavailable")
    {
        Some(format!("{name}: model busy (503 retrying...)"))
    } else if lower.contains("status 429")
        || lower.contains("\"code\":429")
        || lower.contains("resource_exhausted")
        || lower.contains("rate limit")
    {
        Some(format!("{name}: rate limited (429 retrying...)"))
    } else if lower.contains("retrying with backoff") {
        Some(format!("{name}: retrying with backoff..."))
    } else {
        None
    }
}

/// Converts a raw NDJSON stdout line from a CLI agent into a concise live status label.
pub fn parse_stream_line(preset: LlmProviderPreset, line: &str) -> Option<String> {
    let val = serde_json::from_str::<serde_json::Value>(line.trim()).ok()?;
    let ev_type = val.get("type").and_then(|v| v.as_str()).unwrap_or("");
    let name = preset.display_name();

    match preset {
        LlmProviderPreset::GeminiCli | LlmProviderPreset::AntigravityCli => match ev_type {
            "init" | "system" => {
                let model = val.get("model").and_then(|v| v.as_str()).unwrap_or("");
                if model.is_empty() {
                    Some(format!("{name}: initialized"))
                } else {
                    Some(format!("{name}: using {model}"))
                }
            }
            "tool_use" | "tool_call" => {
                let tool = val
                    .get("tool_name")
                    .or_else(|| val.get("name"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("tool");
                Some(format!("{name}: calling {tool}..."))
            }
            "tool_result" => {
                let status = val.get("status").and_then(|v| v.as_str()).unwrap_or("done");
                Some(format!("{name}: tool {status}"))
            }
            "assistant" => {
                let tool = val
                    .get("message")
                    .and_then(|m| m.get("content"))
                    .and_then(|c| c.as_array())
                    .and_then(|arr| {
                        arr.iter().find_map(|b| {
                            if b.get("type").and_then(|t| t.as_str()) == Some("tool_use") {
                                b.get("name").and_then(|n| n.as_str())
                            } else {
                                None
                            }
                        })
                    });
                match tool {
                    Some(t) => Some(format!("{name}: calling {t}...")),
                    None => Some(format!("{name}: writing response...")),
                }
            }
            "message" => {
                if val.get("role").and_then(|v| v.as_str()) == Some("assistant") {
                    Some(format!("{name}: writing response..."))
                } else {
                    None
                }
            }
            "error" => {
                let msg = val
                    .get("message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("error");
                Some(format!("{name}: error ({msg})"))
            }
            "result" => Some(format!("{name}: finalizing...")),
            _ => None,
        },
        LlmProviderPreset::ClaudeCli => match ev_type {
            "system" => Some(format!("{name}: initialized")),
            "assistant" => {
                let tool = val
                    .get("message")
                    .and_then(|m| m.get("content"))
                    .and_then(|c| c.as_array())
                    .and_then(|arr| {
                        arr.iter().find_map(|b| {
                            if b.get("type").and_then(|t| t.as_str()) == Some("tool_use") {
                                b.get("name").and_then(|n| n.as_str())
                            } else {
                                None
                            }
                        })
                    });
                match tool {
                    Some(t) => Some(format!("{name}: calling {t}...")),
                    None => Some(format!("{name}: responding...")),
                }
            }
            "result" => Some(format!("{name}: finalizing...")),
            _ => None,
        },
        LlmProviderPreset::CodexCli => match ev_type {
            "thread.started" => Some(format!("{name}: started")),
            "item.started" => Some(format!("{name}: running step...")),
            "item.completed" => Some(format!("{name}: completed step")),
            _ => None,
        },
        LlmProviderPreset::CopilotCli => {
            let data = val.get("data");
            match ev_type {
                "session.start" => {
                    let model = data
                        .and_then(|d| d.get("selectedModel").or_else(|| d.get("model")))
                        .or_else(|| val.get("model"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    if model.is_empty() {
                        Some(format!("{name}: initialized"))
                    } else {
                        Some(format!("{name}: using {model}"))
                    }
                }
                "session.model_change" => {
                    let model = data
                        .and_then(|d| d.get("newModel").or_else(|| d.get("model")))
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    (!model.is_empty()).then(|| format!("{name}: using {model}"))
                }
                "assistant.turn_start" => Some(format!("{name}: thinking...")),
                "assistant.message" | "assistant.message_delta" => {
                    Some(format!("{name}: writing response..."))
                }
                "tool.execution_start" => {
                    let tool = data
                        .and_then(|d| d.get("toolName").or_else(|| d.get("name")))
                        .or_else(|| val.get("toolName").or_else(|| val.get("name")))
                        .and_then(|v| v.as_str())
                        .unwrap_or("tool");
                    Some(format!("{name}: calling {tool}..."))
                }
                "tool.execution_complete" => {
                    let failed = data
                        .and_then(|d| d.get("success"))
                        .and_then(|v| v.as_bool())
                        == Some(false);
                    if failed {
                        Some(format!("{name}: tool failed"))
                    } else {
                        Some(format!("{name}: tool done"))
                    }
                }
                "subagent.started" => Some(format!("{name}: running subagent...")),
                "session.task_complete" | "session.shutdown" => {
                    Some(format!("{name}: finalizing..."))
                }
                "error" | "session.error" => {
                    let msg = data
                        .and_then(|d| d.get("message"))
                        .or_else(|| val.get("message"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("error");
                    Some(format!("{name}: error ({msg})"))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// Parses stdout emitted by Claude Code, Gemini CLI, Codex CLI, GitHub Copilot CLI, or OpenCode CLI
/// into `(assistant_text, optional_session_id)`. Supports both single-object JSON and NDJSON `stream-json`.
#[cfg(any(not(target_arch = "wasm32"), test))]
pub fn parse_cli_stdout(preset: LlmProviderPreset, stdout: &str) -> (String, Option<String>) {
    let trimmed = stdout.trim();
    if trimmed.is_empty() {
        return (String::new(), None);
    }

    match preset {
        LlmProviderPreset::ClaudeCli | LlmProviderPreset::AntigravityCli => {
            if let Some(val) = parse_json_object_tolerant(trimmed) {
                let text = val
                    .get("result")
                    .and_then(|v| v.as_str())
                    .or_else(|| val.get("response").and_then(|v| v.as_str()))
                    .or_else(|| val.get("text").and_then(|v| v.as_str()))
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let sid = val
                    .get("session_id")
                    .or_else(|| val.get("conversation_id"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
                if !text.is_empty() {
                    return (text, sid);
                }
            }

            // NDJSON stream-json fallback
            let mut sid: Option<String> = None;
            let mut result_text: Option<String> = None;
            let mut msg_parts = Vec::new();
            for line in trimmed.lines() {
                let Ok(val) = serde_json::from_str::<serde_json::Value>(line.trim()) else {
                    continue;
                };
                if sid.is_none() {
                    sid = val
                        .get("session_id")
                        .or_else(|| val.get("conversation_id"))
                        .and_then(|v| v.as_str())
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty());
                }
                match val.get("type").and_then(|v| v.as_str()) {
                    Some("assistant") => {
                        if let Some(arr) = val
                            .get("message")
                            .and_then(|m| m.get("content"))
                            .and_then(|c| c.as_array())
                        {
                            for blk in arr {
                                if blk.get("type").and_then(|t| t.as_str()) == Some("text") {
                                    if let Some(t) = blk.get("text").and_then(|t| t.as_str()) {
                                        if !t.trim().is_empty() {
                                            msg_parts.push(t.trim().to_string());
                                        }
                                    }
                                }
                            }
                        }
                    }
                    Some("message")
                        if val.get("role").and_then(|v| v.as_str()) == Some("assistant") =>
                    {
                        if let Some(t) = val.get("content").and_then(|v| v.as_str()) {
                            if !t.trim().is_empty() {
                                msg_parts.push(t.trim().to_string());
                            }
                        }
                    }
                    Some("result") => {
                        if let Some(r) = val
                            .get("result")
                            .or_else(|| val.get("response"))
                            .and_then(|v| v.as_str())
                        {
                            if !r.trim().is_empty() {
                                result_text = Some(r.trim().to_string());
                            }
                        }
                    }
                    _ => {}
                }
            }
            if let Some(res) = result_text {
                return (res, sid);
            }
            if !msg_parts.is_empty() {
                return (msg_parts.join("\n\n"), sid);
            }
            (trimmed.to_string(), sid)
        }
        LlmProviderPreset::GeminiCli => {
            if let Some(val) = parse_json_object_tolerant(trimmed) {
                let text = val
                    .get("response")
                    .and_then(|v| v.as_str())
                    .or_else(|| val.get("result").and_then(|v| v.as_str()))
                    .or_else(|| val.get("text").and_then(|v| v.as_str()))
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let sid = val
                    .get("session_id")
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
                if !text.is_empty() {
                    return (text, sid);
                }
            }

            // NDJSON stream-json parsing (`init`, `message`, `tool_use`, `tool_result`, `error`, `result`)
            let mut sid: Option<String> = None;
            let mut streamed = String::new();
            let mut errors = Vec::new();
            for line in trimmed.lines() {
                let Ok(val) = serde_json::from_str::<serde_json::Value>(line.trim()) else {
                    continue;
                };
                if sid.is_none() {
                    sid = val
                        .get("session_id")
                        .and_then(|v| v.as_str())
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty());
                }
                match val.get("type").and_then(|v| v.as_str()) {
                    Some("message")
                        if val.get("role").and_then(|v| v.as_str()) == Some("assistant") =>
                    {
                        if let Some(chunk) = val.get("content").and_then(|v| v.as_str()) {
                            let is_delta =
                                val.get("delta").and_then(|v| v.as_bool()).unwrap_or(false);
                            if is_delta {
                                streamed.push_str(chunk);
                            } else if !chunk.trim().is_empty() {
                                if !streamed.is_empty() {
                                    streamed.push('\n');
                                }
                                streamed.push_str(chunk.trim());
                            }
                        }
                    }
                    Some("error") => {
                        if let Some(msg) = val.get("message").and_then(|v| v.as_str()) {
                            errors.push(msg.trim().to_string());
                        }
                    }
                    _ => {}
                }
            }
            let final_text = streamed.trim().to_string();
            if !final_text.is_empty() {
                return (final_text, sid);
            }
            if !errors.is_empty() {
                return (errors.join("\n"), sid);
            }
            (trimmed.to_string(), sid)
        }
        LlmProviderPreset::CodexCli => {
            let mut texts = Vec::new();
            let mut thread_id = None;
            for line in trimmed.lines() {
                let Ok(val) = serde_json::from_str::<serde_json::Value>(line.trim()) else {
                    continue;
                };
                if thread_id.is_none() {
                    thread_id = val
                        .get("thread_id")
                        .and_then(|v| v.as_str())
                        .map(str::to_string);
                }
                if let Some(item) = val.get("item") {
                    let is_agent_msg = item.get("type").and_then(|v| v.as_str())
                        == Some("agent_message")
                        || val.get("type").and_then(|v| v.as_str()) == Some("item.completed");
                    if is_agent_msg {
                        if let Some(t) = item.get("text").and_then(|v| v.as_str()) {
                            if !t.trim().is_empty() {
                                texts.push(t.trim().to_string());
                            }
                        }
                    }
                } else if let Some(msg) = val.get("message").and_then(|v| v.as_str()) {
                    if !msg.trim().is_empty() {
                        texts.push(msg.trim().to_string());
                    }
                }
            }
            if texts.is_empty() {
                (trimmed.to_string(), thread_id)
            } else {
                (texts.join("\n\n"), thread_id)
            }
        }
        LlmProviderPreset::CopilotCli => {
            let mut sid: Option<String> = None;
            let mut msg_parts: Vec<String> = Vec::new();
            let mut delta_stream = String::new();
            let mut task_summary: Option<String> = None;
            let mut errors: Vec<String> = Vec::new();

            for line in trimmed.lines() {
                let Ok(val) = serde_json::from_str::<serde_json::Value>(line.trim()) else {
                    continue;
                };
                let data = val.get("data");
                if sid.is_none() {
                    sid = data
                        .and_then(|d| d.get("sessionId").or_else(|| d.get("session_id")))
                        .or_else(|| val.get("sessionId").or_else(|| val.get("session_id")))
                        .and_then(|v| v.as_str())
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty());
                }
                match val.get("type").and_then(|v| v.as_str()) {
                    Some("assistant.message") => {
                        if let Some(t) = data
                            .and_then(|d| d.get("content").or_else(|| d.get("text")))
                            .or_else(|| val.get("content"))
                            .and_then(|v| v.as_str())
                        {
                            let cleaned = t.trim();
                            if !cleaned.is_empty() {
                                msg_parts.push(cleaned.to_string());
                            }
                        }
                    }
                    Some("assistant.message_delta") => {
                        if let Some(chunk) = data
                            .and_then(|d| d.get("deltaContent").or_else(|| d.get("delta")))
                            .and_then(|v| v.as_str())
                        {
                            delta_stream.push_str(chunk);
                        }
                    }
                    Some("session.task_complete") => {
                        if let Some(s) = data
                            .and_then(|d| d.get("summary").or_else(|| d.get("result")))
                            .and_then(|v| v.as_str())
                        {
                            let cleaned = s.trim();
                            if !cleaned.is_empty() {
                                task_summary = Some(cleaned.to_string());
                            }
                        }
                    }
                    Some("error" | "session.error") => {
                        if let Some(msg) = data
                            .and_then(|d| d.get("message"))
                            .or_else(|| val.get("message"))
                            .and_then(|v| v.as_str())
                        {
                            let cleaned = msg.trim();
                            if !cleaned.is_empty() {
                                errors.push(cleaned.to_string());
                            }
                        }
                    }
                    _ => {}
                }
            }

            if !msg_parts.is_empty() {
                (msg_parts.join("\n\n"), sid)
            } else if !delta_stream.trim().is_empty() {
                (delta_stream.trim().to_string(), sid)
            } else if let Some(summary) = task_summary {
                (summary, sid)
            } else if !errors.is_empty() {
                (errors.join("\n"), sid)
            } else {
                (trimmed.to_string(), sid)
            }
        }
        _ => (trimmed.to_string(), None),
    }
}

/// A `(path, content)` entry in a workspace file snapshot.
#[cfg(any(not(target_arch = "wasm32"), test))]
pub type WorkspaceFileEntry = (String, String);

/// `(modified_files, created_files)` between two workspace snapshots.
#[cfg(any(not(target_arch = "wasm32"), test))]
pub type WorkspaceFileDiff = (Vec<WorkspaceFileEntry>, Vec<WorkspaceFileEntry>);

/// Computes `(modified_files, created_files)` for `.sysml` and `.kerml` files only.
#[cfg(any(not(target_arch = "wasm32"), test))]
pub fn diff_workspace_files(
    before: &BTreeMap<String, String>,
    after: &BTreeMap<String, String>,
) -> WorkspaceFileDiff {
    let mut modified = Vec::new();
    let mut created = Vec::new();
    for (name, new_content) in after {
        if !(name.ends_with(".sysml") || name.ends_with(".kerml")) {
            continue;
        }
        match before.get(name) {
            Some(old_content) if old_content != new_content => {
                modified.push((name.clone(), new_content.clone()));
            }
            None => {
                created.push((name.clone(), new_content.clone()));
            }
            _ => {}
        }
    }
    (modified, created)
}

#[cfg(not(target_arch = "wasm32"))]
static TEMP_DIR_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

#[cfg(not(target_arch = "wasm32"))]
pub fn spawn_cli_turn(
    cfg: LlmConfig,
    prompt: String,
    files: BTreeMap<String, String>,
    session_id: Option<String>,
    cancel_flag: Arc<AtomicBool>,
    ctx: egui::Context,
) -> mpsc::Receiver<CliStreamEvent> {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let seq = TEMP_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let mirror_dir =
            std::env::temp_dir().join(format!("syssur-cli-agent-{}-{seq}", std::process::id()));

        let result = (|| -> Result<CliAgentOutput, String> {
            std::fs::create_dir_all(&mirror_dir)
                .map_err(|e| format!("Failed to create agent temp dir: {e}"))?;

            for (rel, content) in &files {
                let rel_path = std::path::Path::new(rel);
                if rel_path.is_absolute()
                    || rel_path
                        .components()
                        .any(|c| matches!(c, std::path::Component::ParentDir))
                {
                    continue;
                }
                let target = mirror_dir.join(rel_path);
                if let Some(parent) = target.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|e| format!("Failed to create mirror subdir: {e}"))?;
                }
                std::fs::write(&target, content)
                    .map_err(|e| format!("Failed to mirror file '{rel}': {e}"))?;
            }

            let mirror_str = mirror_dir.to_string_lossy().into_owned();
            let inv = build_cli_invocation(&cfg, &prompt, &mirror_str, session_id.as_deref())?;
            let command_preview = format!("{} <prompt> ({} args)", inv.program, inv.args.len());
            let _ = tx.send(CliStreamEvent::Started {
                command_preview,
                mirror_dir: mirror_str,
            });
            ctx.request_repaint();

            let mut child = Command::new(&inv.program)
                .args(&inv.args)
                .current_dir(&mirror_dir)
                .env("NO_COLOR", "1")
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|e| {
                    format!(
                        "Failed to launch CLI agent '{}' ({e}). Check its path in Settings -> AI Assistant.",
                        inv.program
                    )
                })?;

            // Stream stdout/stderr line-by-line so the UI shows live progress & debug output.
            let stdout_handle = child.stdout.take().map(|pipe| {
                let tx_out = tx.clone();
                let ctx_out = ctx.clone();
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(pipe);
                    let mut full = String::new();
                    let mut line = String::new();
                    while let Ok(n) = reader.read_line(&mut line) {
                        if n == 0 {
                            break;
                        }
                        let clean = strip_ansi(line.trim_end_matches(&['\r', '\n'][..]));
                        full.push_str(&clean);
                        full.push('\n');
                        if !clean.trim().is_empty() {
                            let _ = tx_out.send(CliStreamEvent::StdoutLine(clean));
                            ctx_out.request_repaint();
                        }
                        line.clear();
                    }
                    full
                })
            });
            let stderr_handle = child.stderr.take().map(|pipe| {
                let tx_err = tx.clone();
                let ctx_err = ctx.clone();
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(pipe);
                    let mut full = String::new();
                    let mut line = String::new();
                    while let Ok(n) = reader.read_line(&mut line) {
                        if n == 0 {
                            break;
                        }
                        let clean = strip_ansi(line.trim_end_matches(&['\r', '\n'][..]));
                        full.push_str(&clean);
                        full.push('\n');
                        if !clean.trim().is_empty() {
                            let _ = tx_err.send(CliStreamEvent::StderrLine(clean));
                            ctx_err.request_repaint();
                        }
                        line.clear();
                    }
                    full
                })
            });

            let status = loop {
                if cancel_flag.load(Ordering::Relaxed) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("Cancelled by user.".to_string());
                }
                match child.try_wait() {
                    Ok(Some(st)) => break st,
                    Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                    Err(e) => return Err(format!("Failed waiting for CLI agent: {e}")),
                }
            };

            let stdout_str = stdout_handle
                .and_then(|h| h.join().ok())
                .unwrap_or_default();
            let stderr_str = stderr_handle
                .and_then(|h| h.join().ok())
                .unwrap_or_default();

            let mut after = BTreeMap::new();
            collect_sysml_files(&mirror_dir, &mirror_dir, &mut after);
            let (modified_files, created_files) = diff_workspace_files(&files, &after);

            if !status.success()
                && stdout_str.trim().is_empty()
                && modified_files.is_empty()
                && created_files.is_empty()
            {
                let cleaned = strip_ansi(stderr_str.trim());
                let err_preview: String = cleaned.trim().chars().take(400).collect();
                return Err(format!(
                    "{} exited with {status}{}",
                    cfg.preset.display_name(),
                    if err_preview.is_empty() {
                        String::new()
                    } else {
                        format!(": {err_preview}")
                    }
                ));
            }

            let (mut assistant_text, next_sid) = parse_cli_stdout(cfg.preset, &stdout_str);
            if assistant_text.is_empty()
                && (!modified_files.is_empty() || !created_files.is_empty())
            {
                assistant_text = format!(
                    "Applied {} modification(s) and {} new file(s).",
                    modified_files.len(),
                    created_files.len()
                );
            }
            let stderr_note = if !status.success() && !stderr_str.trim().is_empty() {
                let cleaned = strip_ansi(stderr_str.trim());
                Some(cleaned.trim().chars().take(300).collect())
            } else {
                None
            };

            Ok(CliAgentOutput {
                assistant_text,
                session_id: next_sid.or(session_id),
                modified_files,
                created_files,
                stderr_note,
            })
        })();

        let _ = std::fs::remove_dir_all(&mirror_dir);
        let _ = tx.send(CliStreamEvent::Finished(result));
        ctx.request_repaint();
    });
    rx
}

#[cfg(target_arch = "wasm32")]
pub fn spawn_cli_turn(
    _cfg: LlmConfig,
    _prompt: String,
    _files: BTreeMap<String, String>,
    _session_id: Option<String>,
    _cancel_flag: Arc<AtomicBool>,
    _ctx: egui::Context,
) -> mpsc::Receiver<CliStreamEvent> {
    let (tx, rx) = mpsc::channel();
    let _ = tx.send(CliStreamEvent::Finished(Err(
        "CLI agent backends are only available in the native desktop app. Select an HTTP provider in Settings -> AI Assistant."
            .to_string(),
    )));
    rx
}

#[cfg(not(target_arch = "wasm32"))]
fn collect_sysml_files(
    root: &std::path::Path,
    dir: &std::path::Path,
    out: &mut BTreeMap<String, String>,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if entry.file_name() == ".git" {
                continue;
            }
            collect_sysml_files(root, &path, out);
        } else if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            if ext == "sysml" || ext == "kerml" {
                if let (Ok(rel), Ok(text)) =
                    (path.strip_prefix(root), std::fs::read_to_string(&path))
                {
                    out.insert(rel.to_string_lossy().replace('\\', "/"), text);
                }
            }
        }
    }
}
