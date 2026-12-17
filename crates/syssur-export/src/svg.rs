use crate::diagram::sizing::{
    MAX_VISIBLE_BLOCK_ATTRS, PACKAGE_TAB_H, PART_ATTR_HEADER_H, PART_ATTR_ROW_H, PART_NAME_COMP_H,
    PART_NAME_COMP_SUB_H, PART_PARTS_DIV_PAD,
};
use crate::{DiagramScene, ExportTheme, NodeMeta};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use syssur_layout::{
    LayoutDirection, NodeShape, PortSide, PositionedNode, PositionedPort, Rect2, RoutedEdge,
};
use syssur_model::{FeatureOrigin, PortDirection, RelationshipKind};

#[derive(Clone, Copy, Debug)]
pub struct SvgOptions {
    pub theme: ExportTheme,
    pub padding: f32,
}

impl Default for SvgOptions {
    fn default() -> Self {
        Self {
            theme: ExportTheme::Light,
            padding: 28.0,
        }
    }
}

struct Palette {
    bg: &'static str,
    node_fill: &'static str,
    container_fill: &'static str,
    note_fill: &'static str,
    pkg_fill: &'static str,
    pkg_container_fill: &'static str,
    pkg_tab_fill: &'static str,
    pkg_border: &'static str,
    pkg_stereo: &'static str,
    part_def_fill: &'static str,
    part_def_container_fill: &'static str,
    part_def_border: &'static str,
    part_def_stereo: &'static str,
    part_usage_fill: &'static str,
    part_usage_container_fill: &'static str,
    part_usage_border: &'static str,
    part_usage_stereo: &'static str,
    border: &'static str,
    divider: &'static str,
    title: &'static str,
    stereo: &'static str,
    attr_hdr: &'static str,
    attr_txt: &'static str,
    muted: &'static str,
    pill_bg: &'static str,
    pill_border: &'static str,
    ctrl_fg: &'static str,
    port_fill: &'static str,
    port_conj: &'static str,
    guard_fg: &'static str,
    light_mode: bool,
}

fn palette(theme: ExportTheme) -> Palette {
    match theme {
        ExportTheme::Dark => Palette {
            bg: "#14181e",
            node_fill: "#242934",
            container_fill: "#1c222c",
            note_fill: "#343226",
            pkg_fill: "#303338",
            pkg_container_fill: "#2c2f34",
            pkg_tab_fill: "#3e4248",
            pkg_border: "#8a9098",
            pkg_stereo: "#b8bec6",
            part_def_fill: "#1c304e",
            part_def_container_fill: "#182a44",
            part_def_border: "#5898e8",
            part_def_stereo: "#87c3ff",
            part_usage_fill: "#1a382a",
            part_usage_container_fill: "#163226",
            part_usage_border: "#52ba80",
            part_usage_stereo: "#84dea8",
            border: "#687892",
            divider: "#45536b",
            title: "#f0f4f8",
            stereo: "#91b9f5",
            attr_hdr: "#a5bdd8",
            attr_txt: "#c6d4e8",
            muted: "#9aa5b8",
            pill_bg: "#141a22",
            pill_border: "#414c5e",
            ctrl_fg: "#e6eef8",
            port_fill: "#4b8ce8",
            port_conj: "#eb875f",
            guard_fg: "#ffe18c",
            light_mode: false,
        },
        ExportTheme::Light => Palette {
            bg: "#ffffff",
            node_fill: "#f8fafc",
            container_fill: "#f1f5f9",
            note_fill: "#fefce8",
            pkg_fill: "#f3f4f6",
            pkg_container_fill: "#ebedf0",
            pkg_tab_fill: "#d8dce2",
            pkg_border: "#6b7280",
            pkg_stereo: "#4b5563",
            part_def_fill: "#eff6ff",
            part_def_container_fill: "#dbeafe",
            part_def_border: "#2563eb",
            part_def_stereo: "#1d4ed8",
            part_usage_fill: "#ecfdf5",
            part_usage_container_fill: "#d1fae5",
            part_usage_border: "#16a34a",
            part_usage_stereo: "#15803d",
            border: "#475569",
            divider: "#cbd5e1",
            title: "#0f172a",
            stereo: "#1d4ed8",
            attr_hdr: "#334155",
            attr_txt: "#1e293b",
            muted: "#64748b",
            pill_bg: "#ffffff",
            pill_border: "#cbd5e1",
            ctrl_fg: "#1e293b",
            port_fill: "#2563eb",
            port_conj: "#ea580c",
            guard_fg: "#92400e",
            light_mode: true,
        },
    }
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let prefix: String = s.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{prefix}…")
}

