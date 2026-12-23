use super::*;

mod active;
mod cursor;
mod start;

struct PointerInteraction<'a, 'ctx> {
    interaction: &'a InteractionCtx<'ctx>,
    active_tool: &'a mut Option<&'static SysmlCatalogItem>,
    action: &'a mut Option<CanvasAction>,
}

struct ActivePointerInteraction<'a, 'ctx> {
    interaction: &'a InteractionCtx<'ctx>,
    active_tool: &'a mut Option<&'static SysmlCatalogItem>,
    action: &'a mut Option<CanvasAction>,
    pointer_interact: Option<Pos2>,
    pointer_world: Option<Pos2>,
}

impl DiagramCanvas {
    pub(in crate::canvas) fn handle_pointer_drag_and_zoom(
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
            ..
        } = *ictx;
        start::try_begin(
            self,
            ui,
            response,
            PointerInteraction {
                interaction: ictx,
                active_tool,
                action,
            },
        );

        let pointer_interact = ui.input(|i| i.pointer.interact_pos());
        let pointer_world = pointer_interact.map(|p| self.screen_to_world(p, origin));
        cursor::update(self, ui, response, layout, visible_nodes, origin);
        self.mode = active::update(
            self,
            ui,
            response,
            ActivePointerInteraction {
                interaction: ictx,
                active_tool,
                action,
                pointer_interact,
                pointer_world,
            },
        );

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
}

fn infer_unambiguous_link(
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
