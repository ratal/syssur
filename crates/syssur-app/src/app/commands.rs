use super::{SyssurApp, WireMode};
use crate::canvas::PortEndpoint;
use crate::catalog::SysmlCatalogItem;
use crate::ui::inspector::SelectedTarget;
use crate::views::ViewScope;
use syssur_cmd::{apply_text_edit, format_sysml_name, plan_text_edit, HistoryEntry, SyssurCommand};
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
                self.history.record(HistoryEntry {
                    summary: cmd.summary(),
                    file: file.clone(),
                    before,
                    after: after.clone(),
                });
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
            self.apply_and_broadcast_text(&entry.file, &entry.before);
        }
    }

    pub(crate) fn redo(&mut self) {
        if let Some(entry) = self.history.redo() {
            self.status_line = format!("Redo: {}", entry.summary);
            self.apply_and_broadcast_text(&entry.file, &entry.after);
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
