use crate::types::{Point2, Rect2};
use std::cmp::Ordering;
use std::collections::BinaryHeap;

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
                let same_axis = (prev.0 == pos.0 && pos.0 == next.0)
                    || (prev.1 == pos.1 && pos.1 == next.1);
                if same_axis {
                    0.0
                } else {
                    12.0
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
    let p_end = pick_manual_stub(
        end,
        end_dir,
        interior_bends[interior_bends.len() - 1],
    );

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
