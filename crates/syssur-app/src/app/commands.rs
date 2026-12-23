use super::{ExplorerClipboard, ExplorerClipboardMode, SplitPackageDialog, SyssurApp, WireMode};
use crate::canvas::PortEndpoint;
use crate::catalog::SysmlCatalogItem;
use crate::ui::inspector::SelectedTarget;
use crate::views::ViewScope;
#[cfg(not(target_arch = "wasm32"))]
use std::collections::BTreeMap;
use syssur_cmd::{
    apply_text_edit, format_sysml_name, plan_extract_package_to_file, plan_text_edit,
    plan_transfer_span_to_package, suggest_package_filename, HistoryEntry, SplitPackageOptions,
    SyssurCommand, TransferMode,
};
use syssur_model::{DiagnosticSeverity, ElementId, InstancePath, SysmlElementKind, ViewKind};

impl SyssurApp {
    pub(crate) fn execute_command(&mut self, cmd: SyssurCommand) {
        self.flush_pending_editor_reparse();
        let file = cmd.target_file().to_string();
        if self.is_file_read_only(&file) {
            self.status_line =
                format!("Read-only: '{file}' is protected by server policy (Viewer / Black-Box)");
            return;
        }
        let Some(doc) = self.collab.files.get(&file) else {
            self.status_line = format!("Command error: file '{file}' not open");
            return;
        };
        let before = doc.text();
        match plan_text_edit(&cmd, &before) {
            Ok(edit) => {
                let after = apply_text_edit(&before, &edit);
                self.history.record(HistoryEntry::single(
                    cmd.summary(),
                    file.clone(),
                    before,
                    after.clone(),
                ));
                self.status_line = format!("Executed: {}", cmd.summary());
                if let SyssurCommand::RenameElement {
                    file: ref rfile,
                    ref old_name,
                    ref new_name,
                } = cmd
                {
                    self.reparse.pending_rename_hint = Some(super::live_sync::ExplicitRenameHint {
                        file: rfile.clone(),
                        old_name: old_name.clone(),
                        new_name: new_name.clone(),
                    });
                }
                self.apply_and_broadcast_text(&file, &after);
            }
            Err(err) => {
                self.status_line = format!("Command failed: {err}");
            }
        }
    }

    fn resolve_container_owner(&self, id: &ElementId) -> Option<(String, String)> {
        if let Some(pd) = self.graph.resolve_part_def(id) {
            return Some((pd.name.clone(), pd.span.file.clone()));
        }
        if let Some(pu) = self.graph.top_level_parts.get(id) {
            return Some((pu.name.clone(), pu.span.file.clone()));
        }
        if let Some(pkg) = self.graph.packages.get(id) {
            return Some((pkg.name.clone(), pkg.span.file.clone()));
        }
        None
    }

