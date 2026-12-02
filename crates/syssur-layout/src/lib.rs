//! Deterministic diagram auto-layout for Syssur:
//! 1. Canonical AST-span pre-sorter so Dagre inputs are 100% order-independent.
//! 2. Connected-component partitioning & Dagre compound layout with aspect-ratio shelf packing.
//! 3. Border port pinning and orthogonal A*/channel routing between ports.

mod components;
mod compound;
pub mod overrides;
mod ports;
mod routing;
mod sequence;
mod types;

#[cfg(test)]
mod tests;

pub use overrides::LayoutOverrides;
pub use routing::simplify_orthogonal_waypoints;
pub use types::*;

use components::{effective_aspect_ratio, pack_components_on_shelves, partition_components};
use compound::expand_compound_parents;
use ports::{build_port_edge_bias, pin_ports_on_border, resolve_edge_anchors};
use routing::{is_ancestor_key, route_manual_orthogonal, route_orthogonal_astar};
use sequence::layout_sequence_diagram;
use std::collections::BTreeMap;

/// Computes stable semantic canonical keys for every edge in `edges` (`src[.port]->dst[.port]`,
/// disambiguating parallel multi-edges cleanly).
pub fn compute_canonical_edge_keys(edges: &[LayoutEdgeSpec]) -> Vec<String> {
    let mut base_counts: BTreeMap<String, usize> = BTreeMap::new();
    let bases: Vec<String> = edges
        .iter()
        .map(|edge| {
            let src = match &edge.source_port {
                Some(p) if !p.is_empty() => format!("{}.{p}", edge.source_node.canonical_key()),
                _ => edge.source_node.canonical_key(),
            };
            let dst = match &edge.target_port {
                Some(p) if !p.is_empty() => format!("{}.{p}", edge.target_node.canonical_key()),
                _ => edge.target_node.canonical_key(),
            };
            let base = format!("{src}->{dst}");
            *base_counts.entry(base.clone()).or_insert(0) += 1;
            base
        })
        .collect();

    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut out = Vec::with_capacity(edges.len());
    for (edge, base) in edges.iter().zip(bases.into_iter()) {
        if base_counts.get(&base).copied().unwrap_or(0) <= 1 {
            out.push(base);
            continue;
        }
        let tagged = edge
            .label
            .as_deref()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(|l| format!("{base}~{l}"))
            .unwrap_or_else(|| base.clone());
        let idx = seen.entry(tagged.clone()).or_insert(0);
        *idx += 1;
        if *idx == 1 && tagged != base {
            out.push(tagged);
        } else {
            out.push(format!("{tagged}#{}", *idx));
        }
    }
    out
}

/// Computes a 100% deterministic layout from `LayoutInput`.
pub fn compute_deterministic_layout(input: &LayoutInput) -> LayoutOutput {
    compute_layout_with_overrides(input, &BTreeMap::new())
}

/// Computes a deterministic baseline layout from `LayoutInput`, then applies optional
/// per-node `(dx, dy)` drag overrides (expanding parent containers and re-routing all
/// connected edges orthogonally via A* around the moved node boxes).
pub fn compute_layout_with_overrides(
    input: &LayoutInput,
    node_offsets: &BTreeMap<String, Point2>,
) -> LayoutOutput {
    compute_layout_with_port_overrides(input, node_offsets, &BTreeMap::new())
}

/// Computes deterministic baseline + node drag offsets + interactive per-port border placement
/// overrides (`(node_canonical_key, port_name) -> PortPlacement`), then routes all edges
/// orthogonally around every non-enclosing node obstacle.
pub fn compute_layout_with_port_overrides(
    input: &LayoutInput,
    node_offsets: &BTreeMap<String, Point2>,
    port_overrides: &BTreeMap<(String, String), PortPlacement>,
) -> LayoutOutput {
    let overrides = LayoutOverrides {
        node_offsets: node_offsets.clone(),
        port_overrides: port_overrides.clone(),
        ..LayoutOverrides::default()
    };
    compute_layout_with_full_overrides(input, &overrides)
}

