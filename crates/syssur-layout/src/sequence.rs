use crate::types::{
    LayoutEdgeSpec, LayoutNodeSpec, LayoutOutput, NodeShape, Point2, PortSide, PositionedNode,
    PositionedPort, Rect2, RoutedEdge,
};
use std::collections::{BTreeMap, BTreeSet};
use syssur_model::RelationshipKind;

pub(crate) fn layout_sequence_diagram(
    nodes: &[LayoutNodeSpec],
    edges: &[LayoutEdgeSpec],
    canonical_edge_keys: &[String],
    node_positions: &BTreeMap<String, Point2>,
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
        let mut valid_endpoint_keys = lifeline_keys.clone();
        if frame_spec.is_some() {
            valid_endpoint_keys.insert(root_key.clone());
        }

        let msg_edges: Vec<&LayoutEdgeSpec> = edges
            .iter()
            .filter(|e| {
                e.kind == RelationshipKind::Message
                    && valid_endpoint_keys.contains(&e.source_node.canonical_key())
                    && valid_endpoint_keys.contains(&e.target_node.canonical_key())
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
        for (i, seen) in visited.iter().enumerate().take(msg_edges.len()) {
            if !seen {
                msg_order.push(i);
            }
        }

        let mut row_of_event: BTreeMap<(String, String), usize> = BTreeMap::new();
        let mut row_of_gate: BTreeMap<String, (usize, bool)> = BTreeMap::new();
        for (row, &msg_idx) in msg_order.iter().enumerate() {
            let e = msg_edges[msg_idx];
            if let Some(ref sp) = e.source_port {
                row_of_event
                    .entry((e.source_node.canonical_key(), sp.clone()))
                    .or_insert(row);
                if e.source_node.canonical_key() == root_key {
                    row_of_gate.entry(sp.clone()).or_insert((row, true));
                }
            }
            if let Some(ref tp) = e.target_port {
                row_of_event
                    .entry((e.target_node.canonical_key(), tp.clone()))
                    .or_insert(row);
                if e.target_node.canonical_key() == root_key {
                    row_of_gate.entry(tp.clone()).or_insert((row, false));
                }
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
            let (x, y) = if let Some(pos) = node_positions.get(&ll_key) {
                (pos.x, pos.y)
            } else {
                (cur_x, base_y)
            };
            let rect = Rect2 {
                x,
                y,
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
                    parent: ll.parent.clone(),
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
                let (x, y) = if let Some(pos) = node_positions.get(&fkey) {
                    (pos.x, pos.y)
                } else {
                    (32.0, cursor_y)
                };
                Rect2 {
                    x,
                    y,
                    w: frame.width,
                    h: frame.height,
                }
            };
            min_x = min_x.min(frame_rect.x);
            min_y = min_y.min(frame_rect.y);
            max_x = max_x.max(frame_rect.x + frame_rect.w);
            max_y = max_y.max(frame_rect.y + frame_rect.h);
            comp_max_y = comp_max_y.max(frame_rect.y + frame_rect.h);
            let frame_ports: Vec<PositionedPort> = frame
                .ports
                .iter()
                .enumerate()
                .map(|(gidx, p)| {
                    let (row, is_outgoing) = row_of_gate
                        .get(&p.name)
                        .copied()
                        .unwrap_or((gidx.min(row_count.saturating_sub(1)), true));
                    let side = if is_outgoing {
                        PortSide::Left
                    } else {
                        PortSide::Right
                    };
                    let px = if is_outgoing {
                        frame_rect.x
                    } else {
                        frame_rect.x + frame_rect.w
                    };
                    let py = base_y + HEADER_H + FIRST_ROW_OFFSET + (row as f32) * ROW_H;
                    let nx = if is_outgoing { -1.0 } else { 1.0 };
                    PositionedPort {
                        name: p.name.clone(),
                        direction: p.direction,
                        is_conjugated: p.is_conjugated,
                        type_label: p.type_label.clone(),
                        side,
                        offset: ((py - frame_rect.y) / frame_rect.h).clamp(0.05, 0.95),
                        anchor: Point2 { x: px, y: py },
                        normal: Point2 { x: nx, y: 0.0 },
                    }
                })
                .collect();
            positioned_nodes.insert(
                fkey,
                PositionedNode {
                    path: frame.path.clone(),
                    parent: frame.parent.clone(),
                    label: frame.label.clone(),
                    shape: frame.shape,
                    rect: frame_rect,
                    ports: frame_ports,
                },
            );
        }

        for (row, &msg_idx) in msg_order.iter().enumerate() {
            let e = msg_edges[msg_idx];
            let src_key = e.source_node.canonical_key();
            let dst_key = e.target_node.canonical_key();
            let (Some(src_n), Some(dst_n)) = (
                positioned_nodes.get(&src_key),
                positioned_nodes.get(&dst_key),
            ) else {
                continue;
            };
            let row_y = base_y + HEADER_H + FIRST_ROW_OFFSET + (row as f32) * ROW_H;
            let src_y = if src_key == root_key {
                row_y
            } else {
                src_n.rect.y + HEADER_H + FIRST_ROW_OFFSET + (row as f32) * ROW_H
            };
            let dst_y = if dst_key == root_key {
                row_y
            } else {
                dst_n.rect.y + HEADER_H + FIRST_ROW_OFFSET + (row as f32) * ROW_H
            };
            let src_cx = if src_key == root_key {
                src_n.rect.x
            } else {
                src_n.rect.x + src_n.rect.w * 0.5
            };
            let dst_cx = if dst_key == root_key {
                dst_n.rect.x + dst_n.rect.w
            } else {
                dst_n.rect.x + dst_n.rect.w * 0.5
            };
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
            let canonical_key = edges
                .iter()
                .position(|candidate| std::ptr::eq(candidate, e))
                .and_then(|pos| canonical_edge_keys.get(pos))
                .cloned()
                .unwrap_or_else(|| e.id.clone());
            routed_edges.push(RoutedEdge {
                id: e.id.clone(),
                canonical_key,
                kind: e.kind,
                label: e.label.clone(),
                guard: e.guard.clone(),
                end_labels: e.end_labels.clone(),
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
