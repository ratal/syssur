//! Theme-aware (Light & Dark), expressive SysML v2 element & OMG Clause 7 connector icons.
//!
//! Shared across the Model Explorer, Diagram Palette, and context menus via
//! `catalog::paint_kind_icon` / `catalog::paint_catalog_icon`.

use crate::catalog::CatalogCategory;
use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct IconColors {
    pub(crate) accent: Color32,
    pub(crate) fill: Color32,
    pub(crate) hollow_fill: Color32,
    pub(crate) neutral_ink: Color32,
    pub(crate) subtle_bg: Color32,
}

fn mix_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let inv = 1.0 - t;
    Color32::from_rgb(
        (a.r() as f32 * inv + b.r() as f32 * t).round() as u8,
        (a.g() as f32 * inv + b.g() as f32 * t).round() as u8,
        (a.b() as f32 * inv + b.b() as f32 * t).round() as u8,
    )
}

/// Returns high-contrast semantic accent color for the active Light or Dark theme.
pub(crate) fn category_accent_for_theme(
    cat: CatalogCategory,
    keyword: &str,
    dark_mode: bool,
) -> Color32 {
    if dark_mode {
        match cat {
            CatalogCategory::NamespacesAndAnnotations => Color32::from_rgb(168, 182, 204),
            CatalogCategory::Structure => Color32::from_rgb(112, 168, 250),
            CatalogCategory::PortsAndInterfaces => {
                if keyword == "~port" {
                    Color32::from_rgb(248, 170, 96)
                } else {
                    Color32::from_rgb(96, 206, 248)
                }
            }
            CatalogCategory::ActionsAndControl => Color32::from_rgb(80, 204, 192),
            CatalogCategory::StatesAndTransitions => Color32::from_rgb(186, 146, 250),
            CatalogCategory::CalcConstraintsRequirements => Color32::from_rgb(242, 190, 84),
            CatalogCategory::CasesAndVerification => Color32::from_rgb(148, 186, 252),
            CatalogCategory::ViewsAndMetadata => Color32::from_rgb(168, 178, 240),
            CatalogCategory::Relationships => match keyword {
                "specialization" | "redefinition" | "typing" => Color32::from_rgb(235, 190, 92),
                "allocate" => Color32::from_rgb(186, 146, 250),
                "flow" => Color32::from_rgb(96, 206, 248),
                "dependency" => Color32::from_rgb(168, 182, 204),
                "satisfy" => Color32::from_rgb(235, 185, 85),
                "verify" => Color32::from_rgb(92, 218, 142),
                _ => Color32::from_rgb(118, 212, 172),
            },
        }
    } else {
        match cat {
            CatalogCategory::NamespacesAndAnnotations => Color32::from_rgb(71, 85, 105),
            CatalogCategory::Structure => Color32::from_rgb(37, 99, 235),
            CatalogCategory::PortsAndInterfaces => {
                if keyword == "~port" {
                    Color32::from_rgb(194, 89, 10)
                } else {
                    Color32::from_rgb(2, 132, 199)
                }
            }
            CatalogCategory::ActionsAndControl => Color32::from_rgb(13, 148, 136),
            CatalogCategory::StatesAndTransitions => Color32::from_rgb(124, 58, 237),
            CatalogCategory::CalcConstraintsRequirements => Color32::from_rgb(180, 105, 14),
            CatalogCategory::CasesAndVerification => Color32::from_rgb(67, 56, 202),
            CatalogCategory::ViewsAndMetadata => Color32::from_rgb(79, 70, 229),
            CatalogCategory::Relationships => match keyword {
                "specialization" | "redefinition" | "typing" => Color32::from_rgb(180, 105, 14),
                "allocate" => Color32::from_rgb(124, 58, 237),
                "flow" => Color32::from_rgb(2, 132, 199),
                "dependency" => Color32::from_rgb(71, 85, 105),
                "satisfy" => Color32::from_rgb(180, 105, 14),
                "verify" => Color32::from_rgb(21, 128, 61),
                _ => Color32::from_rgb(5, 150, 105),
            },
        }
    }
}

