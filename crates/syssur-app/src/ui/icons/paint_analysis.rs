use super::UiIcon;
use egui::{pos2, vec2, Color32, CornerRadius, Pos2, Rect, Stroke, StrokeKind};

pub(super) fn paint(
    painter: &egui::Painter,
    icon: UiIcon,
    c: Pos2,
    r: f32,
    stroke: Stroke,
    color: Color32,
) -> bool {
    match icon {
        UiIcon::Safety => {
            let pts = [
                pos2(c.x, c.y - r * 0.88),
                pos2(c.x + r * 0.72, c.y - r * 0.52),
                pos2(c.x + r * 0.58, c.y + r * 0.28),
                pos2(c.x, c.y + r * 0.88),
                pos2(c.x - r * 0.58, c.y + r * 0.28),
                pos2(c.x - r * 0.72, c.y - r * 0.52),
                pos2(c.x, c.y - r * 0.88),
            ];
            for w in pts.windows(2) {
                painter.line_segment([w[0], w[1]], stroke);
            }
            painter.line_segment(
                [
                    pos2(c.x - r * 0.26, c.y),
                    pos2(c.x - r * 0.04, c.y + r * 0.24),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x - r * 0.04, c.y + r * 0.24),
                    pos2(c.x + r * 0.34, c.y - r * 0.24),
                ],
                stroke,
            );
        }
        UiIcon::Cyber => {
            // Padlock + circuit keyway representing ISO 21434 cybersecurity.
            let body =
                egui::Rect::from_center_size(pos2(c.x, c.y + r * 0.24), vec2(r * 1.18, r * 0.92));
            painter.rect_stroke(body, 2.0, stroke, egui::StrokeKind::Inside);
            painter.line_segment(
                [
                    pos2(c.x - r * 0.34, c.y - r * 0.22),
                    pos2(c.x - r * 0.34, c.y - r * 0.65),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x - r * 0.34, c.y - r * 0.65),
                    pos2(c.x + r * 0.34, c.y - r * 0.65),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x + r * 0.34, c.y - r * 0.65),
                    pos2(c.x + r * 0.34, c.y - r * 0.22),
                ],
                stroke,
            );
            painter.circle_filled(pos2(c.x, c.y + r * 0.24), r * 0.14, color);
        }
        UiIcon::Variability => {
            // Branching product-line decision tree representing MBPLE variation points.
            let root = pos2(c.x - r * 0.62, c.y);
            let top = pos2(c.x + r * 0.56, c.y - r * 0.52);
            let mid = pos2(c.x + r * 0.56, c.y);
            let bot = pos2(c.x + r * 0.56, c.y + r * 0.52);
            let fork = pos2(c.x - r * 0.12, c.y);
            painter.line_segment([root, fork], stroke);
            painter.line_segment([fork, top], stroke);
            painter.line_segment([fork, mid], stroke);
            painter.line_segment([fork, bot], stroke);
            painter.circle_filled(root, r * 0.16, color);
            painter.circle_filled(top, r * 0.15, color);
            painter.circle_filled(mid, r * 0.15, color);
            painter.circle_filled(bot, r * 0.15, color);
        }
        UiIcon::Simulation => {
            // Play triangle inside circle
            painter.circle_stroke(c, r, stroke);
            let tri = vec![
                pos2(c.x - r * 0.30, c.y - r * 0.48),
                pos2(c.x + r * 0.55, c.y),
                pos2(c.x - r * 0.30, c.y + r * 0.48),
            ];
            painter.add(egui::Shape::convex_polygon(tri, color, Stroke::NONE));
        }
        UiIcon::TradeStudies => {
            // Axes + Pareto scatter dots
            painter.line_segment([pos2(c.x - r, c.y - r), pos2(c.x - r, c.y + r)], stroke);
            painter.line_segment([pos2(c.x - r, c.y + r), pos2(c.x + r, c.y + r)], stroke);
            for &(dx, dy) in &[(-0.45, 0.35), (0.05, -0.05), (0.55, -0.55)] {
                painter.circle_filled(pos2(c.x + r * dx, c.y + r * dy), (r * 0.22).max(1.5), color);
            }
        }
        UiIcon::ViewGeneral => {
            let b = r * 0.85;
            let sz = vec2(b * 0.88, b * 0.88);
            for &(dx, dy) in &[(-0.5, -0.5), (0.5, -0.5), (-0.5, 0.5), (0.5, 0.5)] {
                let cr = Rect::from_center_size(c + vec2(b * dx, b * dy), sz);
                painter.rect_stroke(cr, CornerRadius::same(1), stroke, StrokeKind::Inside);
            }
        }
        UiIcon::ViewInterconnection => {
            let a = c + vec2(-r * 0.62, -r * 0.55);
            let b = c + vec2(r * 0.62, r * 0.55);
            painter.circle_stroke(a, r * 0.3, stroke);
            painter.circle_stroke(b, r * 0.3, stroke);
            let mid_x = c.x;
            painter.line_segment([pos2(a.x + r * 0.3, a.y), pos2(mid_x, a.y)], stroke);
            painter.line_segment([pos2(mid_x, a.y), pos2(mid_x, b.y)], stroke);
            painter.line_segment([pos2(mid_x, b.y), pos2(b.x - r * 0.3, b.y)], stroke);
        }
        UiIcon::ViewGeometry => {
            let top = pos2(c.x, c.y - r * 0.92);
            let rt = pos2(c.x + r * 0.84, c.y - r * 0.42);
            let rb = pos2(c.x + r * 0.84, c.y + r * 0.44);
            let bot = pos2(c.x, c.y + r * 0.94);
            let lb = pos2(c.x - r * 0.84, c.y + r * 0.44);
            let lt = pos2(c.x - r * 0.84, c.y - r * 0.42);
            for (a, b) in [
                (top, rt),
                (rt, rb),
                (rb, bot),
                (bot, lb),
                (lb, lt),
                (lt, top),
                (lt, c),
                (rt, c),
                (c, bot),
            ] {
                painter.line_segment([a, b], stroke);
            }
        }
        UiIcon::ViewActionFlow => {
            let st_c = c + vec2(-r * 0.65, 0.0);
            painter.circle_filled(st_c, (r * 0.28).max(1.5), color);
            let mid = c + vec2(r * 0.08, 0.0);
            painter.line_segment([st_c + vec2(r * 0.25, 0.0), mid], stroke);
            let up = c + vec2(r * 0.65, -r * 0.48);
            let dn = c + vec2(r * 0.65, r * 0.48);
            painter.line_segment([mid, up], stroke);
            painter.line_segment([mid, dn], stroke);
            painter.circle_stroke(up, (r * 0.22).max(1.3), stroke);
            painter.circle_stroke(dn, (r * 0.22).max(1.3), stroke);
        }
        UiIcon::ViewState => {
            painter.circle_stroke(c, r * 0.82, stroke);
            painter.circle_filled(c, (r * 0.34).max(1.7), color);
        }
        UiIcon::ViewSequence => {
            let lx = c.x - r * 0.56;
            let rx = c.x + r * 0.56;
            painter.line_segment([pos2(lx, c.y - r * 0.85), pos2(lx, c.y + r * 0.85)], stroke);
            painter.line_segment([pos2(rx, c.y - r * 0.85), pos2(rx, c.y + r * 0.85)], stroke);
            let y1 = c.y - r * 0.32;
            let y2 = c.y + r * 0.32;
            painter.line_segment([pos2(lx, y1), pos2(rx, y1)], stroke);
            painter.line_segment([pos2(rx - r * 0.28, y1 - r * 0.24), pos2(rx, y1)], stroke);
            painter.line_segment([pos2(rx - r * 0.28, y1 + r * 0.24), pos2(rx, y1)], stroke);
            painter.line_segment([pos2(rx, y2), pos2(lx, y2)], stroke);
            painter.line_segment([pos2(lx + r * 0.28, y2 - r * 0.24), pos2(lx, y2)], stroke);
            painter.line_segment([pos2(lx + r * 0.28, y2 + r * 0.24), pos2(lx, y2)], stroke);
        }
        UiIcon::ViewUseCase => {
            let ax = c.x - r * 0.52;
            painter.circle_stroke(pos2(ax, c.y - r * 0.45), (r * 0.26).max(1.4), stroke);
            painter.line_segment([pos2(ax, c.y - r * 0.18), pos2(ax, c.y + r * 0.35)], stroke);
            painter.line_segment(
                [
                    pos2(ax - r * 0.28, c.y + r * 0.05),
                    pos2(ax + r * 0.28, c.y + r * 0.05),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(ax, c.y + r * 0.35),
                    pos2(ax - r * 0.26, c.y + r * 0.78),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(ax, c.y + r * 0.35),
                    pos2(ax + r * 0.26, c.y + r * 0.78),
                ],
                stroke,
            );
            let oc = pos2(c.x + r * 0.38, c.y);
            let pts: Vec<Pos2> = (0..12)
                .map(|i| {
                    let a = (i as f32 / 12.0) * std::f32::consts::TAU;
                    pos2(oc.x + a.cos() * r * 0.48, oc.y + a.sin() * r * 0.36)
                })
                .collect();
            for i in 0..pts.len() {
                painter.line_segment([pts[i], pts[(i + 1) % pts.len()]], stroke);
            }
        }
        UiIcon::ViewGrid => {
            let box_r = Rect::from_center_size(c, vec2(r * 1.75, r * 1.5));
            painter.rect_stroke(box_r, CornerRadius::same(2), stroke, StrokeKind::Inside);
            painter.line_segment(
                [
                    pos2(box_r.left(), c.y - r * 0.22),
                    pos2(box_r.right(), c.y - r * 0.22),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(box_r.left(), c.y + r * 0.28),
                    pos2(box_r.right(), c.y + r * 0.28),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x - r * 0.25, box_r.top()),
                    pos2(c.x - r * 0.25, box_r.bottom()),
                ],
                stroke,
            );
        }
        UiIcon::ViewHeatmap => {
            let box_r = Rect::from_center_size(c, vec2(r * 1.7, r * 1.7));
            painter.rect_stroke(box_r, CornerRadius::same(2), stroke, StrokeKind::Inside);
            let sz = vec2(r * 0.56, r * 0.56);
            painter.rect_filled(
                Rect::from_center_size(c + vec2(-r * 0.38, -r * 0.38), sz),
                1.0,
                color,
            );
            painter.rect_filled(
                Rect::from_center_size(c + vec2(r * 0.38, -r * 0.38), sz),
                1.0,
                color.gamma_multiply(0.32),
            );
            painter.rect_filled(
                Rect::from_center_size(c + vec2(-r * 0.38, r * 0.38), sz),
                1.0,
                color.gamma_multiply(0.22),
            );
            painter.rect_filled(
                Rect::from_center_size(c + vec2(r * 0.38, r * 0.38), sz),
                1.0,
                color.gamma_multiply(0.62),
            );
        }
        UiIcon::ViewFlow => {
            let lx = c.x - r * 0.78;
            let rx = c.x + r * 0.78;
            painter.line_segment(
                [pos2(lx, c.y - r * 0.65), pos2(lx, c.y + r * 0.65)],
                Stroke::new(2.2, color),
            );
            painter.line_segment(
                [pos2(rx, c.y - r * 0.65), pos2(rx, c.y + r * 0.65)],
                Stroke::new(2.2, color),
            );
            let s1 = Stroke::new((r * 0.28).clamp(1.6, 2.8), color.gamma_multiply(0.85));
            let s2 = Stroke::new((r * 0.22).clamp(1.4, 2.2), color.gamma_multiply(0.5));
            painter.line_segment(
                [
                    pos2(lx + 1.0, c.y - r * 0.38),
                    pos2(rx - 1.0, c.y + r * 0.28),
                ],
                s1,
            );
            painter.line_segment(
                [
                    pos2(lx + 1.0, c.y + r * 0.35),
                    pos2(rx - 1.0, c.y - r * 0.32),
                ],
                s2,
            );
        }
        UiIcon::ViewAnalytics => {
            let base = c.y + r * 0.78;
            painter.line_segment(
                [pos2(c.x - r * 0.85, base), pos2(c.x + r * 0.85, base)],
                stroke,
            );
            let w = (r * 0.32).max(2.0);
            painter.rect_filled(
                Rect::from_min_max(
                    pos2(c.x - r * 0.68, base - r * 0.78),
                    pos2(c.x - r * 0.68 + w, base),
                ),
                0.5,
                color,
            );
            painter.rect_filled(
                Rect::from_min_max(
                    pos2(c.x - w * 0.5, base - r * 1.48),
                    pos2(c.x + w * 0.5, base),
                ),
                0.5,
                color,
            );
            painter.rect_filled(
                Rect::from_min_max(
                    pos2(c.x + r * 0.68 - w, base - r * 1.08),
                    pos2(c.x + r * 0.68, base),
                ),
                0.5,
                color,
            );
        }
        _ => return false,
    }
    true
}
