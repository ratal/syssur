use super::*;

pub(super) fn update(
    canvas: &mut DiagramCanvas,
    ui: &Ui,
    response: &egui::Response,
    interaction: ActivePointerInteraction<'_, '_>,
) -> InteractionMode {
    let ActivePointerInteraction {
        interaction,
        active_tool,
        action,
        pointer_interact,
        pointer_world,
    } = interaction;
    let InteractionCtx {
        layout,
        visible_nodes,
        avail,
        origin,
        view_kind,
        ..
    } = *interaction;
    let pan = canvas.pan;
    let zoom = canvas.zoom;
    const DRAG_DEADZONE_PX: f32 = 4.0;
    let released = response.drag_stopped() || ui.input(|i| i.pointer.any_released());
    let current_mode = std::mem::take(&mut canvas.mode);
    match current_mode {
        InteractionMode::NodeResize(rstate) => {
            if let Some(world_ptr) = pointer_world {
                let o = rstate.orig_rect;
                let right = o.x + o.w;
                let bottom = o.y + o.h;
                let (raw_w, raw_h, anchor_x, anchor_y, anchor_right, anchor_bottom) =
                    match rstate.corner {
                        ResizeCorner::BottomRight => {
                            (world_ptr.x - o.x, world_ptr.y - o.y, o.x, o.y, false, false)
                        }
                        ResizeCorner::BottomLeft => (
                            right - world_ptr.x,
                            world_ptr.y - o.y,
                            right,
                            o.y,
                            true,
                            false,
                        ),
                        ResizeCorner::TopRight => (
                            world_ptr.x - o.x,
                            bottom - world_ptr.y,
                            o.x,
                            bottom,
                            false,
                            true,
                        ),
                        ResizeCorner::TopLeft => (
                            right - world_ptr.x,
                            bottom - world_ptr.y,
                            right,
                            bottom,
                            true,
                            true,
                        ),
                    };
                *action = Some(CanvasAction::ResizeNode {
                    node_key: rstate.node_key.clone(),
                    width: raw_w.clamp(80.0, 900.0),
                    height: raw_h.clamp(36.0, 700.0),
                    anchor_x,
                    anchor_y,
                    anchor_right,
                    anchor_bottom,
                });
            }
            if released {
                InteractionMode::Idle
            } else {
                InteractionMode::NodeResize(rstate)
            }
        }
        InteractionMode::PortDrag(mut pdrag) => {
            if let Some(screen_ptr) = pointer_interact {
                if !pdrag.activated && screen_ptr.distance(pdrag.press_screen) >= DRAG_DEADZONE_PX {
                    pdrag.activated = true;
                }
                if pdrag.activated {
                    if let Some(world_ptr) = pointer_world {
                        let placement = project_point_to_border(world_ptr, pdrag.node_rect);
                        *action = Some(CanvasAction::MovePort {
                            node_key: pdrag.node_key.clone(),
                            port_name: pdrag.port_name.clone(),
                            placement: Some(placement),
                        });
                    }
                }
            }
            if released {
                InteractionMode::Idle
            } else {
                InteractionMode::PortDrag(pdrag)
            }
        }
        InteractionMode::WireDraft(mut draft) => {
            if let (Some(pointer), Some(world_ptr)) = (pointer_interact, pointer_world) {
                draft.current_world = world_ptr;
                draft.hovered_target =
                    DiagramCanvas::hit_test_port_static(pan, zoom, visible_nodes, pointer, origin)
                        .filter(|target| {
                            !(target.node_path == draft.source.node_path
                                && target.port_name == draft.source.port_name)
                        })
                        .map(|target| {
                            let compat = DiagramCanvas::port_wire_compatibility(
                                draft.rel_keyword,
                                &draft.source,
                                &target,
                            );
                            (target, compat)
                        });
            }
            if released {
                if let Some((target, compat)) = draft.hovered_target {
                    match compat {
                        PortCompatibility::Compatible => {
                            *action = Some(CanvasAction::ConnectPorts {
                                source: draft.source,
                                target,
                                rel_keyword: draft.rel_keyword.map(str::to_string),
                            });
                            if draft.rel_keyword.is_some() {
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
                InteractionMode::Idle
            } else {
                InteractionMode::WireDraft(draft)
            }
        }
        InteractionMode::HandleDrag(mut hdrag) => {
            if let (Some(pointer), Some(world_ptr)) = (pointer_interact, pointer_world) {
                hdrag.current_world = world_ptr;
                hdrag.hovered_target =
                    DiagramCanvas::hit_test_node_static(pan, zoom, visible_nodes, pointer, origin)
                        .filter(|n| n.path != hdrag.source_path)
                        .map(|n| {
                            (
                                n.path.clone(),
                                n.label.clone(),
                                n.shape,
                                Pos2::new(n.rect.x + n.rect.w * 0.5, n.rect.y + n.rect.h * 0.5),
                            )
                        });
            }
            if released {
                if let Some((_t_path, t_label, t_shape, _)) = hdrag.hovered_target {
                    if let Some(auto_kind) =
                        infer_unambiguous_link(hdrag.source_shape, t_shape, view_kind)
                    {
                        *action = Some(CanvasAction::ConnectNodes {
                            source_path: hdrag.source_path,
                            source_label: hdrag.source_label,
                            target_label: t_label,
                            kind: auto_kind,
                            guard: None,
                        });
                        InteractionMode::Idle
                    } else {
                        let drop_screen = pointer_interact.unwrap_or(avail.center());
                        InteractionMode::PendingChoice(PendingConnectChoice {
                            source_path: hdrag.source_path,
                            source_label: hdrag.source_label,
                            target_label: t_label,
                            screen_pos: drop_screen,
                            guard_draft: String::new(),
                        })
                    }
                } else {
                    InteractionMode::Idle
                }
            } else {
                InteractionMode::HandleDrag(hdrag)
            }
        }
        InteractionMode::NodeDrag(mut ndrag) => {
            if !ndrag.activated {
                if let Some(screen_ptr) = pointer_interact {
                    if screen_ptr.distance(ndrag.press_screen) >= DRAG_DEADZONE_PX {
                        ndrag.activated = true;
                    }
                }
            }
            if !released && ndrag.activated {
                if let Some(world_ptr) = pointer_world {
                    let mut dx = world_ptr.x - ndrag.last_world.x;
                    let mut dy = world_ptr.y - ndrag.last_world.y;
                    ndrag.alignment_x = None;
                    ndrag.alignment_y = None;

                    if dx.abs() > 0.05 || dy.abs() > 0.05 {
                        if let Some(primary) = layout.nodes.get(&ndrag.primary_key) {
                            let cand_cx = primary.rect.x + primary.rect.w * 0.5 + dx;
                            let cand_cy = primary.rect.y + primary.rect.h * 0.5 + dy;
                            for (okey, other) in &layout.nodes {
                                if ndrag.dragged_keys.contains(okey) {
                                    continue;
                                }
                                let ocx = other.rect.x + other.rect.w * 0.5;
                                let ocy = other.rect.y + other.rect.h * 0.5;
                                if (cand_cx - ocx).abs() < 6.0 && ndrag.alignment_x.is_none() {
                                    dx += ocx - cand_cx;
                                    ndrag.alignment_x = Some(ocx);
                                }
                                if (cand_cy - ocy).abs() < 6.0 && ndrag.alignment_y.is_none() {
                                    dy += ocy - cand_cy;
                                    ndrag.alignment_y = Some(ocy);
                                }
                            }
                        }
                        ndrag.last_world =
                            Pos2::new(ndrag.last_world.x + dx, ndrag.last_world.y + dy);
                        let deltas = ndrag
                            .dragged_keys
                            .iter()
                            .map(|k| (k.clone(), dx, dy))
                            .collect();
                        *action = Some(CanvasAction::MoveNodes { deltas });
                    }
                }
            }
            if released {
                if ndrag.activated && action.is_none() {
                    *action = Some(CanvasAction::FinishNodeMove);
                }
                InteractionMode::Idle
            } else {
                InteractionMode::NodeDrag(ndrag)
            }
        }
        InteractionMode::EdgeAnchorDrag(mut adrag) => {
            if let Some(screen_ptr) = pointer_interact {
                if !adrag.activated && screen_ptr.distance(adrag.press_screen) >= DRAG_DEADZONE_PX {
                    adrag.activated = true;
                }
                if adrag.activated {
                    if let Some(world_ptr) = pointer_world {
                        let placement = project_point_to_border(world_ptr, adrag.node_rect);
                        *action = Some(CanvasAction::SetEdgeAnchor {
                            canonical_key: adrag.canonical_key.clone(),
                            is_source: adrag.is_source,
                            placement: Some(placement),
                        });
                    }
                }
            }
            if released {
                InteractionMode::Idle
            } else {
                InteractionMode::EdgeAnchorDrag(adrag)
            }
        }
        InteractionMode::EdgeDrag(mut edrag) => {
            if let Some(screen_ptr) = pointer_interact {
                if !edrag.activated && screen_ptr.distance(edrag.press_screen) >= DRAG_DEADZONE_PX {
                    edrag.activated = true;
                }
                if edrag.activated {
                    if let Some(world_ptr) = pointer_world {
                        let interior = shift_edge_segment_interior(
                            &edrag.base_waypoints,
                            edrag.segment_index,
                            edrag.is_horizontal,
                            world_ptr,
                        );
                        *action = Some(CanvasAction::SetEdgeWaypoints {
                            canonical_key: edrag.canonical_key.clone(),
                            waypoints: interior,
                        });
                    }
                }
            }
            if released {
                InteractionMode::Idle
            } else {
                InteractionMode::EdgeDrag(edrag)
            }
        }
        InteractionMode::BoxSelect(mut bsel) => {
            if let Some(screen_ptr) = pointer_interact {
                if !bsel.activated && screen_ptr.distance(bsel.press_screen) >= DRAG_DEADZONE_PX {
                    bsel.activated = true;
                }
            }
            if let Some(world_ptr) = pointer_world {
                bsel.current_world = world_ptr;
            }
            if released {
                if bsel.activated {
                    let box_rect = Rect::from_two_pos(bsel.start_world, bsel.current_world);
                    if !bsel.additive {
                        canvas.clear_selection();
                    } else if let Some(ref prev_sel) = canvas.selected {
                        canvas.selected_nodes.insert(prev_sel.canonical_key());
                    }
                    let mut first_new: Option<InstancePath> = None;
                    for (key, node) in &layout.nodes {
                        let node_rect = Rect::from_min_size(
                            Pos2::new(node.rect.x, node.rect.y),
                            Vec2::new(node.rect.w, node.rect.h),
                        );
                        let hits = if canvas.is_container_node(node) {
                            box_rect.contains_rect(node_rect)
                        } else {
                            box_rect.intersects(node_rect)
                        };
                        if hits {
                            canvas.selected_nodes.insert(key.clone());
                            first_new = Some(node.path.clone());
                        }
                    }
                    if let Some(primary) = first_new {
                        canvas.selected = Some(primary.clone());
                        canvas.selected_port = None;
                        canvas.selected_edge = None;
                        *action = Some(CanvasAction::SelectNode { path: primary });
                    }
                }
                InteractionMode::Idle
            } else {
                InteractionMode::BoxSelect(bsel)
            }
        }
        other => {
            if response.dragged_by(egui::PointerButton::Primary)
                || response.dragged_by(egui::PointerButton::Middle)
            {
                canvas.pan += response.drag_delta();
            }
            other
        }
    }
}