#[derive(Clone, Copy)]
enum ArrowStyle {
    None,
    OpenV,
    FilledTriangle,
    HollowTriangle,
    FilledDiamondStart,
    CirclePlusStart,
}

fn edge_style(kind: RelationshipKind, light: bool) -> (&'static str, bool, ArrowStyle) {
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
    let is_dashed = matches!(
        kind,
        RelationshipKind::Allocate
            | RelationshipKind::Succession
            | RelationshipKind::SuccessionFlow
            | RelationshipKind::Dependency
            | RelationshipKind::Annotation
            | RelationshipKind::Import
            | RelationshipKind::Expose
            | RelationshipKind::Derivation
            | RelationshipKind::Refinement
    );
    let arrow = match kind {
        RelationshipKind::Connection
        | RelationshipKind::Interface
        | RelationshipKind::Binding
        | RelationshipKind::Annotation => ArrowStyle::None,
        RelationshipKind::Flow
        | RelationshipKind::SuccessionFlow
        | RelationshipKind::Message
        | RelationshipKind::Causation => ArrowStyle::FilledTriangle,
        RelationshipKind::Specialization => ArrowStyle::HollowTriangle,
        RelationshipKind::Composition => ArrowStyle::FilledDiamondStart,
        RelationshipKind::Membership => ArrowStyle::CirclePlusStart,
        RelationshipKind::Allocate
        | RelationshipKind::Transition
        | RelationshipKind::Succession
        | RelationshipKind::Dependency
        | RelationshipKind::Import
        | RelationshipKind::Expose
        | RelationshipKind::Include
        | RelationshipKind::Frame
        | RelationshipKind::Satisfy
        | RelationshipKind::Verify
        | RelationshipKind::Derivation
        | RelationshipKind::Refinement
        | RelationshipKind::Subsetting
        | RelationshipKind::Redefinition
        | RelationshipKind::ReferenceSubsetting => ArrowStyle::OpenV,
    };
    (color, is_dashed, arrow)
}

pub fn export_svg(scene: &DiagramScene, opts: &SvgOptions) -> String {
    let pal = palette(opts.theme);
    let pad = opts.padding.max(8.0);
    let bounds = scene.layout.bounds;
    let (vx, vy, vw, vh) = if scene.layout.nodes.is_empty() || bounds.w <= 1.0 || bounds.h <= 1.0 {
        (0.0, 0.0, 420.0, 140.0)
    } else {
        (
            bounds.x - pad,
            bounds.y - pad,
            bounds.w + pad * 2.0,
            bounds.h + pad * 2.0,
        )
    };

    let mut out = String::with_capacity(8192);
    let _ = writeln!(
        out,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{vw:.1}" height="{vh:.1}" viewBox="{vx:.1} {vy:.1} {vw:.1} {vh:.1}">"#,
    );
    let _ = writeln!(
        out,
        "  <style>text {{ font-family: \"Ubuntu Light\", \"Ubuntu\", sans-serif; }} .mono {{ font-family: \"Hack\", monospace; }}</style>"
    );
    let _ = writeln!(
        out,
        r#"  <rect x="{vx:.1}" y="{vy:.1}" width="{vw:.1}" height="{vh:.1}" fill="{bg}" />"#,
        bg = pal.bg
    );

    if scene.layout.nodes.is_empty() {
        let cx = vx + vw * 0.5;
        let cy = vy + vh * 0.5;
        let _ = writeln!(
            out,
            r#"  <text x="{cx:.1}" y="{cy:.1}" fill="{fg}" font-size="14" text-anchor="middle">Empty view ({title})</text>"#,
            fg = pal.muted,
            title = xml_escape(&scene.title)
        );
        out.push_str("</svg>\n");
        return out;
    }

    let parent_by_key: BTreeMap<String, String> = scene
        .input
        .nodes
        .iter()
        .filter_map(|n| {
            n.parent
                .as_ref()
                .map(|p| (n.path.canonical_key(), p.canonical_key()))
        })
        .collect();
    let container_keys: BTreeSet<String> = parent_by_key.values().cloned().collect();
    let depth_of = |node: &PositionedNode| -> usize {
        let mut depth = 0usize;
        let mut cur = node.path.canonical_key();
        while let Some(parent) = parent_by_key.get(&cur) {
            if depth > 64 || parent == &cur {
                break;
            }
            depth += 1;
            cur = parent.clone();
        }
        depth.max(node.path.0.len().saturating_sub(1))
    };

    let mut containers: Vec<&PositionedNode> = Vec::new();
    let mut lifelines: Vec<&PositionedNode> = Vec::new();
    let mut leaves: Vec<&PositionedNode> = Vec::new();
    for node in scene.layout.nodes.values() {
        let k = node.path.canonical_key();
        if container_keys.contains(&k) {
            containers.push(node);
        } else if node.shape == NodeShape::Lifeline {
            lifelines.push(node);
        } else {
            leaves.push(node);
        }
    }
    containers.sort_by_key(|n| depth_of(n));

    out.push_str("  <g id=\"containers\">\n");
    for node in &containers {
        let key = node.path.canonical_key();
        render_node(
            &mut out,
            node,
            scene.meta.get(&key),
            true,
            scene.direction,
            &pal,
        );
    }
    out.push_str("  </g>\n  <g id=\"lifelines\">\n");
    for node in &lifelines {
        let key = node.path.canonical_key();
        render_node(
            &mut out,
            node,
            scene.meta.get(&key),
            false,
            scene.direction,
            &pal,
        );
    }
    out.push_str("  </g>\n  <g id=\"edges\">\n");
    for edge in &scene.layout.edges {
        render_edge_geom(&mut out, edge, &pal);
    }
    out.push_str("  </g>\n  <g id=\"nodes\">\n");
    for node in &leaves {
        let key = node.path.canonical_key();
        render_node(
            &mut out,
            node,
            scene.meta.get(&key),
            false,
            scene.direction,
            &pal,
        );
    }
    out.push_str("  </g>\n  <g id=\"ports\">\n");
    for node in containers.iter().chain(leaves.iter()) {
        render_ports(&mut out, node, &pal);
    }
    out.push_str("  </g>\n  <g id=\"edge-labels\">\n");
    for edge in &scene.layout.edges {
        render_edge_label(&mut out, edge, &pal);
    }
    out.push_str("  </g>\n</svg>\n");
    out
}

