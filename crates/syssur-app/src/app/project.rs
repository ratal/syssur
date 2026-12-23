use super::{SyssurApp, ViewTabState};
use crate::io::{ProjectPreset, SaveTarget};
use crate::ui::dock::CenterTab;
use crate::ui::inspector::SelectedTarget;
use crate::views::{
    build_layout_input_for_view, build_use_case_layout_input, default_direction_for_view,
    TabViewMode, ViewScope,
};
use egui_dock::DockState;
use std::collections::BTreeSet;
use syssur_cmd::{format_sysml_name, CommandHistory, HistoryEntry, SyssurCommand};
use syssur_collab::{ProjectCollab, SyncMessage};
use syssur_model::{ElementId, InstanceNode, ViewKind};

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
        self.view_tabs.clear();
        self.next_tab_id = 1;
        self.active_view_tab = None;

        let texts = self.collab.snapshot_texts();
        let lint_opts = self.current_lint_options();
        self.graph = syssur_analysis::parse_and_analyze_workspace(
            &texts,
            &self.external_libraries,
            &lint_opts,
        )
        .graph;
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

    fn allocate_view_tab(&mut self, title: String, scope: ViewScope, kind: ViewKind) -> usize {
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

        let texts = self.collab.snapshot_texts();
        let lint_opts = self.current_lint_options();
        self.graph = syssur_analysis::parse_and_analyze_workspace(
            &texts,
            &self.external_libraries,
            &lint_opts,
        )
        .graph;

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

    pub(crate) fn open_or_focus_view(&mut self, view_id: &ElementId) {
        if let Some((&tab_id, _)) = self
            .view_tabs
            .iter()
            .find(|(_, t)| matches!(&t.scope, ViewScope::SysmlView(id) if id == view_id))
        {
            self.active_view_tab = Some(tab_id);
            self.ensure_tab_layout(tab_id);
            self.focus_center_tab(CenterTab::View(tab_id));
            return;
        }
        let (title, kind, is_textual) = self
            .graph
            .views
            .get(view_id)
            .map(|v| {
                let textual = v
                    .rendering
                    .as_deref()
                    .map(|r| r.rsplit("::").next().unwrap_or(r))
                    .is_some_and(|s| s.eq_ignore_ascii_case("asTextualNotation"));
                (v.name.clone(), v.kind, textual)
            })
            .unwrap_or_else(|| (view_id.short_name().to_string(), ViewKind::General, false));
        let tab_id = self.allocate_view_tab(title, ViewScope::SysmlView(view_id.clone()), kind);
        if let Some(tab) = self.view_tabs.get_mut(&tab_id) {
            tab.render_as_textual = is_textual;
        }
        self.active_view_tab = Some(tab_id);
        self.center_dock
            .push_to_focused_leaf(CenterTab::View(tab_id));
        self.focus_center_tab(CenterTab::View(tab_id));
        self.reparse_and_relayout();
    }

    pub(crate) fn open_or_focus_root(&mut self, root_id: &ElementId, kind: ViewKind) {
        self.active_root = root_id.clone();
        if let Some((&tab_id, tab)) = self
            .view_tabs
            .iter_mut()
            .find(|(_, t)| matches!(&t.scope, ViewScope::AdHocRoot(id) if id == root_id))
        {
            tab.view_kind = kind;
            tab.view_mode = TabViewMode::from_view_kind(kind);
            tab.direction = default_direction_for_view(kind);
            tab.needs_fit = true;
            self.active_view_tab = Some(tab_id);
            self.focus_center_tab(CenterTab::View(tab_id));
            self.reparse_and_relayout();
            return;
        }
        let tab_id = self.allocate_view_tab(
            root_id.short_name().to_string(),
            ViewScope::AdHocRoot(root_id.clone()),
            kind,
        );
        self.active_view_tab = Some(tab_id);
        self.center_dock
            .push_to_focused_leaf(CenterTab::View(tab_id));
        self.focus_center_tab(CenterTab::View(tab_id));
        self.reparse_and_relayout();
    }

    pub(crate) fn focus_center_tab(&mut self, target: CenterTab) {
        if let Some(tab_path) = self.center_dock.find_tab(&target) {
            self.center_dock
                .set_focused_node_and_surface(tab_path.node_path());
            let _ = self.center_dock.set_active_tab(tab_path);
        } else {
            self.center_dock.push_to_focused_leaf(target);
            if let Some(tab_path) = self.center_dock.find_tab(&target) {
                self.center_dock
                    .set_focused_node_and_surface(tab_path.node_path());
                let _ = self.center_dock.set_active_tab(tab_path);
            }
        }
    }

    pub(crate) fn rebuild_tab_layout(&mut self, tab_id: usize) {
        if let Some(tab) = self.view_tabs.get(&tab_id) {
            let (input, meta) = if tab.view_mode == TabViewMode::UseCase {
                build_use_case_layout_input(&self.graph, &tab.scope, tab.direction)
            } else {
                build_layout_input_for_view(&self.graph, &tab.scope, tab.view_kind, tab.direction)
            };
            let is_broken = self.last_preview_mode != syssur_lang::LivePreviewMode::Exact;
            if let Some(tab_mut) = self.view_tabs.get_mut(&tab_id) {
                if input.nodes.is_empty() && !tab_mut.layout.nodes.is_empty() && is_broken {
                    tab_mut.layout_dirty = false;
                    tab_mut.preview_banner = Some(super::TabPreviewBanner::FrozenLastValid);
                    return;
                }
                tab_mut.base_input = input;
                tab_mut.node_meta = meta;
                tab_mut.recompute_layout_only();
                tab_mut.preview_banner = match self.last_preview_mode {
                    syssur_lang::LivePreviewMode::Exact => None,
                    syssur_lang::LivePreviewMode::ShadowRepaired { .. } => {
                        Some(super::TabPreviewBanner::DraftPreview)
                    }
                    syssur_lang::LivePreviewMode::RawWithSyntaxErrors { .. } => {
                        Some(super::TabPreviewBanner::PartialPreview)
                    }
                };
            }
        }
    }

    pub(crate) fn ensure_tab_layout(&mut self, tab_id: usize) {
        if self.view_tabs.get(&tab_id).is_some_and(|t| t.layout_dirty) {
            self.rebuild_tab_layout(tab_id);
        }
    }

    pub(crate) fn current_lint_options(&self) -> syssur_lang::lint::LintOptions {
        syssur_lang::lint::LintOptions {
            enabled: self.settings.editor.linter_enabled,
            config_json: None,
        }
    }

    pub(crate) fn apply_diagnostic_fix(&mut self, fix: syssur_model::DiagnosticFix) {
        let before_texts = self.collab.snapshot_texts();
        let updated = syssur_lang::lint::apply_diagnostic_fix(&before_texts, &fix);
        if updated.is_empty() {
            self.status_line = format!(
                "Quick Fix '{}' could not be applied (stale span)",
                fix.label
            );
            return;
        }
        let mut applied_files = Vec::new();
        for (file, after) in updated {
            let Some(before) = before_texts.get(&file).cloned() else {
                continue;
            };
            if before == after {
                continue;
            }
            self.history.record(HistoryEntry::single(
                format!("Quick Fix: {}", fix.label),
                file.clone(),
                before,
                after.clone(),
            ));
            self.apply_and_broadcast_text(&file, &after);
            applied_files.push(file);
        }
        if !applied_files.is_empty() {
            self.status_line = format!("Applied fix '{}'", fix.label);
        }
    }

    pub(crate) fn flush_pending_editor_reparse(&mut self) {
        if self.pending_editor_reparse_at.take().is_some() {
            self.reparse_and_relayout();
        }
    }

    pub(crate) fn apply_editor_text_debounced(
        &mut self,
        file: &str,
        new_text: &str,
        immediate: bool,
        now: f64,
        ctx: &egui::Context,
    ) {
        let mut any_changed = false;
        if self.collab.files.contains_key(file) {
            if let Ok(Some(delta)) = self.collab.set_file_text(file, new_text) {
                self.has_unsaved_changes = true;
                self.send_sync_msg(&SyncMessage::Delta {
                    file: file.to_string(),
                    bytes: delta,
                });
                any_changed = true;
            }
        } else if self.collab.open_file(file, new_text).is_ok() {
            self.has_unsaved_changes = true;
            if let Some(doc) = self.collab.files.get(file) {
                if let Ok(bytes) = doc.export_snapshot() {
                    self.send_sync_msg(&SyncMessage::Delta {
                        file: file.to_string(),
                        bytes,
                    });
                }
            }
            any_changed = true;
        }
        if any_changed {
            if immediate || cfg!(test) {
                self.reparse_and_relayout();
            } else {
                self.pending_editor_reparse_at = Some(now + 0.18);
                ctx.request_repaint_after(std::time::Duration::from_millis(180));
            }
        }
    }

    pub(crate) fn reparse_and_relayout(&mut self) {
        self.pending_editor_reparse_at = None;
        let explicit_hint = self.pending_rename_hint.take();
        let old_index = super::live_sync::build_element_index(&self.graph);
        let pending_anchors: Vec<super::live_sync::ElementIdentity> = self
            .view_tabs
            .values()
            .filter_map(|t| t.last_valid_anchor.clone())
            .collect();

        let texts = self.collab.snapshot_texts();
        let lint_opts = self.current_lint_options();
        let live = syssur_analysis::parse_and_analyze_workspace_live(
            &texts,
            &self.external_libraries,
            &lint_opts,
        );
        self.graph = live.parsed.graph;
        self.last_preview_mode = live.preview_mode;

        let new_index = super::live_sync::build_element_index(&self.graph);
        let rename_map = super::live_sync::compute_rename_map(
            &old_index,
            &new_index,
            &pending_anchors,
            explicit_hint.as_ref(),
        );

        if !rename_map.is_empty() {
            if let Some(new_root) = rename_map.get(&self.active_root) {
                self.active_root = new_root.clone();
            }
            super::live_sync::remap_selected_target(
                &mut self.inspector.selected_target,
                &rename_map,
            );
            for tab in self.view_tabs.values_mut() {
                if let Some((new_scope, old_id, new_id)) =
                    super::live_sync::remap_view_scope(&tab.scope, &rename_map)
                {
                    if tab.title == old_id.short_name() {
                        tab.title = new_id.short_name().to_string();
                    }
                    tab.scope = new_scope;
                }
                super::live_sync::remap_tab_overrides(tab, &rename_map);
            }
        }

        if self.last_preview_mode == syssur_lang::LivePreviewMode::Exact
            && self.graph.resolve_part_def(&self.active_root).is_none()
            && !self.graph.top_level_parts.contains_key(&self.active_root)
        {
            if let Some(first) = self
                .graph
                .part_defs
                .keys()
                .next()
                .or_else(|| self.graph.top_level_parts.keys().next())
            {
                self.active_root = first.clone();
            }
        }

        let tab_ids: Vec<usize> = self.view_tabs.keys().copied().collect();
        let mut fallback_notice: Option<String> = None;
        for tab_id in tab_ids {
            let mut hold_frozen = false;
            if let Some(tab_mut) = self.view_tabs.get_mut(&tab_id) {
                let exists = super::live_sync::scope_exists_in_graph(&self.graph, &tab_mut.scope);
                if exists {
                    if let Some(id) = super::live_sync::scope_element_id(&tab_mut.scope) {
                        tab_mut.last_valid_anchor = new_index.get(id).cloned();
                    } else {
                        tab_mut.last_valid_anchor = None;
                    }
                } else {
                    let anchor_file = tab_mut.last_valid_anchor.as_ref().map(|a| a.file.as_str());
                    let blank_rename = tab_mut.last_valid_anchor.as_ref().is_some_and(|anchor| {
                        texts.get(&anchor.file).is_some_and(|src| {
                            super::live_sync::source_has_blank_declaration_near(
                                src,
                                anchor.span_start,
                            )
                        })
                    });
                    let syntax_broken = blank_rename
                        || self.last_preview_mode != syssur_lang::LivePreviewMode::Exact
                        || super::live_sync::has_syntax_errors_for_file(&self.graph, anchor_file);
                    if syntax_broken {
                        // Hold tab & keep its last valid layout and anchor while editing.
                        hold_frozen = !tab_mut.layout.nodes.is_empty();
                        if hold_frozen {
                            tab_mut.preview_banner = Some(super::TabPreviewBanner::FrozenLastValid);
                            tab_mut.layout_dirty = false;
                        }
                    } else {
                        // Genuine deletion under valid syntax: fall back to nearest parent / Workspace.
                        let old_short = super::live_sync::scope_element_id(&tab_mut.scope)
                            .map(|id| id.short_name().to_string())
                            .unwrap_or_else(|| tab_mut.title.clone());
                        let (new_scope, new_title) =
                            super::live_sync::nearest_existing_parent_scope(
                                &self.graph,
                                &tab_mut.scope,
                            );
                        tab_mut.scope = new_scope;
                        tab_mut.title = new_title.clone();
                        tab_mut.last_valid_anchor =
                            super::live_sync::scope_element_id(&tab_mut.scope)
                                .and_then(|id| new_index.get(id).cloned());
                        tab_mut.needs_fit = true;
                        fallback_notice = Some(format!(
                            "Element '{old_short}' removed — switched view to '{new_title}'"
                        ));
                    }
                }

                if hold_frozen {
                    continue;
                }

                if let ViewScope::SysmlView(ref vid) = tab_mut.scope {
                    if let Some(v) = self.graph.views.get(vid) {
                        if v.layout_data != tab_mut.source_layout_raw
                            && !tab_mut.has_unsaved_layout_changes()
                        {
                            tab_mut.hydrate_from_saved_layout(v.layout_data.as_deref());
                        }
                    }
                }
                tab_mut.layout_dirty = true;
            }
            let needs_immediate = self.view_tabs.get(&tab_id).is_some_and(|tab| {
                Some(tab_id) == self.active_view_tab || tab.layout.nodes.is_empty()
            });
            if needs_immediate {
                self.rebuild_tab_layout(tab_id);
            }
        }
        if let Some(msg) = fallback_notice {
            self.status_line = msg;
        }
        self.inspector.draft.invalidate();
    }

    pub(crate) fn mount_external_libraries(&mut self, files: Vec<(String, String)>) {
        if files.is_empty() {
            return;
        }
        for (name, content) in files {
            self.explorer.cached_lib_symbols.remove(&name);
            self.external_libraries.insert(name, content);
        }
        self.reparse_and_relayout();
    }

    pub(crate) fn unmount_external_library(&mut self, name: &str) {
        self.external_libraries.remove(name);
        self.explorer.cached_lib_symbols.remove(name);
        self.reparse_and_relayout();
    }

    pub(crate) fn apply_and_broadcast_text(&mut self, file: &str, new_text: &str) {
        self.apply_and_broadcast_texts(&[(file, new_text)]);
    }

    pub(crate) fn apply_and_broadcast_texts(&mut self, updates: &[(&str, &str)]) {
        let ops: Vec<(&str, Option<&str>)> = updates.iter().map(|&(f, t)| (f, Some(t))).collect();
        self.apply_and_broadcast_file_ops(&ops);
    }

    pub(crate) fn apply_and_broadcast_file_ops(&mut self, ops: &[(&str, Option<&str>)]) {
        let mut any_changed = false;
        for &(file, maybe_text) in ops {
            match maybe_text {
                Some(new_text) => {
                    if self.collab.files.contains_key(file) {
                        if let Ok(Some(delta)) = self.collab.set_file_text(file, new_text) {
                            self.has_unsaved_changes = true;
                            self.send_sync_msg(&SyncMessage::Delta {
                                file: file.to_string(),
                                bytes: delta,
                            });
                            any_changed = true;
                        }
                    } else if self.collab.open_file(file, new_text).is_ok() {
                        self.has_unsaved_changes = true;
                        if let Some(doc) = self.collab.files.get(file) {
                            if let Ok(bytes) = doc.export_snapshot() {
                                self.send_sync_msg(&SyncMessage::Delta {
                                    file: file.to_string(),
                                    bytes,
                                });
                            }
                        }
                        any_changed = true;
                    }
                }
                None => {
                    if self.collab.files.remove(file).is_some() {
                        self.has_unsaved_changes = true;
                        if self.active_file == file {
                            if let Some(next_file) = self.collab.files.keys().next().cloned() {
                                self.active_file = next_file;
                            }
                        }
                        any_changed = true;
                    }
                }
            }
        }
        if any_changed {
            self.reparse_and_relayout();
        }
    }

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
