use super::spatial::project_point_to_border;
use super::types::{
    BoxSelectState, CanvasAction, EdgeAnchorDragState, EdgeDragState, InteractionMode,
    NodeDragState, NodeHandleDrag, NodeMeta, NodeResizeState, PendingConnectChoice, PortDragState,
    RelationshipPickState, ResizeCorner, WireDraft,
};
use super::DiagramCanvas;
use crate::catalog::SysmlCatalogItem;
use egui::{Color32, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2};
use rstar::AABB;
use std::collections::BTreeMap;
use syssur_layout::{
    simplify_orthogonal_waypoints, LayoutOutput, NodeShape, Point2, PositionedNode,
};
use syssur_model::{ElementId, InstancePath, PortCompatibility, RelationshipKind, ViewKind};

pub(super) struct InteractionCtx<'a> {
    pub layout: &'a LayoutOutput,
    pub visible_nodes: &'a [&'a PositionedNode],
    pub meta_by_key: &'a BTreeMap<String, NodeMeta>,
    pub avail: Rect,
    pub origin: Pos2,
    pub view_aabb: AABB<[f32; 2]>,
    pub view_kind: ViewKind,
    pub active_file: &'a str,
}

impl DiagramCanvas {
    pub(super) fn handle_drag_and_drop(
        &self,
        ui: &Ui,
        painter: &egui::Painter,
        response: &egui::Response,
        ictx: &InteractionCtx<'_>,
        active_tool: &mut Option<&'static SysmlCatalogItem>,
        action: &mut Option<CanvasAction>,
    ) {
        let InteractionCtx {
            avail,
            origin,
            visible_nodes,
            meta_by_key,
            active_file,
            ..
        } = *ictx;
        if egui::DragAndDrop::payload::<ElementId>(ui.ctx()).is_some() && response.hovered() {
            painter.rect_stroke(
                avail.shrink(3.0),
                4.0,
                Stroke::new(2.0, Color32::from_rgb(96, 175, 255)),
                StrokeKind::Inside,
            );
            if ui.input(|i| i.pointer.any_released()) {
                if let Some(payload) = egui::DragAndDrop::take_payload::<ElementId>(ui.ctx()) {
                    *action = Some(CanvasAction::ExposeElement {
                        target: (*payload).clone(),
                    });
                }
            }
        }

        if egui::DragAndDrop::payload::<&'static SysmlCatalogItem>(ui.ctx()).is_some()
            && response.hovered()
        {
            painter.rect_stroke(
                avail.shrink(3.0),
                4.0,
                Stroke::new(2.0, Color32::from_rgb(100, 215, 165)),
                StrokeKind::Inside,
            );
            if ui.input(|i| i.pointer.any_released()) {
                if let Some(payload) =
                    egui::DragAndDrop::take_payload::<&'static SysmlCatalogItem>(ui.ctx())
                {
                    let item = *payload;
                    if item.is_relationship {
                        *active_tool = Some(item);
                    } else {
                        let drop_pos = ui.input(|i| i.pointer.interact_pos());
                        let world_pos = drop_pos.map(|p| {
                            let w = self.screen_to_world(p, origin);
                            syssur_layout::Point2 { x: w.x, y: w.y }
                        });
                        let hit_container = drop_pos.and_then(|p| {
                            Self::hit_test_node_static(
                                self.pan,
                                self.zoom,
                                visible_nodes,
                                p,
                                origin,
                            )
                            .map(|n| n.path.clone())
                        });
                        let file = hit_container
                            .as_ref()
                            .and_then(|p| meta_by_key.get(&p.canonical_key()))
                            .map(|m| m.source_file.clone())
                            .unwrap_or_else(|| active_file.to_string());
                        *action = Some(CanvasAction::PlaceCatalogItem {
                            item,
                            container: hit_container,
                            file,
                            world_pos,
                        });
                    }
                }
            }
        }
    }

