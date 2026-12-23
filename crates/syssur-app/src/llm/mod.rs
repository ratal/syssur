pub mod cli_agent;
pub mod config;
pub mod detect;
pub mod protocol;
pub mod tools;
pub mod ui;

#[cfg(test)]
mod tests;

use self::cli_agent::{
    build_cli_prompt, parse_stderr_status, parse_stream_line, spawn_cli_turn, CliAgentOutput,
    CliStreamEvent,
};
use self::config::{LlmConfig, LlmProviderPreset, WireProtocol};
use self::detect::{
    apply_detected_backend, pick_preferred_backend, spawn_detection, DetectedBackend,
};
use self::protocol::{
    build_http_request, build_list_models_request, parse_http_response, parse_list_models_response,
    LlmMessage,
};
use self::tools::{
    build_live_context_summary, build_system_prompt, diagnostics_json, execute_tool_call,
    sysml_tool_specs,
};
use crate::app::{SettingsTab, SyssurApp};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use syssur_cmd::HistoryEntry;

const MAX_LIVE_CLI_LOG_LINES: usize = 200;

fn wire_history_budget_chars(cfg: &LlmConfig) -> usize {
    if cfg.preset == LlmProviderPreset::Ollama {
        if cfg.ollama_num_ctx > 0 {
            let num_ctx = cfg.ollama_num_ctx.clamp(2048, 1_048_576) as usize;
            (num_ctx * 9 / 4).max(12_000)
        } else {
            48_000
        }
    } else {
        160_000
    }
}

fn estimate_message_chars(msg: &LlmMessage) -> usize {
    match msg {
        LlmMessage::User(t) => t.chars().count(),
        LlmMessage::Assistant { text, tool_calls } => {
            text.chars().count()
                + tool_calls
                    .iter()
                    .map(|tc| tc.name.len() + tc.arguments.to_string().len() + 24)
                    .sum::<usize>()
        }
        LlmMessage::ToolResult { name, content, .. } => name.len() + content.chars().count() + 16,
    }
}

pub(crate) fn compact_wire_messages_for_budget(
    messages: &mut Vec<LlmMessage>,
    max_chars: usize,
    aggressive_current_turn: bool,
) -> bool {
    let mut changed = false;
    let last_user_idx = messages
        .iter()
        .rposition(|m| matches!(m, LlmMessage::User(_)))
        .unwrap_or(0);

    // Pass 1: compact stale ToolResults from prior user turns.
    for (idx, msg) in messages.iter_mut().enumerate() {
        if idx >= last_user_idx {
            break;
        }
        if let LlmMessage::ToolResult { name, content, .. } = msg {
            let orig_len = content.chars().count();
            if orig_len > 1_200 {
                *content = format!(
                    "[Compacted previous `{name}` output ({orig_len} chars); call `{name}` again if needed.]"
                );
                changed = true;
            }
        }
    }

    // Pass 2: if still over budget (or recovering from a context error), trim large ToolResults.
    let mut total_chars: usize = messages.iter().map(estimate_message_chars).sum();
    if aggressive_current_turn || total_chars > max_chars {
        let keep_limit = if aggressive_current_turn { 800 } else { 2_400 };
        for msg in messages.iter_mut() {
            if let LlmMessage::ToolResult { name, content, .. } = msg {
                let orig_len = content.chars().count();
                if orig_len > keep_limit {
                    let prefix = tools::truncate_utf8_chars(content, keep_limit);
                    *content = format!(
                        "{prefix}\n[Truncated `{name}` output from {orig_len} chars to fit context window.]"
                    );
                    changed = true;
                }
            }
        }
        total_chars = messages.iter().map(estimate_message_chars).sum();
    }

    // Pass 3: drop oldest complete user turns without ever leaving an orphaned ToolResult.
    while total_chars > max_chars {
        let Some(next_user_idx) = messages
            .iter()
            .enumerate()
            .skip(1)
            .find_map(|(i, m)| matches!(m, LlmMessage::User(_)).then_some(i))
        else {
            break;
        };
        messages.drain(..next_user_idx);
        changed = true;
        total_chars = messages.iter().map(estimate_message_chars).sum();
    }

    changed
}