pub(crate) fn icon_palette(
    category: CatalogCategory,
    keyword: &str,
    dark_mode: bool,
) -> IconColors {
    let accent = category_accent_for_theme(category, keyword, dark_mode);
    if dark_mode {
        IconColors {
            accent,
            fill: Color32::from_rgb(28, 34, 46),
            hollow_fill: Color32::from_rgb(20, 24, 30),
            neutral_ink: Color32::from_rgb(230, 238, 248),
            subtle_bg: mix_color(Color32::from_rgb(28, 34, 46), accent, 0.22),
        }
    } else {
        IconColors {
            accent,
            fill: mix_color(Color32::WHITE, accent, 0.12),
            hollow_fill: Color32::WHITE,
            neutral_ink: Color32::from_rgb(30, 41, 59),
            subtle_bg: mix_color(Color32::WHITE, accent, 0.22),
        }
    }
}

/// Paints a theme-aware, expressive SysML v2 icon inside `rect`.
pub(crate) fn paint_kind_icon(
    painter: &egui::Painter,
    rect: Rect,
    category: CatalogCategory,
    keyword: &str,
    is_def: bool,
    is_relationship: bool,
) {
    let dark_mode = painter.ctx().global_style().visuals.dark_mode;
    let colors = icon_palette(category, keyword, dark_mode);
    if is_relationship {
        paint_relationship_icon(painter, rect, keyword, colors);
    } else {
        paint_element_icon(painter, rect, keyword, is_def, colors);
    }
}

fn draw_dashed_line(painter: &egui::Painter, p0: Pos2, p1: Pos2, stroke: Stroke) {
    let mid = p0.lerp(p1, 0.5);
    painter.line_segment([p0, p0.lerp(mid, 0.65)], stroke);
    painter.line_segment([mid.lerp(p1, 0.22), p1], stroke);
}

fn draw_open_arrow(painter: &egui::Painter, tip: Pos2, dir: Vec2, perp: Vec2, stroke: Stroke) {
    let a = tip - dir * 4.4 + perp * 2.9;
    let b = tip - dir * 4.4 - perp * 2.9;
    painter.line_segment([tip, a], stroke);
    painter.line_segment([tip, b], stroke);
}

fn draw_hollow_triangle(
    painter: &egui::Painter,
    tip: Pos2,
    dir: Vec2,
    perp: Vec2,
    colors: IconColors,
    stroke: Stroke,
) {
    let a = tip - dir * 5.0 + perp * 3.1;
    let b = tip - dir * 5.0 - perp * 3.1;
    painter.add(Shape::convex_polygon(
        vec![tip, a, b],
        colors.hollow_fill,
        stroke,
    ));
}

fn paint_relationship_icon(painter: &egui::Painter, rect: Rect, keyword: &str, colors: IconColors) {
    let stroke = Stroke::new(1.25, colors.accent);
    let c = rect.center();
    let p0 = Pos2::new(rect.left() + 1.5, rect.bottom() - 2.2);
    let p1 = Pos2::new(rect.right() - 1.5, rect.top() + 2.2);
    let dir = (p1 - p0).normalized();
    let perp = Vec2::new(-dir.y, dir.x);
    let dashed = matches!(
        keyword,
        "dependency" | "succession" | "guarded_succession" | "satisfy" | "verify"
    );

    if dashed {
        draw_dashed_line(painter, p0, p1, stroke);
    } else {
        painter.line_segment([p0, p1], stroke);
    }

    match keyword {
        "connection" => {
            let s0 = Rect::from_center_size(p0 + dir * 1.0, Vec2::splat(3.0));
            let s1 = Rect::from_center_size(p1 - dir * 1.0, Vec2::splat(3.0));
            painter.rect_filled(s0, CornerRadius::ZERO, colors.accent);
            painter.rect_filled(s1, CornerRadius::ZERO, colors.accent);
        }
        "interface" => {
            painter.circle(c, 2.5, colors.hollow_fill, stroke);
        }
        "binding" => {
            let halo = Rect::from_center_size(c, Vec2::new(6.8, 6.2));
            painter.rect_filled(halo, CornerRadius::same(1), colors.hollow_fill);
            painter.text(
                c,
                Align2::CENTER_CENTER,
                "=",
                FontId::monospace((rect.height() * 0.72).max(8.0)),
                colors.accent,
            );
        }
        "specialization" => {
            draw_hollow_triangle(
                painter,
                p1,
                dir,
                perp,
                colors,
                Stroke::new(1.15, colors.accent),
            );
        }
        "redefinition" => {
            let base = p1 - dir * 5.2;
            painter.line_segment([base + perp * 3.0, base - perp * 3.0], stroke);
            draw_hollow_triangle(
                painter,
                p1,
                dir,
                perp,
                colors,
                Stroke::new(1.15, colors.accent),
            );
        }
        "typing" => {
            let colon_pos = p1 - dir * 7.2 + perp * 2.2;
            painter.circle_filled(colon_pos + dir * 0.8, 1.0, colors.accent);
            painter.circle_filled(colon_pos - dir * 1.6, 1.0, colors.accent);
            draw_hollow_triangle(
                painter,
                p1,
                dir,
                perp,
                colors,
                Stroke::new(1.15, colors.accent),
            );
        }
        "flow" => {
            let a = p1 - dir * 5.0 + perp * 3.0;
            let b = p1 - dir * 5.0 - perp * 3.0;
            painter.add(Shape::convex_polygon(
                vec![p1, a, b],
                colors.accent,
                Stroke::NONE,
            ));
        }
        "guarded_succession" => {
            let halo = Rect::from_center_size(c, Vec2::new(6.2, 5.2));
            painter.rect_filled(halo, CornerRadius::ZERO, colors.hollow_fill);
            painter.rect_stroke(
                halo,
                CornerRadius::ZERO,
                Stroke::new(0.95, colors.accent),
                StrokeKind::Inside,
            );
            draw_open_arrow(painter, p1, dir, perp, stroke);
        }
        "satisfy" => {
            draw_open_arrow(painter, p1, dir, perp, stroke);
            painter.text(
                Pos2::new(rect.left() + 3.2, rect.top() + 3.2),
                Align2::CENTER_CENTER,
                "S",
                FontId::monospace((rect.height() * 0.5).max(6.5)),
                colors.accent,
            );
        }
        "verify" => {
            draw_open_arrow(painter, p1, dir, perp, stroke);
            let vx = rect.left() + 1.5;
            let vy = rect.top() + 3.2;
            painter.line_segment([Pos2::new(vx, vy), Pos2::new(vx + 1.6, vy + 1.8)], stroke);
            painter.line_segment(
                [Pos2::new(vx + 1.6, vy + 1.8), Pos2::new(vx + 4.3, vy - 1.6)],
                stroke,
            );
        }
        _ => {
            // allocate (solid), transition (solid), succession (dashed), dependency (dashed)
            draw_open_arrow(painter, p1, dir, perp, stroke);
        }
    }
}

