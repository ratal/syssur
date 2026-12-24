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

mod edges;
mod nodes;
mod palette;

use self::edges::{render_edge_geom, render_edge_label};
use self::nodes::{render_node, render_ports, svg_text, SvgTextStyle};
pub use self::palette::SvgOptions;
use self::palette::{palette, truncate_chars, xml_escape, Palette};

pub fn export_svg(scene: &DiagramScene, opts: &SvgOptions) -> String {
    match scene.view_kind {
        syssur_model::ViewKind::Grid => return crate::tabular::export_scene_grid_svg(scene, opts),
        syssur_model::ViewKind::Browser => {
            return crate::tabular::export_scene_browser_svg(scene, opts);
        }
        _ => {}
    }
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
        let notation = scene.notation.nodes.get(&key);
        let metaclass = notation
            .and_then(|n| n.metaclass.as_deref())
            .unwrap_or_default();
        let production = notation
            .and_then(|n| n.production.as_deref())
            .unwrap_or_default();
        let _ = writeln!(
            out,
            r#"    <g class="graphical-node" data-element-id="{}" data-metaclass="{}" data-production="{}" data-shape="{:?}">"#,
            xml_escape(&key),
            xml_escape(metaclass),
            xml_escape(production),
            node.shape
        );
        render_node(
            &mut out,
            node,
            scene.meta.get(&key),
            true,
            scene.direction,
            &pal,
        );
        out.push_str("    </g>\n");
    }
    out.push_str("  </g>\n  <g id=\"lifelines\">\n");
    for node in &lifelines {
        let key = node.path.canonical_key();
        let _ = writeln!(
            out,
            r#"    <g class="graphical-node" data-element-id="{}" data-metaclass="{}" data-production="{}" data-shape="{:?}">"#,
            xml_escape(&key),
            xml_escape(
                scene
                    .notation
                    .nodes
                    .get(&key)
                    .and_then(|n| n.metaclass.as_deref())
                    .unwrap_or_default()
            ),
            xml_escape(
                scene
                    .notation
                    .nodes
                    .get(&key)
                    .and_then(|n| n.production.as_deref())
                    .unwrap_or_default()
            ),
            node.shape
        );
        render_node(
            &mut out,
            node,
            scene.meta.get(&key),
            false,
            scene.direction,
            &pal,
        );
        out.push_str("    </g>\n");
    }
    out.push_str("  </g>\n  <g id=\"edges\">\n");
    for (edge_idx, edge) in scene.layout.edges.iter().enumerate() {
        let visual = crate::diagram::metaclass_spec::edge_style_for(edge.kind);
        let line = match visual.line {
            crate::diagram::metaclass_spec::LineStyle::Solid => "solid",
            crate::diagram::metaclass_spec::LineStyle::Dashed => "dashed",
        };
        let arrow = format!("{:?}", visual.arrow);
        let _ = writeln!(
            out,
            r#"    <g class="graphical-edge" data-edge-id="{}" data-kind="{:?}" data-line="{line}" data-arrow="{arrow}">"#,
            xml_escape(&edge.canonical_key),
            edge.kind
        );
        render_edge_geom(&mut out, edge_idx, edge, &scene.layout.edges, &pal);
        out.push_str("    </g>\n");
    }
    out.push_str("  </g>\n  <g id=\"nodes\">\n");
    for node in &leaves {
        let key = node.path.canonical_key();
        let _ = writeln!(
            out,
            r#"    <g class="graphical-node" data-element-id="{}" data-metaclass="{}" data-production="{}" data-shape="{:?}">"#,
            xml_escape(&key),
            xml_escape(
                scene
                    .notation
                    .nodes
                    .get(&key)
                    .and_then(|n| n.metaclass.as_deref())
                    .unwrap_or_default()
            ),
            xml_escape(
                scene
                    .notation
                    .nodes
                    .get(&key)
                    .and_then(|n| n.production.as_deref())
                    .unwrap_or_default()
            ),
            node.shape
        );
        render_node(
            &mut out,
            node,
            scene.meta.get(&key),
            false,
            scene.direction,
            &pal,
        );
        out.push_str("    </g>\n");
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
