use super::*;

pub(super) fn render_behavioral_or_card(
    out: &mut String,
    node: &PositionedNode,
    meta: Option<&NodeMeta>,
    r: Rect2,
    fill: &'static str,
    is_container: bool,
    pal: &Palette,
) {
    match node.shape {
        NodeShape::ActionBox => {
            render_action_box(out, node, meta, r, fill, is_container, pal);
        }
        NodeShape::StateBox => {
            render_state_box(out, node, meta, r, fill, is_container, pal);
        }
        NodeShape::RequirementCard | NodeShape::ConstraintCard => {
            render_card(out, node, meta, r, fill, pal);
        }
        _ => {}
    }
}

fn render_action_box(
    out: &mut String,
    node: &PositionedNode,
    meta: Option<&NodeMeta>,
    r: Rect2,
    fill: &'static str,
    is_container: bool,
    pal: &Palette,
) {
    let rx = 10.0;
    let is_abs = is_abstract_meta(meta);
    let dash = dash_attr(is_variation_meta(meta));
    let stereo = meta
        .map(|m| m.stereotype.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("«action»");
    let title = format_node_title(node, meta);
    let is_send = !is_container && stereo.contains("send");
    let is_accept_raw = !is_container && stereo.contains("accept");
    let is_time_trigger = is_accept_raw && is_time_trigger_label(&node.label);
    let is_accept_signal = is_accept_raw && !is_time_trigger;
    let notch = 16.0f32.min(r.w * 0.18).min(r.h * 0.35);

    if is_send {
        // Table 15: Send signal action — convex-right pentagon.
        let _ = writeln!(
            out,
            r#"    <polygon points="{:.1},{:.1} {:.1},{:.1} {:.1},{:.1} {:.1},{:.1} {:.1},{:.1}" fill="{fill}" stroke="{}" stroke-width="1.4"{dash} />"#,
            r.x,
            r.y,
            r.x + r.w - notch,
            r.y,
            r.x + r.w,
            r.y + r.h * 0.5,
            r.x + r.w - notch,
            r.y + r.h,
            r.x,
            r.y + r.h,
            pal.border
        );
    } else if is_accept_signal {
        // Table 15: Accept signal action — concave-left pentagon.
        let _ = writeln!(
            out,
            r#"    <polygon points="{:.1},{:.1} {:.1},{:.1} {:.1},{:.1} {:.1},{:.1} {:.1},{:.1}" fill="{fill}" stroke="{}" stroke-width="1.4"{dash} />"#,
            r.x,
            r.y,
            r.x + r.w,
            r.y,
            r.x + r.w,
            r.y + r.h,
            r.x,
            r.y + r.h,
            r.x + notch,
            r.y + r.h * 0.5,
            pal.border
        );
    } else {
        let _ = writeln!(
            out,
            r#"    <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="{rx:.1}" fill="{fill}" stroke="{}" stroke-width="1.4"{dash} />"#,
            r.x, r.y, r.w, r.h, pal.border
        );
        if is_time_trigger {
            draw_hourglass_svg(out, r.x + 16.0, r.y + r.h * 0.5, 6.5, pal.stereo);
        }
    }

    if is_container {
        svg_text(
            out,
            r.x + 10.0,
            r.y + 6.0,
            SvgTextStyle::bold(12.5, pal.title, "start").with_italic(is_abs),
            &format!("{stereo} {title}"),
        );
    } else {
        let cx = if is_accept_signal {
            r.x + (r.w + notch * 0.5) * 0.5
        } else if is_send {
            r.x + (r.w - notch * 0.5) * 0.5
        } else if is_time_trigger {
            r.x + (r.w + 18.0) * 0.5
        } else {
            r.x + r.w * 0.5
        };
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
            render_compartments(out, r, 39.0, attrs, 8, pal);
        }
    }
}

