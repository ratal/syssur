use super::side_selection::{is_ancestor_str, rect_contains_rect, select_min_bend_sides};
use super::{
    build_port_edge_bias, default_port_side, enclosed_delegation_side, make_positioned_port,
    pick_winning_port_side, side_anchor_and_normal_clamped, AutoPortEntry, PortEdgeBiasMap,
    PortPinCtx, PortSideVote, PortVotesMap, SidePortBuckets,
};
use crate::types::{LayoutPortSpec, Point2, PortPlacement, PortSide, PositionedNode, Rect2};
use std::collections::BTreeMap;

/// Pins all ports across the diagram by reusing `select_min_bend_sides` to vote on the border
/// side that minimizes direction breaks for every port-referencing edge, falling back to
/// `LayoutDirection`-aware defaults for unconnected ports while honoring user `port_overrides`.
pub(crate) fn pin_all_ports_min_bend(
    ctx: PortPinCtx<'_>,
    positioned_nodes: &mut BTreeMap<String, PositionedNode>,
) {
    let (votes, edge_bias) = collect_port_votes(&ctx, positioned_nodes);
    place_ports(&ctx, positioned_nodes, &votes, &edge_bias);
}

fn collect_port_votes(
    ctx: &PortPinCtx<'_>,
    positioned_nodes: &BTreeMap<String, PositionedNode>,
) -> (PortVotesMap, PortEdgeBiasMap) {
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

    (votes, edge_bias)
}

fn place_ports(
    ctx: &PortPinCtx<'_>,
    positioned_nodes: &mut BTreeMap<String, PositionedNode>,
    votes: &PortVotesMap,
    edge_bias: &PortEdgeBiasMap,
) {
    let has_overrides = !ctx.port_overrides.is_empty();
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
                let avg = (opp_cnt > 0).then_some(opp_sum / opp_cnt as f32);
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