/// Computes deterministic layout applying full persisted/interactive `LayoutOverrides`
/// (node sizes, aspect ratio, node offsets, port border placements, and manual edge bend points).
pub fn compute_layout_with_full_overrides(
    input: &LayoutInput,
    overrides: &LayoutOverrides,
) -> LayoutOutput {
    if input.nodes.is_empty() {
        return LayoutOutput::default();
    }

    // 1. Canonical AST-span pre-sort for nodes and edges + apply size overrides before Dagre.
    let mut nodes = input.nodes.clone();
    for node in &mut nodes {
        if let Some(&(w, h)) = overrides.node_sizes.get(&node.path.canonical_key()) {
            if w > 0.0 && h > 0.0 {
                node.width = w;
                node.height = h;
            }
        }
    }
    nodes.sort_by(|a, b| {
        a.span
            .cmp(&b.span)
            .then_with(|| a.path.canonical_key().cmp(&b.path.canonical_key()))
    });

    let mut edges = input.edges.clone();
    edges.sort_by(|a, b| a.span.cmp(&b.span).then_with(|| a.id.cmp(&b.id)));
    let canonical_edge_keys = compute_canonical_edge_keys(&edges);

    if nodes.iter().any(|n| n.shape == NodeShape::Lifeline) {
        return layout_sequence_diagram(
            &nodes,
            &edges,
            &canonical_edge_keys,
            &overrides.node_offsets,
        );
    }

    let node_keys: Vec<String> = nodes.iter().map(|n| n.path.canonical_key()).collect();
    let edge_keys: Vec<(String, String)> = edges
        .iter()
        .map(|e| (e.source_node.canonical_key(), e.target_node.canonical_key()))
        .collect();
    let node_by_key: BTreeMap<&str, &LayoutNodeSpec> = nodes
        .iter()
        .zip(node_keys.iter())
        .map(|(n, k)| (k.as_str(), n))
        .collect();

    // 2. Partition into connected components (keeping compound trees intact) and lay each out
    // with Dagre, then pack multiple disconnected components deterministically without overlap.
    let ordered_components = partition_components(&nodes, &node_keys, &edges, &edge_keys);
    let target_aspect = effective_aspect_ratio(
        overrides.aspect_ratio.unwrap_or(input.target_aspect_ratio),
    );
    let base_rects = pack_components_on_shelves(ordered_components, input.direction, target_aspect);

    let has_compound = nodes.iter().any(|n| n.parent.is_some());

    // 3. Apply interactive/persisted node offsets.
    let mut positioned_nodes = BTreeMap::new();
    for (node, key) in nodes.iter().zip(node_keys.iter()) {
        let base = base_rects.get(key).copied().unwrap_or(Rect2 {
            x: 0.0,
            y: 0.0,
            w: node.width,
            h: node.height,
        });
        let off = overrides
            .node_offsets
            .get(key)
            .copied()
            .unwrap_or(Point2 { x: 0.0, y: 0.0 });
        let rect = Rect2 {
            x: base.x + off.x,
            y: base.y + off.y,
            w: base.w,
            h: base.h,
        };

        positioned_nodes.insert(
            key.clone(),
            PositionedNode {
                path: node.path.clone(),
                label: node.label.clone(),
                shape: node.shape,
                rect,
                ports: Vec::new(),
            },
        );
    }

    // Expand compound parent containers bottom-up so multi-level parents enclose all children
    // with header clearance even on initial auto-layout and after interactive node drags.
    if has_compound {
        expand_compound_parents(&nodes, &node_keys, &node_by_key, &mut positioned_nodes);
    }

    let mut obstacles = Vec::with_capacity(nodes.len());
    let mut min_x = f32::MAX;
    let mut min_y = f32::MAX;
    let mut max_x = f32::MIN;
    let mut max_y = f32::MIN;

    let node_centers: BTreeMap<String, Point2> = positioned_nodes
        .iter()
        .map(|(k, pn)| {
            (
                k.clone(),
                Point2 {
                    x: pn.rect.x + pn.rect.w * 0.5,
                    y: pn.rect.y + pn.rect.h * 0.5,
                },
            )
        })
        .collect();
    let edge_bias = build_port_edge_bias(&edges, &edge_keys, &node_centers);

    for (node, key) in nodes.iter().zip(node_keys.iter()) {
        if let Some(pnode) = positioned_nodes.get_mut(key) {
            pnode.ports = pin_ports_on_border(
                key,
                node.shape,
                &node.ports,
                pnode.rect,
                &edge_bias,
                input.direction,
                &overrides.port_overrides,
            );
            min_x = min_x.min(pnode.rect.x);
            min_y = min_y.min(pnode.rect.y);
            max_x = max_x.max(pnode.rect.x + pnode.rect.w);
            max_y = max_y.max(pnode.rect.y + pnode.rect.h);
            obstacles.push((key.as_str(), pnode.rect));
        }
    }

    let global_bounds = if min_x < max_x && min_y < max_y {
        Rect2 {
            x: min_x,
            y: min_y,
            w: max_x - min_x,
            h: max_y - min_y,
        }
    } else {
        Rect2::default()
    };

    // 4. Route edges orthogonally between pinned port anchors around block obstacles, or honor
    // manually adjusted orthogonal bend points from `overrides.edge_waypoints`.
    let mut routed_edges = Vec::with_capacity(edges.len());
    let mut active_obstacles = Vec::with_capacity(obstacles.len());
    for (idx, (edge, (src_key, dst_key))) in edges.iter().zip(edge_keys.iter()).enumerate() {
        let (Some(src_node), Some(dst_node)) = (
            positioned_nodes.get(src_key),
            positioned_nodes.get(dst_key),
        ) else {
            continue;
        };

        let ((start, start_dir), (end, end_dir)) = resolve_edge_anchors(
            src_node,
            edge.source_port.as_deref(),
            dst_node,
            edge.target_port.as_deref(),
            input.direction,
        );

        let canonical_key = canonical_edge_keys
            .get(idx)
            .cloned()
            .unwrap_or_else(|| edge.id.clone());
        let waypoints = if let Some(manual_bends) = overrides
            .edge_waypoints
            .get(&canonical_key)
            .filter(|w| !w.is_empty())
        {
            route_manual_orthogonal(start, start_dir, end, end_dir, manual_bends)
        } else {
            active_obstacles.clear();
            for &(okey, orect) in &obstacles {
                let excluded = okey != src_key.as_str()
                    && okey != dst_key.as_str()
                    && (is_ancestor_key(okey, src_key)
                        || is_ancestor_key(okey, dst_key)
                        || rect_encloses(orect, src_node.rect)
                        || rect_encloses(orect, dst_node.rect));
                if !excluded {
                    active_obstacles.push(orect);
                }
            }

            let lane_offset = ((idx % 5) as f32 - 2.0) * 8.0;
            route_orthogonal_astar(
                start,
                start_dir,
                end,
                end_dir,
                &active_obstacles,
                global_bounds,
                lane_offset,
            )
        };

        routed_edges.push(RoutedEdge {
            id: edge.id.clone(),
            canonical_key,
            kind: edge.kind,
            label: edge.label.clone(),
            guard: edge.guard.clone(),
            waypoints,
        });
    }

    let bounds = if min_x < max_x && min_y < max_y {
        Rect2 {
            x: min_x - 32.0,
            y: min_y - 32.0,
            w: (max_x - min_x) + 64.0,
            h: (max_y - min_y) + 64.0,
        }
    } else {
        Rect2::default()
    };

    LayoutOutput {
        nodes: positioned_nodes,
        edges: routed_edges,
        bounds,
    }
}