fn draw_ellipse(
    painter: &egui::Painter,
    center: Pos2,
    rx: f32,
    ry: f32,
    fill: Color32,
    stroke: Stroke,
) {
    let segs = 16;
    let pts: Vec<Pos2> = (0..segs)
        .map(|i| {
            let a = (i as f32 / segs as f32) * std::f32::consts::TAU;
            Pos2::new(center.x + a.cos() * rx, center.y + a.sin() * ry)
        })
        .collect();
    painter.add(Shape::convex_polygon(pts, fill, stroke));
}

fn paint_element_icon(
    painter: &egui::Painter,
    rect: Rect,
    keyword: &str,
    is_def: bool,
    colors: IconColors,
) {
    let stroke = Stroke::new(1.15, colors.accent);
    let c = rect.center();
    let cr = if is_def {
        CornerRadius::ZERO
    } else {
        CornerRadius::same(3)
    };

    if paint_namespace_structure_icon(painter, rect, keyword, colors, stroke)
        || paint_port_connector_icon(painter, rect, keyword, colors, stroke)
        || paint_behavior_icon(painter, rect, keyword, cr, colors, stroke)
        || paint_case_req_view_icon(painter, rect, keyword, cr, colors, stroke)
    {
        return;
    }

    // part, action, and remaining structured blocks (sharp = def, rounded = usage)
    let r = rect.shrink2(Vec2::new(1.3, 1.8));
    painter.rect_filled(r, cr, colors.fill);
    painter.rect_stroke(r, cr, stroke, StrokeKind::Inside);
    painter.line_segment(
        [
            Pos2::new(r.left(), r.top() + 3.6),
            Pos2::new(r.right(), r.top() + 3.6),
        ],
        Stroke::new(1.0, colors.accent),
    );
    if keyword == "part" {
        let bx = r.left() + r.width() * 0.5;
        painter.line_segment(
            [Pos2::new(bx, r.top() + 3.6), Pos2::new(bx, r.bottom())],
            Stroke::new(0.85, colors.accent.gamma_multiply(0.65)),
        );
    }
    let _ = c;
}

