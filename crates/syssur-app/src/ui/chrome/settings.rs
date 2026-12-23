use super::*;

impl SyssurApp {
    pub(crate) fn show_settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings.settings_open {
            return;
        }
        paint_modal_backdrop(ctx, self.settings.theme);
        let locale = self.settings.locale;
        let native_ppp = ctx.native_pixels_per_point().unwrap_or(1.0);
        let current_ppp = ctx.pixels_per_point();
        let mut open = self.settings.settings_open;

        egui::Window::new(tr(locale, TextKey::Settings))
            .open(&mut open)
            .order(egui::Order::Foreground)
            .resizable(true)
            .default_width(480.0)
            .min_width(400.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(
                        &mut self.settings.settings_tab,
                        SettingsTab::General,
                        tr(locale, TextKey::General),
                    );
                    ui.selectable_value(
                        &mut self.settings.settings_tab,
                        SettingsTab::Editor,
                        tr(locale, TextKey::SettingsTabEditor),
                    );
                    let ai_clicked = ui
                        .selectable_value(
                            &mut self.settings.settings_tab,
                            SettingsTab::AiAssistant,
                            tr(locale, TextKey::TabAi),
                        )
                        .clicked();
                    if ai_clicked && !self.llm.detection_started {
                        self.trigger_llm_detection(ctx);
                    }
                });
                ui.separator();

                match self.settings.settings_tab {
                    SettingsTab::General => {
                        ui.label(RichText::new(tr(locale, TextKey::DisplayAndHiDpi)).strong());
                        ui.label(format!(
                            "{}: {:.2}x (effective: {:.2}x)",
                            tr(locale, TextKey::DetectedDpi),
                            native_ppp,
                            current_ppp
                        ));
                        if ui
                            .checkbox(
                                &mut self.settings.auto_hidpi,
                                tr(locale, TextKey::AutoHiDpi),
                            )
                            .changed()
                        {
                            self.settings.save();
                        }
                        let scale_resp = ui.add(
                            egui::Slider::new(&mut self.settings.ui_scale, 0.8..=2.5)
                                .text(tr(locale, TextKey::UiScale))
                                .step_by(0.05),
                        );
                        if scale_resp.drag_stopped() || scale_resp.lost_focus() {
                            self.settings.save();
                        }
                        let font_resp = ui.add(
                            egui::Slider::new(&mut self.settings.base_font_size, 11.0..=24.0)
                                .text(tr(locale, TextKey::BaseFontSize))
                                .step_by(0.5),
                        );
                        if font_resp.drag_stopped() || font_resp.lost_focus() {
                            self.settings.save();
                        }

                        ui.separator();
                        ui.label(RichText::new(tr(locale, TextKey::ThemeAppearance)).strong());
                        ui.horizontal(|ui| {
                            ui.label(format!("{}:", tr(locale, TextKey::ThemeLabel)));
                            if ui
                                .selectable_value(
                                    &mut self.settings.theme,
                                    ThemeMode::Dark,
                                    tr(locale, TextKey::ThemeDark),
                                )
                                .changed()
                            {
                                if let Err(error) = save_theme_mode(self.settings.theme) {
                                    self.status_line = format!("Theme persistence failed: {error}");
                                }
                                self.settings.save();
                            }
                            if ui
                                .selectable_value(
                                    &mut self.settings.theme,
                                    ThemeMode::Light,
                                    tr(locale, TextKey::ThemeLight),
                                )
                                .changed()
                            {
                                if let Err(error) = save_theme_mode(self.settings.theme) {
                                    self.status_line = format!("Theme persistence failed: {error}");
                                }
                                self.settings.save();
                            }
                        });

                        ui.separator();
                        ui.label(RichText::new(tr(locale, TextKey::Language)).strong());
                        let cjk_ready = self.cjk_fonts.has_any_cjk_font();
                        let auto_label = format!(
                            "{} ({})",
                            tr(locale, TextKey::LanguageAuto),
                            detect_system_locale().selector_label(cjk_ready)
                        );
                        let selected_label = match self.settings.locale_pref {
                            LocalePreference::Auto => auto_label.clone(),
                            LocalePreference::Explicit(loc) => {
                                loc.selector_label(cjk_ready).to_string()
                            }
                        };
                        let mut changed_pref = false;
                        egui::ComboBox::from_id_salt("locale_selector")
                            .selected_text(selected_label)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_value(
                                        &mut self.settings.locale_pref,
                                        LocalePreference::Auto,
                                        auto_label,
                                    )
                                    .changed()
                                {
                                    changed_pref = true;
                                }
                                ui.separator();
                                for loc in Locale::ALL {
                                    if ui
                                        .selectable_value(
                                            &mut self.settings.locale_pref,
                                            LocalePreference::Explicit(loc),
                                            loc.selector_label(cjk_ready),
                                        )
                                        .changed()
                                    {
                                        changed_pref = true;
                                    }
                                }
                                ui.separator();
                                if ui
                                    .selectable_value(
                                        &mut self.settings.locale_pref,
                                        LocalePreference::Explicit(Locale::Pseudo),
                                        Locale::Pseudo.display_name(),
                                    )
                                    .changed()
                                {
                                    changed_pref = true;
                                }
                            });
                        if changed_pref {
                            self.settings.locale = self.settings.locale_pref.resolve();
                            if let Err(error) = save_locale_preference(self.settings.locale_pref) {
                                self.status_line = format!("Locale persistence failed: {error}");
                            }
                            self.settings.save();
                        }
                        if self.cjk_fonts.is_loading() {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(
                                    RichText::new(tr(locale, TextKey::CjkFontLoading))
                                        .small()
                                        .weak(),
                                );
                            });
                        } else if self.settings.locale.needs_cjk_font() && !cjk_ready {
                            let warn_resp = ui.label(
                                RichText::new(tr(locale, TextKey::CjkFontUnavailable))
                                    .small()
                                    .color(Color32::from_rgb(240, 190, 85)),
                            );
                            if let Some(err) = self.cjk_fonts.last_error() {
                                warn_resp.on_hover_text(err);
                            }
                        }

                        ui.separator();
                        ui.label(RichText::new(tr(locale, TextKey::AboutHeading)).strong());
                        let build_info = syssur_model::version::build_info();
                        let dirty_suffix = if build_info.dirty { "+dirty" } else { "" };
                        let runtime_label = {
                            #[cfg(not(target_arch = "wasm32"))]
                            {
                                "Desktop"
                            }
                            #[cfg(target_arch = "wasm32")]
                            {
                                if crate::vscode::is_vscode_host() {
                                    "VS Code Webview"
                                } else {
                                    "WebAssembly"
                                }
                            }
                        };
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{} v{}",
                                    tr(locale, TextKey::AboutVersion),
                                    build_info.version
                                ))
                                .small(),
                            );
                            ui.separator();
                            ui.label(
                                RichText::new(format!(
                                    "{} {}{}",
                                    tr(locale, TextKey::AboutCommit),
                                    build_info.git_sha,
                                    dirty_suffix
                                ))
                                .small()
                                .weak(),
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{} {}",
                                    tr(locale, TextKey::AboutBuildDate),
                                    build_info.build_date
                                ))
                                .small()
                                .weak(),
                            );
                            ui.separator();
                            ui.label(
                                RichText::new(format!(
                                    "{} {runtime_label}",
                                    tr(locale, TextKey::AboutRuntime)
                                ))
                                .small()
                                .weak(),
                            );
                        });
                        if let Some(ref ext_ver) = self.vscode_extension_version {
                            let mismatch = ext_ver != &build_info.version;
                            let msg = if mismatch {
                                format!(
                                    "VS Code extension v{ext_ver} differs from WASM v{}",
                                    build_info.version
                                )
                            } else {
                                format!("VS Code extension v{ext_ver}")
                            };
                            let color = if mismatch {
                                Color32::from_rgb(240, 190, 85)
                            } else {
                                ui.visuals().weak_text_color()
                            };
                            ui.label(RichText::new(msg).small().color(color));
                        }
                        if ui.button(tr(locale, TextKey::AboutCopyInfo)).clicked() {
                            let clip = syssur_model::version::about_clipboard_text(
                                runtime_label,
                                self.vscode_extension_version.as_deref(),
                            );
                            ctx.copy_text(clip);
                            self.status_line = tr(locale, TextKey::AboutCopied).to_string();
                        }

                        ui.separator();
                        if ui.button(tr(locale, TextKey::ResetDefaults)).clicked() {
                            let keep_open = self.settings.settings_open;
                            let keep_theme = self.settings.theme;
                            let keep_last_theme = self.settings.last_applied_theme;
                            let keep_fonts_init = self.settings.fonts_initialized;
                            let keep_locale_pref = self.settings.locale_pref;
                            let keep_locale = self.settings.locale;
                            let keep_tab = self.settings.settings_tab;
                            let keep_recents = self.settings.recent_workspaces.clone();
                            let prev_lint = self.settings.editor.linter_enabled;
                            self.settings = AppSettings::default();
                            self.settings.settings_open = keep_open;
                            self.settings.theme = keep_theme;
                            self.settings.last_applied_theme = keep_last_theme;
                            self.settings.fonts_initialized = keep_fonts_init;
                            self.settings.locale_pref = keep_locale_pref;
                            self.settings.locale = keep_locale;
                            self.settings.settings_tab = keep_tab;
                            self.settings.recent_workspaces = keep_recents;
                            self.settings.save();
                            if self.settings.editor.linter_enabled != prev_lint {
                                self.reparse_and_relayout();
                            }
                        }
                    }
                    SettingsTab::Editor => {
                        let mut editor_changed = false;
                        ui.label(RichText::new(tr(locale, TextKey::EditorHeading)).strong());
                        editor_changed |= ui
                            .checkbox(
                                &mut self.settings.editor.syntax_highlighting,
                                tr(locale, TextKey::EditorSyntaxHighlighting),
                            )
                            .changed();
                        editor_changed |= ui
                            .checkbox(
                                &mut self.settings.editor.show_line_numbers,
                                tr(locale, TextKey::EditorLineNumbers),
                            )
                            .changed();
                        editor_changed |= ui
                            .checkbox(
                                &mut self.settings.editor.sticky_scroll,
                                tr(locale, TextKey::EditorStickyScroll),
                            )
                            .changed();
                        editor_changed |= ui
                            .checkbox(
                                &mut self.settings.editor.auto_indent,
                                tr(locale, TextKey::EditorAutoIndent),
                            )
                            .changed();

                        ui.separator();
                        ui.label(RichText::new(tr(locale, TextKey::EditorLinterHeading)).strong());
                        if ui
                            .checkbox(
                                &mut self.settings.editor.linter_enabled,
                                tr(locale, TextKey::EditorLinterEnable),
                            )
                            .changed()
                        {
                            editor_changed = true;
                            self.reparse_and_relayout();
                        }

                        egui::CollapsingHeader::new(tr(locale, TextKey::EditorLinterRules))
                            .default_open(false)
                            .show(ui, |ui| {
                                egui::ScrollArea::vertical()
                                    .max_height(150.0)
                                    .show(ui, |ui| {
                                        for r in syssur_lang::lint::available_lint_rules() {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(r.id)
                                                        .monospace()
                                                        .small()
                                                        .strong(),
                                                );
                                                ui.label(
                                                    RichText::new(format!(
                                                        "({})",
                                                        r.default_severity
                                                    ))
                                                    .weak()
                                                    .small(),
                                                );
                                            });
                                        }
                                    });
                            });

                        ui.separator();
                        ui.label(
                            RichText::new(tr(locale, TextKey::EditorAutocompleteHeading)).strong(),
                        );
                        editor_changed |= ui
                            .checkbox(
                                &mut self.settings.editor.autocomplete_enabled,
                                tr(locale, TextKey::EditorAutocompleteEnable),
                            )
                            .changed();
                        ui.add_enabled_ui(self.settings.editor.autocomplete_enabled, |ui| {
                            ui.indent("ac_sub_opts", |ui| {
                                editor_changed |= ui
                                    .checkbox(
                                        &mut self.settings.editor.autocomplete_auto_trigger,
                                        tr(locale, TextKey::EditorAutocompleteAutoTrigger),
                                    )
                                    .changed();
                                editor_changed |= ui
                                    .checkbox(
                                        &mut self.settings.editor.autocomplete_include_stdlib,
                                        tr(locale, TextKey::EditorAutocompleteIncludeStdlib),
                                    )
                                    .changed();
                            });
                        });
                        if editor_changed {
                            self.settings.save();
                        }
                        ui.label(
                            RichText::new(tr(locale, TextKey::EditorShortcutsHint))
                                .weak()
                                .small(),
                        );
                    }
                    SettingsTab::AiAssistant => {
                        if let Some(act) =
                            crate::llm::ui::show_ai_settings_panel(ui, &mut self.llm, locale)
                        {
                            match act {
                                crate::llm::LlmUiAction::SaveConfig => match self.llm.config.save()
                                {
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
                                crate::llm::LlmUiAction::RescanBackends => {
                                    self.trigger_llm_detection(ctx);
                                }
                                crate::llm::LlmUiAction::FetchModels => {
                                    self.trigger_fetch_models(ctx);
                                }
                                _ => {}
                            }
                        }
                    }
                }

                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button(tr(locale, TextKey::Close)).clicked() {
                        self.settings.settings_open = false;
                    }
                });
            });

        self.settings.settings_open &= open;
    }
}
