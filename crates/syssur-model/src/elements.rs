use crate::filter::FilterExpr;
use crate::ids::{ElementId, Span};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Tracks whether a feature is locally owned, inherited, subsetted (`:>`), or redefined (`:>>`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FeatureOrigin {
    Owned,
    Inherited(ElementId),
    Subsetted(ElementId),
    Redefined(ElementId),
}

/// Port direction before/after SysML v2 conjugation (`~`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PortDirection {
    In,
    Out,
    InOut,
}

impl PortDirection {
    /// Mirrors `In <-> Out` when the port usage is conjugated (`~PortDef`).
    pub fn effective_direction(self, is_conjugated: bool) -> Self {
        if !is_conjugated {
            return self;
        }
        match self {
            Self::In => Self::Out,
            Self::Out => Self::In,
            Self::InOut => Self::InOut,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum RelationshipKind {
    Composition,
    Specialization,
    FeatureTyping,
    Subsetting,
    Redefinition,
    Connection,
    Interface,
    Flow,
    SuccessionFlow,
    Succession,
    Transition,
    ReferenceSubsetting,
    Satisfy,
    Verify,
    Allocate,
    Dependency,
    Binding,
    Message,
    Annotation,
    Import,
    Membership,
    ReferenceMembership,
    Include,
    Frame,
    Causation,
    Derivation,
    Refinement,
    Expose,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ViewKind {
    #[default]
    General,
    Interconnection,
    ActionFlow,
    StateTransition,
    Sequence,
    Geometry,
    Grid,
    Browser,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ActionNodeKind {
    Action,
    Perform,
    Accept,
    Send,
    Assign,
    If,
    WhileLoop,
    ForLoop,
    Start,
    Done,
    Fork,
    Join,
    Decide,
    Merge,
    Terminate,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionNode {
    pub id: ElementId,
    pub name: String,
    pub kind: ActionNodeKind,
    #[serde(default)]
    pub is_def: bool,
    #[serde(default)]
    pub type_def: Option<ElementId>,
    #[serde(default)]
    pub specializes: Vec<ElementId>,
    #[serde(default)]
    pub params: Vec<PortUsage>,
    #[serde(default)]
    pub detail: Option<String>,
    #[serde(default)]
    pub return_param: Option<String>,
    pub doc: Option<String>,
    pub children: Vec<ActionNode>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuccessionEdge {
    pub id: ElementId,
    pub owner_scope: ElementId,
    pub source: String,
    pub target: String,
    pub guard: Option<String>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateNode {
    pub id: ElementId,
    pub name: String,
    pub is_def: bool,
    #[serde(default)]
    pub type_def: Option<ElementId>,
    #[serde(default)]
    pub specializes: Vec<ElementId>,
    #[serde(default)]
    pub is_parallel: bool,
    #[serde(default)]
    pub entry_action: Option<String>,
    #[serde(default)]
    pub do_action: Option<String>,
    #[serde(default)]
    pub exit_action: Option<String>,
    #[serde(default)]
    pub owned_features: Vec<String>,
    pub doc: Option<String>,
    pub children: Vec<StateNode>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransitionEdge {
    pub id: ElementId,
    pub owner_scope: ElementId,
    #[serde(default)]
    pub name: Option<String>,
    pub source: String,
    pub target: String,
    pub trigger: Option<String>,
    pub guard: Option<String>,
    pub effect: Option<String>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SequenceEvent {
    pub id: ElementId,
    pub name: String,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SequenceLifeline {
    pub id: ElementId,
    pub name: String,
    pub type_def: Option<ElementId>,
    pub events: Vec<SequenceEvent>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SequenceMessage {
    pub id: ElementId,
    pub name: Option<String>,
    pub payload: Option<String>,
    pub source: String,
    pub target: String,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SequenceOrder {
    pub before: String,
    pub after: String,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SequenceNode {
    pub id: ElementId,
    pub name: String,
    pub is_def: bool,
    pub doc: Option<String>,
    pub lifelines: Vec<SequenceLifeline>,
    pub messages: Vec<SequenceMessage>,
    pub orders: Vec<SequenceOrder>,
    #[serde(default)]
    pub gates: Vec<SequenceEvent>,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SysmlElementKind {
    Attribute,
    Enum,
    Item,
    Occurrence,
    Connection,
    Interface,
    Allocation,
    Flow,
    Constraint,
    Concern,
    Calc,
    Case,
    UseCase,
    AnalysisCase,
    VerificationCase,
    Viewpoint,
    Rendering,
    Metadata,
    Comment,
    Alias,
    Filter,
    TextualRep,
    PerformAction,
    AcceptAction,
    SendAction,
    AssignAction,
    TerminateAction,
    IfAction,
    LoopAction,
    ExhibitState,
    IncludeUseCase,
    AssertConstraint,
    Subject,
    Actor,
    Stakeholder,
    EventOccurrence,
    Timeslice,
    Snapshot,
    RefUsage,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElementModifiers {
    pub visibility: Option<String>,
    pub direction: Option<PortDirection>,
    pub is_abstract: bool,
    pub is_variation: bool,
    pub is_variant: bool,
    pub is_individual: bool,
    pub is_ref: bool,
    pub is_derived: bool,
    pub is_constant: bool,
    pub is_parallel: bool,
    #[serde(default)]
    pub is_negated: bool,
    pub value_expr: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SysmlElement {
    pub id: ElementId,
    pub name: String,
    pub kind: SysmlElementKind,
    pub is_def: bool,
    pub short_id: Option<String>,
    pub type_ref: Option<ElementId>,
    pub specializes: Vec<ElementId>,
    pub doc: Option<String>,
    #[serde(default)]
    pub is_anonymous: bool,
    #[serde(default)]
    pub annotated_elements: Vec<ElementId>,
    #[serde(default)]
    pub locale: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    /// User-defined keyword (e.g. `situation` from `#situation`) for semantic metadata extensions (§7.27).
    #[serde(default)]
    pub custom_keyword: Option<String>,
    /// All extension keywords when multiple `#kw1 #kw2` prefix keywords are present (§8.2.2.27).
    #[serde(default)]
    pub custom_keywords: Vec<String>,
    /// Extracted owned members (enum literals, calc/constraint params, end features, case returns/objectives).
    #[serde(default)]
    pub members: Vec<String>,
    /// Trailing calculation / constraint / case result expression (§7.19, §7.20, §7.22).
    #[serde(default)]
    pub result_expr: Option<String>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageImport {
    pub target: String,
    pub is_private: bool,
    pub is_namespace: bool,
    pub is_recursive: bool,
    #[serde(default)]
    pub filter_exprs: Vec<FilterExpr>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageNode {
    pub id: ElementId,
    pub name: String,
    #[serde(default)]
    pub is_library: bool,
    #[serde(default)]
    pub is_standard: bool,
    pub imports: Vec<String>,
    #[serde(default)]
    pub import_entries: Vec<PackageImport>,
    #[serde(default)]
    pub filter_exprs: Vec<FilterExpr>,
    #[serde(default)]
    pub filtered_members: Vec<ElementId>,
    pub span: Span,
}

impl PackageNode {
    /// Returns the OMG SysML v2 Table 3 package stereotype label.
    pub fn stereotype(&self) -> &'static str {
        if self.is_library && self.is_standard {
            "«standard library»"
        } else if self.is_library {
            "«library»"
        } else {
            "«package»"
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortDef {
    pub id: ElementId,
    pub name: String,
    #[serde(default)]
    pub specializes: Vec<ElementId>,
    pub direction: PortDirection,
    pub item_type: Option<String>,
    #[serde(default)]
    pub features: Vec<String>,
    #[serde(default)]
    pub nested_ports: Vec<PortUsage>,
    #[serde(default)]
    pub doc: Option<String>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortUsage {
    pub id: ElementId,
    pub name: String,
    pub port_def: Option<ElementId>,
    pub is_conjugated: bool,
    pub direction: PortDirection,
    #[serde(default)]
    pub explicit_direction: Option<PortDirection>,
    pub origin: FeatureOrigin,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttributeUsage {
    pub id: ElementId,
    pub name: String,
    pub type_name: Option<String>,
    pub value_expr: Option<String>,
    pub origin: FeatureOrigin,
    pub span: Span,
}

impl AttributeUsage {
    /// Concise SysML v2 compartment label (`name [: Type] [= val]`).
    pub fn display_label(&self) -> String {
        let mut s = self.name.clone();
        if let Some(ref ty) = self.type_name {
            if !ty.is_empty() {
                if ty.starts_with(":>") || ty.starts_with(":>>") {
                    s.push(' ');
                    s.push_str(ty);
                } else {
                    s.push_str(" : ");
                    s.push_str(ty);
                }
            }
        }
        if let Some(ref val) = self.value_expr {
            if !val.is_empty() {
                s.push_str(" = ");
                s.push_str(val);
            }
        }
        s
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartUsage {
    pub id: ElementId,
    pub name: String,
    pub type_def: Option<ElementId>,
    pub multiplicity: Option<u32>,
    pub origin: FeatureOrigin,
    pub ports: Vec<PortUsage>,
    pub nested_parts: Vec<PartUsage>,
    #[serde(default)]
    pub attributes: Vec<AttributeUsage>,
    #[serde(default)]
    pub owned_features: Vec<String>,
    #[serde(default)]
    pub doc: Option<String>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartDef {
    pub id: ElementId,
    pub name: String,
    pub specializes: Vec<ElementId>,
    pub ports: Vec<PortUsage>,
    pub parts: Vec<PartUsage>,
    pub attributes: Vec<String>,
    #[serde(default)]
    pub attribute_usages: Vec<AttributeUsage>,
    #[serde(default)]
    pub owned_features: Vec<String>,
    #[serde(default)]
    pub doc: Option<String>,
    pub span: Span,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EdgeEndLabels {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_multiplicity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_multiplicity: Option<String>,
}

impl EdgeEndLabels {
    pub fn is_empty(&self) -> bool {
        self.source_role.is_none()
            && self.source_multiplicity.is_none()
            && self.target_role.is_none()
            && self.target_multiplicity.is_none()
    }

    pub fn into_option(self) -> Option<Self> {
        (!self.is_empty()).then_some(self)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectionEdge {
    pub id: ElementId,
    pub name: Option<String>,
    pub kind: RelationshipKind,
    pub interface_def: Option<ElementId>,
    pub owner_scope: ElementId,
    pub source_path: String,
    pub target_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_labels: Option<EdgeEndLabels>,
    #[serde(default)]
    pub is_definition: bool,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequirementSubject {
    pub name: String,
    #[serde(default)]
    pub type_def: Option<ElementId>,
    #[serde(default)]
    pub value_expr: Option<String>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequirementNode {
    pub id: ElementId,
    pub short_id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub type_def: Option<ElementId>,
    #[serde(default)]
    pub subject: Option<RequirementSubject>,
    #[serde(default)]
    pub attributes: Vec<AttributeUsage>,
    #[serde(default)]
    pub assume_constraints: Vec<String>,
    #[serde(default)]
    pub require_constraints: Vec<String>,
    #[serde(default)]
    pub actors: Vec<String>,
    #[serde(default)]
    pub stakeholders: Vec<String>,
    #[serde(default)]
    pub framed_concerns: Vec<ElementId>,
    #[serde(default)]
    pub children: Vec<ElementId>,
    pub doc: Option<String>,
    pub is_usage: bool,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TraceLink {
    pub kind: RelationshipKind,
    pub requirement: ElementId,
    pub target: String,
    #[serde(default)]
    pub is_asserted: bool,
    #[serde(default)]
    pub is_negated: bool,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewDef {
    pub id: ElementId,
    pub name: String,
    pub kind: ViewKind,
    #[serde(default)]
    pub base_views: Vec<ElementId>,
    pub is_usage: bool,
    #[serde(default)]
    pub doc: Option<String>,
    #[serde(default)]
    pub viewpoints: Vec<String>,
    pub expose_patterns: Vec<String>,
    #[serde(default)]
    pub element_filters: Vec<String>,
    #[serde(default)]
    pub filter_expressions_raw: Vec<String>,
    #[serde(default)]
    pub filter_exprs: Vec<FilterExpr>,
    #[serde(default)]
    pub rendering: Option<String>,
    #[serde(default)]
    pub layout_data: Option<String>,
    #[serde(default)]
    pub child_views: Vec<ElementId>,
    pub include_relationships: Vec<RelationshipKind>,
    pub span: Span,
}

/// Extracted `SemanticMetadata` definition binding a user-defined keyword (`#kw`) to a base SysML metaclass (§7.27.3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SemanticMetadataDef {
    pub id: ElementId,
    pub name: String,
    pub short_name: Option<String>,
    pub base_type: Option<String>,
    #[serde(default)]
    pub annotated_element_types: Vec<String>,
    pub inferred_kind: Option<SysmlElementKind>,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum DiagnosticSeverity {
    Error,
    Warning,
    Info,
    Hint,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticTextEdit {
    pub file: String,
    pub start: usize,
    pub end: usize,
    pub replacement: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticFix {
    pub label: String,
    #[serde(default)]
    pub deletes: bool,
    #[serde(default)]
    pub semantic: bool,
    #[serde(default)]
    pub edits: Vec<DiagnosticTextEdit>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticItem {
    pub severity: DiagnosticSeverity,
    pub message: String,
    pub span: Span,
    #[serde(default)]
    pub rule: Option<String>,
    #[serde(default)]
    pub is_lint: bool,
    #[serde(default)]
    pub fixes: Vec<DiagnosticFix>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VerificationStatus {
    Satisfied,
    Violated,
    Undecided(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConstraintVerdictItem {
    pub name: String,
    pub context: Option<String>,
    pub status: VerificationStatus,
    pub span: Span,
}

/// Suspect link impact severity stored per impacted downstream element on `DefinitionGraph`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SuspectImpact {
    Direct,
    Transitive,
}

/// Extracted metadata annotation (`@Risk`, `@StatusInfo`, `@Rationale`, `@Icon`, or `#mop`/`#moe` prefix).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MetadataAnnotation {
    pub metaclass: String,
    pub target: ElementId,
    #[serde(default)]
    pub is_prefix: bool,
    #[serde(default)]
    pub properties: BTreeMap<String, String>,
    pub span: Span,
}

/// Single alternative evaluated within a `TradeStudy`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeStudyAlternative {
    pub id: ElementId,
    pub name: String,
    #[serde(default)]
    pub attributes: BTreeMap<String, String>,
    pub span: Span,
}

/// Extracted `TradeStudies::TradeStudy` analysis case with alternatives and objective.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeStudyNode {
    pub id: ElementId,
    pub name: String,
    pub objective: Option<String>,
    pub subject: Option<String>,
    #[serde(default)]
    pub alternatives: Vec<TradeStudyAlternative>,
    pub selected_alternative: Option<String>,
    pub span: Span,
}

/// Geometric shape primitive kind from `ShapeItems` / `SpatialItems`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ShapeKind {
    PlanarCurve,
    PlanarSurface,
    Line,
    Path,
    ConicSection,
    Ellipse,
    Circle,
    Parabola,
    Hyperbola,
    Polygon,
    Triangle,
    RightTriangle,
    Quadrilateral,
    Rectangle,
    Shell,
    Disc,
    CircularDisc,
    ConicSurface,
    Ellipsoid,
    Sphere,
    Paraboloid,
    Hyperboloid,
    Toroid,
    Torus,
    RectangularToroid,
    ConeOrCylinder,
    Cone,
    EccentricCone,
    CircularCone,
    RightCircularCone,
    Cylinder,
    EccentricCylinder,
    CircularCylinder,
    RightCircularCylinder,
    Polyhedron,
    CuboidOrTriangularPrism,
    TriangularPrism,
    RightTriangularPrism,
    Wedge,
    Cuboid,
    RectangularCuboid,
    Box,
    Pyramid,
    Tetrahedron,
    RectangularPyramid,
    SpatialItem,
}

impl ShapeKind {
    pub const fn is_abstract(self) -> bool {
        matches!(
            self,
            Self::Path
                | Self::Shell
                | Self::PlanarCurve
                | Self::PlanarSurface
                | Self::ConicSurface
                | Self::Toroid
                | Self::ConeOrCylinder
                | Self::Polyhedron
                | Self::CuboidOrTriangularPrism
        )
    }

    pub const fn is_box_like(self) -> bool {
        matches!(
            self,
            Self::Cuboid | Self::RectangularCuboid | Self::Box | Self::SpatialItem
        )
    }

    pub const fn is_cylinder_like(self) -> bool {
        matches!(
            self,
            Self::Cylinder
                | Self::EccentricCylinder
                | Self::CircularCylinder
                | Self::RightCircularCylinder
                | Self::ConeOrCylinder
        )
    }

    pub const fn is_cone_like(self) -> bool {
        matches!(
            self,
            Self::Cone | Self::EccentricCone | Self::CircularCone | Self::RightCircularCone
        )
    }
}

/// Typed length parameters from the ShapeItems domain library, in micrometers.
///
/// Common legacy fields on `GeometryItem` remain populated for compatibility,
/// while this structure preserves parameters not representable by the original
/// length/width/height/radius model.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeometryParameters {
    #[serde(default)]
    pub semi_major_axis_um: Option<i64>,
    #[serde(default)]
    pub semi_minor_axis_um: Option<i64>,
    #[serde(default)]
    pub x_offset_um: Option<i64>,
    #[serde(default)]
    pub y_offset_um: Option<i64>,
    #[serde(default)]
    pub focal_distance_um: Option<i64>,
    #[serde(default)]
    pub transverse_axis_um: Option<i64>,
    #[serde(default)]
    pub conjugate_axis_um: Option<i64>,
    #[serde(default)]
    pub semi_axis1_um: Option<i64>,
    #[serde(default)]
    pub semi_axis2_um: Option<i64>,
    #[serde(default)]
    pub semi_axis3_um: Option<i64>,
    #[serde(default)]
    pub revolution_radius_um: Option<i64>,
    #[serde(default)]
    pub major_radius_um: Option<i64>,
    #[serde(default)]
    pub minor_radius_um: Option<i64>,
    #[serde(default)]
    pub rectangle_length_um: Option<i64>,
    #[serde(default)]
    pub rectangle_width_um: Option<i64>,
    #[serde(default)]
    pub base_length_um: Option<i64>,
    #[serde(default)]
    pub base_width_um: Option<i64>,
}

impl GeometryParameters {
    pub fn get_um(&self, name: &str) -> Option<i64> {
        match name.to_ascii_lowercase().as_str() {
            "semimajoraxis" => self.semi_major_axis_um,
            "semiminoraxis" => self.semi_minor_axis_um,
            "xoffset" => self.x_offset_um,
            "yoffset" => self.y_offset_um,
            "focaldistance" => self.focal_distance_um,
            "transverseaxis" => self.transverse_axis_um,
            "conjugateaxis" => self.conjugate_axis_um,
            "semiaxis1" => self.semi_axis1_um,
            "semiaxis2" => self.semi_axis2_um,
            "semiaxis3" => self.semi_axis3_um,
            "revolutionradius" => self.revolution_radius_um,
            "majorradius" => self.major_radius_um,
            "minorradius" => self.minor_radius_um,
            "rectanglelength" => self.rectangle_length_um,
            "rectanglewidth" => self.rectangle_width_um,
            "baselength" => self.base_length_um,
            "basewidth" => self.base_width_um,
            _ => None,
        }
    }

    pub fn set_um(&mut self, name: &str, value: i64) -> bool {
        let slot = match name.to_ascii_lowercase().as_str() {
            "semimajoraxis" => &mut self.semi_major_axis_um,
            "semiminoraxis" => &mut self.semi_minor_axis_um,
            "xoffset" => &mut self.x_offset_um,
            "yoffset" => &mut self.y_offset_um,
            "focaldistance" => &mut self.focal_distance_um,
            "transverseaxis" => &mut self.transverse_axis_um,
            "conjugateaxis" => &mut self.conjugate_axis_um,
            "semiaxis1" => &mut self.semi_axis1_um,
            "semiaxis2" => &mut self.semi_axis2_um,
            "semiaxis3" => &mut self.semi_axis3_um,
            "revolutionradius" => &mut self.revolution_radius_um,
            "majorradius" => &mut self.major_radius_um,
            "minorradius" => &mut self.minor_radius_um,
            "rectanglelength" => &mut self.rectangle_length_um,
            "rectanglewidth" => &mut self.rectangle_width_um,
            "baselength" => &mut self.base_length_um,
            "basewidth" => &mut self.base_width_um,
            _ => return false,
        };
        *slot = Some(value);
        true
    }

    pub fn inherit_from(&mut self, base: &Self) {
        macro_rules! inherit {
            ($($field:ident),+ $(,)?) => {
                $(if self.$field.is_none() {
                    self.$field = base.$field;
                })+
            };
        }
        inherit!(
            semi_major_axis_um,
            semi_minor_axis_um,
            x_offset_um,
            y_offset_um,
            focal_distance_um,
            transverse_axis_um,
            conjugate_axis_um,
            semi_axis1_um,
            semi_axis2_um,
            semi_axis3_um,
            revolution_radius_um,
            major_radius_um,
            minor_radius_um,
            rectangle_length_um,
            rectangle_width_um,
            base_length_um,
            base_width_um,
        );
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeometryTopologyRelation {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub endpoints: Vec<String>,
}

/// Concrete topology references extracted from a ShapeItems usage.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeometryTopology {
    #[serde(default)]
    pub members: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub bindings: Vec<GeometryTopologyRelation>,
    #[serde(default)]
    pub connections: Vec<GeometryTopologyRelation>,
}

/// Constructive Solid Geometry (CSG) boolean role of a shape inside an assembly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum CsgRole {
    #[default]
    Solid,
    /// Subtracted volume (e.g., member of `differencesOf` after the base solid).
    Cutout,
    /// Intersecting volume (e.g., member of `intersectionsOf`).
    Intersection,
}

/// Identity 3×3 rotation matrix scaled by `1_000_000` (fixed-point so `GeometryItem` preserves `Eq`).
pub fn identity_rotation_micro() -> [[i64; 3]; 3] {
    [[1_000_000, 0, 0], [0, 1_000_000, 0], [0, 0, 1_000_000]]
}

/// Extracted spatial/shape geometry item storing lengths in integer micrometers (`i64`) so
/// `DefinitionGraph` preserves `Eq`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeometryItem {
    pub id: ElementId,
    pub owner_id: ElementId,
    pub name: String,
    pub shape_kind: ShapeKind,
    #[serde(default)]
    pub source_type: String,
    pub length_um: Option<i64>,
    pub width_um: Option<i64>,
    pub height_um: Option<i64>,
    pub radius_um: Option<i64>,
    #[serde(default)]
    pub position_um: [i64; 3],
    #[serde(default = "identity_rotation_micro")]
    pub rotation_micro: [[i64; 3]; 3],
    #[serde(default)]
    pub box_corner_origin: bool,
    #[serde(default)]
    pub is_definition_template: bool,
    #[serde(default)]
    pub csg_role: CsgRole,
    #[serde(default)]
    pub raw_dimensions: BTreeMap<String, String>,
    #[serde(default)]
    pub parameters: GeometryParameters,
    #[serde(default)]
    pub topology: GeometryTopology,
    pub span: Span,
}

impl GeometryItem {
    pub fn length_m(&self) -> Option<f64> {
        self.length_um.map(|um| um as f64 / 1_000_000.0)
    }

    pub fn width_m(&self) -> Option<f64> {
        self.width_um.map(|um| um as f64 / 1_000_000.0)
    }

    pub fn height_m(&self) -> Option<f64> {
        self.height_um.map(|um| um as f64 / 1_000_000.0)
    }

    pub fn radius_m(&self) -> Option<f64> {
        self.radius_um.map(|um| um as f64 / 1_000_000.0)
    }

    pub fn parameter_um(&self, name: &str) -> Option<i64> {
        match name.to_ascii_lowercase().as_str() {
            "length" | "depth" => self.length_um,
            "width" | "breadth" => self.width_um,
            "height" => self.height_um,
            "radius" => self.radius_um,
            "diameter" => self.radius_um.map(|r| r * 2),
            _ => self.parameters.get_um(name),
        }
    }

    pub fn inherit_dimensions_from(&mut self, base: &Self) {
        if self.length_um.is_none() {
            self.length_um = base.length_um;
        }
        if self.width_um.is_none() {
            self.width_um = base.width_um;
        }
        if self.height_um.is_none() {
            self.height_um = base.height_um;
        }
        if self.radius_um.is_none() {
            self.radius_um = base.radius_um;
        }
        self.parameters.inherit_from(&base.parameters);
        for (key, value) in &base.raw_dimensions {
            self.raw_dimensions
                .entry(key.clone())
                .or_insert_with(|| value.clone());
        }
        for (key, value) in &base.topology.members {
            self.topology
                .members
                .entry(key.clone())
                .or_insert_with(|| value.clone());
        }
    }

    pub fn position_m(&self) -> [f64; 3] {
        [
            self.position_um[0] as f64 / 1_000_000.0,
            self.position_um[1] as f64 / 1_000_000.0,
            self.position_um[2] as f64 / 1_000_000.0,
        ]
    }

    pub fn rotation_matrix(&self) -> [[f64; 3]; 3] {
        let mut m = [[0.0; 3]; 3];
        for r in 0..3 {
            for c in 0..3 {
                m[r][c] = self.rotation_micro[r][c] as f64 / 1_000_000.0;
            }
        }
        m
    }

    /// Computes a fixed-point 3×3 right-handed rotation matrix from an axis and angle in degrees
    /// using Rodrigues' rotation formula.
    pub fn rotation_from_axis_angle(axis: [f64; 3], angle_deg: f64) -> [[i64; 3]; 3] {
        let norm = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
        if norm < 1e-12 || !norm.is_finite() || !angle_deg.is_finite() {
            return identity_rotation_micro();
        }
        let kx = axis[0] / norm;
        let ky = axis[1] / norm;
        let kz = axis[2] / norm;
        let (s, c) = angle_deg.to_radians().sin_cos();
        let t = 1.0 - c;
        let raw = [
            [c + kx * kx * t, kx * ky * t - kz * s, kx * kz * t + ky * s],
            [ky * kx * t + kz * s, c + ky * ky * t, ky * kz * t - kx * s],
            [kz * kx * t - ky * s, kz * ky * t + kx * s, c + kz * kz * t],
        ];
        let mut out = [[0i64; 3]; 3];
        for r in 0..3 {
            for col in 0..3 {
                out[r][col] = (raw[r][col] * 1_000_000.0).round() as i64;
            }
        }
        out
    }

    /// Composes two fixed-point 3×3 rotation matrices (`a * b`).
    pub fn multiply_rotation(a: [[i64; 3]; 3], b: [[i64; 3]; 3]) -> [[i64; 3]; 3] {
        let mut out = [[0i64; 3]; 3];
        for r in 0..3 {
            for c in 0..3 {
                let mut sum = 0.0f64;
                for k in 0..3 {
                    sum += (a[r][k] as f64 / 1_000_000.0) * (b[k][c] as f64 / 1_000_000.0);
                }
                out[r][c] = (sum * 1_000_000.0).round() as i64;
            }
        }
        out
    }

    /// Transforms a local direction vector by `rotation_micro` (without translation).
    pub fn transform_dir(&self, local: [f64; 3]) -> [f64; 3] {
        let m = self.rotation_matrix();
        [
            m[0][0] * local[0] + m[0][1] * local[1] + m[0][2] * local[2],
            m[1][0] * local[0] + m[1][1] * local[1] + m[1][2] * local[2],
            m[2][0] * local[0] + m[2][1] * local[1] + m[2][2] * local[2],
        ]
    }

    /// Transforms a local 3D point (in meters) into world coordinates (`R * local + position_m`).
    pub fn transform_point_m(&self, local: [f64; 3]) -> [f64; 3] {
        let rot = self.transform_dir(local);
        let pos = self.position_m();
        [rot[0] + pos[0], rot[1] + pos[1], rot[2] + pos[2]]
    }

    /// Composes a parent rigid-body transform `(parent_pos_um, parent_rot_micro)` in front of
    /// this item's local transform: `p' = R_p * p + t_p`, `R' = R_p * R`.
    pub fn apply_parent_transform(
        &mut self,
        parent_pos_um: [i64; 3],
        parent_rot_micro: [[i64; 3]; 3],
    ) {
        let p = [
            self.position_um[0] as f64,
            self.position_um[1] as f64,
            self.position_um[2] as f64,
        ];
        let mut rotated = [0.0f64; 3];
        for r in 0..3 {
            rotated[r] = (parent_rot_micro[r][0] as f64 / 1_000_000.0) * p[0]
                + (parent_rot_micro[r][1] as f64 / 1_000_000.0) * p[1]
                + (parent_rot_micro[r][2] as f64 / 1_000_000.0) * p[2];
        }
        self.position_um = [
            parent_pos_um[0] + rotated[0].round() as i64,
            parent_pos_um[1] + rotated[1].round() as i64,
            parent_pos_um[2] + rotated[2].round() as i64,
        ];
        self.rotation_micro = Self::multiply_rotation(parent_rot_micro, self.rotation_micro);
    }
}
