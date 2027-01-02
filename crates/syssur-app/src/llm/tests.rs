use super::config::{LlmConfig, LlmProviderPreset, WireProtocol};
use super::protocol::{build_http_request, parse_http_response, LlmMessage, ToolCall};
use super::tools::{build_system_prompt, execute_tool_call, sysml_tool_specs};
use crate::app::SyssurApp;
use serde_json::{json, Value};

#[test]
fn config_persistence_never_serializes_native_api_keys() {
    let mut cfg = LlmConfig {
        preset: LlmProviderPreset::OpenRouter,
        ..Default::default()
    };
    cfg.apply_preset(LlmProviderPreset::OpenRouter);
    cfg.api_key = "sk-or-secret-123".to_string();
    cfg.remember_api_key = false;
    cfg.max_tool_steps = 99;

    let raw_no_key = cfg.to_persisted_json().expect("serialize");
    assert!(!raw_no_key.contains("sk-or-secret-123"));
    let loaded_no_key = LlmConfig::from_persisted_json(&raw_no_key).expect("deserialize");
    assert_eq!(loaded_no_key.api_key, "");
    assert_eq!(loaded_no_key.max_tool_steps, 20);
    assert_eq!(loaded_no_key.preset, LlmProviderPreset::OpenRouter);

    cfg.remember_api_key = true;
    let raw_with_key = cfg.to_persisted_json().expect("serialize with key");
    assert!(!raw_with_key.contains("sk-or-secret-123"));
    let loaded_with_key = LlmConfig::from_persisted_json(&raw_with_key).expect("deserialize");
    assert_eq!(loaded_with_key.api_key, "");

    let legacy = raw_with_key.replace("\"api_key\": \"\"", "\"api_key\": \"sk-or-secret-123\"");
    let migrated = LlmConfig::from_persisted_json(&legacy).expect("deserialize legacy key");
    assert_eq!(
        migrated.api_key, "sk-or-secret-123",
        "legacy file is read for a subsequent keychain save"
    );
}

#[test]
fn openai_protocol_request_and_response_round_trip() {
    let mut cfg = LlmConfig::default();
    cfg.apply_preset(LlmProviderPreset::OpenAi);
    cfg.api_key = "sk-test".into();

    let messages = vec![
        LlmMessage::User("Inspect files".into()),
        LlmMessage::Assistant {
            text: "".into(),
            tool_calls: vec![ToolCall {
                id: "call_1".into(),
                name: "list_files".into(),
                arguments: json!({}),
            }],
        },
        LlmMessage::ToolResult {
            call_id: "call_1".into(),
            name: "list_files".into(),
            content: r#"{"files":["vehicle.sysml"]}"#.into(),
            is_error: false,
        },
    ];

    let req = build_http_request(&cfg, &build_system_prompt(), &messages, &sysml_tool_specs())
        .expect("build openai req");
    assert_eq!(req.url, "https://api.openai.com/v1/chat/completions");
    assert_eq!(req.headers.get("Authorization"), Some("Bearer sk-test"));
    let body: Value = serde_json::from_slice(&req.body).unwrap();
    assert_eq!(body["messages"][0]["role"], "system");
    assert_eq!(body["messages"][2]["tool_calls"][0]["id"], "call_1");
    assert_eq!(body["messages"][3]["role"], "tool");

    let resp_json = r#"{
        "choices": [{
            "message": {
                "role": "assistant",
                "content": "Checking files.",
                "tool_calls": [{
                    "id": "call_2",
                    "type": "function",
                    "function": {
                        "name": "get_file_source",
                        "arguments": "{\"file\":\"vehicle.sysml\"}"
                    }
                }]
            }
        }]
    }"#;
    let parsed = parse_http_response(WireProtocol::OpenAiCompatible, 200, resp_json).unwrap();
    assert_eq!(parsed.text, "Checking files.");
    assert_eq!(parsed.tool_calls.len(), 1);
    assert_eq!(parsed.tool_calls[0].name, "get_file_source");
    assert_eq!(parsed.tool_calls[0].arguments["file"], "vehicle.sysml");

    let err = parse_http_response(
        WireProtocol::OpenAiCompatible,
        401,
        r#"{"error":{"message":"Invalid API key"}}"#,
    )
    .unwrap_err();
    assert!(err.contains("401") && err.contains("Invalid API key"));
}

#[test]
fn anthropic_protocol_groups_tool_results_and_parses_tool_use() {
    let mut cfg = LlmConfig::default();
    cfg.apply_preset(LlmProviderPreset::Anthropic);
    cfg.api_key = "sk-ant-test".into();

    let messages = vec![
        LlmMessage::User("Inspect".into()),
        LlmMessage::Assistant {
            text: "Running tools".into(),
            tool_calls: vec![
                ToolCall {
                    id: "tu_1".into(),
                    name: "list_files".into(),
                    arguments: json!({}),
                },
                ToolCall {
                    id: "tu_2".into(),
                    name: "get_diagnostics".into(),
                    arguments: json!({}),
                },
            ],
        },
        LlmMessage::ToolResult {
            call_id: "tu_1".into(),
            name: "list_files".into(),
            content: "{}".into(),
            is_error: false,
        },
        LlmMessage::ToolResult {
            call_id: "tu_2".into(),
            name: "get_diagnostics".into(),
            content: "{}".into(),
            is_error: false,
        },
    ];

    let req =
        build_http_request(&cfg, "sys", &messages, &sysml_tool_specs()).expect("anthropic req");
    assert_eq!(req.url, "https://api.anthropic.com/v1/messages");
    assert_eq!(req.headers.get("x-api-key"), Some("sk-ant-test"));
    assert_eq!(req.headers.get("anthropic-version"), Some("2023-06-01"));
    let body: Value = serde_json::from_slice(&req.body).unwrap();
    // Consecutive ToolResults must be grouped into a single user message with 2 tool_result blocks
    assert_eq!(body["messages"].as_array().unwrap().len(), 3);
    assert_eq!(body["messages"][2]["role"], "user");
    assert_eq!(body["messages"][2]["content"].as_array().unwrap().len(), 2);

    let parsed = parse_http_response(
        WireProtocol::Anthropic,
        200,
        r#"{
            "content": [
                {"type":"text","text":"Adding Radar"},
                {"type":"tool_use","id":"tu_9","name":"apply_command","input":{"command":{"kind":"CreatePartDef","file":"vehicle.sysml","pkg":"RoverSystem","name":"Radar"}}}
            ]
        }"#,
    )
    .unwrap();
    assert_eq!(parsed.text, "Adding Radar");
    assert_eq!(parsed.tool_calls.len(), 1);
    assert_eq!(parsed.tool_calls[0].id, "tu_9");
    assert_eq!(parsed.tool_calls[0].arguments["command"]["name"], "Radar");
}

