use super::*;

#[derive(Clone, Copy)]
pub(super) enum ArrowStyle {
    None,
    OpenV,
    FilledTriangle,
    HollowTriangle,
    FilledDiamondStart,
    CirclePlusStart,
}

pub(super) fn edge_style(kind: RelationshipKind, light: bool) -> (&'static str, bool, ArrowStyle) {
    let color = if light {
        match kind {
            RelationshipKind::Interface => "#0f766e",
            RelationshipKind::Connection => "#2563eb",
            RelationshipKind::Flow | RelationshipKind::SuccessionFlow => "#0284c7",
            RelationshipKind::Message => "#0369a1",
            RelationshipKind::Binding => "#0d9488",
            RelationshipKind::Succession => "#0284c7",
            RelationshipKind::Transition => "#7c3aed",
            RelationshipKind::Satisfy => "#b45309",
            RelationshipKind::Verify => "#15803d",
            RelationshipKind::Allocate => "#6d28d9",
            RelationshipKind::Dependency => "#475569",
            RelationshipKind::Annotation => "#a16207",
            RelationshipKind::Import => "#0369a1",
            RelationshipKind::Expose => "#0284c7",
            RelationshipKind::Membership => "#475569",
            RelationshipKind::Include => "#1d4ed8",
            RelationshipKind::Frame => "#0f766e",
            RelationshipKind::Specialization => "#b45309",
            RelationshipKind::Causation => "#dc2626",
            RelationshipKind::Derivation => "#c2410c",
            RelationshipKind::Refinement => "#0f766e",
            _ => "#475569",
        }
    } else {
        match kind {
            RelationshipKind::Interface => "#64d2af",
            RelationshipKind::Connection => "#87aff0",
            RelationshipKind::Flow | RelationshipKind::SuccessionFlow => "#50dcf0",
            RelationshipKind::Message => "#82d2f5",
            RelationshipKind::Binding => "#78cda5",
            RelationshipKind::Succession => "#afe1f5",
            RelationshipKind::Transition => "#c396fa",
            RelationshipKind::Satisfy => "#ebb950",
            RelationshipKind::Verify => "#73e191",
            RelationshipKind::Allocate => "#b991f5",
            RelationshipKind::Dependency => "#a5afbe",
            RelationshipKind::Annotation => "#d7c387",
            RelationshipKind::Import => "#8cb9e1",
            RelationshipKind::Expose => "#64c3eb",
            RelationshipKind::Membership => "#c8d2e1",
            RelationshipKind::Include => "#91b9f5",
            RelationshipKind::Frame => "#9bd2b9",
            RelationshipKind::Specialization => "#dcb96e",
            RelationshipKind::Causation => "#f06e6e",
            RelationshipKind::Derivation => "#f5af4b",
            RelationshipKind::Refinement => "#5ad7c8",
            _ => "#a0a0a0",
        }
    };
    let spec = crate::diagram::metaclass_spec::edge_style_for(kind);
    let is_dashed = spec.line == crate::diagram::metaclass_spec::LineStyle::Dashed;
    let arrow = match spec.arrow {
        crate::diagram::metaclass_spec::EdgeArrowSpec::None => ArrowStyle::None,
        crate::diagram::metaclass_spec::EdgeArrowSpec::OpenV => ArrowStyle::OpenV,
        crate::diagram::metaclass_spec::EdgeArrowSpec::FilledTriangle => ArrowStyle::FilledTriangle,
        crate::diagram::metaclass_spec::EdgeArrowSpec::HollowTriangle => ArrowStyle::HollowTriangle,
        crate::diagram::metaclass_spec::EdgeArrowSpec::FilledDiamondStart => {
            ArrowStyle::FilledDiamondStart
        }
        crate::diagram::metaclass_spec::EdgeArrowSpec::CirclePlusStart => {
            ArrowStyle::CirclePlusStart
        }
    };
    (color, is_dashed, arrow)
}

