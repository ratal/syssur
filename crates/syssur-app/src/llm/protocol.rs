use super::config::{LlmConfig, LlmProviderPreset, WireProtocol};
use super::detect::{
    parse_gemini_api_models_json, parse_ollama_tags_json, parse_openai_models_json,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Clone, Debug, PartialEq)]
pub struct ToolSpec {
    pub name: &'static str,
    pub description: &'static str,
    pub parameters: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub enum LlmMessage {
    User(String),
    Assistant {
        text: String,
        tool_calls: Vec<ToolCall>,
    },
    ToolResult {
        call_id: String,
        name: String,
        content: String,
        is_error: bool,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LlmTurnResponse {
    pub text: String,
    pub tool_calls: Vec<ToolCall>,
}

fn ollama_endpoint_url(base_url: &str, suffix: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.ends_with(suffix) {
        return trimmed.to_string();
    }
    let mut root = trimmed;
    for strip_suffix in [
        "/v1/chat/completions",
        "/chat/completions",
        "/api/chat",
        "/api/tags",
        "/v1/models",
        "/v1",
        "/api",
    ] {
        if let Some(prefix) = root.strip_suffix(strip_suffix) {
            root = prefix.trim_end_matches('/');
            break;
        }
    }
    format!("{root}{suffix}")
}

pub fn build_http_request(
    cfg: &LlmConfig,
    system_prompt: &str,
    messages: &[LlmMessage],
    tools: &[ToolSpec],
) -> Result<ehttp::Request, String> {
    if cfg.preset.protocol() == WireProtocol::CliAgent {
        return Err("CLI agent presets run via local CLI subprocess, not HTTP".to_string());
    }
    if cfg.preset.protocol() == WireProtocol::VsCodeLm {
        return Err("VS Code Copilot uses the VS Code Language Model bridge, not HTTP".to_string());
    }
    let base_url = cfg.base_url.trim().trim_end_matches('/');
    if base_url.is_empty() {
        return Err("Provider Base URL cannot be empty".to_string());
    }
    let model = cfg.model.trim();
    if model.is_empty() {
        return Err("Model name cannot be empty".to_string());
    }
    let (api_key, _) = cfg.effective_api_key();
    if cfg.preset.requires_api_key() && api_key.is_empty() {
        let hint = cfg
            .preset
            .env_var_name()
            .map(|v| format!(" or set {v}"))
            .unwrap_or_default();
        return Err(format!(
            "API key is required for {}. Enter it in AI Settings{hint}.",
            cfg.preset.display_name()
        ));
    }

    let (url, mut headers, body_json) = match cfg.preset.protocol() {
        WireProtocol::VsCodeLm => {
            return Err(
                "VS Code Copilot uses the VS Code Language Model bridge, not HTTP".to_string(),
            );
        }
        WireProtocol::CliAgent => {
            return Err("CLI agent presets run via local CLI subprocess, not HTTP".to_string());
        }
        WireProtocol::Ollama => {
            let url = ollama_endpoint_url(base_url, "/api/chat");
            let mut hdrs = vec![
                ("Accept".to_string(), "application/json".to_string()),
                ("Content-Type".to_string(), "application/json".to_string()),
            ];
            if !api_key.is_empty() {
                hdrs.push(("Authorization".to_string(), format!("Bearer {api_key}")));
            }
            let body =
                encode_ollama_body(model, system_prompt, messages, tools, cfg.ollama_num_ctx);
            (url, hdrs, body)
        }
        WireProtocol::OpenAiCompatible => {
            let url = if base_url.ends_with("/chat/completions") {
                base_url.to_string()
            } else {
                format!("{base_url}/chat/completions")
            };
            let mut hdrs = vec![
                ("Accept".to_string(), "application/json".to_string()),
                ("Content-Type".to_string(), "application/json".to_string()),
            ];
            if !api_key.is_empty() {
                hdrs.push(("Authorization".to_string(), format!("Bearer {api_key}")));
            }
            let body = encode_openai_body(model, system_prompt, messages, tools);
            (url, hdrs, body)
        }
        WireProtocol::Anthropic => {
            let url = if base_url.ends_with("/v1/messages") {
                base_url.to_string()
            } else if base_url.ends_with("/v1") {
                format!("{base_url}/messages")
            } else {
                format!("{base_url}/v1/messages")
            };
            let hdrs = vec![
                ("Accept".to_string(), "application/json".to_string()),
                ("Content-Type".to_string(), "application/json".to_string()),
                ("x-api-key".to_string(), api_key),
                ("anthropic-version".to_string(), "2023-06-01".to_string()),
                (
                    "anthropic-dangerous-direct-browser-access".to_string(),
                    "true".to_string(),
                ),
            ];
            let body = encode_anthropic_body(model, system_prompt, messages, tools);
            (url, hdrs, body)
        }
        WireProtocol::Gemini => {
            let url = format!("{base_url}/v1beta/models/{model}:generateContent");
            let hdrs = vec![
                ("Accept".to_string(), "application/json".to_string()),
                ("Content-Type".to_string(), "application/json".to_string()),
                ("x-goog-api-key".to_string(), api_key),
            ];
            let body = encode_gemini_body(system_prompt, messages, tools);
            (url, hdrs, body)
        }
    };

    let payload = serde_json::to_vec(&body_json)
        .map_err(|e| format!("Failed to encode request JSON: {e}"))?;
    let mut req = ehttp::Request::new(
        ehttp::Method::POST,
        url,
        ehttp::Headers {
            headers: std::mem::take(&mut headers),
        },
    );
    req.body = payload;
    let timeout_secs = if matches!(
        cfg.preset,
        LlmProviderPreset::Ollama | LlmProviderPreset::LmStudio
    ) {
        300
    } else {
        90
    };
    req.timeout = Some(std::time::Duration::from_secs(timeout_secs));
    Ok(req)
}

/// Builds a GET request to list currently available models for cloud/local HTTP providers.
pub fn build_list_models_request(cfg: &LlmConfig) -> Result<ehttp::Request, String> {
    if cfg.preset.protocol() == WireProtocol::CliAgent {
        return Err("CLI agent presets discover models directly via the CLI binary".to_string());
    }
    if cfg.preset.protocol() == WireProtocol::VsCodeLm {
        return Err("VS Code Copilot lists models via the VS Code host bridge".to_string());
    }
    let base_url = cfg.base_url.trim().trim_end_matches('/');
    if base_url.is_empty() {
        return Err("Provider Base URL cannot be empty".to_string());
    }
    let (api_key, _) = cfg.effective_api_key();
    if cfg.preset.requires_api_key() && api_key.is_empty() {
        let hint = cfg
            .preset
            .env_var_name()
            .map(|v| format!(" or set {v}"))
            .unwrap_or_default();
        return Err(format!(
            "API key is required for {} to list models{hint}.",
            cfg.preset.display_name()
        ));
    }

    let (url, headers) = match cfg.preset.protocol() {
        WireProtocol::CliAgent | WireProtocol::VsCodeLm => unreachable!(),
        WireProtocol::Ollama => {
            let url = ollama_endpoint_url(base_url, "/api/tags");
            let mut hdrs = vec![("Accept".to_string(), "application/json".to_string())];
            if !api_key.is_empty() {
                hdrs.push(("Authorization".to_string(), format!("Bearer {api_key}")));
            }
            (url, hdrs)
        }
        WireProtocol::OpenAiCompatible => {
            let url = if base_url.ends_with("/models") {
                base_url.to_string()
            } else {
                format!("{base_url}/models")
            };
            let mut hdrs = vec![("Accept".to_string(), "application/json".to_string())];
            if !api_key.is_empty() {
                hdrs.push(("Authorization".to_string(), format!("Bearer {api_key}")));
            }
            (url, hdrs)
        }
        WireProtocol::Anthropic => {
            let url = if base_url.ends_with("/v1/models") {
                base_url.to_string()
            } else if base_url.ends_with("/v1") {
                format!("{base_url}/models")
            } else {
                format!("{base_url}/v1/models")
            };
            let hdrs = vec![
                ("Accept".to_string(), "application/json".to_string()),
                ("x-api-key".to_string(), api_key),
                ("anthropic-version".to_string(), "2023-06-01".to_string()),
                (
                    "anthropic-dangerous-direct-browser-access".to_string(),
                    "true".to_string(),
                ),
            ];
            (url, hdrs)
        }
        WireProtocol::Gemini => {
            let url = format!("{base_url}/v1beta/models");
            let hdrs = vec![
                ("Accept".to_string(), "application/json".to_string()),
                ("x-goog-api-key".to_string(), api_key),
            ];
            (url, hdrs)
        }
    };

    let mut req = ehttp::Request::new(ehttp::Method::GET, url, ehttp::Headers { headers });
    req.timeout = Some(std::time::Duration::from_secs(20));
    Ok(req)
}

pub fn parse_list_models_response(
    protocol: WireProtocol,
    status: u16,
    body: &str,
) -> Result<Vec<String>, String> {
    if !(200..300).contains(&status) {
        let preview: String = body.chars().take(240).collect();
        return Err(format!("Failed to list models (HTTP {status}): {preview}"));
    }
    let models = match protocol {
        WireProtocol::CliAgent | WireProtocol::VsCodeLm => {
            return Err("Non-HTTP presets do not use HTTP model listing".to_string())
        }
        WireProtocol::Ollama => parse_ollama_tags_json(body),
        WireProtocol::OpenAiCompatible | WireProtocol::Anthropic => parse_openai_models_json(body),
        WireProtocol::Gemini => parse_gemini_api_models_json(body),
    };
    if models.is_empty() {
        Err("Provider returned no models".to_string())
    } else {
        Ok(models)
    }
}

fn encode_ollama_body(
    model: &str,
    system_prompt: &str,
    messages: &[LlmMessage],
    tools: &[ToolSpec],
    num_ctx: u32,
) -> Value {
    let mut wire_msgs = Vec::with_capacity(messages.len() + 1);
    wire_msgs.push(json!({
        "role": "system",
        "content": system_prompt,
    }));

    for msg in messages {
        match msg {
            LlmMessage::User(txt) => {
                wire_msgs.push(json!({ "role": "user", "content": txt }));
            }
            LlmMessage::Assistant { text, tool_calls } => {
                if tool_calls.is_empty() {
                    wire_msgs.push(json!({ "role": "assistant", "content": text }));
                } else {
                    let tcs: Vec<Value> = tool_calls
                        .iter()
                        .map(|tc| {
                            json!({
                                "function": {
                                    "name": tc.name,
                                    "arguments": tc.arguments,
                                }
                            })
                        })
                        .collect();
                    wire_msgs.push(json!({
                        "role": "assistant",
                        "content": text,
                        "tool_calls": tcs,
                    }));
                }
            }
            LlmMessage::ToolResult { name, content, .. } => {
                wire_msgs.push(json!({
                    "role": "tool",
                    "tool_name": name,
                    "content": content,
                }));
            }
        }
    }

    let wire_tools: Vec<Value> = tools
        .iter()
        .map(|t| {
            json!({
                "type": "function",
                "function": {
                    "name": t.name,
                    "description": t.description,
                    "parameters": t.parameters,
                }
            })
        })
        .collect();

    let mut body = json!({
        "model": model,
        "stream": false,
        "messages": wire_msgs,
    });
    if !wire_tools.is_empty() {
        body["tools"] = Value::Array(wire_tools);
    }
    if num_ctx > 0 {
        body["options"] = json!({
            "num_ctx": num_ctx.clamp(2048, 1_048_576),
        });
    }
    body
}

fn encode_openai_body(
    model: &str,
    system_prompt: &str,
    messages: &[LlmMessage],
    tools: &[ToolSpec],
) -> Value {
    let mut wire_msgs = Vec::with_capacity(messages.len() + 1);
    wire_msgs.push(json!({
        "role": "system",
        "content": system_prompt,
    }));

    for msg in messages {
        match msg {
            LlmMessage::User(txt) => {
                wire_msgs.push(json!({ "role": "user", "content": txt }));
            }
            LlmMessage::Assistant { text, tool_calls } => {
                if tool_calls.is_empty() {
                    wire_msgs.push(json!({ "role": "assistant", "content": text }));
                } else {
                    let tcs: Vec<Value> = tool_calls
                        .iter()
                        .map(|tc| {
                            json!({
                                "id": tc.id,
                                "type": "function",
                                "function": {
                                    "name": tc.name,
                                    "arguments": serde_json::to_string(&tc.arguments).unwrap_or_else(|_| "{}".to_string()),
                                }
                            })
                        })
                        .collect();
                    let content_val = if text.trim().is_empty() {
                        Value::Null
                    } else {
                        Value::String(text.clone())
                    };
                    wire_msgs.push(json!({
                        "role": "assistant",
                        "content": content_val,
                        "tool_calls": tcs,
                    }));
                }
            }
            LlmMessage::ToolResult {
                call_id, content, ..
            } => {
                wire_msgs.push(json!({
                    "role": "tool",
                    "tool_call_id": call_id,
                    "content": content,
                }));
            }
        }
    }

    let wire_tools: Vec<Value> = tools
        .iter()
        .map(|t| {
            json!({
                "type": "function",
                "function": {
                    "name": t.name,
                    "description": t.description,
                    "parameters": t.parameters,
                }
            })
        })
        .collect();

    let mut body = json!({
        "model": model,
        "messages": wire_msgs,
    });
    if !wire_tools.is_empty() {
        body["tools"] = Value::Array(wire_tools);
        body["tool_choice"] = json!("auto");
    }
    body
}

fn encode_anthropic_body(
    model: &str,
    system_prompt: &str,
    messages: &[LlmMessage],
    tools: &[ToolSpec],
) -> Value {
    let mut wire_msgs: Vec<Value> = Vec::new();
    let mut pending_tool_results: Vec<Value> = Vec::new();

    let flush_tool_results = |out: &mut Vec<Value>, pending: &mut Vec<Value>| {
        if !pending.is_empty() {
            out.push(json!({
                "role": "user",
                "content": std::mem::take(pending),
            }));
        }
    };

    for msg in messages {
        match msg {
            LlmMessage::ToolResult {
                call_id,
                content,
                is_error,
                ..
            } => {
                pending_tool_results.push(json!({
                    "type": "tool_result",
                    "tool_use_id": call_id,
                    "content": content,
                    "is_error": is_error,
                }));
            }
            LlmMessage::User(txt) => {
                flush_tool_results(&mut wire_msgs, &mut pending_tool_results);
                wire_msgs.push(json!({
                    "role": "user",
                    "content": txt,
                }));
            }
            LlmMessage::Assistant { text, tool_calls } => {
                flush_tool_results(&mut wire_msgs, &mut pending_tool_results);
                let mut blocks = Vec::new();
                if !text.trim().is_empty() {
                    blocks.push(json!({ "type": "text", "text": text }));
                }
                for tc in tool_calls {
                    blocks.push(json!({
                        "type": "tool_use",
                        "id": tc.id,
                        "name": tc.name,
                        "input": tc.arguments,
                    }));
                }
                if blocks.is_empty() {
                    blocks.push(json!({ "type": "text", "text": "" }));
                }
                wire_msgs.push(json!({
                    "role": "assistant",
                    "content": blocks,
                }));
            }
        }
    }
    flush_tool_results(&mut wire_msgs, &mut pending_tool_results);

    let wire_tools: Vec<Value> = tools
        .iter()
        .map(|t| {
            json!({
                "name": t.name,
                "description": t.description,
                "input_schema": t.parameters,
            })
        })
        .collect();

    let mut body = json!({
        "model": model,
        "max_tokens": 4096,
        "system": system_prompt,
        "messages": wire_msgs,
    });
    if !wire_tools.is_empty() {
        body["tools"] = Value::Array(wire_tools);
    }
    body
}

fn encode_gemini_body(system_prompt: &str, messages: &[LlmMessage], tools: &[ToolSpec]) -> Value {
    let mut contents: Vec<Value> = Vec::new();
    let mut pending_tool_parts: Vec<Value> = Vec::new();

    let flush_tool_parts = |out: &mut Vec<Value>, pending: &mut Vec<Value>| {
        if !pending.is_empty() {
            out.push(json!({
                "role": "user",
                "parts": std::mem::take(pending),
            }));
        }
    };

    for msg in messages {
        match msg {
            LlmMessage::ToolResult {
                name,
                content,
                is_error,
                ..
            } => {
                pending_tool_parts.push(json!({
                    "functionResponse": {
                        "name": name,
                        "response": {
                            "output": content,
                            "isError": is_error,
                        }
                    }
                }));
            }
            LlmMessage::User(txt) => {
                flush_tool_parts(&mut contents, &mut pending_tool_parts);
                contents.push(json!({
                    "role": "user",
                    "parts": [{ "text": txt }],
                }));
            }
            LlmMessage::Assistant { text, tool_calls } => {
                flush_tool_parts(&mut contents, &mut pending_tool_parts);
                let mut parts = Vec::new();
                if !text.trim().is_empty() {
                    parts.push(json!({ "text": text }));
                }
                for tc in tool_calls {
                    parts.push(json!({
                        "functionCall": {
                            "name": tc.name,
                            "args": tc.arguments,
                        }
                    }));
                }
                if parts.is_empty() {
                    parts.push(json!({ "text": "" }));
                }
                contents.push(json!({
                    "role": "model",
                    "parts": parts,
                }));
            }
        }
    }
    flush_tool_parts(&mut contents, &mut pending_tool_parts);

    let func_decls: Vec<Value> = tools
        .iter()
        .map(|t| {
            json!({
                "name": t.name,
                "description": t.description,
                "parameters": t.parameters,
            })
        })
        .collect();

    let mut body = json!({
        "systemInstruction": {
            "parts": [{ "text": system_prompt }]
        },
        "contents": contents,
    });
    if !func_decls.is_empty() {
        body["tools"] = json!([{ "functionDeclarations": func_decls }]);
    }
    body
}

pub fn parse_http_response(
    protocol: WireProtocol,
    status: u16,
    body: &str,
) -> Result<LlmTurnResponse, String> {
    let parsed: Value = serde_json::from_str(body).map_err(|e| {
        let preview: String = body.chars().take(240).collect();
        if status >= 400 {
            format!("HTTP {status}: {preview}")
        } else {
            format!("Invalid JSON from LLM (HTTP {status}): {e} — {preview}")
        }
    })?;

    if !(200..300).contains(&status) {
        let api_msg = parsed
            .get("error")
            .and_then(|e| {
                e.get("message")
                    .and_then(Value::as_str)
                    .or_else(|| e.as_str())
            })
            .or_else(|| parsed.get("message").and_then(Value::as_str))
            .unwrap_or(body);
        let short: String = api_msg.chars().take(360).collect();
        return Err(format!("LLM API error (HTTP {status}): {short}"));
    }

    match protocol {
        WireProtocol::CliAgent | WireProtocol::VsCodeLm => {
            Err("Non-HTTP presets do not parse HTTP chat responses".to_string())
        }
        WireProtocol::Ollama => parse_ollama_response(&parsed),
        WireProtocol::OpenAiCompatible => parse_openai_response(&parsed),
        WireProtocol::Anthropic => parse_anthropic_response(&parsed),
        WireProtocol::Gemini => parse_gemini_response(&parsed),
    }
}

fn parse_ollama_response(v: &Value) -> Result<LlmTurnResponse, String> {
    let msg = v
        .get("message")
        .ok_or_else(|| "Ollama response missing message".to_string())?;
    let text = msg
        .get("content")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let mut tool_calls = Vec::new();
    if let Some(arr) = msg.get("tool_calls").and_then(Value::as_array) {
        for (idx, tc) in arr.iter().enumerate() {
            let id = tc
                .get("id")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| format!("ollama_call_{idx}"));
            let func = tc.get("function").unwrap_or(&Value::Null);
            let Some(name) = func.get("name").and_then(Value::as_str) else {
                continue;
            };
            let arguments = match func.get("arguments") {
                Some(Value::String(raw)) => serde_json::from_str(raw).unwrap_or_else(|_| json!({})),
                Some(other) if !other.is_null() => other.clone(),
                _ => json!({}),
            };
            tool_calls.push(ToolCall {
                id,
                name: name.to_string(),
                arguments,
            });
        }
    }

    Ok(LlmTurnResponse { text, tool_calls })
}

fn parse_openai_response(v: &Value) -> Result<LlmTurnResponse, String> {
    let msg = v
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(|c| c.get("message"))
        .ok_or_else(|| "OpenAI response missing choices[0].message".to_string())?;

    let text = match msg.get("content") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(|p| p.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    };

    let mut tool_calls = Vec::new();
    if let Some(arr) = msg.get("tool_calls").and_then(Value::as_array) {
        for (idx, tc) in arr.iter().enumerate() {
            let id = tc
                .get("id")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| format!("call_{idx}"));
            let func = tc.get("function").unwrap_or(&Value::Null);
            let Some(name) = func.get("name").and_then(Value::as_str) else {
                continue;
            };
            let arguments = match func.get("arguments") {
                Some(Value::String(raw)) => serde_json::from_str(raw).unwrap_or_else(|_| json!({})),
                Some(other) if !other.is_null() => other.clone(),
                _ => json!({}),
            };
            tool_calls.push(ToolCall {
                id,
                name: name.to_string(),
                arguments,
            });
        }
    }

    Ok(LlmTurnResponse { text, tool_calls })
}

fn parse_anthropic_response(v: &Value) -> Result<LlmTurnResponse, String> {
    let blocks = v
        .get("content")
        .and_then(Value::as_array)
        .ok_or_else(|| "Anthropic response missing content[]".to_string())?;

    let mut text_parts = Vec::new();
    let mut tool_calls = Vec::new();

    for (idx, blk) in blocks.iter().enumerate() {
        match blk.get("type").and_then(Value::as_str) {
            Some("text") => {
                if let Some(t) = blk.get("text").and_then(Value::as_str) {
                    if !t.is_empty() {
                        text_parts.push(t.to_string());
                    }
                }
            }
            Some("tool_use") => {
                let id = blk
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("toolu_{idx}"));
                let Some(name) = blk.get("name").and_then(Value::as_str) else {
                    continue;
                };
                let arguments = blk.get("input").cloned().unwrap_or_else(|| json!({}));
                tool_calls.push(ToolCall {
                    id,
                    name: name.to_string(),
                    arguments,
                });
            }
            _ => {}
        }
    }