#[test]
fn gemini_protocol_formats_function_declarations_and_parses_calls() {
    let mut cfg = LlmConfig::default();
    cfg.apply_preset(LlmProviderPreset::Gemini);
    cfg.api_key = "AIza-test".into();

    let messages = vec![
        LlmMessage::User("Hello".into()),
        LlmMessage::Assistant {
            text: "".into(),
            tool_calls: vec![ToolCall {
                id: "gemini_call_0".into(),
                name: "list_files".into(),
                arguments: json!({}),
            }],
        },
        LlmMessage::ToolResult {
            call_id: "gemini_call_0".into(),
            name: "list_files".into(),
            content: r#"{"files":["a.sysml"]}"#.into(),
            is_error: false,
        },
    ];

    let req = build_http_request(&cfg, "sys", &messages, &sysml_tool_specs()).expect("gemini req");
    assert_eq!(
        req.url,
        "https://generativelanguage.googleapis.com/v1beta/models/gemini-3-flash-preview:generateContent"
    );
    assert_eq!(req.headers.get("x-goog-api-key"), Some("AIza-test"));
    let body: Value = serde_json::from_slice(&req.body).unwrap();
    assert!(
        body["tools"][0]["functionDeclarations"]
            .as_array()
            .unwrap()
            .len()
            >= 8
    );

    let parsed = parse_http_response(
        WireProtocol::Gemini,
        200,
        r#"{
            "candidates": [{
                "content": {
                    "parts": [
                        {"text": "Creating file"},
                        {"functionCall": {"name": "create_file", "args": {"file": "sensors.sysml", "content": "package Sensors {}\n"}}}
                    ]
                }
            }]
        }"#,
    )
    .unwrap();
    assert_eq!(parsed.text, "Creating file");
    assert_eq!(parsed.tool_calls.len(), 1);
    assert_eq!(parsed.tool_calls[0].name, "create_file");
    assert_eq!(parsed.tool_calls[0].arguments["file"], "sensors.sysml");
}

#[test]
fn llm_tools_mutate_model_report_diagnostics_and_undo_last_ai_turn() {
    let mut app = SyssurApp::default();

    // 1. Inspect elements
    let list_out = execute_tool_call(
        &mut app,
        &ToolCall {
            id: "1".into(),
            name: "list_elements".into(),
            arguments: json!({ "kind": "part_def" }),
        },
    );
    assert!(!list_out.is_error);
    assert!(list_out.result_json.contains("BatteryPack"));

    // 2. Apply typed command
    let cmd_out = execute_tool_call(
        &mut app,
        &ToolCall {
            id: "2".into(),
            name: "apply_command".into(),
            arguments: json!({
                "command": {
                    "kind": "CreatePartDef",
                    "file": "vehicle.sysml",
                    "pkg": "RoverSystem",
                    "name": "LidarSensor",
                    "specializes": null
                }
            }),
        },
    );
    assert!(!cmd_out.is_error, "{}", cmd_out.result_json);
    assert_eq!(cmd_out.undo_steps_added, 1);
    assert!(app
        .graph
        .part_defs
        .keys()
        .any(|id| id.short_name() == "LidarSensor"));

    // 3. Edit file intentionally introducing syntax error -> diagnostics report it; then fix it
    let bad_edit = execute_tool_call(
        &mut app,
        &ToolCall {
            id: "3".into(),
            name: "edit_file".into(),
            arguments: json!({
                "file": "vehicle.sysml",
                "old_text": "part def LidarSensor {\n    }",
                "new_text": "part def LidarSensor { part broken : ;"
            }),
        },
    );
    assert!(!bad_edit.is_error, "{}", bad_edit.result_json);
    let bad_val: Value = serde_json::from_str(&bad_edit.result_json).unwrap();
    assert!(
        bad_val["file_errors"].as_u64().unwrap() >= 1,
        "expected syntax error in diagnostics: {}",
        bad_edit.result_json
    );

    let fix_edit = execute_tool_call(
        &mut app,
        &ToolCall {
            id: "4".into(),
            name: "edit_file".into(),
            arguments: json!({
                "file": "vehicle.sysml",
                "old_text": "part def LidarSensor { part broken : ;",
                "new_text": "part def LidarSensor {\n    }"
            }),
        },
    );
    let fix_val: Value = serde_json::from_str(&fix_edit.result_json).unwrap();
    assert_eq!(fix_val["file_errors"].as_u64().unwrap(), 0);

    // 4. Create new file and verify constraints
    let new_file = execute_tool_call(
        &mut app,
        &ToolCall {
            id: "5".into(),
            name: "create_file".into(),
            arguments: json!({
                "file": "telemetry.sysml",
                "content": "package Telemetry { part def RadioLink; }\n"
            }),
        },
    );
    assert!(!new_file.is_error);
    assert!(app.graph.packages.keys().any(|p| p.as_str() == "Telemetry"));

    let verify_out = execute_tool_call(
        &mut app,
        &ToolCall {
            id: "6".into(),
            name: "verify_constraints".into(),
            arguments: json!({}),
        },
    );
    assert!(!verify_out.is_error);

    // 5. Undo entire AI turn (4 mutating tool calls)
    app.llm.last_turn_undo_steps = cmd_out.undo_steps_added
        + bad_edit.undo_steps_added
        + fix_edit.undo_steps_added
        + new_file.undo_steps_added;
    app.undo_last_ai_turn();
    assert_eq!(app.llm.last_turn_undo_steps, 0);
    assert!(!app
        .graph
        .part_defs
        .keys()
        .any(|id| id.short_name() == "LidarSensor"));
    assert!(!app.graph.packages.keys().any(|p| p.as_str() == "Telemetry"));
}

