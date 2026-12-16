use crate::app::{sync::ConnStatus, AppSettings, SettingsTab, SyssurApp};
use crate::i18n::{
    detect_system_locale, save_locale_preference, tr, tr_args, FluentValue, Locale,
    LocalePreference, TextKey,
};
use crate::io::{IoModalKind, ProjectPreset};
use crate::ui::dock::CenterTab;
use crate::ui::icons::{icon_button, paint_icon, rail_button, UiIcon};
use crate::ui::inspector::{show_inspector_panel, InspectorAction, InspectorContext, InspectorTab};
use crate::ui::theme::{paint_modal_backdrop, save_theme_mode, ThemeMode, ThemePalette};
use egui::{Color32, RichText, TextEdit, Ui};
use syssur_cmd::{SplitPackageOptions, SyssurCommand};
use syssur_collab::SyncMessage;
use syssur_lang::SysmlEngine;
use syssur_model::DiagnosticSeverity;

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
                                save_theme_mode(self.settings.theme);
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
                                save_theme_mode(self.settings.theme);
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
                            save_locale_preference(self.settings.locale_pref);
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
                                        self.llm.chat_log.push(crate::llm::ChatEntry::Error(err));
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

    pub(crate) fn show_rename_window(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.rename_dialog.take() else {
            return;
        };
        paint_modal_backdrop(ctx, self.settings.theme);
        let locale = self.settings.locale;
        let mut keep = true;
        let mut confirmed = false;

        egui::Window::new(tr(locale, TextKey::RenameTitle))
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(format!("{} ->", dlg.old_name));
                let resp = ui.text_edit_singleline(&mut dlg.new_name);
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    confirmed = true;
                }
                ui.horizontal(|ui| {
                    if ui.button(tr(locale, TextKey::Apply)).clicked() {
                        confirmed = true;
                    }
                    if ui.button(tr(locale, TextKey::Cancel)).clicked() {
                        keep = false;
                    }
                });
            });

        if confirmed {
            let trimmed = dlg.new_name.trim().to_string();
            if !trimmed.is_empty() && trimmed != dlg.old_name {
                self.execute_command(SyssurCommand::RenameElement {
                    file: dlg.file,
                    old_name: dlg.old_name,
                    new_name: trimmed,
                });
            }
        } else if keep {
            self.rename_dialog = Some(dlg);
        }
    }

    pub(crate) fn show_split_package_window(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.split_package_dialog.take() else {
            return;
        };
        paint_modal_backdrop(ctx, self.settings.theme);
        let locale = self.settings.locale;
        let mut keep = true;
        let mut confirmed = false;

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            return;
        }

        egui::Window::new(tr(locale, TextKey::SplitPackageTitle))
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .default_width(380.0)
            .show(ctx, |ui| {
                let subtitle = tr_args(
                    locale,
                    "split-pkg-subtitle",
                    &[
                        ("pkg", FluentValue::from(dlg.package_id.as_str())),
                        ("file", FluentValue::from(dlg.source_file.as_str())),
                    ],
                );
                ui.label(
                    RichText::new(subtitle)
                        .small()
                        .color(Color32::from_gray(185)),
                );
                ui.add_space(4.0);
                ui.label(tr(locale, TextKey::SplitPkgNewFile));
                ui.horizontal(|ui| {
                    let resp =
                        ui.add(TextEdit::singleline(&mut dlg.new_filename).desired_width(240.0));
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        confirmed = true;
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    if ui.button(tr(locale, TextKey::SplitPkgBrowse)).clicked() {
                        let initial_dir = match &self.save_target {
                            Some(crate::io::SaveTarget::Folder(dir)) => Some(dir.clone()),
                            Some(crate::io::SaveTarget::SingleFile { path, .. }) => {
                                path.parent().map(std::path::Path::to_path_buf)
                            }
                            Some(crate::io::SaveTarget::FileMap(map)) => map
                                .values()
                                .next()
                                .and_then(|p| p.parent())
                                .map(std::path::Path::to_path_buf),
                            None => None,
                        };
                        let mut dialog = rfd::FileDialog::new()
                            .set_file_name(&dlg.new_filename)
                            .add_filter("SysML v2", &["sysml", "kerml"]);
                        if let Some(dir) =
                            initial_dir.as_ref().filter(|d| !d.as_os_str().is_empty())
                        {
                            dialog = dialog.set_directory(dir);
                        }
                        if let Some(picked) = dialog.save_file() {
                            dlg.custom_disk_path = Some(picked.clone());
                            if let Some(crate::io::SaveTarget::Folder(dir)) = &self.save_target {
                                if let Ok(rel) = picked.strip_prefix(dir) {
                                    dlg.new_filename = rel.to_string_lossy().replace('\\', "/");
                                } else if let Some(fname) =
                                    picked.file_name().and_then(|s| s.to_str())
                                {
                                    dlg.new_filename = fname.to_string();
                                }
                            } else if let Some(fname) = picked.file_name().and_then(|s| s.to_str())
                            {
                                dlg.new_filename = fname.to_string();
                            }
                            dlg.save_to_disk_now = true;
                        }
                    }
                });

                ui.add_space(4.0);
                if dlg.is_subpackage {
                    let add_imp_lbl = tr_args(
                        locale,
                        "split-pkg-add-import",
                        &[("pkg", FluentValue::from(dlg.package_name.as_str()))],
                    );
                    ui.checkbox(&mut dlg.add_import_in_parent, add_imp_lbl);
                }
                ui.checkbox(
                    &mut dlg.preserve_parent_imports,
                    tr(locale, TextKey::SplitPkgPreserveImports),
                );
                ui.checkbox(
                    &mut dlg.switch_to_new_file,
                    tr(locale, TextKey::SplitPkgSwitchFile),
                );
                #[cfg(not(target_arch = "wasm32"))]
                {
                    ui.checkbox(
                        &mut dlg.save_to_disk_now,
                        tr(locale, TextKey::SplitPkgSaveDisk),
                    );
                    if let Some(dest) = &dlg.custom_disk_path {
                        let path_lbl = tr_args(
                            locale,
                            "split-pkg-disk-path",
                            &[("path", FluentValue::from(dest.display().to_string()))],
                        );
                        ui.label(
                            RichText::new(path_lbl)
                                .small()
                                .color(Color32::from_gray(170)),
                        );
                    } else if let Some(crate::io::SaveTarget::Folder(dir)) = &self.save_target {
                        let path_lbl = tr_args(
                            locale,
                            "split-pkg-disk-path",
                            &[(
                                "path",
                                FluentValue::from(
                                    dir.join(dlg.new_filename.trim()).display().to_string(),
                                ),
                            )],
                        );
                        ui.label(
                            RichText::new(path_lbl)
                                .small()
                                .color(Color32::from_gray(170)),
                        );
                    }
                }

                if let Some(err) = &dlg.error {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(err)
                            .small()
                            .color(Color32::from_rgb(245, 115, 115)),
                    );
                }

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button(tr(locale, TextKey::Apply)).clicked() {
                        confirmed = true;
                    }
                    if ui.button(tr(locale, TextKey::Cancel)).clicked() {
                        keep = false;
                    }
                });
            });

        if confirmed {
            let options = SplitPackageOptions {
                add_import_in_parent: dlg.add_import_in_parent,
                preserve_parent_imports: dlg.preserve_parent_imports,
            };
            match self.extract_package_to_new_file(
                &dlg.package_id,
                &dlg.new_filename,
                options,
                dlg.switch_to_new_file,
                dlg.save_to_disk_now,
                dlg.custom_disk_path.clone(),
            ) {
                Ok(()) => {}
                Err(err) => {
                    dlg.error = Some(err);
                    self.split_package_dialog = Some(dlg);
                }
            }
        } else if keep {
            self.split_package_dialog = Some(dlg);
        }
    }

    pub(crate) fn show_activity_rail(&mut self, ui: &mut Ui) {
        let locale = self.settings.locale;
        let palette = ThemePalette::for_mode(self.settings.theme);
        let active_center = self.center_dock.find_active_focused().map(|(_, t)| *t);
        let trace_active = matches!(active_center, Some(CenterTab::Traceability));
        let verify_active = matches!(active_center, Some(CenterTab::Verification));
        let hara_active = matches!(active_center, Some(CenterTab::Hara));
        let tara_active = matches!(active_center, Some(CenterTab::Tara));
        let variability_active = matches!(active_center, Some(CenterTab::Variability));
        let simulation_active = matches!(active_center, Some(CenterTab::Simulation));
        let trade_studies_active = matches!(active_center, Some(CenterTab::TradeStudies));
        let ai_active = self.inspector_open && self.inspector_tab == InspectorTab::Ai;

        egui::Panel::left("syssur_activity_rail")
            .resizable(false)
            .exact_size(42.0)
            .frame(
                egui::Frame::side_top_panel(ui.style())
                    .fill(palette.panel_bg)
                    .inner_margin(egui::Margin::symmetric(5, 8))
                    .stroke(egui::Stroke::new(1.0, palette.border_hairline)),
            )
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;

                    if rail_button(
                        ui,
                        UiIcon::Explorer,
                        self.explorer_open,
                        tr(locale, TextKey::RailExplorer),
                        &palette,
                    )
                    .clicked()
                    {
                        self.explorer_open = !self.explorer_open;
                    }

                    if rail_button(
                        ui,
                        UiIcon::Traceability,
                        trace_active,
                        tr(locale, TextKey::RailTraceability),
                        &palette,
                    )
                    .clicked()
                    {
                        self.active_view_tab = None;
                        self.focus_center_tab(CenterTab::Traceability);
                    }

                    if rail_button(
                        ui,
                        UiIcon::Verification,
                        verify_active,
                        tr(locale, TextKey::RailVerification),
                        &palette,
                    )
                    .clicked()
                    {
                        self.active_view_tab = None;
                        self.focus_center_tab(CenterTab::Verification);
                    }

                    if rail_button(
                        ui,
                        UiIcon::Safety,
                        hara_active,
                        tr(locale, TextKey::RailHara),
                        &palette,
                    )
                    .clicked()
                    {
                        self.active_view_tab = None;
                        self.focus_center_tab(CenterTab::Hara);
                    }

                    if rail_button(
                        ui,
                        UiIcon::Cyber,
                        tara_active,
                        tr(locale, TextKey::RailTara),
                        &palette,
                    )
                    .clicked()
                    {
                        self.active_view_tab = None;
                        self.focus_center_tab(CenterTab::Tara);
                    }

                    if rail_button(
                        ui,
                        UiIcon::Variability,
                        variability_active,
                        tr(locale, TextKey::RailVariability),
                        &palette,
                    )
                    .clicked()
                    {
                        self.active_view_tab = None;
                        self.focus_center_tab(CenterTab::Variability);
                    }

                    if rail_button(
                        ui,
                        UiIcon::Simulation,
                        simulation_active,
                        tr(locale, TextKey::RailSimulation),
                        &palette,
                    )
                    .clicked()
                    {
                        self.active_view_tab = None;
                        self.focus_center_tab(CenterTab::Simulation);
                    }

                    if rail_button(
                        ui,
                        UiIcon::TradeStudies,
                        trade_studies_active,
                        tr(locale, TextKey::RailTradeStudies),
                        &palette,
                    )
                    .clicked()
                    {
                        self.active_view_tab = None;
                        self.focus_center_tab(CenterTab::TradeStudies);
                    }

                    if rail_button(
                        ui,
                        UiIcon::Ai,
                        ai_active,
                        tr(locale, TextKey::RailAi),
                        &palette,
                    )
                    .clicked()
                    {
                        if ai_active {
                            self.inspector_open = false;
                        } else {
                            self.inspector_open = true;
                            self.inspector_tab = InspectorTab::Ai;
                        }
                    }

                    ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                        if rail_button(
                            ui,
                            UiIcon::Settings,
                            self.settings.settings_open,
                            tr(locale, TextKey::RailSettings),
                            &palette,
                        )
                        .clicked()
                        {
                            self.settings.settings_open = !self.settings.settings_open;
                        }
                        if rail_button(
                            ui,
                            UiIcon::AlmSync,
                            self.alm_modal.open,
                            tr(locale, TextKey::AlmSyncTip),
                            &palette,
                        )
                        .clicked()
                        {
                            self.alm_modal.open = !self.alm_modal.open;
                        }
                    });
                });
            });
    }

    pub(crate) fn show_top_bar(&mut self, ui: &mut Ui) {
        let now = ui.input(|i| i.time);
        let locale = self.settings.locale;
        let palette = ThemePalette::for_mode(self.settings.theme);

        egui::Panel::top("syssur_top_bar")
            .exact_size(34.0)
            .frame(
                egui::Frame::side_top_panel(ui.style())
                    .fill(palette.panel_bg)
                    .inner_margin(egui::Margin::symmetric(10, 4))
                    .stroke(egui::Stroke::new(1.0, palette.border_hairline)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new("SYSSUR")
                            .size(14.0)
                            .strong()
                            .color(palette.accent),
                    );
                    ui.separator();

                    ui.menu_button(
                        format!(
                            "{} ({}{})",
                            tr(locale, TextKey::Project),
                            self.project_name,
                            if self.has_unsaved_changes { "*" } else { "" }
                        ),
                        |ui| {
                            #[cfg(not(target_arch = "wasm32"))]
                            {
                                if ui
                                    .button(format!("{} (Ctrl+O)", tr(locale, TextKey::OpenFiles)))
                                    .clicked()
                                {
                                    self.open_model_files_dialog();
                                    ui.close();
                                }
                                if ui.button(tr(locale, TextKey::OpenFolder)).clicked() {
                                    self.open_model_folder_dialog();
                                    ui.close();
                                }
                            }
                            if ui
                                .button(format!("{} (Ctrl+S)", tr(locale, TextKey::Save)))
                                .clicked()
                            {
                                self.save_model();
                                ui.close();
                            }
                            if ui
                                .button(format!("{} (Ctrl+Shift+S)", tr(locale, TextKey::SaveAs)))
                                .clicked()
                            {
                                self.save_model_as();
                                ui.close();
                            }
                            ui.separator();
                            let recents = self.settings.recent_workspaces.clone();
                            ui.menu_button(tr(locale, TextKey::RecentWorkspaces), |ui| {
                                if recents.is_empty() {
                                    ui.add_enabled(
                                        false,
                                        egui::Button::new(tr(
                                            locale,
                                            TextKey::RecentWorkspacesEmpty,
                                        )),
                                    );
                                } else {
                                    for entry in &recents {
                                        if ui
                                            .button(&entry.label)
                                            .on_hover_text(&entry.path)
                                            .clicked()
                                        {
                                            self.open_recent_workspace(entry);
                                            ui.close();
                                        }
                                    }
                                    ui.separator();
                                    if ui
                                        .button(tr(locale, TextKey::ClearRecentWorkspaces))
                                        .clicked()
                                    {
                                        self.settings.recent_workspaces.clear();
                                        self.settings.save();
                                        ui.close();
                                    }
                                }
                            });
                            ui.separator();
                            if ui.button(tr(locale, TextKey::RoverSystem)).clicked() {
                                self.load_preset(ProjectPreset::RoverSystem);
                                self.settings.record_recent_workspace(
                                    crate::app::RecentWorkspaceEntry {
                                        label: "Rover System".to_string(),
                                        path: "rover-system".to_string(),
                                        kind: crate::app::RecentWorkspaceKind::Preset,
                                    },
                                );
                                ui.close();
                            }
                            if ui.button(tr(locale, TextKey::DoorbellSystem)).clicked() {
                                self.load_preset(ProjectPreset::DoorbellSystem);
                                self.settings.record_recent_workspace(
                                    crate::app::RecentWorkspaceEntry {
                                        label: "Doorbell System".to_string(),
                                        path: "doorbell-system".to_string(),
                                        kind: crate::app::RecentWorkspaceKind::Preset,
                                    },
                                );
                                ui.close();
                            }
                            if ui
                                .button(tr(locale, TextKey::PresetAutomotiveAeb))
                                .clicked()
                            {
                                self.load_preset(ProjectPreset::AutomotiveAebSafety);
                                self.settings.record_recent_workspace(
                                    crate::app::RecentWorkspaceEntry {
                                        label: "Automotive AEB (ISO 26262 HARA)".to_string(),
                                        path: "automotive-aeb-safety".to_string(),
                                        kind: crate::app::RecentWorkspaceKind::Preset,
                                    },
                                );
                                ui.close();
                            }
                            if ui
                                .button(tr(locale, TextKey::PresetConnectedVehicleTara))
                                .clicked()
                            {
                                self.load_preset(ProjectPreset::ConnectedVehicleTara);
                                self.settings.record_recent_workspace(
                                    crate::app::RecentWorkspaceEntry {
                                        label: "Connected Vehicle (ISO 21434 TARA)".to_string(),
                                        path: "connected-vehicle-tara".to_string(),
                                        kind: crate::app::RecentWorkspaceKind::Preset,
                                    },
                                );
                                ui.close();
                            }
                            if ui
                                .button(tr(locale, TextKey::PresetVehicleProductLine))
                                .clicked()
                            {
                                self.load_preset(ProjectPreset::VehicleProductLine);
                                self.settings.record_recent_workspace(
                                    crate::app::RecentWorkspaceEntry {
                                        label: "Vehicle Product Line (MBPLE)".to_string(),
                                        path: "vehicle-product-line".to_string(),
                                        kind: crate::app::RecentWorkspaceKind::Preset,
                                    },
                                );
                                ui.close();
                            }
                            if ui
                                .button(tr(locale, TextKey::PresetAutosarVehicleEcu))
                                .clicked()
                            {
                                self.load_preset(ProjectPreset::AutosarVehicleEcu);
                                self.settings.record_recent_workspace(
                                    crate::app::RecentWorkspaceEntry {
                                        label: "AUTOSAR Vehicle ECU (ARXML)".to_string(),
                                        path: "autosar-vehicle-ecu".to_string(),
                                        kind: crate::app::RecentWorkspaceKind::Preset,
                                    },
                                );
                                ui.close();
                            }
                            if ui
                                .button(tr(locale, TextKey::PresetEvThermalCruiseSil))
                                .clicked()
                            {
                                self.load_preset(ProjectPreset::EvThermalCruiseSil);
                                self.settings.record_recent_workspace(
                                    crate::app::RecentWorkspaceEntry {
                                        label: "EV Thermal & Cruise SIL (FMI / Trade Study)"
                                            .to_string(),
                                        path: "ev-thermal-cruise-sil".to_string(),
                                        kind: crate::app::RecentWorkspaceKind::Preset,
                                    },
                                );
                                ui.close();
                            }
                            if ui.button(tr(locale, TextKey::NewBlankProject)).clicked() {
                                self.load_preset(ProjectPreset::BlankProject);
                                ui.close();
                            }
                            ui.separator();
                            if ui.button(tr(locale, TextKey::ImportSysml)).clicked() {
                                self.io_modal.kind = IoModalKind::Import;
                                self.io_modal.open = true;
                                ui.close();
                            }
                            if ui
                                .button(tr(locale, TextKey::ImportSysmlV1))
                                .on_hover_text(tr(locale, TextKey::ImportSysmlV1Tip))
                                .clicked()
                            {
                                self.migrate_modal.open = true;
                                ui.close();
                            }
                            if ui.button(tr(locale, TextKey::ExportSysml)).clicked() {
                                self.io_modal.kind = IoModalKind::Export;
                                self.io_modal.open = true;
                                ui.close();
                            }
                            if ui
                                .button(tr(locale, TextKey::DocGenOpen))
                                .on_hover_text(tr(locale, TextKey::DocGenOpenTip))
                                .clicked()
                            {
                                self.docgen_modal
                                    .open_for_project(&self.project_name, locale);
                                ui.close();
                            }
                            ui.separator();
                            if ui.button(tr(locale, TextKey::AlmSync)).clicked() {
                                self.alm_modal.open = true;
                                ui.close();
                            }
                        },
                    );

                    let save_tip = match &self.save_target {
                        Some(target) => tr_args(
                            locale,
                            "save-to-target-tip",
                            &[("target", FluentValue::from(target.display_label()))],
                        ),
                        None => tr(locale, TextKey::SaveModelTip).to_string(),
                    };
                    if icon_button(
                        ui,
                        UiIcon::Save,
                        self.has_unsaved_changes,
                        true,
                        &save_tip,
                        &palette,
                    )
                    .clicked()
                    {
                        self.save_model();
                    }
                    if self.has_unsaved_changes {
                        ui.label(RichText::new("●").small().color(palette.warning));
                    }

                    ui.separator();
                    if icon_button(
                        ui,
                        UiIcon::Undo,
                        false,
                        self.history.can_undo(),
                        tr(locale, TextKey::Undo),
                        &palette,
                    )
                    .clicked()
                    {
                        self.undo();
                    }
                    if icon_button(
                        ui,
                        UiIcon::Redo,
                        false,
                        self.history.can_redo(),
                        tr(locale, TextKey::Redo),
                        &palette,
                    )
                    .clicked()
                    {
                        self.redo();
                    }

                    // Compact Spotlight-style Command & Symbol Palette pill
                    ui.add_space(6.0);
                    let avail_w = ui.available_width();
                    let pill_w = (avail_w * 0.42).clamp(150.0, 320.0);
                    if avail_w > 240.0 {
                        let (pill_rect, pill_resp) =
                            ui.allocate_exact_size(egui::vec2(pill_w, 22.0), egui::Sense::click());
                        if ui.is_rect_visible(pill_rect) {
                            let fill = if pill_resp.hovered() {
                                palette.elevated_bg
                            } else {
                                palette.input_bg
                            };
                            let border = if pill_resp.hovered() {
                                palette.accent
                            } else {
                                palette.border_hairline
                            };
                            ui.painter().rect(
                                pill_rect,
                                6.0,
                                fill,
                                egui::Stroke::new(1.0, border),
                                egui::StrokeKind::Inside,
                            );
                            let icon_rect = egui::Rect::from_center_size(
                                egui::pos2(pill_rect.left() + 14.0, pill_rect.center().y),
                                egui::vec2(12.0, 12.0),
                            );
                            paint_icon(ui.painter(), icon_rect, UiIcon::Search, palette.text_muted);
                            ui.painter().text(
                                egui::pos2(pill_rect.left() + 26.0, pill_rect.center().y),
                                egui::Align2::LEFT_CENTER,
                                tr(locale, TextKey::CmdPalTrigger),
                                egui::FontId::proportional(11.5),
                                palette.text_muted,
                            );
                            let kbd = if cfg!(target_os = "macos") {
                                "⌘K"
                            } else {
                                "Ctrl+K"
                            };
                            let kbd_rect = egui::Rect::from_center_size(
                                egui::pos2(pill_rect.right() - 26.0, pill_rect.center().y),
                                egui::vec2(42.0, 16.0),
                            );
                            ui.painter().rect_filled(kbd_rect, 4.0, palette.panel_bg);
                            ui.painter().text(
                                kbd_rect.center(),
                                egui::Align2::CENTER_CENTER,
                                kbd,
                                egui::FontId::monospace(10.0),
                                palette.text_muted,
                            );
                        }
                        if pill_resp.clicked() {
                            self.command_palette.open_fresh();
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_button(
                            ui,
                            UiIcon::Inspector,
                            self.inspector_open,
                            true,
                            tr(locale, TextKey::ToggleInspector),
                            &palette,
                        )
                        .clicked()
                        {
                            self.inspector_open = !self.inspector_open;
                        }

                        let theme_icon = if self.settings.theme.is_dark() {
                            UiIcon::Sun
                        } else {
                            UiIcon::Moon
                        };
                        if icon_button(
                            ui,
                            theme_icon,
                            false,
                            true,
                            tr(locale, TextKey::ThemeToggleTip),
                            &palette,
                        )
                        .clicked()
                        {
                            self.settings.theme = self.settings.theme.toggle();
                            save_theme_mode(self.settings.theme);
                            self.settings.save();
                            crate::ui::theme::apply_theme(ui.ctx(), self.settings.theme);
                        }

                        if !self.collab.presences.is_empty() {
                            for peer in self.collab.presences.values() {
                                let [pr, pg, pb] = if peer.color_rgb == [0, 0, 0] {
                                    syssur_collab::color_for_user_id(&peer.user_id)
                                } else {
                                    peer.color_rgb
                                };
                                let col = Color32::from_rgb(pr, pg, pb);
                                let tip = format!(
                                    "{}\n{}: {}\n{}: {}\n{}: {}",
                                    peer.display_name,
                                    tr(locale, TextKey::SyncPeerFile),
                                    peer.active_file.as_deref().unwrap_or("-"),
                                    tr(locale, TextKey::SyncPeerView),
                                    peer.active_view.as_deref().unwrap_or("-"),
                                    tr(locale, TextKey::SyncPeerSelected),
                                    peer.selected_instance.as_deref().unwrap_or("-")
                                );
                                egui::Frame::NONE
                                    .fill(Color32::from_rgba_unmultiplied(pr, pg, pb, 38))
                                    .stroke(egui::Stroke::new(1.0, col))
                                    .corner_radius(10.0)
                                    .inner_margin(egui::Margin::symmetric(7, 2))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(format!("● {}", peer.display_name))
                                                .small()
                                                .color(col),
                                        )
                                        .on_hover_text(tip);
                                    });
                            }
                        }

                        let (dot_color, conn_label) = match self.conn_status {
                            ConnStatus::Online => (palette.success, tr(locale, TextKey::Online)),
                            ConnStatus::Connecting => {
                                (palette.warning, tr(locale, TextKey::Syncing))
                            }
                            ConnStatus::Offline => {
                                (palette.text_muted, tr(locale, TextKey::Offline))
                            }
                        };
                        let role_suffix = self
                            .governance
                            .effective_policy
                            .as_ref()
                            .filter(|_| self.conn_status == ConnStatus::Online)
                            .map(|p| format!(" [{}]", p.role.label()))
                            .unwrap_or_default();
                        ui.menu_button(
                            RichText::new(format!(
                                "● {} ({conn_label}){role_suffix}",
                                tr(locale, TextKey::SyncAndGit)
                            ))
                            .color(dot_color),
                            |ui| {
                                ui.set_min_width(280.0);
                                ui.horizontal(|ui| {
                                    let [cr, cg, cb] = self.local_user_color;
                                    ui.label(
                                        RichText::new("●")
                                            .color(Color32::from_rgb(cr, cg, cb))
                                            .strong(),
                                    );
                                    ui.label(tr(locale, TextKey::SyncDisplayName));
                                    ui.add(
                                        TextEdit::singleline(&mut self.local_display_name)
                                            .desired_width(150.0)
                                            .hint_text(tr(locale, TextKey::SyncYourNameHint)),
                                    );
                                });
                                ui.separator();
                                ui.label(tr(locale, TextKey::SyncWsUrl));
                                ui.add(
                                    TextEdit::singleline(&mut self.ws_url)
                                        .desired_width(260.0)
                                        .hint_text("ws://127.0.0.1:8090/ws/projects/rover-system"),
                                );
                                ui.label(tr(locale, TextKey::GovernanceBearerToken));
                                ui.add(
                                    TextEdit::singleline(&mut self.governance.auth_token)
                                        .password(true)
                                        .desired_width(260.0)
                                        .hint_text("eyJhbGciOi... (optional OIDC JWT)"),
                                );
                                ui.horizontal(|ui| {
                                    if self.ws_client.is_none() {
                                        if ui.button(tr(locale, TextKey::Connect)).clicked() {
                                            self.connect_ws(now);
                                        }
                                    } else if ui.button(tr(locale, TextKey::Disconnect)).clicked() {
                                        self.disconnect_ws();
                                    }
                                    if ui
                                        .add_enabled(
                                            self.conn_status == ConnStatus::Online
                                                && self.governance.can_commit_git(),
                                            egui::Button::new(tr(
                                                locale,
                                                TextKey::CommitGitSnapshot,
                                            )),
                                        )
                                        .clicked()
                                    {
                                        let summary = self
                                            .history
                                            .entries()
                                            .last()
                                            .map(|e| format!("Syssur: {}", e.summary))
                                            .unwrap_or_else(|| "Syssur model snapshot".to_string());
                                        self.send_sync_msg(&SyncMessage::CommitSnapshot {
                                            message: summary,
                                        });
                                        self.status_line =
                                            tr(locale, TextKey::SyncGitRequested).to_string();
                                        ui.close();
                                    }
                                });
                                ui.separator();
                                if ui.button(tr(locale, TextKey::GovernanceOpenBtn)).clicked() {
                                    self.governance.open = true;
                                    self.governance.fetch_policy(&self.ws_url, ui.ctx());
                                    ui.close();
                                }
                            },
                        );
                    });
                });
            });
    }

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
                        self.inspector_open = true;
                        self.inspector_tab = InspectorTab::Code;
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
        if !self.inspector_open {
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
                let ctx_clone = child_ui.ctx().clone();
                if let Some(act) = show_inspector_panel(
                    &mut child_ui,
                    &mut self.inspector_tab,
                    &mut self.inspector_draft,
                    &mut self.llm,
                    &InspectorContext {
                        selected: &self.selected_target,
                        graph: &self.graph,
                        active_layout,
                        collab: &self.collab,
                        external_libraries: &self.external_libraries,
                        cached_lib_symbols: &self.cached_lib_symbols,
                        active_file: &self.active_file,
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
                                self.inspector_tab = InspectorTab::Code;
                                self.inspector_draft.code_editor.pending_jump =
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
                        InspectorAction::EditFileText { file, text } => {
                            self.apply_and_broadcast_text(&file, &text);
                        }
                        InspectorAction::FormatFile { file } => {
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
                                self.inspector_tab = InspectorTab::Code;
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
                            self.inspector_tab = InspectorTab::Code;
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
                                    self.llm.chat_log.push(crate::llm::ChatEntry::Error(err));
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
