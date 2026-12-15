use super::config::{LlmProviderPreset, LlmRuntime};
use super::detect::{apply_detected_backend, DetectedBackend};
use super::{ChatEntry, LlmAssistantState, LlmUiAction};
use crate::i18n::{tr, tr_args, FluentValue, Locale, TextKey};
use egui::{Color32, RichText, ScrollArea, TextEdit, Ui};

pub fn show_ai_tab(
    ui: &mut Ui,
    state: &mut LlmAssistantState,
    context_badge: &str,
    can_undo_ai: bool,
    locale: Locale,
) -> Option<LlmUiAction> {
    let mut action: Option<LlmUiAction> = None;
    let busy = state.is_busy();

    // 1. Header bar
    ui.horizontal_wrapped(|ui| {
        let model_trimmed = state.config.model.trim();
        let header_title = if model_trimmed.is_empty() {
            state.config.preset.display_name().to_string()
        } else {
            format!("{} • {}", state.config.preset.display_name(), model_trimmed)
        };
        ui.label(RichText::new(header_title).small().strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add_enabled(
                    !busy && !state.chat_log.is_empty(),
                    egui::Button::new(tr(locale, TextKey::AiClear)),
                )
                .clicked()
            {
                action = Some(LlmUiAction::ClearChat);
            }
            if ui
                .add_enabled(
                    can_undo_ai && !busy,
                    egui::Button::new(tr(locale, TextKey::AiUndo)),
                )
                .on_hover_text(tr(locale, TextKey::AiUndoTip))
                .clicked()
            {
                action = Some(LlmUiAction::UndoLastTurn);
            }
            if ui
                .button(tr(locale, TextKey::Settings))
                .on_hover_text(tr(locale, TextKey::AiSettingsTip))
                .clicked()
            {
                action = Some(LlmUiAction::OpenSettings);
            }
        });
    });

    ui.separator();

    // 2. Footer Composer (pinned to bottom of AI tab before CentralPanel fills remaining space)
    egui::Panel::bottom("syssur_ai_composer_footer")
        .frame(egui::Frame::NONE.inner_margin(egui::Margin {
            left: 0,
            right: 0,
            top: 6,
            bottom: 4,
        }))
        .show_separator_line(true)
        .show(ui, |ui| {
            let body_size = egui::TextStyle::Body.resolve(ui.style()).size;

            ui.horizontal(|ui| {
                ui.checkbox(
                    &mut state.include_context,
                    tr(locale, TextKey::AiIncludeContext),
                )
                .on_hover_text(context_badge);
                ui.add(egui::Label::new(RichText::new(context_badge).small().weak()).truncate());
            });

            let mut enter_send = false;
            ScrollArea::vertical()
                .id_salt("ai_prompt_scroll")
                .max_height((body_size * 5.5).max(76.0))
                .show(ui, |ui| {
                    let prompt_resp = ui.add(
                        TextEdit::multiline(&mut state.prompt_draft)
                            .desired_rows(3)
                            .desired_width(ui.available_width())
                            .hint_text(tr(locale, TextKey::AiPromptHint)),
                    );
                    enter_send = !busy
                        && prompt_resp.has_focus()
                        && ui.input(|i| !i.modifiers.shift && i.key_pressed(egui::Key::Enter));
                });

            ui.horizontal(|ui| {
                if busy {
                    if ui.button(tr(locale, TextKey::AiStop)).clicked() {
                        action = Some(LlmUiAction::Cancel);
                    }
                } else {
                    let can_send = !state.prompt_draft.trim().is_empty();
                    if ui
                        .add_enabled(can_send, egui::Button::new(tr(locale, TextKey::AiSend)))
                        .clicked()
                        || enter_send
                    {
                        let text = state.prompt_draft.trim().to_string();
                        if !text.is_empty() {
                            state.prompt_draft.clear();
                            action = Some(LlmUiAction::SendPrompt(text));
                        }
                    }
                }
            });
        });

    // 3. Scrollable Chat Timeline (fills remaining middle space)
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE)
        .show(ui, |ui| {
            ScrollArea::vertical()
                .id_salt("ai_chat_timeline")
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    if state.chat_log.is_empty() && !busy {
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(tr(locale, TextKey::AiEmptyHeading))
                                .small()
                                .weak(),
                        );
                        ui.add_space(4.0);
                        for key in [
                            TextKey::AiStarter1,
                            TextKey::AiStarter2,
                            TextKey::AiStarter3,
                        ] {
                            let starter = tr(locale, key);
                            if ui
                                .add(
                                    egui::Button::new(RichText::new(starter).small())
                                        .wrap_mode(egui::TextWrapMode::Wrap),
                                )
                                .clicked()
                            {
                                action = Some(LlmUiAction::SendPrompt(starter.to_string()));
                            }
                            ui.add_space(2.0);
                        }
                    }

                    for (idx, entry) in state.chat_log.iter().enumerate() {
                        match entry {
                            ChatEntry::User(txt) => {
                                egui::Frame::group(ui.style())
                                    .fill(Color32::from_rgb(38, 52, 74))
                                    .show(ui, |ui| {
                                        ui.set_width((ui.available_width() - 16.0).max(80.0));
                                        ui.label(
                                            RichText::new(tr(locale, TextKey::AiRoleUser))
                                                .small()
                                                .strong()
                                                .color(Color32::from_rgb(145, 200, 255)),
                                        );
                                        ui.label(txt);
                                    });
                            }
                            ChatEntry::Assistant(txt) => {
                                egui::Frame::group(ui.style())
                                    .fill(Color32::from_rgb(30, 34, 42))
                                    .show(ui, |ui| {
                                        ui.set_width((ui.available_width() - 16.0).max(80.0));
                                        ui.label(
                                            RichText::new("Syssur AI")
                                                .small()
                                                .strong()
                                                .color(Color32::from_rgb(130, 225, 175)),
                                        );
                                        ui.label(txt);
                                    });
                            }
                            ChatEntry::ToolActivity {
                                name,
                                summary,
                                output,
                                is_error,
                            } => {
                                let (icon, color) = if *is_error {
                                    ("!", Color32::from_rgb(245, 140, 140))
                                } else {
                                    ("*", Color32::from_rgb(145, 215, 165))
                                };
                                egui::CollapsingHeader::new(
                                    RichText::new(format!("[{icon}] {name}: {summary}"))
                                        .small()
                                        .color(color),
                                )
                                .id_salt(("llm_tool_entry", idx))
                                .default_open(false)
                                .show(ui, |ui| {
                                    ui.add(
                                        TextEdit::multiline(&mut output.as_str())
                                            .font(egui::TextStyle::Monospace)
                                            .desired_rows(4)
                                            .desired_width(ui.available_width()),
                                    );
                                });
                            }
                            ChatEntry::Error(err) => {
                                egui::Frame::group(ui.style())
                                    .fill(Color32::from_rgb(70, 30, 34))
                                    .show(ui, |ui| {
                                        ui.set_width((ui.available_width() - 16.0).max(80.0));
                                        ui.label(
                                            RichText::new(err)
                                                .small()
                                                .color(Color32::from_rgb(255, 165, 165)),
                                        );
                                    });
                            }
                        }
                        ui.add_space(4.0);
                    }

                    if let Some(ref status) = state.status_hint {
                        let elapsed = state
                            .cli_started_at
                            .map(|start| (ui.input(|i| i.time) - start).max(0.0) as u64);
                        ui.horizontal(|ui| {
                            ui.spinner();
                            let label = match elapsed {
                                Some(secs) => format!("{status} ({secs}s)"),
                                None => status.clone(),
                            };
                            ui.label(RichText::new(label).small().weak());
                        });
                    }

                    if !state.live_cli_log.is_empty() {
                        let log_text = state.live_cli_log.join("\n");
                        let log_title = tr_args(
                            locale,
                            "ai-cli-debug-log",
                            &[("count", FluentValue::from(state.live_cli_log.len()))],
                        );
                        egui::CollapsingHeader::new(RichText::new(log_title).small().weak())
                            .id_salt("ai_live_cli_debug_log")
                            .default_open(false)
                            .show(ui, |ui| {
                                ui.add(
                                    TextEdit::multiline(&mut log_text.as_str())
                                        .font(egui::TextStyle::Monospace)
                                        .desired_rows(6)
                                        .desired_width(ui.available_width()),
                                );
                            });
                    }
                });
        });

    action
}

