use super::*;

pub(super) fn update(
    canvas: &mut DiagramCanvas,
    ui: &Ui,
    response: &egui::Response,
    layout: &LayoutOutput,
    visible_nodes: &[&PositionedNode],
    origin: Pos2,
) {
    let pan = canvas.pan;
    let zoom = canvas.zoom;

    match &canvas.mode {
        InteractionMode::NodeResize(rstate) => {
            let icon = match rstate.corner {
                ResizeCorner::TopLeft | ResizeCorner::BottomRight => egui::CursorIcon::ResizeNwSe,
                ResizeCorner::TopRight | ResizeCorner::BottomLeft => egui::CursorIcon::ResizeNeSw,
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
                if let Some((_, corner)) = canvas.hit_test_resize_handle(layout, ptr, origin) {
                    let icon = match corner {
                        ResizeCorner::TopLeft | ResizeCorner::BottomRight => {
                            egui::CursorIcon::ResizeNwSe
                        }
                        ResizeCorner::TopRight | ResizeCorner::BottomLeft => {
                            egui::CursorIcon::ResizeNeSw
                        }
                    };
                    ui.ctx().set_cursor_icon(icon);
                } else if canvas
                    .hit_test_selected_edge_anchor(layout, ptr, origin)
                    .is_some()
                    || DiagramCanvas::hit_test_port_static(pan, zoom, visible_nodes, ptr, origin)
                        .is_some()
                {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                } else if let Some((_, _, is_horiz, _)) =
                    canvas.hit_test_selected_edge_segment(layout, ptr, origin)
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
}
