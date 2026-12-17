use crate::components::{better_cost, fit_cost, pack_grid_rects};
use crate::routing::is_ancestor_key;
use crate::types::{
    LayoutDirection, LayoutEdgeSpec, LayoutNodeSpec, NodeShape, PositionedNode, Rect2,
};
use dagre::graph::{Graph, GraphOptions};
use dagre::layout;
use dagre::layout::types::{EdgeLabel, LayoutOptions, NodeLabel, RankDir};
use std::collections::{BTreeMap, BTreeSet};

fn shift_subtree(
    key: &str,
    dx: f32,
    dy: f32,
    children_of: &BTreeMap<String, Vec<String>>,
    rects: &mut BTreeMap<String, Rect2>,
) {
    if let Some(r) = rects.get_mut(key) {
        r.x += dx;
        r.y += dy;
    }
    if let Some(children) = children_of.get(key) {
        for child in children {
            shift_subtree(child, dx, dy, children_of, rects);
        }
    }
}

pub(crate) fn layout_component_with_dagre(
    comp_nodes: &[&LayoutNodeSpec],
    comp_keys: &[String],
    comp_edges: &[&LayoutEdgeSpec],
    direction: LayoutDirection,
    target_aspect: f32,
) -> BTreeMap<String, Rect2> {
    let has_compound = comp_nodes.iter().any(|n| n.parent.is_some());
    let spec_by_key: BTreeMap<&str, &LayoutNodeSpec> = comp_nodes
        .iter()
        .zip(comp_keys.iter())
        .map(|(n, k)| (k.as_str(), *n))
        .collect();
    let parent_of: BTreeMap<&str, Option<String>> = comp_nodes
        .iter()
        .zip(comp_keys.iter())
        .map(|(n, k)| {
            let p = n
                .parent
                .as_ref()
                .map(|pp| pp.canonical_key())
                .filter(|pk| pk != k && spec_by_key.contains_key(pk.as_str()));
            (k.as_str(), p)
        })
        .collect();
    let mut children_of: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for key in comp_keys {
        if let Some(Some(p)) = parent_of.get(key.as_str()) {
            children_of.entry(p.clone()).or_default().push(key.clone());
        }
    }
    let mut depth_of: BTreeMap<&str, usize> = BTreeMap::new();
    let mut max_depth = 0usize;
    for key in comp_keys {
        let mut d = 0usize;
        let mut cur = key.as_str();
        for _ in 0..comp_nodes.len() {
            if let Some(Some(pk)) = parent_of.get(cur) {
                d += 1;
                cur = pk.as_str();
            } else {
                break;
            }
        }
        max_depth = max_depth.max(d);
        depth_of.insert(key.as_str(), d);
    }

    let mut edge_touched_keys: BTreeSet<String> = BTreeSet::new();
    for edge in comp_edges {
        for start in [
            edge.source_node.canonical_key(),
            edge.target_node.canonical_key(),
        ] {
            if !spec_by_key.contains_key(start.as_str()) {
                continue;
            }
            let mut cur = start;
            for _ in 0..comp_nodes.len() {
                if !edge_touched_keys.insert(cur.clone()) {
                    break;
                }
                if let Some(Some(pk)) = parent_of.get(cur.as_str()) {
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
    let dagre_parent_keys: BTreeSet<&str> = comp_keys
        .iter()
        .filter(|k| !is_isolated_child(k.as_str()))
        .filter_map(|k| parent_of.get(k.as_str()).and_then(|opt| opt.as_deref()))
        .collect();

    let mut graph: Graph<NodeLabel, EdgeLabel> = Graph::with_options(GraphOptions {
        directed: true,
        multigraph: true,
        compound: has_compound,
    });

    for (node, key) in comp_nodes.iter().zip(comp_keys.iter()) {
        if is_isolated_child(key) {
            continue;
        }
        let is_parent = dagre_parent_keys.contains(key.as_str());
        graph.set_node(
            key.clone(),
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
        for key in comp_keys {
            if is_isolated_child(key) {
                continue;
            }
            if let Some(Some(pkey)) = parent_of.get(key.as_str()) {
                if graph.has_node(pkey) {
                    graph.set_parent(key, Some(pkey));
                }
            }
        }
    }

    for edge in comp_edges {
        let src = edge.source_node.canonical_key();
        let dst = edge.target_node.canonical_key();
        if graph.has_node(&src)
            && graph.has_node(&dst)
            && !is_ancestor_key(&src, &dst)
            && !is_ancestor_key(&dst, &src)
        {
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
    for (node, key) in comp_nodes.iter().zip(comp_keys.iter()) {
        let rect = match graph.node(key) {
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
        rects.insert(key.clone(), rect);
    }

    for d in (0..=max_depth).rev() {
        if has_compound {
            let parents_at_d: Vec<&String> = comp_keys
                .iter()
                .filter(|k| {
                    depth_of.get(k.as_str()).copied() == Some(d)
                        && children_of.get(k.as_str()).is_some_and(|c| !c.is_empty())
                })
                .collect();
            for pkey in parents_at_d {
                let spec = spec_by_key[pkey.as_str()];
                let pad_x = if spec.shape == NodeShape::ActionBox && !spec.ports.is_empty() {
                    44.0f32
                } else {
                    22.0f32
                };
                let pad_top = 44.0_f32.max(spec.header_height);
                let pad_bot = 20.0f32;
                let children = children_of.get(pkey.as_str()).cloned().unwrap_or_default();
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
                            let rw = (conn_w + region_gap + grid_w + 2.0 * pad_x).max(spec.width);
                            let rh = (conn_h.max(grid_h) + pad_top + pad_bot).max(spec.height);
                            let r_score = fit_cost(rw, rh, target_aspect);
                            if better_cost(r_score, best_score) {
                                best_score = r_score;
                                best_ox = conn_max_x + region_gap;
                                best_oy = conn_min_y;
                                best_placements = placements.clone();
                            }
                            let bw = (conn_w.max(grid_w) + 2.0 * pad_x).max(spec.width);
                            let bh =
                                (conn_h + region_gap + grid_h + pad_top + pad_bot).max(spec.height);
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
                        pkey.clone(),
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
        for key in comp_keys {
            if depth_of.get(key.as_str()).copied() == Some(d) && !is_isolated_child(key) {
                let parent = parent_of.get(key.as_str()).cloned().flatten();
                sibling_groups.entry(parent).or_default().push(key.clone());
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
                        LayoutDirection::TopToBottom => {
                            ra.y.total_cmp(&rb.y)
                                .then_with(|| ra.x.total_cmp(&rb.x))
                                .then_with(|| ka.cmp(kb))
                        }
                        LayoutDirection::LeftToRight => {
                            ra.x.total_cmp(&rb.x)
                                .then_with(|| ra.y.total_cmp(&rb.y))
                                .then_with(|| ka.cmp(kb))
                        }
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

pub(crate) fn expand_compound_parents(
    nodes: &[LayoutNodeSpec],
    node_keys: &[String],
    node_by_key: &BTreeMap<&str, &LayoutNodeSpec>,
    positioned_nodes: &mut BTreeMap<String, PositionedNode>,
) {
    let mut child_order: Vec<usize> = (0..nodes.len()).collect();
    child_order.sort_by(|&a, &b| {
        nodes[b]
            .path
            .0
            .len()
            .cmp(&nodes[a].path.0.len())
            .then_with(|| node_keys[a].cmp(&node_keys[b]))
    });
    for idx in child_order {
        let node = &nodes[idx];
        if let Some(ref parent) = node.parent {
            let ckey = &node_keys[idx];
            let pkey = parent.canonical_key();
            if let (Some(child_rect), Some(parent_node)) = (
                positioned_nodes.get(ckey).map(|n| n.rect),
                positioned_nodes.get_mut(&pkey),
            ) {
                let pad_x = 22.0;
                let pad_top = 44.0_f32.max(
                    node_by_key
                        .get(pkey.as_str())
                        .map_or(0.0, |n| n.header_height),
                );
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