#[test]
fn ai_tab_composer_and_send_button_stay_above_bottom_bar() {
    use super::ui::show_ai_tab;
    use super::{ChatEntry, LlmAssistantState};

    for &(font_size, with_history) in &[
        (14.5_f32, false),
        (14.5_f32, true),
        (22.0_f32, false),
        (22.0_f32, true),
    ] {
        let ctx = egui::Context::default();
        ctx.global_style_mut(|style| {
            style
                .text_styles
                .insert(egui::TextStyle::Body, egui::FontId::proportional(font_size));
            style.text_styles.insert(
                egui::TextStyle::Button,
                egui::FontId::proportional(font_size),
            );
        });

        let mut llm = LlmAssistantState {
            prompt_draft: "line 1\nline 2\nline 3\nline 4\nline 5\nline 6".into(),
            ..Default::default()
        };
        if with_history {
            for i in 0..8 {
                llm.chat_log.push(ChatEntry::User(format!("Question {i}")));
                llm.chat_log
                    .push(ChatEntry::Assistant(format!("Detailed answer {i}")));
            }
        }

        let mut bottom_bar_top = 0.0_f32;
        let mut inspector_rect = egui::Rect::NOTHING;
        let mut inspector_min_rect = egui::Rect::NOTHING;

        for _ in 0..3 {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 640.0),
                )),
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                let bottom_resp = egui::Panel::bottom("syssur_bottom_bar").show(ui, |ui| {
                    ui.label("Cmd:");
                });
                bottom_bar_top = bottom_resp.response.rect.top();

                let right_resp = egui::Panel::right("syssur_right_inspector")
                    .default_size(340.0)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("AI Assistant");
                        });
                        ui.separator();
                        let _ = show_ai_tab(
                            ui,
                            &mut llm,
                            "Active file: vehicle.sysml • Selected: RoverSystem::veryLongElementPath",
                            false,
                            crate::i18n::Locale::En,
                        );
                        inspector_min_rect = ui.min_rect();
                    });
                inspector_rect = right_resp.response.rect;
            });
            out.textures_delta.clear();
        }

        assert!(
            inspector_rect.bottom() <= bottom_bar_top + 0.5,
            "right inspector (bottom={}) overlapped bottom bar (top={}) for font_size={font_size}, with_history={with_history}",
            inspector_rect.bottom(),
            bottom_bar_top
        );
        assert!(
            inspector_min_rect.bottom() <= bottom_bar_top + 0.5,
            "AI tab contents (min_rect.bottom={}) overflowed behind bottom bar (top={}) for font_size={font_size}, with_history={with_history}",
            inspector_min_rect.bottom(),
            bottom_bar_top
        );
    }
}

#[test]
fn detect_parsers_and_priority_pick_cli_then_local_then_env() {
    use super::detect::{
        apply_detected_backend, parse_cli_models_output, parse_copilot_help_models,
        parse_gemini_api_models_json, parse_ollama_tags_json, parse_openai_models_json,
        pick_preferred_backend, DetectedBackend, DetectedSourceKind,
    };
    use super::protocol::{build_list_models_request, parse_list_models_response};

    let ollama_models = parse_ollama_tags_json(
        r#"{"models":[{"name":"qwen2.5-coder:14b"},{"name":"llama3.2:latest"}]}"#,
    );
    assert_eq!(
        ollama_models,
        vec![
            "qwen2.5-coder:14b".to_string(),
            "llama3.2:latest".to_string()
        ]
    );

    let lms_models = parse_openai_models_json(
        r#"{"object":"list","data":[{"id":"deepseek-r1-distill"},{"id":"qwen2.5-7b"}]}"#,
    );
    assert_eq!(
        lms_models,
        vec!["deepseek-r1-distill".to_string(), "qwen2.5-7b".to_string()]
    );

    let gemini_api_models = parse_gemini_api_models_json(
        r#"{"models":[
            {"name":"models/gemini-3-flash-preview","supportedGenerationMethods":["generateContent"]},
            {"name":"models/embedding-001","supportedGenerationMethods":["embedContent"]},
            {"name":"models/gemini-3-pro-preview","supportedGenerationMethods":["generateContent"]}
        ]}"#,
    );
    assert_eq!(
        gemini_api_models,
        vec![
            "gemini-3-flash-preview".to_string(),
            "gemini-3-pro-preview".to_string()
        ]
    );

    let agy_table = "Available models:\n  NAME                  DESCRIPTION\n- gemini-3.7-flash-high Fast model\nI1203 22:00:00 log line ignored\nERROR: ignored\n* claude-opus-4-6       Reasoning model\n  gemini-3.7-flash-high Duplicate\n";
    assert_eq!(
        parse_cli_models_output(agy_table),
        vec![
            "gemini-3.7-flash-high".to_string(),
            "claude-opus-4-6".to_string()
        ]
    );
    assert_eq!(
        parse_cli_models_output(r#"[{"id":"gemini-3-flash-preview"},{"id":"claude-sonnet-4-6"}]"#),
        vec![
            "gemini-3-flash-preview".to_string(),
            "claude-sonnet-4-6".to_string()
        ]
    );

    let copilot_help = concat!(
        "Options:\n",
        "  --output-format <format>   Output format (choices: \"text\", \"json\")\n",
        "  \x1b[1m--model\x1b[0m <model>            AI model to use (choices:\n",
        "                             \"claude-sonnet-4.5\", \"gpt-5\", \"auto\")\n",
        "  -p, --prompt <prompt>      Execute a prompt non-interactively\n"
    );
    assert_eq!(
        parse_copilot_help_models(copilot_help),
        vec![
            "claude-sonnet-4.5".to_string(),
            "gpt-5".to_string(),
            "auto".to_string()
        ]
    );
    assert!(parse_copilot_help_models(
        "Options:\n  --model <model>   AI model to use\n  -p <prompt>\n"
    )
    .is_empty());

    // List-models HTTP builders & parsers
    let mut cfg_gem = LlmConfig::default();
    cfg_gem.apply_preset(LlmProviderPreset::Gemini);
    cfg_gem.api_key = "AIza-test".into();
    let list_req = build_list_models_request(&cfg_gem).unwrap();
    assert_eq!(
        list_req.url,
        "https://generativelanguage.googleapis.com/v1beta/models"
    );
    assert_eq!(list_req.headers.get("x-goog-api-key"), Some("AIza-test"));
    let parsed_list = parse_list_models_response(
        WireProtocol::Gemini,
        200,
        r#"{"models":[{"name":"models/gemini-3-flash-preview"}]}"#,
    )
    .unwrap();
    assert_eq!(parsed_list, vec!["gemini-3-flash-preview".to_string()]);

    let env_backend = DetectedBackend {
        preset: LlmProviderPreset::OpenAi,
        kind: DetectedSourceKind::EnvVar,
        label: "OpenAI".into(),
        detail: "$OPENAI_API_KEY".into(),
        binary_path: None,
        models: vec![],
    };
    let local_backend = DetectedBackend {
        preset: LlmProviderPreset::Ollama,
        kind: DetectedSourceKind::LocalServer,
        label: "Ollama (Local)".into(),
        detail: "localhost:11434".into(),
        binary_path: None,
        models: ollama_models.clone(),
    };
    let cli_backend = DetectedBackend {
        preset: LlmProviderPreset::ClaudeCli,
        kind: DetectedSourceKind::CliAgent,
        label: "Claude Code (CLI)".into(),
        detail: "/usr/local/bin/claude".into(),
        binary_path: Some("/usr/local/bin/claude".into()),
        models: vec![],
    };

    let only_env = vec![env_backend.clone()];
    assert_eq!(
        pick_preferred_backend(&only_env).unwrap().preset,
        LlmProviderPreset::OpenAi
    );

    let env_and_local = vec![env_backend.clone(), local_backend.clone()];
    assert_eq!(
        pick_preferred_backend(&env_and_local).unwrap().preset,
        LlmProviderPreset::Ollama
    );

    let all_three = vec![env_backend, local_backend.clone(), cli_backend.clone()];
    let best = pick_preferred_backend(&all_three).unwrap();
    assert_eq!(best.preset, LlmProviderPreset::ClaudeCli);

    let mut cfg = LlmConfig::default();
    apply_detected_backend(&mut cfg, best);
    assert_eq!(cfg.preset, LlmProviderPreset::ClaudeCli);
    assert_eq!(cfg.cli_command, "/usr/local/bin/claude");
    assert_eq!(cfg.model, "");

    let cli_with_models = DetectedBackend {
        models: vec!["claude-sonnet-test".into()],
        ..cli_backend
    };
    apply_detected_backend(&mut cfg, &cli_with_models);
    assert_eq!(cfg.model, "claude-sonnet-test");

    apply_detected_backend(&mut cfg, &local_backend);
    assert_eq!(cfg.preset, LlmProviderPreset::Ollama);
    assert_eq!(cfg.base_url, "http://localhost:11434");
    assert_eq!(cfg.model, "qwen2.5-coder:14b");
}

