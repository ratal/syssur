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

pub(crate) fn pin_ports_on_border(
    node_key: &str,
    shape: NodeShape,
    specs: &[LayoutPortSpec],
    rect: Rect2,
    edge_bias: &PortEdgeBiasMap,
    direction: LayoutDirection,
    port_overrides: &BTreeMap<(String, String), PortPlacement>,
) -> Vec<PositionedPort> {
    let mut sorted = specs.to_vec();
    sorted.sort_by(|a, b| a.span.cmp(&b.span).then_with(|| a.name.cmp(&b.name)));

    let has_overrides = !port_overrides.is_empty();
    let mut fixed_ports: Vec<(LayoutPortSpec, PortPlacement)> = Vec::new();
    let mut auto_top = Vec::new();
    let mut auto_right = Vec::new();
    let mut auto_bottom = Vec::new();
    let mut auto_left = Vec::new();
    let mut inout_idx = 0usize;

    for p in sorted {
        if has_overrides {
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
        }

        let (sum_dx, sum_dy, conn_count) = edge_bias
            .get(&(node_key.to_string(), p.name.clone()))
            .copied()
            .unwrap_or((0.0, 0.0, 0));

        let side = if shape == NodeShape::ActionBox {
            match p.direction.effective_direction(p.is_conjugated) {
                PortDirection::In => PortSide::Left,
                PortDirection::Out => PortSide::Right,
                PortDirection::InOut => {
                    let s = if inout_idx.is_multiple_of(2) {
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
                    let s = if inout_idx.is_multiple_of(2) {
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

    let mut out = Vec::with_capacity(specs.len());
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
pub(crate) fn resolve_all_edge_anchors(
    edges: &[LayoutEdgeSpec],
    edge_keys: &[(String, String)],
    positioned_nodes: &BTreeMap<String, PositionedNode>,
    obstacles: &[(&str, Rect2)],
    global_bounds: Rect2,
    direction: LayoutDirection,
) -> Vec<((Point2, Point2), (Point2, Point2))> {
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

        let custom_src = edge
            .source_port
            .as_deref()
            .and_then(|name| src_node.ports.iter().find(|p| p.name == name))
            .map(|p| (p.side, p.anchor, p.normal));
        let custom_dst = edge
            .target_port
            .as_deref()
            .and_then(|name| dst_node.ports.iter().find(|p| p.name == name))
            .map(|p| (p.side, p.anchor, p.normal));

        let enclosed = src_k == dst_k
            || is_ancestor_str(src_k, dst_k)
            || is_ancestor_str(dst_k, src_k)
            || rect_contains_rect(src_node.rect, dst_node.rect)
            || rect_contains_rect(dst_node.rect, src_node.rect);

        if enclosed {
            anchors.push(resolve_edge_anchors(
                src_node,
                edge.source_port.as_deref(),
                dst_node,
                edge.target_port.as_deref(),
                direction,
            ));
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