    pub(super) fn handle_pointer_drag_and_zoom(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        ictx: &InteractionCtx<'_>,
        active_tool: &mut Option<&'static SysmlCatalogItem>,
        action: &mut Option<CanvasAction>,
    ) -> (Option<Pos2>, Option<Pos2>) {
        let InteractionCtx {
            layout,
            visible_nodes,
            avail,
            origin,
            view_kind,
            ..
        } = *ictx;
        // Drag start priority: 0) Corner Resize -> 1) Port (Shift+Drag or relationship tool -> Wire; plain drag -> Reposition) -> 2) 4-way handle -> 3) Selected Edge -> 4) Node Move / Ctrl|Shift Box-Select -> 5) Background pan
        let shift_held = ui.input(|i| i.modifiers.shift);
        let multi_mod = ui.input(|i| i.modifiers.ctrl || i.modifiers.command || i.modifiers.shift);
        let rel_tool_kw = active_tool.filter(|t| t.is_relationship).map(|t| t.keyword);
        if matches!(self.mode, InteractionMode::Idle)
            && response.drag_started_by(egui::PointerButton::Primary)
        {
            if let Some(press_pos) = ui.input(|i| i.pointer.press_origin()) {
                if let Some((rnode, corner)) =
                    self.hit_test_resize_handle(layout, press_pos, origin)
                {
                    self.mode = InteractionMode::NodeResize(NodeResizeState {
                        node_key: rnode.path.canonical_key(),
                        corner,
                        orig_rect: rnode.rect,
                    });
                } else if let Some(src_port) = self.hit_test_port(visible_nodes, press_pos, origin)
                {
                    if self.wire_armed_port.is_some() || self.rel_pick.is_some() {
                        // Let primary click release complete 2-click port/relationship wiring.
                    } else if shift_held || rel_tool_kw.is_some() {
                        let world_pos = self.screen_to_world(press_pos, origin);
                        self.mode = InteractionMode::WireDraft(WireDraft {
                            source: src_port,
                            current_world: world_pos,
                            hovered_target: None,
                            rel_keyword: rel_tool_kw,
                        });
                    } else {
                        let node_key = src_port.node_path.canonical_key();
                        if let Some(pnode) = layout.nodes.get(&node_key) {
                            self.clear_selection();
                            self.selected_port =
                                Some((node_key.clone(), src_port.port_name.clone()));
                            self.mode = InteractionMode::PortDrag(PortDragState {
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
                    self.hit_test_selected_edge_anchor(layout, press_pos, origin)
                {
                    self.mode = InteractionMode::EdgeAnchorDrag(EdgeAnchorDragState {
                        canonical_key,
                        is_source,
                        node_rect,
                        press_screen: press_pos,
                        activated: false,
                    });
                } else if let Some(handle_src) =
                    self.hit_test_selection_handle(layout, press_pos, origin)
                {
                    let world_pos = self.screen_to_world(press_pos, origin);
                    self.mode = InteractionMode::HandleDrag(NodeHandleDrag {
                        source_path: handle_src.path.clone(),
                        source_label: handle_src.label.clone(),
                        source_shape: handle_src.shape,
                        start_world: world_pos,
                        current_world: world_pos,
                        hovered_target: None,
                    });
                } else if let Some((canonical_key, segment_index, is_horizontal, base_waypoints)) =
                    self.hit_test_selected_edge_segment(layout, press_pos, origin)
                {
                    self.mode = InteractionMode::EdgeDrag(EdgeDragState {
                        canonical_key,
                        segment_index,
                        is_horizontal,
                        base_waypoints,
                        press_screen: press_pos,
                        activated: false,
                    });
                } else if active_tool.is_none()
                    && self.rel_pick.is_none()
                    && self.wire_armed_port.is_none()
                {
                    if let Some(hit_node) = Self::hit_test_node_static(
                        self.pan,
                        self.zoom,
                        visible_nodes,
                        press_pos,
                        origin,
                    ) {
                        if !multi_mod {
                            let primary_key = hit_node.path.canonical_key();
                            let keep_multi = self.is_node_selected(&hit_node.path)
                                && self.multi_selection_count() > 1;
                            if keep_multi {
                                self.selected_nodes.insert(primary_key.clone());
                                self.selected = Some(hit_node.path.clone());
                            } else {
                                self.select_single_node(hit_node.path.clone());
                                *action = Some(CanvasAction::SelectNode {
                                    path: hit_node.path.clone(),
                                });
                            }
                            let dragged_keys = self.collect_dragged_keys(&primary_key, layout);
                            self.mode = InteractionMode::NodeDrag(NodeDragState {
                                primary_key,
                                dragged_keys,
                                press_screen: press_pos,
                                last_world: self.screen_to_world(press_pos, origin),
                                activated: false,
                                alignment_x: None,
                                alignment_y: None,
                            });
                        }
                    } else if multi_mod {
                        let start_world = self.screen_to_world(press_pos, origin);
                        self.mode = InteractionMode::BoxSelect(BoxSelectState {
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

        let pointer_interact = ui.input(|i| i.pointer.interact_pos());
        let pointer_world = pointer_interact.map(|p| self.screen_to_world(p, origin));
        let pan = self.pan;
        let zoom = self.zoom;

        match &self.mode {
            InteractionMode::NodeResize(rstate) => {
                let icon = match rstate.corner {
                    ResizeCorner::TopLeft | ResizeCorner::BottomRight => {
                        egui::CursorIcon::ResizeNwSe
                    }
                    ResizeCorner::TopRight | ResizeCorner::BottomLeft => {
                        egui::CursorIcon::ResizeNeSw
                    }
                };
                ui.ctx().set_cursor_icon(icon);
            }
            InteractionMode::PortDrag(d) if d.activated => {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            }
            InteractionMode::EdgeAnchorDrag(d) if d.activated => {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            }
            InteractionMode::EdgeDrag(ed) => {
                ui.ctx().set_cursor_icon(if ed.is_horizontal {
                    egui::CursorIcon::ResizeVertical
                } else {
                    egui::CursorIcon::ResizeHorizontal
                });
            }
            InteractionMode::BoxSelect(bsel) if bsel.activated => {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            }
            _ if response.hovered() => {
                if let Some(ptr) = ui.input(|i| i.pointer.hover_pos()) {
                    if let Some((_, corner)) = self.hit_test_resize_handle(layout, ptr, origin) {
                        let icon = match corner {
                            ResizeCorner::TopLeft | ResizeCorner::BottomRight => {
                                egui::CursorIcon::ResizeNwSe
                            }
                            ResizeCorner::TopRight | ResizeCorner::BottomLeft => {
                                egui::CursorIcon::ResizeNeSw
                            }
                        };
                        ui.ctx().set_cursor_icon(icon);
                    } else if self
                        .hit_test_selected_edge_anchor(layout, ptr, origin)
                        .is_some()
                        || Self::hit_test_port_static(pan, zoom, visible_nodes, ptr, origin)
                            .is_some()
                    {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                    } else if let Some((_, _, is_horiz, _)) =
                        self.hit_test_selected_edge_segment(layout, ptr, origin)
                    {
                        ui.ctx().set_cursor_icon(if is_horiz {
                            egui::CursorIcon::ResizeVertical
                        } else {
                            egui::CursorIcon::ResizeHorizontal
                        });
                    }
                }
            }
            _ => {}
        }

        const DRAG_DEADZONE_PX: f32 = 4.0;
        let released = response.drag_stopped() || ui.input(|i| i.pointer.any_released());
        let current_mode = std::mem::take(&mut self.mode);
        self.mode = match current_mode {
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
                    if !pdrag.activated
                        && screen_ptr.distance(pdrag.press_screen) >= DRAG_DEADZONE_PX
                    {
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
                        Self::hit_test_port_static(pan, zoom, visible_nodes, pointer, origin)
                            .filter(|target| {
                                !(target.node_path == draft.source.node_path
                                    && target.port_name == draft.source.port_name)
                            })
                            .map(|target| {
                                let compat = Self::port_wire_compatibility(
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
                        Self::hit_test_node_static(pan, zoom, visible_nodes, pointer, origin)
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
                    if !adrag.activated
                        && screen_ptr.distance(adrag.press_screen) >= DRAG_DEADZONE_PX
                    {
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
                    if !edrag.activated
                        && screen_ptr.distance(edrag.press_screen) >= DRAG_DEADZONE_PX
                    {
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
                    if !bsel.activated && screen_ptr.distance(bsel.press_screen) >= DRAG_DEADZONE_PX
                    {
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
                            self.clear_selection();
                        } else if let Some(ref prev_sel) = self.selected {
                            self.selected_nodes.insert(prev_sel.canonical_key());
                        }
                        let mut first_new: Option<InstancePath> = None;
                        for (key, node) in &layout.nodes {
                            let node_rect = Rect::from_min_size(
                                Pos2::new(node.rect.x, node.rect.y),
                                Vec2::new(node.rect.w, node.rect.h),
                            );
                            let hits = if self.is_container_node(node) {
                                box_rect.contains_rect(node_rect)
                            } else {
                                box_rect.intersects(node_rect)
                            };
                            if hits {
                                self.selected_nodes.insert(key.clone());
                                first_new = Some(node.path.clone());
                            }
                        }
                        if let Some(primary) = first_new {
                            self.selected = Some(primary.clone());
                            self.selected_port = None;
                            self.selected_edge = None;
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
                    self.pan += response.drag_delta();
                }
                other
            }
        };

        if response.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll.abs() > 0.1 {
                let factor = (1.0 + scroll * 0.0015).clamp(0.8, 1.25);
                if let Some(pointer) = ui.input(|i| i.pointer.hover_pos()) {
                    let world_before = self.screen_to_world(pointer, avail.min);
                    self.zoom = (self.zoom * factor).clamp(0.15, 3.5);
                    let screen_after = self.world_to_screen(world_before, avail.min);
                    self.pan += pointer - screen_after;
                } else {
                    self.zoom = (self.zoom * factor).clamp(0.15, 3.5);
                }
            }
        }
        (pointer_interact, pointer_world)
    }

    pub(super) fn handle_clicks_and_context_target(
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

    pub(super) fn apply_left_click_selection(
        &mut self,
        click_pos: Option<Pos2>,
        multi_mod: bool,
        layout: &LayoutOutput,
        hits: super::render::ClickHits,
        active_tool: &Option<&'static SysmlCatalogItem>,
        action: &mut Option<CanvasAction>,
    ) {
        let super::render::ClickHits {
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

pub(super) fn infer_unambiguous_link(
    src: NodeShape,
    dst: NodeShape,
    view_kind: ViewKind,
) -> Option<RelationshipKind> {
    if matches!(
        src,
        NodeShape::StartCircle
            | NodeShape::ForkJoinBar
            | NodeShape::MergeDiamond
            | NodeShape::ActionBox
    ) && matches!(
        dst,
        NodeShape::ActionBox
            | NodeShape::ForkJoinBar
            | NodeShape::MergeDiamond
            | NodeShape::DecideDiamond
            | NodeShape::DoneBullseye
            | NodeShape::TerminateCross
    ) && src != NodeShape::DecideDiamond
    {
        return Some(RelationshipKind::Succession);
    }
    if view_kind == ViewKind::StateTransition
        && matches!(src, NodeShape::StateBox | NodeShape::StartCircle)
        && matches!(dst, NodeShape::StateBox | NodeShape::DoneBullseye)
    {
        return Some(RelationshipKind::Transition);
    }
    if view_kind == ViewKind::ActionFlow
        && matches!(
            src,
            NodeShape::StartCircle
                | NodeShape::ActionBox
                | NodeShape::ForkJoinBar
                | NodeShape::MergeDiamond
        )
    {
        return Some(RelationshipKind::Succession);
    }
    if src == NodeShape::PartBlock && dst == NodeShape::RequirementCard {
        return Some(RelationshipKind::Satisfy);
    }
    if src == NodeShape::CaseOval && dst == NodeShape::RequirementCard {
        return Some(RelationshipKind::Verify);
    }
    None
}

fn shift_edge_segment_interior(
    base: &[Point2],
    seg_idx: usize,
    is_horizontal: bool,
    world_ptr: Pos2,
) -> Vec<Point2> {
    let n = base.len();
    if n < 2 || seg_idx + 1 >= n {
        return Vec::new();
    }
    let snap = |v: f32| (v / 4.0).round() * 4.0;
    let coord = if is_horizontal {
        snap(world_ptr.y)
    } else {
        snap(world_ptr.x)
    };
    let mut wps = base.to_vec();
    if seg_idx == 0 && n == 2 {
        let p0 = wps[0];
        let p1 = wps[1];
        wps = if is_horizontal {
            vec![
                p0,
                Point2 { x: p0.x, y: coord },
                Point2 { x: p1.x, y: coord },
                p1,
            ]
        } else {
            vec![
                p0,
                Point2 { x: coord, y: p0.y },
                Point2 { x: coord, y: p1.y },
                p1,
            ]
        };
    } else if seg_idx == 0 {
        let p0 = wps[0];
        if is_horizontal {
            wps[1].y = coord;
            wps.insert(1, Point2 { x: p0.x, y: coord });
        } else {
            wps[1].x = coord;
            wps.insert(1, Point2 { x: coord, y: p0.y });
        }
    } else if seg_idx + 1 == n - 1 {
        let last = wps[n - 1];
        if is_horizontal {
            wps[n - 2].y = coord;
            wps.insert(
                n - 1,
                Point2 {
                    x: last.x,
                    y: coord,
                },
            );
        } else {
            wps[n - 2].x = coord;
            wps.insert(
                n - 1,
                Point2 {
                    x: coord,
                    y: last.y,
                },
            );
        }
    } else if is_horizontal {
        wps[seg_idx].y = coord;
        wps[seg_idx + 1].y = coord;
    } else {
        wps[seg_idx].x = coord;
        wps[seg_idx + 1].x = coord;
    }

    let simplified = simplify_orthogonal_waypoints(wps);
    if simplified.len() > 2 {
        simplified[1..simplified.len() - 1].to_vec()
    } else {
        Vec::new()
    }
}
