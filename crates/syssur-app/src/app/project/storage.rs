use super::*;

impl SyssurApp {
    pub(crate) fn save_model(&mut self) {
        self.flush_pending_editor_reparse();
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(mut target) = self.save_target.take() {
                let texts = self.collab.snapshot_texts();
                match crate::io::write_workspace_to_target(&mut target, &texts) {
                    Ok(count) => {
                        let label = target.display_label();
                        self.save_target = Some(target);
                        self.has_unsaved_changes = false;
                        self.status_line = format!("Saved {count} file(s) to {label}");
                    }
                    Err(err) => {
                        self.save_target = Some(target);
                        self.status_line = format!("Save failed: {err}");
                    }
                }
            } else {
                self.save_model_as();
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            let texts = self.collab.snapshot_texts();
            if crate::vscode::is_vscode_host() {
                let updates = texts
                    .into_iter()
                    .map(|(path, content)| crate::vscode::HostFileEntry { path, content })
                    .collect::<Vec<_>>();
                let count = updates.len();
                let active_file = (!self.active_file.is_empty()).then(|| self.active_file.clone());
                match crate::vscode::post_to_host(&crate::vscode::AppToHostMessage::SyncFiles {
                    updates,
                    deleted: Vec::new(),
                    active_file,
                }) {
                    Ok(()) => {
                        self.has_unsaved_changes = false;
                        self.status_line = format!("Syncing {count} file(s) to VS Code…");
                    }
                    Err(err) => {
                        self.status_line = format!("VS Code sync failed: {err}");
                    }
                }
            } else {
                self.status_line = crate::io::save_workspace_wasm(&texts);
                self.has_unsaved_changes = false;
            }
        }
    }

