use crate::types::{
    LayoutDirection, LayoutEdgeSpec, LayoutPortSpec, NodeShape, Point2, PortPlacement, PortSide,
    PositionedNode, PositionedPort, Rect2,
};
use std::collections::{BTreeMap, HashMap};
use syssur_model::PortDirection;

pub(crate) type PortEdgeBiasMap = HashMap<(String, String), (f32, f32, usize)>;

pub(crate) fn build_port_edge_bias(
    edges: &[LayoutEdgeSpec],
    edge_keys: &[(String, String)],
    node_centers: &BTreeMap<String, Point2>,
) -> PortEdgeBiasMap {
    let mut bias: PortEdgeBiasMap = HashMap::new();
    for (edge, (src_k, dst_k)) in edges.iter().zip(edge_keys.iter()) {
        let (Some(src_c), Some(dst_c)) = (node_centers.get(src_k), node_centers.get(dst_k)) else {
            continue;
        };
        if let Some(ref sp) = edge.source_port {
            let entry = bias
                .entry((src_k.clone(), sp.clone()))
                .or_insert((0.0, 0.0, 0));
            entry.0 += dst_c.x - src_c.x;
            entry.1 += dst_c.y - src_c.y;
            entry.2 += 1;
        }
        if let Some(ref tp) = edge.target_port {
            if src_k == dst_k && edge.source_port.as_deref() == Some(tp.as_str()) {
                continue;
            }
            let entry = bias
                .entry((dst_k.clone(), tp.clone()))
                .or_insert((0.0, 0.0, 0));
            entry.0 += src_c.x - dst_c.x;
            entry.1 += src_c.y - dst_c.y;
            entry.2 += 1;
        }
    }
    bias
}

pub(crate) struct PortPinCtx<'a> {
    pub nodes: &'a [crate::types::LayoutNodeSpec],
    pub node_keys: &'a [String],
    pub edges: &'a [LayoutEdgeSpec],
    pub edge_keys: &'a [(String, String)],
    pub obstacles: &'a [(&'a str, Rect2)],
    pub global_bounds: Rect2,
    pub direction: LayoutDirection,
    pub port_overrides: &'a BTreeMap<(String, String), PortPlacement>,
}

#[derive(Clone, Copy)]
struct PortSideVote {
    side: PortSide,
    opp_coord: f32,
    aligned_t: Option<f32>,
}

type PortVotesMap = BTreeMap<(String, String), Vec<PortSideVote>>;

struct AutoPortEntry {
    spec: LayoutPortSpec,
    avg_opp: Option<f32>,
    aligned_t: Option<f32>,
}

type SidePortBuckets = [Vec<AutoPortEntry>; 4];

fn side_anchor_and_normal_clamped(
    rect: Rect2,
    side: PortSide,
    t: f32,
    lo: f32,
    hi: f32,
) -> (f32, Point2, Point2) {
    let u = t.clamp(lo, hi);
    let (anchor, normal) = match side {
        PortSide::Top => (
            Point2 {
                x: rect.x + rect.w * u,
                y: rect.y,
            },
            Point2 { x: 0.0, y: -1.0 },
        ),
        PortSide::Right => (
            Point2 {
                x: rect.x + rect.w,
                y: rect.y + rect.h * u,
            },
            Point2 { x: 1.0, y: 0.0 },
        ),
        PortSide::Bottom => (
            Point2 {
                x: rect.x + rect.w * u,
                y: rect.y + rect.h,
            },
            Point2 { x: 0.0, y: 1.0 },
        ),
        PortSide::Left => (
            Point2 {
                x: rect.x,
                y: rect.y + rect.h * u,
            },
            Point2 { x: -1.0, y: 0.0 },
        ),
    };
    (u, anchor, normal)
}

fn default_port_side(
    p: &LayoutPortSpec,
    shape: NodeShape,
    direction: LayoutDirection,
    inout_idx: &mut usize,
) -> PortSide {
    match (p.direction.effective_direction(p.is_conjugated), direction) {
        (PortDirection::In, LayoutDirection::LeftToRight) => PortSide::Left,
        (PortDirection::Out, LayoutDirection::LeftToRight) => PortSide::Right,
        (PortDirection::In, LayoutDirection::TopToBottom) => PortSide::Top,
        (PortDirection::Out, LayoutDirection::TopToBottom) => PortSide::Bottom,
        (PortDirection::InOut, LayoutDirection::LeftToRight) => {
            let s = if (*inout_idx).is_multiple_of(2) {
                PortSide::Left
            } else {
                PortSide::Right
            };
            *inout_idx += 1;
            s
        }
        (PortDirection::InOut, LayoutDirection::TopToBottom) => {
            if shape == NodeShape::ActionBox {
                let s = if (*inout_idx).is_multiple_of(2) {
                    PortSide::Top
                } else {
                    PortSide::Bottom
                };
                *inout_idx += 1;
                s
            } else {
                let sides = [
                    PortSide::Left,
                    PortSide::Right,
                    PortSide::Top,
                    PortSide::Bottom,
                ];
                let s = sides[*inout_idx % sides.len()];
                *inout_idx += 1;
                s
            }
        }
    }
}

