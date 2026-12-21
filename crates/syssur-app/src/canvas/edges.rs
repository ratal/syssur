use super::DiagramCanvas;
use crate::ui::theme::ThemePalette;
use egui::{Align2, Color32, FontId, Pos2, Rect, Stroke, StrokeKind, Vec2};
use syssur_layout::RoutedEdge;
use syssur_model::RelationshipKind;

fn darken_for_light(c: Color32) -> Color32 {
    let f = 0.58f32;
    Color32::from_rgb(
        (c.r() as f32 * f) as u8,
        (c.g() as f32 * f) as u8,
        (c.b() as f32 * f) as u8,
    )
}

fn with_alpha(c: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
}

#[derive(Clone, Copy)]
pub(super) struct EdgePaintCtx<'a> {
    pub edge_idx: usize,
    pub edge: &'a RoutedEdge,
    pub all_edges: &'a [RoutedEdge],
    pub selected: bool,
    pub dimmed: bool,
}

impl DiagramCanvas {
    pub(super) fn edge_style(
        kind: RelationshipKind,
        selected: bool,
        palette: &ThemePalette,
        dimmed: bool,
    ) -> (Color32, f32, bool, ArrowStyle) {
        let dark_base = match kind {
            RelationshipKind::Interface => Color32::from_rgb(100, 210, 175),
            RelationshipKind::Connection => Color32::from_rgb(135, 175, 240),
            RelationshipKind::Flow | RelationshipKind::SuccessionFlow => {
                Color32::from_rgb(80, 220, 240)
            }
            RelationshipKind::Message => Color32::from_rgb(130, 210, 245),
            RelationshipKind::Binding => Color32::from_rgb(120, 205, 165),
            RelationshipKind::Succession => Color32::from_rgb(175, 225, 245),
            RelationshipKind::Transition => Color32::from_rgb(195, 150, 250),
            RelationshipKind::Satisfy => Color32::from_rgb(235, 185, 80),
            RelationshipKind::Verify => Color32::from_rgb(115, 225, 145),
            RelationshipKind::Allocate => Color32::from_rgb(185, 145, 245),
            RelationshipKind::Dependency => Color32::from_rgb(165, 175, 190),
            RelationshipKind::Annotation => Color32::from_rgb(215, 195, 135),
            RelationshipKind::Import => Color32::from_rgb(140, 185, 225),
            RelationshipKind::Membership | RelationshipKind::ReferenceMembership => {
                Color32::from_rgb(200, 210, 225)
            }
            RelationshipKind::Include => Color32::from_rgb(145, 185, 245),
            RelationshipKind::Frame => Color32::from_rgb(155, 210, 185),
            RelationshipKind::Specialization
            | RelationshipKind::FeatureTyping
            | RelationshipKind::Subsetting
            | RelationshipKind::Redefinition
            | RelationshipKind::ReferenceSubsetting => Color32::from_rgb(220, 185, 110),
            RelationshipKind::Causation => Color32::from_rgb(240, 110, 110),
            RelationshipKind::Derivation => Color32::from_rgb(245, 175, 75),
            RelationshipKind::Refinement => Color32::from_rgb(90, 215, 200),
            RelationshipKind::Expose => Color32::from_rgb(100, 195, 235),
            _ => Color32::from_gray(160),
        };
        let base_color = if palette.is_dark {
            dark_base
        } else {
            darken_for_light(dark_base)
        };
        let mut color = if selected {
            palette.selection_ring
        } else {
            base_color
        };
        if dimmed && !selected {
            color = with_alpha(color, 56);
        }
        let stroke_w = if selected { 2.6 } else { 1.6 };
        // OMG SysML v2.0 Tables 2, 3, 4 & 11-26 + Chapter 9 Domain Connections:
        // - Connection / Interface / Binding / Subject: solid line, no arrowhead
        // - Annotation link: dashed line, no arrowhead
        // - Import / Derivation / Refinement: dashed line with open V arrowhead
        // - Membership (owned): solid line with circle-plus (⊕) at owner end
        // - Flow / Causation: solid line with filled triangle arrowhead
        // - Allocate: solid line with open V arrowhead (OMG SysML v2 Clause 7.15.1 Table 13)
        // - Satisfy / Verify / Include / Frame: solid line with open V arrowhead
        // - Transition: solid line with open V arrowhead
        // - Succession: dashed line with open V arrowhead
        // - Dependency: dashed line with open V arrowhead
        // - Specialization: solid line with hollow triangle arrowhead
        // - Composition: solid line with filled diamond at owner end
        let spec = syssur_export::diagram::metaclass_spec::edge_style_for(kind);
        let is_dashed = spec.line == syssur_export::diagram::metaclass_spec::LineStyle::Dashed;
        let arrow = match spec.arrow {
            syssur_export::diagram::metaclass_spec::EdgeArrowSpec::None => ArrowStyle::None,
            syssur_export::diagram::metaclass_spec::EdgeArrowSpec::OpenV => ArrowStyle::OpenV,
            syssur_export::diagram::metaclass_spec::EdgeArrowSpec::FilledTriangle => {
                ArrowStyle::FilledTriangle
            }
            syssur_export::diagram::metaclass_spec::EdgeArrowSpec::HollowTriangle => {
                ArrowStyle::HollowTriangle
            }
            syssur_export::diagram::metaclass_spec::EdgeArrowSpec::HollowTriangleColon => {
                ArrowStyle::HollowTriangleColon
            }
            syssur_export::diagram::metaclass_spec::EdgeArrowSpec::HollowTriangleBar => {
                ArrowStyle::HollowTriangleBar
            }
            syssur_export::diagram::metaclass_spec::EdgeArrowSpec::HollowTriangleDoubleColon => {
                ArrowStyle::HollowTriangleDoubleColon
            }
            syssur_export::diagram::metaclass_spec::EdgeArrowSpec::FilledDiamondStart => {
                ArrowStyle::FilledDiamondStart
            }
            syssur_export::diagram::metaclass_spec::EdgeArrowSpec::HollowDiamondStart => {
                ArrowStyle::HollowDiamondStart
            }
            syssur_export::diagram::metaclass_spec::EdgeArrowSpec::CirclePlusStart => {
                ArrowStyle::CirclePlusStart
            }
        };
        (color, stroke_w, is_dashed, arrow)
    }

