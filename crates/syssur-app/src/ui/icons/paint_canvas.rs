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
        UiIcon::Fit => {
            let b = r * 0.78;
            let k = r * 0.35;
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let corner = Pos2::new(c.x + sx * b, c.y + sy * b);
                painter.line_segment([corner, corner - vec2(sx * k, 0.0)], stroke);
                painter.line_segment([corner, corner - vec2(0.0, sy * k)], stroke);
            }
        }
        UiIcon::Focus => {
            painter.circle_stroke(c, r * 0.72, stroke);
            painter.circle_filled(c, r * 0.26, color);
        }
        UiIcon::CollapseAll => {
            for (y, direction) in [(c.y - r * 0.52, 1.0), (c.y + r * 0.52, -1.0)] {
                painter.line_segment(
                    [
                        pos2(c.x - r, y - direction * r * 0.28),
                        pos2(c.x, y + direction * r * 0.12),
                    ],
                    stroke,
                );
                painter.line_segment(
                    [
                        pos2(c.x, y + direction * r * 0.12),
                        pos2(c.x + r, y - direction * r * 0.28),
                    ],
                    stroke,
                );
            }
            painter.line_segment(
                [pos2(c.x - r, c.y), pos2(c.x + r, c.y)],
                Stroke::new(stroke.width * 0.8, color.gamma_multiply(0.65)),
            );
        }
        UiIcon::ExpandAll => {
            for (y, direction) in [(c.y - r * 0.35, -1.0), (c.y + r * 0.35, 1.0)] {
                painter.line_segment(
                    [
                        pos2(c.x - r, y - direction * r * 0.28),
                        pos2(c.x, y + direction * r * 0.12),
                    ],
                    stroke,
                );
                painter.line_segment(
                    [
                        pos2(c.x, y + direction * r * 0.12),
                        pos2(c.x + r, y - direction * r * 0.28),
                    ],
                    stroke,
                );
            }
        }
        UiIcon::Reveal => {
            let extent = r * 0.82;
            let arm = r * 0.34;
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let corner = pos2(c.x + sx * extent, c.y + sy * extent);
                painter.line_segment([corner, pos2(corner.x - sx * arm, corner.y)], stroke);
                painter.line_segment([corner, pos2(corner.x, corner.y - sy * arm)], stroke);
            }
            painter.circle_filled(c, r * 0.18, color);
        }
        UiIcon::PortLabels => {
            let tag = Rect::from_center_size(c, vec2(r * 1.75, r * 1.05));
            painter.rect_stroke(tag, CornerRadius::same(3), stroke, StrokeKind::Inside);
            painter.circle_filled(pos2(tag.left() + r * 0.42, c.y), r * 0.16, color);
        }
        UiIcon::AlmSync => {
            let top_y = c.y - r * 0.35;
            let bot_y = c.y + r * 0.35;
            let left_x = c.x - r * 0.65;
            let right_x = c.x + r * 0.65;
            let head = r * 0.28;
            // Top arrow pointing right
            painter.line_segment([pos2(left_x, top_y), pos2(right_x, top_y)], stroke);
            painter.line_segment(
                [pos2(right_x - head, top_y - head), pos2(right_x, top_y)],
                stroke,
            );
            painter.line_segment(
                [pos2(right_x - head, top_y + head), pos2(right_x, top_y)],
                stroke,
            );
            // Bottom arrow pointing left
            painter.line_segment([pos2(left_x, bot_y), pos2(right_x, bot_y)], stroke);
            painter.line_segment(
                [pos2(left_x + head, bot_y - head), pos2(left_x, bot_y)],
                stroke,
            );
            painter.line_segment(
                [pos2(left_x + head, bot_y + head), pos2(left_x, bot_y)],
                stroke,
            );
        }
        _ => return false,
    }
    true
}
