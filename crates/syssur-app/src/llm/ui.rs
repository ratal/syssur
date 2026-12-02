use super::config::LlmProviderPreset;
use super::{ChatEntry, LlmAssistantState, LlmUiAction};
use egui::{Color32, RichText, ScrollArea, TextEdit, Ui};

const STARTER_PROMPTS: &[&str] = &[
    "Summarize this model architecture and list any warnings or errors.",
    "Add a new Sensor subsystem part def with an output port and connect it in the system.",
    "Check all requirements and explain any unsatisfied or violated constraints.",
];

pub fn show_ai_tab(
    ui: &mut Ui,
    state: &mut LlmAssistantState,
    context_badge: &str,
    can_undo_ai: bool,
) -> Option<LlmUiAction> {
    let mut action: Option<LlmUiAction> = None;
    let busy = state.is_busy();

    // 1. Header bar
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(format!(
                "{} • {}",
                state.config.preset.display_name(),
                state.config.model.trim()
            ))
            .small()
            .strong(),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add_enabled(!busy && !state.chat_log.is_empty(), egui::Button::new("Clear"))
                .clicked()
            {
                action = Some(LlmUiAction::ClearChat);
            }
            if ui
                .add_enabled(can_undo_ai && !busy, egui::Button::new("Undo AI"))
                .on_hover_text("Revert all model edits from the last AI turn")
                .clicked()
            {
                action = Some(LlmUiAction::UndoLastTurn);
            }
            ui.toggle_value(&mut state.settings_open, "Settings");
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
                ui.checkbox(&mut state.include_context, "Include context")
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
                            .hint_text("Ask Syssur AI to edit parts, ports, requirements, states... (Enter to send, Shift+Enter for newline)"),
                    );
                    enter_send = !busy
                        && prompt_resp.has_focus()
                        && ui.input(|i| !i.modifiers.shift && i.key_pressed(egui::Key::Enter));
                });

            ui.horizontal(|ui| {
                if busy {
                    if ui.button("Stop").clicked() {
                        action = Some(LlmUiAction::Cancel);
                    }
                } else {
                    let can_send = !state.prompt_draft.trim().is_empty();
                    if ui
                        .add_enabled(can_send, egui::Button::new("Send"))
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

    // 3. Scrollable Settings Drawer + Chat Timeline (fills remaining middle space)
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE)
        .show(ui, |ui| {
            ScrollArea::vertical()
                .id_salt("ai_chat_timeline")
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    if state.settings_open {
                        ui.add_space(4.0);
                        egui::Frame::group(ui.style()).show(ui, |ui| {
                            ui.label(RichText::new("LLM Provider Configuration").strong());
                            ui.horizontal(|ui| {
                                ui.label("Preset:");
                                let selected_text = state.config.preset.display_name();
                                egui::ComboBox::from_id_salt("llm_provider_preset")
                                    .selected_text(selected_text)
                                    .show_ui(ui, |ui| {
                                        for &preset in LlmProviderPreset::ALL {
                                            if ui
                                                .selectable_value(
                                                    &mut state.config.preset,
                                                    preset,
                                                    preset.display_name(),
                                                )
                                                .clicked()
                                            {
                                                state.config.apply_preset(preset);
                                            }
                                        }
                                    });
                            });

                            ui.horizontal(|ui| {
                                ui.label("Base URL:");
                                ui.add(
                                    TextEdit::singleline(&mut state.config.base_url)
                                        .desired_width(210.0),
                                );
                            });

                            ui.horizontal(|ui| {
                                ui.label("Model:");
                                ui.add(
                                    TextEdit::singleline(&mut state.config.model)
                                        .desired_width(210.0),
                                );
                            });

                            ui.horizontal(|ui| {
                                ui.label("API Key:");
                                ui.add(
                                    TextEdit::singleline(&mut state.config.api_key)
                                        .password(!state.show_api_key)
                                        .desired_width(170.0)
                                        .hint_text(
                                            state
                                                .config
                                                .preset
                                                .env_var_name()
                                                .unwrap_or("Optional for local"),
                                        ),
                                );
                                let eye_lbl = if state.show_api_key { "Hide" } else { "Show" };
                                if ui.small_button(eye_lbl).clicked() {
                                    state.show_api_key = !state.show_api_key;
                                }
                            });

                            let (_, env_src) = state.config.effective_api_key();
                            if let Some(var) = env_src {
                                ui.label(
                                    RichText::new(format!("Detected ${var} from environment"))
                                        .small()
                                        .color(Color32::from_rgb(120, 210, 145)),
                                );
                            }

                            ui.horizontal(|ui| {
                                ui.checkbox(&mut state.config.remember_api_key, "Remember API key");
                                ui.add(
                                    egui::DragValue::new(&mut state.config.max_tool_steps)
                                        .range(1..=20)
                                        .prefix("Max steps: "),
                                );
                            });

                            if ui.button("Save Settings").clicked() {
                                action = Some(LlmUiAction::SaveConfig);
                            }
                        });
                        ui.separator();
                    }

                    if state.chat_log.is_empty() && !busy {
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(
                                "Ask Syssur AI to inspect, create, or refactor your SysML v2 model:",
                            )
                            .small()
                            .weak(),
                        );
                        ui.add_space(4.0);
                        for &starter in STARTER_PROMPTS {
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
                                        ui.set_width(ui.available_width());
                                        ui.label(
                                            RichText::new("You")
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
                                        ui.set_width(ui.available_width());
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
                                        ui.set_width(ui.available_width());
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
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(RichText::new(status).small().weak());
                        });
                    }
                });
        });

    action
}