fn render_state_box(
    out: &mut String,
    node: &PositionedNode,
    meta: Option<&NodeMeta>,
    r: Rect2,
    fill: &'static str,
    is_container: bool,
    pal: &Palette,
) {
    let is_abs = is_abstract_meta(meta);
    let dash = dash_attr(is_variation_meta(meta));
    let _ = writeln!(
        out,
        r#"    <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="14" fill="{fill}" stroke="{}" stroke-width="1.4"{dash} />"#,
        r.x, r.y, r.w, r.h, pal.border
    );
    let stereo = meta
        .map(|m| m.stereotype.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("«state»");
    let title = format_node_title(node, meta);
    if is_container {
        svg_text(
            out,
            r.x + 12.0,
            r.y + 6.0,
            SvgTextStyle::bold(12.5, pal.title, "start").with_italic(is_abs),
            &format!("{stereo} {title}"),
        );
        if stereo.contains("parallel") {
            let sep_y = r.y + r.h * 0.55;
            let _ = writeln!(
                out,
                r#"    <line x1="{:.1}" y1="{sep_y:.1}" x2="{:.1}" y2="{sep_y:.1}" stroke="{}" stroke-width="1.1" stroke-dasharray="4 3" />"#,
                r.x + 6.0,
                r.x + r.w - 6.0,
                pal.divider
            );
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
            render_compartments(out, r, 38.0, attrs, 8, pal);
        }
    }
}

fn render_card(
    out: &mut String,
    node: &PositionedNode,
    meta: Option<&NodeMeta>,
    r: Rect2,
    fill: &'static str,
    pal: &Palette,
) {
    let is_def = meta.is_some_and(|m| m.is_def);
    let is_abs = is_abstract_meta(meta);
    let dash = dash_attr(is_variation_meta(meta));
    let rx = if is_def { 0.0 } else { 10.0 };
    let _ = writeln!(
        out,
        r#"    <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="{rx:.1}" fill="{fill}" stroke="{}" stroke-width="1.4"{dash} />"#,
        r.x, r.y, r.w, r.h, pal.border
    );
    let stereo = meta
        .map(|m| m.stereotype.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("«requirement»");
    let cx = r.x + r.w * 0.5;
    svg_text(
        out,
        cx,
        r.y + 5.0,
        SvgTextStyle::normal(10.0, pal.stereo, "middle"),
        stereo,
    );
    let id_badge = meta
        .and_then(|m| m.short_id.as_deref())
        .map(|sid| format!("<{sid}> "))
        .unwrap_or_default();
    let type_suffix = meta
        .and_then(|m| m.type_name.as_deref())
        .map(|tn| format!(" : {tn}"))
        .unwrap_or_default();
    let title = format!("{id_badge}{}{type_suffix}", node.label);
    svg_text(
        out,
        cx,
        r.y + 19.0,
        SvgTextStyle::bold(12.5, pal.title, "middle").with_italic(is_abs),
        &title,
    );
    let mut y_off = 37.0;
    if let Some(doc) = meta
        .and_then(|m| m.doc.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let div_y = r.y + y_off;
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
            "doc",
        );
        let max_chars = ((r.w - 16.0) / 6.1).floor().max(20.0) as usize;
        let mut lines: Vec<String> = Vec::new();
        for word in doc.split_whitespace() {
            if let Some(last) = lines.last_mut() {
                if last.chars().count() + 1 + word.chars().count() <= max_chars {
                    last.push(' ');
                    last.push_str(word);
                    continue;
                }
            }
            if lines.len() >= 5 {
                if let Some(last) = lines.last_mut() {
                    last.push('…');
                }
                break;
            }
            lines.push(word.to_string());
        }
        let mut line_y = div_y + 16.5;
        for line in &lines {
            svg_text(
                out,
                r.x + 8.0,
                line_y,
                SvgTextStyle::normal(10.0, pal.attr_txt, "start"),
                line,
            );
            line_y += 14.5;
        }
        y_off += 16.5 + (lines.len() as f32) * 14.5 + 5.0;
    }
    if let Some(attrs) = meta
        .map(|m| m.attributes.as_slice())
        .filter(|a| !a.is_empty())
    {
        render_compartments(out, r, y_off, attrs, 16, pal);
    }
}
