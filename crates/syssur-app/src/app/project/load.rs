use super::*;

impl SyssurApp {
    pub(crate) fn load_preset(&mut self, preset: ProjectPreset) {
        let (proj_name, files) = preset.files();
        self.project_name = proj_name.to_string();
        self.collab = ProjectCollab::default();
        for (name, src) in &files {
            let _ = self.collab.open_file(*name, src);
        }
        self.active_file = files
            .last()
            .map(|(n, _)| (*n).to_string())
            .unwrap_or_else(|| "model.sysml".to_string());
        if preset == ProjectPreset::RoverSystem {
            self.active_file = "vehicle.sysml".to_string();
        }
        self.history = CommandHistory::default();
        self.inspector.selected_target = SelectedTarget::None;
        self.panels.traceability = Default::default();
        self.panels.variability = Default::default();
        self.panels.simulation = Default::default();
        self.panels.trade_studies = Default::default();
        self.inspector.draft.invalidate();
        self.reparse.element_index = None;
        self.reparse.pending_at = None;
        self.reparse.pending_rename_hint = None;
        self.view_tabs.clear();
        self.next_tab_id = 1;
        self.active_view_tab = None;

        self.refresh_analysis();
        self.active_root = self
            .graph
            .part_defs
            .keys()
            .next()
            .or_else(|| self.graph.top_level_parts.keys().next())
            .cloned()
            .unwrap_or_else(|| ElementId::new("Model"));

        let mut initial_tabs = Vec::new();
        let mut views: Vec<_> = self
            .graph
            .views
            .values()
            .filter(|v| v.is_usage)
            .cloned()
            .collect();
        if views.is_empty() {
            views = self.graph.views.values().cloned().collect();
        }
        for v in views.iter().take(2) {
            let tid =
                self.allocate_view_tab(v.name.clone(), ViewScope::SysmlView(v.id.clone()), v.kind);
            let is_textual = v
                .rendering
                .as_deref()
                .map(|r| r.rsplit("::").next().unwrap_or(r))
                .is_some_and(|s| s.eq_ignore_ascii_case("asTextualNotation"));
            if is_textual {
                if let Some(tab) = self.view_tabs.get_mut(&tid) {
                    tab.render_as_textual = true;
                }
            }
            initial_tabs.push(CenterTab::View(tid));
        }
        if initial_tabs.is_empty() {
            let tid = self.allocate_view_tab(
                self.active_root.short_name().to_string(),
                ViewScope::AdHocRoot(self.active_root.clone()),
                ViewKind::General,
            );
            initial_tabs.push(CenterTab::View(tid));
        }
        initial_tabs.push(CenterTab::Traceability);
        initial_tabs.push(CenterTab::Verification);
        if preset == ProjectPreset::AutomotiveAebSafety
            || preset == ProjectPreset::ConnectedVehicleTara
            || syssur_analysis::safety::workspace_uses_iso26262(&self.graph)
        {
            initial_tabs.push(CenterTab::Hara);
        }
        if preset == ProjectPreset::ConnectedVehicleTara
            || syssur_analysis::cyber::workspace_uses_iso21434(&self.graph)
        {
            initial_tabs.push(CenterTab::Tara);
        }
        if preset == ProjectPreset::VehicleProductLine
            || syssur_analysis::variability::workspace_has_variability(&self.graph)
        {
            initial_tabs.push(CenterTab::Variability);
        }
        if preset == ProjectPreset::EvThermalCruiseSil {
            initial_tabs.push(CenterTab::Simulation);
            initial_tabs.push(CenterTab::TradeStudies);
        }
        self.center_dock = DockState::new(initial_tabs);
        self.active_view_tab = self.view_tabs.keys().next().copied();
        self.save_target = None;
        self.has_unsaved_changes = false;
        self.reparse_and_relayout();
        self.status_line = format!("Loaded project '{proj_name}'");
    }