fn make_positioned_port(
    p: &LayoutPortSpec,
    rect: Rect2,
    side: PortSide,
    t: f32,
    lo: f32,
    hi: f32,
) -> PositionedPort {
    let (offset, anchor, normal) = side_anchor_and_normal_clamped(rect, side, t, lo, hi);
    PositionedPort {
        name: p.name.clone(),
        direction: p.direction,
        is_conjugated: p.is_conjugated,
        type_label: p.type_label.clone(),
        side,
        offset,
        anchor,
        normal,
    }
}

fn pick_winning_port_side(
    votes: &[PortSideVote],
    bias: Option<(f32, f32, usize)>,
    fallback: PortSide,
) -> PortSide {
    const ALL_SIDES: [PortSide; 4] = [
        PortSide::Top,
        PortSide::Right,
        PortSide::Bottom,
        PortSide::Left,
    ];
    let (sum_dx, sum_dy, conn_count) = bias.unwrap_or((0.0, 0.0, 0));
    let has_bias = conn_count > 0 && (sum_dx.abs() > 1.0 || sum_dy.abs() > 1.0);
    let bias_dot = |s: PortSide| -> f32 {
        match s {
            PortSide::Top => -sum_dy,
            PortSide::Bottom => sum_dy,
            PortSide::Right => sum_dx,
            PortSide::Left => -sum_dx,
        }
    };

    let mut best_side = fallback;
    let mut best_key = (0usize, i64::MIN, false);
    for side in ALL_SIDES {
        let count = votes.iter().filter(|v| v.side == side).count();
        if count == 0 {
            continue;
        }
        let dot_key = if has_bias {
            (bias_dot(side) * 100.0).round() as i64
        } else {
            0
        };
        let key = (count, dot_key, side == fallback);
        if key > best_key {
            best_key = key;
            best_side = side;
        }
    }
    best_side
}

fn enclosed_delegation_side(outer: Rect2, inner: Rect2) -> Option<PortSide> {
    let dx = (inner.x + inner.w * 0.5) - (outer.x + outer.w * 0.5);
    let dy = (inner.y + inner.h * 0.5) - (outer.y + outer.h * 0.5);
    if dx.abs() >= dy.abs() * 1.1 {
        Some(if dx >= 0.0 {
            PortSide::Right
        } else {
            PortSide::Left
        })
    } else if dy.abs() >= dx.abs() * 1.1 {
        Some(if dy >= 0.0 {
            PortSide::Bottom
        } else {
            PortSide::Top
        })
    } else {
        None
    }
}

