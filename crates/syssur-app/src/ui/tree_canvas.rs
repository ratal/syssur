//! Shared hierarchical tree layout & orthogonal connector helpers for
//! vector tree canvases (`fta_canvas` and `attack_canvas`).

use egui::{Painter, Pos2, Stroke};

/// Layout spacing metrics for a hierarchical tree canvas.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TreeLayoutMetrics {
    pub(crate) top_y: f32,
    pub(crate) level_step_y: f32,
    pub(crate) leaf_slot_w: f32,
}

/// Node positioned in world space during recursive hierarchical tree layout.
pub(crate) struct PlacedTreeNode<'a, T> {
    pub(crate) node: &'a T,
    pub(crate) world_pos: Pos2,
    pub(crate) parent_world: Option<Pos2>,
}

/// Computes the horizontal slot width required by `node` and its descendants.
pub(crate) fn subtree_width<T>(
    node: &T,
    children_of: impl Fn(&T) -> &[T] + Copy,
    leaf_slot_w: f32,
) -> f32 {
    let children = children_of(node);
    if children.is_empty() {
        leaf_slot_w
    } else {
        children
            .iter()
            .map(|ch| subtree_width(ch, children_of, leaf_slot_w))
            .sum::<f32>()
            .max(leaf_slot_w)
    }
}

/// Recursively lays out a rooted tree top-down into `out` in world coordinates.
pub(crate) fn layout_tree<'a, T>(
    node: &'a T,
    metrics: TreeLayoutMetrics,
    children_of: impl Fn(&T) -> &[T] + Copy,
    out: &mut Vec<PlacedTreeNode<'a, T>>,
) {
    layout_tree_rec(node, 0.0, 0, None, metrics, children_of, out);
}

fn layout_tree_rec<'a, T>(
    node: &'a T,
    left: f32,
    depth: usize,
    parent: Option<Pos2>,
    metrics: TreeLayoutMetrics,
    children_of: impl Fn(&T) -> &[T] + Copy,
    out: &mut Vec<PlacedTreeNode<'a, T>>,
) {
    let w = subtree_width(node, children_of, metrics.leaf_slot_w);
    let cx = left + w * 0.5;
    let cy = metrics.top_y + (depth as f32) * metrics.level_step_y;
    let pos = Pos2::new(cx, cy);
    out.push(PlacedTreeNode {
        node,
        world_pos: pos,
        parent_world: parent,
    });

    let children = children_of(node);
    let children_w: f32 = children
        .iter()
        .map(|ch| subtree_width(ch, children_of, metrics.leaf_slot_w))
        .sum();
    let mut cursor = left + (w - children_w) * 0.5;
    for ch in children {
        let cw = subtree_width(ch, children_of, metrics.leaf_slot_w);
        layout_tree_rec(ch, cursor, depth + 1, Some(pos), metrics, children_of, out);
        cursor += cw;
    }
}

/// Paints an orthogonal vertical-horizontal-vertical elbow connector between parent & child centers.
pub(crate) fn paint_orthogonal_connector(
    painter: &Painter,
    parent_bottom: Pos2,
    child_top: Pos2,
    stroke: Stroke,
) {
    let mid_y = (parent_bottom.y + child_top.y) * 0.5;
    painter.line_segment([parent_bottom, Pos2::new(parent_bottom.x, mid_y)], stroke);
    painter.line_segment(
        [
            Pos2::new(parent_bottom.x, mid_y),
            Pos2::new(child_top.x, mid_y),
        ],
        stroke,
    );
    painter.line_segment([Pos2::new(child_top.x, mid_y), child_top], stroke);
}
