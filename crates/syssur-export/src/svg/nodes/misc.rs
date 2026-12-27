use super::*;

pub(super) fn render_misc_node(
    out: &mut String,
    node: &PositionedNode,
    meta: Option<&NodeMeta>,
    r: Rect2,
    fill: &'static str,
    is_container: bool,
    pal: &Palette,
) {
    match node.shape {
        NodeShape::PackageFolder => {
            let desired_tab_w = (node.label.chars().count() as f32 * 7.8 + 20.0).max(r.w * 0.32);
            let tab_w = desired_tab_w.clamp(72.0_f32.min(r.w), (r.w * 0.88).max(72.0_f32.min(r.w)));
            let body_y = r.y + PACKAGE_TAB_H;
            let body_h = (r.h - PACKAGE_TAB_H).max(16.0);
            let pkg_body_fill = if is_container {
                pal.pkg_container_fill
            } else {
                pal.pkg_fill
            };
            let _ = writeln!(
                out,
                r#"    <path d="M {x:.1} {body_y:.1} L {x:.1} {y:.1} L {tx:.1} {y:.1} L {tx2:.1} {body_y:.1} Z" fill="{tf}" stroke="{b}" stroke-width="1.3" />"#,
                x = r.x,
                y = r.y,
                tx = r.x + tab_w - 8.0,
                tx2 = r.x + tab_w,
                tf = pal.pkg_tab_fill,
                b = pal.pkg_border
            );
            let _ = writeln!(
                out,
                r#"    <rect x="{x:.1}" y="{body_y:.1}" width="{w:.1}" height="{body_h:.1}" fill="{pkg_body_fill}" stroke="{b}" stroke-width="1.3" />"#,
                x = r.x,
                w = r.w,
                b = pal.pkg_border
            );
            svg_text(
                out,
                r.x + (tab_w - 4.0) * 0.5,
                r.y + 5.0,
                SvgTextStyle::bold(12.0, pal.title, "middle"),
                &node.label,
            );
            if !is_container {
                let stereo = meta
                    .map(|m| m.stereotype.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or("«package»");
                svg_text(
                    out,
                    r.x + r.w * 0.5,
                    body_y + body_h * 0.5 - 5.0,
                    SvgTextStyle::normal(10.0, pal.pkg_stereo, "middle"),
                    stereo,
                );
            }
        }
        NodeShape::CaseOval => {
            let cx = r.x + r.w * 0.5;
            let cy = r.y + r.h * 0.5;
            let rx = r.w * 0.5;
            let ry = r.h * 0.5;
            let dash = dash_attr(is_variation_meta(meta));
            let _ = writeln!(
                out,
                r#"    <ellipse cx="{cx:.1}" cy="{cy:.1}" rx="{rx:.1}" ry="{ry:.1}" fill="{fill}" stroke="{b}" stroke-width="1.4"{dash} />"#,
                b = pal.border
            );
            let stereo = meta
                .map(|m| m.stereotype.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("«use case»");
            svg_text(
                out,
                cx,
                r.y + 7.0,
                SvgTextStyle::normal(10.0, pal.stereo, "middle"),
                stereo,
            );
            svg_text(
                out,
                cx,
                r.y + 21.0,
                SvgTextStyle::bold(12.5, pal.title, "middle").with_italic(is_abstract_meta(meta)),
                &format_node_title(node, meta),
            );
            if r.h >= 54.0 {
                if let Some(doc) = meta
                    .and_then(|m| m.doc.as_deref())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    let div_y = r.y + 37.0;
                    let inset = r.w * 0.12;
                    let _ = writeln!(
                        out,
                        r#"    <line x1="{:.1}" y1="{div_y:.1}" x2="{:.1}" y2="{div_y:.1}" stroke="{}" stroke-width="1" />"#,
                        r.x + inset,
                        r.x + r.w - inset,
                        pal.divider
                    );
                    svg_text(
                        out,
                        cx,
                        div_y + 3.0,
                        SvgTextStyle::normal(9.5, pal.attr_hdr, "middle"),
                        "objective",
                    );
                    svg_text(
                        out,
                        cx,
                        div_y + 17.0,
                        SvgTextStyle::normal(10.0, pal.attr_txt, "middle"),
                        &truncate_chars(doc, 40),
                    );
                }
            }
        }
        NodeShape::ActorStickFigure => {
            let cx = r.x + r.w * 0.5;
            let head_r = 9.0;
            let head_y = r.y + 14.0;
            let shoulder_y = head_y + head_r + 6.0;
            let hip_y = shoulder_y + 20.0;
            let foot_y = hip_y + 18.0;
            let stroke = pal.title;
            let _ = writeln!(
                out,
                r#"    <circle cx="{cx:.1}" cy="{head_y:.1}" r="{head_r:.1}" fill="none" stroke="{stroke}" stroke-width="1.6" />"#
            );
            let _ = writeln!(
                out,
                r#"    <line x1="{cx:.1}" y1="{:.1}" x2="{cx:.1}" y2="{hip_y:.1}" stroke="{stroke}" stroke-width="1.6" />"#,
                head_y + head_r
            );
            let _ = writeln!(
                out,
                r#"    <line x1="{:.1}" y1="{shoulder_y:.1}" x2="{:.1}" y2="{shoulder_y:.1}" stroke="{stroke}" stroke-width="1.6" />"#,
                cx - 14.0,
                cx + 14.0
            );
            let _ = writeln!(
                out,
                r#"    <line x1="{cx:.1}" y1="{hip_y:.1}" x2="{:.1}" y2="{foot_y:.1}" stroke="{stroke}" stroke-width="1.6" />"#,
                cx - 12.0
            );
            let _ = writeln!(
                out,
                r#"    <line x1="{cx:.1}" y1="{hip_y:.1}" x2="{:.1}" y2="{foot_y:.1}" stroke="{stroke}" stroke-width="1.6" />"#,
                cx + 12.0
            );
            svg_text(
                out,
                cx,
                foot_y + 5.0,
                SvgTextStyle::bold(11.5, pal.title, "middle").with_italic(is_abstract_meta(meta)),
                &format_node_title(node, meta),
            );
        }
        NodeShape::CommentNote => {
            let fold = 12.0f32.min(r.w * 0.2).min(r.h * 0.3);
            let x1 = r.x;
            let y1 = r.y;
            let x2 = r.x + r.w;
            let y2 = r.y + r.h;
            let _ = writeln!(
                out,
                r#"    <polygon points="{x1:.1},{y1:.1} {fx:.1},{y1:.1} {x2:.1},{fy:.1} {x2:.1},{y2:.1} {x1:.1},{y2:.1}" fill="{nf}" stroke="{b}" stroke-width="1.2" />"#,
                fx = x2 - fold,
                fy = y1 + fold,
                nf = pal.note_fill,
                b = pal.border
            );
            let _ = writeln!(
                out,
                r#"    <polyline points="{fx:.1},{y1:.1} {fx:.1},{fy:.1} {x2:.1},{fy:.1}" fill="none" stroke="{b}" stroke-width="1.1" />"#,
                fx = x2 - fold,
                fy = y1 + fold,
                b = pal.border
            );
            let stereo = meta
                .map(|m| m.stereotype.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("«comment»");
            svg_text(
                out,
                r.x + 8.0,
                r.y + 6.0,
                SvgTextStyle::normal(9.5, pal.stereo, "start"),
                stereo,
            );
            let body = meta.and_then(|m| m.doc.as_deref()).unwrap_or(&node.label);
            let mut lines: Vec<String> = Vec::new();
            if !body.is_empty() {
                lines.extend(body.lines().map(str::trim).map(str::to_string));
            }
            lines.extend(meta.into_iter().flat_map(|m| m.attributes.iter().cloned()));
            for (i, line) in lines.iter().take(5).enumerate() {
                svg_text(
                    out,
                    r.x + 8.0,
                    r.y + 21.0 + i as f32 * 13.5,
                    SvgTextStyle::normal(10.5, pal.attr_txt, "start"),
                    &truncate_chars(line, 46),
                );
            }
        }
        NodeShape::Lifeline => {
            let hdr_h = 44.0f32.min(r.h);
            let cx = r.x + r.w * 0.5;
            let _ = writeln!(
                out,
                r#"    <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{hdr_h:.1}" rx="3" fill="{fill}" stroke="{b}" stroke-width="1.4" />"#,
                r.x,
                r.y,
                r.w,
                b = pal.border
            );
            let stereo = meta
                .map(|m| m.stereotype.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("«part»");
            svg_text(
                out,
                cx,
                r.y + 5.0,
                SvgTextStyle::normal(10.0, pal.stereo, "middle"),
                stereo,
            );
            svg_text(
                out,
                cx,
                r.y + 19.0,
                SvgTextStyle::bold(12.5, pal.title, "middle").with_italic(is_abstract_meta(meta)),
                &format_node_title(node, meta),
            );
            if r.h > hdr_h + 6.0 {
                let _ = writeln!(
                    out,
                    r#"    <line x1="{cx:.1}" y1="{:.1}" x2="{cx:.1}" y2="{:.1}" stroke="{}" stroke-width="1.3" stroke-dasharray="6 4" />"#,
                    r.y + hdr_h,
                    r.y + r.h,
                    pal.border
                );
            }
        }
        _ => {}
    }
}
