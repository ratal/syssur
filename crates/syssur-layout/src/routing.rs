use crate::types::{Point2, Rect2};
use std::cmp::Ordering;
use std::collections::BinaryHeap;

const MAX_ROUTE_OBSTACLES: usize = 48;

fn rect_distance_to_segment_box(rect: Rect2, start: Point2, end: Point2) -> f32 {
    let lo_x = start.x.min(end.x);
    let hi_x = start.x.max(end.x);
    let lo_y = start.y.min(end.y);
    let hi_y = start.y.max(end.y);
    let dx = if rect.x > hi_x {
        rect.x - hi_x
    } else if rect.x + rect.w < lo_x {
        lo_x - (rect.x + rect.w)
    } else {
        0.0
    };
    let dy = if rect.y > hi_y {
        rect.y - hi_y
    } else if rect.y + rect.h < lo_y {
        lo_y - (rect.y + rect.h)
    } else {
        0.0
    };
    dx * dx + dy * dy
}

pub(crate) fn select_route_obstacles(
    start: Point2,
    end: Point2,
    obstacles: &[Rect2],
) -> Vec<Rect2> {
    if obstacles.len() <= MAX_ROUTE_OBSTACLES {
        return obstacles.to_vec();
    }
    let mut ranked: Vec<(u32, usize, Rect2)> = obstacles
        .iter()
        .copied()
        .enumerate()
        .map(|(index, rect)| {
            (
                rect_distance_to_segment_box(rect, start, end).to_bits(),
                index,
                rect,
            )
        })
        .collect();
    ranked.sort_by_key(|(distance, index, _)| (*distance, *index));
    ranked.truncate(MAX_ROUTE_OBSTACLES);
    ranked.into_iter().map(|(_, _, rect)| rect).collect()
}

pub(crate) fn is_ancestor_key(ancestor: &str, descendant: &str) -> bool {
    descendant.len() > ancestor.len()
        && descendant.starts_with(ancestor)
        && descendant.as_bytes()[ancestor.len()] == b'/'
}

pub(crate) fn segment_intersects_rect(a: Point2, b: Point2, rect: Rect2, pad: f32) -> bool {
    let seg_min_x = a.x.min(b.x);
    let seg_max_x = a.x.max(b.x);
    let seg_min_y = a.y.min(b.y);
    let seg_max_y = a.y.max(b.y);
    let rx0 = rect.x - pad;
    let ry0 = rect.y - pad;
    let rx1 = rect.x + rect.w + pad;
    let ry1 = rect.y + rect.h + pad;
    seg_max_x >= rx0 && seg_min_x <= rx1 && seg_max_y >= ry0 && seg_min_y <= ry1
}

pub(crate) fn count_direction_breaks(waypoints: &[Point2]) -> usize {
    waypoints.len().saturating_sub(2)
}

pub(crate) fn polyline_manhattan_len(waypoints: &[Point2]) -> f32 {
    waypoints
        .windows(2)
        .map(|s| (s[1].x - s[0].x).abs() + (s[1].y - s[0].y).abs())
        .sum()
}

pub(crate) fn try_direct_orthogonal(
    start: Point2,
    start_dir: Point2,
    end: Point2,
    end_dir: Point2,
    obstacles: &[Rect2],
    pad: f32,
) -> Option<Vec<Point2>> {
    let s_in = Point2 {
        x: start.x + start_dir.x * 2.0,
        y: start.y + start_dir.y * 2.0,
    };
    let e_in = Point2 {
        x: end.x + end_dir.x * 2.0,
        y: end.y + end_dir.y * 2.0,
    };
    let seg_clear = |a: Point2, b: Point2| -> bool {
        !obstacles
            .iter()
            .any(|&r| segment_intersects_rect(a, b, r, pad))
    };

    // 0-bend straight horizontal
    if start_dir.x.abs() > 0.5
        && end_dir.x.abs() > 0.5
        && (start.y - end.y).abs() < 0.75
        && (end.x - start.x) * start_dir.x >= 4.0
        && (start.x - end.x) * end_dir.x >= 4.0
        && seg_clear(s_in, e_in)
    {
        return Some(vec![start, end]);
    }
    // 0-bend straight vertical
    if start_dir.y.abs() > 0.5
        && end_dir.y.abs() > 0.5
        && (start.x - end.x).abs() < 0.75
        && (end.y - start.y) * start_dir.y >= 4.0
        && (start.y - end.y) * end_dir.y >= 4.0
        && seg_clear(s_in, e_in)
    {
        return Some(vec![start, end]);
    }
    // 1-bend L-turn: horizontal then vertical
    if start_dir.x.abs() > 0.5 && end_dir.y.abs() > 0.5 {
        let corner = Point2 {
            x: end.x,
            y: start.y,
        };
        if (corner.x - start.x) * start_dir.x >= 4.0
            && (corner.y - end.y) * end_dir.y >= 4.0
            && seg_clear(s_in, corner)
            && seg_clear(corner, e_in)
        {
            return Some(vec![start, corner, end]);
        }
    }
    // 1-bend L-turn: vertical then horizontal
    if start_dir.y.abs() > 0.5 && end_dir.x.abs() > 0.5 {
        let corner = Point2 {
            x: start.x,
            y: end.y,
        };
        if (corner.y - start.y) * start_dir.y >= 4.0
            && (corner.x - end.x) * end_dir.x >= 4.0
            && seg_clear(s_in, corner)
            && seg_clear(corner, e_in)
        {
            return Some(vec![start, corner, end]);
        }
    }
    None
}

