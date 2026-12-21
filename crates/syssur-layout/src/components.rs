use crate::compound::layout_component_with_dagre;
use crate::types::{LayoutDirection, LayoutEdgeSpec, LayoutNodeSpec, Rect2};
use std::collections::{BTreeMap, HashMap};
use syssur_model::Span;

pub(crate) struct ComponentGroup<'a> {
    pub(crate) min_key: (Span, String),
    pub(crate) nodes: Vec<&'a LayoutNodeSpec>,
    pub(crate) keys: Vec<String>,
    pub(crate) edges: Vec<&'a LayoutEdgeSpec>,
}

struct UnionFind {
    parent: Vec<usize>,
}

impl UnionFind {
    fn new(len: usize) -> Self {
        Self {
            parent: (0..len).collect(),
        }
    }

    fn find(&mut self, mut x: usize) -> usize {
        let mut root = x;
        while self.parent[root] != root {
            root = self.parent[root];
        }
        while self.parent[x] != root {
            let next = self.parent[x];
            self.parent[x] = root;
            x = next;
        }
        root
    }

    fn union_by_key(&mut self, a: usize, b: usize, keys: &[&str]) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra == rb {
            return;
        }
        if keys[ra] < keys[rb] {
            self.parent[rb] = ra;
        } else {
            self.parent[ra] = rb;
        }
    }
}

pub(crate) fn effective_aspect_ratio(raw: f32) -> f32 {
    if raw.is_finite() && raw > 0.0 {
        raw.clamp(0.6, 3.0)
    } else {
        1.6
    }
}

pub(crate) fn fit_cost(w: f32, h: f32, target_aspect: f32) -> (f32, f32) {
    ((w / target_aspect.max(0.1)).max(h), w * h)
}

pub(crate) fn better_cost(a: (f32, f32), b: (f32, f32)) -> bool {
    a.0 < b.0 - 1e-3 || ((a.0 - b.0).abs() <= 1e-3 && a.1 < b.1)
}

pub(crate) fn pack_grid_rects(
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

pub(crate) fn partition_components<'a>(
    nodes: &'a [LayoutNodeSpec],
    node_keys: &[String],
    edges: &'a [LayoutEdgeSpec],
    edge_keys: &[(String, String)],
) -> Vec<ComponentGroup<'a>> {
    let key_to_idx: HashMap<&str, usize> = node_keys
        .iter()
        .enumerate()
        .map(|(i, k)| (k.as_str(), i))
        .collect();

    let mut parent_idx_of: Vec<Option<usize>> = vec![None; nodes.len()];
    for (i, node) in nodes.iter().enumerate() {
        parent_idx_of[i] = node
            .parent
            .as_ref()
            .and_then(|p| key_to_idx.get(p.canonical_key().as_str()).copied());
    }

    let mut root_idx_of: Vec<usize> = Vec::with_capacity(nodes.len());
    for i in 0..nodes.len() {
        let mut cur = i;
        for _ in 0..nodes.len() {
            if let Some(p) = parent_idx_of[cur] {
                cur = p;
            } else {
                break;
            }
        }
        root_idx_of.push(cur);
    }

    let key_refs: Vec<&str> = node_keys.iter().map(String::as_str).collect();
    let mut uf = UnionFind::new(nodes.len());
    for (sk, dk) in edge_keys {
        if let (Some(&si), Some(&di)) = (key_to_idx.get(sk.as_str()), key_to_idx.get(dk.as_str())) {
            uf.union_by_key(root_idx_of[si], root_idx_of[di], &key_refs);
        }
    }

    let mut groups: BTreeMap<usize, ComponentGroup<'a>> = BTreeMap::new();
    for (i, node) in nodes.iter().enumerate() {
        let rep = uf.find(root_idx_of[i]);
        let sort_key = (node.span.clone(), node_keys[i].clone());
        let entry = groups.entry(rep).or_insert_with(|| ComponentGroup {
            min_key: sort_key.clone(),
            nodes: Vec::new(),
            keys: Vec::new(),
            edges: Vec::new(),
        });
        if sort_key < entry.min_key {
            entry.min_key = sort_key;
        }
        entry.nodes.push(node);
        entry.keys.push(node_keys[i].clone());
    }

    for (edge, (sk, dk)) in edges.iter().zip(edge_keys.iter()) {
        if let (Some(&si), Some(&di)) = (key_to_idx.get(sk.as_str()), key_to_idx.get(dk.as_str())) {
            let rep = uf.find(root_idx_of[si]);
            let rep_d = uf.find(root_idx_of[di]);
            if rep == rep_d {
                if let Some(g) = groups.get_mut(&rep) {
                    g.edges.push(edge);
                }
            }
        }
    }

    let mut ordered_components: Vec<ComponentGroup<'a>> = groups.into_values().collect();
    ordered_components.sort_by(|a, b| a.min_key.cmp(&b.min_key));
    ordered_components
}

