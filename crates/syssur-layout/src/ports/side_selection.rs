use crate::types::{LayoutDirection, Point2, PortSide, Rect2};

pub(super) fn rect_contains_rect(outer: Rect2, inner: Rect2) -> bool {
    inner.x >= outer.x - 0.5
        && inner.y >= outer.y - 0.5
        && inner.x + inner.w <= outer.x + outer.w + 0.5
        && inner.y + inner.h <= outer.y + outer.h + 0.5
}

pub(super) fn is_ancestor_str(ancestor: &str, descendant: &str) -> bool {
    descendant.len() > ancestor.len()
        && descendant.starts_with(ancestor)
        && descendant.as_bytes()[ancestor.len()] == b'/'
}

pub(super) fn side_anchor_and_normal(rect: Rect2, side: PortSide, t: f32) -> (Point2, Point2) {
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
pub(super) struct AnchorSelection {
    pub(super) src_side: PortSide,
    pub(super) dst_side: PortSide,
    pub(super) src_t: Option<f32>,
    pub(super) dst_t: Option<f32>,
    pub(super) src_pair: (Point2, Point2),
    pub(super) dst_pair: (Point2, Point2),
}

pub(super) fn select_min_bend_sides(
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
