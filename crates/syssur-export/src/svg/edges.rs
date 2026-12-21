use super::*;

#[derive(Clone, Copy)]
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
            RelationshipKind::Membership | RelationshipKind::ReferenceMembership => "#475569",
            RelationshipKind::Include => "#1d4ed8",
            RelationshipKind::Frame => "#0f766e",
            RelationshipKind::Specialization
            | RelationshipKind::FeatureTyping
            | RelationshipKind::Subsetting
            | RelationshipKind::Redefinition
            | RelationshipKind::ReferenceSubsetting => "#b45309",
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
            RelationshipKind::Membership | RelationshipKind::ReferenceMembership => "#c8d2e1",
            RelationshipKind::Include => "#91b9f5",
            RelationshipKind::Frame => "#9bd2b9",
            RelationshipKind::Specialization
            | RelationshipKind::FeatureTyping
            | RelationshipKind::Subsetting
            | RelationshipKind::Redefinition
            | RelationshipKind::ReferenceSubsetting => "#dcb96e",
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
        crate::diagram::metaclass_spec::EdgeArrowSpec::HollowTriangleColon => {
            ArrowStyle::HollowTriangleColon
        }
        crate::diagram::metaclass_spec::EdgeArrowSpec::HollowTriangleBar => {
            ArrowStyle::HollowTriangleBar
        }
        crate::diagram::metaclass_spec::EdgeArrowSpec::HollowTriangleDoubleColon => {
            ArrowStyle::HollowTriangleDoubleColon
        }
        crate::diagram::metaclass_spec::EdgeArrowSpec::FilledDiamondStart => {
            ArrowStyle::FilledDiamondStart
        }
        crate::diagram::metaclass_spec::EdgeArrowSpec::HollowDiamondStart => {
            ArrowStyle::HollowDiamondStart
        }
        crate::diagram::metaclass_spec::EdgeArrowSpec::CirclePlusStart => {
            ArrowStyle::CirclePlusStart
        }
    };
    (color, is_dashed, arrow)
}

