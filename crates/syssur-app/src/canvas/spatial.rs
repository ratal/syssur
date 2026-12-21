use super::types::{PortEndpoint, ResizeCorner};
use super::DiagramCanvas;
use egui::{Pos2, Rect, Vec2};
use rstar::{RTree, RTreeObject, AABB};
use std::collections::{BTreeMap, BTreeSet};
use syssur_layout::{
    LayoutOutput, NodeShape, PortPlacement, PortSide, PositionedNode, Rect2, RoutedEdge,
};
use syssur_model::RelationshipKind;

#[derive(Clone)]
pub(super) struct IndexedNode {
    pub(super) key: String,
    pub(super) envelope: AABB<[f32; 2]>,
}

impl RTreeObject for IndexedNode {
    type Envelope = AABB<[f32; 2]>;
    fn envelope(&self) -> Self::Envelope {
        self.envelope
    }
}

#[derive(Clone)]
pub(super) struct IndexedEdge {
    pub(super) index: usize,
    pub(super) envelope: AABB<[f32; 2]>,
}

impl RTreeObject for IndexedEdge {
    type Envelope = AABB<[f32; 2]>;
    fn envelope(&self) -> Self::Envelope {
        self.envelope
    }
}

impl DiagramCanvas {
    pub fn rebuild_spatial_index(&mut self, layout: &LayoutOutput) {
        let mut container_keys = BTreeSet::new();
        let mut parent_by_key: BTreeMap<String, String> = BTreeMap::new();
        for (key, node) in &layout.nodes {
            if let Some(parent) = node.parent.as_ref().cloned().or_else(|| node.path.parent()) {
                let pkey = parent.canonical_key();
                container_keys.insert(pkey.clone());
                parent_by_key.insert(key.clone(), pkey);
            }
        }
        let mut container_depths = BTreeMap::new();
        for key in layout.nodes.keys() {
            let mut depth = 0usize;
            let mut cur = key.as_str();
            while let Some(parent) = parent_by_key.get(cur) {
                if depth > 64 || parent == cur {
                    break;
                }
                depth += 1;
                cur = parent.as_str();
            }
            container_depths.insert(key.clone(), depth);
        }
        self.container_keys = container_keys;
        self.container_depths = container_depths;

        let nodes: Vec<IndexedNode> = layout
            .nodes
            .iter()
            .map(|(key, node)| IndexedNode {
                key: key.clone(),
                envelope: AABB::from_corners(
                    [node.rect.x - 18.0, node.rect.y - 18.0],
                    [
                        node.rect.x + node.rect.w + 18.0,
                        node.rect.y + node.rect.h + 18.0,
                    ],
                ),
            })
            .collect();
        self.node_tree = RTree::bulk_load(nodes);

        let edges: Vec<IndexedEdge> = layout
            .edges
            .iter()
            .enumerate()
            .filter_map(|(index, edge)| {
                let mut min_x = f32::MAX;
                let mut min_y = f32::MAX;
                let mut max_x = f32::MIN;
                let mut max_y = f32::MIN;
                for p in &edge.waypoints {
                    min_x = min_x.min(p.x);
                    min_y = min_y.min(p.y);
                    max_x = max_x.max(p.x);
                    max_y = max_y.max(p.y);
                }
                if min_x > max_x {
                    return None;
                }
                Some(IndexedEdge {
                    index,
                    envelope: AABB::from_corners(
                        [min_x - 8.0, min_y - 8.0],
                        [max_x + 8.0, max_y + 8.0],
                    ),
                })
            })
            .collect();
        self.edge_tree = RTree::bulk_load(edges);
    }

    pub(super) fn is_container_node(&self, node: &PositionedNode) -> bool {
        self.container_keys.contains(&node.path.canonical_key())
    }

    pub(super) fn node_depth_by_key(&self, key: &str, fallback_len: usize) -> usize {
        self.container_depths
            .get(key)
            .copied()
            .unwrap_or_else(|| fallback_len.saturating_sub(1))
    }

    pub(super) fn node_depth(&self, node: &PositionedNode) -> usize {
        self.node_depth_by_key(&node.path.canonical_key(), node.path.0.len())
    }

    pub(super) fn selection_handle_positions(
        &self,
        node: &PositionedNode,
        origin: Pos2,
    ) -> [Pos2; 4] {
        let rect = Rect::from_min_size(
            self.world_to_screen(Pos2::new(node.rect.x, node.rect.y), origin),
            Vec2::new(node.rect.w * self.zoom, node.rect.h * self.zoom),
        );
        let pad = 11.0;
        [
            Pos2::new(rect.center().x, rect.top() - pad),
            Pos2::new(rect.right() + pad, rect.center().y),
            Pos2::new(rect.center().x, rect.bottom() + pad),
            Pos2::new(rect.left() - pad, rect.center().y),
        ]
    }

    pub(super) fn is_resizable_shape(shape: NodeShape) -> bool {
        matches!(
            shape,
            NodeShape::PartBlock
                | NodeShape::ActionBox
                | NodeShape::StateBox
                | NodeShape::RequirementCard
                | NodeShape::ConstraintCard
                | NodeShape::CaseOval
                | NodeShape::ActorStickFigure
                | NodeShape::CommentNote
                | NodeShape::PackageFolder
                | NodeShape::GenericElement
        )
    }