fn paint_namespace_structure_icon(
    painter: &egui::Painter,
    rect: Rect,
    keyword: &str,
    colors: IconColors,
    stroke: Stroke,
) -> bool {
    let c = rect.center();
    match keyword {
        "package" | "library package" => {
            let tab = Rect::from_min_max(
                Pos2::new(rect.left() + 1.0, rect.top() + 1.8),
                Pos2::new(rect.left() + rect.width() * 0.48, rect.top() + 4.4),
            );
            let body = Rect::from_min_max(
                Pos2::new(rect.left() + 1.0, rect.top() + 3.8),
                Pos2::new(rect.right() - 1.0, rect.bottom() - 1.6),
            );
            painter.rect_filled(tab, CornerRadius::ZERO, colors.subtle_bg);
            painter.rect_stroke(tab, CornerRadius::ZERO, stroke, StrokeKind::Inside);
            painter.rect_filled(body, CornerRadius::ZERO, colors.fill);
            painter.rect_stroke(body, CornerRadius::ZERO, stroke, StrokeKind::Inside);
            if keyword == "library package" {
                let bx = body.left() + body.width() * 0.3;
                painter.line_segment(
                    [
                        Pos2::new(bx, body.top() + 1.0),
                        Pos2::new(bx, body.bottom() - 1.0),
                    ],
                    stroke,
                );
            }
        }
        "comment" => {
            let r = rect.shrink2(Vec2::new(1.8, 1.8));
            let fold = 3.2;
            painter.add(Shape::convex_polygon(
                vec![
                    r.left_top(),
                    Pos2::new(r.right() - fold, r.top()),
                    Pos2::new(r.right(), r.top() + fold),
                    r.right_bottom(),
                    r.left_bottom(),
                ],
                colors.fill,
                stroke,
            ));
            painter.line_segment(
                [
                    Pos2::new(r.right() - fold, r.top()),
                    Pos2::new(r.right() - fold, r.top() + fold),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(r.right() - fold, r.top() + fold),
                    Pos2::new(r.right(), r.top() + fold),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(r.left() + 2.0, c.y + 0.5),
                    Pos2::new(r.right() - 2.0, c.y + 0.5),
                ],
                Stroke::new(0.9, colors.accent),
            );
            painter.line_segment(
                [
                    Pos2::new(r.left() + 2.0, c.y + 2.8),
                    Pos2::new(r.right() - 3.5, c.y + 2.8),
                ],
                Stroke::new(0.9, colors.accent),
            );
        }
        "import" => {
            painter.line_segment(
                [Pos2::new(rect.left() + 1.2, c.y), Pos2::new(c.x + 2.0, c.y)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(c.x + 2.0, c.y), Pos2::new(c.x - 0.8, c.y - 2.6)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(c.x + 2.0, c.y), Pos2::new(c.x - 0.8, c.y + 2.6)],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(rect.right() - 2.0, rect.top() + 2.0),
                    Pos2::new(rect.right() - 2.0, rect.bottom() - 2.0),
                ],
                stroke,
            );
        }
        "alias" => {
            painter.text(
                c,
                Align2::CENTER_CENTER,
                "::",
                FontId::monospace((rect.height() * 0.72).max(8.0)),
                colors.accent,
            );
        }
        "filter" => {
            let pts = vec![
                Pos2::new(rect.left() + 1.5, rect.top() + 2.2),
                Pos2::new(rect.right() - 1.5, rect.top() + 2.2),
                Pos2::new(c.x + 1.3, c.y + 0.8),
                Pos2::new(c.x + 1.3, rect.bottom() - 1.8),
                Pos2::new(c.x - 1.3, rect.bottom() - 2.6),
                Pos2::new(c.x - 1.3, c.y + 0.8),
            ];
            painter.add(Shape::convex_polygon(pts, colors.fill, stroke));
        }
        "item" => {
            let r = rect.width().min(rect.height()) * 0.4;
            let pts = vec![
                Pos2::new(c.x, c.y - r),
                Pos2::new(c.x + r, c.y),
                Pos2::new(c.x, c.y + r),
                Pos2::new(c.x - r, c.y),
            ];
            painter.add(Shape::convex_polygon(pts, colors.fill, stroke));
            painter.circle_filled(c, 1.4, colors.accent);
        }
        "enum" => {
            for dy in [-3.2f32, 0.0, 3.2] {
                painter.circle_filled(Pos2::new(rect.left() + 2.6, c.y + dy), 1.1, colors.accent);
                painter.line_segment(
                    [
                        Pos2::new(rect.left() + 5.0, c.y + dy),
                        Pos2::new(rect.right() - 1.8, c.y + dy),
                    ],
                    stroke,
                );
            }
        }
        "occurrence" => {
            let r = rect.width().min(rect.height()) * 0.38;
            painter.circle(c, r, colors.fill, stroke);
            painter.line_segment([c, Pos2::new(c.x, c.y - r * 0.6)], stroke);
            painter.line_segment([c, Pos2::new(c.x + r * 0.55, c.y + r * 0.2)], stroke);
        }
        "attribute" => {
            let r = rect.shrink2(Vec2::new(1.2, 3.4));
            painter.rect_filled(r, CornerRadius::same(2), colors.fill);
            painter.rect_stroke(r, CornerRadius::same(2), stroke, StrokeKind::Inside);
            painter.circle_filled(Pos2::new(r.left() + 3.0, c.y), 1.3, colors.accent);
            painter.line_segment(
                [
                    Pos2::new(r.left() + 5.5, c.y),
                    Pos2::new(r.right() - 2.0, c.y),
                ],
                stroke,
            );
        }
        _ => return false,
    }
    true
}

