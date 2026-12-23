use super::*;

impl DiagramCanvas {
    pub(in crate::canvas) fn handle_clicks_and_context_target(
        &mut self,
        response: &egui::Response,
        ictx: &InteractionCtx<'_>,
        active_tool: &mut Option<&'static SysmlCatalogItem>,
        action: &mut Option<CanvasAction>,
    ) -> Option<Pos2> {
        let InteractionCtx {
            layout,
            visible_nodes,
            view_aabb,
            origin,
            meta_by_key,
            active_file,
            ..
        } = *ictx;
        let click_pos = if response.clicked() {
            response.interact_pointer_pos()
        } else {
            None
        };

        // 2-click relationship wiring, 2-click port wiring, or active catalog tool placement
        if let Some(cp) = click_pos {
            if let Some((src_ep, rel_kw)) = self.wire_armed_port.take() {
                if let Some(target) =
                    Self::hit_test_port_static(self.pan, self.zoom, visible_nodes, cp, origin)
                {
                    if !(target.node_path == src_ep.node_path
                        && target.port_name == src_ep.port_name)
                    {
                        match Self::port_wire_compatibility(rel_kw, &src_ep, &target) {
                            PortCompatibility::Compatible => {
                                *action = Some(CanvasAction::ConnectPorts {
                                    source: src_ep,
                                    target,
                                    rel_keyword: rel_kw.map(str::to_string),
                                });
                                if rel_kw.is_some() {
                                    *active_tool = None;
                                }
                            }
                            PortCompatibility::DirectionMismatch {
                                source_dir,
                                target_dir,
                            } => {
                                *action = Some(CanvasAction::IncompatibleWireDrop {
                                    reason: format!(
                                        "Direction mismatch: {source_dir:?} -> {target_dir:?} (conjugate consumer port with ~)"
                                    ),
                                });
                            }
                            PortCompatibility::TypeMismatch {
                                source_type,
                                target_type,
                            } => {
                                *action = Some(CanvasAction::IncompatibleWireDrop {
                                    reason: format!(
                                        "PortDef type mismatch: {source_type} != {target_type}"
                                    ),
                                });
                            }
                        }
                    }
                }
            } else if let Some(ref pick) = self.rel_pick.clone() {
                if let Some(target_port) =
                    Self::hit_test_port_static(self.pan, self.zoom, visible_nodes, cp, origin)
                {
                    if target_port.node_path != pick.source_path {
                        *action = Some(CanvasAction::CreateRelationship {
                            rel_keyword: pick.rel_keyword.to_string(),
                            source_path: pick.source_path.clone(),
                            source_label: pick.source_label.clone(),
                            target_label: format!(
                                "{}.{}",
                                target_port.node_label, target_port.port_name
                            ),
                        });
                        self.rel_pick = None;
                        *active_tool = None;
                    }
                } else if let Some(target_node) =
                    Self::hit_test_node_static(self.pan, self.zoom, visible_nodes, cp, origin)
                {
                    if target_node.path != pick.source_path {
                        *action = Some(CanvasAction::CreateRelationship {
                            rel_keyword: pick.rel_keyword.to_string(),
                            source_path: pick.source_path.clone(),
                            source_label: pick.source_label.clone(),
                            target_label: target_node.label.clone(),
                        });
                        self.rel_pick = None;
                        *active_tool = None;
                    }
                } else {
                    self.rel_pick = None;
                }
            } else if let Some(tool) = *active_tool {
                if tool.is_relationship {
                    if let Some(src_port) =
                        Self::hit_test_port_static(self.pan, self.zoom, visible_nodes, cp, origin)
                    {
                        self.wire_armed_port = Some((src_port, Some(tool.keyword)));
                    } else if let Some(src_node) =
                        Self::hit_test_node_static(self.pan, self.zoom, visible_nodes, cp, origin)
                    {
                        self.rel_pick = Some(RelationshipPickState {
                            rel_keyword: tool.keyword,
                            rel_label: tool.label,
                            source_path: src_node.path.clone(),
                            source_label: src_node.label.clone(),
                        });
                    }
                } else {
                    let hit_container =
                        Self::hit_test_node_static(self.pan, self.zoom, visible_nodes, cp, origin)
                            .map(|n| n.path.clone());
                    let file = hit_container
                        .as_ref()
                        .and_then(|p| meta_by_key.get(&p.canonical_key()))
                        .map(|m| m.source_file.clone())
                        .unwrap_or_else(|| active_file.to_string());
                    let world_pos = {
                        let w = self.screen_to_world(cp, origin);
                        Some(syssur_layout::Point2 { x: w.x, y: w.y })
                    };
                    *action = Some(CanvasAction::PlaceCatalogItem {
                        item: tool,
                        container: hit_container,
                        file,
                        world_pos,
                    });
                    *active_tool = None;
                }
            }
        }

        if response.secondary_clicked() {
            if let Some(rc_pos) = response.interact_pointer_pos() {
                self.context_world_pos = Some(self.screen_to_world(rc_pos, origin));
                self.context_port = None;
                self.context_node = None;
                self.context_edge = None;
                if let Some(port_ep) = self.hit_test_port(visible_nodes, rc_pos, origin) {
                    let node_key = port_ep.node_path.canonical_key();
                    let file = meta_by_key
                        .get(&node_key)
                        .map(|m| m.source_file.clone())
                        .unwrap_or_else(|| active_file.to_string());
                    self.context_port = Some((node_key.clone(), port_ep.port_name.clone(), file));
                    self.clear_selection();
                    self.selected_port = Some((node_key, port_ep.port_name));
                } else {
                    let mut hit_leaf_rc = None;
                    let mut hit_container_rc: Option<syssur_model::InstancePath> = None;
                    for &node in visible_nodes.iter().rev() {
                        let screen_rect = Rect::from_min_size(
                            self.world_to_screen(Pos2::new(node.rect.x, node.rect.y), origin),
                            Vec2::new(node.rect.w * self.zoom, node.rect.h * self.zoom),
                        );
                        if screen_rect.contains(rc_pos) {
                            let is_container = self.is_container_node(node);
                            if is_container {
                                let node_d = self.node_depth(node);
                                if hit_container_rc.as_ref().is_none_or(|prev| {
                                    node_d
                                        >= self
                                            .node_depth_by_key(&prev.canonical_key(), prev.0.len())
                                }) {
                                    hit_container_rc = Some(node.path.clone());
                                }
                            } else {
                                hit_leaf_rc = Some(node.path.clone());
                                break;
                            }
                        }
                    }
                    let rc_edge_hit = self
                        .edge_tree
                        .locate_in_envelope_intersecting(view_aabb)
                        .find_map(|ie| {
                            layout
                                .edges
                                .get(ie.index)
                                .filter(|e| self.hit_test_edge(e, rc_pos, origin))
                                .map(|_| ie.index)
                        });
                    if let Some(path) = hit_leaf_rc {
                        self.context_node = Some(path.clone());
                        if !self.is_node_selected(&path) {
                            self.select_single_node(path);
                        }
                    } else if let Some(edge_idx) = rc_edge_hit {
                        self.context_edge = Some(edge_idx);
                        self.clear_selection();
                        self.selected_edge = Some(edge_idx);
                        *action = Some(CanvasAction::SelectEdge { index: edge_idx });
                    } else if let Some(path) = hit_container_rc {
                        self.context_node = Some(path.clone());
                        if !self.is_node_selected(&path) {
                            self.select_single_node(path);
                        }
                    }
                }
            }
        }
        click_pos
    }

