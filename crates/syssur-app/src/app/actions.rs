use super::{RenameDialog, SyssurApp};
use crate::canvas::CanvasAction;
use crate::ui::inspector::{InspectorTab, SelectedTarget};
use crate::views::ViewScope;
use egui::{FontFamily, FontId, TextStyle};
use std::collections::BTreeSet;
use syssur_cmd::{format_sysml_name, SyssurCommand};
use syssur_layout::Point2;
use syssur_model::{InstancePath, RelationshipKind, ViewKind};

impl SyssurApp {
    pub(crate) fn select_model_target(&mut self, target: SelectedTarget) {
        let follow_source = self.inspector.open && self.inspector.tab == InspectorTab::Code;
        self.inspector.selected_target = target.clone();
        if !follow_source {
            self.inspector.tab = InspectorTab::Details;
            return;
        }

        let source = match &target {
            SelectedTarget::Element(element_id) | SelectedTarget::Node { element_id, .. } => {
                crate::ui::inspector::element_source_span(&self.graph, element_id)
            }
            SelectedTarget::Edge {
                span: Some(span),
                file,
                ..
            } => Some((file.clone(), span.start, span.end)),
            _ => None,
        };
        let Some((file, start, end)) =
            source.filter(|(file, _, _)| !file.is_empty() && self.collab.files.contains_key(file))
        else {
            return;
        };
        self.active_file = file.clone();
        self.inspector.draft.code_editor.promote_recent_file(&file);
        self.inspector.draft.code_editor.pending_jump = Some((file.clone(), start, end));
        #[cfg(target_arch = "wasm32")]
        if crate::vscode::is_vscode_host() {
            let _ = crate::vscode::post_to_host(&crate::vscode::AppToHostMessage::OpenFileAtSpan {
                path: file,
                byte_start: start,
                byte_end: end,
            });
        }
    }

