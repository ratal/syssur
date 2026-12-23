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
        UiIcon::Save => {
            let r_box = Rect::from_center_size(c, vec2(r * 1.7, r * 1.7));
            painter.rect_stroke(r_box, CornerRadius::same(2), stroke, StrokeKind::Inside);
            let slot = Rect::from_min_max(
                pos2(r_box.left() + r * 0.35, r_box.top() + 1.0),
                pos2(r_box.right() - r * 0.35, r_box.top() + r * 0.62),
            );
            painter.rect_stroke(slot, CornerRadius::same(1), stroke, StrokeKind::Inside);
        }
        UiIcon::Undo => {
            let p_tip = pos2(c.x - r * 0.75, c.y - r * 0.15);
            let p_mid = pos2(c.x + r * 0.35, c.y - r * 0.15);
            let p_bot = pos2(c.x + r * 0.35, c.y + r * 0.55);
            let p_end = pos2(c.x - r * 0.35, c.y + r * 0.55);
            painter.line_segment([p_tip, p_mid], stroke);
            painter.line_segment([p_mid, p_bot], stroke);
            painter.line_segment([p_bot, p_end], stroke);
            painter.line_segment([p_tip, p_tip + vec2(r * 0.36, -r * 0.32)], stroke);
            painter.line_segment([p_tip, p_tip + vec2(r * 0.36, r * 0.32)], stroke);
        }
        UiIcon::Redo => {
            let p_tip = pos2(c.x + r * 0.75, c.y - r * 0.15);
            let p_mid = pos2(c.x - r * 0.35, c.y - r * 0.15);
            let p_bot = pos2(c.x - r * 0.35, c.y + r * 0.55);
            let p_end = pos2(c.x + r * 0.35, c.y + r * 0.55);
            painter.line_segment([p_tip, p_mid], stroke);
            painter.line_segment([p_mid, p_bot], stroke);
            painter.line_segment([p_bot, p_end], stroke);
            painter.line_segment([p_tip, p_tip + vec2(-r * 0.36, -r * 0.32)], stroke);
            painter.line_segment([p_tip, p_tip + vec2(-r * 0.36, r * 0.32)], stroke);
        }
        UiIcon::Sun => {
            // Solid bright solar disc + 8 long detached rays (clearly distinct from Settings gear).
            painter.circle_filled(c, r * 0.44, color);
            for i in 0..8 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
                let dir = vec2(ang.cos(), ang.sin());
                painter.line_segment([c + dir * (r * 0.70), c + dir * (r * 1.06)], stroke);
            }
        }
        UiIcon::Moon => {
            // Crisp geometric crescent moon (intersection of outer disc and offset cutout disc).
            let r_out = r * 0.92;
            let r_in = r * 0.78;
            let dx = r * 0.48;
            let dy = -r * 0.36;
            let dist = dx.hypot(dy);
            let ux = dx / dist;
            let uy = dy / dist;
            let vx = -uy;
            let vy = ux;
            let a = (r_out * r_out - r_in * r_in + dist * dist) / (2.0 * dist);
            let h = (r_out * r_out - a * a).max(0.0).sqrt();
            let tip1 = pos2(c.x + ux * a + vx * h, c.y + uy * a + vy * h);
            let tip2 = pos2(c.x + ux * a - vx * h, c.y + uy * a - vy * h);
            let c_in = pos2(c.x + dx, c.y + dy);

            let mut pts = Vec::with_capacity(28);
            let a1_out = (tip1.y - c.y).atan2(tip1.x - c.x);
            let a2_out = (tip2.y - c.y).atan2(tip2.x - c.x);
            let mut sweep_out = a2_out - a1_out;
            if sweep_out <= 0.0 {
                sweep_out += std::f32::consts::TAU;
            }
            const STEPS: usize = 14;
            for i in 0..=STEPS {
                let t = i as f32 / STEPS as f32;
                let ang = a1_out + sweep_out * t;
                pts.push(pos2(c.x + ang.cos() * r_out, c.y + ang.sin() * r_out));
            }
            let a2_in = (tip2.y - c_in.y).atan2(tip2.x - c_in.x);
            let a1_in = (tip1.y - c_in.y).atan2(tip1.x - c_in.x);
            let mut sweep_in = a1_in - a2_in;
            if sweep_in >= 0.0 {
                sweep_in -= std::f32::consts::TAU;
            }
            for i in 1..STEPS {
                let t = i as f32 / STEPS as f32;
                let ang = a2_in + sweep_in * t;
                pts.push(pos2(c_in.x + ang.cos() * r_in, c_in.y + ang.sin() * r_in));
            }
            painter.add(egui::epaint::PathShape::closed_line(pts, stroke));

            // Tiny 4-point sparkle in the crescent's hollow for instant night-mode recognition.
            let star_c = pos2(c.x + r * 0.48, c.y - r * 0.42);
            let sr = r * 0.22;
            painter.line_segment(
                [pos2(star_c.x - sr, star_c.y), pos2(star_c.x + sr, star_c.y)],
                Stroke::new((stroke.width * 0.8).max(1.0), color),
            );
            painter.line_segment(
                [pos2(star_c.x, star_c.y - sr), pos2(star_c.x, star_c.y + sr)],
                Stroke::new((stroke.width * 0.8).max(1.0), color),
            );
        }
        UiIcon::Code => {
            // Crisp `< / >` code brackets with generous separation.
            let w = r * 0.42;
            let h = r * 0.56;
            let lx = c.x - r * 0.96;
            let rx = c.x + r * 0.96;
            painter.line_segment([pos2(lx + w, c.y - h), pos2(lx, c.y)], stroke);
            painter.line_segment([pos2(lx, c.y), pos2(lx + w, c.y + h)], stroke);
            painter.line_segment([pos2(rx - w, c.y - h), pos2(rx, c.y)], stroke);
            painter.line_segment([pos2(rx, c.y), pos2(rx - w, c.y + h)], stroke);
            painter.line_segment(
                [
                    pos2(c.x + r * 0.18, c.y - r * 0.66),
                    pos2(c.x - r * 0.18, c.y + r * 0.66),
                ],
                stroke,
            );
        }
        UiIcon::Copy => {
            let back = Rect::from_min_max(
                pos2(c.x - r * 0.3, c.y - r * 0.78),
                pos2(c.x + r * 0.72, c.y + r * 0.32),
            );
            let front = Rect::from_min_max(
                pos2(c.x - r * 0.72, c.y - r * 0.32),
                pos2(c.x + r * 0.3, c.y + r * 0.78),
            );
            painter.rect_stroke(back, CornerRadius::same(1), stroke, StrokeKind::Inside);
            painter.rect_filled(front, CornerRadius::same(1), color.gamma_multiply(0.15));
            painter.rect_stroke(front, CornerRadius::same(1), stroke, StrokeKind::Inside);
        }
        UiIcon::Trash => {
            let lid_y = c.y - r * 0.52;
            painter.line_segment(
                [pos2(c.x - r * 0.68, lid_y), pos2(c.x + r * 0.68, lid_y)],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x - r * 0.28, lid_y - r * 0.25),
                    pos2(c.x + r * 0.28, lid_y - r * 0.25),
                ],
                stroke,
            );
            let body = Rect::from_min_max(
                pos2(c.x - r * 0.48, lid_y),
                pos2(c.x + r * 0.48, c.y + r * 0.72),
            );
            painter.rect_stroke(body, CornerRadius::same(1), stroke, StrokeKind::Inside);
            painter.line_segment(
                [
                    pos2(c.x - r * 0.16, lid_y + r * 0.26),
                    pos2(c.x - r * 0.16, c.y + r * 0.48),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x + r * 0.16, lid_y + r * 0.26),
                    pos2(c.x + r * 0.16, c.y + r * 0.48),
                ],
                stroke,
            );
        }
        UiIcon::Swap => {
            let lx = c.x - r * 0.82;
            let rx = c.x + r * 0.82;
            let head = r * 0.30;
            let top_y = c.y - r * 0.34;
            let bot_y = c.y + r * 0.34;
            painter.line_segment([pos2(lx, top_y), pos2(rx, top_y)], stroke);
            painter.line_segment([pos2(rx - head, top_y - head), pos2(rx, top_y)], stroke);
            painter.line_segment([pos2(rx - head, top_y + head), pos2(rx, top_y)], stroke);
            painter.line_segment([pos2(lx, bot_y), pos2(rx, bot_y)], stroke);
            painter.line_segment([pos2(lx + head, bot_y - head), pos2(lx, bot_y)], stroke);
            painter.line_segment([pos2(lx + head, bot_y + head), pos2(lx, bot_y)], stroke);
        }
        UiIcon::Plus => {
            painter.line_segment(
                [pos2(c.x - r * 0.65, c.y), pos2(c.x + r * 0.65, c.y)],
                stroke,
            );
            painter.line_segment(
                [pos2(c.x, c.y - r * 0.65), pos2(c.x, c.y + r * 0.65)],
                stroke,
            );
        }
        UiIcon::Edit => {
            let p1 = pos2(c.x - r * 0.58, c.y + r * 0.58);
            let p2 = pos2(c.x + r * 0.42, c.y - r * 0.42);
            painter.line_segment([p1, p2], stroke);
            painter.line_segment(
                [
                    pos2(p1.x, p1.y - r * 0.22),
                    pos2(p1.x - r * 0.12, p1.y + r * 0.12),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(p1.x + r * 0.22, p1.y),
                    pos2(p1.x - r * 0.12, p1.y + r * 0.12),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(p2.x - r * 0.18, p2.y - r * 0.18),
                    pos2(p2.x + r * 0.18, p2.y + r * 0.18),
                ],
                stroke,
            );
        }
        UiIcon::Check => {
            let p1 = pos2(c.x - r * 0.62, c.y + r * 0.05);
            let p2 = pos2(c.x - r * 0.15, c.y + r * 0.52);
            let p3 = pos2(c.x + r * 0.68, c.y - r * 0.48);
            painter.line_segment([p1, p2], stroke);
            painter.line_segment([p2, p3], stroke);
        }
        UiIcon::Reset => {
            let lx = c.x - r * 0.55;
            let rx = c.x + r * 0.55;
            let top = c.y - r * 0.25;
            let bot = c.y + r * 0.45;
            painter.line_segment([pos2(lx, top), pos2(rx, top)], stroke);
            painter.line_segment([pos2(rx, top), pos2(rx, bot)], stroke);
            painter.line_segment([pos2(c.x, bot), pos2(rx, bot)], stroke);
            painter.line_segment([pos2(lx + r * 0.28, top - r * 0.28), pos2(lx, top)], stroke);
            painter.line_segment([pos2(lx + r * 0.28, top + r * 0.28), pos2(lx, top)], stroke);
        }
        _ => return false,
    }
    true
}