    pub(in crate::canvas) fn apply_left_click_selection(
        &mut self,
        click_pos: Option<Pos2>,
        multi_mod: bool,
        layout: &LayoutOutput,
        hits: super::super::render::ClickHits,
        active_tool: &Option<&'static SysmlCatalogItem>,
        action: &mut Option<CanvasAction>,
    ) {
        let super::super::render::ClickHits {
            port: mut hit_port_this_click,
            leaf: hit_leaf_this_click,
            edge: hit_edge_this_click,
            container: hit_container_this_click,
        } = hits;
        if let Some(port_ep) = hit_port_this_click.take() {
            let node_key = port_ep.node_path.canonical_key();
            self.clear_selection();
            self.selected_port = Some((node_key, port_ep.port_name.clone()));
            if action.is_none() {
                *action = Some(CanvasAction::SelectPort {
                    node_path: port_ep.node_path,
                    node_label: port_ep.node_label,
                    port_name: port_ep.port_name,
                });
            }
        } else if let Some(path) = hit_leaf_this_click {
            self.select_clicked_node(path, multi_mod, layout, action);
        } else if let Some(edge_idx) = hit_edge_this_click {
            self.clear_selection();
            self.selected_edge = Some(edge_idx);
            if action.is_none() {
                *action = Some(CanvasAction::SelectEdge { index: edge_idx });
            }
        } else if let Some(path) = hit_container_this_click {
            self.select_clicked_node(path, multi_mod, layout, action);
        } else if click_pos.is_some()
            && !multi_mod
            && action.is_none()
            && active_tool.is_none()
            && self.rel_pick.is_none()
        {
            self.clear_selection();
        }
    }

    fn select_clicked_node(
        &mut self,
        path: InstancePath,
        multi_mod: bool,
        layout: &LayoutOutput,
        action: &mut Option<CanvasAction>,
    ) {
        if multi_mod {
            self.toggle_node_selection(path, layout);
            if action.is_none() {
                if let Some(sel) = self.selected.clone() {
                    *action = Some(CanvasAction::SelectNode { path: sel });
                }
            }
        } else {
            self.select_single_node(path.clone());
            if action.is_none() {
                *action = Some(CanvasAction::SelectNode { path });
            }
        }
    }
}