/// Renders the AI Assistant configuration UI inside the Settings window.
pub fn show_ai_settings_panel(
    ui: &mut Ui,
    state: &mut LlmAssistantState,
    locale: Locale,
) -> Option<LlmUiAction> {
    let mut action: Option<LlmUiAction> = None;
    let runtime = LlmRuntime::current();
    state.config.sanitize_for_runtime(runtime);

    // 1. Detected Local Agents & Providers
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr(locale, TextKey::AiDetectedHeading)).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if state.detection_in_progress {
                    ui.spinner();
                } else if ui.small_button(tr(locale, TextKey::AiRescan)).clicked() {
                    action = Some(LlmUiAction::RescanBackends);
                }
            });
        });

        let backends: Vec<DetectedBackend> = state.detected_backends.clone();
        if backends.is_empty() {
            let msg = if state.detection_in_progress {
                tr(locale, TextKey::AiScanningHint)
            } else {
                tr(locale, TextKey::AiNoBackendsHint)
            };
            ui.label(RichText::new(msg).small().weak());
        } else {
            for (idx, backend) in backends.iter().enumerate() {
                let is_active = state.config.preset == backend.preset;
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("[{}]", backend.kind.badge()))
                            .small()
                            .strong()
                            .color(Color32::from_rgb(130, 200, 255)),
                    );
                    ui.label(RichText::new(&backend.label).strong());
                    ui.add(
                        egui::Label::new(RichText::new(&backend.detail).small().weak()).truncate(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let btn_text = if is_active {
                            tr(locale, TextKey::AiActive)
                        } else {
                            tr(locale, TextKey::AiUse)
                        };
                        if ui
                            .push_id(idx, |ui| ui.selectable_label(is_active, btn_text))
                            .inner
                            .clicked()
                        {
                            apply_detected_backend(&mut state.config, backend);
                            state.cli_session_id = None;
                            state.models_fetch_error = None;
                            state.user_modified_config = true;
                        }
                    });
                });
            }
        }
    });

    ui.add_space(6.0);

    // 2. Manual / Fine-Grained Provider Configuration
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.label(RichText::new(tr(locale, TextKey::AiProviderConfig)).strong());
        ui.horizontal(|ui| {
            ui.label(tr(locale, TextKey::AiProviderLabel));
            let selected_text = state.config.preset.display_name();
            egui::ComboBox::from_id_salt("settings_llm_provider_preset")
                .selected_text(selected_text)
                .show_ui(ui, |ui| {
                    for &preset in LlmProviderPreset::ALL {
                        if !preset.is_supported_in_runtime(runtime) {
                            continue;
                        }
                        if ui
                            .selectable_value(
                                &mut state.config.preset,
                                preset,
                                preset.display_name(),
                            )
                            .clicked()
                        {
                            state.config.apply_preset(preset);
                            state.cli_session_id = None;
                            state.models_fetch_error = None;
                            state.user_modified_config = true;
                        }
                    }
                });
        });

        if runtime == LlmRuntime::BrowserWasm {
            ui.label(
                RichText::new("Browser mode supports HTTP API providers. To use GitHub Copilot, open Syssur via the VS Code extension (.vsix) or the Desktop app.")
                    .small()
                    .color(ui.visuals().weak_text_color()),
            );
        }

        let available_models: Vec<String> = state
            .available_models_for(state.config.preset)
            .to_vec();
        let fetching_models = state.detection_in_progress || state.models_fetch_in_progress;

        if state.config.preset == LlmProviderPreset::VsCodeCopilot {
            ui.label(
                RichText::new("Uses your company GitHub Copilot license directly via VS Code's Language Model API (`vscode.lm`). No API keys or native binaries required.")
                    .small()
                    .color(ui.visuals().weak_text_color()),
            );
            ui.horizontal(|ui| {
                ui.label(tr(locale, TextKey::AiModelOverrideLabel));
                if ui
                    .add(
                        TextEdit::singleline(&mut state.config.model)
                            .hint_text(tr(locale, TextKey::AiDefaultCliConfigHint))
                            .desired_width(200.0),
                    )
                    .changed()
                {
                    state.user_modified_config = true;
                }
                if show_refresh_models_button(ui, fetching_models, locale) {
                    action = Some(LlmUiAction::FetchModels);
                }
            });
            show_available_models_selector(ui, state, &available_models, true, locale);
        } else if state.config.preset.is_cli_agent() {
            ui.label(
                RichText::new(tr(locale, TextKey::AiCliAuthHint))
                    .small()
                    .color(Color32::from_rgb(120, 210, 145)),
            );
            ui.horizontal(|ui| {
                ui.label(tr(locale, TextKey::AiCliBinaryLabel));
                let hint = state.config.preset.cli_binary_name().unwrap_or("");
                if ui
                    .add(
                        TextEdit::singleline(&mut state.config.cli_command)
                            .hint_text(hint)
                            .desired_width(250.0),
                    )
                    .changed()
                {
                    state.user_modified_config = true;
                }
            });
            ui.horizontal(|ui| {
                ui.label(tr(locale, TextKey::AiModelOverrideLabel));
                if ui
                    .add(
                        TextEdit::singleline(&mut state.config.model)
                            .hint_text(tr(locale, TextKey::AiDefaultCliConfigHint))
                            .desired_width(200.0),
                    )
                    .changed()
                {
                    state.user_modified_config = true;
                }
                if show_refresh_models_button(ui, fetching_models, locale) {
                    action = Some(LlmUiAction::FetchModels);
                }
            });
            show_available_models_selector(ui, state, &available_models, true, locale);
            ui.horizontal(|ui| {
                ui.label(tr(locale, TextKey::AiExtraFlagsLabel));
                if ui
                    .add(
                        TextEdit::singleline(&mut state.config.cli_extra_args)
                            .hint_text(tr(locale, TextKey::AiExtraFlagsHint))
                            .desired_width(240.0),
                    )
                    .changed()
                {
                    state.user_modified_config = true;
                }
            });
        } else {
            ui.horizontal(|ui| {
                ui.label(tr(locale, TextKey::AiBaseUrlLabel));
                if ui
                    .add(TextEdit::singleline(&mut state.config.base_url).desired_width(250.0))
                    .changed()
                {
                    state.user_modified_config = true;
                }
            });

            ui.horizontal(|ui| {
                ui.label(tr(locale, TextKey::AiModelLabel));
                if ui
                    .add(TextEdit::singleline(&mut state.config.model).desired_width(200.0))
                    .changed()
                {
                    state.user_modified_config = true;
                }
                if show_refresh_models_button(ui, fetching_models, locale) {
                    action = Some(LlmUiAction::FetchModels);
                }
            });

            show_available_models_selector(ui, state, &available_models, false, locale);

            if state.config.preset.requires_api_key()
                || state.config.preset == LlmProviderPreset::CustomOpenAi
            {
                ui.horizontal(|ui| {
                    ui.label(tr(locale, TextKey::AiApiKeyLabel));
                    if ui
                        .add(
                            TextEdit::singleline(&mut state.config.api_key)
                                .password(!state.show_api_key)
                                .desired_width(200.0)
                                .hint_text(
                                    state
                                        .config
                                        .preset
                                        .env_var_name()
                                        .unwrap_or(tr(locale, TextKey::AiOptional)),
                                ),
                        )
                        .changed()
                    {
                        state.user_modified_config = true;
                    }
                    let eye_lbl = if state.show_api_key {
                        tr(locale, TextKey::AiHide)
                    } else {
                        tr(locale, TextKey::AiShow)
                    };
                    if ui.small_button(eye_lbl).clicked() {
                        state.show_api_key = !state.show_api_key;
                    }
                });

                let (_, env_src) = state.config.effective_api_key();
                if let Some(var) = env_src {
                    let var_token = format!("${var}");
                    let detected_msg = tr_args(
                        locale,
                        "ai-detected-env-var",
                        &[("var", FluentValue::from(var_token))],
                    );
                    ui.label(
                        RichText::new(detected_msg)
                            .small()
                            .color(Color32::from_rgb(120, 210, 145)),
                    );
                }

                ui.horizontal(|ui| {
                    if ui
                        .checkbox(
                            &mut state.config.remember_api_key,
                            tr(locale, TextKey::AiRememberApiKey),
                        )
                        .changed()
                    {
                        state.user_modified_config = true;
                    }
                    ui.add(
                        egui::DragValue::new(&mut state.config.max_tool_steps)
                            .range(1..=20)
                            .prefix(format!("{} ", tr(locale, TextKey::AiMaxStepsPrefix))),
                    );
                });
            } else {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::DragValue::new(&mut state.config.max_tool_steps)
                            .range(1..=20)
                            .prefix(format!("{} ", tr(locale, TextKey::AiMaxStepsPrefix))),
                    );
                    ui.label(RichText::new(tr(locale, TextKey::AiNoKeyLocal)).small().weak());
                });
            }
        }

        ui.add_space(4.0);
        if ui.button(tr(locale, TextKey::AiSaveSettings)).clicked() {
            action = Some(LlmUiAction::SaveConfig);
        }
    });

    action
}

