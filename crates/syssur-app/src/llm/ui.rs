use super::config::{LlmProviderPreset, LlmRuntime};
use super::detect::{apply_detected_backend, DetectedBackend};
use super::{ChatEntry, LlmAssistantState, LlmUiAction};
use crate::i18n::{tr, tr_args, FluentValue, Locale, TextKey};
use crate::ui::theme::ThemePalette;
use egui::{Color32, RichText, ScrollArea, Stroke, TextEdit, Ui};

#[derive(Clone, Copy, Debug)]
struct AiUiColors {
    user_bg: Color32,
    user_stroke: Color32,
    user_role: Color32,
    assistant_bg: Color32,
    assistant_stroke: Color32,
    assistant_role: Color32,
    body_text: Color32,
    tool_ok: Color32,
    tool_err: Color32,
    error_bg: Color32,
    error_stroke: Color32,
    error_text: Color32,
    badge_info: Color32,
    hint_ok: Color32,
    inline_error: Color32,
}

impl AiUiColors {
    fn from_visuals(visuals: &egui::Visuals) -> Self {
        let palette = ThemePalette::from_visuals(visuals);
        if palette.is_dark {
            Self {
                user_bg: Color32::from_rgb(38, 52, 74),
                user_stroke: Color32::from_rgb(66, 92, 130),
                user_role: Color32::from_rgb(145, 200, 255),
                assistant_bg: Color32::from_rgb(30, 34, 42),
                assistant_stroke: Color32::from_rgb(56, 65, 82),
                assistant_role: Color32::from_rgb(130, 225, 175),
                body_text: palette.text_primary,
                tool_ok: Color32::from_rgb(145, 215, 165),
                tool_err: Color32::from_rgb(245, 140, 140),
                error_bg: Color32::from_rgb(70, 30, 34),
                error_stroke: Color32::from_rgb(138, 62, 68),
                error_text: Color32::from_rgb(255, 165, 165),
                badge_info: Color32::from_rgb(130, 200, 255),
                hint_ok: Color32::from_rgb(120, 210, 145),
                inline_error: Color32::from_rgb(255, 165, 165),
            }
        } else {
            Self {
                user_bg: Color32::from_rgb(224, 236, 252),
                user_stroke: Color32::from_rgb(168, 198, 238),
                user_role: Color32::from_rgb(29, 78, 216),
                assistant_bg: palette.elevated_bg,
                assistant_stroke: palette.border_hairline,
                assistant_role: Color32::from_rgb(15, 118, 82),
                body_text: palette.text_primary,
                tool_ok: Color32::from_rgb(17, 110, 54),
                tool_err: Color32::from_rgb(185, 28, 28),
                error_bg: Color32::from_rgb(254, 236, 236),
                error_stroke: Color32::from_rgb(239, 154, 154),
                error_text: Color32::from_rgb(153, 27, 27),
                badge_info: palette.info,
                hint_ok: Color32::from_rgb(17, 110, 54),
                inline_error: Color32::from_rgb(185, 28, 28),
            }
        }
    }
}