#[test]
fn cli_agents_only_edit_files_unless_all_tools_are_allowed() {
    use super::cli_agent::build_cli_invocation;
    for (preset, edit_only, unrestricted) in [
        (
            LlmProviderPreset::AntigravityCli,
            ["--mode", "accept-edits"],
            "--dangerously-skip-permissions",
        ),
        (
            LlmProviderPreset::GeminiCli,
            ["--approval-mode", "auto_edit"],
            "--yolo",
        ),
        (
            LlmProviderPreset::CopilotCli,
            ["--allow-tool", "write"],
            "--allow-all-tools",
        ),
    ] {
        let mut cfg = LlmConfig::default();
        cfg.apply_preset(preset);
        let args = build_cli_invocation(&cfg, "p", "/tmp/w", None)
            .unwrap()
            .args;
        assert!(args.windows(2).any(|w| w == edit_only), "{args:?}");
        assert!(!args.iter().any(|a| a == unrestricted), "{args:?}");

        cfg.cli_allow_all_tools = true;
        let args = build_cli_invocation(&cfg, "p", "/tmp/w", None)
            .unwrap()
            .args;
        assert!(args.iter().any(|a| a == unrestricted), "{args:?}");
    }
}

#[test]
fn cli_agent_invocation_output_parsing_and_workspace_diff() {
    use super::cli_agent::{
        build_cli_invocation, diff_workspace_files, parse_cli_stdout, parse_stderr_status,
        parse_stream_line, strip_ansi,
    };
    use std::collections::BTreeMap;

    // 0. Antigravity (agy) CLI invocation + JSON/NDJSON parsing + status
    let mut cfg = LlmConfig::default();
    cfg.apply_preset(LlmProviderPreset::AntigravityCli);
    cfg.cli_command = "/home/user/.local/bin/agy".into();
    cfg.model = "gemini-3.7-flash-high".into();
    let inv_agy =
        build_cli_invocation(&cfg, "Create vehicle model", "/tmp/w0", Some("conv_1")).unwrap();
    assert_eq!(inv_agy.program, "/home/user/.local/bin/agy");
    assert!(inv_agy
        .args
        .windows(2)
        .any(|w| w == ["--mode", "accept-edits"]));
    assert!(inv_agy
        .args
        .windows(2)
        .any(|w| w == ["--model", "gemini-3.7-flash-high"]));
    assert!(inv_agy.args.windows(2).any(|w| w == ["--resume", "conv_1"]));
    let (agy_text, agy_sid) = parse_cli_stdout(
        LlmProviderPreset::AntigravityCli,
        r#"{"result":"Vehicle model ready.","conversation_id":"conv_9"}"#,
    );
    assert_eq!(agy_text, "Vehicle model ready.");
    assert_eq!(agy_sid.as_deref(), Some("conv_9"));
    assert_eq!(
        parse_stream_line(
            LlmProviderPreset::AntigravityCli,
            r#"{"type":"tool_call","name":"write_file"}"#
        )
        .as_deref(),
        Some("Antigravity (agy): calling write_file...")
    );
    assert_eq!(
        parse_stderr_status(
            LlmProviderPreset::GeminiCli,
            "Attempt 1 failed with status 503. Retrying with backoff..."
        )
        .as_deref(),
        Some("Gemini CLI: model busy (503 retrying...)")
    );

    // 1. Claude CLI invocation + stream-json / single JSON parsing
    cfg.apply_preset(LlmProviderPreset::ClaudeCli);
    cfg.cli_command = "/opt/bin/claude".into();
    cfg.model = "claude-sonnet-4-20250514".into();
    let inv = build_cli_invocation(&cfg, "Add Radar part", "/tmp/w1", Some("sess_42")).unwrap();
    assert_eq!(inv.program, "/opt/bin/claude");
    assert!(inv.args.windows(2).any(|w| w == ["--resume", "sess_42"]));
    assert!(inv
        .args
        .windows(2)
        .any(|w| w == ["--output-format", "stream-json"]));

    let (text, sid) = parse_cli_stdout(
        LlmProviderPreset::ClaudeCli,
        r#"{"result":"Added Radar part.","session_id":"sess_99"}"#,
    );
    assert_eq!(text, "Added Radar part.");
    assert_eq!(sid.as_deref(), Some("sess_99"));

    // 2. Gemini CLI invocation + stream-json NDJSON + single JSON parsing + ANSI strip
    cfg.apply_preset(LlmProviderPreset::GeminiCli);
    let inv_gem = build_cli_invocation(&cfg, "Check reqs", "/tmp/w1", None).unwrap();
    assert_eq!(inv_gem.program, "gemini");
    assert!(inv_gem.args.contains(&"--skip-trust".to_string()));
    assert!(inv_gem
        .args
        .windows(2)
        .any(|w| w == ["--output-format", "stream-json"]));
    let (gtext, gsid) = parse_cli_stdout(
        LlmProviderPreset::GeminiCli,
        "YOLO mode is enabled.\n{\"response\":\"All requirements checked.\",\"session_id\":\"gem_1\"}",
    );
    assert_eq!(gtext, "All requirements checked.");
    assert_eq!(gsid.as_deref(), Some("gem_1"));

    let gem_ndjson = concat!(
        "{\"type\":\"init\",\"session_id\":\"gem_nd_2\",\"model\":\"gemini-2.5-pro\"}\n",
        "{\"type\":\"tool_use\",\"tool_name\":\"write_file\"}\n",
        "{\"type\":\"tool_result\",\"status\":\"success\"}\n",
        "{\"type\":\"message\",\"role\":\"assistant\",\"content\":\"Created \",\"delta\":true}\n",
        "{\"type\":\"message\",\"role\":\"assistant\",\"content\":\"vehicle model.\",\"delta\":true}\n",
        "{\"type\":\"result\",\"status\":\"success\"}\n"
    );
    let (nd_text, nd_sid) = parse_cli_stdout(LlmProviderPreset::GeminiCli, gem_ndjson);
    assert_eq!(nd_text, "Created vehicle model.");
    assert_eq!(nd_sid.as_deref(), Some("gem_nd_2"));
    assert_eq!(
        parse_stream_line(
            LlmProviderPreset::GeminiCli,
            r#"{"type":"tool_use","tool_name":"write_file"}"#
        )
        .as_deref(),
        Some("Gemini CLI: calling write_file...")
    );
    assert_eq!(strip_ansi("\x1b[31mError\x1b[0m"), "Error");

    // 3. Codex CLI JSONL event parsing
    cfg.apply_preset(LlmProviderPreset::CodexCli);
    let inv_cdx = build_cli_invocation(&cfg, "Verify model", "/tmp/w1", None).unwrap();
    assert_eq!(inv_cdx.program, "codex");
    assert!(inv_cdx.args.contains(&"exec".to_string()));
    let (ctext, csid) = parse_cli_stdout(
        LlmProviderPreset::CodexCli,
        "{\"type\":\"thread.started\",\"thread_id\":\"th_7\"}\n{\"type\":\"item.completed\",\"item\":{\"type\":\"agent_message\",\"text\":\"Done.\"}}\n",
    );
    assert_eq!(ctext, "Done.");
    assert_eq!(csid.as_deref(), Some("th_7"));

    // 3b. Copilot CLI invocation, config round-trip, streaming & JSONL parsing
    assert_eq!(
        LlmProviderPreset::CopilotCli.display_name(),
        "GitHub Copilot (CLI)"
    );
    assert_eq!(
        LlmProviderPreset::CopilotCli.cli_binary_name(),
        Some("copilot")
    );
    assert!(LlmProviderPreset::CopilotCli.is_cli_agent());
    assert_eq!(
        LlmProviderPreset::CopilotCli.protocol(),
        WireProtocol::CliAgent
    );
    cfg.apply_preset(LlmProviderPreset::CopilotCli);
    assert_eq!(cfg.model, "");
    let copilot_json = cfg.to_persisted_json().unwrap();
    let copilot_loaded = LlmConfig::from_persisted_json(&copilot_json).unwrap();
    assert_eq!(copilot_loaded.preset, LlmProviderPreset::CopilotCli);
    assert_eq!(copilot_loaded.model, "");

    cfg.cli_command = "/home/user/.copilot/bin/copilot".into();
    cfg.model = "claude-sonnet-4.5".into();
    cfg.cli_extra_args = "--no-alt-screen".into();
    let inv_cp =
        build_cli_invocation(&cfg, "Add LidarSensor", "/tmp/w_copilot", Some("cp_sess_1")).unwrap();
    assert_eq!(inv_cp.program, "/home/user/.copilot/bin/copilot");
    assert!(inv_cp
        .args
        .windows(2)
        .any(|w| w == ["-p", "Add LidarSensor"]));
    assert!(inv_cp
        .args
        .windows(2)
        .any(|w| w == ["--output-format", "json"]));
    assert!(inv_cp
        .args
        .windows(2)
        .any(|w| w == ["--add-dir", "/tmp/w_copilot"]));
    assert!(inv_cp
        .args
        .windows(2)
        .any(|w| w == ["--model", "claude-sonnet-4.5"]));
    assert!(inv_cp
        .args
        .windows(2)
        .any(|w| w == ["--resume", "cp_sess_1"]));
    assert!(inv_cp.args.contains(&"--no-alt-screen".to_string()));

    assert_eq!(
        parse_stream_line(
            LlmProviderPreset::CopilotCli,
            r#"{"type":"session.start","data":{"sessionId":"cp_1","selectedModel":"gpt-5"}}"#
        )
        .as_deref(),
        Some("GitHub Copilot (CLI): using gpt-5")
    );
    assert_eq!(
        parse_stream_line(
            LlmProviderPreset::CopilotCli,
            r#"{"type":"tool.execution_start","data":{"toolName":"edit"}}"#
        )
        .as_deref(),
        Some("GitHub Copilot (CLI): calling edit...")
    );
    assert_eq!(
        parse_stream_line(
            LlmProviderPreset::CopilotCli,
            r#"{"type":"tool.execution_complete","data":{"success":true}}"#
        )
        .as_deref(),
        Some("GitHub Copilot (CLI): tool done")
    );
    assert_eq!(
        parse_stream_line(
            LlmProviderPreset::CopilotCli,
            r#"{"type":"tool.execution_complete","data":{"success":false}}"#
        )
        .as_deref(),
        Some("GitHub Copilot (CLI): tool failed")
    );
    assert_eq!(
        parse_stream_line(
            LlmProviderPreset::CopilotCli,
            r#"{"type":"assistant.message","data":{"content":"Done"}}"#
        )
        .as_deref(),
        Some("GitHub Copilot (CLI): writing response...")
    );
    assert_eq!(
        parse_stream_line(
            LlmProviderPreset::CopilotCli,
            r#"{"type":"session.task_complete","data":{"summary":"Finished"}}"#
        )
        .as_deref(),
        Some("GitHub Copilot (CLI): finalizing...")
    );
    assert_eq!(
        parse_stream_line(
            LlmProviderPreset::CopilotCli,
            r#"{"type":"session.error","data":{"message":"auth expired"}}"#
        )
        .as_deref(),
        Some("GitHub Copilot (CLI): error (auth expired)")
    );

    let copilot_jsonl = concat!(
        "{\"type\":\"session.start\",\"data\":{\"sessionId\":\"cp_42\",\"selectedModel\":\"claude-sonnet-4.5\"}}\n",
        "{\"type\":\"assistant.message_delta\",\"data\":{\"deltaContent\":\"Added \"}}\n",
        "{\"type\":\"assistant.message\",\"data\":{\"content\":\"Added LidarSensor to Vehicle.\"}}\n",
        "{\"type\":\"session.task_complete\",\"data\":{\"summary\":\"Summary only fallback\"}}\n"
    );
    let (cp_text, cp_sid) = parse_cli_stdout(LlmProviderPreset::CopilotCli, copilot_jsonl);
    assert_eq!(cp_text, "Added LidarSensor to Vehicle.");
    assert_eq!(cp_sid.as_deref(), Some("cp_42"));

    let (cp_sum_text, cp_sum_sid) = parse_cli_stdout(
        LlmProviderPreset::CopilotCli,
        "{\"type\":\"session.start\",\"data\":{\"sessionId\":\"cp_9\"}}\n{\"type\":\"session.task_complete\",\"data\":{\"summary\":\"Updated views.sysml.\"}}\n",
    );
    assert_eq!(cp_sum_text, "Updated views.sysml.");
    assert_eq!(cp_sum_sid.as_deref(), Some("cp_9"));
    assert_eq!(
        parse_cli_stdout(LlmProviderPreset::CopilotCli, "Plain Copilot reply\n").0,
        "Plain Copilot reply"
    );

    // 4. OpenCode CLI invocation + plain text fallback
    cfg.apply_preset(LlmProviderPreset::OpenCodeCli);
    let inv_oc = build_cli_invocation(&cfg, "List parts", "/tmp/w1", None).unwrap();
    assert_eq!(inv_oc.program, "opencode");
    assert_eq!(
        parse_cli_stdout(LlmProviderPreset::OpenCodeCli, "Plain reply\n").0,
        "Plain reply"
    );

    // 5. Workspace diff only captures .sysml and .kerml edits/creations
    let before = BTreeMap::from([
        ("vehicle.sysml".to_string(), "package V {}".to_string()),
        ("unchanged.sysml".to_string(), "package U {}".to_string()),
    ]);
    let after = BTreeMap::from([
        (
            "vehicle.sysml".to_string(),
            "package V { part def Radar; }".to_string(),
        ),
        ("unchanged.sysml".to_string(), "package U {}".to_string()),
        (
            "sensors.sysml".to_string(),
            "package Sensors {}".to_string(),
        ),
        ("scratch.txt".to_string(), "ignore me".to_string()),
    ]);
    let (modified, created) = diff_workspace_files(&before, &after);
    assert_eq!(
        modified,
        vec![(
            "vehicle.sysml".to_string(),
            "package V { part def Radar; }".to_string()
        )]
    );
    assert_eq!(
        created,
        vec![(
            "sensors.sysml".to_string(),
            "package Sensors {}".to_string()
        )]
    );
}

