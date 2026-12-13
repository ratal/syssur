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

        let side = if shape == NodeShape::ActionBox && direction == LayoutDirection::TopToBottom {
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