    pub(super) fn paint_edge_geometry(
        &self,
        painter: &egui::Painter,
        ctx: EdgePaintCtx<'_>,
        origin: Pos2,
        palette: &ThemePalette,
    ) {
        let EdgePaintCtx {
            edge_idx,
            edge,
            all_edges,
            selected,
            dimmed,
        } = ctx;
        if edge.waypoints.len() < 2 {
            return;
        }
        let (color, stroke_w, is_dashed, arrow_style) =
            Self::edge_style(edge.kind, selected, palette, dimmed);
        let pts: Vec<Pos2> = edge
            .waypoints
            .iter()
            .map(|w| self.world_to_screen(Pos2::new(w.x, w.y), origin))
            .collect();
        let stroke = Stroke::new(stroke_w, color);
        let jump_r_world = 4.5_f32;
        let jump_r_screen = jump_r_world * self.zoom;

        for (seg_idx, seg) in pts.windows(2).enumerate() {
            let wa = edge.waypoints[seg_idx];
            let wb = edge.waypoints[seg_idx + 1];
            let mut crossings = syssur_layout::horizontal_segment_crossings(
                edge_idx,
                wa,
                wb,
                all_edges,
                jump_r_world,
            );
            if crossings.is_empty() {
                if is_dashed {
                    paint_dashed_line(painter, seg[0], seg[1], stroke);
                } else {
                    painter.line_segment([seg[0], seg[1]], stroke);
                }
                continue;
            }
            let going_right = wb.x >= wa.x;
            if !going_right {
                crossings.reverse();
            }
            let mut cur = seg[0];
            let y = seg[0].y;
            for wx in crossings {
                let cx = self.world_to_screen(Pos2::new(wx, wa.y), origin).x;
                let (entry_x, exit_x) = if going_right {
                    (cx - jump_r_screen, cx + jump_r_screen)
                } else {
                    (cx + jump_r_screen, cx - jump_r_screen)
                };
                let entry = Pos2::new(entry_x, y);
                if is_dashed {
                    paint_dashed_line(painter, cur, entry, stroke);
                } else {
                    painter.line_segment([cur, entry], stroke);
                }
                let arc_steps = 8usize;
                let mut prev_arc = entry;
                for step in 1..=arc_steps {
                    let frac = step as f32 / arc_steps as f32;
                    let theta = if going_right {
                        std::f32::consts::PI * (1.0 - frac)
                    } else {
                        std::f32::consts::PI * frac
                    };
                    let ap = Pos2::new(
                        cx + theta.cos() * jump_r_screen,
                        y - theta.sin() * jump_r_screen,
                    );
                    painter.line_segment([prev_arc, ap], stroke);
                    prev_arc = ap;
                }
                cur = Pos2::new(exit_x, y);
            }
            if is_dashed {
                paint_dashed_line(painter, cur, seg[1], stroke);
            } else {
                painter.line_segment([cur, seg[1]], stroke);
            }
        }
        if matches!(
            edge.kind,
            RelationshipKind::Flow | RelationshipKind::SuccessionFlow
        ) && pts.len() >= 2
        {
            // Table 14: filled directional flow triangle at midpoint of longest segment.
            let mut best_seg = (pts[0], pts[1]);
            let mut best_lsq = -1.0f32;
            for seg in pts.windows(2) {
                let lsq = seg[0].distance_sq(seg[1]);
                if lsq > best_lsq {
                    best_lsq = lsq;
                    best_seg = (seg[0], seg[1]);
                }
            }
            if best_lsq >= 25.0 {
                let dir = (best_seg.1 - best_seg.0).normalized();
                let mid = Pos2::new(
                    (best_seg.0.x + best_seg.1.x) * 0.5,
                    (best_seg.0.y + best_seg.1.y) * 0.5,
                );
                let tip = mid + dir * 5.0;
                paint_arrowhead(painter, best_seg.0, tip, color);
            }
        }
        let n = pts.len();
        match arrow_style {
            ArrowStyle::None => {}
            ArrowStyle::OpenV => {
                paint_open_v_arrowhead(
                    painter,
                    pts[n - 2],
                    pts[n - 1],
                    Stroke::new(stroke_w, color),
                );
            }
            ArrowStyle::FilledTriangle => {
                paint_arrowhead(painter, pts[n - 2], pts[n - 1], color);
            }
            ArrowStyle::HollowTriangle => {
                paint_hollow_arrowhead(painter, pts[n - 2], pts[n - 1], color, palette.canvas_bg);
            }
            ArrowStyle::HollowTriangleColon => {
                paint_hollow_arrowhead(painter, pts[n - 2], pts[n - 1], color, palette.canvas_bg);
                let dir = (pts[n - 1] - pts[n - 2]).normalized();
                if dir.length_sq() >= 0.1 {
                    let perp = Vec2::new(-dir.y, dir.x);
                    let base = pts[n - 1] - dir * 15.5;
                    painter.circle_filled(base + perp * 3.8, 1.9, color);
                    painter.circle_filled(base - perp * 3.8, 1.9, color);
                }
            }
            ArrowStyle::HollowTriangleBar => {
                paint_hollow_arrowhead(painter, pts[n - 2], pts[n - 1], color, palette.canvas_bg);
                let dir = (pts[n - 1] - pts[n - 2]).normalized();
                if dir.length_sq() >= 0.1 {
                    let perp = Vec2::new(-dir.y, dir.x);
                    let bar = pts[n - 1] - dir * 16.5;
                    painter.line_segment(
                        [bar - perp * 6.0, bar + perp * 6.0],
                        Stroke::new(stroke_w, color),
                    );
                }
            }
            ArrowStyle::HollowTriangleDoubleColon => {
                paint_hollow_arrowhead(painter, pts[n - 2], pts[n - 1], color, palette.canvas_bg);
                let dir = (pts[n - 1] - pts[n - 2]).normalized();
                if dir.length_sq() >= 0.1 {
                    let perp = Vec2::new(-dir.y, dir.x);
                    for dist in [15.5f32, 21.0f32] {
                        let base = pts[n - 1] - dir * dist;
                        painter.circle_filled(base + perp * 3.8, 1.8, color);
                        painter.circle_filled(base - perp * 3.8, 1.8, color);
                    }
                }
            }
            ArrowStyle::FilledDiamondStart => {
                paint_filled_diamond(painter, pts[1], pts[0], color);
            }
            ArrowStyle::HollowDiamondStart => {
                paint_hollow_diamond(painter, pts[1], pts[0], color, palette.canvas_bg);
            }
            ArrowStyle::CirclePlusStart => {
                paint_circle_plus(
                    painter,
                    pts[1],
                    pts[0],
                    Stroke::new(stroke_w, color),
                    palette.canvas_bg,
                );
            }
        }

        if selected && edge.kind != RelationshipKind::Message && pts.len() >= 2 {
            for seg in pts.windows(2) {
                let len = seg[0].distance(seg[1]);
                let is_horiz = (seg[0].y - seg[1].y).abs() < 1.5;
                let is_vert = (seg[0].x - seg[1].x).abs() < 1.5;
                if len >= 12.0 && (is_horiz || is_vert) {
                    let mid = Pos2::new((seg[0].x + seg[1].x) * 0.5, (seg[0].y + seg[1].y) * 0.5);
                    painter.circle(mid, 4.5, palette.info, Stroke::new(1.2, palette.canvas_bg));
                }
            }
        }
    }

