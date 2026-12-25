//! Typed JSON message bridge between the Syssur WebAssembly app and a hosting VS Code extension
//! (`vscode-syssur`), enabling official `vscode.lm` GitHub Copilot integration, live workspace file
//! synchronization, and extension-host proxying for Codebeamer/OSLC HTTP calls.

use crate::llm::protocol::{LlmMessage, ToolCall, ToolSpec};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_REQ_ID: AtomicU64 = AtomicU64::new(1);

pub fn next_request_id() -> u64 {
    NEXT_REQ_ID.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostFileEntry {
    pub path: String,
    pub content: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostLmModelInfo {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub vendor: String,
    #[serde(default)]
    pub family: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostLmMessage {
    pub role: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub tool_calls: Vec<ToolCall>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    #[serde(default)]
    pub is_error: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostToolSpec {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum HostToAppMessage {
    #[serde(rename_all = "camelCase")]
    Init {
        #[serde(default)]
        theme: String,
        #[serde(default)]
        workspace_name: String,
        #[serde(default)]
        files: Vec<HostFileEntry>,
        #[serde(default)]
        active_file: Option<String>,
        #[serde(default)]
        copilot_models: Vec<HostLmModelInfo>,
        #[serde(default)]
        extension_version: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    WorkspaceChanged {
        #[serde(default)]
        files: Vec<HostFileEntry>,
        #[serde(default)]
        active_file: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    WorkspaceFilesChanged {
        #[serde(default)]
        updates: Vec<HostFileEntry>,
        #[serde(default)]
        deleted: Vec<String>,
        #[serde(default)]
        active_file: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    ThemeChanged { theme: String },
    #[serde(rename_all = "camelCase")]
    LmModels {
        #[serde(default)]
        request_id: Option<u64>,
        #[serde(default)]
        models: Vec<HostLmModelInfo>,
        #[serde(default)]
        error: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    LmTurnResult {
        request_id: u64,
        ok: bool,
        #[serde(default)]
        text: Option<String>,
        #[serde(default)]
        tool_calls: Vec<ToolCall>,
        #[serde(default)]
        error: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    AlmHttpResult {
        request_id: u64,
        ok: bool,
        #[serde(default)]
        status: u16,
        #[serde(default)]
        body: String,
        #[serde(default)]
        content_type: Option<String>,
        #[serde(default)]
        error: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    SaveAck {
        #[serde(default)]
        saved_files: Vec<String>,
        #[serde(default)]
        error: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum AppToHostMessage {
    Ready,
    #[serde(rename_all = "camelCase")]
    SyncFiles {
        updates: Vec<HostFileEntry>,
        #[serde(default)]
        deleted: Vec<String>,
        #[serde(default)]
        active_file: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    OpenFileAtSpan {
        path: String,
        byte_start: usize,
        byte_end: usize,
    },
    #[serde(rename_all = "camelCase")]
    LmListModels {
        request_id: u64,
    },
    #[serde(rename_all = "camelCase")]
    LmSendTurn {
        request_id: u64,
        #[serde(default)]
        model_id: Option<String>,
        system_prompt: String,
        messages: Vec<HostLmMessage>,
        tools: Vec<HostToolSpec>,
    },
    #[serde(rename_all = "camelCase")]
    LmCancel {
        request_id: u64,
    },
    #[serde(rename_all = "camelCase")]
    AlmHttpRequest {
        request_id: u64,
        method: String,
        url: String,
        #[serde(default)]
        headers: Vec<(String, String)>,
        #[serde(default)]
        body: Option<String>,
    },
}

pub fn encode_wire_messages_for_host(messages: &[LlmMessage]) -> Vec<HostLmMessage> {
    messages
        .iter()
        .map(|msg| match msg {
            LlmMessage::User(txt) => HostLmMessage {
                role: "user".to_string(),
                text: txt.clone(),
                tool_calls: Vec::new(),
                tool_call_id: None,
                tool_name: None,
                is_error: false,
            },
            LlmMessage::Assistant { text, tool_calls } => HostLmMessage {
                role: "assistant".to_string(),
                text: text.clone(),
                tool_calls: tool_calls.clone(),
                tool_call_id: None,
                tool_name: None,
                is_error: false,
            },
            LlmMessage::ToolResult {
                call_id,
                name,
                content,
                is_error,
            } => HostLmMessage {
                role: "tool".to_string(),
                text: content.clone(),
                tool_calls: Vec::new(),
                tool_call_id: Some(call_id.clone()),
                tool_name: Some(name.clone()),
                is_error: *is_error,
            },
        })
        .collect()
}

pub fn encode_tools_for_host(tools: &[ToolSpec]) -> Vec<HostToolSpec> {
    tools
        .iter()
        .map(|t| HostToolSpec {
            name: t.name.to_string(),
            description: t.description.to_string(),
            parameters: t.parameters.clone(),
        })
        .collect()
}

#[allow(dead_code)]
pub fn is_vscode_host() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        let Some(window) = web_sys::window() else {
            return false;
        };
        js_sys::Reflect::get(&window, &wasm_bindgen::JsValue::from_str("__SYSSUR_HOST__"))
            .ok()
            .and_then(|v| v.as_string())
            .is_some_and(|s| s == "vscode")
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        false
    }
}

pub fn post_to_host(msg: &AppToHostMessage) -> Result<(), String> {
    #[cfg(target_arch = "wasm32")]
    {
        let window = web_sys::window().ok_or_else(|| "No browser window".to_string())?;
        let bridge = js_sys::Reflect::get(
            &window,
            &wasm_bindgen::JsValue::from_str("__syssurVscodeBridge"),
        )
        .map_err(|_| "VS Code bridge missing".to_string())?;
        let post_fn_val =
            js_sys::Reflect::get(&bridge, &wasm_bindgen::JsValue::from_str("postMessage"))
                .map_err(|_| "VS Code bridge postMessage missing".to_string())?;
        let post_fn = wasm_bindgen::JsCast::dyn_ref::<js_sys::Function>(&post_fn_val)
            .ok_or_else(|| "VS Code postMessage is not callable".to_string())?;
        let json = serde_json::to_string(msg)
            .map_err(|e| format!("Failed to encode message for VS Code host: {e}"))?;
        post_fn
            .call1(&bridge, &wasm_bindgen::JsValue::from_str(&json))
            .map_err(|e| format!("Failed posting message to VS Code host: {e:?}"))?;
        Ok(())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = msg;
        Err("VS Code host bridge is only available in the VS Code Webview".to_string())
    }
}

#[cfg(target_arch = "wasm32")]
mod wasm_runtime {
    use super::{post_to_host, AppToHostMessage, HostToAppMessage};
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::future::Future;
    use std::pin::Pin;
    use std::rc::Rc;
    use std::task::{Context, Poll, Waker};
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::{JsCast, JsValue};

    type HttpFetchOutcome = Result<(u16, String, Option<String>), String>;
    type HttpWaiter = Box<dyn FnOnce(HttpFetchOutcome)>;

    thread_local! {
        static INSTALLED: RefCell<bool> = const { RefCell::new(false) };
        static QUEUE: RefCell<Vec<HostToAppMessage>> = const { RefCell::new(Vec::new()) };
        static REPAINT_CTX: RefCell<Option<egui::Context>> = const { RefCell::new(None) };
        static HTTP_WAITERS: RefCell<HashMap<u64, HttpWaiter>> = RefCell::new(HashMap::new());
    }

    pub fn install(ctx: &egui::Context) {
        REPAINT_CTX.with(|c| *c.borrow_mut() = Some(ctx.clone()));
        let already = INSTALLED.with(|flag| {
            let mut f = flag.borrow_mut();
            if *f {
                true
            } else {
                *f = true;
                false
            }
        });
        if already {
            return;
        }

        let Some(window) = web_sys::window() else {
            return;
        };

        let on_msg = Closure::wrap(Box::new(|raw_val: JsValue| {
            let Some(json_str) = raw_val.as_string() else {
                return;
            };
            let Ok(msg) = serde_json::from_str::<HostToAppMessage>(&json_str) else {
                return;
            };
            if let HostToAppMessage::AlmHttpResult {
                request_id,
                ok,
                status,
                body,
                content_type,
                error,
            } = msg
            {
                let waiter = HTTP_WAITERS.with(|w| w.borrow_mut().remove(&request_id));
                if let Some(cb) = waiter {
                    if ok && (200..300).contains(&status) {
                        cb(Ok((status, body, content_type)));
                    } else if !ok {
                        cb(Err(error.unwrap_or_else(|| "Host HTTP error".to_string())));
                    } else {
                        let preview: String = body.chars().take(300).collect();
                        cb(Err(format!("HTTP {status}: {preview}")));
                    }
                }
            } else {
                QUEUE.with(|q| q.borrow_mut().push(msg));
            }
            REPAINT_CTX.with(|c| {
                if let Some(ctx) = c.borrow().as_ref() {
                    ctx.request_repaint();
                }
            });
        }) as Box<dyn FnMut(JsValue)>);

        let _ = js_sys::Reflect::set(
            &window,
            &JsValue::from_str("__syssurOnHostMessage"),
            on_msg.as_ref().unchecked_ref(),
        );
        on_msg.forget();

        // Drain any buffered early messages queued by webview bootstrap before WASM mounted
        if let Ok(drain_fn_val) = js_sys::Reflect::get(
            &window,
            &JsValue::from_str("__syssurDrainEarlyHostMessages"),
        ) {
            if let Some(drain_fn) = drain_fn_val.dyn_ref::<js_sys::Function>() {
                if let Ok(arr_val) = drain_fn.call0(&window) {
                    let arr = js_sys::Array::from(&arr_val);
                    for idx in 0..arr.length() {
                        if let Some(s) = arr.get(idx).as_string() {
                            if let Ok(msg) = serde_json::from_str::<HostToAppMessage>(&s) {
                                QUEUE.with(|q| q.borrow_mut().push(msg));
                            }
                        }
                    }
                }
            }
        }

        let _ = post_to_host(&AppToHostMessage::Ready);
    }

    pub fn drain() -> Vec<HostToAppMessage> {
        QUEUE.with(|q| std::mem::take(&mut *q.borrow_mut()))
    }

    pub async fn http_fetch(
        method: &str,
        url: &str,
        headers: Vec<(String, String)>,
        body: Option<String>,
    ) -> HttpFetchOutcome {
        struct PendingFetch {
            state: Rc<RefCell<(Option<HttpFetchOutcome>, Option<Waker>)>>,
        }
        impl Future for PendingFetch {
            type Output = HttpFetchOutcome;
            fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
                let mut guard = self.state.borrow_mut();
                if let Some(res) = guard.0.take() {
                    Poll::Ready(res)
                } else {
                    guard.1 = Some(cx.waker().clone());
                    Poll::Pending
                }
            }
        }

        let request_id = super::next_request_id();
        let state: Rc<RefCell<(Option<HttpFetchOutcome>, Option<Waker>)>> =
            Rc::new(RefCell::new((None, None)));
        let state_cb = Rc::clone(&state);
        HTTP_WAITERS.with(|w| {
            w.borrow_mut().insert(
                request_id,
                Box::new(move |res| {
                    let mut guard = state_cb.borrow_mut();
                    guard.0 = Some(res);
                    if let Some(waker) = guard.1.take() {
                        waker.wake();
                    }
                }),
            );
        });

        let msg = AppToHostMessage::AlmHttpRequest {
            request_id,
            method: method.to_string(),
            url: url.to_string(),
            headers,
            body,
        };
        if let Err(err) = post_to_host(&msg) {
            HTTP_WAITERS.with(|w| {
                w.borrow_mut().remove(&request_id);
            });
            return Err(err);
        }
        PendingFetch { state }.await
    }
}

pub fn install_host_bridge(ctx: &egui::Context) {
    #[cfg(target_arch = "wasm32")]
    if is_vscode_host() {
        wasm_runtime::install(ctx);
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = ctx;
}

pub fn drain_host_messages() -> Vec<HostToAppMessage> {
    #[cfg(target_arch = "wasm32")]
    {
        wasm_runtime::drain()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        Vec::new()
    }
}

#[cfg(target_arch = "wasm32")]
pub async fn host_http_fetch(
    method: &str,
    url: &str,
    headers: Vec<(String, String)>,
    body: Option<String>,
) -> Result<(u16, String, Option<String>), String> {
    wasm_runtime::http_fetch(method, url, headers, body).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn vscode_protocol_messages_round_trip_and_encode_tools() {
        let host_init = HostToAppMessage::Init {
            theme: "dark".into(),
            workspace_name: "rover".into(),
            files: vec![HostFileEntry {
                path: "power.sysml".into(),
                content: "package Power {}\n".into(),
            }],
            active_file: Some("power.sysml".into()),
            copilot_models: vec![HostLmModelInfo {
                id: "copilot-gpt-4o".into(),
                name: "GPT-4o".into(),
                vendor: "copilot".into(),
                family: "gpt-4o".into(),
            }],
            extension_version: Some("0.1.0".into()),
        };
        let raw = serde_json::to_string(&host_init).unwrap();
        assert!(raw.contains("\"type\":\"init\""));
        let decoded: HostToAppMessage = serde_json::from_str(&raw).unwrap();
        assert_eq!(decoded, host_init);

        let delta = HostToAppMessage::WorkspaceFilesChanged {
            updates: vec![HostFileEntry {
                path: "power.sysml".into(),
                content: "package Power { part def Motor; }\n".into(),
            }],
            deleted: vec!["legacy.sysml".into()],
            active_file: Some("power.sysml".into()),
        };
        let delta_raw = serde_json::to_string(&delta).unwrap();
        assert!(delta_raw.contains("\"type\":\"workspaceFilesChanged\""));
        let decoded_delta: HostToAppMessage = serde_json::from_str(&delta_raw).unwrap();
        assert_eq!(decoded_delta, delta);

        let msgs = vec![
            LlmMessage::User("Add sensor".into()),
            LlmMessage::Assistant {
                text: String::new(),
                tool_calls: vec![ToolCall {
                    id: "call_1".into(),
                    name: "get_model_summary".into(),
                    arguments: json!({}),
                }],
            },
            LlmMessage::ToolResult {
                call_id: "call_1".into(),
                name: "get_model_summary".into(),
                content: "{\"ok\":true}".into(),
                is_error: false,
            },
        ];
        let encoded = encode_wire_messages_for_host(&msgs);
        assert_eq!(encoded.len(), 3);
        assert_eq!(encoded[2].tool_call_id.as_deref(), Some("call_1"));

        let app_msg = AppToHostMessage::LmSendTurn {
            request_id: 42,
            model_id: Some("copilot-gpt-4o".into()),
            system_prompt: "You are a SysML v2 architect.".into(),
            messages: encoded,
            tools: vec![HostToolSpec {
                name: "get_model_summary".into(),
                description: "Summarize model".into(),
                parameters: json!({ "type": "object" }),
            }],
        };
        let app_raw = serde_json::to_string(&app_msg).unwrap();
        assert!(app_raw.contains("\"type\":\"lmSendTurn\""));
        let app_dec: AppToHostMessage = serde_json::from_str(&app_raw).unwrap();
        assert_eq!(app_dec, app_msg);
    }
}