pub(super) fn render_edge_geom(out: &mut String, edge: &RoutedEdge, pal: &Palette) {
    if edge.waypoints.len() < 2 {
        return;
    }
    let (color, is_dashed, arrow) = edge_style(edge.kind, pal.light_mode);
    let points_attr: String = edge
        .waypoints
        .iter()
        .map(|p| format!("{:.1},{:.1}", p.x, p.y))
        .collect::<Vec<_>>()
        .join(" ");
    let dash_attr = if is_dashed {
        r#" stroke-dasharray="6 4""#
    } else {
        ""
    };
    let _ = writeln!(
        out,
        r#"    <polyline points="{points_attr}" fill="none" stroke="{color}" stroke-width="1.6"{dash_attr} />"#
    );

    if matches!(
        edge.kind,
        RelationshipKind::Flow | RelationshipKind::SuccessionFlow
    ) {
        // Table 14: filled directional flow triangle at midpoint of longest segment.
        let mut best_seg = (edge.waypoints[0], edge.waypoints[1]);
        let mut best_lsq = -1.0f32;
        for seg in edge.waypoints.windows(2) {
            let dx = seg[1].x - seg[0].x;
            let dy = seg[1].y - seg[0].y;
            let lsq = dx * dx + dy * dy;
            if lsq > best_lsq {
                best_lsq = lsq;
                best_seg = (seg[0], seg[1]);
            }
        }
        if best_lsq >= 25.0 {
            let mid = syssur_layout::Point2 {
                x: (best_seg.0.x + best_seg.1.x) * 0.5,
                y: (best_seg.0.y + best_seg.1.y) * 0.5,
            };
            let dx = best_seg.1.x - best_seg.0.x;
            let dy = best_seg.1.y - best_seg.0.y;
            let len = (dx * dx + dy * dy).sqrt();
            let tip = syssur_layout::Point2 {
                x: mid.x + (dx / len) * 5.0,
                y: mid.y + (dy / len) * 5.0,
            };
            if let Some((a, b)) = arrowhead_wings(best_seg.0, tip, 9.5, 4.5) {
                let _ = writeln!(
                    out,
                    r#"    <polygon points="{:.1},{:.1} {:.1},{:.1} {:.1},{:.1}" fill="{color}" />"#,
                    tip.x, tip.y, a.0, a.1, b.0, b.1
                );
            }
        }
    }

    let n = edge.waypoints.len();
    let p_prev = edge.waypoints[n - 2];
    let p_end = edge.waypoints[n - 1];
    let p_start = edge.waypoints[0];
    let p_next = edge.waypoints[1];

    match arrow {
        ArrowStyle::None => {}
        ArrowStyle::OpenV => {
            if let Some((a, b)) = arrowhead_wings(p_prev, p_end, 9.0, 4.5) {
                let _ = writeln!(
                    out,
                    r#"    <polyline points="{:.1},{:.1} {:.1},{:.1} {:.1},{:.1}" fill="none" stroke="{color}" stroke-width="1.6" />"#,
                    a.0, a.1, p_end.x, p_end.y, b.0, b.1
                );
            }
        }
        ArrowStyle::FilledTriangle => {
            if let Some((a, b)) = arrowhead_wings(p_prev, p_end, 10.0, 4.8) {
                let _ = writeln!(
                    out,
                    r#"    <polygon points="{:.1},{:.1} {:.1},{:.1} {:.1},{:.1}" fill="{color}" />"#,
                    p_end.x, p_end.y, a.0, a.1, b.0, b.1
                );
            }
        }
        ArrowStyle::HollowTriangle => {
            if let Some((a, b)) = arrowhead_wings(p_prev, p_end, 11.0, 5.5) {
                let _ = writeln!(
                    out,
                    r#"    <polygon points="{:.1},{:.1} {:.1},{:.1} {:.1},{:.1}" fill="{}" stroke="{color}" stroke-width="1.6" />"#,
                    p_end.x, p_end.y, a.0, a.1, b.0, b.1, pal.bg
                );
            }
        }
        ArrowStyle::FilledDiamondStart => {
            let dx = p_start.x - p_next.x;
            let dy = p_start.y - p_next.y;
            let len = (dx * dx + dy * dy).sqrt();
            if len > 1e-3 {
                let ux = dx / len;
                let uy = dy / len;
                let px = -uy;
                let py = ux;
                let tip = (p_start.x, p_start.y);
                let back = (p_start.x - ux * 12.0, p_start.y - uy * 12.0);
                let mid_l = (
                    p_start.x - ux * 6.0 + px * 4.5,
                    p_start.y - uy * 6.0 + py * 4.5,
                );
                let mid_r = (
                    p_start.x - ux * 6.0 - px * 4.5,
                    p_start.y - uy * 6.0 - py * 4.5,
                );
                let _ = writeln!(
                    out,
                    r#"    <polygon points="{:.1},{:.1} {:.1},{:.1} {:.1},{:.1} {:.1},{:.1}" fill="{color}" />"#,
                    tip.0, tip.1, mid_l.0, mid_l.1, back.0, back.1, mid_r.0, mid_r.1
                );
            }
        }
        ArrowStyle::CirclePlusStart => {
            let dx = p_start.x - p_next.x;
            let dy = p_start.y - p_next.y;
            let len = (dx * dx + dy * dy).sqrt();
            if len > 1e-3 {
                let ux = dx / len;
                let uy = dy / len;
                let cx = p_start.x - ux * 6.0;
                let cy = p_start.y - uy * 6.0;
                let r = 5.0;
                let _ = writeln!(
                    out,
                    r#"    <circle cx="{cx:.1}" cy="{cy:.1}" r="{r:.1}" fill="{}" stroke="{color}" stroke-width="1.4" />"#,
                    pal.bg
                );
                let _ = writeln!(
                    out,
                    r#"    <line x1="{:.1}" y1="{cy:.1}" x2="{:.1}" y2="{cy:.1}" stroke="{color}" stroke-width="1.2" />"#,
                    cx - 3.0,
                    cx + 3.0
                );
                let _ = writeln!(
                    out,
                    r#"    <line x1="{cx:.1}" y1="{:.1}" x2="{cx:.1}" y2="{:.1}" stroke="{color}" stroke-width="1.2" />"#,
                    cy - 3.0,
                    cy + 3.0
                );
            }
        }
    }
}