#[test]
fn settings_window_renders_ai_assistant_tab_with_detected_backends() {
    use super::detect::{DetectedBackend, DetectedSourceKind};
    use super::ui::show_ai_settings_panel;
    use super::LlmAssistantState;

    let mut llm = LlmAssistantState {
        detected_backends: vec![
            DetectedBackend {
                preset: LlmProviderPreset::ClaudeCli,
                kind: DetectedSourceKind::CliAgent,
                label: "Claude Code (CLI)".into(),
                detail: "/usr/local/bin/claude".into(),
                binary_path: Some("/usr/local/bin/claude".into()),
                models: vec![],
            },
            DetectedBackend {
                preset: LlmProviderPreset::Ollama,
                kind: DetectedSourceKind::LocalServer,
                label: "Ollama (Local)".into(),
                detail: "localhost:11434 (2 models)".into(),
                binary_path: None,
                models: vec!["qwen2.5-coder:14b".into(), "llama3.2:latest".into()],
            },
        ],
        ..Default::default()
    };
    llm.config.apply_preset(LlmProviderPreset::Ollama);

    let ctx = egui::Context::default();
    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1024.0, 720.0),
        )),
        ..Default::default()
    };
    let mut out = ctx.run_ui(raw, |ui| {
        egui::Window::new("Settings").show(ui.ctx(), |ui| {
            let _ = show_ai_settings_panel(ui, &mut llm, crate::i18n::Locale::En);
        });
    });
    out.textures_delta.clear();
}

