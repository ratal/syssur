//! Minimal HiDPI vector icons painted via `egui::Painter` (zero external font/asset overhead).

use super::theme::ThemePalette;
use egui::{pos2, vec2, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Ui};

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiIcon {
    Explorer,
    Traceability,
    Verification,
    Ai,
    Settings,
    Search,
    Save,
    Undo,
    Redo,
    Sun,
    Moon,
    Inspector,
    Fit,
    Focus,
    CollapseAll,
    ExpandAll,
    Reveal,
    PortLabels,
    Help,
    AlmSync,
    Code,
    Copy,
    Trash,
    Swap,
    Plus,
    Edit,
    Check,
    Reset,
    Safety,
    Cyber,
    Variability,
    Simulation,
    TradeStudies,
    ViewGeneral,
    ViewInterconnection,
    ViewGeometry,
    ViewActionFlow,
    ViewState,
    ViewSequence,
    ViewUseCase,
    ViewGrid,
    ViewHeatmap,
    ViewFlow,
    ViewAnalytics,
    ScopePin,
}

pub fn paint_icon(painter: &egui::Painter, rect: Rect, icon: UiIcon, color: Color32) {
    let s = rect.width().min(rect.height());
    let c = rect.center();
    let r = s * 0.38;
    let stroke = Stroke::new((s * 0.085).clamp(1.2, 1.9), color);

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
        UiIcon::Inspector => {
            let r_box = Rect::from_center_size(c, vec2(r * 1.8, r * 1.55));
            painter.rect_stroke(r_box, CornerRadius::same(2), stroke, StrokeKind::Inside);
            let split_x = r_box.right() - r * 0.65;
            painter.line_segment(
                [pos2(split_x, r_box.top()), pos2(split_x, r_box.bottom())],
                stroke,
            );
        }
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
    }
}

pub fn rail_button(
    ui: &mut Ui,
    icon: UiIcon,
    active: bool,
    tooltip: &str,
    palette: &ThemePalette,
) -> egui::Response {
    let size = vec2(32.0, 32.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        if active {
            ui.painter().rect_filled(rect, 6.0, palette.accent_soft);
            let bar = Rect::from_min_max(
                pos2(rect.left() - 3.0, rect.top() + 5.0),
                pos2(rect.left(), rect.bottom() - 5.0),
            );
            ui.painter().rect_filled(bar, 1.5, palette.accent);
        } else if resp.hovered() {
            ui.painter().rect_filled(rect, 6.0, palette.elevated_bg);
        }
        let color = if active {
            palette.accent
        } else if resp.hovered() {
            palette.text_primary
        } else {
            palette.text_muted
        };
        paint_icon(ui.painter(), rect.shrink(6.0), icon, color);
    }
    resp.on_hover_text(tooltip)
}

pub fn icon_button(
    ui: &mut Ui,
    icon: UiIcon,
    active: bool,
    enabled: bool,
    tooltip: &str,
    palette: &ThemePalette,
) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(26.0, 24.0), sense);
    if ui.is_rect_visible(rect) {
        if active && enabled {
            ui.painter().rect_filled(rect, 4.0, palette.accent_soft);
        } else if resp.hovered() && enabled {
            ui.painter().rect_filled(rect, 4.0, palette.elevated_bg);
        }
        let color = if !enabled {
            palette.text_muted.gamma_multiply(0.45)
        } else if active {
            palette.accent
        } else if resp.hovered() {
            palette.text_primary
        } else {
            palette.text_muted
        };
        paint_icon(ui.painter(), rect.shrink(3.0), icon, color);
    }
    resp.on_hover_text(tooltip)
}

/// Prominent icon button for inspector header action toolbars (Def<->Usage, Code, Copy, Delete).
pub fn header_icon_button(
    ui: &mut Ui,
    icon: UiIcon,
    tint: Option<Color32>,
    tooltip: &str,
    palette: &ThemePalette,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0, 26.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let fill = if resp.hovered() {
            match tint {
                Some(c) if c == palette.danger => palette.danger.gamma_multiply(0.22),
                _ => palette.accent_soft.gamma_multiply(0.75),
            }
        } else {
            palette.panel_bg.gamma_multiply(0.7)
        };
        let border = if resp.hovered() {
            tint.unwrap_or(palette.accent).gamma_multiply(0.6)
        } else {
            palette.border_hairline
        };
        ui.painter().rect(
            rect,
            CornerRadius::same(5),
            fill,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        let color = if resp.hovered() {
            tint.unwrap_or(palette.text_primary)
        } else {
            tint.unwrap_or(palette.text_primary.gamma_multiply(0.85))
        };
        paint_icon(ui.painter(), rect.shrink(3.5), icon, color);
    }
    resp.on_hover_text(tooltip)
}

pub fn mini_icon_button(
    ui: &mut Ui,
    icon: UiIcon,
    tint: Option<Color32>,
    tooltip: &str,
    palette: &ThemePalette,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(24.0, 22.0), Sense::click());
    if ui.is_rect_visible(rect) {
        if resp.hovered() {
            let hover_fill = match tint {
                Some(c) if c == palette.danger => palette.danger.gamma_multiply(0.18),
                _ => palette.accent_soft.gamma_multiply(0.6),
            };
            ui.painter().rect_filled(rect, 4.0, hover_fill);
        }
        let color = if resp.hovered() {
            tint.unwrap_or(palette.text_primary)
        } else {
            tint.map(|c| c.gamma_multiply(0.88))
                .unwrap_or(palette.text_muted)
        };
        paint_icon(ui.painter(), rect.shrink(3.0), icon, color);
    }
    resp.on_hover_text(tooltip)
}
