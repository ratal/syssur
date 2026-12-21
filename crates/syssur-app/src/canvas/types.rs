use crate::catalog::SysmlCatalogItem;
use egui::Pos2;
use syssur_cmd::SyssurCommand;
pub use syssur_export::NodeMeta;
use syssur_layout::{NodeShape, Point2, PortPlacement, Rect2};
use syssur_model::{ElementId, InstancePath, PortCompatibility, PortDirection, RelationshipKind};

#[derive(Clone, Debug, PartialEq)]
pub struct PortEndpoint {
    pub node_path: InstancePath,
    pub node_label: String,
    pub port_name: String,
    pub port_type: Option<String>,
    pub direction: PortDirection,
    pub is_conjugated: bool,
    pub world_pos: Pos2,
}

#[derive(Clone, Debug)]
pub struct WireDraft {
    pub source: PortEndpoint,
    pub current_world: Pos2,
    pub hovered_target: Option<(PortEndpoint, PortCompatibility)>,
    pub rel_keyword: Option<&'static str>,
}

#[derive(Clone, Debug)]
pub struct NodeHandleDrag {
    pub source_path: InstancePath,
    pub source_label: String,
    pub source_shape: NodeShape,
    pub start_world: Pos2,
    pub current_world: Pos2,
    pub hovered_target: Option<(InstancePath, String, NodeShape, Pos2)>,
}

#[derive(Clone, Debug)]
pub struct NodeDragState {
    pub primary_key: String,
    pub dragged_keys: Vec<String>,
    pub press_screen: Pos2,
    pub last_world: Pos2,
    pub activated: bool,
    pub alignment_x: Option<f32>,
    pub alignment_y: Option<f32>,
}

#[derive(Clone, Debug)]
pub struct PortDragState {
    pub node_key: String,
    pub port_name: String,
    pub node_rect: Rect2,
    pub press_screen: Pos2,
    pub activated: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResizeCorner {
    TopLeft,
    TopRight,
    BottomRight,
    BottomLeft,
}

#[derive(Clone, Debug)]
pub struct NodeResizeState {
    pub node_key: String,
    pub corner: ResizeCorner,
    pub orig_rect: Rect2,
}

#[derive(Clone, Debug)]
pub struct EdgeDragState {
    pub canonical_key: String,
    pub segment_index: usize,
    pub is_horizontal: bool,
    pub base_waypoints: Vec<Point2>,
    pub press_screen: Pos2,
    pub activated: bool,
}

#[derive(Clone, Debug)]
pub struct EdgeAnchorDragState {
    pub canonical_key: String,
    pub is_source: bool,
    pub node_rect: Rect2,
    pub press_screen: Pos2,
    pub activated: bool,
}

#[derive(Clone, Debug)]
pub struct BoxSelectState {
    pub press_screen: Pos2,
    pub start_world: Pos2,
    pub current_world: Pos2,
    pub additive: bool,
    pub activated: bool,
}

#[derive(Clone, Debug)]
pub struct PendingConnectChoice {
    pub source_path: InstancePath,
    pub source_label: String,
    pub target_label: String,
    pub screen_pos: Pos2,
    pub guard_draft: String,
}

#[derive(Clone, Debug)]
pub struct RelationshipPickState {
    pub rel_keyword: &'static str,
    pub rel_label: &'static str,
    pub source_path: InstancePath,
    pub source_label: String,
}

#[derive(Clone, Debug)]
pub enum CanvasAction {
    ConnectPorts {
        source: PortEndpoint,
        target: PortEndpoint,
        rel_keyword: Option<String>,
    },
    IncompatibleWireDrop {
        reason: String,
    },
    ConnectNodes {
        source_path: InstancePath,
        source_label: String,
        target_label: String,
        kind: RelationshipKind,
        guard: Option<String>,
    },
    CreateRelationship {
        rel_keyword: String,
        source_path: InstancePath,
        source_label: String,
        target_label: String,
    },
    PlaceCatalogItem {
        item: &'static SysmlCatalogItem,
        container: Option<InstancePath>,
        file: String,
        world_pos: Option<syssur_layout::Point2>,
    },
    MoveNodes {
        deltas: Vec<(String, f32, f32)>,
    },
    FinishNodeMove,
    MovePort {
        node_key: String,
        port_name: String,
        placement: Option<PortPlacement>,
    },
    SetPortDirection {
        node_key: String,
        port_name: String,
        direction: Option<String>,
    },
    TogglePortConjugation {
        node_key: String,
        port_name: String,
    },
    ResizeNode {
        node_key: String,
        width: f32,
        height: f32,
        anchor_x: f32,
        anchor_y: f32,
        anchor_right: bool,
        anchor_bottom: bool,
    },
    ResetNodeSize {
        node_key: String,
    },
    SetEdgeWaypoints {
        canonical_key: String,
        waypoints: Vec<Point2>,
    },
    SetEdgeAnchor {
        canonical_key: String,
        is_source: bool,
        placement: Option<PortPlacement>,
    },
    ResetEdgeWaypoints {
        canonical_key: String,
    },
    ApplyCommand(SyssurCommand),
    ExposeElement {
        target: ElementId,
    },
    SelectNode {
        path: InstancePath,
    },
    SelectPort {
        node_path: InstancePath,
        node_label: String,
        port_name: String,
    },
    SelectEdge {
        index: usize,
    },
    InspectAsRoot {
        target: ElementId,
    },
    OpenView {
        target: ElementId,
    },
    RequestRename {
        element: ElementId,
        file: String,
    },
    DeleteElement {
        element: ElementId,
        file: String,
    },
    DeleteEdge {
        index: usize,
    },
    JumpToSource {
        file: String,
        element: Option<ElementId>,
    },
    CopyPath {
        path: String,
    },
    AutoLayout,
    FitView,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderLod {
    Macro,
    Mid,
    Micro,
}

impl RenderLod {
    pub fn from_zoom(zoom: f32) -> Self {
        if zoom < 0.25 {
            Self::Macro
        } else if zoom < 0.45 {
            Self::Mid
        } else {
            Self::Micro
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) enum InteractionMode {
    #[default]
    Idle,
    WireDraft(WireDraft),
    HandleDrag(NodeHandleDrag),
    NodeDrag(NodeDragState),
    PortDrag(PortDragState),
    NodeResize(NodeResizeState),
    EdgeDrag(EdgeDragState),
    EdgeAnchorDrag(EdgeAnchorDragState),
    BoxSelect(BoxSelectState),
    PendingChoice(PendingConnectChoice),
}
