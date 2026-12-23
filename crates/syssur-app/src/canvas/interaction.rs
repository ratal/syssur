use super::spatial::project_point_to_border;
use super::types::{
    BoxSelectState, CanvasAction, EdgeAnchorDragState, EdgeDragState, InteractionMode,
    NodeDragState, NodeHandleDrag, NodeMeta, NodeResizeState, PendingConnectChoice, PortDragState,
    RelationshipPickState, ResizeCorner, WireDraft,
};
use super::DiagramCanvas;
use crate::catalog::SysmlCatalogItem;
use egui::{Color32, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2};
use rstar::AABB;
use std::collections::BTreeMap;
use syssur_layout::{
    simplify_orthogonal_waypoints, LayoutOutput, NodeShape, Point2, PositionedNode,
};
use syssur_model::{ElementId, InstancePath, PortCompatibility, RelationshipKind, ViewKind};

pub(super) struct InteractionCtx<'a> {
    pub layout: &'a LayoutOutput,
    pub visible_nodes: &'a [&'a PositionedNode],
    pub meta_by_key: &'a BTreeMap<String, NodeMeta>,
    pub avail: Rect,
    pub origin: Pos2,
    pub view_aabb: AABB<[f32; 2]>,
    pub view_kind: ViewKind,
    pub active_file: &'a str,
}

mod clicks;
mod drop;
mod pointer;