    pub(super) fn paint_selected_edge_anchor_handles(
        &self,
        painter: &egui::Painter,
        edge: &RoutedEdge,
        layout: &syssur_layout::LayoutOutput,
        origin: Pos2,
        palette: &ThemePalette,
    ) {
        if edge.kind == RelationshipKind::Message || edge.waypoints.len() < 2 {
            return;
        }
        let draw_handle = |wp: syssur_layout::Point2| {
            let p = self.world_to_screen(Pos2::new(wp.x, wp.y), origin);
            painter.circle(p, 5.5, palette.canvas_bg, Stroke::new(2.0, palette.info));
            painter.circle_filled(p, 2.2, palette.info);
        };
        if Self::resolve_edge_endpoint_node(edge, layout, true).is_some() {
            draw_handle(edge.waypoints[0]);
        }
        if Self::resolve_edge_endpoint_node(edge, layout, false).is_some() {
            draw_handle(edge.waypoints[edge.waypoints.len() - 1]);
        }
    }

    pub(super) fn paint_edge_label(
        &self,
        painter: &egui::Painter,
        edge: &RoutedEdge,
        origin: Pos2,
        selected: bool,
        palette: &ThemePalette,
        dimmed: bool,
    ) {
        let has_ends = edge.end_labels.as_ref().is_some_and(|e| !e.is_empty());
        if edge.waypoints.len() < 2 || (edge.guard.is_none() && edge.label.is_none() && !has_ends) {
            return;
        }
        let (color, _, _, _) = Self::edge_style(edge.kind, selected, palette, dimmed);
        let pts: Vec<Pos2> = edge
            .waypoints
            .iter()
            .map(|w| self.world_to_screen(Pos2::new(w.x, w.y), origin))
            .collect();

        if edge.guard.is_some() || edge.label.is_some() {
            // Pick midpoint of the longest segment so labels avoid crowded stub turns.
            let mut best_mid = pts[pts.len() / 2];
            let mut best_len = -1.0f32;
            for seg in pts.windows(2) {
                let len = seg[0].distance_sq(seg[1]);
                if len > best_len {
                    best_len = len;
                    best_mid = Pos2::new((seg[0].x + seg[1].x) * 0.5, (seg[0].y + seg[1].y) * 0.5);
                }
            }

            let (txt, mut fg, mut border) = if let Some(ref guard) = edge.guard {
                (format!("[{guard}]"), palette.warning, color)
            } else if let Some(ref lbl) = edge.label {
                (lbl.clone(), color, palette.border_hairline)
            } else {
                return;
            };
            let bg_alpha = if dimmed && !selected {
                fg = with_alpha(fg, 56);
                border = with_alpha(border, 56);
                64
            } else {
                225
            };
            let is_binding_eq = edge.kind == RelationshipKind::Binding && txt == "=";
            let font_sz = if is_binding_eq {
                (12.5 * self.zoom).clamp(10.0, 16.0)
            } else {
                (10.5 * self.zoom).clamp(8.5, 13.0)
            };
            let text_pos = if is_binding_eq {
                best_mid
            } else if edge.kind == RelationshipKind::Message {
                best_mid + Vec2::new(0.0, -(font_sz * 0.5 + 9.0))
            } else {
                best_mid + Vec2::new(0.0, -4.0)
            };
            if is_binding_eq {
                // OMG SysML v2 Table 11 (last row): Binding connector has `=` centered directly on the solid line.
                let bg = Rect::from_center_size(
                    text_pos,
                    Vec2::new(font_sz * 1.15 + 4.0, font_sz + 2.0),
                );
                painter.rect_filled(bg, 2.0, with_alpha(palette.canvas_bg, bg_alpha));
                painter.text(
                    text_pos,
                    Align2::CENTER_CENTER,
                    txt,
                    FontId::monospace(font_sz),
                    fg,
                );
            } else {
                let bg = Rect::from_center_size(
                    text_pos,
                    Vec2::new(
                        (txt.len() as f32 * font_sz * 0.62 + 10.0).max(28.0),
                        font_sz + 6.0,
                    ),
                );
                painter.rect_filled(bg, 3.0, with_alpha(palette.canvas_bg, bg_alpha));
                painter.rect_stroke(bg, 3.0, Stroke::new(0.9, border), StrokeKind::Inside);
                painter.text(
                    text_pos,
                    Align2::CENTER_CENTER,
                    txt,
                    FontId::monospace(font_sz),
                    fg,
                );
            }
        }

        if self.zoom >= 0.35 {
            if let Some(ref ends) = edge.end_labels {
                self.paint_edge_end_labels(
                    painter,
                    &pts,
                    ends,
                    color,
                    palette,
                    dimmed && !selected,
                );
            }
        }
    }