pub(crate) fn try_two_bend_z_orthogonal(
    start: Point2,
    start_dir: Point2,
    end: Point2,
    end_dir: Point2,
    obstacles: &[Rect2],
    pad: f32,
) -> Option<Vec<Point2>> {
    let s_in = Point2 {
        x: start.x + start_dir.x * 2.0,
        y: start.y + start_dir.y * 2.0,
    };
    let e_in = Point2 {
        x: end.x + end_dir.x * 2.0,
        y: end.y + end_dir.y * 2.0,
    };
    let seg_clear = |a: Point2, b: Point2| -> bool {
        !obstacles
            .iter()
            .any(|&r| segment_intersects_rect(a, b, r, pad))
    };

    // Horizontal -> Vertical -> Horizontal
    if start_dir.x.abs() > 0.5
        && end_dir.x.abs() > 0.5
        && (end.x - start.x) * start_dir.x >= 8.0
        && (start.x - end.x) * end_dir.x >= 8.0
    {
        let mid_x = (start.x + end.x) * 0.5;
        let c1 = Point2 {
            x: mid_x,
            y: start.y,
        };
        let c2 = Point2 { x: mid_x, y: end.y };
        if seg_clear(s_in, c1) && seg_clear(c1, c2) && seg_clear(c2, e_in) {
            return Some(vec![start, c1, c2, end]);
        }
    }

    // Vertical -> Horizontal -> Vertical
    if start_dir.y.abs() > 0.5
        && end_dir.y.abs() > 0.5
        && (end.y - start.y) * start_dir.y >= 8.0
        && (start.y - end.y) * end_dir.y >= 8.0
    {
        let mid_y = (start.y + end.y) * 0.5;
        let c1 = Point2 {
            x: start.x,
            y: mid_y,
        };
        let c2 = Point2 { x: end.x, y: mid_y };
        if seg_clear(s_in, c1) && seg_clear(c1, c2) && seg_clear(c2, e_in) {
            return Some(vec![start, c1, c2, end]);
        }
    }

    None
}

