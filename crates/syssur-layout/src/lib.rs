//! Deterministic diagram auto-layout for Syssur:
//! 1. Canonical AST-span pre-sorter so Dagre inputs are 100% order-independent.
//! 2. Connected-component partitioning & Dagre compound layout with aspect-ratio shelf packing.
//! 3. Border port pinning and orthogonal A*/channel routing between ports.

mod components;
mod compound;
/// Versioned saved-layout serialization and parsing.
pub mod overrides;
mod ports;
mod routing;
mod sequence;
mod types;

#[cfg(test)]
mod tests;

pub use overrides::{EdgeAnchorOverride, LayoutDslError, LayoutOverrides};
pub use routing::{horizontal_segment_crossings, simplify_orthogonal_waypoints};
pub use types::*;

use components::{effective_aspect_ratio, pack_components_on_shelves, partition_components};
use compound::expand_compound_parents;
use ports::{pin_all_ports_min_bend, resolve_all_edge_anchors, EdgeAnchorCtx, PortPinCtx};
use routing::{
    is_ancestor_key, route_manual_orthogonal, route_orthogonal_astar,
    separate_overlapping_orthogonal_lanes,
};
use sequence::layout_sequence_diagram;
use std::collections::BTreeMap;

#[cfg(not(target_arch = "wasm32"))]
struct LayoutProfiler {
    enabled: bool,
    nodes: usize,
    edges: usize,
    started: std::time::Instant,
    last: std::time::Instant,
}

#[cfg(target_arch = "wasm32")]
struct LayoutProfiler;

