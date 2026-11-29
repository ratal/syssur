//! Deterministic diagram auto-layout for Syssur:
//! 1. Canonical AST-span pre-sorter so Dagre inputs are 100% order-independent.
//! 2. Dagre compound layout for node/container bounding boxes.
//! 3. Border port pinning and orthogonal A*/channel routing between ports.

use dagre::graph::{Graph, GraphOptions};
use dagre::layout;
use dagre::layout::types::{EdgeLabel, LayoutOptions, NodeLabel, RankDir};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};
use syssur_model::{InstancePath, PortDirection, RelationshipKind, Span};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LayoutDirection {
    #[default]
    LeftToRight,
    TopToBottom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NodeShape {
    #[default]
    PartBlock,
    ActionBox,
    StartCircle,
    DoneBullseye,
    ForkJoinBar,
    DecideDiamond,
    MergeDiamond,
    TerminateCross,
    RequirementCard,
    StateBox,
    ConstraintCard,
    CaseOval,
    ActorStickFigure,
    CommentNote,
    PackageFolder,
    GenericElement,
    Lifeline,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point2 {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rect2 {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect2 {
    pub fn contains_padded(&self, p: Point2, pad: f32) -> bool {
        p.x >= self.x - pad
            && p.x <= self.x + self.w + pad
            && p.y >= self.y - pad
            && p.y <= self.y + self.h + pad
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayoutPortSpec {
    pub name: String,
    pub direction: PortDirection,
    pub is_conjugated: bool,
    pub type_label: Option<String>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayoutNodeSpec {
    pub path: InstancePath,
    pub parent: Option<InstancePath>,
    pub label: String,
    pub shape: NodeShape,
    pub width: f32,
    pub height: f32,
    pub header_height: f32,
    pub ports: Vec<LayoutPortSpec>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayoutEdgeSpec {
    pub id: String,
    pub source_node: InstancePath,
    pub source_port: Option<String>,
    pub target_node: InstancePath,
    pub target_port: Option<String>,
    pub kind: RelationshipKind,
    pub label: Option<String>,
    pub guard: Option<String>,
    pub span: Span,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayoutInput {
    pub direction: LayoutDirection,
    pub target_aspect_ratio: f32,
    pub nodes: Vec<LayoutNodeSpec>,
    pub edges: Vec<LayoutEdgeSpec>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PortSide {
    Top,
    Right,
    Bottom,
    Left,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PortPlacement {
    pub side: PortSide,
    pub offset: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PositionedPort {
    pub name: String,
    pub direction: PortDirection,
    pub is_conjugated: bool,
    pub type_label: Option<String>,
    pub side: PortSide,
    pub offset: f32,
    pub anchor: Point2,
    pub normal: Point2,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PositionedNode {
    pub path: InstancePath,
    pub label: String,
    pub shape: NodeShape,
    pub rect: Rect2,
    pub ports: Vec<PositionedPort>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RoutedEdge {
    pub id: String,
    pub kind: RelationshipKind,
    pub label: Option<String>,
    pub guard: Option<String>,
    pub waypoints: Vec<Point2>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LayoutOutput {
    pub nodes: BTreeMap<String, PositionedNode>,
    pub edges: Vec<RoutedEdge>,
    pub bounds: Rect2,
}

impl Default for Rect2 {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        }
    }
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
    if input.nodes.is_empty() {
        return LayoutOutput::default();
    }

    // 1. Canonical AST-span pre-sort for nodes and edges.
    let mut nodes = input.nodes.clone();
    nodes.sort_by(|a, b| {
        a.span
            .cmp(&b.span)
            .then_with(|| a.path.canonical_key().cmp(&b.path.canonical_key()))
    });

    let mut edges = input.edges.clone();
    edges.sort_by(|a, b| a.span.cmp(&b.span).then_with(|| a.id.cmp(&b.id)));

    if nodes.iter().any(|n| n.shape == NodeShape::Lifeline) {
        return layout_sequence_diagram(&nodes, &edges, node_offsets);
    }

    // 2. Partition into connected components (keeping compound trees intact) and lay each out
    // with Dagre, then pack multiple disconnected components deterministically without overlap.
    let node_by_key: BTreeMap<String, &LayoutNodeSpec> = nodes
        .iter()
        .map(|n| (n.path.canonical_key(), n))
        .collect();
    let parent_key_of: BTreeMap<String, Option<String>> = nodes
        .iter()
        .map(|n| {
            let pkey = n
                .parent
                .as_ref()
                .map(|p| p.canonical_key())
                .filter(|pk| node_by_key.contains_key(pk));
            (n.path.canonical_key(), pkey)
        })
        .collect();
    let mut root_of: BTreeMap<String, String> = BTreeMap::new();
    for node in &nodes {
        let key = node.path.canonical_key();
        let mut cur = key.clone();
        for _ in 0..nodes.len() {
            if let Some(Some(pk)) = parent_key_of.get(&cur) {
                cur = pk.clone();
            } else {
                break;
            }
        }
        root_of.insert(key, cur);
    }

    let mut uf: BTreeMap<String, String> = root_of
        .values()
        .cloned()
        .map(|r| (r.clone(), r))
        .collect();
    fn uf_find(uf: &mut BTreeMap<String, String>, k: &str) -> String {
        let mut cur = k.to_string();
        while let Some(p) = uf.get(&cur).cloned() {
            if p == cur {
                break;
            }
            cur = p;
        }
        let mut walk = k.to_string();
        while let Some(p) = uf.get(&walk).cloned() {
            if p == walk || p == cur {
                break;
            }
            uf.insert(walk, cur.clone());
            walk = p;
        }
        cur
    }
    for edge in &edges {
        let sk = edge.source_node.canonical_key();
        let dk = edge.target_node.canonical_key();
        if let (Some(rs), Some(rd)) = (root_of.get(&sk).cloned(), root_of.get(&dk).cloned()) {
            let fs = uf_find(&mut uf, &rs);
            let fd = uf_find(&mut uf, &rd);
            if fs != fd {
                let (keep, drop) = if fs < fd { (fs, fd) } else { (fd, fs) };
                uf.insert(drop, keep);
            }
        }
    }

    struct ComponentGroup<'a> {
        min_key: (Span, String),
        nodes: Vec<&'a LayoutNodeSpec>,
        edges: Vec<&'a LayoutEdgeSpec>,
    }
    let mut groups: BTreeMap<String, ComponentGroup<'_>> = BTreeMap::new();
    for node in &nodes {
        let key = node.path.canonical_key();
        let root = &root_of[&key];
        let rep = uf_find(&mut uf, root);
        let sort_key = (node.span.clone(), key);
        let entry = groups.entry(rep).or_insert_with(|| ComponentGroup {
            min_key: sort_key.clone(),
            nodes: Vec::new(),
            edges: Vec::new(),
        });
        if sort_key < entry.min_key {
            entry.min_key = sort_key;
        }
        entry.nodes.push(node);
    }
    for edge in &edges {
        let sk = edge.source_node.canonical_key();
        let dk = edge.target_node.canonical_key();
        if let (Some(rs), Some(rd)) = (root_of.get(&sk), root_of.get(&dk)) {
            let rep = uf_find(&mut uf, rs);
            let rep_d = uf_find(&mut uf, rd);
            if rep == rep_d {
                if let Some(g) = groups.get_mut(&rep) {
                    g.edges.push(edge);
                }
            }
        }
    }

    let mut ordered_components: Vec<ComponentGroup<'_>> = groups.into_values().collect();
    ordered_components.sort_by(|a, b| a.min_key.cmp(&b.min_key));

    let target_aspect = effective_aspect_ratio(input.target_aspect_ratio);
    let mut base_rects: BTreeMap<String, Rect2> = BTreeMap::new();
    if ordered_components.len() <= 1 {
        if let Some(comp) = ordered_components.into_iter().next() {
            for (k, r) in
                layout_component_with_dagre(&comp.nodes, &comp.edges, input.direction, target_aspect)
            {
                base_rects.insert(
                    k,
                    Rect2 {
                        x: r.x + 32.0,
                        y: r.y + 32.0,
                        w: r.w,
                        h: r.h,
                    },
                );
            }
        }
    } else {
        let gap_x = 56.0f32;
        let gap_y = 56.0f32;
        let comp_layouts: Vec<(BTreeMap<String, Rect2>, f32, f32)> = ordered_components
            .into_iter()
            .map(|comp| {
                let comp_rects = layout_component_with_dagre(
                    &comp.nodes,
                    &comp.edges,
                    input.direction,
                    target_aspect,
                );
                let mut comp_w = 0.0f32;
                let mut comp_h = 0.0f32;
                for r in comp_rects.values() {
                    comp_w = comp_w.max(r.x + r.w);
                    comp_h = comp_h.max(r.y + r.h);
                }
                (comp_rects, comp_w, comp_h)
            })
            .collect();

        let max_comp_w = comp_layouts.iter().map(|c| c.1).fold(0.0f32, f32::max);
        let total_w_all: f32 = comp_layouts.iter().map(|c| c.1).sum::<f32>()
            + gap_x * comp_layouts.len().saturating_sub(1) as f32;
        let total_area: f32 = comp_layouts
            .iter()
            .map(|c| (c.1 + gap_x) * (c.2 + gap_y))
            .sum();

        let mut candidates: Vec<f32> = Vec::new();
        candidates.push(max_comp_w);
        candidates.push(total_w_all);
        candidates.push((total_area * target_aspect).sqrt().max(max_comp_w));
        for rows in 1..=comp_layouts.len().min(16) {
            candidates.push((total_w_all / rows as f32).max(max_comp_w));
        }
        if comp_layouts.len() <= 32 {
            let mut prefix = 0.0f32;
            for (idx, c) in comp_layouts.iter().enumerate() {
                if idx > 0 {
                    prefix += gap_x;
                }
                prefix += c.1;
                candidates.push(prefix.max(max_comp_w));
            }
        }

        let simulate_shelf = |max_row_w: f32| -> (f32, f32) {
            let mut cursor_x = 0.0f32;
            let mut cursor_y = 0.0f32;
            let mut row_h = 0.0f32;
            let mut packed_w = 0.0f32;
            let mut packed_h = 0.0f32;
            for &(_, comp_w, comp_h) in &comp_layouts {
                if cursor_x > 0.0 {
                    if cursor_x + gap_x + comp_w > max_row_w {
                        cursor_x = 0.0;
                        cursor_y += row_h + gap_y;
                        row_h = 0.0;
                    } else {
                        cursor_x += gap_x;
                    }
                }
                packed_w = packed_w.max(cursor_x + comp_w);
                packed_h = packed_h.max(cursor_y + comp_h);
                cursor_x += comp_w;
                row_h = row_h.max(comp_h);
            }
            (packed_w, packed_h)
        };

        let mut best_row_w = max_comp_w;
        let mut best_score = (f32::MAX, f32::MAX);
        for cand in candidates {
            let (pw, ph) = simulate_shelf(cand);
            let score = fit_cost(pw, ph, target_aspect);
            if better_cost(score, best_score) {
                best_score = score;
                best_row_w = cand;
            }
        }

        let mut cursor_x = 32.0f32;
        let mut cursor_y = 32.0f32;
        let mut row_h = 0.0f32;
        for (comp_rects, comp_w, comp_h) in comp_layouts {
            if cursor_x > 32.0 {
                if cursor_x + gap_x + comp_w > 32.0 + best_row_w {
                    cursor_x = 32.0;
                    cursor_y += row_h + gap_y;
                    row_h = 0.0;
                } else {
                    cursor_x += gap_x;
                }
            }
            for (k, r) in comp_rects {
                base_rects.insert(
                    k,
                    Rect2 {
                        x: r.x + cursor_x,
                        y: r.y + cursor_y,
                        w: r.w,
                        h: r.h,
                    },
                );
            }
            cursor_x += comp_w;
            row_h = row_h.max(comp_h);
        }
    }

    let has_compound = nodes.iter().any(|n| n.parent.is_some());

    // 3. Apply interactive node offsets.
    let mut positioned_nodes = BTreeMap::new();
    for node in &nodes {
        let key = node.path.canonical_key();
        let base = base_rects.get(&key).copied().unwrap_or(Rect2 {
            x: 0.0,
            y: 0.0,
            w: node.width,
            h: node.height,
        });
        let off = node_offsets
            .get(&key)
            .copied()
            .unwrap_or(Point2 { x: 0.0, y: 0.0 });
        let rect = Rect2 {
            x: base.x + off.x,
            y: base.y + off.y,
            w: base.w,
            h: base.h,
        };

        positioned_nodes.insert(
            key,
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
        let mut child_order: Vec<usize> = (0..nodes.len()).collect();
        child_order.sort_by(|&a, &b| {
            nodes[b]
                .path
                .0
                .len()
                .cmp(&nodes[a].path.0.len())
                .then_with(|| {
                    nodes[a]
                        .path
                        .canonical_key()
                        .cmp(&nodes[b].path.canonical_key())
                })
        });
        for idx in child_order {
            let node = &nodes[idx];
            if let Some(ref parent) = node.parent {
                let ckey = node.path.canonical_key();
                let pkey = parent.canonical_key();
                if let (Some(child_rect), Some(parent_node)) = (
                    positioned_nodes.get(&ckey).map(|n| n.rect),
                    positioned_nodes.get_mut(&pkey),
                ) {
                    let pad_x = 22.0;
                    let pad_top = 44.0_f32
                        .max(node_by_key.get(&pkey).map_or(0.0, |n| n.header_height));
                    let pad_bot = 20.0;
                    let min_x = parent_node.rect.x.min(child_rect.x - pad_x);
                    let min_y = parent_node.rect.y.min(child_rect.y - pad_top);
                    let max_x = (parent_node.rect.x + parent_node.rect.w)
                        .max(child_rect.x + child_rect.w + pad_x);
                    let max_y = (parent_node.rect.y + parent_node.rect.h)
                        .max(child_rect.y + child_rect.h + pad_bot);
                    parent_node.rect = Rect2 {
                        x: min_x,
                        y: min_y,
                        w: max_x - min_x,
                        h: max_y - min_y,
                    };
                }
            }
        }
    }

    let mut obstacles = Vec::with_capacity(nodes.len());
    let mut min_x = f32::MAX;
    let mut min_y = f32::MAX;
    let mut max_x = f32::MIN;
    let mut max_y = f32::MIN;

    // Collect read-only centers so smart port pinning can orient ports toward connected neighbors.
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

    for node in &nodes {
        let key = node.path.canonical_key();
        if let Some(pnode) = positioned_nodes.get_mut(&key) {
            pnode.ports = pin_ports_on_border(
                &key,
                node.shape,
                &node.ports,
                pnode.rect,
                &edges,
                &node_centers,
                input.direction,
                port_overrides,
            );
            min_x = min_x.min(pnode.rect.x);
            min_y = min_y.min(pnode.rect.y);
            max_x = max_x.max(pnode.rect.x + pnode.rect.w);
            max_y = max_y.max(pnode.rect.y + pnode.rect.h);
            obstacles.push((key, pnode.rect));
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

    // 4. Route edges orthogonally between pinned port anchors around block obstacles.
    let mut routed_edges = Vec::with_capacity(edges.len());
    for (idx, edge) in edges.iter().enumerate() {
        let src_key = edge.source_node.canonical_key();
        let dst_key = edge.target_node.canonical_key();
        let (Some(src_node), Some(dst_node)) =
            (positioned_nodes.get(&src_key), positioned_nodes.get(&dst_key))
        else {
            continue;
        };

        let ((start, start_dir), (end, end_dir)) = resolve_edge_anchors(
            src_node,
            edge.source_port.as_deref(),
            dst_node,
            edge.target_port.as_deref(),
            input.direction,
        );

        // Keep `src_key` and `dst_key` as active obstacles so paths wrap around them cleanly
        // outside their port stubs; exclude enclosing/ancestor compound containers.
        let mut excluded_keys = BTreeSet::new();
        for (okey, orect) in &obstacles {
            if okey != &src_key
                && okey != &dst_key
                && (src_key.starts_with(&format!("{okey}/"))
                    || dst_key.starts_with(&format!("{okey}/"))
                    || rect_encloses(*orect, src_node.rect)
                    || rect_encloses(*orect, dst_node.rect))
            {
                excluded_keys.insert(okey.clone());
            }
        }

        let lane_offset = ((idx % 5) as f32 - 2.0) * 8.0;
        let waypoints = route_orthogonal_astar(
            start,
            start_dir,
            end,
            end_dir,
            &obstacles,
            &excluded_keys,
            global_bounds,
            lane_offset,
        );

        routed_edges.push(RoutedEdge {
            id: edge.id.clone(),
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

fn layout_sequence_diagram(
    nodes: &[LayoutNodeSpec],
    edges: &[LayoutEdgeSpec],
    node_offsets: &BTreeMap<String, Point2>,
) -> LayoutOutput {
    const HEADER_H: f32 = 46.0;
    const FIRST_ROW_OFFSET: f32 = 36.0;
    const ROW_H: f32 = 54.0;
    const BOTTOM_PAD: f32 = 28.0;

    let node_by_key: BTreeMap<String, &LayoutNodeSpec> =
        nodes.iter().map(|n| (n.path.canonical_key(), n)).collect();
    let mut comp_order: Vec<String> = Vec::new();
    let mut comp_nodes: BTreeMap<String, Vec<&LayoutNodeSpec>> = BTreeMap::new();

    for node in nodes {
        let key = node.path.canonical_key();
        let root_key = node
            .parent
            .as_ref()
            .map(|p| p.canonical_key())
            .filter(|pk| node_by_key.contains_key(pk))
            .unwrap_or_else(|| key.clone());
        if !comp_nodes.contains_key(&root_key) {
            comp_order.push(root_key.clone());
        }
        comp_nodes.entry(root_key).or_default().push(node);
    }

    let mut positioned_nodes: BTreeMap<String, PositionedNode> = BTreeMap::new();
    let mut routed_edges: Vec<RoutedEdge> = Vec::new();
    let mut cursor_y = 32.0f32;
    let mut min_x = f32::MAX;
    let mut min_y = f32::MAX;
    let mut max_x = f32::MIN;
    let mut max_y = f32::MIN;

    for root_key in comp_order {
        let Some(cnodes) = comp_nodes.get(&root_key) else {
            continue;
        };
        let frame_spec = cnodes
            .iter()
            .copied()
            .find(|n| n.path.canonical_key() == root_key && n.shape != NodeShape::Lifeline);
        let lifelines: Vec<&LayoutNodeSpec> = cnodes
            .iter()
            .copied()
            .filter(|n| n.shape == NodeShape::Lifeline)
            .collect();
        let lifeline_keys: BTreeSet<String> =
            lifelines.iter().map(|l| l.path.canonical_key()).collect();

        let msg_edges: Vec<&LayoutEdgeSpec> = edges
            .iter()
            .filter(|e| {
                e.kind == RelationshipKind::Message
                    && lifeline_keys.contains(&e.source_node.canonical_key())
                    && lifeline_keys.contains(&e.target_node.canonical_key())
            })
            .collect();
        let order_edges: Vec<&LayoutEdgeSpec> = edges
            .iter()
            .filter(|e| {
                e.kind == RelationshipKind::Succession
                    && lifeline_keys.contains(&e.source_node.canonical_key())
                    && lifeline_keys.contains(&e.target_node.canonical_key())
            })
            .collect();

        // Causal row assignment via deterministic Kahn topological sort breaking ties by AST span.
        let mut event_to_msgs: BTreeMap<(String, String), Vec<usize>> = BTreeMap::new();
        for (mi, e) in msg_edges.iter().enumerate() {
            if let Some(ref sp) = e.source_port {
                event_to_msgs
                    .entry((e.source_node.canonical_key(), sp.clone()))
                    .or_default()
                    .push(mi);
            }
            if let Some(ref tp) = e.target_port {
                event_to_msgs
                    .entry((e.target_node.canonical_key(), tp.clone()))
                    .or_default()
                    .push(mi);
            }
        }

        let mut adj: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); msg_edges.len()];
        let mut indeg: Vec<usize> = vec![0; msg_edges.len()];
        for ord in &order_edges {
            if let (Some(sp), Some(tp)) = (&ord.source_port, &ord.target_port) {
                let s_key = (ord.source_node.canonical_key(), sp.clone());
                let t_key = (ord.target_node.canonical_key(), tp.clone());
                if let (Some(befores), Some(afters)) =
                    (event_to_msgs.get(&s_key), event_to_msgs.get(&t_key))
                {
                    for &u in befores {
                        for &v in afters {
                            if u != v && adj[u].insert(v) {
                                indeg[v] += 1;
                            }
                        }
                    }
                }
            }
        }

        let mut ready: BTreeSet<usize> = (0..msg_edges.len()).filter(|&i| indeg[i] == 0).collect();
        let mut msg_order: Vec<usize> = Vec::with_capacity(msg_edges.len());
        let mut visited: Vec<bool> = vec![false; msg_edges.len()];
        while let Some(u) = ready.pop_first() {
            visited[u] = true;
            msg_order.push(u);
            for &v in &adj[u] {
                indeg[v] -= 1;
                if indeg[v] == 0 {
                    ready.insert(v);
                }
            }
        }
        for i in 0..msg_edges.len() {
            if !visited[i] {
                msg_order.push(i);
            }
        }

        let mut row_of_event: BTreeMap<(String, String), usize> = BTreeMap::new();
        for (row, &msg_idx) in msg_order.iter().enumerate() {
            let e = msg_edges[msg_idx];
            if let Some(ref sp) = e.source_port {
                row_of_event
                    .entry((e.source_node.canonical_key(), sp.clone()))
                    .or_insert(row);
            }
            if let Some(ref tp) = e.target_port {
                row_of_event
                    .entry((e.target_node.canonical_key(), tp.clone()))
                    .or_insert(row);
            }
        }

        let mut max_row = msg_edges.len().saturating_sub(1);
        for ll in &lifelines {
            let ll_key = ll.path.canonical_key();
            let mut next_extra_row = msg_edges.len();
            for p in &ll.ports {
                let k = (ll_key.clone(), p.name.clone());
                if let Some(&r) = row_of_event.get(&k) {
                    max_row = max_row.max(r);
                } else {
                    row_of_event.insert(k, next_extra_row);
                    max_row = max_row.max(next_extra_row);
                    next_extra_row += 1;
                }
            }
        }
        let row_count = (max_row + 1).max(msg_edges.len()).max(1);
        let lifeline_h = HEADER_H + FIRST_ROW_OFFSET + (row_count as f32) * ROW_H + BOTTOM_PAD;

        let col_idx_of: BTreeMap<String, usize> = lifelines
            .iter()
            .enumerate()
            .map(|(i, l)| (l.path.canonical_key(), i))
            .collect();
        let mut col_gaps = vec![120.0f32; lifelines.len().saturating_sub(1)];
        for e in &msg_edges {
            if let (Some(&si), Some(&di)) = (
                col_idx_of.get(&e.source_node.canonical_key()),
                col_idx_of.get(&e.target_node.canonical_key()),
            ) {
                if si != di {
                    let (lo, hi) = if si < di { (si, di) } else { (di, si) };
                    let needed = e
                        .label
                        .as_deref()
                        .map_or(0.0, |l| l.chars().count() as f32 * 7.2 + 48.0)
                        .clamp(120.0, 240.0);
                    if hi == lo + 1 {
                        col_gaps[lo] = col_gaps[lo].max(needed);
                    } else {
                        let each = needed / ((hi - lo) as f32);
                        for g in &mut col_gaps[lo..hi] {
                            *g = (*g).max(each);
                        }
                    }
                }
            }
        }

        let pad_x = 28.0f32;
        let pad_top = 48.0f32;
        let pad_bot = 24.0f32;
        let base_x = 32.0 + if frame_spec.is_some() { pad_x } else { 0.0 };
        let base_y = cursor_y + if frame_spec.is_some() { pad_top } else { 0.0 };
        let mut cur_x = base_x;
        let mut comp_max_y = base_y + lifeline_h;

        let mut f_min_x = f32::MAX;
        let mut f_min_y = f32::MAX;
        let mut f_max_x = f32::MIN;
        let mut f_max_y = f32::MIN;

        for (i, ll) in lifelines.iter().enumerate() {
            let ll_key = ll.path.canonical_key();
            let off = node_offsets
                .get(&ll_key)
                .copied()
                .unwrap_or(Point2 { x: 0.0, y: 0.0 });
            let rect = Rect2 {
                x: cur_x + off.x,
                y: base_y + off.y,
                w: ll.width,
                h: lifeline_h,
            };
            f_min_x = f_min_x.min(rect.x);
            f_min_y = f_min_y.min(rect.y);
            f_max_x = f_max_x.max(rect.x + rect.w);
            f_max_y = f_max_y.max(rect.y + rect.h);

            let cx = rect.x + rect.w * 0.5;
            let ports: Vec<PositionedPort> = ll
                .ports
                .iter()
                .map(|p| {
                    let row = row_of_event
                        .get(&(ll_key.clone(), p.name.clone()))
                        .copied()
                        .unwrap_or(0);
                    let py = rect.y + HEADER_H + FIRST_ROW_OFFSET + (row as f32) * ROW_H;
                    PositionedPort {
                        name: p.name.clone(),
                        direction: p.direction,
                        is_conjugated: p.is_conjugated,
                        type_label: p.type_label.clone(),
                        side: PortSide::Right,
                        offset: ((py - rect.y) / rect.h).clamp(0.05, 0.95),
                        anchor: Point2 { x: cx, y: py },
                        normal: Point2 { x: 1.0, y: 0.0 },
                    }
                })
                .collect();

            min_x = min_x.min(rect.x);
            min_y = min_y.min(rect.y);
            max_x = max_x.max(rect.x + rect.w);
            max_y = max_y.max(rect.y + rect.h);
            comp_max_y = comp_max_y.max(rect.y + rect.h);

            positioned_nodes.insert(
                ll_key,
                PositionedNode {
                    path: ll.path.clone(),
                    label: ll.label.clone(),
                    shape: ll.shape,
                    rect,
                    ports,
                },
            );
            if i < col_gaps.len() {
                cur_x += ll.width + col_gaps[i];
            } else {
                cur_x += ll.width;
            }
        }

        if let Some(frame) = frame_spec {
            let fkey = frame.path.canonical_key();
            let frame_rect = if f_min_x.is_finite() {
                let rx = f_min_x - pad_x;
                let ry = f_min_y - pad_top;
                let rw = (f_max_x + pad_x - rx).max(frame.width);
                let rh = (f_max_y + pad_bot - ry).max(frame.height);
                Rect2 {
                    x: rx,
                    y: ry,
                    w: rw,
                    h: rh,
                }
            } else {
                let off = node_offsets
                    .get(&fkey)
                    .copied()
                    .unwrap_or(Point2 { x: 0.0, y: 0.0 });
                Rect2 {
                    x: 32.0 + off.x,
                    y: cursor_y + off.y,
                    w: frame.width,
                    h: frame.height,
                }
            };
            min_x = min_x.min(frame_rect.x);
            min_y = min_y.min(frame_rect.y);
            max_x = max_x.max(frame_rect.x + frame_rect.w);
            max_y = max_y.max(frame_rect.y + frame_rect.h);
            comp_max_y = comp_max_y.max(frame_rect.y + frame_rect.h);
            positioned_nodes.insert(
                fkey,
                PositionedNode {
                    path: frame.path.clone(),
                    label: frame.label.clone(),
                    shape: frame.shape,
                    rect: frame_rect,
                    ports: Vec::new(),
                },
            );
        }

        for (row, &msg_idx) in msg_order.iter().enumerate() {
            let e = msg_edges[msg_idx];
            let src_key = e.source_node.canonical_key();
            let dst_key = e.target_node.canonical_key();
            let (Some(src_n), Some(dst_n)) =
                (positioned_nodes.get(&src_key), positioned_nodes.get(&dst_key))
            else {
                continue;
            };
            let src_cx = src_n.rect.x + src_n.rect.w * 0.5;
            let dst_cx = dst_n.rect.x + dst_n.rect.w * 0.5;
            let src_y = src_n.rect.y + HEADER_H + FIRST_ROW_OFFSET + (row as f32) * ROW_H;
            let dst_y = dst_n.rect.y + HEADER_H + FIRST_ROW_OFFSET + (row as f32) * ROW_H;
            let waypoints = if src_key == dst_key {
                vec![
                    Point2 {
                        x: src_cx,
                        y: src_y - 10.0,
                    },
                    Point2 {
                        x: src_cx + 48.0,
                        y: src_y - 10.0,
                    },
                    Point2 {
                        x: src_cx + 48.0,
                        y: src_y + 10.0,
                    },
                    Point2 {
                        x: src_cx,
                        y: src_y + 10.0,
                    },
                ]
            } else {
                vec![
                    Point2 {
                        x: src_cx,
                        y: src_y,
                    },
                    Point2 {
                        x: dst_cx,
                        y: dst_y,
                    },
                ]
            };
            routed_edges.push(RoutedEdge {
                id: e.id.clone(),
                kind: e.kind,
                label: e.label.clone(),
                guard: e.guard.clone(),
                waypoints,
            });
        }

        cursor_y = comp_max_y + 48.0;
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

fn effective_aspect_ratio(raw: f32) -> f32 {
    if raw.is_finite() && raw > 0.0 {
        raw.clamp(0.6, 3.0)
    } else {
        1.6
    }
}

fn fit_cost(w: f32, h: f32, target_aspect: f32) -> (f32, f32) {
    ((w / target_aspect.max(0.1)).max(h), w * h)
}

fn better_cost(a: (f32, f32), b: (f32, f32)) -> bool {
    a.0 < b.0 - 1e-3 || ((a.0 - b.0).abs() <= 1e-3 && a.1 < b.1)
}

fn pack_grid_rects(
    items: &[(String, Rect2)],
    cols: usize,
    gap_x: f32,
    gap_y: f32,
) -> (Vec<(String, f32, f32)>, f32, f32) {
    let cols = cols.max(1);
    let mut out = Vec::with_capacity(items.len());
    let mut cur_x = 0.0f32;
    let mut cur_y = 0.0f32;
    let mut row_h = 0.0f32;
    let mut grid_w = 0.0f32;
    let mut grid_h = 0.0f32;
    let mut col_idx = 0usize;

    for (key, r) in items {
        if col_idx >= cols {
            cur_x = 0.0;
            cur_y += row_h + gap_y;
            row_h = 0.0;
            col_idx = 0;
        }
        if col_idx > 0 {
            cur_x += gap_x;
        }
        out.push((key.clone(), cur_x, cur_y));
        cur_x += r.w;
        row_h = row_h.max(r.h);
        grid_w = grid_w.max(cur_x);
        grid_h = grid_h.max(cur_y + row_h);
        col_idx += 1;
    }
    (out, grid_w, grid_h)
}

fn layout_component_with_dagre(
    comp_nodes: &[&LayoutNodeSpec],
    comp_edges: &[&LayoutEdgeSpec],
    direction: LayoutDirection,
    target_aspect: f32,
) -> BTreeMap<String, Rect2> {
    let has_compound = comp_nodes.iter().any(|n| n.parent.is_some());
    let spec_by_key: BTreeMap<String, &LayoutNodeSpec> = comp_nodes
        .iter()
        .map(|n| (n.path.canonical_key(), *n))
        .collect();
    let parent_of: BTreeMap<String, Option<String>> = comp_nodes
        .iter()
        .map(|n| {
            let k = n.path.canonical_key();
            let p = n
                .parent
                .as_ref()
                .map(|pp| pp.canonical_key())
                .filter(|pk| pk != &k && spec_by_key.contains_key(pk));
            (k, p)
        })
        .collect();
    let mut children_of: BTreeMap<Option<String>, Vec<String>> = BTreeMap::new();
    for node in comp_nodes {
        let key = node.path.canonical_key();
        let p = parent_of.get(&key).cloned().flatten();
        children_of.entry(p).or_default().push(key);
    }
    let mut depth_of: BTreeMap<String, usize> = BTreeMap::new();
    let mut max_depth = 0usize;
    for node in comp_nodes {
        let key = node.path.canonical_key();
        let mut d = 0usize;
        let mut cur = key.clone();
        for _ in 0..comp_nodes.len() {
            if let Some(Some(pk)) = parent_of.get(&cur) {
                d += 1;
                cur = pk.clone();
            } else {
                break;
            }
        }
        max_depth = max_depth.max(d);
        depth_of.insert(key, d);
    }

    let mut edge_touched_keys: BTreeSet<String> = BTreeSet::new();
    for edge in comp_edges {
        for start in [edge.source_node.canonical_key(), edge.target_node.canonical_key()] {
            if !spec_by_key.contains_key(&start) {
                continue;
            }
            let mut cur = start;
            for _ in 0..comp_nodes.len() {
                if !edge_touched_keys.insert(cur.clone()) {
                    break;
                }
                if let Some(Some(pk)) = parent_of.get(&cur) {
                    cur = pk.clone();
                } else {
                    break;
                }
            }
        }
    }

    let is_isolated_child = |key: &str| -> bool {
        parent_of.get(key).is_some_and(Option::is_some) && !edge_touched_keys.contains(key)
    };
    let dagre_parent_keys: BTreeSet<String> = comp_nodes
        .iter()
        .filter(|n| !is_isolated_child(&n.path.canonical_key()))
        .filter_map(|n| parent_of.get(&n.path.canonical_key()).and_then(Clone::clone))
        .collect();

    let mut graph: Graph<NodeLabel, EdgeLabel> = Graph::with_options(GraphOptions {
        directed: true,
        multigraph: true,
        compound: has_compound,
    });

    for node in comp_nodes {
        let key = node.path.canonical_key();
        if is_isolated_child(&key) {
            continue;
        }
        let is_parent = dagre_parent_keys.contains(&key);
        graph.set_node(
            key,
            Some(NodeLabel {
                width: node.width as f64,
                height: node.height as f64,
                padding: if is_parent { 32.0 } else { 20.0 },
                padding_x: is_parent.then_some(26.0),
                padding_y: is_parent.then_some(44.0),
                ..Default::default()
            }),
        );
    }

    if has_compound {
        for node in comp_nodes {
            let key = node.path.canonical_key();
            if is_isolated_child(&key) {
                continue;
            }
            if let Some(Some(pkey)) = parent_of.get(&key) {
                if graph.has_node(pkey) {
                    graph.set_parent(&key, Some(pkey));
                }
            }
        }
    }

    for edge in comp_edges {
        let src = edge.source_node.canonical_key();
        let dst = edge.target_node.canonical_key();
        if graph.has_node(&src) && graph.has_node(&dst) {
            graph.set_edge(
                src,
                dst,
                Some(EdgeLabel {
                    minlen: 1,
                    weight: 1,
                    ..Default::default()
                }),
                Some(&edge.id),
            );
        }
    }

    let rankdir = match direction {
        LayoutDirection::LeftToRight => RankDir::LR,
        LayoutDirection::TopToBottom => RankDir::TB,
    };

    layout(
        &mut graph,
        Some(LayoutOptions {
            rankdir,
            nodesep: 48.0,
            ranksep: 68.0,
            edgesep: 24.0,
            marginx: 32.0,
            marginy: 32.0,
            ..Default::default()
        }),
    );

    let mut rects = BTreeMap::new();
    for node in comp_nodes {
        let key = node.path.canonical_key();
        let rect = match graph.node(&key) {
            Some(nl) => {
                let cx = nl.x.unwrap_or(0.0) as f32;
                let cy = nl.y.unwrap_or(0.0) as f32;
                let w = nl.width.max(node.width as f64) as f32;
                let h = nl.height.max(node.height as f64) as f32;
                Rect2 {
                    x: cx - w * 0.5,
                    y: cy - h * 0.5,
                    w,
                    h,
                }
            }
            None => Rect2 {
                x: 0.0,
                y: 0.0,
                w: node.width,
                h: node.height,
            },
        };
        rects.insert(key, rect);
    }

    fn shift_subtree(
        key: &str,
        dx: f32,
        dy: f32,
        children_of: &BTreeMap<Option<String>, Vec<String>>,
        rects: &mut BTreeMap<String, Rect2>,
    ) {
        if let Some(r) = rects.get_mut(key) {
            r.x += dx;
            r.y += dy;
        }
        if let Some(children) = children_of.get(&Some(key.to_string())) {
            for child in children {
                shift_subtree(child, dx, dy, children_of, rects);
            }
        }
    }

    for d in (0..=max_depth).rev() {
        if has_compound {
            let parents_at_d: Vec<String> = comp_nodes
                .iter()
                .map(|n| n.path.canonical_key())
                .filter(|k| {
                    depth_of.get(k).copied() == Some(d)
                        && children_of
                            .get(&Some(k.clone()))
                            .is_some_and(|c| !c.is_empty())
                })
                .collect();
            for pkey in parents_at_d {
                let spec = spec_by_key[&pkey];
                let pad_x = 22.0f32;
                let pad_top = 44.0_f32.max(spec.header_height);
                let pad_bot = 20.0f32;
                let children = children_of
                    .get(&Some(pkey.clone()))
                    .cloned()
                    .unwrap_or_default();
                let mut connected_children = Vec::new();
                let mut isolated_children = Vec::new();
                for ckey in &children {
                    if edge_touched_keys.contains(ckey) {
                        connected_children.push(ckey.clone());
                    } else {
                        isolated_children.push(ckey.clone());
                    }
                }

                if !isolated_children.is_empty() {
                    let iso_items: Vec<(String, Rect2)> = isolated_children
                        .iter()
                        .filter_map(|k| rects.get(k).map(|&r| (k.clone(), r)))
                        .collect();
                    let gap_x = 24.0f32;
                    let gap_y = 24.0f32;
                    let region_gap = 36.0f32;
                    let max_cols = iso_items.len().clamp(1, 12);

                    if connected_children.is_empty() {
                        let mut best_placements = Vec::new();
                        let mut best_score = (f32::MAX, f32::MAX);
                        for cols in 1..=max_cols {
                            let (placements, grid_w, grid_h) =
                                pack_grid_rects(&iso_items, cols, gap_x, gap_y);
                            let cw = (grid_w + 2.0 * pad_x).max(spec.width);
                            let ch = (grid_h + pad_top + pad_bot).max(spec.height);
                            let score = fit_cost(cw, ch, target_aspect);
                            if better_cost(score, best_score) {
                                best_score = score;
                                best_placements = placements;
                            }
                        }
                        for (ckey, gx, gy) in best_placements {
                            if let Some(cur) = rects.get(&ckey).copied() {
                                shift_subtree(
                                    &ckey,
                                    gx - cur.x,
                                    gy - cur.y,
                                    &children_of,
                                    &mut rects,
                                );
                            }
                        }
                    } else {
                        let mut conn_min_x = f32::MAX;
                        let mut conn_min_y = f32::MAX;
                        let mut conn_max_x = f32::MIN;
                        let mut conn_max_y = f32::MIN;
                        for ckey in &connected_children {
                            if let Some(cr) = rects.get(ckey) {
                                conn_min_x = conn_min_x.min(cr.x);
                                conn_min_y = conn_min_y.min(cr.y);
                                conn_max_x = conn_max_x.max(cr.x + cr.w);
                                conn_max_y = conn_max_y.max(cr.y + cr.h);
                            }
                        }
                        let conn_w = (conn_max_x - conn_min_x).max(0.0);
                        let conn_h = (conn_max_y - conn_min_y).max(0.0);
                        let mut best_ox = conn_min_x;
                        let mut best_oy = conn_max_y + region_gap;
                        let mut best_placements = Vec::new();
                        let mut best_score = (f32::MAX, f32::MAX);

                        for cols in 1..=max_cols {
                            let (placements, grid_w, grid_h) =
                                pack_grid_rects(&iso_items, cols, gap_x, gap_y);
                            // Candidate 1: Right of connected cluster
                            let rw = (conn_w + region_gap + grid_w + 2.0 * pad_x).max(spec.width);
                            let rh = (conn_h.max(grid_h) + pad_top + pad_bot).max(spec.height);
                            let r_score = fit_cost(rw, rh, target_aspect);
                            if better_cost(r_score, best_score) {
                                best_score = r_score;
                                best_ox = conn_max_x + region_gap;
                                best_oy = conn_min_y;
                                best_placements = placements.clone();
                            }
                            // Candidate 2: Below connected cluster
                            let bw = (conn_w.max(grid_w) + 2.0 * pad_x).max(spec.width);
                            let bh = (conn_h + region_gap + grid_h + pad_top + pad_bot)
                                .max(spec.height);
                            let b_score = fit_cost(bw, bh, target_aspect);
                            if better_cost(b_score, best_score) {
                                best_score = b_score;
                                best_ox = conn_min_x;
                                best_oy = conn_max_y + region_gap;
                                best_placements = placements;
                            }
                        }
                        for (ckey, gx, gy) in best_placements {
                            if let Some(cur) = rects.get(&ckey).copied() {
                                shift_subtree(
                                    &ckey,
                                    (best_ox + gx) - cur.x,
                                    (best_oy + gy) - cur.y,
                                    &children_of,
                                    &mut rects,
                                );
                            }
                        }
                    }
                }

                let mut c_min_x = f32::MAX;
                let mut c_min_y = f32::MAX;
                let mut c_max_x = f32::MIN;
                let mut c_max_y = f32::MIN;
                for ckey in &children {
                    if let Some(cr) = rects.get(ckey) {
                        c_min_x = c_min_x.min(cr.x);
                        c_min_y = c_min_y.min(cr.y);
                        c_max_x = c_max_x.max(cr.x + cr.w);
                        c_max_y = c_max_y.max(cr.y + cr.h);
                    }
                }
                if c_min_x.is_finite() {
                    let min_x = c_min_x - pad_x;
                    let min_y = c_min_y - pad_top;
                    let max_x = (c_max_x + pad_x).max(min_x + spec.width);
                    let max_y = (c_max_y + pad_bot).max(min_y + spec.height);
                    rects.insert(
                        pkey,
                        Rect2 {
                            x: min_x,
                            y: min_y,
                            w: max_x - min_x,
                            h: max_y - min_y,
                        },
                    );
                }
            }
        }

        let mut sibling_groups: BTreeMap<Option<String>, Vec<String>> = BTreeMap::new();
        for node in comp_nodes {
            let key = node.path.canonical_key();
            if depth_of.get(&key).copied() == Some(d) && !is_isolated_child(&key) {
                let parent = parent_of.get(&key).cloned().flatten();
                sibling_groups.entry(parent).or_default().push(key);
            }
        }
        let gap_x = 24.0f32;
        let gap_y = 24.0f32;
        for (_, mut siblings) in sibling_groups {
            if siblings.len() < 2 {
                continue;
            }
            for _ in 0..16 {
                siblings.sort_by(|ka, kb| {
                    let ra = rects[ka];
                    let rb = rects[kb];
                    match direction {
                        LayoutDirection::TopToBottom => ra
                            .y
                            .total_cmp(&rb.y)
                            .then_with(|| ra.x.total_cmp(&rb.x))
                            .then_with(|| ka.cmp(kb)),
                        LayoutDirection::LeftToRight => ra
                            .x
                            .total_cmp(&rb.x)
                            .then_with(|| ra.y.total_cmp(&rb.y))
                            .then_with(|| ka.cmp(kb)),
                    }
                });
                let mut moved = false;
                for i in 0..siblings.len() {
                    for j in (i + 1)..siblings.len() {
                        let a = rects[&siblings[i]];
                        let b = rects[&siblings[j]];
                        let overlap_x =
                            a.x + 1e-3 < b.x + b.w + gap_x && b.x + 1e-3 < a.x + a.w + gap_x;
                        let overlap_y =
                            a.y + 1e-3 < b.y + b.h + gap_y && b.y + 1e-3 < a.y + a.h + gap_y;
                        if overlap_x && overlap_y {
                            let push_x = (a.x + a.w + gap_x) - b.x;
                            let push_y = (a.y + a.h + gap_y) - b.y;
                            let (dx, dy) = match direction {
                                LayoutDirection::TopToBottom => {
                                    if b.x >= a.x && push_x > 0.0 && push_x < push_y {
                                        (push_x, 0.0)
                                    } else {
                                        (0.0, push_y.max(0.0))
                                    }
                                }
                                LayoutDirection::LeftToRight => {
                                    if b.y >= a.y && push_y > 0.0 && push_y < push_x {
                                        (0.0, push_y)
                                    } else {
                                        (push_x.max(0.0), 0.0)
                                    }
                                }
                            };
                            if dx.abs() > 1e-3 || dy.abs() > 1e-3 {
                                shift_subtree(&siblings[j], dx, dy, &children_of, &mut rects);
                                moved = true;
                            }
                        }
                    }
                }
                if !moved {
                    break;
                }
            }
        }
    }

    let mut min_x = f32::MAX;
    let mut min_y = f32::MAX;
    for r in rects.values() {
        min_x = min_x.min(r.x);
        min_y = min_y.min(r.y);
    }
    if min_x.is_finite() && min_y.is_finite() {
        for r in rects.values_mut() {
            r.x -= min_x;
            r.y -= min_y;
        }
    }
    rects
}

fn pin_ports_on_border(
    node_key: &str,
    shape: NodeShape,
    specs: &[LayoutPortSpec],
    rect: Rect2,
    edges: &[LayoutEdgeSpec],
    node_centers: &BTreeMap<String, Point2>,
    direction: LayoutDirection,
    port_overrides: &BTreeMap<(String, String), PortPlacement>,
) -> Vec<PositionedPort> {
    let mut sorted = specs.to_vec();
    sorted.sort_by(|a, b| a.span.cmp(&b.span).then_with(|| a.name.cmp(&b.name)));

    let self_center = node_centers.get(node_key).copied().unwrap_or(Point2 {
        x: rect.x + rect.w * 0.5,
        y: rect.y + rect.h * 0.5,
    });

    // Collect either user-overridden placement or smart automatic side per port.
    let mut fixed_ports: Vec<(LayoutPortSpec, PortPlacement)> = Vec::new();
    let mut auto_top = Vec::new();
    let mut auto_right = Vec::new();
    let mut auto_bottom = Vec::new();
    let mut auto_left = Vec::new();
    let mut inout_idx = 0usize;

    for p in sorted {
        if let Some(&ovr) = port_overrides.get(&(node_key.to_string(), p.name.clone())) {
            fixed_ports.push((
                p,
                PortPlacement {
                    side: ovr.side,
                    offset: ovr.offset.clamp(0.1, 0.9),
                },
            ));
            continue;
        }

        // Check connected neighbors for this specific port first.
        let mut sum_dx = 0.0f32;
        let mut sum_dy = 0.0f32;
        let mut conn_count = 0usize;
        for e in edges {
            let src_k = e.source_node.canonical_key();
            let dst_k = e.target_node.canonical_key();
            if src_k == node_key && e.source_port.as_deref() == Some(p.name.as_str()) {
                if let Some(other) = node_centers.get(&dst_k) {
                    sum_dx += other.x - self_center.x;
                    sum_dy += other.y - self_center.y;
                    conn_count += 1;
                }
            } else if dst_k == node_key && e.target_port.as_deref() == Some(p.name.as_str()) {
                if let Some(other) = node_centers.get(&src_k) {
                    sum_dx += other.x - self_center.x;
                    sum_dy += other.y - self_center.y;
                    conn_count += 1;
                }
            }
        }

        let side = if shape == NodeShape::ActionBox && direction == LayoutDirection::TopToBottom {
            match p.direction.effective_direction(p.is_conjugated) {
                PortDirection::In => PortSide::Left,
                PortDirection::Out => PortSide::Right,
                PortDirection::InOut => {
                    let s = if inout_idx % 2 == 0 {
                        PortSide::Left
                    } else {
                        PortSide::Right
                    };
                    inout_idx += 1;
                    s
                }
            }
        } else if conn_count > 0 && (sum_dx.abs() > 1.0 || sum_dy.abs() > 1.0) {
            if sum_dx.abs() >= sum_dy.abs() {
                if sum_dx >= 0.0 {
                    PortSide::Right
                } else {
                    PortSide::Left
                }
            } else if sum_dy >= 0.0 {
                PortSide::Bottom
            } else {
                PortSide::Top
            }
        } else {
            match (p.direction.effective_direction(p.is_conjugated), direction) {
                (PortDirection::In, LayoutDirection::LeftToRight) => PortSide::Left,
                (PortDirection::Out, LayoutDirection::LeftToRight) => PortSide::Right,
                (PortDirection::In, LayoutDirection::TopToBottom) => PortSide::Top,
                (PortDirection::Out, LayoutDirection::TopToBottom) => PortSide::Bottom,
                (PortDirection::InOut, LayoutDirection::LeftToRight) => {
                    let s = if inout_idx % 2 == 0 {
                        PortSide::Left
                    } else {
                        PortSide::Right
                    };
                    inout_idx += 1;
                    s
                }
                (PortDirection::InOut, LayoutDirection::TopToBottom) => {
                    let sides = [
                        PortSide::Left,
                        PortSide::Right,
                        PortSide::Top,
                        PortSide::Bottom,
                    ];
                    let s = sides[inout_idx % sides.len()];
                    inout_idx += 1;
                    s
                }
            }
        };

        match side {
            PortSide::Top => auto_top.push(p),
            PortSide::Right => auto_right.push(p),
            PortSide::Bottom => auto_bottom.push(p),
            PortSide::Left => auto_left.push(p),
        }
    }

    let make_port = |p: &LayoutPortSpec, side: PortSide, t: f32| -> PositionedPort {
        let clamped = t.clamp(0.08, 0.92);
        let (anchor, normal) = match side {
            PortSide::Top => (
                Point2 {
                    x: rect.x + rect.w * clamped,
                    y: rect.y,
                },
                Point2 { x: 0.0, y: -1.0 },
            ),
            PortSide::Right => (
                Point2 {
                    x: rect.x + rect.w,
                    y: rect.y + rect.h * clamped,
                },
                Point2 { x: 1.0, y: 0.0 },
            ),
            PortSide::Bottom => (
                Point2 {
                    x: rect.x + rect.w * clamped,
                    y: rect.y + rect.h,
                },
                Point2 { x: 0.0, y: 1.0 },
            ),
            PortSide::Left => (
                Point2 {
                    x: rect.x,
                    y: rect.y + rect.h * clamped,
                },
                Point2 { x: -1.0, y: 0.0 },
            ),
        };
        PositionedPort {
            name: p.name.clone(),
            direction: p.direction,
            is_conjugated: p.is_conjugated,
            type_label: p.type_label.clone(),
            side,
            offset: clamped,
            anchor,
            normal,
        }
    };

    let mut out = Vec::new();
    for (p, placement) in &fixed_ports {
        out.push(make_port(p, placement.side, placement.offset));
    }
    for (side, list) in [
        (PortSide::Top, auto_top),
        (PortSide::Right, auto_right),
        (PortSide::Bottom, auto_bottom),
        (PortSide::Left, auto_left),
    ] {
        let count = list.len();
        for (i, p) in list.iter().enumerate() {
            let t = (i + 1) as f32 / (count + 1) as f32;
            out.push(make_port(p, side, t));
        }
    }
    out
}

fn rect_encloses(outer: Rect2, inner: Rect2) -> bool {
    outer.x <= inner.x + 0.5
        && outer.y <= inner.y + 0.5
        && outer.x + outer.w >= inner.x + inner.w - 0.5
        && outer.y + outer.h >= inner.y + inner.h - 0.5
}

fn resolve_edge_anchors(
    src_node: &PositionedNode,
    src_port: Option<&str>,
    dst_node: &PositionedNode,
    dst_port: Option<&str>,
    direction: LayoutDirection,
) -> ((Point2, Point2), (Point2, Point2)) {
    let custom_src = src_port
        .and_then(|name| src_node.ports.iter().find(|p| p.name == name))
        .map(|p| (p.anchor, p.normal));
    let custom_dst = dst_port
        .and_then(|name| dst_node.ports.iter().find(|p| p.name == name))
        .map(|p| (p.anchor, p.normal));

    let src_cy = src_node.rect.y + src_node.rect.h * 0.5;
    let dst_cy = dst_node.rect.y + dst_node.rect.h * 0.5;
    let src_cx = src_node.rect.x + src_node.rect.w * 0.5;
    let dst_cx = dst_node.rect.x + dst_node.rect.w * 0.5;

    let (default_src, default_dst) = match direction {
        LayoutDirection::LeftToRight => {
            if src_cx > dst_cx + 4.0 {
                // Loop back-edge in LR mode: exit bottom, enter bottom.
                (
                    (
                        Point2 {
                            x: src_cx,
                            y: src_node.rect.y + src_node.rect.h,
                        },
                        Point2 { x: 0.0, y: 1.0 },
                    ),
                    (
                        Point2 {
                            x: dst_cx,
                            y: dst_node.rect.y + dst_node.rect.h,
                        },
                        Point2 { x: 0.0, y: 1.0 },
                    ),
                )
            } else {
                (
                    (
                        Point2 {
                            x: src_node.rect.x + src_node.rect.w,
                            y: src_cy,
                        },
                        Point2 { x: 1.0, y: 0.0 },
                    ),
                    (
                        Point2 {
                            x: dst_node.rect.x,
                            y: dst_cy,
                        },
                        Point2 { x: -1.0, y: 0.0 },
                    ),
                )
            }
        }
        LayoutDirection::TopToBottom => {
            if src_cy >= dst_cy - 4.0 {
                // Loop back-edge in TB mode (e.g. decide -> merge): route cleanly along the right side.
                (
                    (
                        Point2 {
                            x: src_node.rect.x + src_node.rect.w,
                            y: src_cy,
                        },
                        Point2 { x: 1.0, y: 0.0 },
                    ),
                    (
                        Point2 {
                            x: dst_node.rect.x + dst_node.rect.w,
                            y: dst_cy,
                        },
                        Point2 { x: 1.0, y: 0.0 },
                    ),
                )
            } else {
                (
                    (
                        Point2 {
                            x: src_cx,
                            y: src_node.rect.y + src_node.rect.h,
                        },
                        Point2 { x: 0.0, y: 1.0 },
                    ),
                    (
                        Point2 {
                            x: dst_cx,
                            y: dst_node.rect.y,
                        },
                        Point2 { x: 0.0, y: -1.0 },
                    ),
                )
            }
        }
    };

    (
        custom_src.unwrap_or(default_src),
        custom_dst.unwrap_or(default_dst),
    )
}

fn segment_intersects_rect(a: Point2, b: Point2, rect: Rect2, pad: f32) -> bool {
    let seg_min_x = a.x.min(b.x);
    let seg_max_x = a.x.max(b.x);
    let seg_min_y = a.y.min(b.y);
    let seg_max_y = a.y.max(b.y);
    let rx0 = rect.x - pad;
    let ry0 = rect.y - pad;
    let rx1 = rect.x + rect.w + pad;
    let ry1 = rect.y + rect.h + pad;
    seg_max_x >= rx0 && seg_min_x <= rx1 && seg_max_y >= ry0 && seg_min_y <= ry1
}

/// Orthogonal A* over visibility-grid channels built from obstacle margins + port coordinates.
#[allow(clippy::too_many_arguments)]
fn route_orthogonal_astar(
    start: Point2,
    start_dir: Point2,
    end: Point2,
    end_dir: Point2,
    obstacles: &[(String, Rect2)],
    excluded_keys: &BTreeSet<String>,
    global_bounds: Rect2,
    lane_offset: f32,
) -> Vec<Point2> {
    let pick_stub = |anchor: Point2, dir: Point2| -> Point2 {
        for stub in [18.0, 12.0, 6.0] {
            let cand = Point2 {
                x: anchor.x + dir.x * stub,
                y: anchor.y + dir.y * stub,
            };
            let inside = obstacles
                .iter()
                .filter(|(k, _)| !excluded_keys.contains(k))
                .any(|(_, r)| r.contains_padded(cand, 2.0));
            if !inside {
                return cand;
            }
        }
        Point2 {
            x: anchor.x + dir.x * 16.0,
            y: anchor.y + dir.y * 16.0,
        }
    };

    let p_start = pick_stub(start, start_dir);
    let p_end = pick_stub(end, end_dir);

    let mut xs = vec![
        start.x,
        p_start.x,
        p_end.x,
        end.x,
        (p_start.x + p_end.x) * 0.5 + lane_offset,
    ];
    let mut ys = vec![
        start.y,
        p_start.y,
        p_end.y,
        end.y,
        (p_start.y + p_end.y) * 0.5 + lane_offset,
    ];

    if global_bounds.w > 0.0 && global_bounds.h > 0.0 {
        xs.push(global_bounds.x - 36.0);
        xs.push(global_bounds.x + global_bounds.w + 36.0);
        ys.push(global_bounds.y - 36.0);
        ys.push(global_bounds.y + global_bounds.h + 36.0);
    }

    let margin = 16.0;
    for (key, rect) in obstacles {
        if excluded_keys.contains(key) {
            continue;
        }
        xs.push(rect.x - margin);
        xs.push(rect.x + rect.w + margin);
        ys.push(rect.y - margin);
        ys.push(rect.y + rect.h + margin);
    }

    xs.sort_by(|a, b| a.total_cmp(b));
    xs.dedup_by(|a, b| (*a - *b).abs() < 0.5);
    ys.sort_by(|a, b| a.total_cmp(b));
    ys.dedup_by(|a, b| (*a - *b).abs() < 0.5);

    let start_idx = nearest_grid_idx(&xs, &ys, p_start);
    let end_idx = nearest_grid_idx(&xs, &ys, p_end);

    for pad in [5.0, 1.5, 0.0] {
        if let Some(grid_path) =
            astar_grid(&xs, &ys, start_idx, end_idx, obstacles, excluded_keys, pad)
        {
            let mut pts = Vec::with_capacity(grid_path.len() + 2);
            pts.push(start);
            for (ix, iy) in grid_path {
                pts.push(Point2 {
                    x: xs[ix],
                    y: ys[iy],
                });
            }
            pts.push(end);
            return simplify_orthogonal(pts);
        }
    }

    // Fallback clean 4-point Manhattan dogleg if obstacles overlap ports tightly.
    let mid_x = (p_start.x + p_end.x) * 0.5;
    simplify_orthogonal(vec![
        start,
        p_start,
        Point2 {
            x: mid_x,
            y: p_start.y,
        },
        Point2 {
            x: mid_x,
            y: p_end.y,
        },
        p_end,
        end,
    ])
}

fn nearest_grid_idx(xs: &[f32], ys: &[f32], target: Point2) -> (usize, usize) {
    let ix = xs
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| (**a - target.x).abs().total_cmp(&(**b - target.x).abs()))
        .map(|(i, _)| i)
        .unwrap_or(0);
    let iy = ys
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| (**a - target.y).abs().total_cmp(&(**b - target.y).abs()))
        .map(|(i, _)| i)
        .unwrap_or(0);
    (ix, iy)
}

#[derive(Copy, Clone, PartialEq)]
struct GridState {
    cost: f32,
    pos: (usize, usize),
}

impl Eq for GridState {}

impl Ord for GridState {
    fn cmp(&self, other: &Self) -> Ordering {
        other.cost.total_cmp(&self.cost).then_with(|| self.pos.cmp(&other.pos))
    }
}

impl PartialOrd for GridState {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn astar_grid(
    xs: &[f32],
    ys: &[f32],
    start: (usize, usize),
    goal: (usize, usize),
    obstacles: &[(String, Rect2)],
    excluded_keys: &BTreeSet<String>,
    pad: f32,
) -> Option<Vec<(usize, usize)>> {
    let mut dist: BTreeMap<(usize, usize), f32> = BTreeMap::new();
    let mut came_from: BTreeMap<(usize, usize), (usize, usize)> = BTreeMap::new();
    let mut heap = BinaryHeap::new();

    dist.insert(start, 0.0);
    heap.push(GridState {
        cost: 0.0,
        pos: start,
    });

    while let Some(GridState { pos, .. }) = heap.pop() {
        if pos == goal {
            let mut path = vec![goal];
            let mut cur = goal;
            while let Some(&prev) = came_from.get(&cur) {
                path.push(prev);
                cur = prev;
            }
            path.reverse();
            return Some(path);
        }

        let cur_g = *dist.get(&pos).unwrap_or(&f32::MAX);
        let (ix, iy) = pos;
        let mut neighbors = Vec::with_capacity(4);
        if ix > 0 {
            neighbors.push((ix - 1, iy));
        }
        if ix + 1 < xs.len() {
            neighbors.push((ix + 1, iy));
        }
        if iy > 0 {
            neighbors.push((ix, iy - 1));
        }
        if iy + 1 < ys.len() {
            neighbors.push((ix, iy + 1));
        }

        for next in neighbors {
            let a = Point2 { x: xs[ix], y: ys[iy] };
            let b = Point2 {
                x: xs[next.0],
                y: ys[next.1],
            };
            let blocked = obstacles
                .iter()
                .filter(|(k, _)| !excluded_keys.contains(k))
                .any(|(_, r)| segment_intersects_rect(a, b, *r, pad));
            if blocked {
                continue;
            }

            let step = (a.x - b.x).abs() + (a.y - b.y).abs();
            let turn_penalty = if let Some(&prev) = came_from.get(&pos) {
                let same_axis = (prev.0 == pos.0 && pos.0 == next.0)
                    || (prev.1 == pos.1 && pos.1 == next.1);
                if same_axis { 0.0 } else { 12.0 }
            } else {
                0.0
            };
            let next_g = cur_g + step + turn_penalty;
            if next_g < *dist.get(&next).unwrap_or(&f32::MAX) {
                dist.insert(next, next_g);
                came_from.insert(next, pos);
                let h = (xs[next.0] - xs[goal.0]).abs() + (ys[next.1] - ys[goal.1]).abs();
                heap.push(GridState {
                    cost: next_g + h,
                    pos: next,
                });
            }
        }
    }
    None
}

fn simplify_orthogonal(points: Vec<Point2>) -> Vec<Point2> {
    if points.len() <= 2 {
        return points;
    }
    let mut out: Vec<Point2> = Vec::with_capacity(points.len());
    for p in points {
        if let Some(last) = out.last() {
            if (last.x - p.x).abs() < 0.01 && (last.y - p.y).abs() < 0.01 {
                continue;
            }
        }
        out.push(p);
        while out.len() >= 3 {
            let n = out.len();
            let a = out[n - 3];
            let b = out[n - 2];
            let c = out[n - 1];
            let collinear_x = (a.x - b.x).abs() < 0.01 && (b.x - c.x).abs() < 0.01;
            let collinear_y = (a.y - b.y).abs() < 0.01 && (b.y - c.y).abs() < 0.01;
            if collinear_x || collinear_y {
                out.remove(n - 2);
            } else {
                break;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use syssur_model::ElementId;

    fn sample_input() -> LayoutInput {
        let p1 = InstancePath::root(ElementId::new("Power::battery"));
        let p2 = InstancePath::root(ElementId::new("Power::motor"));
        let p3 = InstancePath::root(ElementId::new("Power::controller"));
        LayoutInput {
            direction: LayoutDirection::LeftToRight,
            target_aspect_ratio: 0.0,
            nodes: vec![
                LayoutNodeSpec {
                    path: p1.clone(),
                    parent: None,
                    label: "battery".into(),
                    shape: NodeShape::PartBlock,
                    width: 140.0,
                    height: 80.0,
                    header_height: 0.0,
                    ports: vec![LayoutPortSpec {
                        name: "powerOut".into(),
                        direction: PortDirection::Out,
                        is_conjugated: false,
                        type_label: Some("PowerPort".into()),
                        span: Span::new("power.sysml", 10, 20),
                    }],
                    span: Span::new("power.sysml", 5, 30),
                },
                LayoutNodeSpec {
                    path: p2.clone(),
                    parent: None,
                    label: "motor".into(),
                    shape: NodeShape::PartBlock,
                    width: 140.0,
                    height: 80.0,
                    header_height: 0.0,
                    ports: vec![LayoutPortSpec {
                        name: "powerIn".into(),
                        direction: PortDirection::Out,
                        is_conjugated: true,
                        type_label: Some("~PowerPort".into()),
                        span: Span::new("power.sysml", 45, 55),
                    }],
                    span: Span::new("power.sysml", 40, 60),
                },
                LayoutNodeSpec {
                    path: p3.clone(),
                    parent: None,
                    label: "controller".into(),
                    shape: NodeShape::PartBlock,
                    width: 140.0,
                    height: 80.0,
                    header_height: 0.0,
                    ports: vec![],
                    span: Span::new("power.sysml", 70, 90),
                },
            ],
            edges: vec![LayoutEdgeSpec {
                id: "powerBus".into(),
                source_node: p1,
                source_port: Some("powerOut".into()),
                target_node: p2,
                target_port: Some("powerIn".into()),
                kind: RelationshipKind::Interface,
                label: Some("PowerInterface".into()),
                guard: None,
                span: Span::new("power.sysml", 100, 120),
            }],
        }
    }

    #[test]
    fn layout_is_bit_for_bit_identical_regardless_of_input_order() {
        let forward = sample_input();
        let mut reversed = forward.clone();
        reversed.nodes.reverse();
        reversed.edges.reverse();

        let out_a = compute_deterministic_layout(&forward);
        let out_b = compute_deterministic_layout(&reversed);
        assert_eq!(out_a, out_b);

        for edge in &out_a.edges {
            assert!(edge.waypoints.len() >= 2);
            for w in edge.waypoints.windows(2) {
                let dx = (w[0].x - w[1].x).abs();
                let dy = (w[0].y - w[1].y).abs();
                assert!(
                    dx < 0.1 || dy < 0.1,
                    "non-orthogonal segment: {:?} -> {:?}",
                    w[0],
                    w[1]
                );
            }
        }
    }

    #[test]
    fn top_to_bottom_action_flow_with_loop_back_edge_is_orthogonal() {
        let root = InstancePath::root(ElementId::new("Behavior::Story"));
        let start = root.push(ElementId::new("start"));
        let merge = root.push(ElementId::new("mergeChime"));
        let act = root.push(ElementId::new("BeginChime"));
        let decide = root.push(ElementId::new("decideChime"));
        let input = LayoutInput {
            direction: LayoutDirection::TopToBottom,
            target_aspect_ratio: 0.0,
            nodes: vec![
                LayoutNodeSpec {
                    path: root.clone(),
                    parent: None,
                    label: "Story".into(),
                    shape: NodeShape::ActionBox,
                    width: 240.0,
                    height: 180.0,
                    header_height: 0.0,
                    ports: vec![],
                    span: Span::new("b.sysml", 1, 10),
                },
                LayoutNodeSpec {
                    path: start.clone(),
                    parent: Some(root.clone()),
                    label: "start".into(),
                    shape: NodeShape::StartCircle,
                    width: 28.0,
                    height: 28.0,
                    header_height: 0.0,
                    ports: vec![],
                    span: Span::new("b.sysml", 12, 20),
                },
                LayoutNodeSpec {
                    path: merge.clone(),
                    parent: Some(root.clone()),
                    label: "mergeChime".into(),
                    shape: NodeShape::MergeDiamond,
                    width: 36.0,
                    height: 36.0,
                    header_height: 0.0,
                    ports: vec![],
                    span: Span::new("b.sysml", 22, 30),
                },
                LayoutNodeSpec {
                    path: act.clone(),
                    parent: Some(root.clone()),
                    label: "BeginChime".into(),
                    shape: NodeShape::ActionBox,
                    width: 160.0,
                    height: 48.0,
                    header_height: 0.0,
                    ports: vec![],
                    span: Span::new("b.sysml", 32, 40),
                },
                LayoutNodeSpec {
                    path: decide.clone(),
                    parent: Some(root),
                    label: "decideChime".into(),
                    shape: NodeShape::DecideDiamond,
                    width: 36.0,
                    height: 36.0,
                    header_height: 0.0,
                    ports: vec![],
                    span: Span::new("b.sysml", 42, 50),
                },
            ],
            edges: vec![
                LayoutEdgeSpec {
                    id: "e1".into(),
                    source_node: start,
                    source_port: None,
                    target_node: merge.clone(),
                    target_port: None,
                    kind: RelationshipKind::Succession,
                    label: None,
                    guard: None,
                    span: Span::new("b.sysml", 60, 70),
                },
                LayoutEdgeSpec {
                    id: "e2".into(),
                    source_node: merge.clone(),
                    source_port: None,
                    target_node: act.clone(),
                    target_port: None,
                    kind: RelationshipKind::Succession,
                    label: None,
                    guard: None,
                    span: Span::new("b.sysml", 72, 80),
                },
                LayoutEdgeSpec {
                    id: "e3".into(),
                    source_node: act,
                    source_port: None,
                    target_node: decide.clone(),
                    target_port: None,
                    kind: RelationshipKind::Succession,
                    label: None,
                    guard: None,
                    span: Span::new("b.sysml", 82, 90),
                },
                LayoutEdgeSpec {
                    id: "e4_loop".into(),
                    source_node: decide,
                    source_port: None,
                    target_node: merge,
                    target_port: None,
                    kind: RelationshipKind::Succession,
                    label: None,
                    guard: Some("timeElapsed == false".into()),
                    span: Span::new("b.sysml", 92, 110),
                },
            ],
        };

        let out = compute_deterministic_layout(&input);
        assert_eq!(out.edges.len(), 4);
        assert_eq!(out.edges[3].guard.as_deref(), Some("timeElapsed == false"));
        for edge in &out.edges {
            for w in edge.waypoints.windows(2) {
                let dx = (w[0].x - w[1].x).abs();
                let dy = (w[0].y - w[1].y).abs();
                assert!(dx < 0.1 || dy < 0.1);
            }
        }
    }

    #[test]
    fn node_offsets_move_node_and_reroute_orthogonally_then_reset() {
        let input = sample_input();
        let baseline = compute_deterministic_layout(&input);
        let key = "Power::battery".to_string();
        let base_rect = baseline.nodes.get(&key).unwrap().rect;

        let mut offsets = BTreeMap::new();
        offsets.insert(key.clone(), Point2 { x: 80.0, y: 40.0 });
        let moved = compute_layout_with_overrides(&input, &offsets);
        let moved_rect = moved.nodes.get(&key).unwrap().rect;

        assert!((moved_rect.x - (base_rect.x + 80.0)).abs() < 0.01);
        assert!((moved_rect.y - (base_rect.y + 40.0)).abs() < 0.01);
        for edge in &moved.edges {
            assert!(edge.waypoints.len() >= 2);
            for w in edge.waypoints.windows(2) {
                let dx = (w[0].x - w[1].x).abs();
                let dy = (w[0].y - w[1].y).abs();
                assert!(dx < 0.1 || dy < 0.1);
            }
        }

        let reset = compute_layout_with_overrides(&input, &BTreeMap::new());
        assert_eq!(baseline, reset);
    }

    #[test]
    fn routed_edge_never_crosses_source_target_or_intermediate_blocks() {
        let p_src = InstancePath::root(ElementId::new("Pkg::src"));
        let p_mid = InstancePath::root(ElementId::new("Pkg::blocker"));
        let p_dst = InstancePath::root(ElementId::new("Pkg::dst"));
        let input = LayoutInput {
            direction: LayoutDirection::LeftToRight,
            target_aspect_ratio: 0.0,
            nodes: vec![
                LayoutNodeSpec {
                    path: p_src.clone(),
                    parent: None,
                    label: "src".into(),
                    shape: NodeShape::PartBlock,
                    width: 150.0,
                    height: 80.0,
                    header_height: 0.0,
                    ports: vec![LayoutPortSpec {
                        name: "pOut".into(),
                        direction: PortDirection::Out,
                        is_conjugated: false,
                        type_label: None,
                        span: Span::new("m.sysml", 1, 5),
                    }],
                    span: Span::new("m.sysml", 0, 10),
                },
                LayoutNodeSpec {
                    path: p_mid.clone(),
                    parent: None,
                    label: "blocker".into(),
                    shape: NodeShape::PartBlock,
                    width: 150.0,
                    height: 80.0,
                    header_height: 0.0,
                    ports: vec![],
                    span: Span::new("m.sysml", 12, 20),
                },
                LayoutNodeSpec {
                    path: p_dst.clone(),
                    parent: None,
                    label: "dst".into(),
                    shape: NodeShape::PartBlock,
                    width: 150.0,
                    height: 80.0,
                    header_height: 0.0,
                    ports: vec![LayoutPortSpec {
                        name: "pIn".into(),
                        direction: PortDirection::In,
                        is_conjugated: false,
                        type_label: None,
                        span: Span::new("m.sysml", 22, 28),
                    }],
                    span: Span::new("m.sysml", 21, 30),
                },
            ],
            edges: vec![LayoutEdgeSpec {
                id: "link".into(),
                source_node: p_src.clone(),
                source_port: Some("pOut".into()),
                target_node: p_dst.clone(),
                target_port: Some("pIn".into()),
                kind: RelationshipKind::Connection,
                label: None,
                guard: None,
                span: Span::new("m.sysml", 40, 50),
            }],
        };

        let mut base = compute_deterministic_layout(&input);
        let src_r = base.nodes[&p_src.canonical_key()].rect;
        let dst_r = base.nodes[&p_dst.canonical_key()].rect;
        let mid_r = base.nodes[&p_mid.canonical_key()].rect;
        let mut node_offsets = BTreeMap::new();
        node_offsets.insert(
            p_mid.canonical_key(),
            Point2 {
                x: (src_r.x + dst_r.x) * 0.5 - mid_r.x,
                y: (src_r.y + dst_r.y) * 0.5 - mid_r.y,
            },
        );
        let mut port_overrides = BTreeMap::new();
        port_overrides.insert(
            (p_src.canonical_key(), "pOut".into()),
            PortPlacement {
                side: PortSide::Left,
                offset: 0.5,
            },
        );
        port_overrides.insert(
            (p_dst.canonical_key(), "pIn".into()),
            PortPlacement {
                side: PortSide::Right,
                offset: 0.5,
            },
        );

        base = compute_layout_with_port_overrides(&input, &node_offsets, &port_overrides);
        let wps = &base.edges[0].waypoints;
        assert!(wps.len() >= 4);
        for seg in wps[1..wps.len() - 1].windows(2) {
            for node in base.nodes.values() {
                assert!(
                    !segment_intersects_rect(seg[0], seg[1], node.rect, -0.5),
                    "edge segment {:?} -> {:?} crossed block '{}' {:?}",
                    seg[0],
                    seg[1],
                    node.label,
                    node.rect
                );
            }
        }
    }

    #[test]
    fn port_placement_faces_connected_neighbor_and_honors_user_override() {
        let p_a = InstancePath::root(ElementId::new("Pkg::a"));
        let p_b = InstancePath::root(ElementId::new("Pkg::b"));
        let input = LayoutInput {
            direction: LayoutDirection::LeftToRight,
            target_aspect_ratio: 0.0,
            nodes: vec![
                LayoutNodeSpec {
                    path: p_a.clone(),
                    parent: None,
                    label: "a".into(),
                    shape: NodeShape::PartBlock,
                    width: 140.0,
                    height: 80.0,
                    header_height: 0.0,
                    ports: vec![LayoutPortSpec {
                        name: "ioPort".into(),
                        direction: PortDirection::InOut,
                        is_conjugated: false,
                        type_label: None,
                        span: Span::new("m.sysml", 5, 10),
                    }],
                    span: Span::new("m.sysml", 1, 12),
                },
                LayoutNodeSpec {
                    path: p_b.clone(),
                    parent: None,
                    label: "b".into(),
                    shape: NodeShape::PartBlock,
                    width: 140.0,
                    height: 80.0,
                    header_height: 0.0,
                    ports: vec![LayoutPortSpec {
                        name: "ioIn".into(),
                        direction: PortDirection::InOut,
                        is_conjugated: false,
                        type_label: None,
                        span: Span::new("m.sysml", 20, 25),
                    }],
                    span: Span::new("m.sysml", 15, 28),
                },
            ],
            edges: vec![LayoutEdgeSpec {
                id: "ab".into(),
                source_node: p_a.clone(),
                source_port: Some("ioPort".into()),
                target_node: p_b.clone(),
                target_port: Some("ioIn".into()),
                kind: RelationshipKind::Connection,
                label: None,
                guard: None,
                span: Span::new("m.sysml", 30, 40),
            }],
        };

        let out = compute_deterministic_layout(&input);
        let port_a = &out.nodes[&p_a.canonical_key()].ports[0];
        let port_b = &out.nodes[&p_b.canonical_key()].ports[0];
        assert_eq!(port_a.side, PortSide::Right);
        assert_eq!(port_b.side, PortSide::Left);

        let mut ovr = BTreeMap::new();
        ovr.insert(
            (p_a.canonical_key(), "ioPort".into()),
            PortPlacement {
                side: PortSide::Top,
                offset: 0.3,
            },
        );
        let out_ovr = compute_layout_with_port_overrides(&input, &BTreeMap::new(), &ovr);
        let port_a_ovr = &out_ovr.nodes[&p_a.canonical_key()].ports[0];
        assert_eq!(port_a_ovr.side, PortSide::Top);
        assert!((port_a_ovr.offset - 0.3).abs() < 0.01);
        let node_a_rect = out_ovr.nodes[&p_a.canonical_key()].rect;
        assert!((port_a_ovr.anchor.x - (node_a_rect.x + node_a_rect.w * 0.3)).abs() < 0.5);
        assert!((port_a_ovr.anchor.y - node_a_rect.y).abs() < 0.5);
    }

    #[test]
    fn three_level_compound_containers_enclose_descendants_bottom_up() {
        let root = InstancePath::root(ElementId::new("RoverSystem::InspectionRover"));
        let sub = root.push(ElementId::new("RoverSystem::InspectionRover::energy"));
        let leaf_a = sub.push(ElementId::new("RoverSystem::InspectionRover::energy::battery"));
        let leaf_b = sub.push(ElementId::new("RoverSystem::InspectionRover::energy::distribution"));

        let input = LayoutInput {
            direction: LayoutDirection::LeftToRight,
            target_aspect_ratio: 0.0,
            nodes: vec![
                LayoutNodeSpec {
                    path: root.clone(),
                    parent: None,
                    label: "InspectionRover".into(),
                    shape: NodeShape::PartBlock,
                    width: 160.0,
                    height: 80.0,
                    header_height: 0.0,
                    ports: vec![],
                    span: Span::new("s.sysml", 1, 20),
                },
                LayoutNodeSpec {
                    path: sub.clone(),
                    parent: Some(root.clone()),
                    label: "energy".into(),
                    shape: NodeShape::PartBlock,
                    width: 140.0,
                    height: 60.0,
                    header_height: 0.0,
                    ports: vec![],
                    span: Span::new("s.sysml", 25, 40),
                },
                LayoutNodeSpec {
                    path: leaf_a.clone(),
                    parent: Some(sub.clone()),
                    label: "battery".into(),
                    shape: NodeShape::PartBlock,
                    width: 160.0,
                    height: 90.0,
                    header_height: 0.0,
                    ports: vec![LayoutPortSpec {
                        name: "supply".into(),
                        direction: PortDirection::Out,
                        is_conjugated: false,
                        type_label: Some("PowerPort".into()),
                        span: Span::new("s.sysml", 45, 50),
                    }],
                    span: Span::new("s.sysml", 42, 60),
                },
                LayoutNodeSpec {
                    path: leaf_b.clone(),
                    parent: Some(sub.clone()),
                    label: "distribution".into(),
                    shape: NodeShape::PartBlock,
                    width: 160.0,
                    height: 90.0,
                    header_height: 0.0,
                    ports: vec![LayoutPortSpec {
                        name: "input".into(),
                        direction: PortDirection::In,
                        is_conjugated: false,
                        type_label: Some("PowerPort".into()),
                        span: Span::new("s.sysml", 65, 70),
                    }],
                    span: Span::new("s.sysml", 62, 80),
                },
            ],
            edges: vec![LayoutEdgeSpec {
                id: "batterySupply#0".into(),
                source_node: leaf_a.clone(),
                source_port: Some("supply".into()),
                target_node: leaf_b.clone(),
                target_port: Some("input".into()),
                kind: RelationshipKind::Connection,
                label: Some("batterySupply".into()),
                guard: None,
                span: Span::new("s.sysml", 82, 95),
            }],
        };

        let out = compute_deterministic_layout(&input);
        let r_root = out.nodes[&root.canonical_key()].rect;
        let r_sub = out.nodes[&sub.canonical_key()].rect;
        let r_a = out.nodes[&leaf_a.canonical_key()].rect;
        let r_b = out.nodes[&leaf_b.canonical_key()].rect;

        assert!(
            r_sub.x <= r_a.x - 20.0 && r_sub.y <= r_a.y - 40.0,
            "sub container must enclose leaf_a with header clearance: sub={r_sub:?}, a={r_a:?}"
        );
        assert!(
            r_sub.x + r_sub.w >= r_b.x + r_b.w + 20.0
                && r_sub.y + r_sub.h >= r_b.y + r_b.h + 18.0,
            "sub container must enclose leaf_b: sub={r_sub:?}, b={r_b:?}"
        );
        assert!(
            r_root.x <= r_sub.x - 20.0
                && r_root.y <= r_sub.y - 40.0
                && r_root.x + r_root.w >= r_sub.x + r_sub.w + 20.0
                && r_root.y + r_root.h >= r_sub.y + r_sub.h + 18.0,
            "root container must enclose sub container: root={r_root:?}, sub={r_sub:?}"
        );
        assert_eq!(out.edges.len(), 1);
        assert!(out.edges[0].waypoints.len() >= 2);
    }

    #[test]
    fn compound_plus_disconnected_components_never_overlap() {
        let comp = InstancePath::root(ElementId::new("Pkg::CoolingAssembly"));
        let child_a = comp.push(ElementId::new("Pkg::CoolingAssembly::fan"));
        let child_b = comp.push(ElementId::new("Pkg::CoolingAssembly::temp"));
        let sensor = InstancePath::root(ElementId::new("Pkg::Sensor"));
        let p_sensor = InstancePath::root(ElementId::new("Pkg::PressureSensor"));
        let t_sensor = InstancePath::root(ElementId::new("Pkg::TemperatureSensor"));

        let mut nodes = vec![
            LayoutNodeSpec {
                path: comp.clone(),
                parent: None,
                label: "CoolingAssembly".into(),
                shape: NodeShape::PartBlock,
                width: 180.0,
                height: 86.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("c.sysml", 10, 20),
            },
            LayoutNodeSpec {
                path: child_a,
                parent: Some(comp.clone()),
                label: "fan".into(),
                shape: NodeShape::PartBlock,
                width: 150.0,
                height: 60.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("c.sysml", 21, 30),
            },
            LayoutNodeSpec {
                path: child_b,
                parent: Some(comp.clone()),
                label: "temp".into(),
                shape: NodeShape::PartBlock,
                width: 150.0,
                height: 60.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("c.sysml", 31, 40),
            },
            LayoutNodeSpec {
                path: sensor.clone(),
                parent: None,
                label: "Sensor".into(),
                shape: NodeShape::PartBlock,
                width: 160.0,
                height: 70.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("c.sysml", 41, 50),
            },
            LayoutNodeSpec {
                path: p_sensor.clone(),
                parent: None,
                label: "PressureSensor".into(),
                shape: NodeShape::PartBlock,
                width: 190.0,
                height: 70.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("c.sysml", 51, 60),
            },
            LayoutNodeSpec {
                path: t_sensor.clone(),
                parent: None,
                label: "TemperatureSensor".into(),
                shape: NodeShape::PartBlock,
                width: 210.0,
                height: 70.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("c.sysml", 61, 70),
            },
        ];
        for i in 0..8 {
            nodes.push(LayoutNodeSpec {
                path: InstancePath::root(ElementId::new(format!("Pkg::Standalone{i}"))),
                parent: None,
                label: format!("Standalone{i}"),
                shape: NodeShape::PartBlock,
                width: 170.0,
                height: 75.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("c.sysml", 100 + i * 10, 108 + i * 10),
            });
        }

        let edges = vec![
            LayoutEdgeSpec {
                id: "s1".into(),
                source_node: p_sensor,
                source_port: None,
                target_node: sensor.clone(),
                target_port: None,
                kind: RelationshipKind::Specialization,
                label: Some(":>".into()),
                guard: None,
                span: Span::new("c.sysml", 51, 60),
            },
            LayoutEdgeSpec {
                id: "s2".into(),
                source_node: t_sensor,
                source_port: None,
                target_node: sensor,
                target_port: None,
                kind: RelationshipKind::Specialization,
                label: Some(":>".into()),
                guard: None,
                span: Span::new("c.sysml", 61, 70),
            },
        ];

        let input = LayoutInput {
            direction: LayoutDirection::TopToBottom,
            target_aspect_ratio: 0.0,
            nodes: nodes.clone(),
            edges: edges.clone(),
        };
        let out = compute_deterministic_layout(&input);

        let top_keys: Vec<_> = nodes
            .iter()
            .filter(|n| n.parent.is_none())
            .map(|n| n.path.canonical_key())
            .collect();
        for i in 0..top_keys.len() {
            for j in (i + 1)..top_keys.len() {
                let a = out.nodes[&top_keys[i]].rect;
                let b = out.nodes[&top_keys[j]].rect;
                assert!(
                    a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y,
                    "nodes {} ({a:?}) and {} ({b:?}) must not overlap",
                    top_keys[i],
                    top_keys[j]
                );
            }
        }

        let mut edges = edges;
        nodes.reverse();
        edges.reverse();
        let rev_out = compute_deterministic_layout(&LayoutInput {
            direction: LayoutDirection::TopToBottom,
            target_aspect_ratio: 0.0,
            nodes,
            edges,
        });
        assert_eq!(out, rev_out);
    }

    #[test]
    fn compound_container_header_height_keeps_children_below_attributes_and_separates_siblings() {
        let root = InstancePath::root(ElementId::new("Pkg::vehicle_a"));
        let mid = root.push(ElementId::new("Pkg::vehicle_a::axleAssembly"));
        let leaf = mid.push(ElementId::new("Pkg::vehicle_a::axleAssembly::wheel"));
        let sib = root.push(ElementId::new("Pkg::vehicle_a::fuelTank"));

        let input = LayoutInput {
            direction: LayoutDirection::LeftToRight,
            target_aspect_ratio: 0.0,
            nodes: vec![
                LayoutNodeSpec {
                    path: root.clone(),
                    parent: None,
                    label: "vehicle_a".into(),
                    shape: NodeShape::PartBlock,
                    width: 240.0,
                    height: 200.0,
                    header_height: 210.0,
                    ports: vec![],
                    span: Span::new("v.sysml", 1, 10),
                },
                LayoutNodeSpec {
                    path: mid.clone(),
                    parent: Some(root.clone()),
                    label: "axleAssembly".into(),
                    shape: NodeShape::PartBlock,
                    width: 180.0,
                    height: 110.0,
                    header_height: 110.0,
                    ports: vec![],
                    span: Span::new("v.sysml", 12, 20),
                },
                LayoutNodeSpec {
                    path: leaf.clone(),
                    parent: Some(mid.clone()),
                    label: "wheel".into(),
                    shape: NodeShape::PartBlock,
                    width: 140.0,
                    height: 70.0,
                    header_height: 0.0,
                    ports: vec![],
                    span: Span::new("v.sysml", 22, 30),
                },
                LayoutNodeSpec {
                    path: sib.clone(),
                    parent: Some(root.clone()),
                    label: "fuelTank".into(),
                    shape: NodeShape::PartBlock,
                    width: 160.0,
                    height: 90.0,
                    header_height: 0.0,
                    ports: vec![],
                    span: Span::new("v.sysml", 32, 40),
                },
            ],
            edges: vec![],
        };

        let out = compute_deterministic_layout(&input);
        let r_root = out.nodes[&root.canonical_key()].rect;
        let r_mid = out.nodes[&mid.canonical_key()].rect;
        let r_leaf = out.nodes[&leaf.canonical_key()].rect;
        let r_sib = out.nodes[&sib.canonical_key()].rect;

        assert!(
            r_mid.y >= r_root.y + 210.0 - 0.5,
            "mid child must sit below root header/attributes: root={r_root:?}, mid={r_mid:?}"
        );
        assert!(
            r_sib.y >= r_root.y + 210.0 - 0.5,
            "sib child must sit below root header/attributes: root={r_root:?}, sib={r_sib:?}"
        );
        assert!(
            r_leaf.y >= r_mid.y + 110.0 - 0.5,
            "leaf must sit below mid header/attributes: mid={r_mid:?}, leaf={r_leaf:?}"
        );
        assert!(
            r_mid.x + r_mid.w <= r_sib.x + 0.5
                || r_sib.x + r_sib.w <= r_mid.x + 0.5
                || r_mid.y + r_mid.h <= r_sib.y + 0.5
                || r_sib.y + r_sib.h <= r_mid.y + 0.5,
            "siblings mid ({r_mid:?}) and sib ({r_sib:?}) must not overlap"
        );

        let mut offsets = BTreeMap::new();
        offsets.insert(mid.canonical_key(), Point2 { x: 0.0, y: -150.0 });
        let moved = compute_layout_with_overrides(&input, &offsets);
        let mr_root = moved.nodes[&root.canonical_key()].rect;
        let mr_mid = moved.nodes[&mid.canonical_key()].rect;
        assert!(
            mr_root.y <= mr_mid.y - 210.0 + 0.5,
            "dragged child must expand parent with header_height clearance: root={mr_root:?}, mid={mr_mid:?}"
        );
    }

    #[test]
    fn sequence_lifelines_and_messages_lay_out_chronologically_and_horizontally() {
        let frame = InstancePath::root(ElementId::new("SequenceExample::Exchange"));
        let client = frame.push(ElementId::new("SequenceExample::Exchange::client"));
        let server = frame.push(ElementId::new("SequenceExample::Exchange::server"));

        let input = LayoutInput {
            direction: LayoutDirection::LeftToRight,
            target_aspect_ratio: 0.0,
            nodes: vec![
                LayoutNodeSpec {
                    path: frame.clone(),
                    parent: None,
                    label: "Exchange".into(),
                    shape: NodeShape::GenericElement,
                    width: 240.0,
                    height: 180.0,
                    header_height: 48.0,
                    ports: vec![],
                    span: Span::new("seq.sysml", 1, 100),
                },
                LayoutNodeSpec {
                    path: client.clone(),
                    parent: Some(frame.clone()),
                    label: "client".into(),
                    shape: NodeShape::Lifeline,
                    width: 130.0,
                    height: 160.0,
                    header_height: 0.0,
                    ports: vec![
                        LayoutPortSpec {
                            name: "sent".into(),
                            direction: PortDirection::InOut,
                            is_conjugated: false,
                            type_label: None,
                            span: Span::new("seq.sysml", 20, 30),
                        },
                        LayoutPortSpec {
                            name: "received".into(),
                            direction: PortDirection::InOut,
                            is_conjugated: false,
                            type_label: None,
                            span: Span::new("seq.sysml", 32, 42),
                        },
                    ],
                    span: Span::new("seq.sysml", 15, 45),
                },
                LayoutNodeSpec {
                    path: server.clone(),
                    parent: Some(frame.clone()),
                    label: "server".into(),
                    shape: NodeShape::Lifeline,
                    width: 130.0,
                    height: 160.0,
                    header_height: 0.0,
                    ports: vec![
                        LayoutPortSpec {
                            name: "received".into(),
                            direction: PortDirection::InOut,
                            is_conjugated: false,
                            type_label: None,
                            span: Span::new("seq.sysml", 52, 62),
                        },
                        LayoutPortSpec {
                            name: "sent".into(),
                            direction: PortDirection::InOut,
                            is_conjugated: false,
                            type_label: None,
                            span: Span::new("seq.sysml", 64, 74),
                        },
                    ],
                    span: Span::new("seq.sysml", 48, 76),
                },
            ],
            edges: vec![
                LayoutEdgeSpec {
                    id: "reply".into(),
                    source_node: server.clone(),
                    source_port: Some("sent".into()),
                    target_node: client.clone(),
                    target_port: Some("received".into()),
                    kind: RelationshipKind::Message,
                    label: Some("reply : Reply".into()),
                    guard: None,
                    span: Span::new("seq.sysml", 85, 92),
                },
                LayoutEdgeSpec {
                    id: "request".into(),
                    source_node: client.clone(),
                    source_port: Some("sent".into()),
                    target_node: server.clone(),
                    target_port: Some("received".into()),
                    kind: RelationshipKind::Message,
                    label: Some("request : Request".into()),
                    guard: None,
                    span: Span::new("seq.sysml", 78, 84),
                },
                LayoutEdgeSpec {
                    id: "ord_0".into(),
                    source_node: server.clone(),
                    source_port: Some("received".into()),
                    target_node: server.clone(),
                    target_port: Some("sent".into()),
                    kind: RelationshipKind::Succession,
                    label: None,
                    guard: None,
                    span: Span::new("seq.sysml", 93, 99),
                },
            ],
        };

        let out = compute_deterministic_layout(&input);
        let r_frame = out.nodes[&frame.canonical_key()].rect;
        let r_client = out.nodes[&client.canonical_key()].rect;
        let r_server = out.nodes[&server.canonical_key()].rect;

        assert!(
            r_client.x + r_client.w < r_server.x,
            "client and server lifelines must be side-by-side: client={r_client:?}, server={r_server:?}"
        );
        assert!(
            r_frame.x <= r_client.x
                && r_frame.y <= r_client.y - 44.0
                && r_frame.x + r_frame.w >= r_server.x + r_server.w
                && r_frame.y + r_frame.h >= r_server.y + r_server.h,
            "interaction frame must enclose lifelines: frame={r_frame:?}"
        );
        assert_eq!(out.edges.len(), 2, "only Message edges should be emitted");
        let e_req = out.edges.iter().find(|e| e.id == "request").unwrap();
        let e_rep = out.edges.iter().find(|e| e.id == "reply").unwrap();
        assert!((e_req.waypoints[0].y - e_req.waypoints[1].y).abs() < 0.1);
        assert!((e_rep.waypoints[0].y - e_rep.waypoints[1].y).abs() < 0.1);
        assert!(
            e_req.waypoints[0].y < e_rep.waypoints[0].y,
            "request must appear above reply chronologically: req={e_req:?}, rep={e_rep:?}"
        );
    }

    #[test]
    fn compound_container_packs_isolated_children_for_screen_aspect_ratio() {
        let root = InstancePath::root(ElementId::new("Pkg::vehicle_a"));
        let mut nodes = vec![LayoutNodeSpec {
            path: root.clone(),
            parent: None,
            label: "vehicle_a".into(),
            shape: NodeShape::PartBlock,
            width: 240.0,
            height: 120.0,
            header_height: 140.0,
            ports: vec![],
            span: Span::new("v.sysml", 1, 10),
        }];
        let mut child_paths = Vec::new();
        for i in 0..4 {
            let p = root.push(ElementId::new(format!("Pkg::vehicle_a::conn{i}")));
            nodes.push(LayoutNodeSpec {
                path: p.clone(),
                parent: Some(root.clone()),
                label: format!("conn{i}"),
                shape: NodeShape::PartBlock,
                width: 140.0,
                height: 60.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("v.sysml", 20 + i * 10, 28 + i * 10),
            });
            child_paths.push(p);
        }
        for i in 0..20 {
            let p = root.push(ElementId::new(format!("Pkg::vehicle_a::iso{i}")));
            nodes.push(LayoutNodeSpec {
                path: p.clone(),
                parent: Some(root.clone()),
                label: format!("iso{i}"),
                shape: NodeShape::PartBlock,
                width: 150.0,
                height: 60.0,
                header_height: 0.0,
                ports: vec![],
                span: Span::new("v.sysml", 100 + i * 10, 108 + i * 10),
            });
            child_paths.push(p);
        }
        let edges: Vec<LayoutEdgeSpec> = (0..3)
            .map(|i| LayoutEdgeSpec {
                id: format!("e{i}"),
                source_node: child_paths[i].clone(),
                source_port: None,
                target_node: child_paths[i + 1].clone(),
                target_port: None,
                kind: RelationshipKind::Connection,
                label: None,
                guard: None,
                span: Span::new("v.sysml", 500 + i * 10, 505 + i * 10),
            })
            .collect();

        let wide_input = LayoutInput {
            direction: LayoutDirection::LeftToRight,
            target_aspect_ratio: 16.0 / 9.0,
            nodes: nodes.clone(),
            edges: edges.clone(),
        };
        let wide_out = compute_deterministic_layout(&wide_input);
        let wide_root = wide_out.nodes[&root.canonical_key()].rect;
        let wide_ar = wide_root.w / wide_root.h;
        assert!(
            wide_ar <= 3.0,
            "widescreen packed compound container should stay compact, got w={} h={} (AR={wide_ar})",
            wide_root.w,
            wide_root.h
        );

        for i in 0..child_paths.len() {
            for j in (i + 1)..child_paths.len() {
                let a = wide_out.nodes[&child_paths[i].canonical_key()].rect;
                let b = wide_out.nodes[&child_paths[j].canonical_key()].rect;
                assert!(
                    a.x + a.w <= b.x + 0.5
                        || b.x + b.w <= a.x + 0.5
                        || a.y + a.h <= b.y + 0.5
                        || b.y + b.h <= a.y + 0.5,
                    "children {i} ({a:?}) and {j} ({b:?}) must not overlap"
                );
            }
        }

        let portrait_out = compute_deterministic_layout(&LayoutInput {
            direction: LayoutDirection::LeftToRight,
            target_aspect_ratio: 0.8,
            nodes: nodes.clone(),
            edges: edges.clone(),
        });
        let port_root = portrait_out.nodes[&root.canonical_key()].rect;
        let port_ar = port_root.w / port_root.h;
        assert!(
            port_ar < wide_ar,
            "portrait target_aspect_ratio (0.8 -> AR={port_ar}) must pack narrower/taller than widescreen (AR={wide_ar})"
        );

        let mut rev_nodes = nodes;
        let mut rev_edges = edges;
        rev_nodes.reverse();
        rev_edges.reverse();
        let rev_out = compute_deterministic_layout(&LayoutInput {
            direction: LayoutDirection::LeftToRight,
            target_aspect_ratio: 16.0 / 9.0,
            nodes: rev_nodes,
            edges: rev_edges,
        });
        assert_eq!(wide_out, rev_out);
    }
}