    fn paint_edge_end_labels(
        &self,
        painter: &egui::Painter,
        pts: &[Pos2],
        ends: &syssur_model::EdgeEndLabels,
        color: Color32,
        palette: &ThemePalette,
        dimmed: bool,
    ) {
        let style = (color, palette, dimmed);
        self.paint_single_end_label(
            painter,
            pts,
            (
                true,
                ends.source_role.as_deref(),
                ends.source_multiplicity.as_deref(),
            ),
            style,
        );
        self.paint_single_end_label(
            painter,
            pts,
            (
                false,
                ends.target_role.as_deref(),
                ends.target_multiplicity.as_deref(),
            ),
            style,
        );
    }

    fn paint_single_end_label(
        &self,
        painter: &egui::Painter,
        pts: &[Pos2],
        end: (bool, Option<&str>, Option<&str>),
        style: (Color32, &ThemePalette, bool),
    ) {
        let (from_start, role, mult) = end;
        let (color, palette, dimmed) = style;
        if role.is_none() && mult.is_none() {
            return;
        }
        let ordered: Vec<Pos2> = if from_start {
            pts.to_vec()
        } else {
            pts.iter().copied().rev().collect()
        };
        let mut total_len = 0.0f32;
        for seg in ordered.windows(2) {
            total_len += seg[0].distance(seg[1]);
        }
        if total_len < 16.0 * self.zoom {
            return;
        }
        let mut rem = (total_len * 0.18)
            .clamp(12.0 * self.zoom, 22.0 * self.zoom)
            .min(total_len * 0.32);
        let mut anchor_info = None;
        for seg in ordered.windows(2) {
            let delta = seg[1] - seg[0];
            let slen = delta.length();
            if slen < 1e-3 {
                continue;
            }
            let dir = delta / slen;
            if rem <= slen {
                anchor_info = Some((seg[0] + dir * rem, dir));
                break;
            }
            rem -= slen;
        }
        let Some((anchor, dir)) = anchor_info else {
            return;
        };
        let fg = if dimmed { with_alpha(color, 56) } else { color };
        let bg_fill = with_alpha(palette.canvas_bg, if dimmed { 64 } else { 225 });
        let font = FontId::monospace((9.5 * self.zoom).clamp(7.5, 12.5));
        let draw_item = |pos: Pos2, align: Align2, txt: &str| {
            let galley = painter.layout_no_wrap(txt.to_string(), font.clone(), fg);
            let rect = align
                .anchor_size(pos, galley.size())
                .expand2(Vec2::new(2.0, 1.0));
            painter.rect_filled(rect, 2.0, bg_fill);
            painter.galley(rect.min + Vec2::new(2.0, 1.0), galley, fg);
        };
        if dir.x.abs() >= dir.y.abs() {
            let align = if dir.x >= 0.0 {
                Align2::LEFT_TOP
            } else {
                Align2::RIGHT_TOP
            };
            if let Some(r) = role {
                draw_item(anchor + Vec2::new(0.0, -13.0 * self.zoom), align, r);
            }
            if let Some(m) = mult {
                draw_item(anchor + Vec2::new(0.0, 4.0 * self.zoom), align, m);
            }
        } else {
            if let Some(r) = role {
                draw_item(
                    anchor + Vec2::new(-6.0 * self.zoom, -5.0 * self.zoom),
                    Align2::RIGHT_TOP,
                    r,
                );
            }
            if let Some(m) = mult {
                draw_item(
                    anchor + Vec2::new(6.0 * self.zoom, -5.0 * self.zoom),
                    Align2::LEFT_TOP,
                    m,
                );
            }
        }
    }
}

