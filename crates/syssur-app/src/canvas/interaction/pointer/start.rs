use super::*;

pub(super) fn try_begin(
    canvas: &mut DiagramCanvas,
    ui: &Ui,
    response: &egui::Response,
    interaction: PointerInteraction<'_, '_>,
) {
    let PointerInteraction {
        interaction,
        active_tool,
        action,
    } = interaction;
    let InteractionCtx {
        layout,
        visible_nodes,
        origin,
        ..
    } = *interaction;
    // Drag start priority: 0) Corner Resize -> 1) Port (Shift+Drag or relationship tool -> Wire; plain drag -> Reposition) -> 2) 4-way handle -> 3) Selected Edge -> 4) Node Move / Ctrl|Shift Box-Select -> 5) Background pan
    let shift_held = ui.input(|i| i.modifiers.shift);
    let multi_mod = ui.input(|i| i.modifiers.ctrl || i.modifiers.command || i.modifiers.shift);
    let rel_tool_kw = active_tool.filter(|t| t.is_relationship).map(|t| t.keyword);
    if matches!(canvas.mode, InteractionMode::Idle)
        && response.drag_started_by(egui::PointerButton::Primary)
    {
        if let Some(press_pos) = ui.input(|i| i.pointer.press_origin()) {
            if let Some((rnode, corner)) = canvas.hit_test_resize_handle(layout, press_pos, origin)
            {
                canvas.mode = InteractionMode::NodeResize(NodeResizeState {
                    node_key: rnode.path.canonical_key(),
                    corner,
                    orig_rect: rnode.rect,
                });
            } else if let Some(src_port) = canvas.hit_test_port(visible_nodes, press_pos, origin) {
                if canvas.wire_armed_port.is_some() || canvas.rel_pick.is_some() {
                    // Let primary click release complete 2-click port/relationship wiring.
                } else if shift_held || rel_tool_kw.is_some() {
                    let world_pos = canvas.screen_to_world(press_pos, origin);
                    canvas.mode = InteractionMode::WireDraft(WireDraft {
                        source: src_port,
                        current_world: world_pos,
                        hovered_target: None,
                        rel_keyword: rel_tool_kw,
                    });
                } else {
                    let node_key = src_port.node_path.canonical_key();
                    if let Some(pnode) = layout.nodes.get(&node_key) {
                        canvas.clear_selection();
                        canvas.selected_port = Some((node_key.clone(), src_port.port_name.clone()));
                        canvas.mode = InteractionMode::PortDrag(PortDragState {
                            node_key,
                            port_name: src_port.port_name.clone(),
                            node_rect: pnode.rect,
                            press_screen: press_pos,
                            activated: false,
                        });
                        *action = Some(CanvasAction::SelectPort {
                            node_path: src_port.node_path,
                            node_label: src_port.node_label,
                            port_name: src_port.port_name,
                        });
                    }
                }
            } else if let Some((canonical_key, is_source, node_rect)) =
                canvas.hit_test_selected_edge_anchor(layout, press_pos, origin)
            {
                canvas.mode = InteractionMode::EdgeAnchorDrag(EdgeAnchorDragState {
                    canonical_key,
                    is_source,
                    node_rect,
                    press_screen: press_pos,
                    activated: false,
                });
            } else if let Some(handle_src) =
                canvas.hit_test_selection_handle(layout, press_pos, origin)
            {
                let world_pos = canvas.screen_to_world(press_pos, origin);
                canvas.mode = InteractionMode::HandleDrag(NodeHandleDrag {
                    source_path: handle_src.path.clone(),
                    source_label: handle_src.label.clone(),
                    source_shape: handle_src.shape,
                    start_world: world_pos,
                    current_world: world_pos,
                    hovered_target: None,
                });
            } else if let Some((canonical_key, segment_index, is_horizontal, base_waypoints)) =
                canvas.hit_test_selected_edge_segment(layout, press_pos, origin)
            {
                canvas.mode = InteractionMode::EdgeDrag(EdgeDragState {
                    canonical_key,
                    segment_index,
                    is_horizontal,
                    base_waypoints,
                    press_screen: press_pos,
                    activated: false,
                });
            } else if active_tool.is_none()
                && canvas.rel_pick.is_none()
                && canvas.wire_armed_port.is_none()
            {
                if let Some(hit_node) = DiagramCanvas::hit_test_node_static(
                    canvas.pan,
                    canvas.zoom,
                    visible_nodes,
                    press_pos,
                    origin,
                ) {
                    if !multi_mod {
                        let primary_key = hit_node.path.canonical_key();
                        let keep_multi = canvas.is_node_selected(&hit_node.path)
                            && canvas.multi_selection_count() > 1;
                        if keep_multi {
                            canvas.selected_nodes.insert(primary_key.clone());
                            canvas.selected = Some(hit_node.path.clone());
                        } else {
                            canvas.select_single_node(hit_node.path.clone());
                            *action = Some(CanvasAction::SelectNode {
                                path: hit_node.path.clone(),
                            });
                        }
                        let dragged_keys = canvas.collect_dragged_keys(&primary_key, layout);
                        canvas.mode = InteractionMode::NodeDrag(NodeDragState {
                            primary_key,
                            dragged_keys,
                            press_screen: press_pos,
                            last_world: canvas.screen_to_world(press_pos, origin),
                            activated: false,
                            alignment_x: None,
                            alignment_y: None,
                        });
                    }
                } else if multi_mod {
                    let start_world = canvas.screen_to_world(press_pos, origin);
                    canvas.mode = InteractionMode::BoxSelect(BoxSelectState {
                        press_screen: press_pos,
                        start_world,
                        current_world: start_world,
                        additive: true,
                        activated: false,
                    });
                }
            }
        }
    }
}
