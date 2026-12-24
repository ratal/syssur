use super::*;

impl SyssurApp {
    pub(crate) fn scene_for_tab(&self, tab_id: usize) -> Option<syssur_export::DiagramScene> {
        let tab = self.view_tabs.get(&tab_id)?;
        if tab.render_as_textual || !tab.view_mode.is_diagram_canvas() {
            return None;
        }
        let notation = syssur_export::diagram::build_graphical_scene(
            &self.graph,
            &tab.base_input,
            &tab.node_meta,
        );
        Some(syssur_export::DiagramScene {
            title: tab.title.clone(),
            view_kind: tab.view_kind,
            direction: tab.direction,
            input: tab.base_input.clone(),
            layout: tab.layout.clone(),
            meta: tab.node_meta.clone(),
            notation,
        })
    }

    pub(crate) fn active_diagram_scene(&self) -> Option<syssur_export::DiagramScene> {
        self.active_view_tab.and_then(|id| self.scene_for_tab(id))
    }

    pub(super) fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        #[cfg(target_arch = "wasm32")]
        {
            let ready = {
                let mut q = self.pending_dropped_files.borrow_mut();
                std::mem::take(&mut *q)
            };
            if !ready.is_empty() {
                let count = ready.len();
                self.open_imported_files_with_target(ready, false, None);
                self.status_line = tr_args(
                    self.settings.locale,
                    "status-imported-files",
                    &[("count", count.into())],
                );
            }
        }

        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if dropped.is_empty() {
            return;
        }
        #[allow(unused_mut)]
        let mut imported = Vec::new();
        #[cfg(not(target_arch = "wasm32"))]
        let mut path_map = BTreeMap::new();
        for f in dropped {
            let path_ref = f.path();
            let name = path_ref
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("dropped.sysml")
                .to_string();
            let lower = name.to_ascii_lowercase();
            if !lower.ends_with(".sysml") && !lower.ends_with(".kerml") {
                continue;
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                let txt = f
                    .bytes()
                    .ok()
                    .and_then(|b| String::from_utf8(b).ok())
                    .or_else(|| std::fs::read_to_string(path_ref).ok());
                if let Some(txt) = txt {
                    if !path_ref.as_os_str().is_empty() {
                        path_map.insert(name.clone(), path_ref.to_path_buf());
                    }
                    imported.push((name, txt));
                }
            }
            #[cfg(target_arch = "wasm32")]
            {
                let pending = std::rc::Rc::clone(&self.pending_dropped_files);
                let ctx_clone = ctx.clone();
                let name_owned = name;
                wasm_bindgen_futures::spawn_local(async move {
                    if let Ok(bytes) = f.bytes_async().await {
                        if let Ok(txt) = String::from_utf8(bytes) {
                            pending.borrow_mut().push((name_owned, txt));
                            ctx_clone.request_repaint();
                        }
                    }
                });
            }
        }
        if !imported.is_empty() {
            let count = imported.len();
            #[cfg(not(target_arch = "wasm32"))]
            let target = (!path_map.is_empty()).then_some(SaveTarget::FileMap(path_map));
            #[cfg(target_arch = "wasm32")]
            let target = None;
            self.open_imported_files_with_target(imported, false, target);
            self.status_line = tr_args(
                self.settings.locale,
                "status-imported-files",
                &[("count", count.into())],
            );
        }
    }

    pub(super) fn handle_palette_outcome(&mut self, outcome: PaletteOutcome, ctx: &egui::Context) {
        match outcome {
            PaletteOutcome::SelectElement(id) => {
                self.inspector.selected_target = SelectedTarget::Element(id);
                self.inspector.open = true;
                self.inspector.tab = InspectorTab::Details;
            }
            PaletteOutcome::OpenView(vid) => {
                self.open_or_focus_view(&vid);
            }
            PaletteOutcome::RunQuickCli(raw) => {
                self.run_quick_cli(&raw);
            }
            PaletteOutcome::RunCommand(cmd) => match cmd {
                PaletteCommand::Save => self.save_model(),
                PaletteCommand::AutoLayout => {
                    if let Some(tid) = self.active_view_tab {
                        if let Some(tab) = self.view_tabs.get_mut(&tid) {
                            tab.startup_autolayout_pending = false;
                            tab.node_positions.clear();
                            tab.node_size_overrides.clear();
                            tab.port_overrides.clear();
                            tab.edge_overrides.clear();
                            tab.edge_anchor_overrides.clear();
                            tab.saved_aspect_ratio = None;
                            tab.recompute_layout_only();
                            tab.needs_fit = true;
                        }
                    }
                }
                PaletteCommand::FitView => {
                    if let Some(tid) = self.active_view_tab {
                        if let Some(tab) = self.view_tabs.get_mut(&tid) {
                            tab.needs_fit = true;
                        }
                    }
                }
                PaletteCommand::ToggleTheme => {
                    self.settings.theme = self.settings.theme.toggle();
                    if let Err(error) = save_theme_mode(self.settings.theme) {
                        self.status_line = format!("Theme persistence failed: {error}");
                    }
                    self.settings.save();
                }
                PaletteCommand::ToggleExplorer => self.explorer.open = !self.explorer.open,
                PaletteCommand::ToggleInspector => self.inspector.open = !self.inspector.open,
                PaletteCommand::OpenVerification => self.focus_center_tab(CenterTab::Verification),
                PaletteCommand::OpenTraceability => self.focus_center_tab(CenterTab::Traceability),
                PaletteCommand::OpenHara => self.focus_center_tab(CenterTab::Hara),
                PaletteCommand::OpenTara => self.focus_center_tab(CenterTab::Tara),
                PaletteCommand::OpenVariability => self.focus_center_tab(CenterTab::Variability),
                PaletteCommand::OpenSimulation => self.focus_center_tab(CenterTab::Simulation),
                PaletteCommand::OpenTradeStudies => self.focus_center_tab(CenterTab::TradeStudies),
                PaletteCommand::OpenAi => {
                    self.inspector.open = true;
                    self.inspector.tab = InspectorTab::Ai;
                }
                PaletteCommand::OpenSettings => {
                    self.settings.settings_open = true;
                    if self.settings.settings_tab == SettingsTab::AiAssistant
                        && !self.llm.detection_started
                    {
                        self.trigger_llm_detection(ctx);
                    }
                }
                PaletteCommand::OpenAlm => {
                    self.modals.alm.open = true;
                }
                PaletteCommand::ImportSysmlV1 => {
                    self.modals.migrate.open = true;
                }
                PaletteCommand::OpenDocGen => {
                    self.modals
                        .docgen
                        .open_for_project(&self.project_name, self.settings.locale);
                }
                PaletteCommand::ToggleFocusMode => {
                    if let Some(tid) = self.active_view_tab {
                        if let Some(tab) = self.view_tabs.get_mut(&tid) {
                            tab.canvas.focus_mode = !tab.canvas.focus_mode;
                        }
                    }
                }
                PaletteCommand::TogglePortLabels => {
                    if let Some(tid) = self.active_view_tab {
                        if let Some(tab) = self.view_tabs.get_mut(&tid) {
                            tab.canvas.show_port_labels = !tab.canvas.show_port_labels;
                        }
                    }
                }
            },
        }
    }

    pub(crate) fn apply_alm_ui_action(&mut self, act: AlmUiAction) {
        match act {
            AlmUiAction::Status(msg) => {
                self.status_line = msg;
            }
            AlmUiAction::ApplyTextEdits { edits, summary } => {
                let mut by_file: BTreeMap<String, Vec<syssur_cmd::TextEdit>> = BTreeMap::new();
                for edit in edits {
                    by_file.entry(edit.file.clone()).or_default().push(edit);
                }
                let mut deltas = Vec::new();
                for (file, mut file_edits) in by_file {
                    let existed = self.collab.files.contains_key(&file);
                    let before = self
                        .collab
                        .files
                        .get(&file)
                        .map(|d| d.text())
                        .unwrap_or_default();
                    let mut after = before.clone();
                    file_edits.sort_by_key(|e| std::cmp::Reverse((e.start, e.end)));
                    for edit in file_edits {
                        let mut end = edit.end.min(after.len());
                        while end > 0 && !after.is_char_boundary(end) {
                            end -= 1;
                        }
                        let mut start = edit.start.min(end);
                        while start > 0 && !after.is_char_boundary(start) {
                            start -= 1;
                        }
                        after.replace_range(start..end, &edit.replacement);
                    }
                    if !existed || after != before {
                        deltas.push(if existed {
                            FileTextDelta::modified(file, before, after)
                        } else {
                            FileTextDelta::created(file, after)
                        });
                    }
                }
                if !deltas.is_empty() {
                    if let Some(entry) = HistoryEntry::from_deltas(summary.clone(), deltas.clone())
                    {
                        self.history.record(entry);
                    }
                    let updates: Vec<(&str, &str)> = deltas
                        .iter()
                        .map(|d| (d.file.as_str(), d.after.as_str()))
                        .collect();
                    self.apply_and_broadcast_texts(&updates);
                }
                self.status_line = summary;
            }
        }
    }

    pub(crate) fn apply_migrate_ui_action(&mut self, act: MigrateUiAction) {
        match act {
            MigrateUiAction::Status(msg) => {
                self.status_line = msg;
            }
            MigrateUiAction::ApplyNewWorkspace {
                files,
                project_name,
                summary,
            } => {
                self.open_imported_files_with_target(files, true, None);
                self.project_name = project_name;
                self.status_line = summary;
            }
            MigrateUiAction::ApplyExtendWorkspace { files, summary } => {
                let mut deltas = Vec::new();
                for (file, after) in files {
                    let existed = self.collab.files.contains_key(&file);
                    let before = self
                        .collab
                        .files
                        .get(&file)
                        .map(|d| d.text())
                        .unwrap_or_default();
                    if !existed {
                        deltas.push(FileTextDelta::created(file, after));
                    } else if after != before {
                        deltas.push(FileTextDelta::modified(file, before, after));
                    }
                }
                if !deltas.is_empty() {
                    if let Some(entry) = HistoryEntry::from_deltas(summary.clone(), deltas.clone())
                    {
                        self.history.record(entry);
                    }
                    let updates: Vec<(&str, &str)> = deltas
                        .iter()
                        .map(|d| (d.file.as_str(), d.after.as_str()))
                        .collect();
                    self.apply_and_broadcast_texts(&updates);
                }
                self.status_line = summary;
            }
        }
    }
}