/// Orthogonal A* over visibility-grid channels built from obstacle margins + port coordinates.
pub(crate) fn route_orthogonal_astar(
    start: Point2,
    start_dir: Point2,
    end: Point2,
    end_dir: Point2,
    active_obstacles: &[Rect2],
    global_bounds: Rect2,
    lane_offset: f32,
) -> Vec<Point2> {
    if let Some(direct) =
        try_direct_orthogonal(start, start_dir, end, end_dir, active_obstacles, 1.0)
    {
        return simplify_orthogonal(direct);
    }

    let pick_stub = |anchor: Point2, dir: Point2| -> Point2 {
        for stub in [18.0, 12.0, 6.0] {
            let cand = Point2 {
                x: anchor.x + dir.x * stub,
                y: anchor.y + dir.y * stub,
            };
            let inside = active_obstacles
                .iter()
                .any(|r| r.contains_padded(cand, 2.0));
            if !inside {
                return cand;
            }
        }
        Point2 {
            x: anchor.x + dir.x * 16.0,
            y: anchor.y + dir.y * 16.0,
        }
    };

    let p_start = pick_stub(start, start_dir);
    let p_end = pick_stub(end, end_dir);

    let mut xs = Vec::with_capacity(active_obstacles.len() * 2 + 7);
    xs.extend_from_slice(&[
        start.x,
        p_start.x,
        p_end.x,
        end.x,
        (p_start.x + p_end.x) * 0.5 + lane_offset,
    ]);
    let mut ys = Vec::with_capacity(active_obstacles.len() * 2 + 7);
    ys.extend_from_slice(&[
        start.y,
        p_start.y,
        p_end.y,
        end.y,
        (p_start.y + p_end.y) * 0.5 + lane_offset,
    ]);

    if global_bounds.w > 0.0 && global_bounds.h > 0.0 {
        xs.push(global_bounds.x - 36.0);
        xs.push(global_bounds.x + global_bounds.w + 36.0);
        ys.push(global_bounds.y - 36.0);
        ys.push(global_bounds.y + global_bounds.h + 36.0);
    }

    let margin = 16.0;
    for rect in active_obstacles {
        xs.push(rect.x - margin);
        xs.push(rect.x + rect.w + margin);
        ys.push(rect.y - margin);
        ys.push(rect.y + rect.h + margin);
    }

    xs.sort_by(|a, b| a.total_cmp(b));
    xs.dedup_by(|a, b| (*a - *b).abs() < 0.5);
    ys.sort_by(|a, b| a.total_cmp(b));
    ys.dedup_by(|a, b| (*a - *b).abs() < 0.5);

    let start_idx = nearest_grid_idx(&xs, &ys, p_start);
    let end_idx = nearest_grid_idx(&xs, &ys, p_end);

    for pad in [5.0, 1.5, 0.0] {
        if let Some(grid_path) = astar_grid(&xs, &ys, start_idx, end_idx, active_obstacles, pad) {
            let mut pts = Vec::with_capacity(grid_path.len() + 2);
            pts.push(start);
            for (ix, iy) in grid_path {
                pts.push(Point2 {
                    x: xs[ix],
                    y: ys[iy],
                });
            }
            pts.push(end);
            return simplify_orthogonal(pts);
        }
    }

    let mid_x = (p_start.x + p_end.x) * 0.5;
    simplify_orthogonal(vec![
        start,
        p_start,
        Point2 {
            x: mid_x,
            y: p_start.y,
        },
        Point2 {
            x: mid_x,
            y: p_end.y,
        },
        p_end,
        end,
    ])
}

fn nearest_axis_idx(coords: &[f32], target: f32) -> usize {
    if coords.is_empty() {
        return 0;
    }
    let hi = coords.partition_point(|&c| c < target);
    if hi == 0 {
        0
    } else if hi >= coords.len() {
        coords.len() - 1
    } else if (coords[hi - 1] - target).abs() <= (coords[hi] - target).abs() {
        hi - 1
    } else {
        hi
    }
}

fn nearest_grid_idx(xs: &[f32], ys: &[f32], target: Point2) -> (usize, usize) {
    (
        nearest_axis_idx(xs, target.x),
        nearest_axis_idx(ys, target.y),
    )
}

#[derive(Copy, Clone, PartialEq)]
struct GridState {
    cost: f32,
    g: f32,
    pos: (usize, usize),
}

impl Eq for GridState {}

impl Ord for GridState {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .cost
            .total_cmp(&self.cost)
            .then_with(|| self.pos.cmp(&other.pos))
    }
}