    pub(crate) fn connect_ports(
        &mut self,
        source: PortEndpoint,
        target: PortEndpoint,
        rel_keyword: Option<String>,
    ) {
        let common_parent = source.node_path.parent().and_then(|p| {
            target
                .node_path
                .parent()
                .filter(|tp| *tp == p)
                .and_then(|_| p.leaf().cloned())
        });

        let fallback_file = source
            .node_path
            .leaf()
            .map(|id| self.file_for_element(id))
            .unwrap_or_else(|| self.active_file.clone());

        let (owner_def, file) = common_parent
            .as_ref()
            .and_then(|id| self.resolve_container_owner(id))
            .or_else(|| {
                (!self.graph.views.contains_key(&self.active_root))
                    .then(|| self.resolve_container_owner(&self.active_root))
                    .flatten()
            })
            .or_else(|| {
                source
                    .node_path
                    .0
                    .first()
                    .and_then(|id| id.as_str().split("::").next())
                    .and_then(|pkg| {
                        self.graph
                            .packages
                            .values()
                            .find(|p| p.name == pkg)
                            .map(|p| (p.name.clone(), p.span.file.clone()))
                    })
            })
            .unwrap_or_else(|| self.target_package_for_active_view(&fallback_file));

        let src_ref = format!("{}.{}", source.node_label, source.port_name);
        let dst_ref = format!("{}.{}", target.node_label, target.port_name);

        let first_iface_def = || {
            self.graph
                .generic_elements
                .values()
                .find(|g| g.kind == SysmlElementKind::Interface && g.is_def)
                .map(|g| g.name.clone())
        };

        let cmd = match rel_keyword.as_deref() {
            Some("connection") => SyssurCommand::CreateConnection {
                file,
                owner_def,
                source: src_ref,
                target: dst_ref,
            },
            Some("interface") => {
                let idx = self.history.entries().len() + 1;
                if let Some(iface_def) = first_iface_def() {
                    SyssurCommand::CreateInterface {
                        file,
                        owner_def,
                        name: format!("link{idx}"),
                        interface_def: iface_def,
                        source: src_ref,
                        target: dst_ref,
                    }
                } else {
                    SyssurCommand::CreateRelationship {
                        file,
                        owner_scope: owner_def,
                        kind: "interface".to_string(),
                        source: src_ref,
                        target: dst_ref,
                        label: Some(format!("link{idx}")),
                        guard: None,
                    }
                }
            }
            Some(kw) => SyssurCommand::CreateRelationship {
                file,
                owner_scope: owner_def,
                kind: kw.to_string(),
                source: src_ref,
                target: dst_ref,
                label: None,
                guard: None,
            },
            None => match self.wire_mode {
                WireMode::Connect => SyssurCommand::CreateConnection {
                    file,
                    owner_def,
                    source: src_ref,
                    target: dst_ref,
                },
                WireMode::Interface => {
                    let idx = self.history.entries().len() + 1;
                    if let Some(iface_def) = first_iface_def() {
                        SyssurCommand::CreateInterface {
                            file,
                            owner_def,
                            name: format!("link{idx}"),
                            interface_def: iface_def,
                            source: src_ref,
                            target: dst_ref,
                        }
                    } else {
                        SyssurCommand::CreateRelationship {
                            file,
                            owner_scope: owner_def,
                            kind: "interface".to_string(),
                            source: src_ref,
                            target: dst_ref,
                            label: Some(format!("link{idx}")),
                            guard: None,
                        }
                    }
                }
            },
        };
        self.execute_command(cmd);
    }

    pub(crate) fn undo(&mut self) {
        if let Some(entry) = self.history.undo() {
            self.status_line = format!("Undo: {}", entry.summary);
            let deltas = entry.all_deltas();
            let ops: Vec<(&str, Option<&str>)> = deltas
                .iter()
                .map(|d| {
                    (
                        d.file.as_str(),
                        d.existed_before.then_some(d.before.as_str()),
                    )
                })
                .collect();
            self.apply_and_broadcast_file_ops(&ops);
        }
    }

    pub(crate) fn redo(&mut self) {
        if let Some(entry) = self.history.redo() {
            self.status_line = format!("Redo: {}", entry.summary);
            let deltas = entry.all_deltas();
            let ops: Vec<(&str, Option<&str>)> = deltas
                .iter()
                .map(|d| (d.file.as_str(), d.exists_after.then_some(d.after.as_str())))
                .collect();
            self.apply_and_broadcast_file_ops(&ops);
        }
    }

    fn parent_package_of(&self, pkg_id: &ElementId) -> Option<ElementId> {
        let prefix_target = pkg_id.as_str();
        self.graph
            .packages
            .keys()
            .filter(|pid| {
                pid.as_str() != prefix_target
                    && prefix_target.starts_with(&format!("{}::", pid.as_str()))
            })
            .max_by_key(|pid| pid.as_str().len())
            .cloned()
    }

    pub(crate) fn open_split_package_dialog(&mut self, package_id: ElementId) {
        let Some(pkg) = self.graph.packages.get(&package_id).cloned() else {
            self.status_line = "Cannot split: selected item is not a package".to_string();
            return;
        };
        if pkg.is_library && pkg.is_standard {
            self.status_line = "Cannot extract a standard library package".to_string();
            return;
        }
        if pkg.span.start >= pkg.span.end || !self.collab.files.contains_key(&pkg.span.file) {
            self.status_line = format!("Source file '{}' is not editable", pkg.span.file);
            return;
        }
        let is_subpackage = self.parent_package_of(&package_id).is_some();
        let suggested = suggest_package_filename(&pkg.name, &pkg.span.file);
        let mut candidate = suggested.clone();
        if self.collab.files.contains_key(&candidate) {
            let (stem, ext) = suggested
                .rsplit_once('.')
                .unwrap_or((suggested.as_str(), "sysml"));
            for idx in 2..=99 {
                let next = format!("{stem}_{idx}.{ext}");
                if !self.collab.files.contains_key(&next) {
                    candidate = next;
                    break;
                }
            }
        }
        self.modals.split_package_dialog = Some(SplitPackageDialog {
            package_id,
            package_name: pkg.name,
            source_file: pkg.span.file,
            is_subpackage,
            new_filename: candidate,
            add_import_in_parent: is_subpackage,
            preserve_parent_imports: true,
            switch_to_new_file: true,
            save_to_disk_now: false,
            custom_disk_path: None,
            error: None,
        });
    }