    pub(crate) fn handle_canvas_action(
        &mut self,
        tab_id: usize,
        action: CanvasAction,
        ctx: &egui::Context,
    ) {
        self.ensure_tab_layout(tab_id);
        match action {
            CanvasAction::ConnectPorts {
                source,
                target,
                rel_keyword,
            } => {
                self.connect_ports(source, target, rel_keyword);
            }
            CanvasAction::IncompatibleWireDrop { reason } => {
                self.status_line = format!("Blocked wire: {reason}");
            }
            CanvasAction::ConnectNodes {
                source_path,
                source_label,
                target_label,
                kind,
                guard,
            } => {
                let kw = match kind {
                    RelationshipKind::Succession => "succession",
                    RelationshipKind::Transition => "transition",
                    RelationshipKind::Satisfy => "satisfy",
                    RelationshipKind::Verify => "verify",
                    RelationshipKind::Flow => "flow",
                    RelationshipKind::SuccessionFlow => "succession flow",
                    RelationshipKind::Message => "message",
                    RelationshipKind::Allocate => "allocate",
                    RelationshipKind::Dependency => "dependency",
                    RelationshipKind::Binding => "binding",
                    RelationshipKind::Interface => "interface",
                    RelationshipKind::Specialization => "specialization",
                    RelationshipKind::FeatureTyping => "feature_typing",
                    RelationshipKind::Import => "import",
                    RelationshipKind::Expose => "expose",
                    _ => "connection",
                };
                self.execute_relationship(kw, &source_path, &source_label, &target_label, guard);
            }
            CanvasAction::CreateRelationship {
                rel_keyword,
                source_path,
                source_label,
                target_label,
            } => {
                self.execute_relationship(
                    &rel_keyword,
                    &source_path,
                    &source_label,
                    &target_label,
                    None,
                );
            }
            CanvasAction::PlaceCatalogItem {
                item,
                container,
                file,
                world_pos,
            } => {
                let before_keys: BTreeSet<String> = self
                    .view_tabs
                    .get(&tab_id)
                    .map(|t| t.layout.nodes.keys().cloned().collect())
                    .unwrap_or_default();
                let cname = container.and_then(|p| p.leaf().map(|l| l.short_name().to_string()));
                self.place_catalog_item(item, cname, file);
                if let Some(drop_world) = world_pos {
                    if let Some(tab) = self.view_tabs.get_mut(&tab_id) {
                        let new_nodes: Vec<(String, InstancePath, syssur_layout::Rect2)> = tab
                            .layout
                            .nodes
                            .iter()
                            .filter(|(k, _)| !before_keys.contains(*k))
                            .map(|(k, n)| (k.clone(), n.path.clone(), n.rect))
                            .collect();
                        if let Some((_, first_path, _)) = new_nodes.first().cloned() {
                            for (key, _, rect) in new_nodes {
                                tab.node_positions.insert(
                                    key,
                                    Point2 {
                                        x: drop_world.x - rect.w * 0.5,
                                        y: drop_world.y - rect.h * 0.5,
                                    },
                                );
                            }
                            tab.canvas.select_single_node(first_path);
                            tab.startup_autolayout_pending = false;
                            tab.recompute_layout_only();
                        }
                    }
                }
            }
            CanvasAction::MoveNodes { deltas } => {
                if let Some(tab) = self.view_tabs.get_mut(&tab_id) {
                    tab.startup_autolayout_pending = false;
                    tab.apply_fast_node_move(&deltas);
                }
            }
            CanvasAction::FinishNodeMove => {
                if let Some(tab) = self.view_tabs.get_mut(&tab_id) {
                    tab.startup_autolayout_pending = false;
                    tab.recompute_layout_only();
                }
            }
            CanvasAction::MovePort {
                node_key,
                port_name,
                placement,
            } => {
                if let Some(tab) = self.view_tabs.get_mut(&tab_id) {
                    tab.startup_autolayout_pending = false;
                    if let Some(pos) = placement {
                        tab.port_overrides.insert((node_key, port_name), pos);
                    } else {
                        tab.port_overrides.remove(&(node_key, port_name));
                    }
                    tab.recompute_layout_only();
                }
            }
            CanvasAction::ResizeNode {
                node_key,
                width,
                height,
                anchor_x,
                anchor_y,
                anchor_right,
                anchor_bottom,
            } => {
                if let Some(tab) = self.view_tabs.get_mut(&tab_id) {
                    tab.startup_autolayout_pending = false;
                    tab.node_size_overrides
                        .insert(node_key.clone(), (width, height));
                    tab.recompute_layout_only();
                    if let Some(new_rect) = tab.layout.nodes.get(&node_key).map(|n| n.rect) {
                        let cur_ax = if anchor_right {
                            new_rect.x + new_rect.w
                        } else {
                            new_rect.x
                        };
                        let cur_ay = if anchor_bottom {
                            new_rect.y + new_rect.h
                        } else {
                            new_rect.y
                        };
                        let adj_x = anchor_x - cur_ax;
                        let adj_y = anchor_y - cur_ay;
                        if adj_x.abs() > 0.05 || adj_y.abs() > 0.05 {
                            tab.node_positions.insert(
                                node_key,
                                Point2 {
                                    x: new_rect.x + adj_x,
                                    y: new_rect.y + adj_y,
                                },
                            );
                            tab.recompute_layout_only();
                        }
                    }
                }
            }
            CanvasAction::ResetNodeSize { node_key } => {
                if let Some(tab) = self.view_tabs.get_mut(&tab_id) {
                    tab.node_size_overrides.remove(&node_key);
                    tab.recompute_layout_only();
                }
            }
            CanvasAction::SetEdgeWaypoints {
                canonical_key,
                waypoints,
            } => {
                if let Some(tab) = self.view_tabs.get_mut(&tab_id) {
                    tab.startup_autolayout_pending = false;
                    if waypoints.is_empty() {
                        tab.edge_overrides.remove(&canonical_key);
                    } else {
                        tab.edge_overrides.insert(canonical_key, waypoints);
                    }
                    tab.recompute_layout_only();
                }
            }
            CanvasAction::SetEdgeAnchor {
                canonical_key,
                is_source,
                placement,
            } => {
                if let Some(tab) = self.view_tabs.get_mut(&tab_id) {
                    tab.startup_autolayout_pending = false;
                    let entry = tab
                        .edge_anchor_overrides
                        .entry(canonical_key.clone())
                        .or_default();
                    if is_source {
                        entry.source = placement;
                    } else {
                        entry.target = placement;
                    }
                    if entry.is_empty() {
                        tab.edge_anchor_overrides.remove(&canonical_key);
                    }
                    tab.edge_overrides.remove(&canonical_key);
                    tab.recompute_layout_only();
                }
            }
            CanvasAction::ResetEdgeWaypoints { canonical_key } => {
                if let Some(tab) = self.view_tabs.get_mut(&tab_id) {
                    tab.edge_overrides.remove(&canonical_key);
                    tab.edge_anchor_overrides.remove(&canonical_key);
                    tab.recompute_layout_only();
                }
            }
            CanvasAction::ApplyCommand(cmd) => {
                self.execute_command(cmd);
            }
            CanvasAction::ExposeElement { target } => {
                if let Some(tab) = self.view_tabs.get(&tab_id) {
                    if let ViewScope::SysmlView(ref vid) = tab.scope {
                        if let Some(v) = self.graph.views.get(vid) {
                            let file = v.span.file.clone();
                            let view_name = v.name.clone();
                            let formatted_pattern = target
                                .as_str()
                                .split("::")
                                .map(format_sysml_name)
                                .collect::<Vec<_>>()
                                .join("::");
                            self.execute_command(SyssurCommand::ExposeInView {
                                file,
                                view_name,
                                target_pattern: formatted_pattern,
                            });
                            return;
                        }
                    }
                }
                self.status_line = "Drop onto a SysML View tab to expose".to_string();
            }
            CanvasAction::SelectNode { path } => {
                if let Some(leaf) = path.leaf().cloned() {
                    self.select_model_target(SelectedTarget::Node {
                        path,
                        element_id: leaf,
                    });
                }
            }
            CanvasAction::SelectPort {
                node_path,
                node_label,
                port_name,
            } => {
                self.inspector.tab = InspectorTab::Details;
                let node_key = node_path.canonical_key();
                let (port_type, direction, is_conjugated, side, fallback_file, meta_type_def) =
                    self.view_tabs
                        .get(&tab_id)
                        .map(|tab| {
                            let p = tab
                                .layout
                                .nodes
                                .get(&node_key)
                                .and_then(|n| n.ports.iter().find(|p| p.name == port_name));
                            let m = tab.node_meta.get(&node_key);
                            let f = m
                                .map(|m| m.source_file.clone())
                                .unwrap_or_else(|| self.active_file.clone());
                            let td = m.and_then(|m| m.type_def.clone());
                            (
                                p.and_then(|p| p.type_label.clone()),
                                p.map_or(syssur_model::PortDirection::InOut, |p| p.direction),
                                p.is_some_and(|p| p.is_conjugated),
                                p.map(|p| p.side),
                                f,
                                td,
                            )
                        })
                        .unwrap_or_else(|| {
                            (
                                None,
                                syssur_model::PortDirection::InOut,
                                false,
                                None,
                                self.active_file.clone(),
                                None,
                            )
                        });
                let file = crate::views::resolve_port_usage(
                    &self.graph,
                    &node_key,
                    meta_type_def.as_ref(),
                    &port_name,
                )
                .map(|(pu, _)| pu.span.file)
                .filter(|f| !f.is_empty())
                .unwrap_or(fallback_file);
                self.inspector.selected_target = SelectedTarget::Port {
                    node_key,
                    owner_label: node_label,
                    port_name,
                    port_type,
                    direction,
                    is_conjugated,
                    side,
                    file,
                };
            }
            CanvasAction::SetPortDirection {
                node_key,
                port_name,
                direction,
            } => {
                let (fallback_file, meta_type_def) = self
                    .view_tabs
                    .get(&tab_id)
                    .and_then(|tab| tab.node_meta.get(&node_key))
                    .map(|m| (m.source_file.clone(), m.type_def.clone()))
                    .unwrap_or_else(|| (self.active_file.clone(), None));
                let resolved = crate::views::resolve_port_usage(
                    &self.graph,
                    &node_key,
                    meta_type_def.as_ref(),
                    &port_name,
                );
                let decl_file = resolved
                    .as_ref()
                    .map(|(p, _)| p.span.file.as_str())
                    .filter(|f| !f.is_empty())
                    .unwrap_or(&fallback_file)
                    .to_string();
                let owner_name = resolved.and_then(|(_, o)| o);
                self.execute_command(SyssurCommand::SetDirection {
                    file: decl_file,
                    owner_name,
                    element_name: port_name,
                    direction,
                });
            }
            CanvasAction::TogglePortConjugation {
                node_key,
                port_name,
            } => {
                let (fallback_file, meta_type_def) = self
                    .view_tabs
                    .get(&tab_id)
                    .and_then(|tab| tab.node_meta.get(&node_key))
                    .map(|m| (m.source_file.clone(), m.type_def.clone()))
                    .unwrap_or_else(|| (self.active_file.clone(), None));
                let resolved = crate::views::resolve_port_usage(
                    &self.graph,
                    &node_key,
                    meta_type_def.as_ref(),
                    &port_name,
                );
                let decl_file = resolved
                    .as_ref()
                    .map(|(p, _)| p.span.file.as_str())
                    .filter(|f| !f.is_empty())
                    .unwrap_or(&fallback_file)
                    .to_string();
                let owner_name = resolved.and_then(|(_, o)| o);
                self.execute_command(SyssurCommand::TogglePortConjugation {
                    file: decl_file,
                    owner_name,
                    port_name,
                });
            }
            CanvasAction::SelectEdge { index } => {
                if let Some(target) = self.resolve_edge_target(tab_id, index) {
                    self.select_model_target(target);
                }
            }
            CanvasAction::DeleteEdge { index } => {
                if let Some(target) = self.resolve_edge_target(tab_id, index) {
                    self.delete_edge_target(&target);
                }
            }
            CanvasAction::InspectAsRoot { target } => {
                self.open_or_focus_root(&target, ViewKind::Interconnection);
            }
            CanvasAction::OpenView { target } => {
                self.open_or_focus_view(&target);
            }
            CanvasAction::RequestRename { element, file } => {
                let old_name = element.short_name().to_string();
                self.modals.rename_dialog = Some(RenameDialog {
                    new_name: old_name.clone(),
                    old_name,
                    file,
                });
            }
            CanvasAction::DeleteElement { element, file } => {
                self.execute_command(SyssurCommand::DeleteElement {
                    file,
                    kind_hint: None,
                    name: element.short_name().to_string(),
                });
                self.inspector.selected_target = SelectedTarget::None;
            }
            CanvasAction::JumpToSource { file, element } => {
                let resolved_span = element
                    .as_ref()
                    .and_then(|eid| crate::ui::inspector::element_source_span(&self.graph, eid))
                    .filter(|(f, _, _)| !f.is_empty() && self.collab.files.contains_key(f));
                if let Some((sp_file, start, end)) = resolved_span {
                    self.active_file = sp_file.clone();
                    self.inspector.open = true;
                    self.inspector.tab = InspectorTab::Code;
                    self.inspector.draft.code_editor.pending_jump =
                        Some((sp_file.clone(), start, end));
                    self.status_line = format!("Opened {sp_file} at element declaration");
                } else if self.collab.files.contains_key(&file) {
                    self.active_file = file.clone();
                    self.inspector.open = true;
                    self.inspector.tab = InspectorTab::Code;
                    self.status_line = format!("Opened {file}");
                }
            }
            CanvasAction::CopyPath { path } => {
                ctx.copy_text(path.clone());
                self.status_line = format!("Copied path: {path}");
            }
            CanvasAction::AutoLayout => {
                if let Some(tab) = self.view_tabs.get_mut(&tab_id) {
                    tab.node_positions.clear();
                    tab.node_size_overrides.clear();
                    tab.port_overrides.clear();
                    tab.edge_overrides.clear();
                    tab.edge_anchor_overrides.clear();
                    tab.saved_aspect_ratio = None;
                    tab.recompute_layout_only();
                    tab.needs_fit = true;
                }
                self.status_line = "Reset to deterministic auto-layout".to_string();
            }
            CanvasAction::FitView => {
                if let Some(tab) = self.view_tabs.get_mut(&tab_id) {
                    tab.needs_fit = true;
                }
            }
        }
    }