/// Pins all ports across the diagram by reusing `select_min_bend_sides` to vote on the border
/// side that minimizes direction breaks for every port-referencing edge, falling back to
/// `LayoutDirection`-aware defaults for unconnected ports while honoring user `port_overrides`.
pub(crate) fn pin_all_ports_min_bend(
    ctx: PortPinCtx<'_>,
    positioned_nodes: &mut BTreeMap<String, PositionedNode>,
) {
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
    let edge_bias = build_port_edge_bias(ctx.edges, ctx.edge_keys, &node_centers);

    let mut votes: PortVotesMap = BTreeMap::new();
    let mut edge_obstacles: Vec<Rect2> = Vec::with_capacity(ctx.obstacles.len());
    let has_overrides = !ctx.port_overrides.is_empty();

    let fixed_for = |node_key: &str,
                     port_name: Option<&str>,
                     rect: Rect2|
     -> Option<(PortSide, Point2, Point2)> {
        if !has_overrides {
            return None;
        }
        let pn = port_name?;
        let ovr = ctx
            .port_overrides
            .get(&(node_key.to_string(), pn.to_string()))?;
        let (_, anchor, normal) =
            side_anchor_and_normal_clamped(rect, ovr.side, ovr.offset, 0.1, 0.9);
        Some((ovr.side, anchor, normal))
    };

    for (edge, (src_k, dst_k)) in ctx.edges.iter().zip(ctx.edge_keys.iter()) {
        if edge.source_port.is_none() && edge.target_port.is_none() {
            continue;
        }
        let (Some(src_node), Some(dst_node)) =
            (positioned_nodes.get(src_k), positioned_nodes.get(dst_k))
        else {
            continue;
        };
        let ovr_src = fixed_for(src_k, edge.source_port.as_deref(), src_node.rect);
        let ovr_dst = fixed_for(dst_k, edge.target_port.as_deref(), dst_node.rect);

        let src_encloses_dst = is_ancestor_str(src_k, dst_k)
            || (src_k != dst_k && rect_contains_rect(src_node.rect, dst_node.rect));
        let dst_encloses_src = is_ancestor_str(dst_k, src_k)
            || (src_k != dst_k && rect_contains_rect(dst_node.rect, src_node.rect));

        if src_k == dst_k {
            continue;
        }
        if src_encloses_dst || dst_encloses_src {
            let (outer, inner) = if src_encloses_dst {
                (src_node.rect, dst_node.rect)
            } else {
                (dst_node.rect, src_node.rect)
            };
            if let Some(side) = enclosed_delegation_side(outer, inner) {
                if let Some(sp) = edge.source_port.as_deref() {
                    if ovr_src.is_none() {
                        votes
                            .entry((src_k.clone(), sp.to_string()))
                            .or_default()
                            .push(PortSideVote {
                                side,
                                opp_coord: match side {
                                    PortSide::Top | PortSide::Bottom => {
                                        dst_node.rect.x + dst_node.rect.w * 0.5
                                    }
                                    PortSide::Left | PortSide::Right => {
                                        dst_node.rect.y + dst_node.rect.h * 0.5
                                    }
                                },
                                aligned_t: None,
                            });
                    }
                }
                if let Some(tp) = edge.target_port.as_deref() {
                    if ovr_dst.is_none() {
                        votes
                            .entry((dst_k.clone(), tp.to_string()))
                            .or_default()
                            .push(PortSideVote {
                                side,
                                opp_coord: match side {
                                    PortSide::Top | PortSide::Bottom => {
                                        src_node.rect.x + src_node.rect.w * 0.5
                                    }
                                    PortSide::Left | PortSide::Right => {
                                        src_node.rect.y + src_node.rect.h * 0.5
                                    }
                                },
                                aligned_t: None,
                            });
                    }
                }
            }
            continue;
        }

        edge_obstacles.clear();
        for &(okey, orect) in ctx.obstacles {
            let excluded = is_ancestor_str(okey, src_k)
                || is_ancestor_str(okey, dst_k)
                || (okey != src_k.as_str() && rect_contains_rect(orect, src_node.rect))
                || (okey != dst_k.as_str() && rect_contains_rect(orect, dst_node.rect));
            if !excluded {
                edge_obstacles.push(orect);
            }
        }
        let sel = select_min_bend_sides(
            src_node.rect,
            dst_node.rect,
            ovr_src,
            ovr_dst,
            &edge_obstacles,
            ctx.global_bounds,
            ctx.direction,
        );
        if let Some(sp) = edge.source_port.as_deref() {
            if ovr_src.is_none() {
                let opp = match sel.src_side {
                    PortSide::Top | PortSide::Bottom => dst_node.rect.x + dst_node.rect.w * 0.5,
                    PortSide::Left | PortSide::Right => dst_node.rect.y + dst_node.rect.h * 0.5,
                };
                votes
                    .entry((src_k.clone(), sp.to_string()))
                    .or_default()
                    .push(PortSideVote {
                        side: sel.src_side,
                        opp_coord: opp,
                        aligned_t: sel.src_t,
                    });
            }
        }
        if let Some(tp) = edge.target_port.as_deref() {
            if ovr_dst.is_none() {
                let opp = match sel.dst_side {
                    PortSide::Top | PortSide::Bottom => src_node.rect.x + src_node.rect.w * 0.5,
                    PortSide::Left | PortSide::Right => src_node.rect.y + src_node.rect.h * 0.5,
                };
                votes
                    .entry((dst_k.clone(), tp.to_string()))
                    .or_default()
                    .push(PortSideVote {
                        side: sel.dst_side,
                        opp_coord: opp,
                        aligned_t: sel.dst_t,
                    });
            }
        }
    }

    for (node, key) in ctx.nodes.iter().zip(ctx.node_keys.iter()) {
        let Some(pnode) = positioned_nodes.get_mut(key) else {
            continue;
        };
        let rect = pnode.rect;
        let mut sorted = node.ports.clone();
        sorted.sort_by(|a, b| a.span.cmp(&b.span).then_with(|| a.name.cmp(&b.name)));

        let mut fixed_ports: Vec<(LayoutPortSpec, PortPlacement)> = Vec::new();
        let mut fixed_side_counts = [0usize; 4];
        let mut auto_buckets: SidePortBuckets = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
        let mut inout_idx = 0usize;

        for p in sorted {
            if has_overrides {
                if let Some(&ovr) = ctx.port_overrides.get(&(key.clone(), p.name.clone())) {
                    fixed_side_counts[ovr.side as usize] += 1;
                    fixed_ports.push((
                        p,
                        PortPlacement {
                            side: ovr.side,
                            offset: ovr.offset.clamp(0.1, 0.9),
                        },
                    ));
                    continue;
                }
            }

            let fallback = default_port_side(&p, node.shape, ctx.direction, &mut inout_idx);
            let p_votes = votes.get(&(key.clone(), p.name.clone()));
            let (side, avg_opp, aligned_t) = if let Some(vs) = p_votes.filter(|v| !v.is_empty()) {
                let win = pick_winning_port_side(
                    vs,
                    edge_bias.get(&(key.clone(), p.name.clone())).copied(),
                    fallback,
                );
                let mut opp_sum = 0.0f32;
                let mut opp_cnt = 0usize;
                for v in vs {
                    if v.side == win {
                        opp_sum += v.opp_coord;
                        opp_cnt += 1;
                    }
                }
                let avg = (opp_cnt > 0).then(|| opp_sum / opp_cnt as f32);
                let at = if vs.len() == 1 { vs[0].aligned_t } else { None };
                (win, avg, at)
            } else {
                (fallback, None, None)
            };
            auto_buckets[side as usize].push(AutoPortEntry {
                spec: p,
                avg_opp,
                aligned_t,
            });
        }

        let mut out = Vec::with_capacity(node.ports.len());
        for (p, placement) in &fixed_ports {
            out.push(make_positioned_port(
                p,
                rect,
                placement.side,
                placement.offset,
                0.08,
                0.92,
            ));
        }
        const ALL_SIDES: [PortSide; 4] = [
            PortSide::Top,
            PortSide::Right,
            PortSide::Bottom,
            PortSide::Left,
        ];
        for side in ALL_SIDES {
            let bucket = &mut auto_buckets[side as usize];
            if bucket.is_empty() {
                continue;
            }
            bucket.sort_by(|a, b| {
                a.avg_opp
                    .is_none()
                    .cmp(&b.avg_opp.is_none())
                    .then_with(|| {
                        a.avg_opp
                            .unwrap_or(0.0)
                            .total_cmp(&b.avg_opp.unwrap_or(0.0))
                    })
                    .then_with(|| a.spec.span.cmp(&b.spec.span))
                    .then_with(|| a.spec.name.cmp(&b.spec.name))
            });
            let count = bucket.len();
            let has_fixed_on_side = fixed_side_counts[side as usize] > 0;
            for (i, entry) in bucket.iter().enumerate() {
                let (t, lo, hi) = if count == 1 && !has_fixed_on_side {
                    if let Some(at) = entry.aligned_t {
                        (at, 0.15, 0.85)
                    } else {
                        (0.5, 0.08, 0.92)
                    }
                } else {
                    ((i + 1) as f32 / (count + 1) as f32, 0.08, 0.92)
                };
                out.push(make_positioned_port(&entry.spec, rect, side, t, lo, hi));
            }
        }
        pnode.ports = out;
    }
}

