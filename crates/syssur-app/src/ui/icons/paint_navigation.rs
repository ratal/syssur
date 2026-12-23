use super::UiIcon;
use egui::{pos2, vec2, Color32, CornerRadius, Pos2, Rect, Stroke, StrokeKind};

pub(super) fn paint(
    painter: &egui::Painter,
    icon: UiIcon,
    s: f32,
    c: Pos2,
    r: f32,
    stroke: Stroke,
    color: Color32,
) -> bool {
    match icon {
        UiIcon::Explorer => {
            // Folder/tree outline + 2 branches
            let f_rect = Rect::from_center_size(c + vec2(0.0, s * 0.04), vec2(r * 1.9, r * 1.35));
            painter.rect_stroke(f_rect, CornerRadius::same(2), stroke, StrokeKind::Inside);
            let tab_pts = [
                pos2(f_rect.left(), f_rect.top() + 1.0),
                pos2(f_rect.left() + r * 0.4, f_rect.top() - r * 0.28),
                pos2(f_rect.left() + r * 1.05, f_rect.top() - r * 0.28),
                pos2(f_rect.left() + r * 1.25, f_rect.top() + 1.0),
            ];
            for w in tab_pts.windows(2) {
                painter.line_segment([w[0], w[1]], stroke);
            }
        }
        UiIcon::Traceability => {
            // Two linked nodes + diagonal link
            let a = c + vec2(-r * 0.55, -r * 0.45);
            let b = c + vec2(r * 0.55, r * 0.45);
            painter.line_segment([a, b], stroke);
            painter.rect_filled(
                Rect::from_center_size(a, vec2(r * 0.72, r * 0.52)),
                2.0,
                color,
            );
            painter.rect_filled(
                Rect::from_center_size(b, vec2(r * 0.72, r * 0.52)),
                2.0,
                color,
            );
        }
        UiIcon::Verification => {
            // Shield / badge with checkmark
            let box_r = Rect::from_center_size(c, vec2(r * 1.7, r * 1.7));
            painter.rect_stroke(box_r, CornerRadius::same(3), stroke, StrokeKind::Inside);
            let p1 = pos2(c.x - r * 0.42, c.y + r * 0.05);
            let p2 = pos2(c.x - r * 0.1, c.y + r * 0.38);
            let p3 = pos2(c.x + r * 0.48, c.y - r * 0.34);
            painter.line_segment([p1, p2], stroke);
            painter.line_segment([p2, p3], stroke);
        }
        UiIcon::Ai => {
            // Four-point sparkle diamond
            let pts = [
                pos2(c.x, c.y - r),
                pos2(c.x + r * 0.28, c.y - r * 0.28),
                pos2(c.x + r, c.y),
                pos2(c.x + r * 0.28, c.y + r * 0.28),
                pos2(c.x, c.y + r),
                pos2(c.x - r * 0.28, c.y + r * 0.28),
                pos2(c.x - r, c.y),
                pos2(c.x - r * 0.28, c.y - r * 0.28),
            ];
            for i in 0..pts.len() {
                painter.line_segment([pts[i], pts[(i + 1) % pts.len()]], stroke);
            }
        }
        UiIcon::Settings => {
            // Distinct mechanical gear: hollow hub, outer rim, and 6 thick stubby teeth.
            painter.circle_stroke(c, r * 0.30, stroke);
            painter.circle_stroke(c, r * 0.64, stroke);
            let tooth_stroke = Stroke::new((stroke.width * 1.45).clamp(1.8, 2.8), color);
            for i in 0..6 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_3;
                let dir = vec2(ang.cos(), ang.sin());
                painter.line_segment([c + dir * (r * 0.68), c + dir * (r * 0.98)], tooth_stroke);
            }
        }
        UiIcon::Search => {
            let center = c - vec2(r * 0.15, r * 0.15);
            painter.circle_stroke(center, r * 0.62, stroke);
            painter.line_segment(
                [
                    center + vec2(r * 0.44, r * 0.44),
                    c + vec2(r * 0.85, r * 0.85),
                ],
                stroke,
            );
        }
        UiIcon::Inspector => {
            let r_box = Rect::from_center_size(c, vec2(r * 1.8, r * 1.55));
            painter.rect_stroke(r_box, CornerRadius::same(2), stroke, StrokeKind::Inside);
            let split_x = r_box.right() - r * 0.65;
            painter.line_segment(
                [pos2(split_x, r_box.top()), pos2(split_x, r_box.bottom())],
                stroke,
            );
        }
        UiIcon::Help => {
            painter.circle_stroke(c, r * 0.82, stroke);
            painter.text(
                c,
                egui::Align2::CENTER_CENTER,
                "?",
                egui::FontId::proportional((s * 0.56).max(10.0)),
                color,
            );
        }
        UiIcon::ScopePin => {
            painter.circle_stroke(pos2(c.x, c.y - r * 0.2), r * 0.56, stroke);
            painter.circle_filled(pos2(c.x, c.y - r * 0.2), (r * 0.22).max(1.3), color);
            painter.line_segment(
                [
                    pos2(c.x - r * 0.36, c.y + r * 0.24),
                    pos2(c.x, c.y + r * 0.88),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x + r * 0.36, c.y + r * 0.24),
                    pos2(c.x, c.y + r * 0.88),
                ],
                stroke,
            );
        }
        _ => return false,
    }
    true
}