    pub(crate) fn save_model_as(&mut self) {
        self.flush_pending_editor_reparse();
        #[cfg(not(target_arch = "wasm32"))]
        {
            let texts = self.collab.snapshot_texts();
            match crate::io::save_workspace_as_native(&self.project_name, &self.active_file, &texts)
            {
                Some(Ok((target, new_name, count))) => {
                    let label = target.display_label();
                    self.project_name = new_name;
                    self.save_target = Some(target);
                    self.has_unsaved_changes = false;
                    self.status_line = format!("Saved {count} file(s) to {label}");
                }
                Some(Err(err)) => {
                    self.status_line = format!("Save failed: {err}");
                }
                None => {
                    self.status_line = "Save cancelled".to_string();
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            self.modals.io.kind = crate::io::IoModalKind::Export;
            self.modals.io.open = true;
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn open_model_files_dialog(&mut self) {
        let (files, save_target) = crate::io::pick_model_files_with_target_native();
        if !files.is_empty() {
            let count = files.len();
            self.open_imported_files_with_target(files, true, save_target);
            self.status_line = format!("Opened {count} model file(s)");
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn open_model_folder_dialog(&mut self) {
        if let Some((dir, files)) = crate::io::pick_folder_model_files_native() {
            if files.is_empty() {
                self.status_line = format!("No .sysml/.kerml files found in {}", dir.display());
                return;
            }
            let count = files.len();
            let folder_name = dir
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            self.open_imported_files_with_target(
                files,
                true,
                Some(SaveTarget::Folder(dir.clone())),
            );
            if let Some(name) = folder_name {
                self.project_name = name;
            }
            self.status_line = format!("Opened {count} file(s) from {}", dir.display());
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn open_from_path(&mut self, path: &std::path::Path) -> Result<(), String> {
        if path.is_dir() {
            let files = crate::io::read_folder_model_files(path)?;
            if files.is_empty() {
                return Err(format!("No .sysml/.kerml files in {}", path.display()));
            }
            let count = files.len();
            let folder_name = path
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            self.open_imported_files_with_target(
                files,
                true,
                Some(SaveTarget::Folder(path.to_path_buf())),
            );
            if let Some(name) = folder_name {
                self.project_name = name;
            }
            self.status_line = format!("Opened {count} file(s) from {}", path.display());
            Ok(())
        } else {
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("model.sysml")
                .to_string();
            let content = std::fs::read_to_string(path)
                .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
            self.open_imported_files_with_target(
                vec![(name.clone(), content)],
                true,
                Some(SaveTarget::SingleFile {
                    workspace_file: name,
                    path: path.to_path_buf(),
                }),
            );
            self.status_line = format!("Opened {}", path.display());
            Ok(())
        }
    }

    pub(crate) fn save_tab_layout(&mut self, tab_id: usize) {
        self.flush_pending_editor_reparse();
        let Some((scope, view_kind, ar, overrides, dsl)) = self.view_tabs.get(&tab_id).map(|t| {
            let default_dir = default_direction_for_view(t.view_kind);
            let overrides = t.current_layout_overrides();
            let dsl = overrides.to_dsl(default_dir);
            (
                t.scope.clone(),
                t.view_kind,
                t.effective_aspect_ratio(),
                overrides,
                dsl,
            )
        }) else {
            return;
        };

        match scope {
            ViewScope::SysmlView(vid) => {
                let Some((file, view_name)) = self
                    .graph
                    .views
                    .get(&vid)
                    .map(|v| (v.span.file.clone(), v.name.clone()))
                else {
                    self.status_line = "Save layout failed: view no longer exists".to_string();
                    return;
                };
                self.execute_command(SyssurCommand::SetViewLayout {
                    file,
                    view_name: view_name.clone(),
                    layout_data: dsl.clone(),
                });
                if let Some(tab) = self.view_tabs.get_mut(&tab_id) {
                    tab.saved_aspect_ratio = dsl.as_ref().map(|_| ar);
                    tab.source_layout_raw = dsl.clone();
                    tab.saved_layout_snapshot = dsl.clone();
                    tab.startup_autolayout_pending = false;
                }
                self.status_line = if dsl.is_some() {
                    format!("Saved layout in view '{view_name}'")
                } else {
                    format!("Cleared saved layout in view '{view_name}'")
                };
            }
            ViewScope::AdHocRoot(root_id) => {
                let Some((package, file, expose)) = self.resolve_view_target_for_root(&root_id)
                else {
                    self.status_line =
                        "Save layout failed: could not locate target package/file".to_string();
                    return;
                };
                let view_name = self.unique_view_name(root_id.short_name());
                let view_kind_name = standard_view_def_name(view_kind).to_string();
                self.execute_command(SyssurCommand::CreateView {
                    file: file.clone(),
                    package,
                    name: view_name.clone(),
                    view_kind: view_kind_name,
                    expose: vec![expose],
                });
                if dsl.is_some() {
                    self.execute_command(SyssurCommand::SetViewLayout {
                        file: file.clone(),
                        view_name: view_name.clone(),
                        layout_data: dsl.clone(),
                    });
                }
                if let Some(new_vid) = self
                    .graph
                    .views
                    .values()
                    .find(|v| v.name == view_name && v.span.file == file)
                    .map(|v| v.id.clone())
                {
                    if let Some(tab) = self.view_tabs.get_mut(&tab_id) {
                        tab.title = view_name.clone();
                        tab.scope = ViewScope::SysmlView(new_vid);
                        tab.hydrate_from_saved_layout(dsl.as_deref());
                        if dsl.is_none() {
                            tab.direction = overrides
                                .direction
                                .unwrap_or_else(|| default_direction_for_view(view_kind));
                        }
                        tab.startup_autolayout_pending = false;
                    }
                    self.rebuild_tab_layout(tab_id);
                }
                self.status_line = format!("Created view '{view_name}' with saved layout");
            }
            ViewScope::Workspace => {
                self.status_line =
                    "Save layout is not supported directly on the whole-workspace view".to_string();
            }
        }
    }

    fn resolve_view_target_for_root(
        &self,
        root_id: &ElementId,
    ) -> Option<(String, String, String)> {
        let format_path = |raw: &str| -> String {
            raw.split("::")
                .map(format_sysml_name)
                .collect::<Vec<_>>()
                .join("::")
        };
        if let Some(pkg) = self.graph.packages.get(root_id) {
            return Some((
                pkg.name.clone(),
                pkg.span.file.clone(),
                format!("{}::**", format_path(pkg.id.as_str())),
            ));
        }

        let elem_file = self
            .graph
            .resolve_part_def(root_id)
            .map(|e| e.span.file.clone())
            .or_else(|| {
                self.graph
                    .top_level_parts
                    .get(root_id)
                    .map(|e| e.span.file.clone())
            })
            .or_else(|| self.graph.states.get(root_id).map(|e| e.span.file.clone()))
            .or_else(|| self.graph.actions.get(root_id).map(|e| e.span.file.clone()))
            .or_else(|| {
                self.graph
                    .sequences
                    .get(root_id)
                    .map(|e| e.span.file.clone())
            })
            .or_else(|| {
                self.graph
                    .requirements
                    .get(root_id)
                    .map(|e| e.span.file.clone())
            })
            .or_else(|| {
                self.graph
                    .generic_elements
                    .get(root_id)
                    .map(|e| e.span.file.clone())
            })
            .unwrap_or_else(|| self.active_file.clone());

        let root_pkg_prefix = root_id.as_str().split("::").next().unwrap_or("");
        let pkg = self
            .graph
            .packages
            .values()
            .find(|p| !p.is_library && p.span.file == elem_file && p.id.as_str() == root_pkg_prefix)
            .or_else(|| {
                self.graph
                    .packages
                    .values()
                    .find(|p| !p.is_library && p.span.file == elem_file)
            })
            .or_else(|| self.graph.packages.values().find(|p| !p.is_library))?;

        Some((
            pkg.name.clone(),
            pkg.span.file.clone(),
            format_path(root_id.as_str()),
        ))
    }

    fn unique_view_name(&self, short_name: &str) -> String {
        let cleaned: String = short_name
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        let stem = if cleaned.is_empty() {
            "Diagram".to_string()
        } else {
            cleaned
        };
        let base = format!("{stem}View");
        if !self.graph.views.values().any(|v| v.name == base) {
            return base;
        }
        for i in 2..1000 {
            let cand = format!("{base}{i}");
            if !self.graph.views.values().any(|v| v.name == cand) {
                return cand;
            }
        }
        format!("{base}_{}", self.graph.views.len() + 1)
    }
}

fn standard_view_def_name(kind: ViewKind) -> &'static str {
    match kind {
        ViewKind::General => "GeneralView",
        ViewKind::Interconnection => "InterconnectionView",
        ViewKind::ActionFlow => "ActionFlowView",
        ViewKind::StateTransition => "StateTransitionView",
        ViewKind::Sequence => "SequenceView",
        ViewKind::Geometry => "GeometryView",
        ViewKind::Grid => "GridView",
        ViewKind::Browser => "BrowserView",
    }
}