pub(crate) fn resolve_edge_anchors(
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

fn rect_contains_rect(outer: Rect2, inner: Rect2) -> bool {
    inner.x >= outer.x - 0.5
        && inner.y >= outer.y - 0.5
        && inner.x + inner.w <= outer.x + outer.w + 0.5
        && inner.y + inner.h <= outer.y + outer.h + 0.5
}

fn is_ancestor_str(ancestor: &str, descendant: &str) -> bool {
    descendant.len() > ancestor.len()
        && descendant.starts_with(ancestor)
        && descendant.as_bytes()[ancestor.len()] == b'/'
}

fn side_anchor_and_normal(rect: Rect2, side: PortSide, t: f32) -> (Point2, Point2) {
    let u = t.clamp(0.15, 0.85);
    match side {
        PortSide::Top => (
            Point2 {
                x: rect.x + rect.w * u,
                y: rect.y,
            },
            Point2 { x: 0.0, y: -1.0 },
        ),
        PortSide::Right => (
            Point2 {
                x: rect.x + rect.w,
                y: rect.y + rect.h * u,
            },
            Point2 { x: 1.0, y: 0.0 },
        ),
        PortSide::Bottom => (
            Point2 {
                x: rect.x + rect.w * u,
                y: rect.y + rect.h,
            },
            Point2 { x: 0.0, y: 1.0 },
        ),
        PortSide::Left => (
            Point2 {
                x: rect.x,
                y: rect.y + rect.h * u,
            },
            Point2 { x: -1.0, y: 0.0 },
        ),
    }
}

fn choose_facing_sides(
    src_rect: Rect2,
    dst_rect: Rect2,
    direction: LayoutDirection,
) -> (PortSide, PortSide) {
    let src_cx = src_rect.x + src_rect.w * 0.5;
    let src_cy = src_rect.y + src_rect.h * 0.5;
    let dst_cx = dst_rect.x + dst_rect.w * 0.5;
    let dst_cy = dst_rect.y + dst_rect.h * 0.5;
    let dx = dst_cx - src_cx;
    let dy = dst_cy - src_cy;

    let use_horizontal = if dx.abs() >= dy.abs() * 1.1 {
        true
    } else if dy.abs() >= dx.abs() * 1.1 {
        false
    } else {
        direction == LayoutDirection::LeftToRight
    };

    if use_horizontal {
        if dx >= 0.0 {
            (PortSide::Right, PortSide::Left)
        } else {
            (PortSide::Left, PortSide::Right)
        }
    } else if dy >= 0.0 {
        (PortSide::Bottom, PortSide::Top)
    } else {
        (PortSide::Top, PortSide::Bottom)
    }
}

#[derive(Clone, Copy)]
struct SideAnchorEntry {
    edge_idx: usize,
    is_src: bool,
    opp_coord: f32,
    aligned_t: Option<f32>,
}

type SideAnchorGroups = BTreeMap<(String, PortSide), Vec<SideAnchorEntry>>;

fn side_pref_rank(src_side: PortSide, dst_side: PortSide, direction: LayoutDirection) -> u8 {
    let fwd = match direction {
        LayoutDirection::LeftToRight => match (src_side, dst_side) {
            (PortSide::Right, PortSide::Left) => 0,
            (PortSide::Left, PortSide::Right) => 1,
            (PortSide::Bottom, PortSide::Top) => 2,
            (PortSide::Top, PortSide::Bottom) => 3,
            _ => 4,
        },
        LayoutDirection::TopToBottom => match (src_side, dst_side) {
            (PortSide::Bottom, PortSide::Top) => 0,
            (PortSide::Top, PortSide::Bottom) => 1,
            (PortSide::Right, PortSide::Left) => 2,
            (PortSide::Left, PortSide::Right) => 3,
            _ => 4,
        },
    };
    fwd * 16 + (src_side as u8) * 4 + (dst_side as u8)
}

fn aligned_band_pair(
    src_rect: Rect2,
    dst_rect: Rect2,
    src_side: PortSide,
    dst_side: PortSide,
    pinned_src: Option<(Point2, Point2)>,
    pinned_dst: Option<(Point2, Point2)>,
) -> Option<(Option<f32>, Option<f32>)> {
    let horizontal_opp = matches!(
        (src_side, dst_side),
        (PortSide::Right, PortSide::Left) | (PortSide::Left, PortSide::Right)
    );
    let vertical_opp = matches!(
        (src_side, dst_side),
        (PortSide::Bottom, PortSide::Top) | (PortSide::Top, PortSide::Bottom)
    );
    if !horizontal_opp && !vertical_opp {
        return Some((None, None));
    }

    let (src_lo, src_span, dst_lo, dst_span) = if horizontal_opp {
        (src_rect.y, src_rect.h, dst_rect.y, dst_rect.h)
    } else {
        (src_rect.x, src_rect.w, dst_rect.x, dst_rect.w)
    };
    let s_min = src_lo + src_span * 0.15;
    let s_max = src_lo + src_span * 0.85;
    let d_min = dst_lo + dst_span * 0.15;
    let d_max = dst_lo + dst_span * 0.85;

    match (pinned_src, pinned_dst) {
        (Some((sa, _)), Some((da, _))) => {
            let diff = if horizontal_opp {
                (sa.y - da.y).abs()
            } else {
                (sa.x - da.x).abs()
            };
            if diff < 0.75 {
                Some((None, None))
            } else {
                None
            }
        }
        (Some((sa, _)), None) => {
            let c = if horizontal_opp { sa.y } else { sa.x };
            if c >= d_min && c <= d_max && dst_span > 1e-3 {
                Some((None, Some(((c - dst_lo) / dst_span).clamp(0.15, 0.85))))
            } else {
                None
            }
        }
        (None, Some((da, _))) => {
            let c = if horizontal_opp { da.y } else { da.x };
            if c >= s_min && c <= s_max && src_span > 1e-3 {
                Some((Some(((c - src_lo) / src_span).clamp(0.15, 0.85)), None))
            } else {
                None
            }
        }
        (None, None) => {
            let lo = s_min.max(d_min);
            let hi = s_max.min(d_max);
            if lo <= hi && src_span > 1e-3 && dst_span > 1e-3 {
                let c = (lo + hi) * 0.5;
                Some((
                    Some(((c - src_lo) / src_span).clamp(0.15, 0.85)),
                    Some(((c - dst_lo) / dst_span).clamp(0.15, 0.85)),
                ))
            } else {
                None
            }
        }
    }
}

fn facing_side_candidates(
    src_rect: Rect2,
    dst_rect: Rect2,
    fixed_src: Option<PortSide>,
    fixed_dst: Option<PortSide>,
    direction: LayoutDirection,
) -> Vec<(PortSide, PortSide)> {
    let dx = (dst_rect.x + dst_rect.w * 0.5) - (src_rect.x + src_rect.w * 0.5);
    let dy = (dst_rect.y + dst_rect.h * 0.5) - (src_rect.y + src_rect.h * 0.5);
    let h_src = if dx >= 0.0 {
        PortSide::Right
    } else {
        PortSide::Left
    };
    let h_dst = if dx >= 0.0 {
        PortSide::Left
    } else {
        PortSide::Right
    };
    let v_src = if dy >= 0.0 {
        PortSide::Bottom
    } else {
        PortSide::Top
    };
    let v_dst = if dy >= 0.0 {
        PortSide::Top
    } else {
        PortSide::Bottom
    };
    let raw = [
        (h_src, h_dst),
        (v_src, v_dst),
        (h_src, v_dst),
        (v_src, h_dst),
    ];
    let mut out = Vec::with_capacity(4);
    for (ss, ds) in raw {
        if fixed_src.is_some_and(|f| f != ss) || fixed_dst.is_some_and(|f| f != ds) {
            continue;
        }
        if !out.contains(&(ss, ds)) {
            out.push((ss, ds));
        }
    }
    if out.is_empty() {
        let (fs, fd) = choose_facing_sides(src_rect, dst_rect, direction);
        out.push((fixed_src.unwrap_or(fs), fixed_dst.unwrap_or(fd)));
    }
    out
}

#[derive(Clone, Copy)]
struct AnchorSelection {
    src_side: PortSide,
    dst_side: PortSide,
    src_t: Option<f32>,
    dst_t: Option<f32>,
    src_pair: (Point2, Point2),
    dst_pair: (Point2, Point2),
}

fn select_min_bend_sides(
    src_rect: Rect2,
    dst_rect: Rect2,
    custom_src: Option<(PortSide, Point2, Point2)>,
    custom_dst: Option<(PortSide, Point2, Point2)>,
    edge_obstacles: &[Rect2],
    global_bounds: Rect2,
    direction: LayoutDirection,
) -> AnchorSelection {
    const ALL_SIDES: [PortSide; 4] = [
        PortSide::Top,
        PortSide::Right,
        PortSide::Bottom,
        PortSide::Left,
    ];
    let src_fixed = custom_src.map(|(s, _, _)| [s]);
    let dst_fixed = custom_dst.map(|(s, _, _)| [s]);
    let src_sides: &[PortSide] = src_fixed.as_ref().map_or(&ALL_SIDES, |a| a.as_slice());
    let dst_sides: &[PortSide] = dst_fixed.as_ref().map_or(&ALL_SIDES, |a| a.as_slice());
    let pinned_src = custom_src.map(|(_, a, n)| (a, n));
    let pinned_dst = custom_dst.map(|(_, a, n)| (a, n));

    let mut best: Option<((usize, i64, u8), AnchorSelection)> = None;
    for &ss in src_sides {
        for &ds in dst_sides {
            let Some((st, dt)) =
                aligned_band_pair(src_rect, dst_rect, ss, ds, pinned_src, pinned_dst)
            else {
                continue;
            };
            let sp = pinned_src
                .unwrap_or_else(|| side_anchor_and_normal(src_rect, ss, st.unwrap_or(0.5)));
            let dp = pinned_dst
                .unwrap_or_else(|| side_anchor_and_normal(dst_rect, ds, dt.unwrap_or(0.5)));
            if let Some(pts) =
                crate::routing::try_direct_orthogonal(sp.0, sp.1, dp.0, dp.1, edge_obstacles, 1.0)
            {
                let score = (
                    crate::routing::count_direction_breaks(&pts),
                    (crate::routing::polyline_manhattan_len(&pts) * 10.0).round() as i64,
                    side_pref_rank(ss, ds, direction),
                );
                if best.is_none_or(|(bs, _)| score < bs) {
                    best = Some((
                        score,
                        AnchorSelection {
                            src_side: ss,
                            dst_side: ds,
                            src_t: st,
                            dst_t: dt,
                            src_pair: sp,
                            dst_pair: dp,
                        },
                    ));
                }
            }
        }
    }
    if let Some((_, sel)) = best {
        return sel;
    }

    // Fast O(obstacles) 2-bend Z-shape pass over facing candidates before any A* call.
    let candidates = facing_side_candidates(
        src_rect,
        dst_rect,
        custom_src.map(|(s, _, _)| s),
        custom_dst.map(|(s, _, _)| s),
        direction,
    );
    let mut best_z: Option<((i64, u8), AnchorSelection)> = None;
    for &(ss, ds) in &candidates {
        let sp = pinned_src.unwrap_or_else(|| side_anchor_and_normal(src_rect, ss, 0.5));
        let dp = pinned_dst.unwrap_or_else(|| side_anchor_and_normal(dst_rect, ds, 0.5));
        if let Some(pts) =
            crate::routing::try_two_bend_z_orthogonal(sp.0, sp.1, dp.0, dp.1, edge_obstacles, 1.0)
        {
            let score = (
                (crate::routing::polyline_manhattan_len(&pts) * 10.0).round() as i64,
                side_pref_rank(ss, ds, direction),
            );
            if best_z.is_none_or(|(bs, _)| score < bs) {
                best_z = Some((
                    score,
                    AnchorSelection {
                        src_side: ss,
                        dst_side: ds,
                        src_t: None,
                        dst_t: None,
                        src_pair: sp,
                        dst_pair: dp,
                    },
                ));
            }
        }
    }
    if let Some((_, sel)) = best_z {
        return sel;
    }

    // Fallback A* pass only for small obstacle sets (at most 2 facing candidates).
    if edge_obstacles.len() <= 48 {
        let mut best_fb: Option<((usize, i64, u8), AnchorSelection)> = None;
        for &(ss, ds) in candidates.iter().take(2) {
            let sp = pinned_src.unwrap_or_else(|| side_anchor_and_normal(src_rect, ss, 0.5));
            let dp = pinned_dst.unwrap_or_else(|| side_anchor_and_normal(dst_rect, ds, 0.5));
            let pts = crate::routing::route_orthogonal_astar(
                sp.0,
                sp.1,
                dp.0,
                dp.1,
                edge_obstacles,
                global_bounds,
                0.0,
            );
            let score = (
                crate::routing::count_direction_breaks(&pts),
                (crate::routing::polyline_manhattan_len(&pts) * 10.0).round() as i64,
                side_pref_rank(ss, ds, direction),
            );
            if best_fb.is_none_or(|(bs, _)| score < bs) {
                best_fb = Some((
                    score,
                    AnchorSelection {
                        src_side: ss,
                        dst_side: ds,
                        src_t: None,
                        dst_t: None,
                        src_pair: sp,
                        dst_pair: dp,
                    },
                ));
            }
        }
        if let Some((_, sel)) = best_fb {
            return sel;
        }
    }

    let (ss, ds) = choose_facing_sides(src_rect, dst_rect, direction);
    let ss = custom_src.map_or(ss, |(s, _, _)| s);
    let ds = custom_dst.map_or(ds, |(s, _, _)| s);
    AnchorSelection {
        src_side: ss,
        dst_side: ds,
        src_t: None,
        dst_t: None,
        src_pair: pinned_src.unwrap_or_else(|| side_anchor_and_normal(src_rect, ss, 0.5)),
        dst_pair: pinned_dst.unwrap_or_else(|| side_anchor_and_normal(dst_rect, ds, 0.5)),
    }
}

/// Resolves anchor points and outward normals for all edges simultaneously, choosing border
/// sides that minimize direction breaks (0-bend straight, then 1-bend L-turn, then min-bend A*),
/// and distributing multiple edges on the same side along `15%..85%` sorted by opposite coord.
pub(crate) struct EdgeAnchorCtx<'a> {
    pub edges: &'a [LayoutEdgeSpec],
    pub edge_keys: &'a [(String, String)],
    pub canonical_edge_keys: &'a [String],
    pub positioned_nodes: &'a BTreeMap<String, PositionedNode>,
    pub obstacles: &'a [(&'a str, Rect2)],
    pub global_bounds: Rect2,
    pub direction: LayoutDirection,
    pub edge_anchors: &'a BTreeMap<String, crate::overrides::EdgeAnchorOverride>,
}

