use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use syssur_model::{EdgeEndLabels, InstancePath, PortDirection, RelationshipKind, Span};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LayoutDirection {
    #[default]
    LeftToRight,
    TopToBottom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NodeShape {
    #[default]
    PartBlock,
    ActionBox,
    StartCircle,
    DoneBullseye,
    ForkJoinBar,
    DecideDiamond,
    MergeDiamond,
    TerminateCross,
    RequirementCard,
    StateBox,
    ConstraintCard,
    CaseOval,
    ActorStickFigure,
    CommentNote,
    PackageFolder,
    GenericElement,
    Lifeline,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point2 {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rect2 {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Default for Rect2 {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        }
    }
}

impl Rect2 {
    pub fn contains_padded(&self, p: Point2, pad: f32) -> bool {
        p.x >= self.x - pad
            && p.x <= self.x + self.w + pad
            && p.y >= self.y - pad
            && p.y <= self.y + self.h + pad
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayoutPortSpec {
    pub name: String,
    pub direction: PortDirection,
    pub is_conjugated: bool,
    pub type_label: Option<String>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayoutNodeSpec {
    pub path: InstancePath,
    pub parent: Option<InstancePath>,
    pub label: String,
    pub shape: NodeShape,
    pub width: f32,
    pub height: f32,
    pub header_height: f32,
    pub ports: Vec<LayoutPortSpec>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayoutEdgeSpec {
    pub id: String,
    pub source_node: InstancePath,
    pub source_port: Option<String>,
    pub target_node: InstancePath,
    pub target_port: Option<String>,
    pub kind: RelationshipKind,
    pub label: Option<String>,
    pub guard: Option<String>,
    pub end_labels: Option<EdgeEndLabels>,
    pub span: Span,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayoutInput {
    pub direction: LayoutDirection,
    pub target_aspect_ratio: f32,
    pub nodes: Vec<LayoutNodeSpec>,
    pub edges: Vec<LayoutEdgeSpec>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum PortSide {
    Top,
    Right,
    Bottom,
    Left,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PortPlacement {
    pub side: PortSide,
    pub offset: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PositionedPort {
    pub name: String,
    pub direction: PortDirection,
    pub is_conjugated: bool,
    pub type_label: Option<String>,
    pub side: PortSide,
    pub offset: f32,
    pub anchor: Point2,
    pub normal: Point2,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PositionedNode {
    pub path: InstancePath,
    #[serde(default)]
    pub parent: Option<InstancePath>,
    pub label: String,
    pub shape: NodeShape,
    pub rect: Rect2,
    pub ports: Vec<PositionedPort>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RoutedEdge {
    pub id: String,
    #[serde(default)]
    pub canonical_key: String,
    pub kind: RelationshipKind,
    pub label: Option<String>,
    pub guard: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_labels: Option<EdgeEndLabels>,
    pub waypoints: Vec<Point2>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LayoutOutput {
    pub nodes: BTreeMap<String, PositionedNode>,
    pub edges: Vec<RoutedEdge>,
    pub bounds: Rect2,
}

pub(crate) fn rect_encloses(outer: Rect2, inner: Rect2) -> bool {
    outer.x <= inner.x + 0.5
        && outer.y <= inner.y + 0.5
        && outer.x + outer.w >= inner.x + inner.w - 0.5
        && outer.y + outer.h >= inner.y + inner.h - 0.5
}