    pub(super) fn resize_handle_positions(
        &self,
        node: &PositionedNode,
        origin: Pos2,
    ) -> [(ResizeCorner, Pos2); 4] {
        let rect = Rect::from_min_size(
            self.world_to_screen(Pos2::new(node.rect.x, node.rect.y), origin),
            Vec2::new(node.rect.w * self.zoom, node.rect.h * self.zoom),
        );
        [
            (ResizeCorner::TopLeft, rect.left_top()),
            (ResizeCorner::TopRight, rect.right_top()),
            (ResizeCorner::BottomRight, rect.right_bottom()),
            (ResizeCorner::BottomLeft, rect.left_bottom()),
        ]
    }

    pub(super) fn hit_test_resize_handle<'a>(
        &self,
        layout: &'a LayoutOutput,
        screen_pos: Pos2,
        origin: Pos2,
    ) -> Option<(&'a PositionedNode, ResizeCorner)> {
        if self.multi_selection_count() > 1 {
            return None;
        }
        let sel = self.selected.as_ref()?;
        let node = layout.nodes.get(&sel.canonical_key())?;
        if !Self::is_resizable_shape(node.shape) {
            return None;
        }
        self.resize_handle_positions(node, origin)
            .into_iter()
            .find(|(_, pos)| pos.distance(screen_pos) <= 8.0)
            .map(|(corner, _)| (node, corner))
    }

    pub(super) fn hit_test_selection_handle<'a>(
        &self,
        layout: &'a LayoutOutput,
        screen_pos: Pos2,
        origin: Pos2,
    ) -> Option<&'a PositionedNode> {
        if self.multi_selection_count() > 1 {
            return None;
        }
        let sel = self.selected.as_ref()?;
        let node = layout.nodes.get(&sel.canonical_key())?;
        let handles = self.selection_handle_positions(node, origin);
        if handles.iter().any(|h| h.distance(screen_pos) <= 10.0) {
            Some(node)
        } else {
            None
        }
    }

    pub(super) fn hit_test_node_static<'a>(
        pan: Vec2,
        zoom: f32,
        nodes: &[&'a PositionedNode],
        screen_pos: Pos2,
        origin: Pos2,
    ) -> Option<&'a PositionedNode> {
        for node in nodes.iter().rev() {
            let full_rect = Rect::from_min_size(
                origin + pan + Vec2::new(node.rect.x, node.rect.y) * zoom,
                Vec2::new(node.rect.w * zoom, node.rect.h * zoom),
            );
            let screen_rect = if node.shape == NodeShape::Lifeline {
                Rect::from_min_size(
                    full_rect.min,
                    Vec2::new(full_rect.width(), (46.0 * zoom).min(full_rect.height())),
                )
            } else {
                full_rect
            };
            if screen_rect.contains(screen_pos) {
                return Some(node);
            }
        }
        None
    }

    pub(super) fn hit_test_edge(&self, edge: &RoutedEdge, screen_pos: Pos2, origin: Pos2) -> bool {
        let pts: Vec<Pos2> = edge
            .waypoints
            .iter()
            .map(|w| self.world_to_screen(Pos2::new(w.x, w.y), origin))
            .collect();
        for seg in pts.windows(2) {
            if point_segment_distance(screen_pos, seg[0], seg[1]) <= 9.0 {
                return true;
            }
        }
        false
    }

    pub(super) fn hit_test_selected_edge_segment(
        &self,
        layout: &LayoutOutput,
        screen_pos: Pos2,
        origin: Pos2,
    ) -> Option<(String, usize, bool, Vec<syssur_layout::Point2>)> {
        let idx = self.selected_edge?;
        let edge = layout.edges.get(idx)?;
        if edge.kind == RelationshipKind::Message || edge.waypoints.len() < 2 {
            return None;
        }
        let pts: Vec<Pos2> = edge
            .waypoints
            .iter()
            .map(|w| self.world_to_screen(Pos2::new(w.x, w.y), origin))
            .collect();
        // Prefer hitting segment midpoint handles first, then any point along an orthogonal segment.
        for (seg_idx, seg) in pts.windows(2).enumerate() {
            let is_horiz = (seg[0].y - seg[1].y).abs() < 1.5;
            let is_vert = (seg[0].x - seg[1].x).abs() < 1.5;
            if (is_horiz || is_vert) && seg[0].distance(seg[1]) >= 12.0 {
                let mid = Pos2::new((seg[0].x + seg[1].x) * 0.5, (seg[0].y + seg[1].y) * 0.5);
                if mid.distance(screen_pos) <= 10.0 {
                    return Some((
                        edge.canonical_key.clone(),
                        seg_idx,
                        is_horiz,
                        edge.waypoints.clone(),
                    ));
                }
            }
        }
        for (seg_idx, seg) in pts.windows(2).enumerate() {
            let is_horiz = (seg[0].y - seg[1].y).abs() < 1.5;
            let is_vert = (seg[0].x - seg[1].x).abs() < 1.5;
            if (is_horiz || is_vert)
                && seg[0].distance(seg[1]) >= 2.0
                && point_segment_distance(screen_pos, seg[0], seg[1]) <= 7.0
            {
                return Some((
                    edge.canonical_key.clone(),
                    seg_idx,
                    is_horiz,
                    edge.waypoints.clone(),
                ));
            }
        }
        None
    }

    pub(super) fn resolve_edge_endpoint_node<'a>(
        edge: &RoutedEdge,
        layout: &'a LayoutOutput,
        is_source: bool,
    ) -> Option<(&'a str, Rect2)> {
        let (src_raw, dst_raw) = edge.canonical_key.split_once("->")?;
        if is_source {
            let (k, node) = layout.nodes.get_key_value(src_raw)?;
            Some((k.as_str(), node.rect))
        } else {
            let dst_base = dst_raw.split('#').next().unwrap_or(dst_raw);
            let (k, node) = layout.nodes.get_key_value(dst_base)?;
            Some((k.as_str(), node.rect))
        }
    }

    pub(super) fn hit_test_selected_edge_anchor(
        &self,
        layout: &LayoutOutput,
        screen_pos: Pos2,
        origin: Pos2,
    ) -> Option<(String, bool, Rect2)> {
        let idx = self.selected_edge?;
        let edge = layout.edges.get(idx)?;
        if edge.kind == RelationshipKind::Message || edge.waypoints.len() < 2 {
            return None;
        }
        let first =
            self.world_to_screen(Pos2::new(edge.waypoints[0].x, edge.waypoints[0].y), origin);
        if first.distance(screen_pos) <= 11.0 {
            if let Some((_, rect)) = Self::resolve_edge_endpoint_node(edge, layout, true) {
                return Some((edge.canonical_key.clone(), true, rect));
            }
        }
        let last_wp = edge.waypoints[edge.waypoints.len() - 1];
        let last = self.world_to_screen(Pos2::new(last_wp.x, last_wp.y), origin);
        if last.distance(screen_pos) <= 11.0 {
            if let Some((_, rect)) = Self::resolve_edge_endpoint_node(edge, layout, false) {
                return Some((edge.canonical_key.clone(), false, rect));
            }
        }
        None
    }

    pub(super) fn hit_test_port(
        &self,
        nodes: &[&PositionedNode],
        screen_pos: Pos2,
        origin: Pos2,
    ) -> Option<PortEndpoint> {
        Self::hit_test_port_static(self.pan, self.zoom, nodes, screen_pos, origin)
    }

    pub(super) fn hit_test_port_static(
        pan: Vec2,
        zoom: f32,
        nodes: &[&PositionedNode],
        screen_pos: Pos2,
        origin: Pos2,
    ) -> Option<PortEndpoint> {
        let hit_radius = (14.0 * zoom).clamp(10.0, 22.0);
        for node in nodes.iter().rev() {
            for port in &node.ports {
                let world_pos = Pos2::new(port.anchor.x, port.anchor.y);
                let screen_anchor = origin + pan + world_pos.to_vec2() * zoom;
                if screen_anchor.distance(screen_pos) <= hit_radius {
                    return Some(PortEndpoint {
                        node_path: node.path.clone(),
                        node_label: node.label.clone(),
                        port_name: port.name.clone(),
                        port_type: port.type_label.clone(),
                        direction: port.direction,
                        is_conjugated: port.is_conjugated,
                        world_pos,
                    });
                }
            }
        }
        None
    }
}