fn paint_port_connector_icon(
    painter: &egui::Painter,
    rect: Rect,
    keyword: &str,
    colors: IconColors,
    stroke: Stroke,
) -> bool {
    let c = rect.center();
    match keyword {
        "port" | "~port" => {
            let r = rect.shrink(2.0);
            painter.rect_filled(r, CornerRadius::same(1), colors.fill);
            painter.rect_stroke(r, CornerRadius::same(1), stroke, StrokeKind::Inside);
            painter.line_segment(
                [Pos2::new(c.x - 2.6, c.y), Pos2::new(c.x + 2.6, c.y)],
                stroke,
            );
            let (tip, back) = if keyword == "~port" {
                (c.x - 2.4, c.x + 0.1)
            } else {
                (c.x + 2.4, c.x - 0.1)
            };
            painter.line_segment([Pos2::new(tip, c.y), Pos2::new(back, c.y - 2.2)], stroke);
            painter.line_segment([Pos2::new(tip, c.y), Pos2::new(back, c.y + 2.2)], stroke);
        }
        "interface" => {
            let left_c = Pos2::new(rect.left() + 3.4, c.y);
            painter.circle(left_c, 2.2, colors.hollow_fill, stroke);
            painter.line_segment(
                [
                    Pos2::new(left_c.x + 2.2, c.y),
                    Pos2::new(rect.right() - 4.0, c.y),
                ],
                stroke,
            );
            let rx = rect.right() - 3.6;
            painter.line_segment(
                [Pos2::new(rx, c.y - 2.8), Pos2::new(rx + 2.0, c.y - 1.5)],
                stroke,
            );
            painter.line_segment([Pos2::new(rx, c.y - 2.8), Pos2::new(rx - 0.6, c.y)], stroke);
            painter.line_segment([Pos2::new(rx - 0.6, c.y), Pos2::new(rx, c.y + 2.8)], stroke);
            painter.line_segment(
                [Pos2::new(rx, c.y + 2.8), Pos2::new(rx + 2.0, c.y + 1.5)],
                stroke,
            );
        }
        "connection" => {
            let a = Rect::from_center_size(Pos2::new(rect.left() + 3.2, c.y), Vec2::splat(4.0));
            let b = Rect::from_center_size(Pos2::new(rect.right() - 3.2, c.y), Vec2::splat(4.0));
            painter.line_segment([a.right_center(), b.left_center()], stroke);
            painter.rect_filled(a, CornerRadius::ZERO, colors.accent);
            painter.rect_filled(b, CornerRadius::ZERO, colors.accent);
        }
        "allocation" => {
            let a = Rect::from_min_size(
                Pos2::new(rect.left() + 1.4, rect.top() + 1.8),
                Vec2::splat(4.6),
            );
            let b = Rect::from_min_size(
                Pos2::new(rect.right() - 6.0, rect.bottom() - 6.4),
                Vec2::splat(4.6),
            );
            painter.rect_filled(a, CornerRadius::ZERO, colors.fill);
            painter.rect_stroke(a, CornerRadius::ZERO, stroke, StrokeKind::Inside);
            painter.rect_filled(b, CornerRadius::same(1), colors.subtle_bg);
            painter.rect_stroke(b, CornerRadius::same(1), stroke, StrokeKind::Inside);
            painter.line_segment([a.right_bottom(), b.left_top()], stroke);
        }
        "flow" => {
            let p0 = Pos2::new(rect.left() + 1.5, c.y);
            let p1 = Pos2::new(rect.right() - 1.5, c.y);
            painter.line_segment([p0, p1 - Vec2::new(3.0, 0.0)], stroke);
            painter.add(Shape::convex_polygon(
                vec![
                    p1,
                    Pos2::new(p1.x - 4.8, c.y - 3.0),
                    Pos2::new(p1.x - 4.8, c.y + 3.0),
                ],
                colors.accent,
                Stroke::NONE,
            ));
        }
        _ => return false,
    }
    true
}