    pub(crate) fn open_recent_workspace(&mut self, entry: &crate::app::RecentWorkspaceEntry) {
        match entry.kind {
            crate::app::RecentWorkspaceKind::Preset => {
                let preset = match entry.path.as_str() {
                    "doorbell-system" => ProjectPreset::DoorbellSystem,
                    "automotive-aeb-safety" => ProjectPreset::AutomotiveAebSafety,
                    "connected-vehicle-tara" => ProjectPreset::ConnectedVehicleTara,
                    "vehicle-product-line" => ProjectPreset::VehicleProductLine,
                    "autosar-vehicle-ecu" => ProjectPreset::AutosarVehicleEcu,
                    "ev-thermal-cruise-sil" => ProjectPreset::EvThermalCruiseSil,
                    "blank-project" => ProjectPreset::BlankProject,
                    _ => ProjectPreset::RoverSystem,
                };
                self.load_preset(preset);
                self.settings.record_recent_workspace(entry.clone());
            }
            crate::app::RecentWorkspaceKind::Folder
            | crate::app::RecentWorkspaceKind::SingleFile => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let p = std::path::Path::new(&entry.path);
                    match crate::io::load_workspace_from_path_native(p) {
                        Ok((files, save_target, _label)) => {
                            let count = files.len();
                            self.open_imported_files_with_target(files, true, Some(save_target));
                            self.status_line = format!(
                                "Opened recent workspace {} ({count} file(s))",
                                entry.label
                            );
                        }
                        Err(err) => {
                            self.status_line = err;
                        }
                    }
                }
                #[cfg(target_arch = "wasm32")]
                {
                    self.status_line =
                        "Desktop path recent workspaces are only available natively.".to_string();
                }
            }
        }
    }

    pub(super) fn allocate_view_tab(
        &mut self,
        title: String,
        scope: ViewScope,
        kind: ViewKind,
    ) -> usize {
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        let mut tab = ViewTabState::new(title, scope.clone(), kind);
        if let ViewScope::SysmlView(ref vid) = scope {
            if let Some(v) = self.graph.views.get(vid) {
                tab.hydrate_from_saved_layout(v.layout_data.as_deref());
            }
        }
        self.view_tabs.insert(id, tab);
        id
    }

    #[cfg(test)]
    pub(crate) fn open_imported_files(
        &mut self,
        imported: Vec<(String, String)>,
        replace_workspace: bool,
    ) {
        self.open_imported_files_with_target(imported, replace_workspace, None);
    }

    pub(crate) fn open_imported_files_with_target(
        &mut self,
        imported: Vec<(String, String)>,
        replace_workspace: bool,
        save_target: Option<SaveTarget>,
    ) {
        if imported.is_empty() {
            return;
        }
        if replace_workspace {
            let stem = std::path::Path::new(&imported[0].0)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("imported")
                .to_string();
            self.project_name = stem;
            self.collab = ProjectCollab::default();
            self.history = CommandHistory::default();
            self.inspector.selected_target = SelectedTarget::None;
            self.panels.traceability = Default::default();
            self.panels.variability = Default::default();
            self.panels.simulation = Default::default();
            self.panels.trade_studies = Default::default();
            self.inspector.draft.invalidate();
            self.reparse.element_index = None;
            self.reparse.pending_at = None;
            self.reparse.pending_rename_hint = None;
            self.view_tabs.clear();
            self.next_tab_id = 1;
            self.active_view_tab = None;
            if let Some(ref target) = save_target {
                match target {
                    SaveTarget::Folder(dir) => {
                        let label = dir
                            .file_name()
                            .and_then(|s| s.to_str())
                            .filter(|s| !s.is_empty())
                            .unwrap_or(&self.project_name)
                            .to_string();
                        self.settings
                            .record_recent_workspace(crate::app::RecentWorkspaceEntry {
                                label,
                                path: dir.display().to_string(),
                                kind: crate::app::RecentWorkspaceKind::Folder,
                            });
                    }
                    SaveTarget::SingleFile { path, .. } => {
                        let label = path
                            .file_name()
                            .and_then(|s| s.to_str())
                            .filter(|s| !s.is_empty())
                            .unwrap_or(&self.project_name)
                            .to_string();
                        self.settings
                            .record_recent_workspace(crate::app::RecentWorkspaceEntry {
                                label,
                                path: path.display().to_string(),
                                kind: crate::app::RecentWorkspaceKind::SingleFile,
                            });
                    }
                    SaveTarget::FileMap(_) => {}
                }
            }
            self.save_target = save_target;
            self.has_unsaved_changes = false;
        } else {
            if let (Some(SaveTarget::FileMap(existing)), Some(SaveTarget::FileMap(extra))) =
                (&mut self.save_target, save_target)
            {
                existing.extend(extra);
            }
            self.has_unsaved_changes = true;
        }

        let mut imported_names = BTreeSet::new();
        for (name, content) in imported {
            let _ = self.collab.open_file(&name, &content);
            imported_names.insert(name.clone());
            self.active_file = name;
        }

        self.refresh_analysis();

        fn count_instance_nodes(node: &InstanceNode) -> usize {
            1 + node
                .children
                .iter()
                .map(count_instance_nodes)
                .sum::<usize>()
        }

        let best_part = self
            .graph
            .top_level_parts
            .iter()
            .filter(|(_, p)| imported_names.contains(&p.span.file))
            .map(|(id, p)| (id.clone(), true, &p.span))
            .chain(
                self.graph
                    .part_defs
                    .iter()
                    .filter(|(_, d)| imported_names.contains(&d.span.file))
                    .map(|(id, d)| (id.clone(), false, &d.span)),
            )
            .filter_map(|(id, is_usage, span)| {
                let tree = InstanceNode::expand_from_graph(&self.graph, &id, 3)?;
                let count = count_instance_nodes(&tree);
                Some((count, is_usage, std::cmp::Reverse(span.clone()), id))
            })
            .max();

        let mut new_tab_ids = Vec::new();
        let mut new_center_tabs = Vec::new();

        if let Some((count, _, _, best_id)) = best_part {
            if count >= 2 {
                self.active_root = best_id.clone();
                let tid = self.allocate_view_tab(
                    best_id.short_name().to_string(),
                    ViewScope::AdHocRoot(best_id),
                    ViewKind::General,
                );
                new_tab_ids.push(tid);
                new_center_tabs.push(CenterTab::View(tid));
            }
        }

        if let Some(view) = self
            .graph
            .views
            .values()
            .filter(|v| v.is_usage && imported_names.contains(&v.span.file))
            .find(|v| {
                let (input, _) = build_layout_input_for_view(
                    &self.graph,
                    &ViewScope::SysmlView(v.id.clone()),
                    v.kind,
                    default_direction_for_view(v.kind),
                );
                !input.nodes.is_empty()
            })
        {
            let tid = self.allocate_view_tab(
                view.name.clone(),
                ViewScope::SysmlView(view.id.clone()),
                view.kind,
            );
            new_tab_ids.push(tid);
            new_center_tabs.push(CenterTab::View(tid));
        }

        if new_center_tabs.is_empty() {
            if let Some(st) = self
                .graph
                .states
                .values()
                .find(|s| imported_names.contains(&s.span.file) && !s.children.is_empty())
            {
                let tid = self.allocate_view_tab(
                    st.name.clone(),
                    ViewScope::AdHocRoot(st.id.clone()),
                    ViewKind::StateTransition,
                );
                new_tab_ids.push(tid);
                new_center_tabs.push(CenterTab::View(tid));
            } else if let Some(act) = self
                .graph
                .actions
                .values()
                .find(|a| imported_names.contains(&a.span.file) && !a.children.is_empty())
            {
                let tid = self.allocate_view_tab(
                    act.name.clone(),
                    ViewScope::AdHocRoot(act.id.clone()),
                    ViewKind::ActionFlow,
                );
                new_tab_ids.push(tid);
                new_center_tabs.push(CenterTab::View(tid));
            } else if let Some(seq) = self
                .graph
                .sequences
                .values()
                .find(|s| imported_names.contains(&s.span.file))
            {
                let tid = self.allocate_view_tab(
                    seq.name.clone(),
                    ViewScope::AdHocRoot(seq.id.clone()),
                    ViewKind::Sequence,
                );
                new_tab_ids.push(tid);
                new_center_tabs.push(CenterTab::View(tid));
            } else {
                let root_pkg = self
                    .graph
                    .packages
                    .values()
                    .filter(|p| imported_names.contains(&p.span.file))
                    .find(|p| {
                        !self.graph.packages.keys().any(|other| {
                            other != &p.id
                                && p.id.as_str().starts_with(&format!("{}::", other.as_str()))
                        })
                    })
                    .or_else(|| {
                        self.graph
                            .packages
                            .values()
                            .find(|p| imported_names.contains(&p.span.file))
                    });
                if let Some(pkg) = root_pkg {
                    self.active_root = pkg.id.clone();
                    let tid = self.allocate_view_tab(
                        pkg.name.clone(),
                        ViewScope::AdHocRoot(pkg.id.clone()),
                        ViewKind::General,
                    );
                    new_tab_ids.push(tid);
                    new_center_tabs.push(CenterTab::View(tid));
                }
            }
        }

        if let Some(&first_tid) = new_tab_ids.first() {
            self.active_view_tab = Some(first_tid);
        }

        if replace_workspace {
            let mut dock_tabs = new_center_tabs;
            dock_tabs.push(CenterTab::Traceability);
            dock_tabs.push(CenterTab::Verification);
            if syssur_analysis::safety::workspace_uses_iso26262(&self.graph) {
                dock_tabs.push(CenterTab::Hara);
            }
            if syssur_analysis::cyber::workspace_uses_iso21434(&self.graph) {
                dock_tabs.push(CenterTab::Tara);
            }
            if syssur_analysis::variability::workspace_has_variability(&self.graph) {
                dock_tabs.push(CenterTab::Variability);
            }
            self.center_dock = DockState::new(dock_tabs);
        } else {
            for ct in &new_center_tabs {
                self.center_dock.push_to_focused_leaf(*ct);
            }
            if let Some(&first_tid) = new_tab_ids.first() {
                self.focus_center_tab(CenterTab::View(first_tid));
            }
        }

        self.reparse_and_relayout();
        for tid in new_tab_ids {
            if let Some(tab) = self.view_tabs.get_mut(&tid) {
                tab.needs_fit = true;
            }
        }
    }
}