pub(crate) fn resolve_all_edge_anchors(
    ctx: &EdgeAnchorCtx<'_>,
) -> Vec<((Point2, Point2), (Point2, Point2))> {
    let EdgeAnchorCtx {
        edges,
        edge_keys,
        canonical_edge_keys,
        positioned_nodes,
        obstacles,
        global_bounds,
        direction,
        edge_anchors,
    } = *ctx;
    let mut anchors: Vec<((Point2, Point2), (Point2, Point2))> = Vec::with_capacity(edges.len());
    let mut groups: SideAnchorGroups = BTreeMap::new();
    let mut edge_obstacles: Vec<Rect2> = Vec::with_capacity(obstacles.len());

    for (idx, (edge, (src_k, dst_k))) in edges.iter().zip(edge_keys.iter()).enumerate() {
        let (Some(src_node), Some(dst_node)) =
            (positioned_nodes.get(src_k), positioned_nodes.get(dst_k))
        else {
            anchors.push((
                (Point2 { x: 0.0, y: 0.0 }, Point2 { x: 1.0, y: 0.0 }),
                (Point2 { x: 0.0, y: 0.0 }, Point2 { x: -1.0, y: 0.0 }),
            ));
            continue;
        };

        let canon_key = canonical_edge_keys
            .get(idx)
            .map(String::as_str)
            .unwrap_or(edge.id.as_str());
        let anchor_ov = edge_anchors.get(canon_key);

        let mut custom_src = edge
            .source_port
            .as_deref()
            .and_then(|name| src_node.ports.iter().find(|p| p.name == name))
            .map(|p| (p.side, p.anchor, p.normal));
        if custom_src.is_none() {
            if let Some(pl) = anchor_ov.and_then(|a| a.source) {
                let (_, anchor, normal) =
                    side_anchor_and_normal_clamped(src_node.rect, pl.side, pl.offset, 0.05, 0.95);
                custom_src = Some((pl.side, anchor, normal));
            }
        }
        let mut custom_dst = edge
            .target_port
            .as_deref()
            .and_then(|name| dst_node.ports.iter().find(|p| p.name == name))
            .map(|p| (p.side, p.anchor, p.normal));
        if custom_dst.is_none() {
            if let Some(pl) = anchor_ov.and_then(|a| a.target) {
                let (_, anchor, normal) =
                    side_anchor_and_normal_clamped(dst_node.rect, pl.side, pl.offset, 0.05, 0.95);
                custom_dst = Some((pl.side, anchor, normal));
            }
        }

        let enclosed = src_k == dst_k
            || is_ancestor_str(src_k, dst_k)
            || is_ancestor_str(dst_k, src_k)
            || rect_contains_rect(src_node.rect, dst_node.rect)
            || rect_contains_rect(dst_node.rect, src_node.rect);

        if enclosed {
            let (mut s_pair, mut d_pair) = resolve_edge_anchors(
                src_node,
                edge.source_port.as_deref(),
                dst_node,
                edge.target_port.as_deref(),
                direction,
            );
            if let Some((_, a, n)) = custom_src {
                s_pair = (a, n);
            }
            if let Some((_, a, n)) = custom_dst {
                d_pair = (a, n);
            }
            anchors.push((s_pair, d_pair));
            continue;
        }

        edge_obstacles.clear();
        for &(okey, orect) in obstacles {
            let excluded = is_ancestor_str(okey, src_k)
                || is_ancestor_str(okey, dst_k)
                || (okey != src_k.as_str() && rect_contains_rect(orect, src_node.rect))
                || (okey != dst_k.as_str() && rect_contains_rect(orect, dst_node.rect));
            if !excluded {
                edge_obstacles.push(orect);
            }
        }

        let sel = select_min_bend_sides(
            src_node.rect,
            dst_node.rect,
            custom_src,
            custom_dst,
            &edge_obstacles,
            global_bounds,
            direction,
        );
        let src_cx = src_node.rect.x + src_node.rect.w * 0.5;
        let src_cy = src_node.rect.y + src_node.rect.h * 0.5;
        let dst_cx = dst_node.rect.x + dst_node.rect.w * 0.5;
        let dst_cy = dst_node.rect.y + dst_node.rect.h * 0.5;

        if custom_src.is_none() {
            let opp = match sel.src_side {
                PortSide::Top | PortSide::Bottom => dst_cx,
                PortSide::Left | PortSide::Right => dst_cy,
            };
            groups
                .entry((src_k.clone(), sel.src_side))
                .or_default()
                .push(SideAnchorEntry {
                    edge_idx: idx,
                    is_src: true,
                    opp_coord: opp,
                    aligned_t: sel.src_t,
                });
        }
        if custom_dst.is_none() {
            let opp = match sel.dst_side {
                PortSide::Top | PortSide::Bottom => src_cx,
                PortSide::Left | PortSide::Right => src_cy,
            };
            groups
                .entry((dst_k.clone(), sel.dst_side))
                .or_default()
                .push(SideAnchorEntry {
                    edge_idx: idx,
                    is_src: false,
                    opp_coord: opp,
                    aligned_t: sel.dst_t,
                });
        }

        anchors.push((sel.src_pair, sel.dst_pair));
    }

    for ((node_key, side), mut list) in groups {
        let Some(node) = positioned_nodes.get(&node_key) else {
            continue;
        };
        list.sort_by(|a, b| {
            a.opp_coord
                .total_cmp(&b.opp_coord)
                .then_with(|| a.edge_idx.cmp(&b.edge_idx))
        });
        let count = list.len();
        for (i, entry) in list.into_iter().enumerate() {
            let t = if count == 1 {
                entry.aligned_t.unwrap_or(0.5)
            } else {
                0.15 + 0.70 * (i as f32 / (count - 1) as f32)
            };
            let pair = side_anchor_and_normal(node.rect, side, t);
            if entry.is_src {
                anchors[entry.edge_idx].0 = pair;
            } else {
                anchors[entry.edge_idx].1 = pair;
            }
        }
    }

    anchors
}
