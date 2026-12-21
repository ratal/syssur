use super::*;
use crate::diagram::format_node_title;

pub(super) struct SvgTextStyle<'a> {
    size: f32,
    fill: &'a str,
    anchor: &'a str,
    weight: &'a str,
    italic: bool,
    class: Option<&'a str>,
}

impl<'a> SvgTextStyle<'a> {
    pub(super) const fn normal(size: f32, fill: &'a str, anchor: &'a str) -> Self {
        Self {
            size,
            fill,
            anchor,
            weight: "normal",
            italic: false,
            class: None,
        }
    }

    pub(super) const fn bold(size: f32, fill: &'a str, anchor: &'a str) -> Self {
        Self {
            size,
            fill,
            anchor,
            weight: "bold",
            italic: false,
            class: None,
        }
    }

    pub(super) const fn mono(size: f32, fill: &'a str, anchor: &'a str) -> Self {
        Self {
            size,
            fill,
            anchor,
            weight: "normal",
            italic: false,
            class: Some("mono"),
        }
    }

    pub(super) const fn with_italic(mut self, italic: bool) -> Self {
        self.italic = italic;
        self
    }
}

fn is_abstract_meta(meta: Option<&NodeMeta>) -> bool {
    meta.is_some_and(|m| m.stereotype.contains("abstract"))
}

fn is_variation_meta(meta: Option<&NodeMeta>) -> bool {
    meta.is_some_and(|m| m.stereotype.contains("variation") || m.stereotype.contains("variant"))
}

fn is_time_trigger_label(label: &str) -> bool {
    let lower = label.trim_start().to_ascii_lowercase();
    let body = lower.strip_prefix("accept ").unwrap_or(&lower);
    body.starts_with("after ") || body.starts_with("at ")
}

fn draw_hourglass_svg(out: &mut String, cx: f32, cy: f32, half: f32, stroke: &str) {
    let _ = writeln!(
        out,
        r#"    <polygon points="{:.1},{:.1} {:.1},{:.1} {:.1},{:.1} {:.1},{:.1}" fill="none" stroke="{stroke}" stroke-width="1.3" />"#,
        cx - half,
        cy - half,
        cx + half,
        cy - half,
        cx - half,
        cy + half,
        cx + half,
        cy + half,
    );
}

fn dash_attr(dashed: bool) -> &'static str {
    if dashed {
        r#" stroke-dasharray="5 3""#
    } else {
        ""
    }
}