fn show_refresh_models_button(ui: &mut Ui, fetching: bool, locale: Locale) -> bool {
    if fetching {
        ui.spinner();
        false
    } else {
        ui.small_button(tr(locale, TextKey::AiRefresh))
            .on_hover_text(tr(locale, TextKey::AiRefreshTip))
            .clicked()
    }
}

fn show_available_models_selector(
    ui: &mut Ui,
    state: &mut LlmAssistantState,
    models: &[String],
    allow_default_blank: bool,
    locale: Locale,
) {
    if let Some(ref err) = state.models_fetch_error {
        ui.label(
            RichText::new(err)
                .small()
                .color(Color32::from_rgb(255, 165, 165)),
        );
    }
    if models.is_empty() {
        return;
    }
    ui.horizontal(|ui| {
        ui.label(tr(locale, TextKey::AiAvailableModels));
        let current_sel = state.config.model.trim().to_string();
        let selected_label = if current_sel.is_empty() {
            if allow_default_blank {
                tr(locale, TextKey::AiDefaultCliConfig).to_string()
            } else {
                tr(locale, TextKey::AiChooseModel).to_string()
            }
        } else {
            current_sel
        };
        egui::ComboBox::from_id_salt("settings_llm_available_models")
            .selected_text(selected_label)
            .show_ui(ui, |ui| {
                if allow_default_blank
                    && ui
                        .selectable_value(
                            &mut state.config.model,
                            String::new(),
                            tr(locale, TextKey::AiDefaultCliConfig),
                        )
                        .clicked()
                {
                    state.user_modified_config = true;
                }
                for m in models {
                    if ui
                        .selectable_value(&mut state.config.model, m.clone(), m)
                        .clicked()
                    {
                        state.user_modified_config = true;
                    }
                }
            });
    });
}
