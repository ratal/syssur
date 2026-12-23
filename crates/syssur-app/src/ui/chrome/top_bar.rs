use super::*;

impl SyssurApp {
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
                                self.modals.io.kind = IoModalKind::Import;
                                self.modals.io.open = true;
                                ui.close();
                            }
                            if ui
                                .button(tr(locale, TextKey::ImportSysmlV1))
                                .on_hover_text(tr(locale, TextKey::ImportSysmlV1Tip))
                                .clicked()
                            {
                                self.modals.migrate.open = true;
                                ui.close();
                            }
                            if ui.button(tr(locale, TextKey::ExportSysml)).clicked() {
                                self.modals.io.kind = IoModalKind::Export;
                                self.modals.io.open = true;
                                ui.close();
                            }
                            if ui
                                .button(tr(locale, TextKey::DocGenOpen))
                                .on_hover_text(tr(locale, TextKey::DocGenOpenTip))
                                .clicked()
                            {
                                self.modals
                                    .docgen
                                    .open_for_project(&self.project_name, locale);
                                ui.close();
                            }
                            ui.separator();
                            if ui.button(tr(locale, TextKey::AlmSync)).clicked() {
                                self.modals.alm.open = true;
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
                            self.inspector.open,
                            true,
                            tr(locale, TextKey::ToggleInspector),
                            &palette,
                        )
                        .clicked()
                        {
                            self.inspector.open = !self.inspector.open;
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
                            if let Err(error) = save_theme_mode(self.settings.theme) {
                                self.status_line = format!("Theme persistence failed: {error}");
                            }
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

                        let (dot_color, conn_label) = match self.net.conn_status {
                            ConnStatus::Online => (palette.success, tr(locale, TextKey::Online)),
                            ConnStatus::Connecting => {
                                (palette.warning, tr(locale, TextKey::Syncing))
                            }
                            ConnStatus::Offline => {
                                (palette.text_muted, tr(locale, TextKey::Offline))
                            }
                        };
                        let role_suffix = self
                            .modals
                            .governance
                            .effective_policy
                            .as_ref()
                            .filter(|_| self.net.conn_status == ConnStatus::Online)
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
                                    let [cr, cg, cb] = self.net.local_user_color;
                                    ui.label(
                                        RichText::new("●")
                                            .color(Color32::from_rgb(cr, cg, cb))
                                            .strong(),
                                    );
                                    ui.label(tr(locale, TextKey::SyncDisplayName));
                                    ui.add(
                                        TextEdit::singleline(&mut self.net.local_display_name)
                                            .desired_width(150.0)
                                            .hint_text(tr(locale, TextKey::SyncYourNameHint)),
                                    );
                                });
                                ui.separator();
                                ui.label(tr(locale, TextKey::SyncWsUrl));
                                ui.add(
                                    TextEdit::singleline(&mut self.net.ws_url)
                                        .desired_width(260.0)
                                        .hint_text("ws://127.0.0.1:8090/ws/projects/rover-system"),
                                );
                                ui.label(tr(locale, TextKey::GovernanceBearerToken));
                                ui.add(
                                    TextEdit::singleline(&mut self.modals.governance.auth_token)
                                        .password(true)
                                        .desired_width(260.0)
                                        .hint_text("eyJhbGciOi... (optional OIDC JWT)"),
                                );
                                ui.horizontal(|ui| {
                                    if self.net.ws_client.is_none() {
                                        if ui.button(tr(locale, TextKey::Connect)).clicked() {
                                            self.connect_ws(now);
                                        }
                                    } else if ui.button(tr(locale, TextKey::Disconnect)).clicked() {
                                        self.disconnect_ws();
                                    }
                                    if ui
                                        .add_enabled(
                                            self.net.conn_status == ConnStatus::Online
                                                && self.modals.governance.can_commit_git(),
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
                                    self.modals.governance.open = true;
                                    self.modals
                                        .governance
                                        .fetch_policy(&self.net.ws_url, ui.ctx());
                                    ui.close();
                                }
                            },
                        );
                    });
                });
            });
    }
}
