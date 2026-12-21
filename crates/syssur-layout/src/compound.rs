use crate::components::{better_cost, fit_cost, pack_boxes_on_shelves, pack_grid_rects};
use crate::types::{
    LayoutDirection, LayoutEdgeSpec, LayoutNodeSpec, NodeShape, PositionedNode, Rect2,
};
use dagre::graph::{Graph, GraphOptions};
use dagre::layout;
use dagre::layout::types::{EdgeLabel, LayoutOptions, NodeLabel, RankDir};
use std::collections::{BTreeMap, HashMap};

fn shift_subtree(
    key: &str,
    dx: f32,
    dy: f32,
    children_of: &BTreeMap<String, Vec<String>>,
    rects: &mut BTreeMap<String, Rect2>,
) {
    if dx.abs() < 1e-4 && dy.abs() < 1e-4 {
        return;
    }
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

fn direct_child_under(
    node_key: &str,
    container: Option<&str>,
    parent_of: &BTreeMap<&str, Option<String>>,
    max_steps: usize,
) -> Option<String> {
    let mut cur = node_key;
    for _ in 0..=max_steps {
        let parent = parent_of.get(cur)?.as_deref();
        if parent == container {
            return Some(cur.to_string());
        }
        cur = parent?;
    }
    None
}

struct FlatGroupCfg {
    direction: LayoutDirection,
    target_aspect: f32,
    gap_x: f32,
    gap_y: f32,
}

fn union_find_root(parent: &mut [usize], mut x: usize) -> usize {
    while parent[x] != x {
        parent[x] = parent[parent[x]];
        x = parent[x];
    }
    x
}

fn group_bbox(keys: &[String], rects: &BTreeMap<String, Rect2>) -> (f32, f32, f32, f32) {
    let mut min_x = f32::MAX;
    let mut min_y = f32::MAX;
    let mut max_x = f32::MIN;
    let mut max_y = f32::MIN;
    for k in keys {
        if let Some(r) = rects.get(k) {
            min_x = min_x.min(r.x);
            min_y = min_y.min(r.y);
            max_x = max_x.max(r.x + r.w);
            max_y = max_y.max(r.y + r.h);
        }
    }
    (min_x, min_y, max_x, max_y)
}

fn layout_connected_with_dagre(
    sub_keys: &[String],
    agg_edges: &BTreeMap<(String, String), usize>,
    rects: &mut BTreeMap<String, Rect2>,
    children_of: &BTreeMap<String, Vec<String>>,
    direction: LayoutDirection,
) -> (f32, f32) {
    let sub_set: HashMap<&str, ()> = sub_keys.iter().map(|k| (k.as_str(), ())).collect();
    let mut graph: Graph<NodeLabel, EdgeLabel> = Graph::with_options(GraphOptions {
        directed: true,
        multigraph: false,
        compound: false,
    });
    for key in sub_keys {
        let r = rects[key];
        graph.set_node(
            key.clone(),
            Some(NodeLabel {
                width: r.w as f64,
                height: r.h as f64,
                padding: 0.0,
                padding_x: Some(0.0),
                padding_y: Some(0.0),
                ..Default::default()
            }),
        );
    }
    for ((src, dst), &weight) in agg_edges {
        if src != dst && sub_set.contains_key(src.as_str()) && sub_set.contains_key(dst.as_str()) {
            graph.set_edge(
                src.clone(),
                dst.clone(),
                Some(EdgeLabel {
                    minlen: 1,
                    weight: weight.clamp(1, 100) as i32,
                    ..Default::default()
                }),
                None,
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
            nodesep: 36.0,
            ranksep: 58.0,
            edgesep: 18.0,
            marginx: 0.0,
            marginy: 0.0,
            ..Default::default()
        }),
    );

    for key in sub_keys {
        let cur = rects[key];
        if let Some(nl) = graph.node(key) {
            let nx = nl.x.unwrap_or(0.0) as f32 - cur.w * 0.5;
            let ny = nl.y.unwrap_or(0.0) as f32 - cur.h * 0.5;
            shift_subtree(key, nx - cur.x, ny - cur.y, children_of, rects);
        }
    }
    let (min_x, min_y, max_x, max_y) = group_bbox(sub_keys, rects);
    if min_x.is_finite() && min_y.is_finite() {
        for key in sub_keys {
            shift_subtree(key, -min_x, -min_y, children_of, rects);
        }
        ((max_x - min_x).max(0.0), (max_y - min_y).max(0.0))
    } else {
        (0.0, 0.0)
    }
}

fn layout_flat_group(
    keys: &[String],
    lifted_edges: &[(String, String)],
    rects: &mut BTreeMap<String, Rect2>,
    children_of: &BTreeMap<String, Vec<String>>,
    cfg: FlatGroupCfg,
) {
    if keys.is_empty() {
        return;
    }
    if keys.len() == 1 {
        let r = rects[&keys[0]];
        shift_subtree(&keys[0], -r.x, -r.y, children_of, rects);
        return;
    }

    let idx_by_key: HashMap<&str, usize> = keys
        .iter()
        .enumerate()
        .map(|(i, k)| (k.as_str(), i))
        .collect();
    let mut uf: Vec<usize> = (0..keys.len()).collect();
    let mut agg_edges: BTreeMap<(String, String), usize> = BTreeMap::new();
    for (src, dst) in lifted_edges {
        if src == dst {
            continue;
        }
        if let (Some(&si), Some(&di)) = (idx_by_key.get(src.as_str()), idx_by_key.get(dst.as_str()))
        {
            *agg_edges.entry((src.clone(), dst.clone())).or_insert(0) += 1;
            let ra = union_find_root(&mut uf, si);
            let rb = union_find_root(&mut uf, di);
            if ra != rb {
                if ra < rb {
                    uf[rb] = ra;
                } else {
                    uf[ra] = rb;
                }
            }
        }
    }

    let mut groups: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for (i, key) in keys.iter().enumerate() {
        let rep = union_find_root(&mut uf, i);
        groups.entry(rep).or_default().push(key.clone());
    }

    let mut connected_groups: Vec<(Vec<String>, (f32, f32))> = Vec::new();
    let mut isolated: Vec<String> = Vec::new();
    for group_keys in groups.into_values() {
        if group_keys.len() >= 2 {
            let size = layout_connected_with_dagre(
                &group_keys,
                &agg_edges,
                rects,
                children_of,
                cfg.direction,
            );
            connected_groups.push((group_keys, size));
        } else {
            isolated.push(group_keys[0].clone());
        }
    }

    let (conn_w, conn_h) = if connected_groups.len() >= 2 {
        let sizes: Vec<(f32, f32)> = connected_groups.iter().map(|g| g.1).collect();
        let (positions, tw, th) =
            pack_boxes_on_shelves(&sizes, cfg.gap_x, cfg.gap_y, cfg.target_aspect);
        for ((gkeys, _), (ox, oy)) in connected_groups.iter().zip(positions) {
            for k in gkeys {
                shift_subtree(k, ox, oy, children_of, rects);
            }
        }
        (tw, th)
    } else if let Some((_, (w, h))) = connected_groups.first() {
        (*w, *h)
    } else {
        (0.0, 0.0)
    };

    if !isolated.is_empty() {
        let iso_items: Vec<(String, Rect2)> =
            isolated.iter().map(|k| (k.clone(), rects[k])).collect();
        let max_cols = iso_items.len().clamp(1, 12);
        let region_gap = cfg.gap_x.max(cfg.gap_y);
        let mut best_ox = 0.0f32;
        let mut best_oy = 0.0f32;
        let mut best_placements = Vec::new();
        let mut best_score = (f32::MAX, f32::MAX);

        if connected_groups.is_empty() {
            for cols in 1..=max_cols {
                let (placements, gw, gh) = pack_grid_rects(&iso_items, cols, cfg.gap_x, cfg.gap_y);
                let score = fit_cost(gw, gh, cfg.target_aspect);
                if better_cost(score, best_score) {
                    best_score = score;
                    best_placements = placements;
                }
            }
        } else {
            for cols in 1..=max_cols {
                let (placements, gw, gh) = pack_grid_rects(&iso_items, cols, cfg.gap_x, cfg.gap_y);
                let r_score = fit_cost(conn_w + region_gap + gw, conn_h.max(gh), cfg.target_aspect);
                if better_cost(r_score, best_score) {
                    best_score = r_score;
                    best_ox = conn_w + region_gap;
                    best_oy = 0.0;
                    best_placements = placements.clone();
                }
                let b_score = fit_cost(conn_w.max(gw), conn_h + region_gap + gh, cfg.target_aspect);
                if better_cost(b_score, best_score) {
                    best_score = b_score;
                    best_ox = 0.0;
                    best_oy = conn_h + region_gap;
                    best_placements = placements;
                }
            }
        }

        for (ikey, gx, gy) in best_placements {
            let cur = rects[&ikey];
            shift_subtree(
                &ikey,
                (best_ox + gx) - cur.x,
                (best_oy + gy) - cur.y,
                children_of,
                rects,
            );
        }
    }

    let (min_x, min_y, _, _) = group_bbox(keys, rects);
    if min_x.is_finite() && min_y.is_finite() {
        for key in keys {
            shift_subtree(key, -min_x, -min_y, children_of, rects);
        }
    }
}

/// Bottom-up hierarchical container layout: lays out each container's direct children strictly
/// using edges internal to that container (so cross-package edges never stretch inner packages),
/// then packs sibling containers and top-level roots with shelf aspect-ratio optimization.
pub(crate) fn layout_component_with_dagre(
    comp_nodes: &[&LayoutNodeSpec],
    comp_keys: &[String],
    comp_edges: &[&LayoutEdgeSpec],
    direction: LayoutDirection,
    target_aspect: f32,
) -> BTreeMap<String, Rect2> {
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
    let mut top_roots: Vec<String> = Vec::new();
    for key in comp_keys {
        match parent_of.get(key.as_str()).and_then(|o| o.as_ref()) {
            Some(p) => children_of.entry(p.clone()).or_default().push(key.clone()),
            None => top_roots.push(key.clone()),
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

    let mut rects: BTreeMap<String, Rect2> = comp_nodes
        .iter()
        .zip(comp_keys.iter())
        .map(|(n, k)| {
            (
                k.clone(),
                Rect2 {
                    x: 0.0,
                    y: 0.0,
                    w: n.width,
                    h: n.height,
                },
            )
        })
        .collect();

    let max_steps = comp_nodes.len();
    for d in (0..=max_depth).rev() {
        let parents_at_d: Vec<&String> = comp_keys
            .iter()
            .filter(|k| {
                depth_of.get(k.as_str()).copied() == Some(d)
                    && children_of.get(k.as_str()).is_some_and(|c| !c.is_empty())
            })
            .collect();
        for pkey in parents_at_d {
            let children = children_of[pkey.as_str()].clone();
            let mut lifted: Vec<(String, String)> = Vec::new();
            for edge in comp_edges {
                let sk = edge.source_node.canonical_key();
                let dk = edge.target_node.canonical_key();
                if let (Some(cs), Some(cd)) = (
                    direct_child_under(&sk, Some(pkey.as_str()), &parent_of, max_steps),
                    direct_child_under(&dk, Some(pkey.as_str()), &parent_of, max_steps),
                ) {
                    if cs != cd {
                        lifted.push((cs, cd));
                    }
                }
            }
            layout_flat_group(
                &children,
                &lifted,
                &mut rects,
                &children_of,
                FlatGroupCfg {
                    direction,
                    target_aspect,
                    gap_x: 24.0,
                    gap_y: 24.0,
                },
            );

            let spec = spec_by_key[pkey.as_str()];
            let pad_x = if spec.shape == NodeShape::ActionBox && !spec.ports.is_empty() {
                44.0f32
            } else {
                22.0f32
            };
            let pad_top = 44.0_f32.max(spec.header_height);
            let pad_bot = 20.0f32;
            let (c_min_x, c_min_y, c_max_x, c_max_y) = group_bbox(&children, &rects);
            if c_min_x.is_finite() {
                let dx = pad_x - c_min_x;
                let dy = pad_top - c_min_y;
                for ckey in &children {
                    shift_subtree(ckey, dx, dy, &children_of, &mut rects);
                }
                let cw = (c_max_x - c_min_x + 2.0 * pad_x).max(spec.width);
                let ch = (c_max_y - c_min_y + pad_top + pad_bot).max(spec.height);
                rects.insert(
                    pkey.clone(),
                    Rect2 {
                        x: 0.0,
                        y: 0.0,
                        w: cw,
                        h: ch,
                    },
                );
            }
        }
    }

    let mut top_lifted: Vec<(String, String)> = Vec::new();
    for edge in comp_edges {
        let sk = edge.source_node.canonical_key();
        let dk = edge.target_node.canonical_key();
        if let (Some(rs), Some(rd)) = (
            direct_child_under(&sk, None, &parent_of, max_steps),
            direct_child_under(&dk, None, &parent_of, max_steps),
        ) {
            if rs != rd {
                top_lifted.push((rs, rd));
            }
        }
    }
    layout_flat_group(
        &top_roots,
        &top_lifted,
        &mut rects,
        &children_of,
        FlatGroupCfg {
            direction,
            target_aspect,
            gap_x: 40.0,
            gap_y: 40.0,
        },
    );

    let (min_x, min_y, _, _) = group_bbox(comp_keys, &rects);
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