#[test]
fn vscode_copilot_lm_bridge_protocol_detection_and_tool_loop_work() {
    use super::detect::{pick_preferred_backend, DetectedBackend, DetectedSourceKind};
    use crate::vscode::{encode_tools_for_host, encode_wire_messages_for_host, HostLmModelInfo};

    let mut cfg = LlmConfig::default();
    cfg.apply_preset(LlmProviderPreset::VsCodeCopilot);
    assert_eq!(cfg.preset.protocol(), WireProtocol::VsCodeLm);

    let detected = vec![
        DetectedBackend {
            preset: LlmProviderPreset::Ollama,
            kind: DetectedSourceKind::LocalServer,
            label: "Ollama".into(),
            detail: "localhost".into(),
            binary_path: None,
            models: vec!["qwen2.5-coder".into()],
        },
        DetectedBackend {
            preset: LlmProviderPreset::VsCodeCopilot,
            kind: DetectedSourceKind::HostBridge,
            label: "VS Code Copilot (LM API)".into(),
            detail: "2 models".into(),
            binary_path: None,
            models: vec!["copilot-gpt-4o".into(), "copilot-claude-sonnet".into()],
        },
    ];
    let preferred = pick_preferred_backend(&detected).expect("preferred host bridge");
    assert_eq!(preferred.preset, LlmProviderPreset::VsCodeCopilot);

    let wire = vec![
        LlmMessage::User("Add Sensor".into()),
        LlmMessage::Assistant {
            text: "Editing".into(),
            tool_calls: vec![ToolCall {
                id: "tc_1".into(),
                name: "list_files".into(),
                arguments: json!({}),
            }],
        },
        LlmMessage::ToolResult {
            call_id: "tc_1".into(),
            name: "list_files".into(),
            content: r#"{"files":[]}"#.into(),
            is_error: false,
        },
    ];
    let host_msgs = encode_wire_messages_for_host(&wire);
    assert_eq!(host_msgs.len(), 3);
    assert_eq!(host_msgs[0].role, "user");
    assert_eq!(host_msgs[1].role, "assistant");
    assert_eq!(host_msgs[1].tool_calls.len(), 1);
    assert_eq!(host_msgs[2].role, "tool");
    assert_eq!(host_msgs[2].tool_call_id.as_deref(), Some("tc_1"));

    let host_tools = encode_tools_for_host(&sysml_tool_specs());
    assert!(!host_tools.is_empty());

    // Keep test hermetic from any developer `~/.config/syssur/llm.json` on disk.
    let mut app = SyssurApp {
        llm: super::LlmAssistantState::default(),
        ..Default::default()
    };
    app.handle_vscode_lm_models(
        vec![HostLmModelInfo {
            id: "copilot-gpt-4o".into(),
            name: "GPT-4o".into(),
            vendor: "copilot".into(),
            family: "gpt-4o".into(),
        }],
        None,
    );
    assert_eq!(app.llm.config.preset, LlmProviderPreset::VsCodeCopilot);
    assert_eq!(app.llm.config.model, "copilot-gpt-4o");

    // When a saved user config exists, handle_vscode_lm_models must preserve it.
    let mut saved_cfg = LlmConfig::default();
    saved_cfg.apply_preset(LlmProviderPreset::OpenAi);
    app.llm = super::LlmAssistantState::new_with_source(saved_cfg, true);
    app.handle_vscode_lm_models(
        vec![HostLmModelInfo {
            id: "copilot-gpt-4o".into(),
            name: "GPT-4o".into(),
            vendor: "copilot".into(),
            family: "gpt-4o".into(),
        }],
        None,
    );
    assert_eq!(app.llm.config.preset, LlmProviderPreset::OpenAi);

    // Restore VsCodeCopilot state for turn-result handling check.
    app.llm = super::LlmAssistantState::default();
    app.llm
        .config
        .apply_preset(LlmProviderPreset::VsCodeCopilot);
    app.llm.config.model = "copilot-gpt-4o".into();

    let ctx = egui::Context::default();
    app.llm
        .wire_messages
        .push(LlmMessage::User("Check files".into()));
    app.llm.next_gen = 1;
    app.llm.vscode_in_flight_req = Some((77, 1));
    assert!(app.llm.is_busy());
    app.handle_vscode_lm_turn_result(77, true, Some("All good.".into()), Vec::new(), None, &ctx);
    assert!(!app.llm.is_busy());
    assert!(app
        .llm
        .wire_messages
        .iter()
        .any(|m| matches!(m, LlmMessage::Assistant { text, .. } if text == "All good.")));
}

