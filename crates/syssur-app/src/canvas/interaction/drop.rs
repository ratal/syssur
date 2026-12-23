use super::*;

impl DiagramCanvas {
    pub(in crate::canvas) fn handle_drag_and_drop(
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
}