    Ok(LlmTurnResponse {
        text: text_parts.join("\n"),
        tool_calls,
    })
}

fn parse_gemini_response(v: &Value) -> Result<LlmTurnResponse, String> {
    let parts = v
        .get("candidates")
        .and_then(Value::as_array)
        .and_then(|c| c.first())
        .and_then(|c| c.get("content"))
        .and_then(|c| c.get("parts"))
        .and_then(Value::as_array)
        .ok_or_else(|| "Gemini response missing candidates[0].content.parts".to_string())?;

    let mut text_parts = Vec::new();
    let mut tool_calls = Vec::new();

    for (idx, part) in parts.iter().enumerate() {
        if let Some(t) = part.get("text").and_then(Value::as_str) {
            if !t.is_empty() {
                text_parts.push(t.to_string());
            }
        }
        if let Some(fc) = part.get("functionCall") {
            let Some(name) = fc.get("name").and_then(Value::as_str) else {
                continue;
            };
            let arguments = fc.get("args").cloned().unwrap_or_else(|| json!({}));
            tool_calls.push(ToolCall {
                id: format!("gemini_call_{idx}"),
                name: name.to_string(),
                arguments,
            });
        }
    }

    Ok(LlmTurnResponse {
        text: text_parts.join("\n"),
        tool_calls,
    })
}