#[test]
fn llm_runtime_filtering_and_config_sanitization_match_host_capabilities() {
    use super::config::LlmRuntime;

    assert!(LlmProviderPreset::CopilotCli.is_supported_in_runtime(LlmRuntime::Desktop));
    assert!(!LlmProviderPreset::CopilotCli.is_supported_in_runtime(LlmRuntime::BrowserWasm));
    assert!(!LlmProviderPreset::CopilotCli.is_supported_in_runtime(LlmRuntime::VsCodeWebview));

    assert!(!LlmProviderPreset::VsCodeCopilot.is_supported_in_runtime(LlmRuntime::Desktop));
    assert!(!LlmProviderPreset::VsCodeCopilot.is_supported_in_runtime(LlmRuntime::BrowserWasm));
    assert!(LlmProviderPreset::VsCodeCopilot.is_supported_in_runtime(LlmRuntime::VsCodeWebview));

    for http in [
        LlmProviderPreset::OpenAi,
        LlmProviderPreset::Anthropic,
        LlmProviderPreset::Gemini,
        LlmProviderPreset::OpenRouter,
        LlmProviderPreset::Mistral,
        LlmProviderPreset::Ollama,
        LlmProviderPreset::LmStudio,
        LlmProviderPreset::CustomOpenAi,
    ] {
        assert!(http.is_supported_in_runtime(LlmRuntime::Desktop));
        assert!(http.is_supported_in_runtime(LlmRuntime::BrowserWasm));
        assert!(http.is_supported_in_runtime(LlmRuntime::VsCodeWebview));
    }

    let mut cfg = LlmConfig::default();
    cfg.apply_preset(LlmProviderPreset::CopilotCli);
    assert!(cfg.sanitize_for_runtime(LlmRuntime::BrowserWasm));
    assert_eq!(cfg.preset, LlmProviderPreset::OpenAi);

    cfg.apply_preset(LlmProviderPreset::CopilotCli);
    assert!(cfg.sanitize_for_runtime(LlmRuntime::VsCodeWebview));
    assert_eq!(cfg.preset, LlmProviderPreset::VsCodeCopilot);

    cfg.apply_preset(LlmProviderPreset::VsCodeCopilot);
    assert!(cfg.sanitize_for_runtime(LlmRuntime::Desktop));
    assert_eq!(cfg.preset, LlmProviderPreset::OpenAi);
}

#[test]
fn ollama_protocol_uses_native_api_chat_with_num_ctx_and_legacy_v1_url() {
    use super::protocol::{build_list_models_request, parse_list_models_response};

    let mut cfg = LlmConfig::default();
    cfg.apply_preset(LlmProviderPreset::Ollama);
    cfg.model = "qwen4:latest".into();
    cfg.ollama_num_ctx = 65_536;

    let messages = vec![
        LlmMessage::User("Fix errors".into()),
        LlmMessage::Assistant {
            text: "Checking".into(),
            tool_calls: vec![ToolCall {
                id: "ollama_call_0".into(),
                name: "get_diagnostics".into(),
                arguments: json!({ "severity": "error" }),
            }],
        },
        LlmMessage::ToolResult {
            call_id: "ollama_call_0".into(),
            name: "get_diagnostics".into(),
            content: r#"{"errors":0}"#.into(),
            is_error: false,
        },
    ];

    let req = build_http_request(&cfg, "sys", &messages, &sysml_tool_specs()).expect("ollama req");
    assert_eq!(req.url, "http://localhost:11434/api/chat");
    assert_eq!(req.timeout, Some(std::time::Duration::from_secs(300)));
    let body: Value = serde_json::from_slice(&req.body).unwrap();
    assert_eq!(body["model"], "qwen4:latest");
    assert_eq!(body["stream"], false);
    assert_eq!(body["options"]["num_ctx"], 65_536);
    assert!(body["messages"][2]["tool_calls"][0]["function"]["arguments"].is_object());
    assert_eq!(body["messages"][3]["role"], "tool");
    assert_eq!(body["messages"][3]["tool_name"], "get_diagnostics");

    // Legacy `/v1` base URL seamlessly maps to native endpoints and omits `options` when 0.
    cfg.base_url = "http://localhost:11434/v1".into();
    cfg.ollama_num_ctx = 0;
    let legacy_req =
        build_http_request(&cfg, "sys", &messages, &sysml_tool_specs()).expect("legacy req");
    assert_eq!(legacy_req.url, "http://localhost:11434/api/chat");
    let legacy_body: Value = serde_json::from_slice(&legacy_req.body).unwrap();
    assert!(legacy_body.get("options").is_none());

    let tags_req = build_list_models_request(&cfg).expect("ollama tags req");
    assert_eq!(tags_req.url, "http://localhost:11434/api/tags");
    let models = parse_list_models_response(
        WireProtocol::Ollama,
        200,
        r#"{"models":[{"name":"qwen4:latest"},{"name":"qwen2.5-coder:14b"}]}"#,
    )
    .expect("parse ollama tags");
    assert_eq!(models, vec!["qwen4:latest", "qwen2.5-coder:14b"]);

    // Parses object and string tool call arguments cleanly.
    let resp = parse_http_response(
        WireProtocol::Ollama,
        200,
        r#"{
            "message": {
                "role": "assistant",
                "content": "Inspecting",
                "tool_calls": [
                    {"function": {"name": "list_elements", "arguments": {"kind": "part_def"}}},
                    {"function": {"name": "get_file_source", "arguments": "{\"file\":\"a.sysml\"}"}}
                ]
            }
        }"#,
    )
    .expect("parse ollama resp");
    assert_eq!(resp.text, "Inspecting");
    assert_eq!(resp.tool_calls.len(), 2);
    assert_eq!(resp.tool_calls[0].arguments["kind"], "part_def");
    assert_eq!(resp.tool_calls[1].arguments["file"], "a.sysml");

    let err = parse_http_response(
        WireProtocol::Ollama,
        400,
        r#"{"error":"the prompt is longer than the context length currently available to the model"}"#,
    )
    .unwrap_err();
    assert!(err.contains("400") && err.contains("context length"));
}

