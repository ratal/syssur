use super::*;

impl DiagramCanvas {
    pub(super) fn paint_control_node(&self, ctx: &NodePaintCtx<'_>) {
        let NodePaintCtx {
            painter,
            node,
            rect,
            lod,
            selected,
            direction,
            palette,
            ..
        } = *ctx;
        let sel_stroke = palette.accent;
        let ctrl = ShapePalette::from_theme(palette).control;
        let ink = ctrl.ink;
        let label_col = ctrl.label;
        let node_fill = ctrl.fill;
        match node.shape {
            NodeShape::StartCircle => {
                let r = (rect.width().min(rect.height()) * 0.42).max(6.0);
                let c = rect.center();
                painter.circle_filled(c, r, ink);
                if selected {
                    painter.circle_stroke(c, r + 3.0, Stroke::new(2.0, sel_stroke));
                }
            }
            NodeShape::DoneBullseye => {
                let r = (rect.width().min(rect.height()) * 0.44).max(7.0);
                let c = rect.center();
                painter.circle_stroke(
                    c,
                    r,
                    Stroke::new(2.0, if selected { sel_stroke } else { ink }),
                );
                painter.circle_filled(c, r * 0.56, ink);
            }
            NodeShape::ForkJoinBar => {
                let bar = if direction == LayoutDirection::TopToBottom {
                    Rect::from_center_size(
                        rect.center(),
                        Vec2::new(rect.width(), (7.0 * self.zoom).clamp(4.0, 10.0)),
                    )
                } else {
                    Rect::from_center_size(
                        rect.center(),
                        Vec2::new((7.0 * self.zoom).clamp(4.0, 10.0), rect.height()),
                    )
                };
                painter.rect_filled(bar, 2.0, ink);
                if selected {
                    painter.rect_stroke(
                        bar.expand(2.5),
                        2.0,
                        Stroke::new(1.8, sel_stroke),
                        StrokeKind::Outside,
                    );
                }
                if lod == RenderLod::Micro {
                    painter.text(
                        bar.right_center() + Vec2::new(6.0, 0.0),
                        Align2::LEFT_CENTER,
                        &node.label,
                        FontId::monospace((10.5 * self.zoom).clamp(8.5, 13.0)),
                        label_col,
                    );
                }
            }
            NodeShape::DecideDiamond | NodeShape::MergeDiamond => {
                let c = rect.center();
                let rx = rect.width() * 0.48;
                let ry = rect.height() * 0.48;
                let pts = vec![
                    Pos2::new(c.x, c.y - ry),
                    Pos2::new(c.x + rx, c.y),
                    Pos2::new(c.x, c.y + ry),
                    Pos2::new(c.x - rx, c.y),
                ];
                let stroke = if selected {
                    Stroke::new(2.2, sel_stroke)
                } else {
                    Stroke::new(1.6, ink)
                };
                painter.add(egui::Shape::convex_polygon(pts, node_fill, stroke));
                if lod == RenderLod::Micro {
                    painter.text(
                        Pos2::new(c.x - rx - 6.0, c.y),
                        Align2::RIGHT_CENTER,
                        &node.label,
                        FontId::monospace((10.5 * self.zoom).clamp(8.5, 13.0)),
                        label_col,
                    );
                }
            }
            NodeShape::TerminateCross => {
                let r = (rect.width().min(rect.height()) * 0.44).max(7.0);
                let c = rect.center();
                let col = if selected { sel_stroke } else { ink };
                let stroke = Stroke::new(if selected { 2.2 } else { 1.7 }, col);
                painter.circle(c, r, node_fill, stroke);
                let d = r * std::f32::consts::FRAC_1_SQRT_2;
                painter.line_segment(
                    [Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)],
                    stroke,
                );
                painter.line_segment(
                    [Pos2::new(c.x + d, c.y - d), Pos2::new(c.x - d, c.y + d)],
                    stroke,
                );
            }

            _ => {}
        }
    }
}