    pub(crate) fn apply_display_settings(&mut self, ctx: &egui::Context) {
        if !self.settings.fonts_initialized {
            self.settings.fonts_initialized = true;
            if !cfg!(test) {
                ctx.set_fonts(crate::i18n::fonts::base_font_definitions());
            }
        }
        if self.settings.last_applied_theme != Some(self.settings.theme) {
            crate::ui::theme::apply_theme(ctx, self.settings.theme);
            self.settings.last_applied_theme = Some(self.settings.theme);
        }

        let native_ppp = ctx.native_pixels_per_point().unwrap_or(1.0);
        if !self.settings.initialized_dpi {
            self.settings.initialized_dpi = true;
            #[cfg(not(target_arch = "wasm32"))]
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
            if self.settings.auto_hidpi && native_ppp >= 1.5 {
                self.settings.ui_scale = 1.15;
                self.settings.base_font_size = 15.0;
            }
        }

        ctx.input(|i| {
            if i.modifiers.ctrl && i.key_pressed(egui::Key::Plus) {
                self.settings.ui_scale = (self.settings.ui_scale + 0.1).min(2.5);
            } else if i.modifiers.ctrl && i.key_pressed(egui::Key::Minus) {
                self.settings.ui_scale = (self.settings.ui_scale - 0.1).max(0.8);
            } else if i.modifiers.ctrl && i.key_pressed(egui::Key::Num0) {
                self.settings.ui_scale = 1.15;
                self.settings.base_font_size = 14.5;
            }
        });

        let zoom = self.settings.effective_zoom(native_ppp);
        if (zoom - self.settings.last_applied_scale).abs() > 0.005 {
            ctx.set_zoom_factor(zoom);
            self.settings.last_applied_scale = zoom;
        }

        let base = self.settings.base_font_size;
        if (base - self.settings.last_applied_font).abs() > 0.1 {
            ctx.global_style_mut(|style| {
                style.text_styles.insert(
                    TextStyle::Small,
                    FontId::new((base - 2.0).max(9.0), FontFamily::Proportional),
                );
                style
                    .text_styles
                    .insert(TextStyle::Body, FontId::new(base, FontFamily::Proportional));
                style.text_styles.insert(
                    TextStyle::Button,
                    FontId::new(base, FontFamily::Proportional),
                );
                style.text_styles.insert(
                    TextStyle::Monospace,
                    FontId::new((base - 0.5).max(10.0), FontFamily::Monospace),
                );
                style.text_styles.insert(
                    TextStyle::Heading,
                    FontId::new(base + 3.5, FontFamily::Proportional),
                );
            });
            self.settings.last_applied_font = base;
        }
    }