    pub(crate) fn extract_package_to_new_file(
        &mut self,
        package_id: &ElementId,
        new_filename: &str,
        options: SplitPackageOptions,
        switch_to_new_file: bool,
        save_to_disk_now: bool,
        custom_disk_path: Option<std::path::PathBuf>,
    ) -> Result<(), String> {
        let pkg = self
            .graph
            .packages
            .get(package_id)
            .cloned()
            .ok_or_else(|| format!("Package '{}' not found", package_id.short_name()))?;
        if pkg.is_library && pkg.is_standard {
            return Err("Cannot extract a standard library package".to_string());
        }
        let source_text = self
            .collab
            .files
            .get(&pkg.span.file)
            .map(|d| d.text())
            .ok_or_else(|| format!("Source file '{}' is not open", pkg.span.file))?;

        let clean_new = new_filename.trim().to_string();
        if clean_new.is_empty() {
            return Err("Target filename cannot be empty".to_string());
        }
        if !(clean_new.ends_with(".sysml") || clean_new.ends_with(".kerml")) {
            return Err("Filename must end with .sysml or .kerml".to_string());
        }
        if self.collab.files.contains_key(&clean_new) {
            return Err(format!("Workspace already contains '{clean_new}'"));
        }
        if clean_new.split(['/', '\\']).any(|seg| seg == "..") {
            return Err("Filename cannot contain '..'".to_string());
        }

        let parent_pkg_span = self
            .parent_package_of(package_id)
            .and_then(|pid| self.graph.packages.get(&pid))
            .map(|p| (p.span.start, p.span.end));

        let deltas = plan_extract_package_to_file(
            &pkg.span.file,
            &source_text,
            &pkg.name,
            (pkg.span.start, pkg.span.end),
            parent_pkg_span,
            &clean_new,
            options,
        )
        .map_err(|e| e.to_string())?;

        let summary = format!("split package {} -> {clean_new}", pkg.name);
        let entry = HistoryEntry::from_deltas(summary.clone(), deltas.clone())
            .ok_or_else(|| "No file changes generated".to_string())?;
        self.history.record(entry);

        let ops: Vec<(&str, Option<&str>)> = deltas
            .iter()
            .map(|d| (d.file.as_str(), d.exists_after.then_some(d.after.as_str())))
            .collect();
        self.apply_and_broadcast_file_ops(&ops);

        if switch_to_new_file {
            self.active_file = clean_new.clone();
        }
        let promoted_id = ElementId::new(&pkg.name);
        if self.graph.packages.contains_key(&promoted_id) {
            self.inspector.selected_target = SelectedTarget::Element(promoted_id);
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(dest) = custom_disk_path {
                match &mut self.save_target {
                    Some(crate::io::SaveTarget::FileMap(map)) => {
                        map.insert(clean_new.clone(), dest);
                    }
                    Some(crate::io::SaveTarget::SingleFile {
                        workspace_file,
                        path,
                    }) => {
                        let mut map = BTreeMap::new();
                        map.insert(workspace_file.clone(), path.clone());
                        map.insert(clean_new.clone(), dest);
                        self.save_target = Some(crate::io::SaveTarget::FileMap(map));
                    }
                    Some(crate::io::SaveTarget::Folder(dir)) => {
                        if !dest.starts_with(dir.as_path()) {
                            let mut map = BTreeMap::new();
                            for f in self.collab.files.keys() {
                                map.insert(f.clone(), dir.join(f));
                            }
                            map.insert(clean_new.clone(), dest);
                            self.save_target = Some(crate::io::SaveTarget::FileMap(map));
                        }
                    }
                    None => {
                        let mut map = BTreeMap::new();
                        map.insert(clean_new.clone(), dest);
                        self.save_target = Some(crate::io::SaveTarget::FileMap(map));
                    }
                }
            }
            if save_to_disk_now {
                if self.save_target.is_some() {
                    self.save_model();
                } else {
                    self.save_model_as();
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        let _ = (save_to_disk_now, custom_disk_path);

        let err_count = self
            .graph
            .diagnostics
            .iter()
            .filter(|d| {
                d.severity == DiagnosticSeverity::Error
                    && (d.span.file == clean_new || d.span.file == pkg.span.file)
            })
            .count();
        if err_count > 0 {
            self.status_line = format!(
                "Moved '{}' to '{clean_new}' ({err_count} diagnostic error(s) — check Diagnostics)",
                pkg.name
            );
        } else {
            self.status_line = format!("Moved package '{}' to '{clean_new}'", pkg.name);
        }
        Ok(())
    }

    pub(crate) fn can_transfer_element_to_package(
        &self,
        source_id: &ElementId,
        target_pkg_id: &ElementId,
        mode: TransferMode,
    ) -> Result<(), String> {
        let target_pkg =
            self.graph.packages.get(target_pkg_id).ok_or_else(|| {
                format!("Target '{}' is not a package", target_pkg_id.short_name())
            })?;
        if target_pkg.is_library && target_pkg.is_standard {
            return Err("Cannot modify standard library package".to_string());
        }
        if target_pkg.span.start >= target_pkg.span.end
            || !self.collab.files.contains_key(&target_pkg.span.file)
        {
            return Err(format!(
                "Target package file '{}' is not editable",
                target_pkg.span.file
            ));
        }

        if let Some(src_pkg) = self.graph.packages.get(source_id) {
            if src_pkg.is_library && src_pkg.is_standard {
                return Err("Cannot transfer standard library package".to_string());
            }
        }
        let src_span = self.span_for_element(source_id).ok_or_else(|| {
            format!(
                "Element '{}' has no editable source span",
                source_id.short_name()
            )
        })?;
        if src_span.start >= src_span.end || !self.collab.files.contains_key(&src_span.file) {
            return Err(format!("Source file '{}' is not editable", src_span.file));
        }

        if source_id == target_pkg_id
            || target_pkg_id
                .as_str()
                .starts_with(&format!("{}::", source_id.as_str()))
        {
            return Err("Cannot transfer a package into itself or a descendant".to_string());
        }

        if mode == TransferMode::Move
            && source_id
                .as_str()
                .rsplit_once("::")
                .map(|(parent, _)| parent)
                == Some(target_pkg_id.as_str())
        {
            return Err("Element is already directly inside that package".to_string());
        }

        Ok(())
    }

    pub(crate) fn transfer_element_to_package(
        &mut self,
        source_id: &ElementId,
        target_pkg_id: &ElementId,
        mode: TransferMode,
    ) -> bool {
        if let Err(reason) = self.can_transfer_element_to_package(source_id, target_pkg_id, mode) {
            self.status_line = format!("Transfer blocked: {reason}");
            return false;
        }
        let Some(src_span) = self.span_for_element(source_id) else {
            return false;
        };
        let Some(target_pkg) = self.graph.packages.get(target_pkg_id).cloned() else {
            return false;
        };
        let Some(source_text) = self.collab.files.get(&src_span.file).map(|d| d.text()) else {
            return false;
        };
        let Some(target_text) = self
            .collab
            .files
            .get(&target_pkg.span.file)
            .map(|d| d.text())
        else {
            return false;
        };

        let deltas = match plan_transfer_span_to_package(
            mode,
            &src_span.file,
            &source_text,
            (src_span.start, src_span.end),
            &target_pkg.span.file,
            &target_text,
            (target_pkg.span.start, target_pkg.span.end),
        ) {
            Ok(d) => d,
            Err(err) => {
                self.status_line = format!("Transfer failed: {err}");
                return false;
            }
        };

        let verb = match mode {
            TransferMode::Move => "move",
            TransferMode::Copy => "copy",
        };
        let summary = format!("{verb} {} -> {}", source_id.short_name(), target_pkg.name);
        let Some(entry) = HistoryEntry::from_deltas(summary.clone(), deltas.clone()) else {
            return false;
        };
        self.history.record(entry);

        let updates: Vec<(&str, &str)> = deltas
            .iter()
            .map(|d| (d.file.as_str(), d.after.as_str()))
            .collect();
        self.apply_and_broadcast_texts(&updates);

        if mode == TransferMode::Move
            && self.explorer.clipboard.as_ref().is_some_and(|cb| {
                cb.mode == ExplorerClipboardMode::Cut && &cb.element_id == source_id
            })
        {
            self.explorer.clipboard = None;
        }

        let new_id = target_pkg_id.child(source_id.short_name());
        if self.span_for_element(&new_id).is_some() {
            self.inspector.selected_target = SelectedTarget::Element(new_id);
        } else {
            self.inspector.selected_target = SelectedTarget::Element(target_pkg_id.clone());
        }
        self.status_line = format!("Executed: {summary}");
        true
    }

    pub(crate) fn cut_explorer_element(&mut self, id: ElementId) {
        self.explorer.clipboard = Some(ExplorerClipboard {
            element_id: id.clone(),
            mode: ExplorerClipboardMode::Cut,
        });
        self.status_line = format!(
            "Cut '{}' (right-click target package to paste)",
            id.short_name()
        );
    }

    pub(crate) fn copy_explorer_element(&mut self, id: ElementId) {
        self.explorer.clipboard = Some(ExplorerClipboard {
            element_id: id.clone(),
            mode: ExplorerClipboardMode::Copy,
        });
        self.status_line = format!(
            "Copied '{}' (right-click target package to paste)",
            id.short_name()
        );
    }

    pub(crate) fn paste_explorer_into_package(&mut self, target_pkg_id: ElementId) -> bool {
        let Some(cb) = self.explorer.clipboard.clone() else {
            self.status_line = "Explorer clipboard is empty".to_string();
            return false;
        };
        let mode = match cb.mode {
            ExplorerClipboardMode::Cut => TransferMode::Move,
            ExplorerClipboardMode::Copy => TransferMode::Copy,
        };
        self.transfer_element_to_package(&cb.element_id, &target_pkg_id, mode)
    }

    pub(crate) fn cut_selected_explorer_element(&mut self) {
        if let SelectedTarget::Element(id) = &self.inspector.selected_target {
            if self.span_for_element(id).is_some() {
                self.cut_explorer_element(id.clone());
            }
        }
    }

    pub(crate) fn copy_selected_explorer_element(&mut self) {
        if let SelectedTarget::Element(id) = &self.inspector.selected_target {
            if self.span_for_element(id).is_some() {
                self.copy_explorer_element(id.clone());
            }
        }
    }

    pub(crate) fn paste_into_selected_explorer_package(&mut self) -> bool {
        let target = match &self.inspector.selected_target {
            SelectedTarget::Element(id) => self.enclosing_package_for(id),
            _ => None,
        };
        match target {
            Some(pkg_id) => self.paste_explorer_into_package(pkg_id),
            None => false,
        }
    }

    pub(crate) fn default_package_for_file(&self, file: &str) -> String {
        self.graph
            .packages
            .values()
            .find(|p| p.span.file == file)
            .or_else(|| self.graph.packages.values().next())
            .map(|p| p.name.clone())
            .unwrap_or_else(|| "Model".to_string())
    }

    fn target_package_for_active_view(&self, fallback_file: &str) -> (String, String) {
        if let Some(tab) = self
            .active_view_tab
            .and_then(|tid| self.view_tabs.get(&tid))
        {
            match &tab.scope {
                ViewScope::AdHocRoot(root_id) => {
                    if let Some(pkg) = self.graph.packages.get(root_id) {
                        return (pkg.name.clone(), pkg.span.file.clone());
                    }
                }
                ViewScope::Workspace => {}
                ViewScope::SysmlView(vid) => {
                    if let Some(view) = self.graph.views.get(vid) {
                        for pat in &view.expose_patterns {
                            let seg = pat
                                .split("::")
                                .next()
                                .unwrap_or("")
                                .trim()
                                .trim_matches('\'');
                            if let Some(pkg) = self.graph.packages.values().find(|p| p.name == seg)
                            {
                                return (pkg.name.clone(), pkg.span.file.clone());
                            }
                        }
                    }
                }
            }
        }
        (
            self.default_package_for_file(fallback_file),
            fallback_file.to_string(),
        )
    }

    fn default_action_for_file(&self, file: &str) -> Option<(String, String)> {
        self.graph
            .actions
            .values()
            .find(|a| a.span.file == file)
            .or_else(|| self.graph.actions.values().next())
            .map(|a| (a.name.clone(), a.span.file.clone()))
    }

    fn default_state_for_file(&self, file: &str) -> Option<(String, String)> {
        self.graph
            .states
            .values()
            .find(|s| s.span.file == file)
            .or_else(|| self.graph.states.values().next())
            .map(|s| (s.name.clone(), s.span.file.clone()))
    }

    pub(crate) fn place_catalog_item(
        &mut self,
        item: &'static SysmlCatalogItem,
        container_name: Option<String>,
        file: String,
    ) {
        let idx = self.history.entries().len() + 1;
        let name = match item.keyword {
            "start" | "done" | "terminate" | "import" | "filter" => item.default_name.to_string(),
            _ => format!("{}{idx}", item.default_name),
        };
        let (pkg, file) = match container_name.clone() {
            Some(cn) => (cn, file),
            None => self.target_package_for_active_view(&file),
        };

        if let Some(view_kind) = item.keyword.strip_prefix("view:") {
            self.execute_command(SyssurCommand::CreateView {
                file,
                package: pkg.clone(),
                name,
                view_kind: view_kind.to_string(),
                expose: vec![format!("{}::**", format_sysml_name(&pkg))],
            });
            return;
        }

        match item.keyword {
            "package" | "library package" => {
                self.execute_command(SyssurCommand::CreateSysmlElement {
                    file,
                    container: pkg,
                    keyword: item.keyword.to_string(),
                    name,
                    is_def: false,
                    specializes: None,
                    type_ref: None,
                    doc: None,
                });
            }
            "requirement" => {
                let pkg_id = ElementId::new(&pkg);
                let next_id = syssur_analysis::req_engineering::next_requirement_id(
                    &self.graph,
                    Some(&pkg_id),
                    None,
                );
                self.execute_command(SyssurCommand::CreateRequirement {
                    file,
                    package: pkg,
                    short_id: Some(next_id),
                    name,
                    doc: item.doc_hint.to_string(),
                    is_usage: !item.is_def,
                });
            }
            "start" | "done" | "fork" | "join" | "decide" | "merge" => {
                let owner =
                    container_name.or_else(|| self.default_action_for_file(&file).map(|(n, _)| n));
                if let Some(act_owner) = owner {
                    self.execute_command(SyssurCommand::CreateControlNode {
                        file,
                        owner_action: act_owner,
                        kind: item.keyword.to_string(),
                        name,
                    });
                } else {
                    self.status_line = "Create an enclosing Action first".to_string();
                }
            }
            "port" if !item.is_def => {
                let owner =
                    container_name.unwrap_or_else(|| self.active_root.short_name().to_string());
                self.execute_command(SyssurCommand::CreatePort {
                    file,
                    owner_def: owner,
                    name,
                    port_def: "PowerPort".to_string(),
                    conjugated: false,
                });
            }
            "~port" => {
                let owner =
                    container_name.unwrap_or_else(|| self.active_root.short_name().to_string());
                self.execute_command(SyssurCommand::CreatePort {
                    file,
                    owner_def: owner,
                    name,
                    port_def: "PowerPort".to_string(),
                    conjugated: true,
                });
            }
            "part" if item.is_def => {
                self.execute_command(SyssurCommand::CreatePartDef {
                    file: file.clone(),
                    package: pkg,
                    name: name.clone(),
                    specializes: None,
                });
                let new_id = self
                    .graph
                    .part_defs
                    .values()
                    .find(|pd| pd.name == name && pd.span.file == file)
                    .or_else(|| self.graph.part_defs.values().find(|pd| pd.name == name))
                    .map(|pd| pd.id.clone());
                if let Some(new_id) = new_id {
                    self.inspector.selected_target = SelectedTarget::Element(new_id.clone());
                    let visible_in_active = self
                        .active_view_tab
                        .and_then(|tid| self.view_tabs.get(&tid))
                        .is_some_and(|tab| {
                            tab.layout
                                .nodes
                                .values()
                                .any(|n| n.label == name || n.path.leaf() == Some(&new_id))
                        });
                    if !visible_in_active {
                        self.open_or_focus_root(&new_id, ViewKind::General);
                    }
                }
            }
            "part" => {
                self.execute_command(SyssurCommand::CreatePartUsage {
                    file,
                    owner_def: pkg,
                    name,
                    type_def: String::new(),
                });
            }
            "action" => {
                let target_container = container_name
                    .or_else(|| self.default_action_for_file(&file).map(|(n, _)| n))
                    .unwrap_or(pkg);
                self.execute_command(SyssurCommand::CreateAction {
                    file,
                    container: target_container,
                    name,
                    is_def: item.is_def,
                });
            }
            "state" if !item.is_def => {
                let target_container = container_name
                    .or_else(|| self.default_state_for_file(&file).map(|(n, _)| n))
                    .unwrap_or(pkg);
                self.execute_command(SyssurCommand::CreateSysmlElement {
                    file,
                    container: target_container,
                    keyword: "state".to_string(),
                    name,
                    is_def: false,
                    specializes: None,
                    type_ref: None,
                    doc: None,
                });
            }
            other => {
                self.execute_command(SyssurCommand::CreateSysmlElement {
                    file,
                    container: pkg,
                    keyword: other.to_string(),
                    name,
                    is_def: item.is_def,
                    specializes: None,
                    type_ref: None,
                    doc: if matches!(other, "comment" | "constraint" | "concern") {
                        Some(item.doc_hint.to_string())
                    } else {
                        None
                    },
                });
            }
        }
    }

    pub(crate) fn execute_relationship(
        &mut self,
        rel_keyword: &str,
        source_path: &InstancePath,
        source_label: &str,
        target_label: &str,
        guard: Option<String>,
    ) {
        let parent_short = source_path
            .parent()
            .and_then(|p| p.leaf().map(|l| l.short_name().to_string()));
        let (owner_scope, file) = match rel_keyword {
            "transition" => {
                let owner = parent_short
                    .or_else(|| {
                        self.default_state_for_file(&self.active_file)
                            .map(|(n, _)| n)
                    })
                    .unwrap_or_else(|| self.default_package_for_file(&self.active_file));
                let f = self
                    .graph
                    .resolve_state(&ElementId::new(&owner))
                    .map(|s| s.span.file.clone())
                    .unwrap_or_else(|| self.active_file.clone());
                (owner, f)
            }
            "succession" | "guarded_succession" => {
                let owner = parent_short
                    .or_else(|| {
                        self.default_action_for_file(&self.active_file)
                            .map(|(n, _)| n)
                    })
                    .unwrap_or_else(|| self.default_package_for_file(&self.active_file));
                let f = self
                    .graph
                    .resolve_action(&ElementId::new(&owner))
                    .map(|a| a.span.file.clone())
                    .unwrap_or_else(|| self.active_file.clone());
                (owner, f)
            }
            "dependency" | "satisfy" => {
                let f = source_path
                    .leaf()
                    .map(|id| self.file_for_element(id))
                    .unwrap_or_else(|| self.active_file.clone());
                let pkg = source_path
                    .0
                    .first()
                    .and_then(|id| id.as_str().split("::").next())
                    .map(str::to_string)
                    .unwrap_or_else(|| self.default_package_for_file(&f));
                (pkg, f)
            }
            "verify" => {
                let owner = source_label.to_string();
                let f = source_path
                    .leaf()
                    .map(|id| self.file_for_element(id))
                    .unwrap_or_else(|| self.active_file.clone());
                (owner, f)
            }
            _ => {
                let f = source_path
                    .leaf()
                    .map(|id| self.file_for_element(id))
                    .unwrap_or_else(|| self.active_file.clone());
                let owner = parent_short.unwrap_or_else(|| self.default_package_for_file(&f));
                (owner, f)
            }
        };

        let effective_guard = if rel_keyword == "guarded_succession" && guard.is_none() {
            Some("true".to_string())
        } else {
            guard
        };

        self.execute_command(SyssurCommand::CreateRelationship {
            file,
            owner_scope,
            kind: rel_keyword.to_string(),
            source: source_label.to_string(),
            target: target_label.to_string(),
            label: None,
            guard: effective_guard,
        });
    }
}