struct SvgTextStyle<'a> {
    size: f32,
    fill: &'a str,
    anchor: &'a str,
    weight: &'a str,
    class: Option<&'a str>,
}

impl<'a> SvgTextStyle<'a> {
    const fn normal(size: f32, fill: &'a str, anchor: &'a str) -> Self {
        Self {
            size,
            fill,
            anchor,
            weight: "normal",
            class: None,
        }
    }

    const fn bold(size: f32, fill: &'a str, anchor: &'a str) -> Self {
        Self {
            size,
            fill,
            anchor,
            weight: "bold",
            class: None,
        }
    }

    const fn mono(size: f32, fill: &'a str, anchor: &'a str) -> Self {
        Self {
            size,
            fill,
            anchor,
            weight: "normal",
            class: Some("mono"),
        }
    }
}

fn svg_text(out: &mut String, x: f32, y_top: f32, style: SvgTextStyle<'_>, txt: &str) {
    let SvgTextStyle {
        size,
        fill,
        anchor,
        weight,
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
    let _ = writeln!(
        out,
        r#"    <text x="{x:.1}" y="{baseline_y:.1}" font-size="{size:.1}" fill="{fill}" text-anchor="{anchor}"{weight_attr}{class_attr}>{}</text>"#,
        xml_escape(txt)
    );
}

fn render_node(
    out: &mut String,
    node: &PositionedNode,
    meta: Option<&NodeMeta>,
    is_container: bool,
    direction: LayoutDirection,
    pal: &Palette,
) {
    let r = node.rect;
    let fill = if is_container {
        pal.container_fill
    } else {
        pal.node_fill
    };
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
            let _ = writeln!(
                out,
                r#"    <ellipse cx="{cx:.1}" cy="{cy:.1}" rx="{rx:.1}" ry="{ry:.1}" fill="{fill}" stroke="{b}" stroke-width="1.4" />"#,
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
                SvgTextStyle::bold(12.5, pal.title, "middle"),
                &format_node_title(node, meta),
            );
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
                SvgTextStyle::bold(11.5, pal.title, "middle"),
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
                SvgTextStyle::bold(12.5, pal.title, "middle"),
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
        NodeShape::ActionBox => {
            let rx = 10.0;
            let _ = writeln!(
                out,
                r#"    <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="{rx:.1}" fill="{fill}" stroke="{}" stroke-width="1.4" />"#,
                r.x, r.y, r.w, r.h, pal.border
            );
            let stereo = meta
                .map(|m| m.stereotype.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("«action»");
            let title = format_node_title(node, meta);
            if is_container {
                svg_text(
                    out,
                    r.x + 10.0,
                    r.y + 6.0,
                    SvgTextStyle::bold(12.5, pal.title, "start"),
                    &format!("{stereo} {title}"),
                );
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
                    SvgTextStyle::bold(12.5, pal.title, "middle"),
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
            let _ = writeln!(
                out,
                r#"    <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="14" fill="{fill}" stroke="{}" stroke-width="1.4" />"#,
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
                    SvgTextStyle::bold(12.5, pal.title, "start"),
                    &format!("{stereo} {title}"),
                );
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
                    SvgTextStyle::bold(12.5, pal.title, "middle"),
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
            let rx = if is_def { 0.0 } else { 10.0 };
            let _ = writeln!(
                out,
                r#"    <rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="{rx:.1}" fill="{fill}" stroke="{}" stroke-width="1.4" />"#,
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
            let title = match meta.and_then(|m| m.short_id.as_deref()) {
                Some(sid) => format!("[{sid}] {}", node.label),
                None => node.label.clone(),
            };
            svg_text(
                out,
                cx,
                r.y + 19.0,
                SvgTextStyle::bold(12.5, pal.title, "middle"),
                &title,
            );
            let mut y_off = 38.0;
            if let Some(doc) = meta.and_then(|m| m.doc.as_deref()) {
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
                    r.x + 8.0,
                    div_y + 4.0,
                    SvgTextStyle::normal(10.0, pal.attr_txt, "start"),
                    &truncate_chars(doc.trim(), 52),
                );
                y_off += 24.0;
            }
            if let Some(attrs) = meta
                .map(|m| m.attributes.as_slice())
                .filter(|a| !a.is_empty())
            {
                render_compartments(out, r, y_off, attrs, 8, pal);
            }
        }
        NodeShape::GenericElement => {
            let is_def = meta.is_some_and(|m| m.is_def);
            let is_ref = meta.is_some_and(|m| m.stereotype.contains("ref "));
            let dash = if is_ref {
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
                    SvgTextStyle::bold(12.5, pal.title, "start"),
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
                    SvgTextStyle::bold(12.5, pal.title, "middle"),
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
            let is_ref = meta.is_some_and(|m| matches!(m.origin, FeatureOrigin::Inherited(_)));
            let rx = if is_def { 0.0 } else { 10.0 };
            let dash = if is_ref {
                r#" stroke-dasharray="5 3""#
            } else {
                ""
            };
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
                    SvgTextStyle::bold(12.5, pal.title, "start"),
                    &format!("{stereo} {title}"),
                );
            } else {
                let cx = r.x + r.w * 0.5;
                let has_sub = meta.is_some_and(|m| {
                    m.specializes.is_some() || m.origin != FeatureOrigin::Owned || m.doc.is_some()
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
                    SvgTextStyle::bold(12.5, pal.title, "middle"),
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
                        let mut y = div_y + PART_ATTR_HEADER_H;
                        for attr in attrs.iter().take(MAX_VISIBLE_BLOCK_ATTRS) {
                            if y + PART_ATTR_ROW_H > r.y + r.h - PART_PARTS_DIV_PAD {
                                break;
                            }
                            svg_text(
                                out,
                                r.x + 8.0,
                                y,
                                SvgTextStyle::mono(10.5, pal.attr_txt, "start"),
                                attr,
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
}

fn format_node_title(node: &PositionedNode, meta: Option<&NodeMeta>) -> String {
    match (
        meta.and_then(|m| m.type_name.as_deref()),
        meta.and_then(|m| m.specializes.as_deref()),
    ) {
        (Some(tn), _) => format!("{} : {tn}", node.label),
        (None, Some(sp)) if sp == node.label => format!(":>> {}", node.label),
        (None, Some(sp)) => format!("{} :> {sp}", node.label),
        (None, None) => node.label.clone(),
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

fn render_compartments(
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
        svg_text(
            out,
            rect.x + 8.0,
            y,
            SvgTextStyle::normal(10.5, pal.attr_txt, "start"),
            item,
        );
        y += row_h;
    }
}

fn render_ports(out: &mut String, node: &PositionedNode, pal: &Palette) {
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
        PortSide::Top => (px, py - 18.0, "middle"),
        PortSide::Bottom => (px, py + 8.0, "middle"),
    };
    svg_text(
        out,
        lx,
        ly,
        SvgTextStyle::mono(9.5, pal.muted, anchor),
        &lbl,
    );
}

fn render_edge_geom(out: &mut String, edge: &RoutedEdge, pal: &Palette) {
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

fn arrowhead_wings(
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

fn render_edge_label(out: &mut String, edge: &RoutedEdge, pal: &Palette) {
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