pub(super) fn arrowhead_wings(
    from: syssur_layout::Point2,
    to: syssur_layout::Point2,
    len_back: f32,
    half_width: f32,
) -> Option<((f32, f32), (f32, f32))> {
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1e-3 {
        return None;
    }
    let ux = dx / len;
    let uy = dy / len;
    let px = -uy;
    let py = ux;
    let a = (
        to.x - ux * len_back + px * half_width,
        to.y - uy * len_back + py * half_width,
    );
    let b = (
        to.x - ux * len_back - px * half_width,
        to.y - uy * len_back - py * half_width,
    );
    Some((a, b))
}

pub(super) fn render_edge_label(out: &mut String, edge: &RoutedEdge, pal: &Palette) {
    if edge.waypoints.len() < 2 || (edge.guard.is_none() && edge.label.is_none()) {
        return;
    }
    let (color, _, _) = edge_style(edge.kind, pal.light_mode);
    let mut best_mid = edge.waypoints[edge.waypoints.len() / 2];
    let mut best_len = -1.0f32;
    for seg in edge.waypoints.windows(2) {
        let dx = seg[1].x - seg[0].x;
        let dy = seg[1].y - seg[0].y;
        let lsq = dx * dx + dy * dy;
        if lsq > best_len {
            best_len = lsq;
            best_mid = syssur_layout::Point2 {
                x: (seg[0].x + seg[1].x) * 0.5,
                y: (seg[0].y + seg[1].y) * 0.5,
            };
        }
    }

    let (txt, fg, border) = if let Some(ref g) = edge.guard {
        (format!("[{g}]"), pal.guard_fg, color)
    } else if let Some(ref lbl) = edge.label {
        (lbl.clone(), color, pal.pill_border)
    } else {
        return;
    };
    let is_binding_eq = edge.kind == RelationshipKind::Binding && txt == "=";
    let font_sz = if is_binding_eq { 12.5 } else { 10.5 };
    let ty = if is_binding_eq {
        best_mid.y
    } else if edge.kind == RelationshipKind::Message {
        best_mid.y - (font_sz * 0.5 + 9.0)
    } else {
        best_mid.y - 4.0
    };
    if is_binding_eq {
        let pw = font_sz * 1.15 + 4.0;
        let ph = font_sz + 2.0;
        let _ = writeln!(
            out,
            r#"    <rect x="{:.1}" y="{:.1}" width="{pw:.1}" height="{ph:.1}" rx="2" fill="{}" />"#,
            best_mid.x - pw * 0.5,
            ty - ph * 0.5,
            pal.bg
        );
        svg_text(
            out,
            best_mid.x,
            ty - font_sz * 0.5,
            SvgTextStyle::bold(font_sz, fg, "middle"),
            &txt,
        );
    } else {
        let pw = (txt.chars().count() as f32 * font_sz * 0.62 + 10.0).max(28.0);
        let ph = font_sz + 6.0;
        let _ = writeln!(
            out,
            r#"    <rect x="{:.1}" y="{:.1}" width="{pw:.1}" height="{ph:.1}" rx="3" fill="{}" stroke="{border}" stroke-width="0.9" />"#,
            best_mid.x - pw * 0.5,
            ty - ph * 0.5,
            pal.pill_bg
        );
        svg_text(
            out,
            best_mid.x,
            ty - font_sz * 0.5,
            SvgTextStyle::mono(font_sz, fg, "middle"),
            &txt,
        );
    }
}