pub fn show_ai_tab(
    ui: &mut Ui,
    state: &mut LlmAssistantState,
    context_badge: &str,
    can_undo_ai: bool,
    locale: Locale,
) -> Option<LlmUiAction> {
    let mut action: Option<LlmUiAction> = None;
    let busy = state.is_busy();

    // 1. Header actions
    ui.horizontal_wrapped(|ui| {
        if ui
            .button(tr(locale, TextKey::Settings))
            .on_hover_text(tr(locale, TextKey::AiSettingsTip))
            .clicked()
        {
            action = Some(LlmUiAction::OpenSettings);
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
            .add_enabled(
                !busy && !state.chat_log.is_empty(),
                egui::Button::new(tr(locale, TextKey::AiClear)),
            )
            .clicked()
        {
            action = Some(LlmUiAction::ClearChat);
        }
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
                let selector_width = (ui.available_width() - 76.0).clamp(120.0, 220.0);
                ui.add_enabled_ui(!busy, |ui| {
                    ui.set_max_width(selector_width);
                    ui.menu_button(composer_model_label(state, locale), |ui| {
                        let available_models =
                            state.available_models_for(state.config.preset).to_vec();
                        ScrollArea::vertical()
                            .id_salt("ai_composer_model_options")
                            .max_height(320.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                if (state.config.preset.is_cli_agent()
                                    || state.config.preset == LlmProviderPreset::VsCodeCopilot)
                                    && ui
                                        .selectable_label(
                                            state.config.model.trim().is_empty(),
                                            tr(locale, TextKey::AiDefaultCliConfig),
                                        )
                                        .clicked()
                                {
                                    state.config.model.clear();
                                    state.user_modified_config = true;
                                    ui.close();
                                }
                                for model in available_models {
                                    if ui
                                        .selectable_label(
                                            state.config.model.trim() == model,
                                            &model,
                                        )
                                        .clicked()
                                    {
                                        state.config.model = model;
                                        state.user_modified_config = true;
                                        ui.close();
                                    }
                                }
                            });
                        if let Some(err) = state.models_fetch_error.as_deref() {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(err)
                                        .small()
                                        .color(ui.visuals().error_fg_color),
                                )
                                .wrap(),
                            );
                        } else if state.available_models_for(state.config.preset).is_empty() {
                            ui.label(
                                RichText::new(tr(locale, TextKey::AiChooseModel))
                                    .small()
                                    .weak(),
                            );
                        }
                        ui.separator();
                        if ui.button(tr(locale, TextKey::AiRefresh)).clicked() {
                            action = Some(LlmUiAction::FetchModels);
                            ui.close();
                        }
                        if ui.button(tr(locale, TextKey::Settings)).clicked() {
                            action = Some(LlmUiAction::OpenSettings);
                            ui.close();
                        }
                    })
                    .response
                    .on_hover_text(composer_model_full_label(state, locale));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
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

                    let colors = AiUiColors::from_visuals(ui.visuals());
                    for (idx, entry) in state.chat_log.iter().enumerate() {
                        match entry {
                            ChatEntry::User(txt) => {
                                egui::Frame::group(ui.style())
                                    .fill(colors.user_bg)
                                    .stroke(Stroke::new(1.0, colors.user_stroke))
                                    .show(ui, |ui| {
                                        ui.set_width((ui.available_width() - 16.0).max(80.0));
                                        ui.label(
                                            RichText::new(tr(locale, TextKey::AiRoleUser))
                                                .small()
                                                .strong()
                                                .color(colors.user_role),
                                        );
                                        ui.label(RichText::new(txt).color(colors.body_text));
                                    });
                            }
                            ChatEntry::Assistant(txt) => {
                                egui::Frame::group(ui.style())
                                    .fill(colors.assistant_bg)
                                    .stroke(Stroke::new(1.0, colors.assistant_stroke))
                                    .show(ui, |ui| {
                                        ui.set_width((ui.available_width() - 16.0).max(80.0));
                                        ui.label(
                                            RichText::new("Syssur AI")
                                                .small()
                                                .strong()
                                                .color(colors.assistant_role),
                                        );
                                        ui.label(RichText::new(txt).color(colors.body_text));
                                    });
                            }
                            ChatEntry::ToolActivity {
                                name,
                                summary,
                                output,
                                is_error,
                            } => {
                                let (icon, color) = if *is_error {
                                    ("!", colors.tool_err)
                                } else {
                                    ("*", colors.tool_ok)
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
                                    .fill(colors.error_bg)
                                    .stroke(Stroke::new(1.0, colors.error_stroke))
                                    .show(ui, |ui| {
                                        ui.set_width((ui.available_width() - 16.0).max(80.0));
                                        ui.label(
                                            RichText::new(err).small().color(colors.error_text),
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

fn composer_model_label(state: &LlmAssistantState, locale: Locale) -> String {
    let full = composer_model_name(state, locale);
    let model = if full.chars().count() > 24 {
        let shortened: String = full.chars().take(21).collect();
        format!("{shortened}…")
    } else {
        full.to_string()
    };
    format!("{} · {model} ▾", state.config.preset.display_name())
}

fn composer_model_full_label(state: &LlmAssistantState, locale: Locale) -> String {
    format!(
        "{} · {}",
        state.config.preset.display_name(),
        composer_model_name(state, locale)
    )
}

fn composer_model_name(state: &LlmAssistantState, locale: Locale) -> &str {
    let model = state.config.model.trim();
    if model.is_empty() {
        tr(locale, TextKey::AiDefaultCliConfig)
    } else {
        model
    }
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
    let colors = AiUiColors::from_visuals(ui.visuals());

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
                            .color(colors.badge_info),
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
        if !state.detection_diagnostics.is_empty() {
            egui::CollapsingHeader::new(tr(locale, TextKey::AiDetectionDetails))
                .default_open(false)
                .show(ui, |ui| {
                    for diagnostic in &state.detection_diagnostics {
                        ui.label(
                            RichText::new(format!("{}: {}", diagnostic.probe, diagnostic.message))
                                .small()
                                .weak(),
                        );
                    }
                });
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
                    .color(colors.hint_ok),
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
            if state.config.supports_allow_all_tools()
                && ui
                    .checkbox(
                        &mut state.config.cli_allow_all_tools,
                        tr(locale, TextKey::AiAllowAllTools),
                    )
                    .on_hover_text(tr(locale, TextKey::AiAllowAllToolsTip))
                    .changed()
            {
                state.user_modified_config = true;
            }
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
                            .color(colors.hint_ok),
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
                if state.config.preset == LlmProviderPreset::Ollama {
                    let tip = tr(locale, TextKey::AiContextLengthTip);
                    let auto_lbl = tr(locale, TextKey::AiContextLengthAuto);
                    ui.horizontal(|ui| {
                        ui.label(tr(locale, TextKey::AiContextLengthLabel))
                            .on_hover_text(tip);
                        let sel_text = if state.config.ollama_num_ctx == 0 {
                            auto_lbl.to_string()
                        } else {
                            state.config.ollama_num_ctx.to_string()
                        };
                        egui::ComboBox::from_id_salt("settings_llm_ollama_num_ctx")
                            .selected_text(sel_text)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_value(&mut state.config.ollama_num_ctx, 0, auto_lbl)
                                    .clicked()
                                {
                                    state.user_modified_config = true;
                                }
                                for preset_ctx in
                                    [8_192u32, 16_384, 32_768, 65_536, 131_072, 262_144]
                                {
                                    if ui
                                        .selectable_value(
                                            &mut state.config.ollama_num_ctx,
                                            preset_ctx,
                                            preset_ctx.to_string(),
                                        )
                                        .clicked()
                                    {
                                        state.user_modified_config = true;
                                    }
                                }
                            });
                        if ui
                            .add(
                                egui::DragValue::new(&mut state.config.ollama_num_ctx)
                                    .range(0..=1_048_576)
                                    .speed(1024),
                            )
                            .on_hover_text(tip)
                            .changed()
                        {
                            state.user_modified_config = true;
                        }
                    });
                }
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
        let colors = AiUiColors::from_visuals(ui.visuals());
        ui.label(RichText::new(err).small().color(colors.inline_error));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::theme::{apply_theme, ThemeMode};

    fn relative_luminance(c: Color32) -> f32 {
        fn channel(v: u8) -> f32 {
            let s = v as f32 / 255.0;
            if s <= 0.03928 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
    }

    fn contrast_ratio(fg: Color32, bg: Color32) -> f32 {
        let l1 = relative_luminance(fg);
        let l2 = relative_luminance(bg);
        let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn ai_ui_colors_meet_wcag_aa_contrast_in_dark_and_light_modes() {
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            let ctx = egui::Context::default();
            apply_theme(&ctx, mode);
            let palette = ThemePalette::for_mode(mode);
            let visuals = if mode.is_dark() {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            };
            let colors = AiUiColors::from_visuals(&visuals);

            let checks = [
                ("user_role/user_bg", colors.user_role, colors.user_bg),
                ("body_text/user_bg", colors.body_text, colors.user_bg),
                (
                    "assistant_role/assistant_bg",
                    colors.assistant_role,
                    colors.assistant_bg,
                ),
                (
                    "body_text/assistant_bg",
                    colors.body_text,
                    colors.assistant_bg,
                ),
                ("error_text/error_bg", colors.error_text, colors.error_bg),
                ("tool_ok/panel_bg", colors.tool_ok, palette.panel_bg),
                ("tool_err/panel_bg", colors.tool_err, palette.panel_bg),
                ("badge_info/panel_bg", colors.badge_info, palette.panel_bg),
                ("badge_info/modal_bg", colors.badge_info, palette.modal_bg),
                ("hint_ok/panel_bg", colors.hint_ok, palette.panel_bg),
                ("hint_ok/modal_bg", colors.hint_ok, palette.modal_bg),
                (
                    "inline_error/panel_bg",
                    colors.inline_error,
                    palette.panel_bg,
                ),
                (
                    "inline_error/modal_bg",
                    colors.inline_error,
                    palette.modal_bg,
                ),
            ];
            for (label, fg, bg) in checks {
                let ratio = contrast_ratio(fg, bg);
                assert!(
                    ratio >= 4.5,
                    "{mode:?} {label}: contrast ratio {ratio:.2} < 4.5 (fg={fg:?}, bg={bg:?})"
                );
            }
        }
    }

    #[test]
    fn ai_chat_renders_cleanly_in_light_and_dark_themes() {
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            let ctx = egui::Context::default();
            apply_theme(&ctx, mode);
            let mut state = LlmAssistantState {
                chat_log: vec![
                    ChatEntry::User("can you fix the errors?".into()),
                    ChatEntry::Assistant("I will inspect the diagnostics first.".into()),
                    ChatEntry::ToolActivity {
                        name: "get_diagnostics".into(),
                        summary: "18 error".into(),
                        output: "err details".into(),
                        is_error: false,
                    },
                    ChatEntry::ToolActivity {
                        name: "apply_edit".into(),
                        summary: "failed".into(),
                        output: "parse error".into(),
                        is_error: true,
                    },
                    ChatEntry::Error("LLM API error (HTTP 400)".into()),
                ],
                ..Default::default()
            };
            let mut raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(420.0, 800.0),
                )),
                ..Default::default()
            };
            for _ in 0..2 {
                let mut out = ctx.run_ui(raw.take(), |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let _ = show_ai_tab(ui, &mut state, "test.sysml", false, Locale::Fr);
                    });
                });
                out.textures_delta.clear();
            }
        }
    }

    #[test]
    fn composer_model_label_truncates_long_ids_but_preserves_full_tooltip() {
        let mut state = LlmAssistantState::default();
        state.config.model = "organization/very-long-model-identifier:latest".into();

        let compact = composer_model_label(&state, Locale::En);
        let full = composer_model_full_label(&state, Locale::En);

        assert!(compact.contains('…'));
        assert!(!compact.contains("identifier:latest"));
        assert!(full.contains("organization/very-long-model-identifier:latest"));
    }
}