    pub(crate) fn handle_global_shortcuts(&mut self, ctx: &egui::Context) {
        let mut cmd_palette_pressed = false;
        ctx.input_mut(|i| {
            i.events.retain(|ev| {
                let is_cmd_k = matches!(
                    ev,
                    egui::Event::Key {
                        key: egui::Key::K,
                        pressed: true,
                        modifiers,
                        ..
                    } if (modifiers.command || modifiers.ctrl) && !modifiers.alt && !modifiers.shift
                );
                if is_cmd_k {
                    if let egui::Event::Key { repeat: false, .. } = ev {
                        cmd_palette_pressed = true;
                    }
                    false
                } else {
                    true
                }
            });
        });
        if cmd_palette_pressed {
            if self.command_palette.open {
                self.command_palette.close();
            } else {
                self.command_palette.open_fresh();
            }
            ctx.request_repaint();
            return;
        }
        let save_as_pressed =
            ctx.input(|i| i.modifiers.command && i.modifiers.shift && i.key_pressed(egui::Key::S));
        let save_pressed =
            ctx.input(|i| i.modifiers.command && !i.modifiers.shift && i.key_pressed(egui::Key::S));
        let open_pressed =
            ctx.input(|i| i.modifiers.command && !i.modifiers.shift && i.key_pressed(egui::Key::O));
        if save_as_pressed {
            self.save_model_as();
            return;
        }
        if save_pressed {
            self.save_model();
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if open_pressed {
            self.open_model_files_dialog();
            return;
        }
        #[cfg(target_arch = "wasm32")]
        let _ = open_pressed;

        let wants_kb = ctx.egui_wants_keyboard_input();
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.command_palette.open {
                self.command_palette.close();
                return;
            }
            self.explorer.clipboard = None;
            for tab in self.view_tabs.values_mut() {
                tab.active_tool = None;
                tab.canvas.cancel_interactions();
            }
        }
        if !wants_kb {
            if ctx.input(|i| i.key_pressed(egui::Key::F2)) {
                self.open_rename_for_selected();
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Delete)) {
                self.delete_selected();
            }
            if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Z)) {
                self.undo();
            }
            if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Y)) {
                self.redo();
            }
            if matches!(self.inspector.selected_target, SelectedTarget::Element(_)) {
                let cut_pressed = ctx.input(|i| {
                    (i.modifiers.command && i.key_pressed(egui::Key::X))
                        || i.events.iter().any(|e| matches!(e, egui::Event::Cut))
                });
                let copy_pressed = ctx.input(|i| {
                    (i.modifiers.command && i.key_pressed(egui::Key::C))
                        || i.events.iter().any(|e| matches!(e, egui::Event::Copy))
                });
                let paste_pressed = self.explorer.clipboard.is_some()
                    && ctx.input(|i| {
                        (i.modifiers.command && i.key_pressed(egui::Key::V))
                            || i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)))
                    });
                if cut_pressed {
                    self.cut_selected_explorer_element();
                } else if copy_pressed {
                    self.copy_selected_explorer_element();
                } else if paste_pressed {
                    self.paste_into_selected_explorer_package();
                }
            }
        }
    }

    pub(crate) fn open_rename_for_selected(&mut self) {
        if let SelectedTarget::Port {
            port_name, file, ..
        } = &self.inspector.selected_target
        {
            self.modals.rename_dialog = Some(RenameDialog {
                old_name: port_name.clone(),
                new_name: port_name.clone(),
                file: file.clone(),
            });
            return;
        }
        let target_id = match &self.inspector.selected_target {
            SelectedTarget::Node { element_id, .. } | SelectedTarget::Element(element_id) => {
                Some(element_id.clone())
            }
            _ => None,
        };
        let Some(eid) = target_id else {
            return;
        };
        let file = self.file_for_element(&eid);
        let old_name = eid.short_name().to_string();
        self.modals.rename_dialog = Some(RenameDialog {
            new_name: old_name.clone(),
            old_name,
            file,
        });
    }

    pub(crate) fn delete_selected(&mut self) {
        if matches!(&self.inspector.selected_target, SelectedTarget::Edge { .. }) {
            let target = self.inspector.selected_target.clone();
            self.delete_edge_target(&target);
            return;
        }
        if let SelectedTarget::Port {
            port_name, file, ..
        } = &self.inspector.selected_target
        {
            self.execute_command(SyssurCommand::DeleteElement {
                file: file.clone(),
                kind_hint: Some("port".to_string()),
                name: port_name.clone(),
            });
            self.inspector.selected_target = SelectedTarget::None;
            return;
        }
        let target_id = match &self.inspector.selected_target {
            SelectedTarget::Node { element_id, .. } | SelectedTarget::Element(element_id) => {
                Some(element_id.clone())
            }
            _ => None,
        };
        let Some(eid) = target_id else {
            return;
        };
        let file = self.file_for_element(&eid);
        let kind_hint = if self.graph.packages.contains_key(&eid) {
            Some("package".to_string())
        } else if self.graph.views.contains_key(&eid) {
            Some("view".to_string())
        } else {
            None
        };
        self.execute_command(SyssurCommand::DeleteElement {
            file,
            kind_hint,
            name: eid.short_name().to_string(),
        });
        self.inspector.selected_target = SelectedTarget::None;
    }

    pub(crate) fn run_quick_cli(&mut self, raw: &str) {
        let file = self.active_file.clone();
        let pkg = self.default_package_for_file(&file);
        if let Some(rest) = raw.strip_prefix("part ") {
            if let Some((name, ty)) = rest.split_once(':') {
                self.execute_command(SyssurCommand::CreatePartUsage {
                    file,
                    owner_def: self.active_root.short_name().to_string(),
                    name: name.trim().to_string(),
                    type_def: ty.trim().to_string(),
                });
            } else {
                self.execute_command(SyssurCommand::CreatePartUsage {
                    file,
                    owner_def: pkg,
                    name: rest.trim().to_string(),
                    type_def: String::new(),
                });
            }
        } else if let Some(name) = raw.strip_prefix("pkg ") {
            self.execute_command(SyssurCommand::CreatePackage {
                file,
                name: name.trim().to_string(),
            });
        } else if let Some(name) = raw.strip_prefix("view ") {
            self.execute_command(SyssurCommand::CreateView {
                file,
                package: pkg.clone(),
                name: name.trim().to_string(),
                view_kind: "GeneralView".to_string(),
                expose: vec![format!("{}::**", format_sysml_name(&pkg))],
            });
        } else if let Some(name) = raw.strip_prefix("action ") {
            self.execute_command(SyssurCommand::CreateAction {
                file,
                container: pkg,
                name: name.trim().to_string(),
                is_def: false,
            });
        } else if let Some(name) = raw.strip_prefix("state ") {
            self.execute_command(SyssurCommand::CreateSysmlElement {
                file,
                container: pkg,
                keyword: "state".to_string(),
                name: name.trim().to_string(),
                is_def: false,
                specializes: None,
                type_ref: None,
                doc: None,
            });
        } else if let Some(name) = raw.strip_prefix("req ") {
            let pkg_id = syssur_model::ElementId::new(&pkg);
            let next_id = syssur_analysis::req_engineering::next_requirement_id(
                &self.graph,
                Some(&pkg_id),
                None,
            );
            self.execute_command(SyssurCommand::CreateRequirement {
                file,
                package: pkg,
                short_id: Some(next_id),
                name: name.trim().to_string(),
                doc: String::new(),
                is_usage: true,
            });
        } else if let Some(name) = raw.strip_prefix("del ") {
            self.execute_command(SyssurCommand::DeleteElement {
                file,
                kind_hint: None,
                name: name.trim().to_string(),
            });
        }
    }
}
