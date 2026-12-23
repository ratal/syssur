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

mod anchors;
mod pinning;
mod side_selection;

pub(crate) use anchors::resolve_all_edge_anchors;
pub(crate) use pinning::pin_all_ports_min_bend;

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