#[test]
fn ollama_num_ctx_persists_and_clamps() {
    let mut cfg = LlmConfig::default();
    cfg.apply_preset(LlmProviderPreset::Ollama);

    cfg.ollama_num_ctx = 0;
    let raw = cfg.to_persisted_json().unwrap();
    assert_eq!(
        LlmConfig::from_persisted_json(&raw).unwrap().ollama_num_ctx,
        0
    );

    cfg.ollama_num_ctx = 512;
    let raw = cfg.to_persisted_json().unwrap();
    assert_eq!(
        LlmConfig::from_persisted_json(&raw).unwrap().ollama_num_ctx,
        2048
    );

    cfg.ollama_num_ctx = 5_000_000;
    let raw = cfg.to_persisted_json().unwrap();
    assert_eq!(
        LlmConfig::from_persisted_json(&raw).unwrap().ollama_num_ctx,
        1_048_576
    );

    cfg.ollama_num_ctx = 65_536;
    let raw = cfg.to_persisted_json().unwrap();
    assert_eq!(
        LlmConfig::from_persisted_json(&raw).unwrap().ollama_num_ctx,
        65_536
    );
}

#[test]
fn llm_tools_compact_and_paginate_elements_and_diagnostics() {
    let mut app = SyssurApp::default();

    let elem_out = execute_tool_call(
        &mut app,
        &ToolCall {
            id: "e1".into(),
            name: "list_elements".into(),
            arguments: json!({ "limit": 3, "offset": 0 }),
        },
    );
    assert!(!elem_out.is_error);
    assert!(!elem_out.result_json.contains("\n  "));
    let parsed_elems: Value = serde_json::from_str(&elem_out.result_json).unwrap();
    assert_eq!(parsed_elems["returned"], 3);
    assert!(parsed_elems["total"].as_u64().unwrap() > 3);
    assert_eq!(parsed_elems["truncated"], true);
    assert!(parsed_elems["counts_by_kind"].is_object());

    // Introduce a syntax error and verify diagnostics sort errors first & honor filters.
    let mut big_src = String::from("package BigPkg {\n");
    for i in 0..270 {
        big_src.push_str(&format!("    part def P{i} {{}}\n"));
    }
    big_src.push_str("    part broken = ;\n}\n");
    app.collab
        .open_file("big.sysml", &big_src)
        .expect("open big.sysml");
    app.reparse_and_relayout();

    let diag_out = execute_tool_call(
        &mut app,
        &ToolCall {
            id: "d1".into(),
            name: "get_diagnostics".into(),
            arguments: json!({ "file": "big.sysml", "limit": 5 }),
        },
    );
    let parsed_diags: Value = serde_json::from_str(&diag_out.result_json).unwrap();
    assert!(parsed_diags["errors"].as_u64().unwrap() >= 1);
    assert_eq!(parsed_diags["diagnostics"][0]["severity"], "error");
    assert!(parsed_diags["returned"].as_u64().unwrap() <= 5);

    let err_only = execute_tool_call(
        &mut app,
        &ToolCall {
            id: "d2".into(),
            name: "get_diagnostics".into(),
            arguments: json!({ "file": "big.sysml", "severity": "error" }),
        },
    );
    let parsed_err_only: Value = serde_json::from_str(&err_only.result_json).unwrap();
    assert!(parsed_err_only["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .all(|d| d["severity"] == "error"));

    let src_out = execute_tool_call(
        &mut app,
        &ToolCall {
            id: "s1".into(),
            name: "get_file_source".into(),
            arguments: json!({ "file": "big.sysml" }),
        },
    );
    let parsed_src: Value = serde_json::from_str(&src_out.result_json).unwrap();
    assert_eq!(parsed_src["truncated"], true);
    assert_eq!(parsed_src["start_line"], 1);
    assert_eq!(parsed_src["end_line"], 250);
    assert!(parsed_src["hint"].as_str().unwrap().contains("start_line"));
}

#[test]
fn wire_history_compaction_and_context_error_recovery() {
    use super::{compact_wire_messages_for_budget, is_context_length_error};

    let big_old = "x".repeat(5_000);
    let big_cur = "y".repeat(4_000);
    let mut messages = vec![
        LlmMessage::User("first".into()),
        LlmMessage::Assistant {
            text: "".into(),
            tool_calls: vec![ToolCall {
                id: "c1".into(),
                name: "list_elements".into(),
                arguments: json!({}),
            }],
        },
        LlmMessage::ToolResult {
            call_id: "c1".into(),
            name: "list_elements".into(),
            content: big_old,
            is_error: false,
        },
        LlmMessage::User("second".into()),
        LlmMessage::Assistant {
            text: "".into(),
            tool_calls: vec![ToolCall {
                id: "c2".into(),
                name: "get_diagnostics".into(),
                arguments: json!({}),
            }],
        },
        LlmMessage::ToolResult {
            call_id: "c2".into(),
            name: "get_diagnostics".into(),
            content: big_cur,
            is_error: false,
        },
    ];

    assert!(compact_wire_messages_for_budget(
        &mut messages,
        12_000,
        false
    ));
    if let LlmMessage::ToolResult { content, .. } = &messages[2] {
        assert!(content.contains("Compacted previous `list_elements`"));
    } else {
        panic!("expected ToolResult at index 2");
    }
    if let LlmMessage::ToolResult { content, .. } = &messages[5] {
        assert_eq!(content.len(), 4_000);
    } else {
        panic!("expected ToolResult at index 5");
    }

    assert!(compact_wire_messages_for_budget(&mut messages, 1_500, true));
    assert!(matches!(messages.first(), Some(LlmMessage::User(_))));
    if let Some(LlmMessage::ToolResult { content, .. }) = messages.last() {
        assert!(content.contains("Truncated `get_diagnostics`"));
    } else {
        panic!("expected ToolResult at end");
    }

    assert!(is_context_length_error(
        400,
        "LLM API error (HTTP 400): the prompt is longer than the context length currently available to the model"
    ));
    assert!(is_context_length_error(413, "Request too many tokens"));
    assert!(!is_context_length_error(401, "Invalid API key"));
    assert!(!is_context_length_error(500, "context length"));
}
