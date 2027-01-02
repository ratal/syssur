use super::side_selection::{
    is_ancestor_str, rect_contains_rect, select_min_bend_sides, side_anchor_and_normal,
};
use super::{side_anchor_and_normal_clamped, EdgeAnchorCtx};
use crate::types::{LayoutDirection, Point2, PortSide, PositionedNode, Rect2};
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
struct SideAnchorEntry {
    edge_idx: usize,
    is_src: bool,
    opp_coord: f32,
    aligned_t: Option<f32>,
}

type SideAnchorGroups = BTreeMap<(String, PortSide), Vec<SideAnchorEntry>>;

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