pub(super) fn project_point_to_border(p: Pos2, rect: Rect2) -> PortPlacement {
    let w = rect.w.max(1.0);
    let h = rect.h.max(1.0);
    let dist_top = (p.y - rect.y).abs();
    let dist_bottom = (p.y - (rect.y + h)).abs();
    let dist_left = (p.x - rect.x).abs();
    let dist_right = (p.x - (rect.x + w)).abs();
    let min_d = dist_top.min(dist_bottom).min(dist_left).min(dist_right);

    if (min_d - dist_top).abs() < 0.01 {
        PortPlacement {
            side: PortSide::Top,
            offset: ((p.x - rect.x) / w).clamp(0.1, 0.9),
        }
    } else if (min_d - dist_bottom).abs() < 0.01 {
        PortPlacement {
            side: PortSide::Bottom,
            offset: ((p.x - rect.x) / w).clamp(0.1, 0.9),
        }
    } else if (min_d - dist_left).abs() < 0.01 {
        PortPlacement {
            side: PortSide::Left,
            offset: ((p.y - rect.y) / h).clamp(0.1, 0.9),
        }
    } else {
        PortPlacement {
            side: PortSide::Right,
            offset: ((p.y - rect.y) / h).clamp(0.1, 0.9),
        }
    }
}

pub(super) fn point_segment_distance(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let len_sq = ab.length_sq();
    if len_sq < 0.01 {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0);
    let proj = a + ab * t;
    p.distance(proj)
}
