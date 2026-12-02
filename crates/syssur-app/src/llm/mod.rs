pub mod config;
pub mod protocol;
pub mod tools;
pub mod ui;

#[cfg(test)]
mod tests;

use self::config::LlmConfig;
use self::protocol::{build_http_request, parse_http_response, LlmMessage};
use self::tools::{build_live_context_summary, build_system_prompt, execute_tool_call, sysml_tool_specs};
use crate::app::SyssurApp;
use std::sync::mpsc;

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
}

type HttpFetchResult = Result<(u16, String), String>;

pub struct LlmAssistantState {
    pub config: LlmConfig,
    pub settings_open: bool,
    pub show_api_key: bool,
    pub include_context: bool,
    pub prompt_draft: String,
    pub chat_log: Vec<ChatEntry>,
    pub wire_messages: Vec<LlmMessage>,
    pub last_turn_undo_steps: usize,
    pub current_turn_undo_steps: usize,
    pub step_count: usize,
    pub status_hint: Option<String>,
    in_flight: Option<(u64, mpsc::Receiver<HttpFetchResult>)>,
    next_gen: u64,
}

impl Default for LlmAssistantState {
    fn default() -> Self {
        Self::new(LlmConfig::default())
    }
}

impl LlmAssistantState {
    pub fn load() -> Self {
        Self::new(LlmConfig::load())
    }

    pub fn new(config: LlmConfig) -> Self {
        Self {
            config,
            settings_open: false,
            show_api_key: false,
            include_context: true,
            prompt_draft: String::new(),
            chat_log: Vec::new(),
            wire_messages: Vec::new(),
            last_turn_undo_steps: 0,
            current_turn_undo_steps: 0,
            step_count: 0,
            status_hint: None,
            in_flight: None,
            next_gen: 0,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.in_flight.is_some()
    }

    pub fn clear_chat(&mut self) {
        self.in_flight = None;
        self.next_gen = self.next_gen.wrapping_add(1);
        self.chat_log.clear();
        self.wire_messages.clear();
        self.last_turn_undo_steps = 0;
        self.current_turn_undo_steps = 0;
        self.step_count = 0;
        self.status_hint = None;
    }

    fn finish_turn(&mut self) {
        self.in_flight = None;
        if self.current_turn_undo_steps > 0 {
            self.last_turn_undo_steps = self.current_turn_undo_steps;
        }
        self.current_turn_undo_steps = 0;
        self.status_hint = None;
    }
}

impl SyssurApp {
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
                self.llm.settings_open = true;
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
                self.llm
                    .chat_log
                    .push(ChatEntry::Error("LLM request channel closed unexpectedly".to_string()));
                self.llm.finish_turn();
                return;
            }
        };

        let turn = match parse_http_response(self.llm.config.preset.protocol(), status, &body) {
            Ok(t) => t,
            Err(err) => {
                self.llm.chat_log.push(ChatEntry::Error(err));
                self.llm.finish_turn();
                return;
            }
        };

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

    pub(crate) fn cancel_llm_request(&mut self) {
        if self.llm.is_busy() {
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