fn paint_behavior_icon(
    painter: &egui::Painter,
    rect: Rect,
    keyword: &str,
    cr: CornerRadius,
    colors: IconColors,
    stroke: Stroke,
) -> bool {
    let neutral_stroke = Stroke::new(1.25, colors.neutral_ink);
    let c = rect.center();
    match keyword {
        "start" => {
            painter.circle_filled(c, 4.2, colors.neutral_ink);
        }
        "done" => {
            painter.circle_stroke(c, 4.7, neutral_stroke);
            painter.circle_filled(c, 2.4, colors.neutral_ink);
        }
        "terminate" => {
            let r = 4.5;
            painter.circle(c, r, colors.fill, Stroke::new(1.25, colors.accent));
            let d = r * 0.62;
            painter.line_segment(
                [Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(c.x + d, c.y - d), Pos2::new(c.x - d, c.y + d)],
                stroke,
            );
        }
        "fork" | "join" => {
            let bar = Rect::from_center_size(c, Vec2::new(rect.width() - 2.4, 2.6));
            painter.rect_filled(bar, 1.0, colors.neutral_ink);
            let (single_top, single_bot) = if keyword == "fork" {
                (rect.top() + 1.5, bar.top())
            } else {
                (bar.bottom(), rect.bottom() - 1.5)
            };
            painter.line_segment(
                [Pos2::new(c.x, single_top), Pos2::new(c.x, single_bot)],
                neutral_stroke,
            );
            let (dual_a, dual_b) = if keyword == "fork" {
                (bar.bottom(), rect.bottom() - 1.5)
            } else {
                (rect.top() + 1.5, bar.top())
            };
            painter.line_segment(
                [Pos2::new(c.x - 3.0, dual_a), Pos2::new(c.x - 3.0, dual_b)],
                neutral_stroke,
            );
            painter.line_segment(
                [Pos2::new(c.x + 3.0, dual_a), Pos2::new(c.x + 3.0, dual_b)],
                neutral_stroke,
            );
        }
        "decide" | "merge" => {
            let r = rect.width().min(rect.height()) * 0.42;
            let pts = vec![
                Pos2::new(c.x, c.y - r),
                Pos2::new(c.x + r, c.y),
                Pos2::new(c.x, c.y + r),
                Pos2::new(c.x - r, c.y),
            ];
            painter.add(Shape::convex_polygon(pts, colors.fill, stroke));
            if keyword == "merge" {
                painter.circle_filled(c, 1.5, colors.accent);
            }
        }
        "accept" => {
            let r = rect.shrink2(Vec2::new(1.2, 2.2));
            let notch = r.left() + 3.2;
            painter.add(Shape::convex_polygon(
                vec![
                    r.left_top(),
                    r.right_top(),
                    r.right_bottom(),
                    r.left_bottom(),
                    Pos2::new(notch, c.y),
                ],
                colors.fill,
                stroke,
            ));
        }
        "send" => {
            let r = rect.shrink2(Vec2::new(1.2, 2.2));
            let tip = r.right() - 3.2;
            painter.add(Shape::convex_polygon(
                vec![
                    r.left_top(),
                    Pos2::new(tip, r.top()),
                    Pos2::new(r.right(), c.y),
                    Pos2::new(tip, r.bottom()),
                    r.left_bottom(),
                ],
                colors.fill,
                stroke,
            ));
        }
        "assign" => {
            painter.text(
                c,
                Align2::CENTER_CENTER,
                ":=",
                FontId::monospace((rect.height() * 0.65).max(8.0)),
                colors.accent,
            );
        }
        "if" => {
            let d = 3.2;
            let dc = Pos2::new(c.x, rect.top() + 4.4);
            painter.add(Shape::convex_polygon(
                vec![
                    Pos2::new(dc.x, dc.y - d),
                    Pos2::new(dc.x + d, dc.y),
                    Pos2::new(dc.x, dc.y + d),
                    Pos2::new(dc.x - d, dc.y),
                ],
                colors.fill,
                stroke,
            ));
            painter.line_segment(
                [
                    Pos2::new(dc.x - d * 0.5, dc.y + d * 0.5),
                    Pos2::new(c.x - 3.4, rect.bottom() - 1.6),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(dc.x + d * 0.5, dc.y + d * 0.5),
                    Pos2::new(c.x + 3.4, rect.bottom() - 1.6),
                ],
                stroke,
            );
        }
        "while" | "for" => {
            let r = 3.8;
            let pts: Vec<Pos2> = (0..12)
                .map(|i| {
                    let a = -0.3 + (i as f32 / 11.0) * (std::f32::consts::TAU * 0.82);
                    Pos2::new(c.x + a.cos() * r, c.y + a.sin() * r)
                })
                .collect();
            for w in pts.windows(2) {
                painter.line_segment([w[0], w[1]], stroke);
            }
            if let Some(&last) = pts.last() {
                painter.line_segment([last, Pos2::new(last.x - 2.6, last.y + 0.3)], stroke);
                painter.line_segment([last, Pos2::new(last.x - 0.5, last.y - 2.6)], stroke);
            }
        }
        "state" | "exhibit" => {
            let r = rect.shrink2(Vec2::new(1.3, 2.0));
            painter.rect_filled(r, cr, colors.fill);
            painter.rect_stroke(r, cr, stroke, StrokeKind::Inside);
            painter.circle_filled(Pos2::new(r.left() + 3.4, c.y), 1.5, colors.accent);
            painter.line_segment(
                [
                    Pos2::new(r.left() + 6.0, c.y),
                    Pos2::new(r.right() - 2.0, c.y),
                ],
                stroke,
            );
        }
        _ => return false,
    }
    true
}

