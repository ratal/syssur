use super::{ExplorerClipboard, ExplorerClipboardMode, SyssurApp, WireMode};
use crate::canvas::PortEndpoint;
use crate::catalog::SysmlCatalogItem;
use crate::ui::inspector::SelectedTarget;
use crate::views::ViewScope;
use syssur_cmd::{
    apply_text_edit, format_sysml_name, plan_text_edit, plan_transfer_span_to_package,
    HistoryEntry, SyssurCommand, TransferMode,
};
use syssur_model::{ElementId, InstancePath, SysmlElementKind, ViewKind};

impl SyssurApp {
    pub(crate) fn execute_command(&mut self, cmd: SyssurCommand) {
        let file = cmd.target_file().to_string();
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
        let common_parent = source
            .node_path
            .parent()
            .and_then(|p| {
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
            let files: Vec<(&str, &str)> = entry
                .all_files()
                .into_iter()
                .map(|(file, before, _)| (file, before))
                .collect();
            self.apply_and_broadcast_texts(&files);
        }
    }

    pub(crate) fn redo(&mut self) {
        if let Some(entry) = self.history.redo() {
            self.status_line = format!("Redo: {}", entry.summary);
            let files: Vec<(&str, &str)> = entry
                .all_files()
                .into_iter()
                .map(|(file, _, after)| (file, after))
                .collect();
            self.apply_and_broadcast_texts(&files);
        }
    }

    pub(crate) fn can_transfer_element_to_package(
        &self,
        source_id: &ElementId,
        target_pkg_id: &ElementId,
        mode: TransferMode,
    ) -> Result<(), String> {
        let target_pkg = self
            .graph
            .packages
            .get(target_pkg_id)
            .ok_or_else(|| format!("Target '{}' is not a package", target_pkg_id.short_name()))?;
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
        let src_span = self
            .span_for_element(source_id)
            .ok_or_else(|| format!("Element '{}' has no editable source span", source_id.short_name()))?;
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
        let summary = format!(
            "{verb} {} -> {}",
            source_id.short_name(),
            target_pkg.name
        );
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
            && self
                .explorer_clipboard
                .as_ref()
                .is_some_and(|cb| cb.mode == ExplorerClipboardMode::Cut && &cb.element_id == source_id)
        {
            self.explorer_clipboard = None;
        }

        let new_id = target_pkg_id.child(source_id.short_name());
        if self.span_for_element(&new_id).is_some() {
            self.selected_target = SelectedTarget::Element(new_id);
        } else {
            self.selected_target = SelectedTarget::Element(target_pkg_id.clone());
        }
        self.status_line = format!("Executed: {summary}");
        true
    }

    pub(crate) fn cut_explorer_element(&mut self, id: ElementId) {
        self.explorer_clipboard = Some(ExplorerClipboard {
            element_id: id.clone(),
            mode: ExplorerClipboardMode::Cut,
        });
        self.status_line = format!("Cut '{}' (right-click target package to paste)", id.short_name());
    }

    pub(crate) fn copy_explorer_element(&mut self, id: ElementId) {
        self.explorer_clipboard = Some(ExplorerClipboard {
            element_id: id.clone(),
            mode: ExplorerClipboardMode::Copy,
        });
        self.status_line = format!(
            "Copied '{}' (right-click target package to paste)",
            id.short_name()
        );
    }

    pub(crate) fn paste_explorer_into_package(&mut self, target_pkg_id: ElementId) -> bool {
        let Some(cb) = self.explorer_clipboard.clone() else {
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
        if let SelectedTarget::Element(id) = &self.selected_target {
            if self.span_for_element(id).is_some() {
                self.cut_explorer_element(id.clone());
            }
        }
    }

    pub(crate) fn copy_selected_explorer_element(&mut self) {
        if let SelectedTarget::Element(id) = &self.selected_target {
            if self.span_for_element(id).is_some() {
                self.copy_explorer_element(id.clone());
            }
        }
    }

    pub(crate) fn paste_into_selected_explorer_package(&mut self) -> bool {
        let target = match &self.selected_target {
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
        if let Some(tab) = self.active_view_tab.and_then(|tid| self.view_tabs.get(&tid)) {
            match &tab.scope {
                ViewScope::AdHocRoot(root_id) => {
                    if let Some(pkg) = self.graph.packages.get(root_id) {
                        return (pkg.name.clone(), pkg.span.file.clone());
                    }
                }
                ViewScope::SysmlView(vid) => {
                    if let Some(view) = self.graph.views.get(vid) {
                        for pat in &view.expose_patterns {
                            let seg = pat
                                .split("::")
                                .next()
                                .unwrap_or("")
                                .trim()
                                .trim_matches('\'');
                            if let Some(pkg) = self.graph.packages.values().find(|p| p.name == seg) {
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
                self.execute_command(SyssurCommand::CreateRequirement {
                    file,
                    package: pkg,
                    short_id: Some(format!("REQ-{idx:02}")),
                    name,
                    doc: item.doc_hint.to_string(),
                    is_usage: !item.is_def,
                });
            }
            "start" | "done" | "fork" | "join" | "decide" | "merge" => {
                let owner = container_name
                    .or_else(|| self.default_action_for_file(&file).map(|(n, _)| n));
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
                let owner = container_name
                    .unwrap_or_else(|| self.active_root.short_name().to_string());
                self.execute_command(SyssurCommand::CreatePort {
                    file,
                    owner_def: owner,
                    name,
                    port_def: "PowerPort".to_string(),
                    conjugated: false,
                });
            }
            "~port" => {
                let owner = container_name
                    .unwrap_or_else(|| self.active_root.short_name().to_string());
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
                    self.selected_target = SelectedTarget::Element(new_id.clone());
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
                    .or_else(|| self.default_state_for_file(&self.active_file).map(|(n, _)| n))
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
                    .or_else(|| self.default_action_for_file(&self.active_file).map(|(n, _)| n))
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
                let owner = parent_short
                    .unwrap_or_else(|| self.default_package_for_file(&f));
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
