use super::*;

impl SyssurApp {
    pub(crate) fn poll_vscode_host(&mut self, ctx: &egui::Context) {
        let msgs = crate::vscode::drain_host_messages();
        for msg in msgs {
            self.apply_vscode_host_message(msg, ctx);
        }
    }

    pub(crate) fn apply_vscode_host_message(
        &mut self,
        msg: crate::vscode::HostToAppMessage,
        ctx: &egui::Context,
    ) {
        match msg {
            crate::vscode::HostToAppMessage::Init {
                theme,
                workspace_name,
                files,
                active_file,
                copilot_models,
                extension_version,
            } => {
                self.vscode_extension_version = extension_version
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
                self.apply_vscode_theme(&theme, ctx);
                self.pending_initial_preset = None;
                self.apply_vscode_workspace_files(files, active_file, true, &workspace_name);
                if !copilot_models.is_empty() {
                    self.handle_vscode_lm_models(copilot_models, None);
                }
            }
            crate::vscode::HostToAppMessage::WorkspaceChanged { files, active_file } => {
                self.apply_vscode_workspace_files(files, active_file, false, "");
            }
            crate::vscode::HostToAppMessage::ThemeChanged { theme } => {
                self.apply_vscode_theme(&theme, ctx);
            }
            crate::vscode::HostToAppMessage::LmModels {
                request_id: _,
                models,
                error,
            } => {
                self.handle_vscode_lm_models(models, error);
            }
            crate::vscode::HostToAppMessage::LmTurnResult {
                request_id,
                ok,
                text,
                tool_calls,
                error,
            } => {
                self.handle_vscode_lm_turn_result(request_id, ok, text, tool_calls, error, ctx);
            }
            crate::vscode::HostToAppMessage::SaveAck { saved_files, error } => {
                if let Some(err) = error {
                    self.status_line = format!("VS Code save failed: {err}");
                } else {
                    self.has_unsaved_changes = false;
                    self.status_line = format!("Saved {} file(s) in VS Code", saved_files.len());
                }
            }
            crate::vscode::HostToAppMessage::AlmHttpResult { .. } => {}
        }
    }

    pub(super) fn apply_vscode_theme(&mut self, theme: &str, ctx: &egui::Context) {
        let mode = if theme.eq_ignore_ascii_case("light") {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        };
        if self.settings.theme != mode || self.settings.last_applied_theme != Some(mode) {
            self.settings.theme = mode;
            crate::ui::theme::apply_theme(ctx, mode);
            self.settings.last_applied_theme = Some(mode);
        }
    }

    pub(super) fn apply_vscode_workspace_files(
        &mut self,
        files: Vec<crate::vscode::HostFileEntry>,
        active_file: Option<String>,
        is_init: bool,
        workspace_name: &str,
    ) {
        if is_init {
            if !workspace_name.is_empty() {
                self.project_name = workspace_name.to_string();
            }
            if files.is_empty() {
                self.collab = ProjectCollab::default();
                self.history = CommandHistory::default();
                self.inspector.selected_target = SelectedTarget::None;
                self.inspector.draft.invalidate();
                self.active_file.clear();
                self.has_unsaved_changes = false;
                self.reparse_and_relayout();
                self.status_line =
                    "Connected to VS Code (no .sysml files in workspace yet)".to_string();
                return;
            }
            let pairs: Vec<(String, String)> =
                files.into_iter().map(|f| (f.path, f.content)).collect();
            let count = pairs.len();
            self.open_imported_files_with_target(pairs, true, None);
            if !workspace_name.is_empty() {
                self.project_name = workspace_name.to_string();
            }
            if let Some(af) = active_file {
                if self.collab.files.contains_key(&af) {
                    self.active_file = af;
                }
            }
            self.has_unsaved_changes = false;
            self.status_line = format!("VS Code workspace loaded ({count} file(s))");
            return;
        }

        let incoming: std::collections::BTreeMap<String, String> =
            files.into_iter().map(|f| (f.path, f.content)).collect();
        let existing_paths: Vec<String> = self.collab.files.keys().cloned().collect();
        let mut any_changed = false;
        for path in existing_paths {
            if !incoming.contains_key(&path) && self.collab.files.remove(&path).is_some() {
                any_changed = true;
            }
        }
        for (path, content) in &incoming {
            if self.collab.files.contains_key(path) {
                if let Ok(Some(_)) = self.collab.set_file_text(path, content) {
                    any_changed = true;
                }
            } else if self.collab.open_file(path, content).is_ok() {
                any_changed = true;
            }
        }
        if let Some(af) = active_file {
            if self.collab.files.contains_key(&af) {
                self.active_file = af;
            }
        } else if !self.collab.files.contains_key(&self.active_file) {
            self.active_file = self.collab.files.keys().next().cloned().unwrap_or_default();
        }
        if any_changed {
            self.inspector.draft.invalidate();
            self.has_unsaved_changes = false;
            self.reparse_and_relayout();
            self.status_line = "Synced workspace changes from VS Code".to_string();
        }
    }
}