impl PartialOrd for GridState {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn astar_grid(
    xs: &[f32],
    ys: &[f32],
    start: (usize, usize),
    goal: (usize, usize),
    active_obstacles: &[Rect2],
    pad: f32,
) -> Option<Vec<(usize, usize)>> {
    let nx = xs.len();
    let ny = ys.len();
    let total = nx * ny;
    let mut dist = vec![f32::MAX; total];
    let mut came_from = vec![u32::MAX; total];
    let mut heap = BinaryHeap::new();

    let start_flat = start.0 * ny + start.1;
    dist[start_flat] = 0.0;
    heap.push(GridState {
        cost: 0.0,
        g: 0.0,
        pos: start,
    });

    while let Some(GridState { g, pos, .. }) = heap.pop() {
        let pos_flat = pos.0 * ny + pos.1;
        if pos == goal {
            let mut path = vec![goal];
            let mut cur_flat = pos_flat;
            while came_from[cur_flat] != u32::MAX {
                let prev_flat = came_from[cur_flat] as usize;
                path.push((prev_flat / ny, prev_flat % ny));
                cur_flat = prev_flat;
            }
            path.reverse();
            return Some(path);
        }

        if g > dist[pos_flat] {
            continue;
        }
        let cur_g = g;
        let (ix, iy) = pos;
        let mut neighbors = [(0usize, 0usize); 4];
        let mut n_count = 0usize;
        if ix > 0 {
            neighbors[n_count] = (ix - 1, iy);
            n_count += 1;
        }
        if ix + 1 < nx {
            neighbors[n_count] = (ix + 1, iy);
            n_count += 1;
        }
        if iy > 0 {
            neighbors[n_count] = (ix, iy - 1);
            n_count += 1;
        }
        if iy + 1 < ny {
            neighbors[n_count] = (ix, iy + 1);
            n_count += 1;
        }

        let prev_pos = (came_from[pos_flat] != u32::MAX).then(|| {
            let pf = came_from[pos_flat] as usize;
            (pf / ny, pf % ny)
        });

        for &next in &neighbors[..n_count] {
            let a = Point2 {
                x: xs[ix],
                y: ys[iy],
            };
            let b = Point2 {
                x: xs[next.0],
                y: ys[next.1],
            };
            let blocked = active_obstacles
                .iter()
                .any(|&r| segment_intersects_rect(a, b, r, pad));
            if blocked {
                continue;
            }

            let step = (a.x - b.x).abs() + (a.y - b.y).abs();
            let turn_penalty = if let Some(prev) = prev_pos {
                let same_axis =
                    (prev.0 == pos.0 && pos.0 == next.0) || (prev.1 == pos.1 && pos.1 == next.1);
                if same_axis {
                    0.0
                } else {
                    40.0
                }
            } else {
                0.0
            };
            let next_g = cur_g + step + turn_penalty;
            let next_flat = next.0 * ny + next.1;
            if next_g < dist[next_flat] {
                dist[next_flat] = next_g;
                came_from[next_flat] = pos_flat as u32;
                let h = (xs[next.0] - xs[goal.0]).abs() + (ys[next.1] - ys[goal.1]).abs();
                heap.push(GridState {
                    cost: next_g + h,
                    g: next_g,
                    pos: next,
                });
            }
        }
    }
    None
}

pub fn simplify_orthogonal_waypoints(points: Vec<Point2>) -> Vec<Point2> {
    if points.len() <= 2 {
        return points;
    }
    let mut out: Vec<Point2> = Vec::with_capacity(points.len());
    for p in points {
        if let Some(last) = out.last() {
            if (last.x - p.x).abs() < 0.01 && (last.y - p.y).abs() < 0.01 {
                continue;
            }
        }
        out.push(p);
        while out.len() >= 3 {
            let n = out.len();
            let a = out[n - 3];
            let b = out[n - 2];
            let c = out[n - 1];
            let collinear_x = (a.x - b.x).abs() < 0.01 && (b.x - c.x).abs() < 0.01;
            let collinear_y = (a.y - b.y).abs() < 0.01 && (b.y - c.y).abs() < 0.01;
            if collinear_x || collinear_y {
                out.remove(n - 2);
            } else {
                break;
            }
        }
    }
    out
}

pub(crate) fn simplify_orthogonal(points: Vec<Point2>) -> Vec<Point2> {
    simplify_orthogonal_waypoints(points)
}

fn push_orthogonal_target(pts: &mut Vec<Point2>, target: Point2, prefer_horiz: bool) {
    if let Some(&last) = pts.last() {
        let dx = (last.x - target.x).abs();
        let dy = (last.y - target.y).abs();
        if dx > 0.5 && dy > 0.5 {
            let corner = if prefer_horiz {
                Point2 {
                    x: target.x,
                    y: last.y,
                }
            } else {
                Point2 {
                    x: last.x,
                    y: target.y,
                }
            };
            pts.push(corner);
        }
    }
    pts.push(target);
}

pub(crate) fn route_manual_orthogonal(
    start: Point2,
    start_dir: Point2,
    end: Point2,
    end_dir: Point2,
    interior_bends: &[Point2],
) -> Vec<Point2> {
    if interior_bends.is_empty() {
        let mut pts = vec![start];
        push_orthogonal_target(&mut pts, end, start_dir.x.abs() >= start_dir.y.abs());
        return simplify_orthogonal_waypoints(pts);
    }

    let pick_manual_stub = |anchor: Point2, dir: Point2, bend: Point2| -> Point2 {
        let proj = (bend.x - anchor.x) * dir.x + (bend.y - anchor.y) * dir.y;
        let len = if proj > 2.0 { proj.min(14.0) } else { 14.0 };
        Point2 {
            x: anchor.x + dir.x * len,
            y: anchor.y + dir.y * len,
        }
    };
    let p_start = pick_manual_stub(start, start_dir, interior_bends[0]);
    let p_end = pick_manual_stub(end, end_dir, interior_bends[interior_bends.len() - 1]);

    let mut pts = vec![start, p_start];
    let first_horiz = start_dir.x.abs() >= start_dir.y.abs();
    push_orthogonal_target(&mut pts, interior_bends[0], first_horiz);
    for bend in &interior_bends[1..] {
        let last = *pts.last().unwrap_or(&p_start);
        let horiz = (last.x - bend.x).abs() >= (last.y - bend.y).abs();
        push_orthogonal_target(&mut pts, *bend, horiz);
    }
    let end_horiz = end_dir.x.abs() >= end_dir.y.abs();
    push_orthogonal_target(&mut pts, p_end, end_horiz);
    pts.push(end);
    simplify_orthogonal_waypoints(pts)
}

#[derive(Clone, Copy)]
struct OrthoSeg {
    edge_idx: usize,
    seg_idx: usize,
    axis_pos: f32,
    span_min: f32,
    span_max: f32,
}

fn shift_segment_lane_group(
    group: &[OrthoSeg],
    horizontal: bool,
    routed_edges: &mut [crate::types::RoutedEdge],
    obstacles: &[(&str, Rect2)],
) {
    if group.len() < 2 {
        return;
    }
    let first_edge = group[0].edge_idx;
    if group.iter().all(|s| s.edge_idx == first_edge) {
        return;
    }
    let mut sorted = group.to_vec();
    sorted.sort_by_key(|s| (s.edge_idx, s.seg_idx));
    let k = sorted.len();
    let lane_step = 7.0_f32;
    for (i, seg) in sorted.iter().enumerate() {
        let offset = (i as f32 - (k - 1) as f32 * 0.5) * lane_step;
        if offset.abs() < 0.1 {
            continue;
        }
        let wp = &mut routed_edges[seg.edge_idx].waypoints;
        if seg.seg_idx == 0 || seg.seg_idx + 2 >= wp.len() {
            continue;
        }
        let a = wp[seg.seg_idx];
        let b = wp[seg.seg_idx + 1];
        let prev = wp[seg.seg_idx - 1];
        let next = wp[seg.seg_idx + 2];
        if horizontal {
            let prev_vert = (prev.x - a.x).abs() < 1.0;
            let next_vert = (next.x - b.x).abs() < 1.0;
            if !prev_vert || !next_vert {
                continue;
            }
            let na = Point2 {
                x: a.x,
                y: a.y + offset,
            };
            let nb = Point2 {
                x: b.x,
                y: b.y + offset,
            };
            let newly_blocked = obstacles.iter().any(|(_, r)| {
                !segment_intersects_rect(a, b, *r, 0.5) && segment_intersects_rect(na, nb, *r, 1.0)
            });
            if !newly_blocked {
                wp[seg.seg_idx] = na;
                wp[seg.seg_idx + 1] = nb;
            }
        } else {
            let prev_horiz = (prev.y - a.y).abs() < 1.0;
            let next_horiz = (next.y - b.y).abs() < 1.0;
            if !prev_horiz || !next_horiz {
                continue;
            }
            let na = Point2 {
                x: a.x + offset,
                y: a.y,
            };
            let nb = Point2 {
                x: b.x + offset,
                y: b.y,
            };
            let newly_blocked = obstacles.iter().any(|(_, r)| {
                !segment_intersects_rect(a, b, *r, 0.5) && segment_intersects_rect(na, nb, *r, 1.0)
            });
            if !newly_blocked {
                wp[seg.seg_idx] = na;
                wp[seg.seg_idx + 1] = nb;
            }
        }
    }
}

fn cluster_and_separate(
    segs: &[OrthoSeg],
    horizontal: bool,
    routed_edges: &mut [crate::types::RoutedEdge],
    obstacles: &[(&str, Rect2)],
) {
    let mut visited = vec![false; segs.len()];
    let mut group = Vec::new();
    for start in 0..segs.len() {
        if visited[start] {
            continue;
        }
        visited[start] = true;
        group.clear();
        group.push(segs[start]);
        let mut head = 0usize;
        while head < group.len() {
            let cur = group[head];
            head += 1;
            for (j, cand) in segs.iter().enumerate() {
                if visited[j] {
                    continue;
                }
                let axis_close = (cur.axis_pos - cand.axis_pos).abs() < 2.0;
                let overlap = cur.span_max.min(cand.span_max) - cur.span_min.max(cand.span_min);
                if axis_close && overlap > 4.0 {
                    visited[j] = true;
                    group.push(*cand);
                }
            }
        }
        if group.len() > 1 {
            shift_segment_lane_group(&group, horizontal, routed_edges, obstacles);
        }
    }
}

/// Offsets overlapping interior horizontal or vertical segments from different edges into
/// symmetric `7.0 px` parallel lanes whenever obstacle-free, preserving strict orthogonality.
pub(crate) fn separate_overlapping_orthogonal_lanes(
    routed_edges: &mut [crate::types::RoutedEdge],
    manual_flags: &[bool],
    obstacles: &[(&str, Rect2)],
) {
    let mut horiz = Vec::new();
    let mut vert = Vec::new();
    for (edge_idx, edge) in routed_edges.iter().enumerate() {
        if manual_flags.get(edge_idx).copied().unwrap_or(false) {
            continue;
        }
        let len = edge.waypoints.len();
        if len < 4 {
            continue;
        }
        for seg_idx in 1..(len - 2) {
            let a = edge.waypoints[seg_idx];
            let b = edge.waypoints[seg_idx + 1];
            let dx = (b.x - a.x).abs();
            let dy = (b.y - a.y).abs();
            if dy < 1.0 && dx > 4.0 {
                horiz.push(OrthoSeg {
                    edge_idx,
                    seg_idx,
                    axis_pos: (a.y + b.y) * 0.5,
                    span_min: a.x.min(b.x),
                    span_max: a.x.max(b.x),
                });
            } else if dx < 1.0 && dy > 4.0 {
                vert.push(OrthoSeg {
                    edge_idx,
                    seg_idx,
                    axis_pos: (a.x + b.x) * 0.5,
                    span_min: a.y.min(b.y),
                    span_max: a.y.max(b.y),
                });
            }
        }
    }
    cluster_and_separate(&horiz, true, routed_edges, obstacles);
    cluster_and_separate(&vert, false, routed_edges, obstacles);
}

/// Returns sorted interior crossing X coordinates where horizontal segment `a -> b` of `edge_idx`
/// crosses a vertical segment of another routed edge, spaced by at least `2 * radius + 2.0`.
pub fn horizontal_segment_crossings(
    edge_idx: usize,
    a: Point2,
    b: Point2,
    all_edges: &[crate::types::RoutedEdge],
    radius: f32,
) -> Vec<f32> {
    if (a.y - b.y).abs() >= 1.0 || (b.x - a.x).abs() <= radius * 2.0 + 4.0 {
        return Vec::new();
    }
    let hy = (a.y + b.y) * 0.5;
    let min_x = a.x.min(b.x) + radius + 1.5;
    let max_x = a.x.max(b.x) - radius - 1.5;
    let mut xs = Vec::new();
    for (other_idx, other) in all_edges.iter().enumerate() {
        if other_idx == edge_idx {
            continue;
        }
        for seg in other.waypoints.windows(2) {
            let (c, d) = (seg[0], seg[1]);
            if (c.x - d.x).abs() >= 1.0 {
                continue;
            }
            let vx = (c.x + d.x) * 0.5;
            let vy_min = c.y.min(d.y);
            let vy_max = c.y.max(d.y);
            if vx >= min_x && vx <= max_x && hy > vy_min + 1.5 && hy < vy_max - 1.5 {
                xs.push(vx);
            }
        }
    }
    xs.sort_by(|u, v| u.total_cmp(v));
    let min_gap = radius * 2.0 + 2.0;
    let mut filtered: Vec<f32> = Vec::with_capacity(xs.len());
    for x in xs {
        if filtered
            .last()
            .is_none_or(|prev| (x - *prev).abs() >= min_gap)
        {
            filtered.push(x);
        }
    }
    filtered
}
