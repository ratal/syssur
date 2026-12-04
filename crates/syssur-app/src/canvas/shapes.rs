use super::edges::paint_dashed_line;
use super::types::{InteractionMode, NodeMeta, RenderLod};
use super::DiagramCanvas;
use crate::views::sizing::{
    MAX_VISIBLE_BLOCK_ATTRS, PACKAGE_TAB_H, PART_ATTR_HEADER_H, PART_ATTR_ROW_H,
    PART_NAME_COMP_H, PART_NAME_COMP_SUB_H, PART_PARTS_DIV_PAD,
};
use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Stroke, StrokeKind, Vec2};
use syssur_layout::{LayoutDirection, NodeShape, PortSide, PositionedNode, PositionedPort};
use syssur_model::{FeatureOrigin, PortDirection};

impl DiagramCanvas {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_node(
        &self,
        painter: &egui::Painter,
        node: &PositionedNode,
        meta: Option<&NodeMeta>,
        rect: Rect,
        origin: Pos2,
        lod: RenderLod,
        selected: bool,
        is_container: bool,
        direction: LayoutDirection,
        paint_ports: bool,
    ) {
        let sel_stroke = Color32::from_rgb(96, 175, 255);
        match node.shape {
            NodeShape::StartCircle
            | NodeShape::DoneBullseye
            | NodeShape::ForkJoinBar
            | NodeShape::DecideDiamond
            | NodeShape::MergeDiamond
            | NodeShape::TerminateCross => {
                self.paint_control_node(painter, node, rect, lod, selected, direction, sel_stroke);
            }
            NodeShape::ActionBox => {
                self.paint_action_box(
                    painter,
                    node,
                    meta,
                    rect,
                    origin,
                    lod,
                    selected,
                    is_container,
                    paint_ports,
                    sel_stroke,
                );
            }
            NodeShape::StateBox => {
                self.paint_state_box(painter, node, meta, rect, lod, selected, is_container, sel_stroke);
            }
            NodeShape::RequirementCard | NodeShape::ConstraintCard => {
                self.paint_requirement_card(painter, node, meta, rect, lod, selected, sel_stroke);
            }
            NodeShape::CaseOval => {
                self.paint_case_oval(painter, node, meta, rect, lod, selected, sel_stroke);
            }
            NodeShape::ActorStickFigure => {
                self.paint_actor_stick_figure(painter, node, meta, rect, lod, selected, sel_stroke);
            }
            NodeShape::CommentNote => {
                self.paint_comment_note(painter, node, meta, rect, lod, selected, sel_stroke);
            }
            NodeShape::PackageFolder => {
                self.paint_package_folder(
                    painter,
                    node,
                    meta,
                    rect,
                    lod,
                    selected,
                    is_container,
                    sel_stroke,
                );
            }
            NodeShape::GenericElement => {
                self.paint_generic_element(
                    painter,
                    node,
                    meta,
                    rect,
                    lod,
                    selected,
                    is_container,
                    sel_stroke,
                );
            }
            NodeShape::Lifeline => {
                self.paint_lifeline(painter, node, meta, rect, origin, lod, selected, sel_stroke);
            }
            NodeShape::PartBlock => {
                self.paint_part_block(
                    painter,
                    node,
                    meta,
                    rect,
                    origin,
                    lod,
                    selected,
                    is_container,
                    paint_ports,
                    sel_stroke,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_control_node(
        &self,
        painter: &egui::Painter,
        node: &PositionedNode,
        rect: Rect,
        lod: RenderLod,
        selected: bool,
        direction: LayoutDirection,
        sel_stroke: Color32,
    ) {
        match node.shape {
            NodeShape::StartCircle => {
                let r = (rect.width().min(rect.height()) * 0.42).max(6.0);
                let c = rect.center();
                painter.circle_filled(c, r, Color32::from_rgb(230, 238, 248));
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
                    Stroke::new(2.0, if selected { sel_stroke } else { Color32::from_rgb(230, 238, 248) }),
                );
                painter.circle_filled(c, r * 0.56, Color32::from_rgb(230, 238, 248));
                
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
                painter.rect_filled(bar, 2.0, Color32::from_rgb(225, 234, 246));
                if selected {
                    painter.rect_stroke(bar.expand(2.5), 2.0, Stroke::new(1.8, sel_stroke), StrokeKind::Outside);
                }
                if lod == RenderLod::Micro {
                    painter.text(
                        bar.right_center() + Vec2::new(6.0, 0.0),
                        Align2::LEFT_CENTER,
                        &node.label,
                        FontId::monospace((10.5 * self.zoom).clamp(8.5, 13.0)),
                        Color32::from_gray(175),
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
                let fill = Color32::from_rgb(28, 34, 44);
                let stroke = if selected {
                    Stroke::new(2.2, sel_stroke)
                } else {
                    Stroke::new(1.6, Color32::from_rgb(195, 215, 240))
                };
                painter.add(egui::Shape::convex_polygon(pts, fill, stroke));
                if lod == RenderLod::Micro {
                    painter.text(
                        Pos2::new(c.x - rx - 6.0, c.y),
                        Align2::RIGHT_CENTER,
                        &node.label,
                        FontId::monospace((10.5 * self.zoom).clamp(8.5, 13.0)),
                        Color32::from_gray(180),
                    );
                }
            }
            NodeShape::TerminateCross => {
                let r = (rect.width().min(rect.height()) * 0.44).max(7.0);
                let c = rect.center();
                let col = if selected {
                    sel_stroke
                } else {
                    Color32::from_rgb(230, 238, 248)
                };
                let stroke = Stroke::new(if selected { 2.2 } else { 1.7 }, col);
                painter.circle(c, r, Color32::from_rgb(28, 34, 44), stroke);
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

    #[allow(clippy::too_many_arguments)]
    fn paint_action_box(
        &self,
        painter: &egui::Painter,
        node: &PositionedNode,
        meta: Option<&NodeMeta>,
        rect: Rect,
        origin: Pos2,
        lod: RenderLod,
        selected: bool,
        is_container: bool,
        paint_ports: bool,
        sel_stroke: Color32,
    ) {
                let is_def = meta.is_some_and(|m| m.is_def);
                let radius = if is_def {
                    CornerRadius::ZERO
                } else {
                    CornerRadius::same((14.0 * self.zoom).clamp(4.0, 18.0) as u8)
                };
                let fill = if is_container {
                    Color32::from_rgba_unmultiplied(28, 38, 48, 220)
                } else {
                    Color32::from_rgb(34, 52, 62)
                };
                let border = if selected {
                    sel_stroke
                } else {
                    Color32::from_rgb(92, 182, 178)
                };
                painter.rect_filled(rect, radius, fill);
                painter.rect_stroke(
                    rect,
                    radius,
                    Stroke::new(if selected { 2.2 } else { 1.4 }, border),
                    StrokeKind::Inside,
                );
                if lod != RenderLod::Macro {
                    let stereo = meta
                        .map(|m| m.stereotype.as_str())
                        .filter(|s| !s.is_empty())
                        .unwrap_or(if is_def { "«action def»" } else { "«action»" });
                    let type_suffix = meta
                        .and_then(|m| m.type_name.as_deref())
                        .map(|tn| format!(" : {tn}"))
                        .unwrap_or_default();
                    if is_container {
                        painter.text(
                            rect.left_top() + Vec2::new(10.0 * self.zoom, 7.0 * self.zoom),
                            Align2::LEFT_TOP,
                            format!("{stereo} {}{type_suffix}", node.label),
                            FontId::proportional((13.0 * self.zoom).clamp(9.5, 18.0)),
                            Color32::from_rgb(225, 244, 242),
                        );
                    } else {
                        painter.text(
                            Pos2::new(rect.center().x, rect.top() + 5.0 * self.zoom),
                            Align2::CENTER_TOP,
                            stereo,
                            FontId::proportional((10.5 * self.zoom).clamp(8.5, 13.0)),
                            Color32::from_rgb(130, 210, 206),
                        );
                        painter.text(
                            Pos2::new(rect.center().x, rect.top() + 19.0 * self.zoom),
                            Align2::CENTER_TOP,
                            format!("{}{type_suffix}", node.label),
                            FontId::proportional((13.0 * self.zoom).clamp(9.5, 18.0)),
                            Color32::from_rgb(225, 244, 242),
                        );
                        if lod == RenderLod::Micro {
                            if let Some(attrs) = meta.map(|m| m.attributes.as_slice()).filter(|a| !a.is_empty()) {
                                self.paint_meta_compartment(
                                    painter,
                                    rect,
                                    39.0,
                                    Color32::from_rgba_unmultiplied(130, 210, 206, 80),
                                    Color32::from_rgb(190, 232, 228),
                                    attrs,
                                );
                            }
                        }
                    }
                }
                if lod == RenderLod::Micro && paint_ports {
                    let nkey = node.path.canonical_key();
                    for port in &node.ports {
                        self.paint_port(painter, &nkey, port, origin);
                    }
                }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_state_box(
        &self,
        painter: &egui::Painter,
        node: &PositionedNode,
        meta: Option<&NodeMeta>,
        rect: Rect,
        lod: RenderLod,
        selected: bool,
        is_container: bool,
        sel_stroke: Color32,
    ) {
                let is_def = meta.is_some_and(|m| m.is_def);
                let radius = if is_def {
                    CornerRadius::ZERO
                } else {
                    CornerRadius::same((14.0 * self.zoom).clamp(5.0, 18.0) as u8)
                };
                let fill = if is_container {
                    Color32::from_rgba_unmultiplied(38, 30, 56, 220)
                } else {
                    Color32::from_rgb(48, 38, 70)
                };
                let border = if selected {
                    sel_stroke
                } else {
                    Color32::from_rgb(175, 135, 245)
                };
                painter.rect_filled(rect, radius, fill);
                painter.rect_stroke(
                    rect,
                    radius,
                    Stroke::new(if selected { 2.2 } else { 1.5 }, border),
                    StrokeKind::Inside,
                );
                if lod != RenderLod::Macro {
                    let stereo = meta
                        .map(|m| m.stereotype.as_str())
                        .filter(|s| !s.is_empty())
                        .unwrap_or(if is_def { "«state def»" } else { "«state»" });
                    painter.text(
                        Pos2::new(rect.center().x, rect.top() + 5.0 * self.zoom),
                        Align2::CENTER_TOP,
                        stereo,
                        FontId::proportional((10.5 * self.zoom).clamp(8.5, 13.0)),
                        Color32::from_rgb(200, 175, 250),
                    );
                    painter.text(
                        Pos2::new(rect.center().x, rect.top() + 19.0 * self.zoom),
                        Align2::CENTER_TOP,
                        &node.label,
                        FontId::proportional((13.0 * self.zoom).clamp(9.5, 18.0)),
                        Color32::from_rgb(235, 225, 255),
                    );
                    if stereo.contains("parallel") && is_container {
                        let sep_y = rect.top() + rect.height() * 0.55;
                        paint_dashed_line(
                            painter,
                            Pos2::new(rect.left() + 6.0 * self.zoom, sep_y),
                            Pos2::new(rect.right() - 6.0 * self.zoom, sep_y),
                            Stroke::new(1.1, Color32::from_rgba_unmultiplied(185, 150, 245, 140)),
                        );
                    }
                    if lod == RenderLod::Micro {
                        if let Some(attrs) = meta.map(|m| m.attributes.as_slice()).filter(|a| !a.is_empty()) {
                            self.paint_meta_compartment(
                                painter,
                                rect,
                                39.0,
                                Color32::from_rgba_unmultiplied(185, 150, 245, 90),
                                Color32::from_rgb(218, 200, 250),
                                attrs,
                            );
                        }
                    }
                }
    }

    fn paint_requirement_card(
        &self,
        painter: &egui::Painter,
        node: &PositionedNode,
        meta: Option<&NodeMeta>,
        rect: Rect,
        lod: RenderLod,
        selected: bool,
        sel_stroke: Color32,
    ) {
                let is_def = meta.is_some_and(|m| m.is_def);
                let radius = if is_def {
                    CornerRadius::ZERO
                } else {
                    CornerRadius::same((10.0 * self.zoom).clamp(4.0, 13.0) as u8)
                };
                let (fill, accent, default_stereo) = if node.shape == NodeShape::ConstraintCard {
                    (
                        Color32::from_rgb(36, 44, 40),
                        Color32::from_rgb(135, 215, 175),
                        if is_def {
                            "«constraint def»"
                        } else {
                            "«constraint»"
                        },
                    )
                } else {
                    (
                        Color32::from_rgb(46, 40, 30),
                        Color32::from_rgb(235, 185, 80),
                        if is_def {
                            "«requirement def»"
                        } else {
                            "«requirement»"
                        },
                    )
                };
                let stereo = meta
                    .map(|m| m.stereotype.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(default_stereo);
                painter.rect_filled(rect, radius, fill);
                painter.rect_stroke(
                    rect,
                    radius,
                    Stroke::new(
                        if selected { 2.2 } else { 1.4 },
                        if selected { sel_stroke } else { accent },
                    ),
                    StrokeKind::Inside,
                );
                if lod == RenderLod::Macro {
                    
                }
                let id_badge = meta
                    .and_then(|m| m.short_id.as_deref())
                    .map(|id| format!("<{id}> "))
                    .unwrap_or_default();
                let type_suffix = meta
                    .and_then(|m| m.type_name.as_deref())
                    .map(|tn| format!(" : {tn}"))
                    .unwrap_or_default();
                painter.text(
                    Pos2::new(rect.center().x, rect.top() + 5.0 * self.zoom),
                    Align2::CENTER_TOP,
                    stereo,
                    FontId::proportional((10.5 * self.zoom).clamp(8.5, 13.0)),
                    accent,
                );
                painter.text(
                    Pos2::new(rect.center().x, rect.top() + 19.0 * self.zoom),
                    Align2::CENTER_TOP,
                    format!("{id_badge}{}{type_suffix}", node.label),
                    FontId::proportional((13.0 * self.zoom).clamp(9.5, 18.0)),
                    Color32::from_gray(242),
                );
                if lod == RenderLod::Micro {
                    let attrs = meta.map(|m| m.attributes.as_slice()).unwrap_or(&[]);
                    let doc = meta.and_then(|m| m.doc.as_deref());
                    if !attrs.is_empty() || doc.is_some() {
                        let div_y = rect.top() + 37.0 * self.zoom;
                        painter.line_segment(
                            [Pos2::new(rect.left(), div_y), Pos2::new(rect.right(), div_y)],
                            Stroke::new(1.0, Color32::from_rgba_unmultiplied(180, 180, 180, 65)),
                        );
                        let mut y_off = 41.0 * self.zoom;
                        let attr_font = FontId::monospace((10.5 * self.zoom).clamp(8.0, 13.5));
                        let attr_col = Color32::from_rgb(205, 222, 240);
                        for attr in attrs {
                            painter.text(
                                rect.left_top() + Vec2::new(8.0 * self.zoom, y_off),
                                Align2::LEFT_TOP,
                                attr,
                                attr_font.clone(),
                                attr_col,
                            );
                            y_off += 14.5 * self.zoom;
                        }
                        if let Some(doc_text) = doc {
                            if !attrs.is_empty() {
                                y_off += 2.0 * self.zoom;
                                let sep_y = rect.top() + y_off;
                                painter.line_segment(
                                    [Pos2::new(rect.left(), sep_y), Pos2::new(rect.right(), sep_y)],
                                    Stroke::new(
                                        0.8,
                                        Color32::from_rgba_unmultiplied(180, 180, 180, 45),
                                    ),
                                );
                                y_off += 4.0 * self.zoom;
                            }
                            let font_id =
                                FontId::proportional((11.0 * self.zoom).clamp(8.5, 14.0));
                            let wrap_w = (rect.width() - 16.0 * self.zoom).max(40.0);
                            let galley = painter.layout(
                                doc_text.to_string(),
                                font_id,
                                Color32::from_gray(195),
                                wrap_w,
                            );
                            painter.galley(
                                rect.left_top() + Vec2::new(8.0 * self.zoom, y_off),
                                galley,
                                Color32::from_gray(195),
                            );
                        }
                    }
                }
                self.paint_node_badges(painter, meta, rect, lod);
    }

    fn paint_case_oval(
        &self,
        painter: &egui::Painter,
        node: &PositionedNode,
        meta: Option<&NodeMeta>,
        rect: Rect,
        lod: RenderLod,
        selected: bool,
        sel_stroke: Color32,
    ) {
        let is_def = meta.is_some_and(|m| m.is_def);
        let radius = if is_def {
            CornerRadius::ZERO
        } else {
            CornerRadius::same((11.0 * self.zoom).clamp(4.0, 14.0) as u8)
        };
        let border_col = if selected {
            sel_stroke
        } else {
            Color32::from_rgb(145, 185, 245)
        };
        painter.rect_filled(rect, radius, Color32::from_rgb(38, 44, 62));
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(if selected { 2.2 } else { 1.4 }, border_col),
            StrokeKind::Inside,
        );
        if lod != RenderLod::Macro {
            let text_painter = if rect.width() > 6.0 && rect.height() > 6.0 {
                painter.with_clip_rect(rect.shrink(3.0))
            } else {
                painter.clone()
            };
            let stereo = meta
                .map(|m| m.stereotype.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("«case»");
            text_painter.text(
                rect.center_top() + Vec2::new(0.0, 5.0 * self.zoom),
                Align2::CENTER_TOP,
                stereo,
                FontId::proportional((10.5 * self.zoom).clamp(8.5, 12.5)),
                Color32::from_rgb(145, 185, 245),
            );
            let title = match (
                meta.and_then(|m| m.type_name.as_deref()),
                meta.and_then(|m| m.specializes.as_deref()),
            ) {
                (Some(tn), _) => format!("{} : {tn}", node.label),
                (None, Some(sp)) => format!("{} :> {sp}", node.label),
                (None, None) => node.label.clone(),
            };
            text_painter.text(
                Pos2::new(rect.center().x, rect.top() + 19.0 * self.zoom),
                Align2::CENTER_TOP,
                title,
                FontId::proportional((13.0 * self.zoom).clamp(9.5, 17.0)),
                Color32::from_gray(240),
            );
            if lod == RenderLod::Micro {
                if let Some(doc_text) = meta.and_then(|m| m.doc.as_deref()) {
                    let div_y = (rect.top() + 37.0 * self.zoom).min(rect.bottom() - 4.0);
                    painter.line_segment(
                        [Pos2::new(rect.left(), div_y), Pos2::new(rect.right(), div_y)],
                        Stroke::new(1.0, Color32::from_rgba_unmultiplied(180, 180, 180, 65)),
                    );
                    text_painter.text(
                        Pos2::new(rect.center().x, div_y + 3.0 * self.zoom),
                        Align2::CENTER_TOP,
                        "objective",
                        FontId::proportional((10.5 * self.zoom).clamp(8.5, 13.0)),
                        Color32::from_gray(165),
                    );
                    let wrap_w = (rect.width() - 16.0 * self.zoom).max(40.0);
                    let galley = text_painter.layout(
                        doc_text.to_string(),
                        FontId::proportional((11.0 * self.zoom).clamp(8.5, 14.0)),
                        Color32::from_gray(195),
                        wrap_w,
                    );
                    text_painter.galley(
                        Pos2::new(rect.left() + 8.0 * self.zoom, div_y + 18.0 * self.zoom),
                        galley,
                        Color32::from_gray(195),
                    );
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_actor_stick_figure(
        &self,
        painter: &egui::Painter,
        node: &PositionedNode,
        meta: Option<&NodeMeta>,
        rect: Rect,
        lod: RenderLod,
        selected: bool,
        sel_stroke: Color32,
    ) {
        let col = if selected {
            sel_stroke
        } else {
            Color32::from_rgb(175, 205, 245)
        };
        if selected {
            painter.rect_stroke(
                rect,
                CornerRadius::same(6),
                Stroke::new(1.4, sel_stroke),
                StrokeKind::Inside,
            );
        }
        let fig_h = (rect.height() - 22.0 * self.zoom).clamp(18.0, 52.0);
        let cx = rect.center().x;
        let top_y = rect.top() + 4.0 * self.zoom;
        let head_r = (fig_h * 0.17).clamp(3.0, 8.0);
        let head_c = Pos2::new(cx, top_y + head_r);
        let neck_y = head_c.y + head_r;
        let shoulder_y = neck_y + fig_h * 0.14;
        let hip_y = neck_y + fig_h * 0.48;
        let foot_y = top_y + fig_h;
        let arm_span = head_r * 1.9;
        let leg_span = head_r * 1.5;
        let stroke = Stroke::new(if selected { 2.2 } else { 1.6 }, col);

        painter.circle_stroke(head_c, head_r, stroke);
        painter.line_segment([Pos2::new(cx, neck_y), Pos2::new(cx, hip_y)], stroke);
        painter.line_segment(
            [Pos2::new(cx - arm_span, shoulder_y), Pos2::new(cx + arm_span, shoulder_y)],
            stroke,
        );
        painter.line_segment([Pos2::new(cx, hip_y), Pos2::new(cx - leg_span, foot_y)], stroke);
        painter.line_segment([Pos2::new(cx, hip_y), Pos2::new(cx + leg_span, foot_y)], stroke);

        if lod != RenderLod::Macro {
            let title = match (
                meta.and_then(|m| m.type_name.as_deref()),
                meta.and_then(|m| m.specializes.as_deref()),
            ) {
                (Some(tn), _) => format!("{} : {tn}", node.label),
                (None, Some(sp)) => format!("{} :> {sp}", node.label),
                (None, None) => node.label.clone(),
            };
            painter.text(
                Pos2::new(cx, foot_y + 4.0 * self.zoom),
                Align2::CENTER_TOP,
                title,
                FontId::proportional((12.0 * self.zoom).clamp(9.0, 16.0)),
                Color32::from_gray(238),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_comment_note(
        &self,
        painter: &egui::Painter,
        node: &PositionedNode,
        meta: Option<&NodeMeta>,
        rect: Rect,
        lod: RenderLod,
        selected: bool,
        sel_stroke: Color32,
    ) {
        let fold = (12.0 * self.zoom)
            .clamp(6.0, 18.0)
            .min(rect.width() * 0.25)
            .min(rect.height() * 0.35);
        let fill = Color32::from_rgb(44, 42, 34);
        let ear_fill = Color32::from_rgb(62, 58, 45);
        let accent = Color32::from_rgb(220, 198, 128);
        let border_col = if selected { sel_stroke } else { accent };
        let stroke = Stroke::new(if selected { 2.2 } else { 1.3 }, border_col);

        let tl = rect.left_top();
        let tr_fold_top = Pos2::new(rect.right() - fold, rect.top());
        let tr_fold_side = Pos2::new(rect.right(), rect.top() + fold);
        let br = rect.right_bottom();
        let bl = rect.left_bottom();
        let fold_corner = Pos2::new(rect.right() - fold, rect.top() + fold);

        painter.add(egui::Shape::convex_polygon(
            vec![tl, tr_fold_top, tr_fold_side, br, bl],
            fill,
            stroke,
        ));
        painter.add(egui::Shape::convex_polygon(
            vec![tr_fold_top, tr_fold_side, fold_corner],
            ear_fill,
            Stroke::new(1.0, border_col),
        ));

        if lod == RenderLod::Macro {
            return;
        }
        let text_painter = if rect.width() > 6.0 && rect.height() > 6.0 {
            painter.with_clip_rect(rect.shrink(3.0))
        } else {
            painter.clone()
        };

        let mut y = rect.top() + 5.0 * self.zoom;
        let header_cx = (rect.left() + (rect.right() - fold)) * 0.5;
        let stereo = meta.map(|m| m.stereotype.as_str()).unwrap_or("");
        if !stereo.is_empty() {
            text_painter.text(
                Pos2::new(header_cx, y),
                Align2::CENTER_TOP,
                stereo,
                FontId::proportional((10.5 * self.zoom).clamp(8.5, 13.0)),
                accent,
            );
            y += 14.0 * self.zoom;
        }
        if !node.label.is_empty() {
            text_painter.text(
                Pos2::new(header_cx, y),
                Align2::CENTER_TOP,
                &node.label,
                FontId::proportional((12.0 * self.zoom).clamp(9.0, 16.0)),
                Color32::from_gray(238),
            );
            y += 15.0 * self.zoom;
        }

        let x_left = rect.left() + 8.0 * self.zoom;
        if let Some(m) = meta {
            for attr in &m.attributes {
                text_painter.text(
                    Pos2::new(x_left, y),
                    Align2::LEFT_TOP,
                    attr,
                    FontId::monospace((10.5 * self.zoom).clamp(8.0, 13.5)),
                    Color32::from_rgb(185, 215, 235),
                );
                y += 14.5 * self.zoom;
            }
            if let Some(ref body) = m.doc {
                let wrap_w = (rect.width() - 16.0 * self.zoom - if y < rect.top() + fold { fold } else { 0.0 }).max(40.0);
                let galley = text_painter.layout(
                    body.clone(),
                    FontId::proportional((11.5 * self.zoom).clamp(8.5, 14.5)),
                    Color32::from_gray(225),
                    wrap_w,
                );
                text_painter.galley(Pos2::new(x_left, y), galley, Color32::from_gray(225));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_package_folder(
        &self,
        painter: &egui::Painter,
        node: &PositionedNode,
        meta: Option<&NodeMeta>,
        rect: Rect,
        lod: RenderLod,
        selected: bool,
        is_container: bool,
        sel_stroke: Color32,
    ) {
        let attrs = meta.map(|m| m.attributes.as_slice()).unwrap_or(&[]);
        let pkg_stereo = meta.map(|m| m.stereotype.as_str()).unwrap_or("«package»");
        let is_lib = pkg_stereo.contains("library");
        let has_tab_name = is_container
            || is_lib
            || !attrs.is_empty()
            || meta.is_some_and(|m| m.doc.is_some());
        let is_imported = meta.is_some_and(|m| m.stereotype.contains("import"));

        let tab_h = if has_tab_name {
            (PACKAGE_TAB_H * self.zoom).min(rect.height() * 0.35)
        } else {
            (16.0 * self.zoom).min(rect.height() * 0.30)
        };
        let desired_tab_w = if has_tab_name {
            (node.label.chars().count() as f32 * 7.8 + 20.0) * self.zoom
        } else {
            rect.width() * 0.42
        };
        let min_tab_w = (rect.width() * 0.32).min(rect.width());
        let max_tab_w = (rect.width() * 0.88).max(min_tab_w);
        let tab_w = desired_tab_w.clamp(min_tab_w.max(36.0 * self.zoom).min(rect.width()), max_tab_w);

        let tab_rect = Rect::from_min_max(
            rect.left_top(),
            Pos2::new((rect.left() + tab_w).min(rect.right()), rect.top() + tab_h),
        );
        let body_rect = Rect::from_min_max(
            Pos2::new(rect.left(), rect.top() + tab_h),
            rect.right_bottom(),
        );

        let border_col = if selected {
            sel_stroke
        } else if pkg_stereo.contains("standard") {
            Color32::from_rgb(156, 164, 172)
        } else if is_lib {
            Color32::from_rgb(148, 154, 164)
        } else {
            Color32::from_rgb(138, 144, 152)
        };
        let stroke = Stroke::new(if selected { 2.2 } else { 1.3 }, border_col);
        let body_fill = if is_container {
            Color32::from_rgba_unmultiplied(44, 47, 52, 185)
        } else if is_lib {
            Color32::from_rgb(50, 53, 60)
        } else {
            Color32::from_rgb(48, 51, 56)
        };
        let tab_fill = if is_lib {
            Color32::from_rgb(66, 70, 78)
        } else {
            Color32::from_rgb(62, 66, 72)
        };

        painter.rect_filled(tab_rect, CornerRadius::ZERO, tab_fill);
        painter.rect_filled(body_rect, CornerRadius::ZERO, body_fill);
        if is_imported {
            for r in [tab_rect, body_rect] {
                paint_dashed_line(painter, r.left_top(), r.right_top(), stroke);
                paint_dashed_line(painter, r.right_top(), r.right_bottom(), stroke);
                paint_dashed_line(painter, r.right_bottom(), r.left_bottom(), stroke);
                paint_dashed_line(painter, r.left_bottom(), r.left_top(), stroke);
            }
        } else {
            painter.rect_stroke(tab_rect, CornerRadius::ZERO, stroke, StrokeKind::Inside);
            painter.rect_stroke(body_rect, CornerRadius::ZERO, stroke, StrokeKind::Inside);
        }

        if lod == RenderLod::Macro {
            return;
        }
        let text_color = Color32::from_gray(238);
        if has_tab_name {
            let tab_clip = if tab_rect.width() > 6.0 && tab_rect.height() > 6.0 {
                painter.with_clip_rect(tab_rect.shrink(2.0))
            } else {
                painter.clone()
            };
            tab_clip.text(
                tab_rect.center(),
                Align2::CENTER_CENTER,
                &node.label,
                FontId::proportional((12.5 * self.zoom).clamp(9.0, 17.0)),
                text_color,
            );
            if is_lib {
                let lib_clip = painter.with_clip_rect(body_rect.shrink(2.0));
                lib_clip.text(
                    Pos2::new(body_rect.center().x, body_rect.top() + 4.0 * self.zoom),
                    Align2::CENTER_TOP,
                    pkg_stereo,
                    FontId::proportional((10.5 * self.zoom).clamp(8.5, 12.5)),
                    border_col,
                );
            }
            if !is_container && lod == RenderLod::Micro && !attrs.is_empty() {
                let body_clip = painter.with_clip_rect(body_rect.shrink(3.0));
                let mut y = body_rect.top() + if is_lib { 20.0 } else { 5.0 } * self.zoom;
                body_clip.text(
                    Pos2::new(body_rect.center().x, y),
                    Align2::CENTER_TOP,
                    "members",
                    FontId::proportional((10.5 * self.zoom).clamp(8.5, 13.0)),
                    Color32::from_gray(175),
                );
                y += 16.0 * self.zoom;
                for m in attrs.iter().take(8) {
                    body_clip.text(
                        Pos2::new(body_rect.left() + 8.0 * self.zoom, y),
                        Align2::LEFT_TOP,
                        m,
                        FontId::monospace((10.5 * self.zoom).clamp(8.0, 13.5)),
                        Color32::from_rgb(205, 222, 240),
                    );
                    y += 15.0 * self.zoom;
                }
            }
        } else {
            let body_clip = if body_rect.width() > 6.0 && body_rect.height() > 6.0 {
                painter.with_clip_rect(body_rect.shrink(3.0))
            } else {
                painter.clone()
            };
            body_clip.text(
                body_rect.center(),
                Align2::CENTER_CENTER,
                &node.label,
                FontId::proportional((13.0 * self.zoom).clamp(9.5, 18.0)),
                text_color,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_generic_element(
        &self,
        painter: &egui::Painter,
        node: &PositionedNode,
        meta: Option<&NodeMeta>,
        rect: Rect,
        lod: RenderLod,
        selected: bool,
        is_container: bool,
        sel_stroke: Color32,
    ) {
        let is_def = meta.is_some_and(|m| m.is_def);
        let radius = if is_def {
            CornerRadius::ZERO
        } else {
            CornerRadius::same((10.0 * self.zoom).clamp(4.0, 13.0) as u8)
        };
        let fill = if is_container {
            Color32::from_rgba_unmultiplied(28, 34, 44, 180)
        } else {
            Color32::from_rgb(35, 39, 48)
        };
        painter.rect_filled(rect, radius, fill);
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(
                if selected { 2.2 } else { 1.2 },
                if selected {
                    sel_stroke
                } else {
                    Color32::from_rgb(125, 140, 165)
                },
            ),
            StrokeKind::Inside,
        );
        if lod != RenderLod::Macro {
            let stereo = meta
                .map(|m| m.stereotype.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("«element»");
            let title = match (
                meta.and_then(|m| m.type_name.as_deref()),
                meta.and_then(|m| m.specializes.as_deref()),
            ) {
                (Some(tn), _) => format!("{} : {tn}", node.label),
                (None, Some(sp)) => format!("{} :> {sp}", node.label),
                (None, None) => node.label.clone(),
            };
            if is_container {
                painter.text(
                    rect.left_top() + Vec2::new(10.0 * self.zoom, 7.0 * self.zoom),
                    Align2::LEFT_TOP,
                    format!("{stereo} {title}"),
                    FontId::proportional((13.0 * self.zoom).clamp(9.5, 18.0)),
                    Color32::from_rgb(220, 232, 248),
                );
            } else {
                painter.text(
                    Pos2::new(rect.center().x, rect.top() + 5.0 * self.zoom),
                    Align2::CENTER_TOP,
                    stereo,
                    FontId::proportional((10.5 * self.zoom).clamp(8.5, 12.5)),
                    Color32::from_rgb(160, 185, 220),
                );
                painter.text(
                    Pos2::new(rect.center().x, rect.top() + 19.0 * self.zoom),
                    Align2::CENTER_TOP,
                    title,
                    FontId::proportional((13.0 * self.zoom).clamp(9.5, 17.0)),
                    Color32::from_gray(236),
                );
                if lod == RenderLod::Micro {
                    if let Some(attrs) = meta.map(|m| m.attributes.as_slice()).filter(|a| !a.is_empty()) {
                        self.paint_meta_compartment(
                            painter,
                            rect,
                            39.0,
                            Color32::from_rgba_unmultiplied(160, 185, 220, 80),
                            Color32::from_rgb(198, 212, 232),
                            attrs,
                        );
                    }
                }
            }
            self.paint_node_badges(painter, meta, rect, lod);
        }
    }

    fn paint_meta_compartment(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        top_offset: f32,
        divider_col: Color32,
        text_col: Color32,
        attrs: &[String],
    ) {
        let mut y = rect.top() + top_offset * self.zoom;
        if y + 10.0 * self.zoom > rect.bottom() {
            return;
        }
        painter.line_segment(
            [Pos2::new(rect.left() + 1.0, y), Pos2::new(rect.right() - 1.0, y)],
            Stroke::new(1.0, divider_col),
        );
        y += 5.0 * self.zoom;
        let row_h = 14.5 * self.zoom;
        let sec_h = 12.5 * self.zoom;
        let font = FontId::proportional((10.5 * self.zoom).clamp(8.0, 13.0));
        let sec_font = FontId::proportional((9.5 * self.zoom).clamp(7.5, 11.5));
        let max_show = 18usize;
        for (idx, item) in attrs.iter().take(max_show).enumerate() {
            if let Some(sec_name) = item.strip_prefix("## ") {
                if idx > 0 {
                    if y + 4.0 * self.zoom > rect.bottom() {
                        break;
                    }
                    painter.line_segment(
                        [Pos2::new(rect.left() + 1.0, y), Pos2::new(rect.right() - 1.0, y)],
                        Stroke::new(1.0, divider_col),
                    );
                    y += 3.0 * self.zoom;
                }
                if y + sec_h > rect.bottom() {
                    break;
                }
                painter.text(
                    Pos2::new(rect.center().x, y),
                    Align2::CENTER_TOP,
                    sec_name,
                    sec_font.clone(),
                    Color32::from_rgb(165, 185, 210),
                );
                y += sec_h;
                continue;
            }
            if y + row_h > rect.bottom() {
                break;
            }
            painter.text(
                Pos2::new(rect.left() + 8.0 * self.zoom, y),
                Align2::LEFT_TOP,
                item,
                font.clone(),
                text_col,
            );
            y += row_h;
        }
        if attrs.len() > max_show && y + row_h <= rect.bottom() {
            painter.text(
                Pos2::new(rect.left() + 8.0 * self.zoom, y),
                Align2::LEFT_TOP,
                format!("+{} more", attrs.len() - max_show),
                font,
                Color32::from_gray(170),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_lifeline(
        &self,
        painter: &egui::Painter,
        node: &PositionedNode,
        meta: Option<&NodeMeta>,
        rect: Rect,
        origin: Pos2,
        lod: RenderLod,
        selected: bool,
        sel_stroke: Color32,
    ) {
        let header_h = (44.0 * self.zoom).min(rect.height());
        let header_rect = Rect::from_min_size(rect.min, Vec2::new(rect.width(), header_h));
        let radius = CornerRadius::same((8.0 * self.zoom).clamp(3.0, 12.0) as u8);
        let border_col = if selected {
            sel_stroke
        } else {
            Color32::from_rgb(100, 145, 190)
        };
        painter.rect_filled(header_rect, radius, Color32::from_rgb(36, 44, 58));
        painter.rect_stroke(
            header_rect,
            radius,
            Stroke::new(if selected { 2.2 } else { 1.4 }, border_col),
            StrokeKind::Inside,
        );

        let cx = rect.center().x;
        if rect.bottom() > header_rect.bottom() + 2.0 {
            paint_dashed_line(
                painter,
                Pos2::new(cx, header_rect.bottom()),
                Pos2::new(cx, rect.bottom()),
                Stroke::new(1.3, Color32::from_rgb(105, 125, 155)),
            );
        }

        if lod != RenderLod::Macro {
            let text_painter = if header_rect.width() > 6.0 && header_rect.height() > 6.0 {
                painter.with_clip_rect(header_rect.shrink(2.0))
            } else {
                painter.clone()
            };
            let stereo = meta
                .map(|m| m.stereotype.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("«part»");
            text_painter.text(
                Pos2::new(cx, header_rect.top() + 5.0 * self.zoom),
                Align2::CENTER_TOP,
                stereo,
                FontId::proportional((10.5 * self.zoom).clamp(8.5, 13.0)),
                Color32::from_rgb(175, 205, 195),
            );
            let title = match (
                meta.and_then(|m| m.type_name.as_deref()),
                meta.and_then(|m| m.specializes.as_deref()),
            ) {
                (Some(tn), _) => format!("{} : {tn}", node.label),
                (None, Some(sp)) => format!("{} :> {sp}", node.label),
                (None, None) => node.label.clone(),
            };
            text_painter.text(
                Pos2::new(cx, header_rect.top() + 19.0 * self.zoom),
                Align2::CENTER_TOP,
                title,
                FontId::proportional((13.0 * self.zoom).clamp(9.5, 17.5)),
                Color32::from_gray(242),
            );
        }

        if lod == RenderLod::Micro {
            let dot_r = (3.5 * self.zoom).clamp(2.4, 5.0);
            for port in &node.ports {
                let p = self.world_to_screen(Pos2::new(port.anchor.x, port.anchor.y), origin);
                painter.circle_filled(p, dot_r, Color32::from_rgb(130, 210, 245));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_part_block(
        &self,
        painter: &egui::Painter,
        node: &PositionedNode,
        meta: Option<&NodeMeta>,
        rect: Rect,
        origin: Pos2,
        lod: RenderLod,
        selected: bool,
        is_container: bool,
        paint_ports: bool,
        sel_stroke: Color32,
    ) {
        // SysML v2 Table 4 PartBlock rendering:
        // Sharp square corners for definitions (`part def`), rounded corners for usages (`part`).
        let is_def = meta.is_some_and(|m| m.is_def);
        let origin_kind = meta.map(|m| &m.origin);
        let is_inherited = matches!(origin_kind, Some(FeatureOrigin::Inherited(_)));

        let fill = match (is_def, is_container, is_inherited) {
            (true, true, _) => Color32::from_rgba_unmultiplied(24, 42, 68, 220),
            (true, false, true) => Color32::from_rgb(24, 38, 60),
            (true, false, false) => Color32::from_rgb(28, 48, 78),
            (false, true, _) => Color32::from_rgba_unmultiplied(22, 50, 38, 220),
            (false, false, true) => Color32::from_rgb(22, 44, 34),
            (false, false, false) => Color32::from_rgb(26, 56, 42),
        };
        let border_color = if selected {
            sel_stroke
        } else if matches!(origin_kind, Some(FeatureOrigin::Redefined(_))) {
            Color32::from_rgb(235, 170, 75)
        } else if is_def {
            Color32::from_rgb(88, 152, 232)
        } else {
            Color32::from_rgb(82, 186, 128)
        };

        let radius = if is_def {
            CornerRadius::ZERO
        } else {
            CornerRadius::same((11.0 * self.zoom).clamp(4.0, 14.0) as u8)
        };
        painter.rect_filled(rect, radius, fill);
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(if selected { 2.2 } else { 1.3 }, border_color),
            StrokeKind::Inside,
        );

        if lod == RenderLod::Macro {
            return;
        }

        let text_painter = if rect.width() > 6.0 && rect.height() > 6.0 {
            painter.with_clip_rect(rect.shrink(2.0))
        } else {
            painter.clone()
        };

        // Line 1: Centered SysML v2 stereotype guillemets («part def», «abstract part def», «part», ...)
        let stereo = meta
            .map(|m| m.stereotype.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(if is_def { "«part def»" } else { "«part»" });
        let stereo_color = if is_def {
            Color32::from_rgb(135, 195, 255)
        } else {
            Color32::from_rgb(132, 222, 168)
        };
        text_painter.text(
            Pos2::new(rect.center().x, rect.top() + 5.0 * self.zoom),
            Align2::CENTER_TOP,
            stereo,
            FontId::proportional((10.5 * self.zoom).clamp(8.5, 13.0)),
            stereo_color,
        );

        // Line 2: Centered Name Compartment header (<shortId> ^name : Type [mult] or Name :> Super)
        let short_badge = meta
            .and_then(|m| m.short_id.as_deref())
            .map(|s| format!("<{s}> "))
            .unwrap_or_default();
        let inh_prefix = if is_inherited { "^" } else { "" };
        let type_or_spec = if is_def {
            meta.and_then(|m| m.specializes.as_deref())
                .map(|sp| format!(" :> {sp}"))
                .unwrap_or_default()
        } else {
            meta.and_then(|m| m.type_name.as_deref())
                .map(|tn| format!(" : {tn}"))
                .unwrap_or_default()
        };
        let mult_suffix = meta
            .and_then(|m| m.multiplicity)
            .map(|m| format!(" [{m}]"))
            .unwrap_or_default();
        let header_line = format!(
            "{short_badge}{inh_prefix}{}{type_or_spec}{mult_suffix}",
            node.label
        );
        let header_color = if is_inherited {
            Color32::from_gray(175)
        } else {
            Color32::from_gray(242)
        };
        text_painter.text(
            Pos2::new(rect.center().x, rect.top() + 19.0 * self.zoom),
            Align2::CENTER_TOP,
            header_line,
            FontId::proportional((13.5 * self.zoom).clamp(10.0, 19.0)),
            header_color,
        );

        // Line 3 (optional): Subsets / Redefines subtitle
        let origin_sub = match origin_kind {
            Some(FeatureOrigin::Subsetted(t)) => Some(format!("subsets {}", t.short_name())),
            Some(FeatureOrigin::Redefined(t)) => Some(format!("redefines {}", t.short_name())),
            _ => None,
        };
        if let Some(ref sub) = origin_sub {
            text_painter.text(
                Pos2::new(rect.center().x, rect.top() + 36.0 * self.zoom),
                Align2::CENTER_TOP,
                sub,
                FontId::proportional((10.5 * self.zoom).clamp(8.5, 13.0)),
                Color32::from_rgb(175, 200, 185),
            );
        }

        let name_comp_h = if origin_sub.is_some() {
            PART_NAME_COMP_SUB_H
        } else {
            PART_NAME_COMP_H
        };
        let attrs = meta.map(|m| m.attributes.as_slice()).unwrap_or(&[]);

        if lod == RenderLod::Micro {
            // Horizontal compartment divider separating Name Compartment from compartments below
            if is_container || !attrs.is_empty() {
                let div_y = (rect.top() + name_comp_h * self.zoom).min(rect.bottom() - 4.0);
                painter.line_segment(
                    [Pos2::new(rect.left(), div_y), Pos2::new(rect.right(), div_y)],
                    Stroke::new(1.0, border_color),
                );
            }

            if !attrs.is_empty() {
                let div_y = rect.top() + name_comp_h * self.zoom;
                text_painter.text(
                    Pos2::new(rect.center().x, div_y + 3.0 * self.zoom),
                    Align2::CENTER_TOP,
                    "attributes",
                    FontId::proportional((10.5 * self.zoom).clamp(8.5, 13.0)),
                    Color32::from_gray(165),
                );
                let mut y_off = div_y + PART_ATTR_HEADER_H * self.zoom;
                for attr in attrs.iter().take(MAX_VISIBLE_BLOCK_ATTRS) {
                    if y_off + 12.0 * self.zoom > rect.bottom() {
                        break;
                    }
                    let attr_col = if attr.starts_with('^') {
                        Color32::from_gray(155)
                    } else {
                        Color32::from_gray(205)
                    };
                    text_painter.text(
                        Pos2::new(rect.left() + 8.0 * self.zoom, y_off),
                        Align2::LEFT_TOP,
                        attr,
                        FontId::monospace((11.5 * self.zoom).clamp(8.5, 15.0)),
                        attr_col,
                    );
                    y_off += PART_ATTR_ROW_H * self.zoom;
                }
                if attrs.len() > MAX_VISIBLE_BLOCK_ATTRS && y_off + 12.0 * self.zoom <= rect.bottom()
                {
                    text_painter.text(
                        Pos2::new(rect.left() + 8.0 * self.zoom, y_off),
                        Align2::LEFT_TOP,
                        format!("… (+{} more)", attrs.len() - MAX_VISIBLE_BLOCK_ATTRS),
                        FontId::monospace((11.5 * self.zoom).clamp(8.5, 15.0)),
                        Color32::from_gray(145),
                    );
                    y_off += PART_ATTR_ROW_H * self.zoom;
                }
                if is_container {
                    let parts_div_y =
                        (y_off + PART_PARTS_DIV_PAD * self.zoom).min(rect.bottom() - 4.0);
                    painter.line_segment(
                        [
                            Pos2::new(rect.left(), parts_div_y),
                            Pos2::new(rect.right(), parts_div_y),
                        ],
                        Stroke::new(1.0, border_color),
                    );
                    text_painter.text(
                        Pos2::new(rect.center().x, parts_div_y + 3.0 * self.zoom),
                        Align2::CENTER_TOP,
                        "parts",
                        FontId::proportional((10.5 * self.zoom).clamp(8.5, 13.0)),
                        Color32::from_gray(165),
                    );
                }
            }
        }

        if lod == RenderLod::Micro && paint_ports {
            let nkey = node.path.canonical_key();
            for port in &node.ports {
                self.paint_port(painter, &nkey, port, origin);
            }
        }
        self.paint_node_badges(painter, meta, rect, lod);
    }

    fn paint_node_badges(
        &self,
        painter: &egui::Painter,
        meta: Option<&NodeMeta>,
        rect: Rect,
        lod: RenderLod,
    ) {
        if lod == RenderLod::Macro {
            return;
        }
        let Some(badges) = meta.map(|m| m.badges.as_slice()).filter(|b| !b.is_empty()) else {
            return;
        };
        let mut right_x = rect.right() - 4.0 * self.zoom;
        let top_y = rect.top() + 3.0 * self.zoom;
        let font = FontId::proportional((9.0 * self.zoom).clamp(7.5, 11.5));
        for (label, [r, g, b]) in badges.iter().take(3) {
            let pill_w = ((label.chars().count() as f32 * 5.6 + 8.0) * self.zoom).max(20.0);
            let pill_h = (13.0 * self.zoom).clamp(10.0, 17.0);
            let pill_left = right_x - pill_w;
            if pill_left < rect.left() + 4.0 {
                break;
            }
            let pill_rect =
                Rect::from_min_size(Pos2::new(pill_left, top_y), Vec2::new(pill_w, pill_h));
            let col = Color32::from_rgb(*r, *g, *b);
            let bg = Color32::from_rgba_unmultiplied(*r / 4, *g / 4, *b / 4, 225);
            painter.rect_filled(pill_rect, CornerRadius::same(4), bg);
            painter.rect_stroke(
                pill_rect,
                CornerRadius::same(4),
                Stroke::new(0.9, col),
                StrokeKind::Inside,
            );
            painter.text(
                pill_rect.center(),
                Align2::CENTER_CENTER,
                label,
                font.clone(),
                col,
            );
            right_x = pill_left - 3.0 * self.zoom;
        }
    }


    pub(super) fn paint_port(
        &self,
        painter: &egui::Painter,
        node_key: &str,
        port: &PositionedPort,
        origin: Pos2,
    ) {
        let p = self.world_to_screen(Pos2::new(port.anchor.x, port.anchor.y), origin);
        let sz = 6.0 * self.zoom.clamp(0.6, 1.5);
        let box_rect = Rect::from_center_size(p, Vec2::splat(sz * 2.0));
        let port_color = if port.is_conjugated {
            Color32::from_rgb(245, 165, 95)
        } else {
            Color32::from_rgb(110, 200, 245)
        };
        let is_active = matches!(&self.mode, InteractionMode::PortDrag(d) if d.node_key == node_key && d.port_name == port.name)
            || self
                .selected_port
                .as_ref()
                .is_some_and(|(nk, pn)| nk == node_key && pn == &port.name)
            || self
                .wire_armed_port
                .as_ref()
                .is_some_and(|(ep, _)| ep.node_path.canonical_key() == node_key && ep.port_name == port.name);
        painter.rect_filled(box_rect, 2.0, Color32::from_rgb(25, 30, 38));
        painter.rect_stroke(
            box_rect,
            2.0,
            Stroke::new(if is_active { 2.2 } else { 1.2 }, port_color),
            StrokeKind::Inside,
        );
        if is_active {
            painter.circle_stroke(p, sz * 1.8, Stroke::new(1.4, Color32::from_rgb(255, 235, 130)));
        }

        let eff = port.direction.effective_direction(port.is_conjugated);
        let inward = match port.side {
            PortSide::Top => Vec2::new(0.0, 1.0),
            PortSide::Bottom => Vec2::new(0.0, -1.0),
            PortSide::Left => Vec2::new(1.0, 0.0),
            PortSide::Right => Vec2::new(-1.0, 0.0),
        };
        let arrow_stroke = Stroke::new(1.3, port_color);
        let half = sz * 0.62;
        let head = sz * 0.38;
        let draw_head = |tip: Pos2, dir: Vec2| {
            let perp = Vec2::new(-dir.y, dir.x);
            painter.line_segment([tip, tip - dir * head + perp * head], arrow_stroke);
            painter.line_segment([tip, tip - dir * head - perp * head], arrow_stroke);
        };
        let a = p - inward * half;
        let b = p + inward * half;
        painter.line_segment([a, b], arrow_stroke);
        match eff {
            PortDirection::In => draw_head(b, inward),
            PortDirection::Out => draw_head(a, -inward),
            PortDirection::InOut => {
                draw_head(b, inward);
                draw_head(a, -inward);
            }
        }
        let label = if port.is_conjugated {
            format!("~{}", port.name)
        } else {
            port.name.clone()
        };
        let (label_offset, align) = match port.side {
            PortSide::Top => (Vec2::new(0.0, -(sz + 3.0)), Align2::CENTER_BOTTOM),
            PortSide::Bottom => (Vec2::new(0.0, sz + 3.0), Align2::CENTER_TOP),
            PortSide::Left => (Vec2::new(-(sz + 4.0), -6.0), Align2::RIGHT_CENTER),
            PortSide::Right => (Vec2::new(sz + 4.0, -6.0), Align2::LEFT_CENTER),
        };
        painter.text(
            p + label_offset,
            align,
            label,
            FontId::monospace((11.5 * self.zoom).clamp(9.0, 15.0)),
            port_color,
        );
    }

}