pub(crate) fn is_context_length_error(status: u16, err: &str) -> bool {
    if !matches!(status, 400 | 413) {
        return false;
    }
    let lower = err.to_ascii_lowercase();
    [
        "context length",
        "context_length",
        "maximum context",
        "too many tokens",
        "prompt is longer",
        "context window",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatEntry {
    User(String),
    Assistant(String),
    ToolActivity {
        name: String,
        summary: String,
        output: String,
        is_error: bool,
    },
    Error(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LlmUiAction {
    SendPrompt(String),
    Cancel,
    ClearChat,
    UndoLastTurn,
    SaveConfig,
    OpenSettings,
    RescanBackends,
    FetchModels,
}

type HttpFetchResult = Result<(u16, String), String>;
type ModelsFetchResult = (LlmProviderPreset, Result<Vec<String>, String>);

pub struct LlmAssistantState {
    pub config: LlmConfig,
    pub has_saved_config: bool,
    pub user_modified_config: bool,
    pub show_api_key: bool,
    pub include_context: bool,
    pub prompt_draft: String,
    pub chat_log: Vec<ChatEntry>,
    pub wire_messages: Vec<LlmMessage>,
    pub last_turn_undo_steps: usize,
    pub current_turn_undo_steps: usize,
    pub step_count: usize,
    pub status_hint: Option<String>,
    pub live_cli_log: Vec<String>,
    pub cli_started_at: Option<f64>,
    pub detected_backends: Vec<DetectedBackend>,
    pub detection_started: bool,
    pub detection_in_progress: bool,
    pub fetched_http_models: BTreeMap<LlmProviderPreset, Vec<String>>,
    pub models_fetch_in_progress: bool,
    pub models_fetch_error: Option<String>,
    pub cli_session_id: Option<String>,
    detect_rx: Option<mpsc::Receiver<Vec<DetectedBackend>>>,
    models_rx: Option<mpsc::Receiver<ModelsFetchResult>>,
    in_flight: Option<(u64, mpsc::Receiver<HttpFetchResult>)>,
    in_flight_cli: Option<(u64, mpsc::Receiver<CliStreamEvent>, Arc<AtomicBool>)>,
    /// `(request_id, gen)` when a turn is in flight over the VS Code `vscode.lm` bridge.
    pub vscode_in_flight_req: Option<(u64, u64)>,
    next_gen: u64,
}

impl Default for LlmAssistantState {
    fn default() -> Self {
        Self::new_with_source(LlmConfig::default(), false)
    }
}

impl LlmAssistantState {
    pub fn load() -> Self {
        let (cfg, has_saved) = LlmConfig::load_with_source();
        Self::new_with_source(cfg, has_saved)
    }

    pub fn new_with_source(config: LlmConfig, has_saved_config: bool) -> Self {
        Self {
            config,
            has_saved_config,
            user_modified_config: false,
            show_api_key: false,
            include_context: true,
            prompt_draft: String::new(),
            chat_log: Vec::new(),
            wire_messages: Vec::new(),
            last_turn_undo_steps: 0,
            current_turn_undo_steps: 0,
            step_count: 0,
            status_hint: None,
            live_cli_log: Vec::new(),
            cli_started_at: None,
            detected_backends: Vec::new(),
            detection_started: false,
            detection_in_progress: false,
            fetched_http_models: BTreeMap::new(),
            models_fetch_in_progress: false,
            models_fetch_error: None,
            cli_session_id: None,
            detect_rx: None,
            models_rx: None,
            in_flight: None,
            in_flight_cli: None,
            vscode_in_flight_req: None,
            next_gen: 0,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.in_flight.is_some()
            || self.in_flight_cli.is_some()
            || self.vscode_in_flight_req.is_some()
    }

    pub fn available_models_for(&self, preset: LlmProviderPreset) -> &[String] {
        if let Some(fetched) = self.fetched_http_models.get(&preset) {
            if !fetched.is_empty() {
                return fetched.as_slice();
            }
        }
        self.detected_backends
            .iter()
            .find(|b| b.preset == preset)
            .map(|b| b.models.as_slice())
            .unwrap_or(&[])
    }

    pub fn push_cli_log_line(&mut self, line: String) {
        if self.live_cli_log.len() >= MAX_LIVE_CLI_LOG_LINES {
            self.live_cli_log.remove(0);
        }
        self.live_cli_log.push(line);
    }

    fn flush_cli_debug_log_entry(&mut self, summary: &str, is_error: bool) {
        if self.live_cli_log.is_empty() {
            return;
        }
        let output = self.live_cli_log.join("\n");
        self.chat_log.push(ChatEntry::ToolActivity {
            name: "cli_debug_log".to_string(),
            summary: summary.to_string(),
            output,
            is_error,
        });
    }

    pub fn clear_chat(&mut self) {
        if let Some((_, _, cancel)) = self.in_flight_cli.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        if let Some((request_id, _)) = self.vscode_in_flight_req.take() {
            let _ = crate::vscode::post_to_host(&crate::vscode::AppToHostMessage::LmCancel {
                request_id,
            });
        }
        self.in_flight = None;
        self.next_gen = self.next_gen.wrapping_add(1);
        self.chat_log.clear();
        self.wire_messages.clear();
        self.cli_session_id = None;
        self.last_turn_undo_steps = 0;
        self.current_turn_undo_steps = 0;
        self.step_count = 0;
        self.status_hint = None;
        self.live_cli_log.clear();
        self.cli_started_at = None;
    }

    fn finish_turn(&mut self) {
        self.in_flight = None;
        self.in_flight_cli = None;
        self.vscode_in_flight_req = None;
        if self.current_turn_undo_steps > 0 {
            self.last_turn_undo_steps = self.current_turn_undo_steps;
        }
        self.current_turn_undo_steps = 0;
        self.status_hint = None;
        self.live_cli_log.clear();
        self.cli_started_at = None;
    }
}

impl SyssurApp {
    pub(crate) fn trigger_llm_detection(&mut self, ctx: &egui::Context) {
        self.llm.detection_started = true;
        self.llm.detection_in_progress = true;
        self.llm.models_fetch_error = None;
        self.llm.detect_rx = Some(spawn_detection(ctx.clone()));
    }

    pub(crate) fn trigger_fetch_models(&mut self, ctx: &egui::Context) {
        let preset = self.llm.config.preset;
        if preset == LlmProviderPreset::VsCodeCopilot {
            self.llm.models_fetch_error = None;
            let request_id = crate::vscode::next_request_id();
            self.llm.models_fetch_in_progress = true;
            if let Err(err) =
                crate::vscode::post_to_host(&crate::vscode::AppToHostMessage::LmListModels {
                    request_id,
                })
            {
                self.llm.models_fetch_in_progress = false;
                self.llm.models_fetch_error = Some(err);
            }
            return;
        }
        if preset.is_cli_agent()
            || matches!(
                preset,
                LlmProviderPreset::Ollama | LlmProviderPreset::LmStudio
            )
        {
            self.llm.models_fetch_in_progress = true;
            self.trigger_llm_detection(ctx);
            return;
        }
        self.llm.models_fetch_error = None;
        let request = match build_list_models_request(&self.llm.config) {
            Ok(req) => req,
            Err(err) => {
                self.llm.models_fetch_error = Some(err);
                return;
            }
        };
        self.llm.models_fetch_in_progress = true;
        let protocol = preset.protocol();
        let (tx, rx) = mpsc::channel();
        self.llm.models_rx = Some(rx);
        let ctx_clone = ctx.clone();

        ehttp::fetch(request, move |result| {
            let parsed = match result {
                Ok(resp) => {
                    let body = String::from_utf8_lossy(&resp.bytes);
                    parse_list_models_response(protocol, resp.status, &body)
                }
                Err(err) => Err(format!("Failed to list models: {err}")),
            };
            let _ = tx.send((preset, parsed));
            ctx_clone.request_repaint();
        });
    }

    pub(crate) fn start_llm_prompt(&mut self, prompt: String, ctx: &egui::Context) {
        let trimmed = prompt.trim().to_string();
        if trimmed.is_empty() || self.llm.is_busy() {
            return;
        }
        self.llm.chat_log.push(ChatEntry::User(trimmed.clone()));
        let wire_user = if self.llm.include_context {
            let summary = build_live_context_summary(self);
            format!("[Workspace Context]\n{summary}\n\n[User Request]\n{trimmed}")
        } else {
            trimmed
        };
        self.llm.wire_messages.push(LlmMessage::User(wire_user));
        self.llm.step_count = 0;
        self.llm.current_turn_undo_steps = 0;
        self.dispatch_llm_request(ctx);
    }

    fn dispatch_llm_request(&mut self, ctx: &egui::Context) {
        if self.llm.config.preset.is_cli_agent() {
            let files = self.collab.snapshot_texts();
            let file_names: Vec<String> = files.keys().cloned().collect();
            let context_summary = self
                .llm
                .include_context
                .then(|| build_live_context_summary(self));
            let user_raw = self
                .llm
                .chat_log
                .iter()
                .rev()
                .find_map(|entry| match entry {
                    ChatEntry::User(t) => Some(t.clone()),
                    _ => None,
                })
                .unwrap_or_default();
            let cli_prompt = build_cli_prompt(
                &user_raw,
                context_summary.as_deref(),
                &file_names,
                &self.llm.wire_messages,
                self.llm.cli_session_id.is_some(),
            );
            self.llm.next_gen = self.llm.next_gen.wrapping_add(1);
            let gen_id = self.llm.next_gen;
            self.llm.live_cli_log.clear();
            self.llm.cli_started_at = Some(ctx.input(|i| i.time));
            self.llm.status_hint = Some(format!(
                "Running {}...",
                self.llm.config.preset.display_name()
            ));
            let cancel = Arc::new(AtomicBool::new(false));
            let rx = spawn_cli_turn(
                self.llm.config.clone(),
                cli_prompt,
                files,
                self.llm.cli_session_id.clone(),
                Arc::clone(&cancel),
                ctx.clone(),
            );
            self.llm.in_flight_cli = Some((gen_id, rx, cancel));
            return;
        }

        if self.llm.config.preset.protocol() == WireProtocol::VsCodeLm {
            compact_wire_messages_for_budget(
                &mut self.llm.wire_messages,
                wire_history_budget_chars(&self.llm.config),
                false,
            );
            let system_prompt = build_system_prompt();
            let tools = crate::vscode::encode_tools_for_host(&sysml_tool_specs());
            let messages = crate::vscode::encode_wire_messages_for_host(&self.llm.wire_messages);
            let request_id = crate::vscode::next_request_id();
            self.llm.next_gen = self.llm.next_gen.wrapping_add(1);
            let gen_id = self.llm.next_gen;
            let model_id = (!self.llm.config.model.trim().is_empty())
                .then(|| self.llm.config.model.trim().to_string());
            self.llm.status_hint = Some(format!(
                "Step {}/{} ({})...",
                self.llm.step_count + 1,
                self.llm.config.max_tool_steps,
                model_id.as_deref().unwrap_or("VS Code Copilot"),
            ));
            self.llm.vscode_in_flight_req = Some((request_id, gen_id));
            if let Err(err) =
                crate::vscode::post_to_host(&crate::vscode::AppToHostMessage::LmSendTurn {
                    request_id,
                    model_id,
                    system_prompt,
                    messages,
                    tools,
                })
            {
                self.llm.vscode_in_flight_req = None;
                self.llm.chat_log.push(ChatEntry::Error(err));
                self.llm.finish_turn();
            }
            return;
        }

        compact_wire_messages_for_budget(
            &mut self.llm.wire_messages,
            wire_history_budget_chars(&self.llm.config),
            false,
        );
        let system_prompt = build_system_prompt();
        let tools = sysml_tool_specs();
        let request = match build_http_request(
            &self.llm.config,
            &system_prompt,
            &self.llm.wire_messages,
            &tools,
        ) {
            Ok(req) => req,
            Err(err) => {
                self.llm.chat_log.push(ChatEntry::Error(err));
                self.settings.settings_open = true;
                self.settings.settings_tab = SettingsTab::AiAssistant;
                self.llm.finish_turn();
                return;
            }
        };

        self.llm.next_gen = self.llm.next_gen.wrapping_add(1);
        let gen_id = self.llm.next_gen;
        self.llm.status_hint = Some(format!(
            "Step {}/{} ({})...",
            self.llm.step_count + 1,
            self.llm.config.max_tool_steps,
            self.llm.config.model.trim()
        ));

        let (tx, rx) = mpsc::channel();
        self.llm.in_flight = Some((gen_id, rx));
        let ctx_clone = ctx.clone();

        ehttp::fetch(request, move |result| {
            let msg = match result {
                Ok(resp) => Ok((
                    resp.status,
                    String::from_utf8_lossy(&resp.bytes).into_owned(),
                )),
                Err(err) => Err(err),
            };
            let _ = tx.send(msg);
            ctx_clone.request_repaint();
        });
    }

    pub(crate) fn poll_llm(&mut self, ctx: &egui::Context) {
        if !self.llm.detection_started {
            self.trigger_llm_detection(ctx);
        }

        // 1. Poll background auto-detection
        let detect_done = match &self.llm.detect_rx {
            Some(rx) => match rx.try_recv() {
                Ok(list) => Some(Ok(list)),
                Err(mpsc::TryRecvError::Disconnected) => Some(Err(())),
                Err(mpsc::TryRecvError::Empty) => None,
            },
            None => None,
        };
        if let Some(res) = detect_done {
            self.llm.detect_rx = None;
            self.llm.detection_in_progress = false;
            if let Ok(backends) = res {
                let requested_models_for = self
                    .llm
                    .models_fetch_in_progress
                    .then_some(self.llm.config.preset);
                self.llm.models_fetch_in_progress = false;
                if !self.llm.has_saved_config && !self.llm.user_modified_config {
                    if let Some(best) = pick_preferred_backend(&backends) {
                        apply_detected_backend(&mut self.llm.config, best);
                        self.status_line = format!("Auto-detected AI backend: {}", best.label);
                    }
                }
                if let Some(preset) = requested_models_for {
                    let backend = backends.iter().find(|backend| backend.preset == preset);
                    if preset == LlmProviderPreset::CopilotCli {
                        if let Some(binary_path) =
                            backend.and_then(|backend| backend.binary_path.as_deref())
                        {
                            let configured = self.llm.config.cli_command.trim();
                            let current_is_shim = configured.is_empty()
                                || std::path::Path::new(configured)
                                    .file_name()
                                    .and_then(|name| name.to_str())
                                    == Some("copilot");
                            if current_is_shim
                                && std::path::Path::new(binary_path)
                                    .file_name()
                                    .and_then(|name| name.to_str())
                                    == Some("index.js")
                            {
                                self.llm.config.cli_command = binary_path.to_string();
                            }
                        }
                    }
                    self.llm.models_fetch_error = match backend {
                        None if preset.is_cli_agent() => Some(format!(
                            "{} was not detected. Install the CLI agent, then refresh.",
                            preset.display_name()
                        )),
                        Some(backend) if preset.is_cli_agent() && backend.models.is_empty() => {
                            Some(format!(
                                "{} was detected, but it did not advertise model choices. The CLI default remains available.",
                                preset.display_name()
                            ))
                        }
                        None => Some("The selected local model provider is not available.".into()),
                        Some(_) => None,
                    };
                }
                self.llm.detected_backends = backends;
            } else {
                self.llm.models_fetch_in_progress = false;
                self.llm.models_fetch_error =
                    Some("Backend detection failed unexpectedly.".to_string());
            }
        }

        // 1b. Poll HTTP models list response
        let models_done = match &self.llm.models_rx {
            Some(rx) => match rx.try_recv() {
                Ok(res) => Some(Ok(res)),
                Err(mpsc::TryRecvError::Disconnected) => Some(Err(())),
                Err(mpsc::TryRecvError::Empty) => None,
            },
            None => None,
        };
        if let Some(res) = models_done {
            self.llm.models_rx = None;
            self.llm.models_fetch_in_progress = false;
            match res {
                Ok((preset, Ok(models))) => {
                    self.llm.models_fetch_error = None;
                    self.llm.fetched_http_models.insert(preset, models);
                }
                Ok((_, Err(err))) => {
                    self.llm.models_fetch_error = Some(err);
                }
                Err(()) => {
                    self.llm.models_fetch_error =
                        Some("Model listing request channel closed unexpectedly".to_string());
                }
            }
        }

        // 2. Poll streaming CLI agent events
        let mut drained_events = Vec::new();
        let mut cli_disconnected = false;
        let active_cli_gen = match &self.llm.in_flight_cli {
            Some((gen_id, rx, _)) => {
                let id = *gen_id;
                loop {
                    match rx.try_recv() {
                        Ok(ev) => drained_events.push(ev),
                        Err(mpsc::TryRecvError::Empty) => break,
                        Err(mpsc::TryRecvError::Disconnected) => {
                            cli_disconnected = true;
                            break;
                        }
                    }
                }
                Some(id)
            }
            None => None,
        };

        if let Some(gen_id) = active_cli_gen {
            if gen_id == self.llm.next_gen {
                let preset = self.llm.config.preset;
                let mut finished_payload: Option<Result<CliAgentOutput, String>> = None;
                for ev in drained_events {
                    match ev {
                        CliStreamEvent::Started {
                            command_preview,
                            mirror_dir,
                        } => {
                            self.llm
                                .push_cli_log_line(format!("[cmd] {command_preview}"));
                            self.llm.push_cli_log_line(format!("[cwd] {mirror_dir}"));
                        }
                        CliStreamEvent::StdoutLine(line) => {
                            if let Some(status) = parse_stream_line(preset, &line) {
                                self.llm.status_hint = Some(status);
                            }
                            self.llm.push_cli_log_line(format!("[out] {line}"));
                        }
                        CliStreamEvent::StderrLine(line) => {
                            if let Some(status) = parse_stderr_status(preset, &line) {
                                self.llm.status_hint = Some(status);
                            }
                            self.llm.push_cli_log_line(format!("[err] {line}"));
                        }
                        CliStreamEvent::Finished(res) => {
                            finished_payload = Some(res);
                        }
                    }
                }

                if let Some(res) = finished_payload {
                    match res {
                        Ok(output) => {
                            let no_file_changes =
                                output.modified_files.is_empty() && output.created_files.is_empty();
                            self.apply_cli_agent_output(output);
                            if no_file_changes {
                                self.llm.flush_cli_debug_log_entry(
                                    "No file changes recorded (inspect CLI output)",
                                    false,
                                );
                            }
                        }
                        Err(cli_err) => {
                            self.llm
                                .flush_cli_debug_log_entry("CLI output before failure", true);
                            self.llm.chat_log.push(ChatEntry::Error(cli_err));
                        }
                    }
                    self.llm.finish_turn();
                    return;
                } else if cli_disconnected {
                    self.llm
                        .flush_cli_debug_log_entry("CLI worker disconnected unexpectedly", true);
                    self.llm.chat_log.push(ChatEntry::Error(
                        "CLI agent worker channel closed unexpectedly".to_string(),
                    ));
                    self.llm.finish_turn();
                    return;
                }
            }
        }

        // 3. Poll in-flight HTTP request
        let received = match &self.llm.in_flight {
            Some((gen_id, rx)) => {
                let id = *gen_id;
                match rx.try_recv() {
                    Ok(res) => Some((id, Ok(res))),
                    Err(mpsc::TryRecvError::Disconnected) => Some((id, Err(()))),
                    Err(mpsc::TryRecvError::Empty) => None,
                }
            }
            None => None,
        };

        let Some((gen_id, payload)) = received else {
            return;
        };
        if gen_id != self.llm.next_gen {
            return;
        }
        self.llm.in_flight = None;

        let (status, body) = match payload {
            Ok(Ok(ok)) => ok,
            Ok(Err(http_err)) => {
                self.llm
                    .chat_log
                    .push(ChatEntry::Error(format!("HTTP request failed: {http_err}")));
                self.llm.finish_turn();
                return;
            }
            Err(()) => {
                self.llm.chat_log.push(ChatEntry::Error(
                    "LLM request channel closed unexpectedly".to_string(),
                ));
                self.llm.finish_turn();
                return;
            }
        };

        let turn = match parse_http_response(self.llm.config.preset.protocol(), status, &body) {
            Ok(t) => t,
            Err(err) => {
                let err_msg = if is_context_length_error(status, &err) {
                    let recovery_budget =
                        (wire_history_budget_chars(&self.llm.config) / 2).max(8_000);
                    compact_wire_messages_for_budget(
                        &mut self.llm.wire_messages,
                        recovery_budget,
                        true,
                    );
                    let hint = if self.llm.config.preset == LlmProviderPreset::Ollama {
                        "\nHint: Increase 'Context length' in AI Settings (or OLLAMA_CONTEXT_LENGTH in Ollama). Previous tool outputs were compacted so you can continue."
                    } else {
                        "\nHint: Previous tool outputs were compacted to fit the context window; you can retry or click Clear."
                    };
                    format!("{err}{hint}")
                } else {
                    err
                };
                self.llm.chat_log.push(ChatEntry::Error(err_msg));
                self.llm.finish_turn();
                return;
            }
        };

        self.process_llm_turn_response(turn, ctx);
    }

    pub(crate) fn handle_vscode_lm_models(
        &mut self,
        models: Vec<crate::vscode::HostLmModelInfo>,
        error: Option<String>,
    ) {
        self.llm.models_fetch_in_progress = false;
        self.llm.detection_in_progress = false;
        if let Some(err) = error {
            self.llm.models_fetch_error = Some(err);
        } else {
            self.llm.models_fetch_error = None;
        }
        let ids: Vec<String> = models.iter().map(|m| m.id.clone()).collect();
        if !ids.is_empty() {
            self.llm
                .fetched_http_models
                .insert(LlmProviderPreset::VsCodeCopilot, ids.clone());
        }
        let detail = if ids.is_empty() {
            "No Copilot models reported".to_string()
        } else {
            format!("{} Copilot model(s)", ids.len())
        };
        let entry = detect::DetectedBackend {
            preset: LlmProviderPreset::VsCodeCopilot,
            kind: detect::DetectedSourceKind::HostBridge,
            label: LlmProviderPreset::VsCodeCopilot.display_name().to_string(),
            detail,
            binary_path: None,
            models: ids.clone(),
        };
        if let Some(existing) = self
            .llm
            .detected_backends
            .iter_mut()
            .find(|b| b.preset == LlmProviderPreset::VsCodeCopilot)
        {
            *existing = entry;
        } else {
            self.llm.detected_backends.insert(0, entry);
        }
        if !self.llm.has_saved_config
            && !self.llm.user_modified_config
            && !self.llm.is_busy()
            && !ids.is_empty()
        {
            self.llm
                .config
                .apply_preset(LlmProviderPreset::VsCodeCopilot);
            self.llm.config.model = ids[0].clone();
        } else if self.llm.config.preset == LlmProviderPreset::VsCodeCopilot
            && self.llm.config.model.trim().is_empty()
        {
            if let Some(first) = ids.first() {
                self.llm.config.model = first.clone();
            }
        }
    }

    pub(crate) fn handle_vscode_lm_turn_result(
        &mut self,
        request_id: u64,
        ok: bool,
        text: Option<String>,
        tool_calls: Vec<protocol::ToolCall>,
        error: Option<String>,
        ctx: &egui::Context,
    ) {
        let Some((in_flight_id, gen_id)) = self.llm.vscode_in_flight_req else {
            return;
        };
        if in_flight_id != request_id || gen_id != self.llm.next_gen {
            return;
        }
        self.llm.vscode_in_flight_req = None;
        if !ok {
            let msg = error.unwrap_or_else(|| "VS Code LM request failed.".to_string());
            self.llm.chat_log.push(ChatEntry::Error(msg));
            self.llm.finish_turn();
            return;
        }
        let turn = protocol::LlmTurnResponse {
            text: text.unwrap_or_default(),
            tool_calls,
        };
        self.process_llm_turn_response(turn, ctx);
    }

    fn process_llm_turn_response(&mut self, turn: protocol::LlmTurnResponse, ctx: &egui::Context) {
        self.llm.wire_messages.push(LlmMessage::Assistant {
            text: turn.text.clone(),
            tool_calls: turn.tool_calls.clone(),
        });

        if !turn.text.trim().is_empty() {
            self.llm
                .chat_log
                .push(ChatEntry::Assistant(turn.text.trim().to_string()));
        }

        if turn.tool_calls.is_empty() {
            self.llm.finish_turn();
            return;
        }

        for tc in turn.tool_calls {
            let outcome = execute_tool_call(self, &tc);
            self.llm.current_turn_undo_steps += outcome.undo_steps_added;
            self.llm.chat_log.push(ChatEntry::ToolActivity {
                name: tc.name.clone(),
                summary: outcome.summary,
                output: outcome.result_json.clone(),
                is_error: outcome.is_error,
            });
            self.llm.wire_messages.push(LlmMessage::ToolResult {
                call_id: tc.id,
                name: tc.name,
                content: outcome.result_json,
                is_error: outcome.is_error,
            });
        }

        self.llm.step_count += 1;
        if self.llm.step_count < self.llm.config.max_tool_steps {
            self.dispatch_llm_request(ctx);
        } else {
            self.llm.chat_log.push(ChatEntry::Error(format!(
                "Stopped after reaching max tool steps ({}).",
                self.llm.config.max_tool_steps
            )));
            self.llm.finish_turn();
        }
    }

    fn apply_cli_agent_output(&mut self, output: CliAgentOutput) {
        let preset_name = self.llm.config.preset.display_name();
        if let Some(sid) = output.session_id {
            self.llm.cli_session_id = Some(sid);
        }

        for (file, new_text) in output.modified_files {
            let before = self
                .collab
                .files
                .get(&file)
                .map(|d| d.text())
                .unwrap_or_default();
            if before == new_text {
                continue;
            }
            self.history.record(HistoryEntry::single(
                format!("AI ({preset_name}): edit {file}"),
                file.clone(),
                before,
                new_text.clone(),
            ));
            self.llm.current_turn_undo_steps += 1;
            self.apply_and_broadcast_text(&file, &new_text);
            self.active_file = file.clone();

            let texts = self.collab.snapshot_texts();
            let diags = diagnostics_json(self, &texts, Some(&file));
            let errs = diags.iter().filter(|d| d["severity"] == "error").count();
            self.llm.chat_log.push(ChatEntry::ToolActivity {
                name: "edit_file".to_string(),
                summary: format!("Edited {file} ({errs} error)"),
                output: serde_json::to_string_pretty(&serde_json::json!({
                    "file": file,
                    "file_errors": errs,
                    "diagnostics": diags,
                }))
                .unwrap_or_default(),
                is_error: false,
            });
        }

        for (file, content) in output.created_files {
            if let Err(e) = self.collab.open_file(&file, &content) {
                self.llm.chat_log.push(ChatEntry::Error(format!(
                    "Failed to open created '{file}': {e}"
                )));
                continue;
            }
            self.history.record(HistoryEntry::single(
                format!("AI ({preset_name}): create {file}"),
                file.clone(),
                String::new(),
                content,
            ));
            self.llm.current_turn_undo_steps += 1;
            self.has_unsaved_changes = true;
            self.active_file = file.clone();
            self.reparse_and_relayout();

            let texts = self.collab.snapshot_texts();
            let diags = diagnostics_json(self, &texts, Some(&file));
            let errs = diags.iter().filter(|d| d["severity"] == "error").count();
            self.llm.chat_log.push(ChatEntry::ToolActivity {
                name: "create_file".to_string(),
                summary: format!("Created {file} ({errs} error)"),
                output: serde_json::to_string_pretty(&serde_json::json!({
                    "file": file,
                    "file_errors": errs,
                    "diagnostics": diags,
                }))
                .unwrap_or_default(),
                is_error: false,
            });
        }

        if let Some(note) = output.stderr_note {
            self.llm
                .chat_log
                .push(ChatEntry::Error(format!("{preset_name} stderr: {note}")));
        }

        let trimmed = output.assistant_text.trim();
        if !trimmed.is_empty() {
            self.llm.wire_messages.push(LlmMessage::Assistant {
                text: trimmed.to_string(),
                tool_calls: Vec::new(),
            });
            self.llm
                .chat_log
                .push(ChatEntry::Assistant(trimmed.to_string()));
        }
    }

    pub(crate) fn cancel_llm_request(&mut self) {
        if self.llm.is_busy() {
            if let Some((_, _, cancel)) = self.llm.in_flight_cli.take() {
                cancel.store(true, Ordering::Relaxed);
            }
            if let Some((request_id, _)) = self.llm.vscode_in_flight_req.take() {
                let _ = crate::vscode::post_to_host(&crate::vscode::AppToHostMessage::LmCancel {
                    request_id,
                });
            }
            self.llm
                .flush_cli_debug_log_entry("CLI output before cancel", false);
            self.llm.next_gen = self.llm.next_gen.wrapping_add(1);
            self.llm.finish_turn();
            self.llm
                .chat_log
                .push(ChatEntry::Error("Cancelled by user.".to_string()));
            self.status_line = "Cancelled AI request".to_string();
        }
    }

    pub(crate) fn undo_last_ai_turn(&mut self) {
        let count = self.llm.last_turn_undo_steps;
        if count == 0 {
            return;
        }
        let mut undone = 0;
        for _ in 0..count {
            if self.history.can_undo() {
                self.undo();
                undone += 1;
            }
        }
        self.llm.last_turn_undo_steps = 0;
        if undone > 0 {
            self.status_line = format!("Undid {undone} AI edit(s)");
        }
    }
}