pub(super) fn paint_dashed_line(painter: &egui::Painter, a: Pos2, b: Pos2, stroke: Stroke) {
    let delta = b - a;
    let len = delta.length();
    if len < 1.0 {
        return;
    }
    let dir = delta / len;
    let mut dist = 0.0;
    let dash = 7.0;
    let gap = 5.0;
    while dist < len {
        let end = (dist + dash).min(len);
        painter.line_segment([a + dir * dist, a + dir * end], stroke);
        dist += dash + gap;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ArrowStyle {
    None,
    OpenV,
    FilledTriangle,
    HollowTriangle,
    HollowTriangleColon,
    HollowTriangleBar,
    HollowTriangleDoubleColon,
    FilledDiamondStart,
    HollowDiamondStart,
    CirclePlusStart,
}

pub(super) fn paint_open_v_arrowhead(
    painter: &egui::Painter,
    from: Pos2,
    tip: Pos2,
    stroke: Stroke,
) {
    let dir = (tip - from).normalized();
    if dir.length_sq() < 0.1 {
        return;
    }
    let perp = Vec2::new(-dir.y, dir.x);
    let p1 = tip - dir * 9.5 + perp * 4.5;
    let p2 = tip - dir * 9.5 - perp * 4.5;
    painter.line_segment([tip, p1], stroke);
    painter.line_segment([tip, p2], stroke);
}

pub(super) fn paint_filled_diamond(painter: &egui::Painter, from: Pos2, tip: Pos2, color: Color32) {
    let dir = (tip - from).normalized();
    if dir.length_sq() < 0.1 {
        return;
    }
    let perp = Vec2::new(-dir.y, dir.x);
    let mid = tip - dir * 5.5;
    let tail = tip - dir * 11.0;
    painter.add(egui::Shape::convex_polygon(
        vec![tip, mid + perp * 4.0, tail, mid - perp * 4.0],
        color,
        Stroke::NONE,
    ));
}

pub(super) fn paint_hollow_diamond(
    painter: &egui::Painter,
    from: Pos2,
    tip: Pos2,
    stroke_color: Color32,
    fill_color: Color32,
) {
    let dir = (tip - from).normalized();
    if dir.length_sq() < 0.1 {
        return;
    }
    let perp = Vec2::new(-dir.y, dir.x);
    let mid = tip - dir * 6.0;
    let tail = tip - dir * 12.0;
    painter.add(egui::Shape::convex_polygon(
        vec![tip, mid + perp * 4.5, tail, mid - perp * 4.5],
        fill_color,
        Stroke::new(1.5, stroke_color),
    ));
}

pub(super) fn paint_arrowhead(painter: &egui::Painter, from: Pos2, tip: Pos2, color: Color32) {
    let dir = (tip - from).normalized();
    if dir.length_sq() < 0.1 {
        return;
    }
    let perp = Vec2::new(-dir.y, dir.x);
    let p1 = tip - dir * 9.0 + perp * 4.5;
    let p2 = tip - dir * 9.0 - perp * 4.5;
    painter.add(egui::Shape::convex_polygon(
        vec![tip, p1, p2],
        color,
        Stroke::NONE,
    ));
}

pub(super) fn paint_hollow_arrowhead(
    painter: &egui::Painter,
    from: Pos2,
    tip: Pos2,
    stroke_color: Color32,
    fill_color: Color32,
) {
    let dir = (tip - from).normalized();
    if dir.length_sq() < 0.1 {
        return;
    }
    let perp = Vec2::new(-dir.y, dir.x);
    let p1 = tip - dir * 11.0 + perp * 5.5;
    let p2 = tip - dir * 11.0 - perp * 5.5;
    painter.add(egui::Shape::convex_polygon(
        vec![tip, p1, p2],
        fill_color,
        Stroke::new(1.6, stroke_color),
    ));
}

pub(super) fn paint_circle_plus(
    painter: &egui::Painter,
    from: Pos2,
    tip: Pos2,
    stroke: Stroke,
    fill_color: Color32,
) {
    let delta = tip - from;
    if delta.length_sq() < 0.1 {
        return;
    }
    let dir = delta.normalized();
    let r = 6.0;
    let center = tip - dir * r;
    painter.circle(center, r, fill_color, stroke);
    painter.line_segment(
        [
            Pos2::new(center.x - r + 1.5, center.y),
            Pos2::new(center.x + r - 1.5, center.y),
        ],
        stroke,
    );
    painter.line_segment(
        [
            Pos2::new(center.x, center.y - r + 1.5),
            Pos2::new(center.x, center.y + r - 1.5),
        ],
        stroke,
    );
}