pub(crate) fn pack_boxes_on_shelves(
    sizes: &[(f32, f32)],
    gap_x: f32,
    gap_y: f32,
    target_aspect: f32,
) -> (Vec<(f32, f32)>, f32, f32) {
    if sizes.is_empty() {
        return (Vec::new(), 0.0, 0.0);
    }
    if sizes.len() == 1 {
        return (vec![(0.0, 0.0)], sizes[0].0, sizes[0].1);
    }

    let max_w = sizes.iter().map(|s| s.0).fold(0.0f32, f32::max);
    let total_w_all: f32 =
        sizes.iter().map(|s| s.0).sum::<f32>() + gap_x * sizes.len().saturating_sub(1) as f32;
    let total_area: f32 = sizes.iter().map(|s| (s.0 + gap_x) * (s.1 + gap_y)).sum();

    let mut candidates: Vec<f32> = Vec::new();
    candidates.push(max_w);
    candidates.push(total_w_all);
    candidates.push((total_area * target_aspect).sqrt().max(max_w));
    for rows in 1..=sizes.len().min(16) {
        candidates.push((total_w_all / rows as f32).max(max_w));
    }
    if sizes.len() <= 32 {
        let mut prefix = 0.0f32;
        for (idx, s) in sizes.iter().enumerate() {
            if idx > 0 {
                prefix += gap_x;
            }
            prefix += s.0;
            candidates.push(prefix.max(max_w));
        }
    }

    let simulate_shelf = |max_row_w: f32| -> (f32, f32) {
        let mut cursor_x = 0.0f32;
        let mut cursor_y = 0.0f32;
        let mut row_h = 0.0f32;
        let mut packed_w = 0.0f32;
        let mut packed_h = 0.0f32;
        for &(w, h) in sizes {
            if cursor_x > 0.0 {
                if cursor_x + gap_x + w > max_row_w {
                    cursor_x = 0.0;
                    cursor_y += row_h + gap_y;
                    row_h = 0.0;
                } else {
                    cursor_x += gap_x;
                }
            }
            packed_w = packed_w.max(cursor_x + w);
            packed_h = packed_h.max(cursor_y + h);
            cursor_x += w;
            row_h = row_h.max(h);
        }
        (packed_w, packed_h)
    };

    let mut best_row_w = max_w;
    let mut best_score = (f32::MAX, f32::MAX);
    for cand in candidates {
        let (pw, ph) = simulate_shelf(cand);
        let score = fit_cost(pw, ph, target_aspect);
        if better_cost(score, best_score) {
            best_score = score;
            best_row_w = cand;
        }
    }

    let mut positions = Vec::with_capacity(sizes.len());
    let mut cursor_x = 0.0f32;
    let mut cursor_y = 0.0f32;
    let mut row_h = 0.0f32;
    let mut total_w = 0.0f32;
    let mut total_h = 0.0f32;
    for &(w, h) in sizes {
        if cursor_x > 0.0 {
            if cursor_x + gap_x + w > best_row_w {
                cursor_x = 0.0;
                cursor_y += row_h + gap_y;
                row_h = 0.0;
            } else {
                cursor_x += gap_x;
            }
        }
        positions.push((cursor_x, cursor_y));
        total_w = total_w.max(cursor_x + w);
        total_h = total_h.max(cursor_y + h);
        cursor_x += w;
        row_h = row_h.max(h);
    }

    (positions, total_w, total_h)
}

pub(crate) fn pack_components_on_shelves(
    ordered_components: Vec<ComponentGroup<'_>>,
    direction: LayoutDirection,
    target_aspect: f32,
) -> BTreeMap<String, Rect2> {
    let mut base_rects: BTreeMap<String, Rect2> = BTreeMap::new();
    if ordered_components.len() <= 1 {
        if let Some(comp) = ordered_components.into_iter().next() {
            for (k, r) in layout_component_with_dagre(
                &comp.nodes,
                &comp.keys,
                &comp.edges,
                direction,
                target_aspect,
            ) {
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
        return base_rects;
    }

    let gap_x = 40.0f32;
    let gap_y = 40.0f32;
    let comp_layouts: Vec<(BTreeMap<String, Rect2>, f32, f32)> = ordered_components
        .into_iter()
        .map(|comp| {
            let comp_rects = layout_component_with_dagre(
                &comp.nodes,
                &comp.keys,
                &comp.edges,
                direction,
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

    let sizes: Vec<(f32, f32)> = comp_layouts.iter().map(|c| (c.1, c.2)).collect();
    let (positions, _, _) = pack_boxes_on_shelves(&sizes, gap_x, gap_y, target_aspect);

    for ((comp_rects, _, _), (ox, oy)) in comp_layouts.into_iter().zip(positions) {
        for (k, r) in comp_rects {
            base_rects.insert(
                k,
                Rect2 {
                    x: r.x + 32.0 + ox,
                    y: r.y + 32.0 + oy,
                    w: r.w,
                    h: r.h,
                },
            );
        }
    }

    base_rects
}
