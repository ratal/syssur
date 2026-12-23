use super::*;

pub(super) fn render_generic_or_part_block(
    out: &mut String,
    node: &PositionedNode,
    meta: Option<&NodeMeta>,
    r: Rect2,
    fill: &'static str,
    is_container: bool,
    pal: &Palette,
) {
    match node.shape {
        NodeShape::GenericElement => {
            let is_def = meta.is_some_and(|m| m.is_def);
            let is_abs = is_abstract_meta(meta);
            let is_dashed =
                meta.is_some_and(|m| m.stereotype.contains("ref ")) || is_variation_meta(meta);
            let dash = if is_dashed {
                r#" stroke-dasharray="5,3""#
            } else {
                ""
            };
            let rx = if is_def { 0.0 } else { 10.0 };
            let _ = writeln!(
                out,
                r#"    <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="{rx:.1}" fill="{fill}" stroke="{}" stroke-width="1.3"{dash} />"#,
                r.x, r.y, r.w, r.h, pal.border
            );
            let stereo = meta
                .map(|m| m.stereotype.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("«element»");
            let title = format_node_title(node, meta);
            if is_container {
                svg_text(
                    out,
                    r.x + 10.0,
                    r.y + 6.0,
                    SvgTextStyle::bold(12.5, pal.title, "start").with_italic(is_abs),
                    &format!("{stereo} {title}"),
                );
                if let Some(attrs) = meta
                    .map(|m| m.attributes.as_slice())
                    .filter(|a| !a.is_empty())
                {
                    render_compartments(out, r, 29.0, attrs, 6, pal);
                }
            } else {
                let cx = r.x + r.w * 0.5;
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
                    SvgTextStyle::bold(12.5, pal.title, "middle").with_italic(is_abs),
                    &title,
                );
                if let Some(attrs) = meta
                    .map(|m| m.attributes.as_slice())
                    .filter(|a| !a.is_empty())
                {
                    render_compartments(out, r, 39.0, attrs, 18, pal);
                }
            }
        }
        NodeShape::PartBlock => {
            let is_def = meta.is_some_and(|m| m.is_def);
            let is_abs = is_abstract_meta(meta);
            let is_ref = meta.is_some_and(|m| matches!(m.origin, FeatureOrigin::Inherited(_)))
                || is_variation_meta(meta);
            let rx = if is_def { 0.0 } else { 10.0 };
            let dash = dash_attr(is_ref);
            let (part_fill, part_border, part_stereo) = match (is_def, is_container) {
                (true, true) => (
                    pal.part_def_container_fill,
                    pal.part_def_border,
                    pal.part_def_stereo,
                ),
                (true, false) => (pal.part_def_fill, pal.part_def_border, pal.part_def_stereo),
                (false, true) => (
                    pal.part_usage_container_fill,
                    pal.part_usage_border,
                    pal.part_usage_stereo,
                ),
                (false, false) => (
                    pal.part_usage_fill,
                    pal.part_usage_border,
                    pal.part_usage_stereo,
                ),
            };
            let _ = writeln!(
                out,
                r#"    <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="{rx:.1}" fill="{part_fill}" stroke="{part_border}" stroke-width="1.3"{dash} />"#,
                r.x, r.y, r.w, r.h
            );
            let stereo = meta
                .map(|m| m.stereotype.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(if is_def { "«part def»" } else { "«part»" });
            let title = format_part_title(node, meta);
            if is_container {
                svg_text(
                    out,
                    r.x + 10.0,
                    r.y + 6.0,
                    SvgTextStyle::bold(12.5, pal.title, "start").with_italic(is_abs),
                    &format!("{stereo} {title}"),
                );
                if let Some(attrs) = meta
                    .map(|m| m.attributes.as_slice())
                    .filter(|a| a.iter().any(|l| l.starts_with("## ")))
                {
                    render_compartments(out, r, 28.0, attrs, 8, pal);
                }
            } else {
                let cx = r.x + r.w * 0.5;
                let has_sub = meta.is_some_and(|m| {
                    m.specializes.is_some()
                        || matches!(
                            m.origin,
                            FeatureOrigin::Subsetted(_) | FeatureOrigin::Redefined(_)
                        )
                });
                svg_text(
                    out,
                    cx,
                    r.y + 5.0,
                    SvgTextStyle::normal(10.0, part_stereo, "middle"),
                    stereo,
                );
                svg_text(
                    out,
                    cx,
                    r.y + 19.0,
                    SvgTextStyle::bold(12.5, pal.title, "middle").with_italic(is_abs),
                    &title,
                );
                if let Some(sp) = meta.and_then(|m| m.specializes.as_deref()) {
                    svg_text(
                        out,
                        cx,
                        r.y + 34.0,
                        SvgTextStyle::normal(10.0, pal.muted, "middle"),
                        &format!(":> {sp}"),
                    );
                }
                if let Some(attrs) = meta
                    .map(|m| m.attributes.as_slice())
                    .filter(|a| !a.is_empty())
                {
                    let name_comp_h = if has_sub {
                        PART_NAME_COMP_SUB_H
                    } else {
                        PART_NAME_COMP_H
                    };
                    if attrs.iter().any(|a| a.starts_with("## ")) {
                        render_compartments(out, r, name_comp_h, attrs, 14, pal);
                    } else {
                        let div_y = r.y + name_comp_h;
                        if div_y + 12.0 < r.y + r.h {
                            let _ = writeln!(
                                out,
                                r#"    <line x1="{:.1}" y1="{div_y:.1}" x2="{:.1}" y2="{div_y:.1}" stroke="{}" stroke-width="1" />"#,
                                r.x + 1.0,
                                r.x + r.w - 1.0,
                                pal.divider
                            );
                            svg_text(
                                out,
                                cx,
                                div_y + 3.0,
                                SvgTextStyle::normal(9.5, pal.attr_hdr, "middle"),
                                "attributes",
                            );
                            let max_chars = ((r.w - 16.0) / 6.5).floor().max(12.0) as usize;
                            let mut y = div_y + PART_ATTR_HEADER_H;
                            for attr in attrs.iter().take(MAX_VISIBLE_BLOCK_ATTRS) {
                                if y + PART_ATTR_ROW_H > r.y + r.h - PART_PARTS_DIV_PAD {
                                    break;
                                }
                                let txt = truncate_chars(attr, max_chars);
                                svg_text(
                                    out,
                                    r.x + 8.0,
                                    y,
                                    SvgTextStyle::mono(10.5, pal.attr_txt, "start"),
                                    &txt,
                                );
                                y += PART_ATTR_ROW_H;
                            }
                            if attrs.len() > MAX_VISIBLE_BLOCK_ATTRS && y + 12.0 <= r.y + r.h {
                                svg_text(
                                    out,
                                    r.x + 8.0,
                                    y,
                                    SvgTextStyle::normal(9.5, pal.muted, "start"),
                                    &format!("+{} more", attrs.len() - MAX_VISIBLE_BLOCK_ATTRS),
                                );
                            }
                        }
                    }
                }
            }
        }
        _ => {}
    }
}
fn format_part_title(node: &PositionedNode, meta: Option<&NodeMeta>) -> String {
    let base = match meta.and_then(|m| m.type_name.as_deref()) {
        Some(tn) => format!("{} : {tn}", node.label),
        None => node.label.clone(),
    };
    match meta.and_then(|m| m.multiplicity) {
        Some(mult) => format!("{base} [{mult}]"),
        None => base,
    }
}