pub(super) fn render_edge_geom(
    out: &mut String,
    edge_idx: usize,
    edge: &RoutedEdge,
    all_edges: &[RoutedEdge],
    pal: &Palette,
) {
    if edge.waypoints.len() < 2 {
        return;
    }
    let (color, is_dashed, arrow) = edge_style(edge.kind, pal.light_mode);
    let dash_attr = if is_dashed {
        r#" stroke-dasharray="6 4""#
    } else {
        ""
    };
    let jump_r = 4.5_f32;
    let mut path_d: Option<String> = None;
    for (seg_idx, seg) in edge.waypoints.windows(2).enumerate() {
        let (a, b) = (seg[0], seg[1]);
        let mut crossings =
            syssur_layout::horizontal_segment_crossings(edge_idx, a, b, all_edges, jump_r);
        if crossings.is_empty() {
            if let Some(ref mut d) = path_d {
                let _ = write!(d, " L {:.1},{:.1}", b.x, b.y);
            }
            continue;
        }
        let d = path_d.get_or_insert_with(|| {
            let mut s = format!("M {:.1},{:.1}", edge.waypoints[0].x, edge.waypoints[0].y);
            for prev in &edge.waypoints[1..=seg_idx] {
                let _ = write!(s, " L {:.1},{:.1}", prev.x, prev.y);
            }
            s
        });
        let going_right = b.x >= a.x;
        if !going_right {
            crossings.reverse();
        }
        let sweep = u8::from(going_right);
        for cx in crossings {
            let (entry_x, exit_x) = if going_right {
                (cx - jump_r, cx + jump_r)
            } else {
                (cx + jump_r, cx - jump_r)
            };
            let _ = write!(
                d,
                " L {entry_x:.1},{:.1} A {jump_r:.1},{jump_r:.1} 0 0,{sweep} {exit_x:.1},{:.1}",
                a.y, a.y
            );
        }
        let _ = write!(d, " L {:.1},{:.1}", b.x, b.y);
    }
    if let Some(d) = path_d {
        let _ = writeln!(
            out,
            r#"    <path d="{d}" fill="none" stroke="{color}" stroke-width="1.6"{dash_attr} />"#
        );
    } else {
        let points_attr: String = edge
            .waypoints
            .iter()
            .map(|p| format!("{:.1},{:.1}", p.x, p.y))
            .collect::<Vec<_>>()
            .join(" ");
        let _ = writeln!(
            out,
            r#"    <polyline points="{points_attr}" fill="none" stroke="{color}" stroke-width="1.6"{dash_attr} />"#
        );
    }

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
        ArrowStyle::HollowTriangleColon => {
            if let Some((a, b)) = arrowhead_wings(p_prev, p_end, 11.0, 5.5) {
                let _ = writeln!(
                    out,
                    r#"    <polygon points="{:.1},{:.1} {:.1},{:.1} {:.1},{:.1}" fill="{}" stroke="{color}" stroke-width="1.6" />"#,
                    p_end.x, p_end.y, a.0, a.1, b.0, b.1, pal.bg
                );
            }
            if let Some(((ux, uy), (px, py))) = unit_dir_and_perp(p_prev, p_end) {
                let bx = p_end.x - ux * 15.5;
                let by = p_end.y - uy * 15.5;
                for sign in [-1.0f32, 1.0f32] {
                    let _ = writeln!(
                        out,
                        r#"    <circle cx="{:.1}" cy="{:.1}" r="1.8" fill="{color}" />"#,
                        bx + px * 3.8 * sign,
                        by + py * 3.8 * sign
                    );
                }
            }
        }
        ArrowStyle::HollowTriangleBar => {
            if let Some((a, b)) = arrowhead_wings(p_prev, p_end, 11.0, 5.5) {
                let _ = writeln!(
                    out,
                    r#"    <polygon points="{:.1},{:.1} {:.1},{:.1} {:.1},{:.1}" fill="{}" stroke="{color}" stroke-width="1.6" />"#,
                    p_end.x, p_end.y, a.0, a.1, b.0, b.1, pal.bg
                );
            }
            if let Some(((ux, uy), (px, py))) = unit_dir_and_perp(p_prev, p_end) {
                let bx = p_end.x - ux * 16.5;
                let by = p_end.y - uy * 16.5;
                let _ = writeln!(
                    out,
                    r#"    <line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke="{color}" stroke-width="1.6" />"#,
                    bx - px * 6.0,
                    by - py * 6.0,
                    bx + px * 6.0,
                    by + py * 6.0
                );
            }
        }
        ArrowStyle::HollowTriangleDoubleColon => {
            if let Some((a, b)) = arrowhead_wings(p_prev, p_end, 11.0, 5.5) {
                let _ = writeln!(
                    out,
                    r#"    <polygon points="{:.1},{:.1} {:.1},{:.1} {:.1},{:.1}" fill="{}" stroke="{color}" stroke-width="1.6" />"#,
                    p_end.x, p_end.y, a.0, a.1, b.0, b.1, pal.bg
                );
            }
            if let Some(((ux, uy), (px, py))) = unit_dir_and_perp(p_prev, p_end) {
                for dist in [15.5f32, 21.0f32] {
                    let bx = p_end.x - ux * dist;
                    let by = p_end.y - uy * dist;
                    for sign in [-1.0f32, 1.0f32] {
                        let _ = writeln!(
                            out,
                            r#"    <circle cx="{:.1}" cy="{:.1}" r="1.7" fill="{color}" />"#,
                            bx + px * 3.8 * sign,
                            by + py * 3.8 * sign
                        );
                    }
                }
            }
        }
        ArrowStyle::FilledDiamondStart => {
            if let Some(((ux, uy), (px, py))) = unit_dir_and_perp(p_next, p_start) {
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
        ArrowStyle::HollowDiamondStart => {
            if let Some(((ux, uy), (px, py))) = unit_dir_and_perp(p_next, p_start) {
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
                    r#"    <polygon points="{:.1},{:.1} {:.1},{:.1} {:.1},{:.1} {:.1},{:.1}" fill="{}" stroke="{color}" stroke-width="1.5" />"#,
                    tip.0, tip.1, mid_l.0, mid_l.1, back.0, back.1, mid_r.0, mid_r.1, pal.bg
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
    let has_ends = edge.end_labels.as_ref().is_some_and(|e| !e.is_empty());
    if edge.waypoints.len() < 2 || (edge.guard.is_none() && edge.label.is_none() && !has_ends) {
        return;
    }
    let (color, _, _) = edge_style(edge.kind, pal.light_mode);
    if edge.guard.is_some() || edge.label.is_some() {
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
    if let Some(ref ends) = edge.end_labels {
        render_edge_end_labels(out, &edge.waypoints, ends, color, pal);
    }
}

fn polyline_end_anchor(
    waypoints: &[syssur_layout::Point2],
    from_start: bool,
) -> Option<(syssur_layout::Point2, f32, f32)> {
    let iter_pts: Vec<syssur_layout::Point2> = if from_start {
        waypoints.to_vec()
    } else {
        waypoints.iter().copied().rev().collect()
    };
    let mut total_len = 0.0f32;
    for seg in iter_pts.windows(2) {
        let dx = seg[1].x - seg[0].x;
        let dy = seg[1].y - seg[0].y;
        total_len += (dx * dx + dy * dy).sqrt();
    }
    if total_len < 16.0 {
        return None;
    }
    let mut rem = (total_len * 0.18).clamp(12.0, 22.0).min(total_len * 0.32);
    for seg in iter_pts.windows(2) {
        let dx = seg[1].x - seg[0].x;
        let dy = seg[1].y - seg[0].y;
        let slen = (dx * dx + dy * dy).sqrt();
        if slen < 1e-3 {
            continue;
        }
        let ux = dx / slen;
        let uy = dy / slen;
        if rem <= slen {
            return Some((
                syssur_layout::Point2 {
                    x: seg[0].x + ux * rem,
                    y: seg[0].y + uy * rem,
                },
                ux,
                uy,
            ));
        }
        rem -= slen;
    }
    None
}

fn render_single_end_label(
    out: &mut String,
    waypoints: &[syssur_layout::Point2],
    from_start: bool,
    role: Option<&str>,
    mult: Option<&str>,
    color: &str,
    pal: &Palette,
) {
    if role.is_none() && mult.is_none() {
        return;
    }
    let Some((anchor, ux, uy)) = polyline_end_anchor(waypoints, from_start) else {
        return;
    };
    let font_sz = 9.5f32;
    let draw_item = |out: &mut String, x: f32, y: f32, text_anchor: &str, txt: &str| {
        let w = (txt.chars().count() as f32 * font_sz * 0.62 + 4.0).max(12.0);
        let h = font_sz + 2.5;
        let rx = match text_anchor {
            "end" => x - w + 2.0,
            "middle" => x - w * 0.5,
            _ => x - 2.0,
        };
        let _ = writeln!(
            out,
            r#"    <rect x="{rx:.1}" y="{:.1}" width="{w:.1}" height="{h:.1}" rx="2" fill="{}" />"#,
            y - 1.0,
            pal.bg
        );
        svg_text(
            out,
            x,
            y,
            SvgTextStyle::mono(font_sz, color, text_anchor),
            txt,
        );
    };
    if ux.abs() >= uy.abs() {
        let text_anchor = if ux >= 0.0 { "start" } else { "end" };
        if let Some(r) = role {
            draw_item(out, anchor.x, anchor.y - 13.0, text_anchor, r);
        }
        if let Some(m) = mult {
            draw_item(out, anchor.x, anchor.y + 4.0, text_anchor, m);
        }
    } else {
        if let Some(r) = role {
            draw_item(out, anchor.x - 6.0, anchor.y - 5.0, "end", r);
        }
        if let Some(m) = mult {
            draw_item(out, anchor.x + 6.0, anchor.y - 5.0, "start", m);
        }
    }
}

fn render_edge_end_labels(
    out: &mut String,
    waypoints: &[syssur_layout::Point2],
    ends: &syssur_model::EdgeEndLabels,
    color: &str,
    pal: &Palette,
) {
    render_single_end_label(
        out,
        waypoints,
        true,
        ends.source_role.as_deref(),
        ends.source_multiplicity.as_deref(),
        color,
        pal,
    );
    render_single_end_label(
        out,
        waypoints,
        false,
        ends.target_role.as_deref(),
        ends.target_multiplicity.as_deref(),
        color,
        pal,
    );
}

fn unit_dir_and_perp(
    from: syssur_layout::Point2,
    to: syssur_layout::Point2,
) -> Option<((f32, f32), (f32, f32))> {
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    let len = (dx * dx + dy * dy).sqrt();
    if len <= 1e-3 {
        return None;
    }
    let ux = dx / len;
    let uy = dy / len;
    Some(((ux, uy), (-uy, ux)))
}
