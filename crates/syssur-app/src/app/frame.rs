use super::*;

impl eframe::App for SyssurApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if let Some(error) = self.settings.persistence_error.take() {
            self.status_line = format!("Settings persistence error: {error}");
        }
        if let Some(preset) = self.pending_initial_preset {
            if ctx.cumulative_frame_nr() >= 1 {
                self.pending_initial_preset = None;
                self.load_preset(preset);
            } else {
                ctx.request_repaint();
            }
        }
        self.apply_display_settings(&ctx);
        if !self.responsive_layout_applied {
            if cfg!(test) {
                self.responsive_layout_applied = true;
            } else if ctx.cumulative_frame_nr() >= 3 {
                self.responsive_layout_applied = true;
                let w = ctx.content_rect().width();
                if w > 100.0 && w < 960.0 {
                    self.inspector.open = false;
                }
            } else {
                ctx.request_repaint();
            }
        }
        self.handle_global_shortcuts(&ctx);
        self.handle_dropped_files(&ctx);

        let now = ui.input(|i| i.time);
        if let Some(due) = self.reparse.pending_at {
            if now >= due {
                self.reparse.pending_at = None;
                self.reparse_and_relayout();
            } else {
                let wait_ms = ((due - now) * 1000.0).clamp(16.0, 200.0) as u64;
                ctx.request_repaint_after(std::time::Duration::from_millis(wait_ms));
            }
        }
        crate::vscode::install_host_bridge(&ctx);
        self.poll_vscode_host(&ctx);
        self.poll_ws(now);
        self.poll_llm(&ctx);
        self.poll_server_verify();
        self.panels.simulation.tick_playback(&self.graph, now);
        if let Some(alm_act) = self.modals.alm.poll() {
            self.apply_alm_ui_action(alm_act);
        }
        self.cjk_fonts
            .poll_and_ensure(&ctx, self.settings.locale, self.settings.settings_open);
        if self.net.conn_status != ConnStatus::Offline
            || self.net.auto_reconnect
            || self.panels.simulation.playing
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        } else if self.llm.is_busy()
            || self.llm.detection_in_progress
            || self.llm.models_fetch_in_progress
            || self.panels.verification.server_verify_in_flight
            || self.modals.alm.busy
            || self.cjk_fonts.is_loading()
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }

        // Order: Top bar -> Status bar -> Activity Rail -> Explorer -> Inspector -> Central DockArea
        self.show_top_bar(ui);
        self.show_status_bar(ui);
        self.show_activity_rail(ui);
        self.show_left_explorer(ui);
        self.show_right_inspector(ui);

        self.show_settings_window(&ctx);
        self.show_rename_window(&ctx);
        self.show_split_package_window(&ctx);
        if self.modals.io.open {
            paint_modal_backdrop(&ctx, self.settings.theme);
            let texts = self.collab.snapshot_texts();
            let active_scene = self.active_diagram_scene();
            if let Some(io_act) = show_io_modal(
                &ctx,
                &mut self.modals.io,
                &crate::io::IoModalContext {
                    project_name: &self.project_name,
                    active_file: &self.active_file,
                    files: &texts,
                    external_libraries: &self.external_libraries,
                    active_scene: active_scene.as_ref(),
                    graph: &self.graph,
                    locale: self.settings.locale,
                },
            ) {
                match io_act {
                    IoAction::ImportFiles {
                        files,
                        replace_workspace,
                        save_target,
                    } => {
                        let count = files.len();
                        self.open_imported_files_with_target(files, replace_workspace, save_target);
                        self.status_line = tr_args(
                            self.settings.locale,
                            "status-imported-files",
                            &[("count", count.into())],
                        );
                    }
                    IoAction::MountLibraries { files } => {
                        let count = files.len();
                        self.mount_external_libraries(files);
                        self.status_line = format!("Mounted {count} external library file(s)");
                    }
                    IoAction::Status(msg) => {
                        self.status_line = msg;
                    }
                }
            }
        }
        if self.modals.alm.open {
            let workspace_dir = match &self.save_target {
                Some(SaveTarget::Folder(dir)) => Some(dir.as_path()),
                Some(SaveTarget::SingleFile { path, .. }) => path.parent(),
                _ => None,
            };
            self.modals.alm.maybe_load_workspace_config(workspace_dir);
            let texts = self.collab.snapshot_texts();
            if let Some(alm_act) = show_alm_modal(
                &ctx,
                &mut self.modals.alm,
                &crate::ui::alm::AlmModalContext {
                    files: &texts,
                    graph: &self.graph,
                    ws_url: &self.net.ws_url,
                    workspace_dir,
                    locale: self.settings.locale,
                    theme: self.settings.theme,
                },
            ) {
                self.apply_alm_ui_action(alm_act);
            }
        }
        if self.modals.migrate.open {
            let texts = self.collab.snapshot_texts();
            if let Some(mig_act) = show_migrate_modal(
                &ctx,
                &mut self.modals.migrate,
                &texts,
                self.settings.locale,
                self.settings.theme,
            ) {
                self.apply_migrate_ui_action(mig_act);
            }
        }
        if self.modals.docgen.open {
            let cjk_script = match self.modals.docgen.spec.locale {
                syssur_docgen::DocLocale::Ko => Some(crate::i18n::fonts::CjkScript::Korean),
                syssur_docgen::DocLocale::Ja => Some(crate::i18n::fonts::CjkScript::Japanese),
                syssur_docgen::DocLocale::ZhCn => {
                    Some(crate::i18n::fonts::CjkScript::SimplifiedChinese)
                }
                _ => None,
            };
            let cjk_font_arc =
                cjk_script.and_then(|s| self.cjk_fonts.cached_font_bytes_for_script(s));
            let dctx = DocGenModalContext {
                graph: &self.graph,
                project_name: &self.project_name,
                cjk_font_bytes: cjk_font_arc.as_deref().map(Vec::as_slice),
                locale: self.settings.locale,
                theme: self.settings.theme,
            };
            if let Some(status) = show_docgen_modal(&ctx, &mut self.modals.docgen, &dctx) {
                self.status_line = status;
            }
        }
        {
            let palette = crate::ui::theme::ThemePalette::for_mode(self.settings.theme);
            show_governance_modal(
                &ctx,
                &mut self.modals.governance,
                &self.net.ws_url,
                self.net.conn_status,
                &self.graph,
                self.settings.locale,
                &palette,
            );
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                let theme = self.settings.theme;
                let mut dock = std::mem::replace(&mut self.center_dock, DockState::new(vec![]));
                let mut viewer = CenterTabViewer { app: self };
                DockArea::new(&mut dock)
                    .style(dock_style(theme, ui.style().as_ref()))
                    .show_inside(ui, &mut viewer);
                self.center_dock = dock;
                if self.panels.hara.open_verification_requested {
                    self.panels.hara.open_verification_requested = false;
                    self.focus_center_tab(CenterTab::Verification);
                }
            });

        if let Some(outcome) = show_command_palette(
            &ctx,
            &mut self.command_palette,
            &self.graph,
            self.settings.locale,
            self.settings.theme,
        ) {
            self.handle_palette_outcome(outcome, &ctx);
        }
    }
}
