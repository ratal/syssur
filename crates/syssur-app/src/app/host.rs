use super::*;

fn apply_vscode_file_updates(
    collab: &mut ProjectCollab,
    updates: Vec<crate::vscode::HostFileEntry>,
    deleted: Vec<String>,
) -> Result<bool, String> {
    let mut changed = false;
    for path in deleted {
        if collab.files.remove(&path).is_some() {
            changed = true;
        }
    }
    for update in updates {
        if collab.files.contains_key(&update.path) {
            let delta = collab
                .set_file_text(&update.path, &update.content)
                .map_err(|error| format!("update {}: {error}", update.path))?;
            changed |= delta.is_some();
        } else {
            collab
                .open_file(&update.path, &update.content)
                .map_err(|error| format!("open {}: {error}", update.path))?;
            changed = true;
        }
    }
    Ok(changed)
}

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
            crate::vscode::HostToAppMessage::WorkspaceFilesChanged {
                updates,
                deleted,
                active_file,
            } => {
                self.apply_vscode_workspace_file_changes(updates, deleted, active_file);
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
        let deleted = self
            .collab
            .files
            .keys()
            .filter(|path| !incoming.contains_key(*path))
            .cloned()
            .collect();
        let updates = incoming
            .into_iter()
            .map(|(path, content)| crate::vscode::HostFileEntry { path, content })
            .collect();
        let any_changed = match apply_vscode_file_updates(&mut self.collab, updates, deleted) {
            Ok(changed) => changed,
            Err(error) => {
                self.status_line = format!("VS Code workspace update failed: {error}");
                return;
            }
        };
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

    pub(super) fn apply_vscode_workspace_file_changes(
        &mut self,
        updates: Vec<crate::vscode::HostFileEntry>,
        deleted: Vec<String>,
        active_file: Option<String>,
    ) {
        let any_changed = match apply_vscode_file_updates(&mut self.collab, updates, deleted) {
            Ok(changed) => changed,
            Err(error) => {
                self.status_line = format!("VS Code workspace update failed: {error}");
                return;
            }
        };

        if let Some(path) = active_file {
            if self.collab.files.contains_key(&path) {
                self.active_file = path;
            }
        } else if !self.collab.files.contains_key(&self.active_file) {
            self.active_file = self.collab.files.keys().next().cloned().unwrap_or_default();
        }

        if any_changed {
            self.inspector.draft.invalidate();
            self.has_unsaved_changes = false;
            self.reparse_and_relayout();
            self.status_line = "Synced workspace edits from VS Code".to_string();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::apply_vscode_file_updates;
    use crate::vscode::HostFileEntry;
    use syssur_collab::ProjectCollab;

    #[test]
    fn vscode_file_changes_update_add_and_delete_without_replacing_other_files() {
        let mut collab = ProjectCollab::default();
        collab
            .open_file("vehicle.sysml", "package Vehicle;")
            .unwrap();
        collab.open_file("legacy.sysml", "package Legacy;").unwrap();
        collab
            .open_file("unchanged.sysml", "package Stable;")
            .unwrap();

        let changed = apply_vscode_file_updates(
            &mut collab,
            vec![HostFileEntry {
                path: "vehicle.sysml".into(),
                content: "package Vehicle { part def Car; }".into(),
            }],
            vec!["legacy.sysml".into()],
        )
        .unwrap();

        assert!(changed);
        assert!(!collab.files.contains_key("legacy.sysml"));
        assert_eq!(
            collab.files["vehicle.sysml"].text(),
            "package Vehicle { part def Car; }"
        );
        assert_eq!(collab.files["unchanged.sysml"].text(), "package Stable;");
    }
}
