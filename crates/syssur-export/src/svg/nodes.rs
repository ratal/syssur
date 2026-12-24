use super::*;
use crate::diagram::format_node_title;

mod behavior;
mod control;
mod generic;
mod misc;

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
        | NodeShape::TerminateCross => {
            control::render_control_node(out, node, r, fill, direction, pal)
        }
        NodeShape::PackageFolder
        | NodeShape::CaseOval
        | NodeShape::ActorStickFigure
        | NodeShape::CommentNote
        | NodeShape::Lifeline => {
            misc::render_misc_node(out, node, meta, r, fill, is_container, pal)
        }
        NodeShape::ActionBox
        | NodeShape::StateBox
        | NodeShape::RequirementCard
        | NodeShape::ConstraintCard => {
            behavior::render_behavioral_or_card(out, node, meta, r, fill, is_container, pal)
        }
        NodeShape::GenericElement | NodeShape::PartBlock => {
            generic::render_generic_or_part_block(out, node, meta, r, fill, is_container, pal)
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
    let mut active_compartment = "attributes-compartment";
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
            active_compartment = if sec_name.ends_with("-compartment") {
                sec_name
            } else {
                match sec_name.to_ascii_lowercase().as_str() {
                    "documentation" | "doc" => "documentation-compartment",
                    "parts" => "parts-compartment",
                    "ports" => "ports-compartment",
                    "actions" => "actions-compartment",
                    "states" => "states-compartment",
                    "constraints" => "constraints-compartment",
                    "enums" => "enums-compartment",
                    "attributes" => "attributes-compartment",
                    "exposes" => "exposes-compartment",
                    "filters" => "filters-compartment",
                    _ => "attributes-compartment",
                }
            };
            y += sec_h;
            continue;
        }
        if y + row_h > bottom {
            break;
        }
        let max_chars = ((rect.w - 16.0) / 6.3).floor().max(12.0) as usize;
        let txt = truncate_chars(item, max_chars);
        let _ = writeln!(
            out,
            r#"    <g class="graphical-compartment-entry" data-compartment="{active_compartment}">"#
        );
        svg_text(
            out,
            rect.x + 8.0,
            y,
            SvgTextStyle::normal(10.5, pal.attr_txt, "start"),
            &txt,
        );
        out.push_str("    </g>\n");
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
