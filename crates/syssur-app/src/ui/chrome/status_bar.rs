use super::*;

impl SyssurApp {
    pub(crate) fn show_status_bar(&mut self, ui: &mut Ui) {
        let locale = self.settings.locale;
        let palette = ThemePalette::for_mode(self.settings.theme);
        egui::Panel::bottom("syssur_status_bar")
            .exact_size(24.0)
            .frame(
                egui::Frame::side_top_panel(ui.style())
                    .fill(palette.panel_bg)
                    .inner_margin(egui::Margin::symmetric(10, 2))
                    .stroke(egui::Stroke::new(1.0, palette.border_hairline)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    let error_count = self
                        .graph
                        .diagnostics
                        .iter()
                        .filter(|d| d.severity == DiagnosticSeverity::Error)
                        .count();
                    let warning_count = self
                        .graph
                        .diagnostics
                        .iter()
                        .filter(|d| d.severity == DiagnosticSeverity::Warning)
                        .count();
                    let diag_color = if error_count > 0 {
                        palette.danger
                    } else if warning_count > 0 {
                        palette.warning
                    } else {
                        palette.success
                    };
                    let diag_text = if error_count == 0 && warning_count == 0 {
                        format!("● {}: 0", tr(locale, TextKey::Diagnostics))
                    } else {
                        format!(
                            "● {}: {}E / {}W",
                            tr(locale, TextKey::Diagnostics),
                            error_count,
                            warning_count
                        )
                    };
                    if self.is_file_read_only(&self.active_file) {
                        ui.separator();
                        ui.label(
                            RichText::new(format!(
                                "🔒 {}",
                                tr(locale, TextKey::GovernanceReadOnlyBadge)
                            ))
                            .small()
                            .strong()
                            .color(palette.warning),
                        );
                    }
                    if ui
                        .add(
                            egui::Button::new(RichText::new(diag_text).small().color(diag_color))
                                .frame(false),
                        )
                        .clicked()
                    {
                        self.inspector.open = true;
                        self.inspector.tab = InspectorTab::Code;
                    }

                    ui.separator();
                    let latest = self
                        .history
                        .entries()
                        .last()
                        .map(|e| e.summary.as_str())
                        .unwrap_or(tr(locale, TextKey::StatusReady));
                    ui.label(
                        RichText::new(format!("{}: {latest}", tr(locale, TextKey::History),))
                            .small()
                            .color(palette.text_muted),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let ver_resp = ui
                            .add(
                                egui::Button::new(
                                    RichText::new(syssur_model::version::short_label())
                                        .small()
                                        .color(palette.text_muted),
                                )
                                .frame(false),
                            )
                            .on_hover_text(syssur_model::version::LONG_VERSION);
                        if ver_resp.clicked() {
                            self.settings.settings_open = true;
                            self.settings.settings_tab = SettingsTab::General;
                        }
                        ui.separator();
                        ui.label(
                            RichText::new(&self.status_line)
                                .small()
                                .color(palette.text_muted),
                        );
                        ui.separator();
                        ui.label(
                            RichText::new(&self.active_file)
                                .small()
                                .color(palette.text_primary),
                        );
                    });
                });
            });
    }

    pub(crate) fn show_right_inspector(&mut self, ui: &mut Ui) {
        if !self.inspector.open {
            return;
        }
        let locale = self.settings.locale;
        let max_w = (ui.available_width() * 0.55).clamp(560.0, 960.0);
        egui::Panel::right("syssur_right_inspector")
            .resizable(true)
            .default_size(340.0)
            .size_range(240.0..=max_w)
            .show(ui, |ui| {
                // Isolate the panel's outer size from wide inner widgets so egui's
                // PanelState never enters a positive-feedback growth loop on resize.
                let panel_rect = ui.max_rect();
                ui.expand_to_include_rect(panel_rect);
                let mut child_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(panel_rect)
                        .layout(egui::Layout::top_down(egui::Align::LEFT)),
                );
                child_ui.set_clip_rect(panel_rect.intersect(ui.clip_rect()));
                let active_layout = self
                    .active_view_tab
                    .and_then(|id| self.view_tabs.get(&id))
                    .map(|t| &t.layout);
                let llm_badge = crate::llm::tools::build_context_badge(self);
                let can_undo_ai = self.llm.last_turn_undo_steps > 0 && self.history.can_undo();
                let read_only_files: std::collections::BTreeSet<String> = self
                    .collab
                    .files
                    .keys()
                    .filter(|file| self.is_file_read_only(file))
                    .cloned()
                    .collect();
                let ctx_clone = child_ui.ctx().clone();
                if let Some(act) = show_inspector_panel(
                    &mut child_ui,
                    &mut self.inspector.tab,
                    &mut self.inspector.draft,
                    &mut self.llm,
                    &InspectorContext {
                        selected: &self.inspector.selected_target,
                        graph: &self.graph,
                        active_layout,
                        collab: &self.collab,
                        external_libraries: &self.external_libraries,
                        cached_lib_symbols: &self.explorer.cached_lib_symbols,
                        active_file: &self.active_file,
                        read_only_files: &read_only_files,
                        editor_settings: &self.settings.editor,
                        llm_context_badge: &llm_badge,
                        can_undo_ai,
                        locale,
                    },
                ) {
                    match act {
                        InspectorAction::ApplyCommand(cmd) => {
                            let clears_edge = matches!(cmd, SyssurCommand::DeleteSpan { .. });
                            self.execute_command(cmd);
                            if clears_edge {
                                self.clear_edge_selection();
                            }
                        }
                        InspectorAction::ApplyDiagnosticFix(fix) => {
                            self.apply_diagnostic_fix(fix);
                        }
                        InspectorAction::JumpToSpan { file, start, end } => {
                            if self.collab.files.contains_key(&file) {
                                self.active_file = file.clone();
                                self.inspector.tab = InspectorTab::Code;
                                self.inspector.draft.code_editor.pending_jump =
                                    Some((file.clone(), start, end));
                                #[cfg(target_arch = "wasm32")]
                                if crate::vscode::is_vscode_host() {
                                    let _ = crate::vscode::post_to_host(
                                        &crate::vscode::AppToHostMessage::OpenFileAtSpan {
                                            path: file,
                                            byte_start: start,
                                            byte_end: end,
                                        },
                                    );
                                }
                            }
                        }
                        InspectorAction::ArmPortWire {
                            node_key,
                            port_name,
                        } => {
                            if let Some(tab) = self
                                .active_view_tab
                                .and_then(|tid| self.view_tabs.get_mut(&tid))
                            {
                                tab.canvas.arm_port_wire(&tab.layout, &node_key, &port_name);
                                self.status_line =
                                    format!("Click target port to wire from {port_name}");
                            }
                        }
                        InspectorAction::MovePort {
                            node_key,
                            port_name,
                            placement,
                        } => {
                            if let Some(tab) = self
                                .active_view_tab
                                .and_then(|tid| self.view_tabs.get_mut(&tid))
                            {
                                tab.startup_autolayout_pending = false;
                                if let Some(pos) = placement {
                                    tab.port_overrides.insert((node_key, port_name), pos);
                                } else {
                                    tab.port_overrides.remove(&(node_key, port_name));
                                }
                                tab.recompute_layout_only();
                            }
                        }
                        InspectorAction::EditFileText {
                            file,
                            text,
                            immediate,
                        } => {
                            let now = ui.input(|i| i.time);
                            self.apply_editor_text_debounced(
                                &file, &text, immediate, now, &ctx_clone,
                            );
                        }
                        InspectorAction::ReplaceWorkspaceText {
                            query,
                            replacement,
                            case_sensitive,
                            target,
                        } => {
                            self.apply_workspace_replacement(
                                &query,
                                &replacement,
                                case_sensitive,
                                &target,
                            );
                        }
                        InspectorAction::FormatFile { file } => {
                            self.flush_pending_editor_reparse();
                            if let Some(doc) = self.collab.files.get(&file) {
                                let formatted = SysmlEngine::format_source(&doc.text());
                                self.apply_and_broadcast_text(&file, &formatted);
                                self.status_line = format!("Formatted {file}");
                            }
                        }
                        InspectorAction::SelectFile(file) => {
                            self.active_file = file;
                        }
                        InspectorAction::JumpToCode(file) => {
                            if self.collab.files.contains_key(&file) {
                                self.active_file = file.clone();
                                self.inspector.tab = InspectorTab::Code;
                                #[cfg(target_arch = "wasm32")]
                                if crate::vscode::is_vscode_host() {
                                    let _ = crate::vscode::post_to_host(
                                        &crate::vscode::AppToHostMessage::OpenFileAtSpan {
                                            path: file,
                                            byte_start: 0,
                                            byte_end: 0,
                                        },
                                    );
                                }
                            }
                        }
                        InspectorAction::OpenCodeTab => {
                            self.inspector.tab = InspectorTab::Code;
                        }
                        InspectorAction::OpenView(view_id) => {
                            self.open_or_focus_view(&view_id);
                        }
                        InspectorAction::Llm(llm_act) => match llm_act {
                            crate::llm::LlmUiAction::SendPrompt(prompt) => {
                                self.start_llm_prompt(prompt, &ctx_clone);
                            }
                            crate::llm::LlmUiAction::Cancel => {
                                self.cancel_llm_request();
                            }
                            crate::llm::LlmUiAction::ClearChat => {
                                self.llm.clear_chat();
                            }
                            crate::llm::LlmUiAction::UndoLastTurn => {
                                self.undo_last_ai_turn();
                            }
                            crate::llm::LlmUiAction::SaveConfig => match self.llm.config.save() {
                                Ok(msg) => {
                                    self.llm.has_saved_config = true;
                                    self.status_line = msg;
                                }
                                Err(err) => {
                                    self.llm
                                        .chat_log
                                        .push(crate::llm::ChatEntry::Error(err.to_string()));
                                }
                            },
                            crate::llm::LlmUiAction::OpenSettings => {
                                self.settings.settings_open = true;
                                self.settings.settings_tab = SettingsTab::AiAssistant;
                                if !self.llm.detection_started {
                                    self.trigger_llm_detection(&ctx_clone);
                                }
                            }
                            crate::llm::LlmUiAction::RescanBackends => {
                                self.trigger_llm_detection(&ctx_clone);
                            }
                            crate::llm::LlmUiAction::FetchModels => {
                                self.trigger_fetch_models(&ctx_clone);
                            }
                        },
                    }
                }
            });
    }
}