fn paint_case_req_view_icon(
    painter: &egui::Painter,
    rect: Rect,
    keyword: &str,
    cr: CornerRadius,
    colors: IconColors,
    stroke: Stroke,
) -> bool {
    let c = rect.center();
    match keyword {
        "calc" => {
            let r = rect.shrink2(Vec2::new(1.2, 1.8));
            painter.rect_filled(r, cr, colors.fill);
            painter.rect_stroke(r, cr, stroke, StrokeKind::Inside);
            painter.text(
                c,
                Align2::CENTER_CENTER,
                "fx",
                FontId::monospace((rect.height() * 0.56).max(7.0)),
                colors.accent,
            );
        }
        "constraint" => {
            painter.text(
                c,
                Align2::CENTER_CENTER,
                "{}",
                FontId::monospace((rect.height() * 0.72).max(8.5)),
                colors.accent,
            );
        }
        "requirement" => {
            let r = rect.shrink2(Vec2::new(1.4, 1.6));
            painter.rect_filled(r, cr, colors.fill);
            painter.rect_stroke(r, cr, stroke, StrokeKind::Inside);
            painter.line_segment(
                [
                    Pos2::new(r.left() + 2.2, c.y + 0.2),
                    Pos2::new(c.x - 0.4, c.y + 2.6),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(c.x - 0.4, c.y + 2.6),
                    Pos2::new(r.right() - 2.0, c.y - 2.2),
                ],
                stroke,
            );
        }
        "concern" => {
            let r = rect.shrink2(Vec2::new(1.4, 1.6));
            painter.rect_filled(r, cr, colors.fill);
            painter.rect_stroke(r, cr, stroke, StrokeKind::Inside);
            painter.text(
                c,
                Align2::CENTER_CENTER,
                "!",
                FontId::proportional((rect.height() * 0.72).max(8.0)),
                colors.accent,
            );
        }
        "use case" => {
            draw_ellipse(
                painter,
                c,
                rect.width() * 0.46,
                rect.height() * 0.32,
                colors.fill,
                stroke,
            );
        }
        "case" => {
            draw_ellipse(
                painter,
                c,
                rect.width() * 0.46,
                rect.height() * 0.33,
                colors.fill,
                stroke,
            );
            painter.line_segment(
                [Pos2::new(c.x - 3.6, c.y), Pos2::new(c.x + 3.6, c.y)],
                Stroke::new(0.9, colors.accent),
            );
        }
        "analysis" => {
            let base = rect.bottom() - 2.0;
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(c.x - 4.4, base - 4.2), Pos2::new(c.x - 2.2, base)),
                0.0,
                colors.accent,
            );
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(c.x - 1.1, base - 8.2), Pos2::new(c.x + 1.1, base)),
                0.0,
                colors.accent,
            );
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(c.x + 2.2, base - 6.0), Pos2::new(c.x + 4.4, base)),
                0.0,
                colors.accent,
            );
        }
        "verification" => {
            let pts = vec![
                Pos2::new(c.x, rect.top() + 1.6),
                Pos2::new(rect.right() - 2.0, rect.top() + 3.4),
                Pos2::new(rect.right() - 2.6, c.y + 1.4),
                Pos2::new(c.x, rect.bottom() - 1.6),
                Pos2::new(rect.left() + 2.6, c.y + 1.4),
                Pos2::new(rect.left() + 2.0, rect.top() + 3.4),
            ];
            painter.add(Shape::convex_polygon(pts, colors.fill, stroke));
            painter.line_segment(
                [Pos2::new(c.x - 2.0, c.y), Pos2::new(c.x - 0.5, c.y + 1.8)],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(c.x - 0.5, c.y + 1.8),
                    Pos2::new(c.x + 2.4, c.y - 1.8),
                ],
                stroke,
            );
        }
        "actor" => {
            let head_c = Pos2::new(c.x, rect.top() + 3.3);
            painter.circle_stroke(head_c, 1.9, stroke);
            painter.line_segment(
                [Pos2::new(c.x, head_c.y + 1.9), Pos2::new(c.x, c.y + 2.2)],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(c.x - 3.3, head_c.y + 3.8),
                    Pos2::new(c.x + 3.3, head_c.y + 3.8),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(c.x, c.y + 2.2),
                    Pos2::new(c.x - 2.8, rect.bottom() - 1.6),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(c.x, c.y + 2.2),
                    Pos2::new(c.x + 2.8, rect.bottom() - 1.6),
                ],
                stroke,
            );
        }
        "subject" => {
            let r = rect.width().min(rect.height()) * 0.36;
            painter.circle(c, r, colors.fill, stroke);
            painter.circle_filled(c, 1.3, colors.accent);
        }
        "view" | "viewpoint" => {
            draw_ellipse(
                painter,
                c,
                rect.width() * 0.44,
                rect.height() * 0.25,
                colors.fill,
                stroke,
            );
            painter.circle_filled(c, 1.8, colors.accent);
        }
        "rendering" => {
            let r = rect.shrink(2.0);
            painter.rect_filled(r, CornerRadius::same(1), colors.fill);
            painter.rect_stroke(r, CornerRadius::same(1), stroke, StrokeKind::Inside);
            painter.line_segment(
                [Pos2::new(c.x, r.top()), Pos2::new(c.x, r.bottom())],
                stroke,
            );
            painter.line_segment(
                [Pos2::new(r.left(), c.y), Pos2::new(r.right(), c.y)],
                stroke,
            );
        }
        "metadata" => {
            painter.text(
                c,
                Align2::CENTER_CENTER,
                "@",
                FontId::proportional((rect.height() * 0.82).max(9.0)),
                colors.accent,
            );
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: Color32) -> f32 {
        0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32
    }

    #[test]
    fn light_and_dark_icon_palettes_maintain_high_contrast() {
        for cat in CatalogCategory::ALL_CREATE
            .into_iter()
            .chain(std::iter::once(CatalogCategory::Relationships))
        {
            let light = icon_palette(cat, "part", false);
            let dark = icon_palette(cat, "part", true);

            // Light mode must have bright fills & dark neutral ink (never dark blobs or white dots)
            assert!(
                luminance(light.fill) > 195.0,
                "light fill too dark for {cat:?}: {:?}",
                light.fill
            );
            assert!(
                luminance(light.hollow_fill) > 240.0,
                "light hollow fill must be near-white for {cat:?}"
            );
            assert!(
                luminance(light.neutral_ink) < 70.0,
                "light neutral ink too bright for {cat:?}: {:?}",
                light.neutral_ink
            );
            assert!(
                luminance(light.accent) < 150.0,
                "light accent lacks contrast for {cat:?}: {:?}",
                light.accent
            );

            // Dark mode must have dark fills & bright neutral ink
            assert!(
                luminance(dark.fill) < 60.0,
                "dark fill too bright for {cat:?}: {:?}",
                dark.fill
            );
            assert!(
                luminance(dark.neutral_ink) > 200.0,
                "dark neutral ink too dim for {cat:?}: {:?}",
                dark.neutral_ink
            );
            assert!(
                luminance(dark.accent) > 125.0,
                "dark accent lacks contrast for {cat:?}: {:?}",
                dark.accent
            );
        }
    }
}
