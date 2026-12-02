use super::config::{LlmConfig, LlmProviderPreset, WireProtocol};
use super::protocol::{build_http_request, parse_http_response, LlmMessage, ToolCall};
use super::tools::{build_system_prompt, execute_tool_call, sysml_tool_specs};
use crate::app::SyssurApp;
use serde_json::{json, Value};

#[test]
fn config_persistence_respects_remember_api_key_flag() {
    let mut cfg = LlmConfig::default();
    cfg.preset = LlmProviderPreset::OpenRouter;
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
    assert!(raw_with_key.contains("sk-or-secret-123"));
    let loaded_with_key = LlmConfig::from_persisted_json(&raw_with_key).expect("deserialize");
    assert_eq!(loaded_with_key.api_key, "sk-or-secret-123");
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

    let req = build_http_request(&cfg, "sys", &messages, &sysml_tool_specs()).expect("anthropic req");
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
        "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent"
    );
    assert_eq!(req.headers.get("x-goog-api-key"), Some("AIza-test"));
    let body: Value = serde_json::from_slice(&req.body).unwrap();
    assert!(body["tools"][0]["functionDeclarations"]
        .as_array()
        .unwrap()
        .len()
        >= 8);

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
    app.llm.last_turn_undo_steps =
        cmd_out.undo_steps_added + bad_edit.undo_steps_added + fix_edit.undo_steps_added + new_file.undo_steps_added;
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
    use super::LlmAssistantState;

    for &(font_size, settings_open) in &[
        (14.5_f32, false),
        (14.5_f32, true),
        (22.0_f32, false),
        (22.0_f32, true),
    ] {
        let ctx = egui::Context::default();
        ctx.global_style_mut(|style| {
            style.text_styles.insert(
                egui::TextStyle::Body,
                egui::FontId::proportional(font_size),
            );
            style.text_styles.insert(
                egui::TextStyle::Button,
                egui::FontId::proportional(font_size),
            );
        });

        let mut llm = LlmAssistantState::default();
        llm.settings_open = settings_open;
        llm.prompt_draft = "line 1\nline 2\nline 3\nline 4\nline 5\nline 6".into();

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
                        );
                        inspector_min_rect = ui.min_rect();
                    });
                inspector_rect = right_resp.response.rect;
            });
            out.textures_delta.clear();
        }

        assert!(
            inspector_rect.bottom() <= bottom_bar_top + 0.5,
            "right inspector (bottom={}) overlapped bottom bar (top={}) for font_size={font_size}, settings_open={settings_open}",
            inspector_rect.bottom(),
            bottom_bar_top
        );
        assert!(
            inspector_min_rect.bottom() <= bottom_bar_top + 0.5,
            "AI tab contents (min_rect.bottom={}) overflowed behind bottom bar (top={}) for font_size={font_size}, settings_open={settings_open}",
            inspector_min_rect.bottom(),
            bottom_bar_top
        );
    }
}