impl LayoutProfiler {
    #[cfg(not(target_arch = "wasm32"))]
    fn new(nodes: usize, edges: usize) -> Self {
        let now = std::time::Instant::now();
        Self {
            enabled: std::env::var_os("SYSSUR_PROFILE_LAYOUT").is_some(),
            nodes,
            edges,
            started: now,
            last: now,
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn new(_nodes: usize, _edges: usize) -> Self {
        Self
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn stage(&mut self, name: &str) {
        if !self.enabled {
            return;
        }
        let now = std::time::Instant::now();
        eprintln!(
            "[syssur-layout-profile] {:<24} step={:>9.3}ms total={:>9.3}ms nodes={} edges={}",
            name,
            (now - self.last).as_secs_f64() * 1000.0,
            (now - self.started).as_secs_f64() * 1000.0,
            self.nodes,
            self.edges
        );
        self.last = now;
    }

    #[cfg(target_arch = "wasm32")]
    fn stage(&mut self, _name: &str) {}
}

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
    for (edge, base) in edges.iter().zip(bases) {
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
/// per-node absolute `(x, y)` position overrides (expanding parent containers and re-routing all
/// connected edges orthogonally via A* around the positioned node boxes).
pub fn compute_layout_with_overrides(
    input: &LayoutInput,
    node_positions: &BTreeMap<String, Point2>,
) -> LayoutOutput {
    compute_layout_with_port_overrides(input, node_positions, &BTreeMap::new())
}

/// Computes deterministic baseline + absolute node positions + interactive per-port border
/// placement overrides (`(node_canonical_key, port_name) -> PortPlacement`), then routes all edges
/// orthogonally around every non-enclosing node obstacle.
pub fn compute_layout_with_port_overrides(
    input: &LayoutInput,
    node_positions: &BTreeMap<String, Point2>,
    port_overrides: &BTreeMap<(String, String), PortPlacement>,
) -> LayoutOutput {
    let overrides = LayoutOverrides {
        node_positions: node_positions.clone(),
        port_overrides: port_overrides.clone(),
        ..LayoutOverrides::default()
    };
    compute_layout_with_full_overrides(input, &overrides)
}

/// Computes deterministic layout applying full persisted/interactive `LayoutOverrides`
/// (node sizes, aspect ratio, absolute node positions, port border placements, and manual edge bend points).
pub fn compute_layout_with_full_overrides(
    input: &LayoutInput,
    overrides: &LayoutOverrides,
) -> LayoutOutput {
    if input.nodes.is_empty() {
        return LayoutOutput::default();
    }
    let mut profiler = LayoutProfiler::new(input.nodes.len(), input.edges.len());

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
    profiler.stage("clone and sort");

    if nodes.iter().any(|n| n.shape == NodeShape::Lifeline) {
        return layout_sequence_diagram(
            &nodes,
            &edges,
            &canonical_edge_keys,
            &overrides.node_positions,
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
    profiler.stage("partition components");
    let target_aspect =
        effective_aspect_ratio(overrides.aspect_ratio.unwrap_or(input.target_aspect_ratio));
    let base_rects = pack_components_on_shelves(ordered_components, input.direction, target_aspect);
    profiler.stage("dagre and component pack");

    let has_compound = nodes.iter().any(|n| n.parent.is_some());

    // 3. Apply absolute v2 node positions; unpinned nodes fall back to Dagre baseline.
    let mut positioned_nodes = BTreeMap::new();
    let mut pinned_keys = std::collections::BTreeSet::new();
    for (node, key) in nodes.iter().zip(node_keys.iter()) {
        let base = base_rects.get(key).copied().unwrap_or(Rect2 {
            x: 0.0,
            y: 0.0,
            w: node.width,
            h: node.height,
        });
        let rect = if let Some(pos) = overrides.node_positions.get(key) {
            pinned_keys.insert(key.clone());
            Rect2 {
                x: pos.x,
                y: pos.y,
                w: base.w,
                h: base.h,
            }
        } else {
            base
        };

        positioned_nodes.insert(
            key.clone(),
            PositionedNode {
                path: node.path.clone(),
                parent: node.parent.clone(),
                label: node.label.clone(),
                shape: node.shape,
                rect,
                ports: Vec::new(),
            },
        );
    }

    if pinned_keys.len() >= 2 && pinned_keys.len() < node_keys.len() {
        offset_colliding_unpinned_nodes(&nodes, &node_keys, &pinned_keys, &mut positioned_nodes);
    }

    // Expand compound parent containers bottom-up so multi-level parents enclose all children
    // with header clearance even on initial auto-layout and after interactive node drags.
    if has_compound {
        expand_compound_parents(&nodes, &node_keys, &node_by_key, &mut positioned_nodes);
    }
    profiler.stage("position nodes");

    let mut obstacles = Vec::with_capacity(nodes.len());
    let mut min_x = f32::MAX;
    let mut min_y = f32::MAX;
    let mut max_x = f32::MIN;
    let mut max_y = f32::MIN;

    for key in &node_keys {
        if let Some(pnode) = positioned_nodes.get(key) {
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

    pin_all_ports_min_bend(
        PortPinCtx {
            nodes: &nodes,
            node_keys: &node_keys,
            edges: &edges,
            edge_keys: &edge_keys,
            obstacles: &obstacles,
            global_bounds,
            direction: input.direction,
            port_overrides: &overrides.port_overrides,
        },
        &mut positioned_nodes,
    );
    profiler.stage("pin ports");

    // 4. Route edges orthogonally between distributed anchors / pinned ports around block
    // obstacles, or honor manually adjusted orthogonal bend points from `overrides.edge_waypoints`.
    let resolved_anchors = resolve_all_edge_anchors(&EdgeAnchorCtx {
        edges: &edges,
        edge_keys: &edge_keys,
        canonical_edge_keys: &canonical_edge_keys,
        positioned_nodes: &positioned_nodes,
        obstacles: &obstacles,
        global_bounds,
        direction: input.direction,
        edge_anchors: &overrides.edge_anchors,
    });
    profiler.stage("resolve edge anchors");
    let mut routed_edges = Vec::with_capacity(edges.len());
    let mut manual_flags = Vec::with_capacity(edges.len());
    let mut active_obstacles = Vec::with_capacity(obstacles.len());
    for (idx, (edge, (src_key, dst_key))) in edges.iter().zip(edge_keys.iter()).enumerate() {
        let (Some(src_node), Some(dst_node)) =
            (positioned_nodes.get(src_key), positioned_nodes.get(dst_key))
        else {
            continue;
        };

        let ((start, mut start_dir), (end, mut end_dir)) = resolved_anchors[idx];
        let src_encloses_dst = is_ancestor_key(src_key, dst_key)
            || (src_key != dst_key && rect_encloses(src_node.rect, dst_node.rect));
        let dst_encloses_src = is_ancestor_key(dst_key, src_key)
            || (src_key != dst_key && rect_encloses(dst_node.rect, src_node.rect));
        if src_encloses_dst {
            start_dir = Point2 {
                x: -start_dir.x,
                y: -start_dir.y,
            };
        }
        if dst_encloses_src {
            end_dir = Point2 {
                x: -end_dir.x,
                y: -end_dir.y,
            };
        }

        let canonical_key = canonical_edge_keys
            .get(idx)
            .cloned()
            .unwrap_or_else(|| edge.id.clone());
        let is_manual = overrides
            .edge_waypoints
            .get(&canonical_key)
            .is_some_and(|w| !w.is_empty());
        let waypoints = if let Some(manual_bends) = overrides
            .edge_waypoints
            .get(&canonical_key)
            .filter(|w| !w.is_empty())
        {
            route_manual_orthogonal(start, start_dir, end, end_dir, manual_bends)
        } else {
            active_obstacles.clear();
            for &(okey, orect) in &obstacles {
                let excluded = is_ancestor_key(okey, src_key)
                    || is_ancestor_key(okey, dst_key)
                    || (okey != src_key.as_str() && rect_encloses(orect, src_node.rect))
                    || (okey != dst_key.as_str() && rect_encloses(orect, dst_node.rect));
                if !excluded {
                    active_obstacles.push(orect);
                }
            }

            let lane_offset = ((idx % 5) as f32 - 2.0) * 8.0;
            let route_obstacles = routing::select_route_obstacles(start, end, &active_obstacles);
            route_orthogonal_astar(
                start,
                start_dir,
                end,
                end_dir,
                &route_obstacles,
                global_bounds,
                lane_offset,
            )
        };

        manual_flags.push(is_manual);
        routed_edges.push(RoutedEdge {
            id: edge.id.clone(),
            canonical_key,
            kind: edge.kind,
            label: edge.label.clone(),
            guard: edge.guard.clone(),
            end_labels: edge.end_labels.clone(),
            waypoints,
        });
    }
    profiler.stage("route edges");

    separate_overlapping_orthogonal_lanes(&mut routed_edges, &manual_flags, &obstacles);
    profiler.stage("separate edge lanes");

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

    let output = LayoutOutput {
        nodes: positioned_nodes,
        edges: routed_edges,
        bounds,
    };
    profiler.stage("finish output");
    output
}

fn offset_colliding_unpinned_nodes(
    nodes: &[LayoutNodeSpec],
    node_keys: &[String],
    pinned_keys: &std::collections::BTreeSet<String>,
    positioned_nodes: &mut BTreeMap<String, PositionedNode>,
) {
    let mut parent_of: BTreeMap<String, String> = BTreeMap::new();
    let mut has_pinned_descendant: std::collections::BTreeSet<String> =
        std::collections::BTreeSet::new();
    for (node, key) in nodes.iter().zip(node_keys.iter()) {
        if let Some(ref p) = node.parent {
            let pkey = p.canonical_key();
            parent_of.insert(key.clone(), pkey);
        }
    }
    for pk in pinned_keys {
        let mut cur = parent_of.get(pk);
        while let Some(anc) = cur {
            has_pinned_descendant.insert(anc.clone());
            cur = parent_of.get(anc);
        }
    }

    let is_related = |a: &str, b: &str| -> bool {
        if a == b {
            return true;
        }
        let mut cur = parent_of.get(a);
        while let Some(anc) = cur {
            if anc == b {
                return true;
            }
            cur = parent_of.get(anc);
        }
        let mut cur = parent_of.get(b);
        while let Some(anc) = cur {
            if anc == a {
                return true;
            }
            cur = parent_of.get(anc);
        }
        false
    };

    let rects_overlap = |a: Rect2, b: Rect2| -> bool {
        a.x < b.x + b.w && a.x + a.w > b.x && a.y < b.y + b.h && a.y + a.h > b.y
    };

    let pinned_max_y = pinned_keys
        .iter()
        .filter_map(|k| positioned_nodes.get(k))
        .map(|n| n.rect.y + n.rect.h)
        .fold(f32::MIN, f32::max);
    if !pinned_max_y.is_finite() {
        return;
    }

    let mut colliding_unpinned: Vec<String> = Vec::new();
    for key in node_keys {
        if pinned_keys.contains(key) || has_pinned_descendant.contains(key) {
            continue;
        }
        let Some(rect) = positioned_nodes.get(key).map(|n| n.rect) else {
            continue;
        };
        let collides = pinned_keys.iter().any(|pk| {
            !is_related(key, pk)
                && positioned_nodes
                    .get(pk)
                    .is_some_and(|pn| rects_overlap(rect, pn.rect))
        });
        if collides {
            colliding_unpinned.push(key.clone());
        }
    }

    if colliding_unpinned.is_empty() || colliding_unpinned.len() > pinned_keys.len() {
        return;
    }

    let min_col_y = colliding_unpinned
        .iter()
        .filter_map(|k| positioned_nodes.get(k))
        .map(|n| n.rect.y)
        .fold(f32::MAX, f32::min);
    let dy = (pinned_max_y + 48.0) - min_col_y;
    if dy > 0.0 {
        for key in colliding_unpinned {
            if let Some(pnode) = positioned_nodes.get_mut(&key) {
                pnode.rect.y += dy;
            }
        }
    }
}