pub(super) fn svg_text(out: &mut String, x: f32, y_top: f32, style: SvgTextStyle<'_>, txt: &str) {
    let SvgTextStyle {
        size,
        fill,
        anchor,
        weight,
        italic,
        class,
    } = style;
    let baseline_y = y_top + size * 0.86;
    let class_attr = class
        .map(|c| format!(r#" class="{c}""#))
        .unwrap_or_default();
    let weight_attr = if weight == "normal" {
        String::new()
    } else {
        format!(r#" font-weight="{weight}""#)
    };
    let italic_attr = if italic {
        r#" font-style="italic""#
    } else {
        ""
    };
    let _ = writeln!(
        out,
        r#"    <text x="{x:.1}" y="{baseline_y:.1}" font-size="{size:.1}" fill="{fill}" text-anchor="{anchor}"{weight_attr}{italic_attr}{class_attr}>{}</text>"#,
        xml_escape(txt)
    );
}

pub(super) fn render_node(
    out: &mut String,
    node: &PositionedNode,
    meta: Option<&NodeMeta>,
    is_container: bool,
    direction: LayoutDirection,
    pal: &Palette,
) {
    let fill = if is_container {
        pal.container_fill
    } else {
        pal.node_fill
    };
    let r = node.rect;
    match node.shape {
        NodeShape::StartCircle
        | NodeShape::DoneBullseye
        | NodeShape::ForkJoinBar
        | NodeShape::DecideDiamond
        | NodeShape::MergeDiamond
        | NodeShape::TerminateCross => render_control_node(out, node, r, fill, direction, pal),
        NodeShape::PackageFolder
        | NodeShape::CaseOval
        | NodeShape::ActorStickFigure
        | NodeShape::CommentNote
        | NodeShape::Lifeline => render_misc_node(out, node, meta, r, fill, is_container, pal),
        NodeShape::ActionBox
        | NodeShape::StateBox
        | NodeShape::RequirementCard
        | NodeShape::ConstraintCard => {
            render_behavioral_or_card(out, node, meta, r, fill, is_container, pal)
        }
        NodeShape::GenericElement | NodeShape::PartBlock => {
            render_generic_or_part_block(out, node, meta, r, fill, is_container, pal)
        }
    }
    if let Some(uri) = meta.and_then(|m| m.icon_uri.as_deref()) {
        if r.w >= 28.0 && r.h >= 24.0 {
            let ix = r.x + r.w - 20.0;
            let iy = r.y + 4.0;
            let _ = writeln!(
                out,
                r#"    <image x="{ix:.1}" y="{iy:.1}" width="16" height="16" href="{}" />"#,
                xml_escape(uri)
            );
        }
    }
}

fn render_control_node(
    out: &mut String,
    node: &PositionedNode,
    r: Rect2,
    fill: &'static str,
    direction: LayoutDirection,
    pal: &Palette,
) {
    match node.shape {
        NodeShape::StartCircle => {
            let rad = (r.w.min(r.h) * 0.42).max(6.0);
            let cx = r.x + r.w * 0.5;
            let cy = r.y + r.h * 0.5;
            let _ = writeln!(
                out,
                r#"    <circle cx="{cx:.1}" cy="{cy:.1}" r="{rad:.1}" fill="{}" />"#,
                pal.ctrl_fg
            );
        }
        NodeShape::DoneBullseye => {
            let rad = (r.w.min(r.h) * 0.44).max(7.0);
            let inner = rad * 0.56;
            let cx = r.x + r.w * 0.5;
            let cy = r.y + r.h * 0.5;
            let _ = writeln!(
                out,
                r#"    <circle cx="{cx:.1}" cy="{cy:.1}" r="{rad:.1}" fill="none" stroke="{fg}" stroke-width="2" />"#,
                fg = pal.ctrl_fg
            );
            let _ = writeln!(
                out,
                r#"    <circle cx="{cx:.1}" cy="{cy:.1}" r="{inner:.1}" fill="{fg}" />"#,
                fg = pal.ctrl_fg
            );
        }
        NodeShape::ForkJoinBar => {
            let (bx, by, bw, bh) = if direction == LayoutDirection::TopToBottom {
                (r.x, r.y + r.h * 0.5 - 3.5, r.w, 7.0)
            } else {
                (r.x + r.w * 0.5 - 3.5, r.y, 7.0, r.h)
            };
            let _ = writeln!(
                out,
                r#"    <rect x="{bx:.1}" y="{by:.1}" width="{bw:.1}" height="{bh:.1}" rx="2" fill="{}" />"#,
                pal.ctrl_fg
            );
            svg_text(
                out,
                bx + bw + 6.0,
                by - 2.0,
                SvgTextStyle::normal(10.5, pal.muted, "start"),
                &node.label,
            );
        }
        NodeShape::DecideDiamond | NodeShape::MergeDiamond => {
            let cx = r.x + r.w * 0.5;
            let cy = r.y + r.h * 0.5;
            let _ = writeln!(
                out,
                r#"    <polygon points="{cx:.1},{top:.1} {right:.1},{cy:.1} {cx:.1},{bot:.1} {left:.1},{cy:.1}" fill="{fill}" stroke="{}" stroke-width="1.5" />"#,
                pal.border,
                top = r.y,
                right = r.x + r.w,
                bot = r.y + r.h,
                left = r.x
            );
            let lbl = if node.shape == NodeShape::DecideDiamond {
                "◇"
            } else {
                "M"
            };
            svg_text(
                out,
                cx,
                cy - 6.0,
                SvgTextStyle::bold(11.0, pal.title, "middle"),
                lbl,
            );
        }
        NodeShape::TerminateCross => {
            let _ = writeln!(
                out,
                r#"    <line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke="{fg}" stroke-width="2.2" />"#,
                r.x + 4.0,
                r.y + 4.0,
                r.x + r.w - 4.0,
                r.y + r.h - 4.0,
                fg = pal.ctrl_fg
            );
            let _ = writeln!(
                out,
                r#"    <line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke="{fg}" stroke-width="2.2" />"#,
                r.x + r.w - 4.0,
                r.y + 4.0,
                r.x + 4.0,
                r.y + r.h - 4.0,
                fg = pal.ctrl_fg
            );
        }
        _ => {}
    }
}

fn render_misc_node(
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
            for (i, line) in body.lines().take(5).enumerate() {
                svg_text(
                    out,
                    r.x + 8.0,
                    r.y + 21.0 + i as f32 * 13.5,
                    SvgTextStyle::normal(10.5, pal.attr_txt, "start"),
                    &truncate_chars(line.trim(), 46),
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

fn render_behavioral_or_card(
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
        NodeShape::StateBox => {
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
        NodeShape::RequirementCard | NodeShape::ConstraintCard => {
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
        _ => {}
    }
}

fn render_generic_or_part_block(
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

pub(super) fn render_compartments(
    out: &mut String,
    rect: Rect2,
    top_offset: f32,
    attrs: &[String],
    max_show: usize,
    pal: &Palette,
) {
    let mut y = rect.y + top_offset;
    let bottom = rect.y + rect.h;
    if y + 10.0 > bottom {
        return;
    }
    let _ = writeln!(
        out,
        r#"    <line x1="{:.1}" y1="{y:.1}" x2="{:.1}" y2="{y:.1}" stroke="{}" stroke-width="1" />"#,
        rect.x + 1.0,
        rect.x + rect.w - 1.0,
        pal.divider
    );
    y += 5.0;
    let row_h = 14.5;
    let sec_h = 12.5;
    let cx = rect.x + rect.w * 0.5;
    for (idx, item) in attrs.iter().take(max_show).enumerate() {
        if let Some(sec_name) = item.strip_prefix("## ") {
            if idx > 0 {
                if y + 4.0 > bottom {
                    break;
                }
                let _ = writeln!(
                    out,
                    r#"    <line x1="{:.1}" y1="{y:.1}" x2="{:.1}" y2="{y:.1}" stroke="{}" stroke-width="1" />"#,
                    rect.x + 1.0,
                    rect.x + rect.w - 1.0,
                    pal.divider
                );
                y += 3.0;
            }
            if y + sec_h > bottom {
                break;
            }
            svg_text(
                out,
                cx,
                y,
                SvgTextStyle::normal(9.5, pal.attr_hdr, "middle"),
                sec_name,
            );
            y += sec_h;
            continue;
        }
        if y + row_h > bottom {
            break;
        }
        let max_chars = ((rect.w - 16.0) / 6.3).floor().max(12.0) as usize;
        let txt = truncate_chars(item, max_chars);
        svg_text(
            out,
            rect.x + 8.0,
            y,
            SvgTextStyle::normal(10.5, pal.attr_txt, "start"),
            &txt,
        );
        y += row_h;
    }
}

pub(super) fn render_ports(out: &mut String, node: &PositionedNode, pal: &Palette) {
    for port in &node.ports {
        render_port(out, port, pal);
    }
}

fn render_port(out: &mut String, port: &PositionedPort, pal: &Palette) {
    let px = port.anchor.x;
    let py = port.anchor.y;
    let sz = 9.0;
    let col = if port.is_conjugated {
        pal.port_conj
    } else {
        pal.port_fill
    };
    let _ = writeln!(
        out,
        r#"    <rect x="{:.1}" y="{:.1}" width="{sz:.1}" height="{sz:.1}" fill="{col}" stroke="{}" stroke-width="1" />"#,
        px - sz * 0.5,
        py - sz * 0.5,
        pal.border
    );

    let dir_txt = match port.direction {
        PortDirection::In => "→",
        PortDirection::Out => "←",
        PortDirection::InOut => "↔",
    };
    let lbl = match &port.type_label {
        Some(ty) => format!("{dir_txt} {}: {ty}", port.name),
        None => format!("{dir_txt} {}", port.name),
    };
    let (lx, ly, anchor) = match port.side {
        PortSide::Left => (px - 8.0, py - 5.0, "end"),
        PortSide::Right => (px + 8.0, py - 5.0, "start"),
        PortSide::Top => (px + 8.0, py - 15.0, "start"),
        PortSide::Bottom => (px + 8.0, py + 6.0, "start"),
    };
    svg_text(
        out,
        lx,
        ly,
        SvgTextStyle::mono(9.5, pal.muted, anchor),
        &lbl,
    );
}
