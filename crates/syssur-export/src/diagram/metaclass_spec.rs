//! Declarative OMG SysML v2.0 Section 8.3 → Section 8.2.3 mapping table.
//!
//! Single source of truth connecting every concrete `uml:Class` metaclass in
//! `docs/ptc-25-02-15.xmi` (89 concrete metaclasses) to its normative graphical
//! role, shape, stereotype, and binary-edge behavior.

use syssur_layout::NodeShape;
use syssur_model::{RelationshipKind, SysmlElementKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineStyle {
    Solid,
    Dashed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeArrowSpec {
    None,
    OpenV,
    FilledTriangle,
    HollowTriangle,
    HollowTriangleColon,
    HollowTriangleBar,
    HollowTriangleDoubleColon,
    FilledDiamondStart,
    HollowDiamondStart,
    CirclePlusStart,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EdgeVisualSpec {
    pub line: LineStyle,
    pub arrow: EdgeArrowSpec,
    pub default_label: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetaclassRole {
    Node,
    EdgeOrNode,
    Membership,
    Relationship,
    Expression,
}

#[derive(Clone, Copy, Debug)]
pub struct MetaclassSpec {
    pub metaclass: &'static str,
    pub role: MetaclassRole,
    pub is_def: bool,
    pub shape: NodeShape,
    pub stereotype: &'static str,
    pub edge_when_binary: bool,
}

const fn node_spec(
    metaclass: &'static str,
    is_def: bool,
    shape: NodeShape,
    stereotype: &'static str,
) -> MetaclassSpec {
    MetaclassSpec {
        metaclass,
        role: MetaclassRole::Node,
        is_def,
        shape,
        stereotype,
        edge_when_binary: false,
    }
}

const fn edge_or_node_spec(
    metaclass: &'static str,
    is_def: bool,
    shape: NodeShape,
    stereotype: &'static str,
    edge_when_binary: bool,
) -> MetaclassSpec {
    MetaclassSpec {
        metaclass,
        role: MetaclassRole::EdgeOrNode,
        is_def,
        shape,
        stereotype,
        edge_when_binary,
    }
}

const fn membership_spec(
    metaclass: &'static str,
    shape: NodeShape,
    stereotype: &'static str,
) -> MetaclassSpec {
    MetaclassSpec {
        metaclass,
        role: MetaclassRole::Membership,
        is_def: false,
        shape,
        stereotype,
        edge_when_binary: false,
    }
}

const fn relationship_spec(metaclass: &'static str, stereotype: &'static str) -> MetaclassSpec {
    MetaclassSpec {
        metaclass,
        role: MetaclassRole::Relationship,
        is_def: false,
        shape: NodeShape::GenericElement,
        stereotype,
        edge_when_binary: true,
    }
}

const fn expression_spec(metaclass: &'static str, stereotype: &'static str) -> MetaclassSpec {
    MetaclassSpec {
        metaclass,
        role: MetaclassRole::Expression,
        is_def: false,
        shape: NodeShape::GenericElement,
        stereotype,
        edge_when_binary: false,
    }
}

/// Complete registry of all 89 concrete `uml:Class` metaclasses from
/// `docs/ptc-25-02-15.xmi` (OMG SysML v2.0 Section 8.3) plus core KerML/package
/// constructs used by diagrams.
pub const OMG_8_3_METACLASS_SPECS: &[MetaclassSpec] = &[
    // Generic Definition / Usage (8.2.3.6)
    node_spec("Definition", true, NodeShape::GenericElement, "«def»"),
    node_spec("Usage", false, NodeShape::GenericElement, "«element»"),
    node_spec("ReferenceUsage", false, NodeShape::GenericElement, "«ref»"),
    // Attributes (8.2.3.7)
    node_spec(
        "AttributeDefinition",
        true,
        NodeShape::GenericElement,
        "«attribute def»",
    ),
    node_spec(
        "AttributeUsage",
        false,
        NodeShape::GenericElement,
        "«attribute»",
    ),
    // Enumerations (8.2.3.8)
    node_spec(
        "EnumerationDefinition",
        true,
        NodeShape::GenericElement,
        "«enumeration def»",
    ),
    node_spec(
        "EnumerationUsage",
        false,
        NodeShape::GenericElement,
        "«enum»",
    ),
    // Occurrences (8.2.3.9)
    node_spec(
        "OccurrenceDefinition",
        true,
        NodeShape::GenericElement,
        "«occurrence def»",
    ),
    node_spec(
        "OccurrenceUsage",
        false,
        NodeShape::GenericElement,
        "«occurrence»",
    ),
    node_spec(
        "EventOccurrenceUsage",
        false,
        NodeShape::GenericElement,
        "«event occurrence»",
    ),
    // Items (8.2.3.10)
    node_spec(
        "ItemDefinition",
        true,
        NodeShape::GenericElement,
        "«item def»",
    ),
    node_spec("ItemUsage", false, NodeShape::GenericElement, "«item»"),
    // Parts (8.2.3.11)
    node_spec("PartDefinition", true, NodeShape::PartBlock, "«part def»"),
    node_spec("PartUsage", false, NodeShape::PartBlock, "«part»"),
    // Ports (8.2.3.12)
    node_spec(
        "PortDefinition",
        true,
        NodeShape::GenericElement,
        "«port def»",
    ),
    node_spec(
        "ConjugatedPortDefinition",
        true,
        NodeShape::GenericElement,
        "«port def»",
    ),
    node_spec("PortUsage", false, NodeShape::GenericElement, "«port»"),
    relationship_spec("PortConjugation", "~"),
    relationship_spec("ConjugatedPortTyping", "~"),
    // Connections & Bindings & Successions (8.2.3.13)
    node_spec(
        "ConnectionDefinition",
        true,
        NodeShape::GenericElement,
        "«connection def»",
    ),
    edge_or_node_spec(
        "ConnectionUsage",
        false,
        NodeShape::GenericElement,
        "«connection»",
        true,
    ),
    edge_or_node_spec(
        "BindingConnectorAsUsage",
        false,
        NodeShape::GenericElement,
        "=",
        true,
    ),
    edge_or_node_spec(
        "SuccessionAsUsage",
        false,
        NodeShape::GenericElement,
        "«then»",
        true,
    ),
    // Interfaces (8.2.3.14)
    node_spec(
        "InterfaceDefinition",
        true,
        NodeShape::GenericElement,
        "«interface def»",
    ),
    edge_or_node_spec(
        "InterfaceUsage",
        false,
        NodeShape::GenericElement,
        "«interface»",
        true,
    ),
    // Allocations (8.2.3.15)
    node_spec(
        "AllocationDefinition",
        true,
        NodeShape::GenericElement,
        "«allocation def»",
    ),
    edge_or_node_spec(
        "AllocationUsage",
        false,
        NodeShape::GenericElement,
        "«allocate»",
        true,
    ),
    // Flows (8.2.3.16)
    node_spec(
        "FlowDefinition",
        true,
        NodeShape::GenericElement,
        "«flow def»",
    ),
    edge_or_node_spec(
        "FlowUsage",
        false,
        NodeShape::GenericElement,
        "«flow»",
        true,
    ),
    edge_or_node_spec(
        "SuccessionFlowUsage",
        false,
        NodeShape::GenericElement,
        "«succession flow»",
        true,
    ),
    // Actions & Control Nodes (8.2.3.17)
    node_spec(
        "ActionDefinition",
        true,
        NodeShape::ActionBox,
        "«action def»",
    ),
    node_spec("ActionUsage", false, NodeShape::ActionBox, "«action»"),
    node_spec(
        "PerformActionUsage",
        false,
        NodeShape::ActionBox,
        "«perform action»",
    ),
    node_spec(
        "AcceptActionUsage",
        false,
        NodeShape::ActionBox,
        "«accept action»",
    ),
    node_spec(
        "SendActionUsage",
        false,
        NodeShape::ActionBox,
        "«send action»",
    ),
    node_spec(
        "AssignmentActionUsage",
        false,
        NodeShape::ActionBox,
        "«assign»",
    ),
    node_spec(
        "TerminateActionUsage",
        false,
        NodeShape::TerminateCross,
        "«terminate»",
    ),
    node_spec("IfActionUsage", false, NodeShape::ActionBox, "«if»"),
    node_spec(
        "WhileLoopActionUsage",
        false,
        NodeShape::ActionBox,
        "«loop»",
    ),
    node_spec("ForLoopActionUsage", false, NodeShape::ActionBox, "«loop»"),
    node_spec("DecisionNode", false, NodeShape::DecideDiamond, "«Decide»"),
    node_spec("MergeNode", false, NodeShape::MergeDiamond, "«Merge»"),
    node_spec("ForkNode", false, NodeShape::ForkJoinBar, "«Fork»"),
    node_spec("JoinNode", false, NodeShape::ForkJoinBar, "«Join»"),
    // States & Transitions (8.2.3.18)
    node_spec("StateDefinition", true, NodeShape::StateBox, "«state def»"),
    node_spec("StateUsage", false, NodeShape::StateBox, "«state»"),
    node_spec(
        "ExhibitStateUsage",
        false,
        NodeShape::StateBox,
        "«exhibit state»",
    ),
    edge_or_node_spec(
        "TransitionUsage",
        false,
        NodeShape::GenericElement,
        "",
        true,
    ),
    membership_spec("StateSubactionMembership", NodeShape::ActionBox, "«action»"),
    membership_spec(
        "TransitionFeatureMembership",
        NodeShape::GenericElement,
        "«transition»",
    ),
    expression_spec("TriggerInvocationExpression", "«trigger»"),
    // Calculations (8.2.3.19)
    node_spec(
        "CalculationDefinition",
        true,
        NodeShape::GenericElement,
        "«calc def»",
    ),
    node_spec(
        "CalculationUsage",
        false,
        NodeShape::GenericElement,
        "«calc»",
    ),
    // Constraints (8.2.3.20)
    node_spec(
        "ConstraintDefinition",
        true,
        NodeShape::ConstraintCard,
        "«constraint def»",
    ),
    node_spec(
        "ConstraintUsage",
        false,
        NodeShape::ConstraintCard,
        "«constraint»",
    ),
    node_spec(
        "AssertConstraintUsage",
        false,
        NodeShape::ConstraintCard,
        "«assert constraint»",
    ),
    // Requirements (8.2.3.21)
    node_spec(
        "RequirementDefinition",
        true,
        NodeShape::RequirementCard,
        "«requirement def»",
    ),
    node_spec(
        "RequirementUsage",
        false,
        NodeShape::RequirementCard,
        "«requirement»",
    ),
    edge_or_node_spec(
        "SatisfyRequirementUsage",
        false,
        NodeShape::RequirementCard,
        "«satisfy»",
        true,
    ),
    node_spec(
        "ConcernDefinition",
        true,
        NodeShape::ConstraintCard,
        "«concern def»",
    ),
    node_spec(
        "ConcernUsage",
        false,
        NodeShape::ConstraintCard,
        "«concern»",
    ),
    membership_spec("SubjectMembership", NodeShape::GenericElement, "«subject»"),
    membership_spec("ActorMembership", NodeShape::ActorStickFigure, "«actor»"),
    membership_spec(
        "StakeholderMembership",
        NodeShape::GenericElement,
        "«stakeholder»",
    ),
    membership_spec(
        "ObjectiveMembership",
        NodeShape::GenericElement,
        "«objective»",
    ),
    membership_spec(
        "RequirementConstraintMembership",
        NodeShape::ConstraintCard,
        "«constraint»",
    ),
    membership_spec(
        "FramedConcernMembership",
        NodeShape::ConstraintCard,
        "«frame»",
    ),
    membership_spec(
        "RequirementVerificationMembership",
        NodeShape::GenericElement,
        "«verify»",
    ),
    // Cases / Analysis / Verification / Use Cases (8.2.3.22–8.2.3.25)
    node_spec(
        "CaseDefinition",
        true,
        NodeShape::GenericElement,
        "«case def»",
    ),
    node_spec("CaseUsage", false, NodeShape::GenericElement, "«case»"),
    node_spec(
        "AnalysisCaseDefinition",
        true,
        NodeShape::GenericElement,
        "«analysis def»",
    ),
    node_spec(
        "AnalysisCaseUsage",
        false,
        NodeShape::GenericElement,
        "«analysis»",
    ),
    node_spec(
        "VerificationCaseDefinition",
        true,
        NodeShape::GenericElement,
        "«verification def»",
    ),
    node_spec(
        "VerificationCaseUsage",
        false,
        NodeShape::GenericElement,
        "«verification»",
    ),
    node_spec(
        "UseCaseDefinition",
        true,
        NodeShape::CaseOval,
        "«use case def»",
    ),
    node_spec("UseCaseUsage", false, NodeShape::CaseOval, "«use case»"),
    edge_or_node_spec(
        "IncludeUseCaseUsage",
        false,
        NodeShape::CaseOval,
        "«use case»",
        true,
    ),
    // Views, Viewpoints, Renderings (8.2.3.26)
    node_spec(
        "ViewDefinition",
        true,
        NodeShape::GenericElement,
        "«view def»",
    ),
    node_spec("ViewUsage", false, NodeShape::GenericElement, "«view»"),
    node_spec(
        "ViewpointDefinition",
        true,
        NodeShape::GenericElement,
        "«viewpoint def»",
    ),
    node_spec(
        "ViewpointUsage",
        false,
        NodeShape::GenericElement,
        "«viewpoint»",
    ),
    node_spec(
        "RenderingDefinition",
        true,
        NodeShape::GenericElement,
        "«rendering def»",
    ),
    node_spec(
        "RenderingUsage",
        false,
        NodeShape::GenericElement,
        "«rendering»",
    ),
    membership_spec(
        "ViewRenderingMembership",
        NodeShape::GenericElement,
        "«render»",
    ),
    relationship_spec("MembershipExpose", "«expose»"),
    relationship_spec("NamespaceExpose", "«expose»"),
    // Metadata (8.2.3.27)
    node_spec(
        "MetadataDefinition",
        true,
        NodeShape::GenericElement,
        "«metadata def»",
    ),
    node_spec("MetadataUsage", false, NodeShape::CommentNote, "«metadata»"),
    // Variability membership
    membership_spec("VariantMembership", NodeShape::GenericElement, "«variant»"),
    // Core KerML / Package / Annotation support entries used in diagrams (8.2.3.3–8.2.3.5)
    node_spec("Package", false, NodeShape::PackageFolder, "«package»"),
    node_spec("Comment", false, NodeShape::CommentNote, "«comment»"),
    node_spec(
        "TextualRepresentation",
        false,
        NodeShape::CommentNote,
        "«rep»",
    ),
    node_spec("Alias", false, NodeShape::GenericElement, "«alias»"),
    relationship_spec("Dependency", "«dependency»"),
    relationship_spec("Import", "«import»"),
    membership_spec("Filter", NodeShape::GenericElement, "«filter»"),
];

const FALLBACK_SPEC: MetaclassSpec =
    node_spec("Usage", false, NodeShape::GenericElement, "«element»");

pub fn spec_for_metaclass(name: &str) -> Option<&'static MetaclassSpec> {
    OMG_8_3_METACLASS_SPECS.iter().find(|s| s.metaclass == name)
}

pub fn metaclass_for_generic(kind: SysmlElementKind, is_def: bool) -> &'static str {
    match (kind, is_def) {
        (SysmlElementKind::Constraint, true) => "ConstraintDefinition",
        (SysmlElementKind::Constraint, false) => "ConstraintUsage",
        (SysmlElementKind::AssertConstraint, _) => "AssertConstraintUsage",
        (SysmlElementKind::Concern, true) => "ConcernDefinition",
        (SysmlElementKind::Concern, false) => "ConcernUsage",
        (SysmlElementKind::UseCase, true) => "UseCaseDefinition",
        (SysmlElementKind::UseCase, false) => "UseCaseUsage",
        (SysmlElementKind::IncludeUseCase, _) => "IncludeUseCaseUsage",
        (SysmlElementKind::Actor, _) => "ActorMembership",
        (SysmlElementKind::Subject, _) => "SubjectMembership",
        (SysmlElementKind::Stakeholder, _) => "StakeholderMembership",
        (SysmlElementKind::AnalysisCase, true) => "AnalysisCaseDefinition",
        (SysmlElementKind::AnalysisCase, false) => "AnalysisCaseUsage",
        (SysmlElementKind::VerificationCase, true) => "VerificationCaseDefinition",
        (SysmlElementKind::VerificationCase, false) => "VerificationCaseUsage",
        (SysmlElementKind::Case, true) => "CaseDefinition",
        (SysmlElementKind::Case, false) => "CaseUsage",
        (SysmlElementKind::Item, true) => "ItemDefinition",
        (SysmlElementKind::Item, false) => "ItemUsage",
        (SysmlElementKind::Attribute, true) => "AttributeDefinition",
        (SysmlElementKind::Attribute, false) => "AttributeUsage",
        (SysmlElementKind::Enum, true) => "EnumerationDefinition",
        (SysmlElementKind::Enum, false) => "EnumerationUsage",
        (SysmlElementKind::Occurrence, true) => "OccurrenceDefinition",
        (SysmlElementKind::Occurrence, false)
        | (SysmlElementKind::Timeslice | SysmlElementKind::Snapshot, _) => "OccurrenceUsage",
        (SysmlElementKind::EventOccurrence, _) => "EventOccurrenceUsage",
        (SysmlElementKind::Calc, true) => "CalculationDefinition",
        (SysmlElementKind::Calc, false) => "CalculationUsage",
        (SysmlElementKind::Interface, true) => "InterfaceDefinition",
        (SysmlElementKind::Interface, false) => "InterfaceUsage",
        (SysmlElementKind::Viewpoint, true) => "ViewpointDefinition",
        (SysmlElementKind::Viewpoint, false) => "ViewpointUsage",
        (SysmlElementKind::Rendering, true) => "RenderingDefinition",
        (SysmlElementKind::Rendering, false) => "RenderingUsage",
        (SysmlElementKind::Metadata, true) => "MetadataDefinition",
        (SysmlElementKind::Metadata, false) => "MetadataUsage",
        (SysmlElementKind::Allocation, true) => "AllocationDefinition",
        (SysmlElementKind::Allocation, false) => "AllocationUsage",
        (SysmlElementKind::Connection, true) => "ConnectionDefinition",
        (SysmlElementKind::Connection, false) => "ConnectionUsage",
        (SysmlElementKind::Flow, true) => "FlowDefinition",
        (SysmlElementKind::Flow, false) => "FlowUsage",
        (SysmlElementKind::PerformAction, _) => "PerformActionUsage",
        (SysmlElementKind::SendAction, _) => "SendActionUsage",
        (SysmlElementKind::AcceptAction, _) => "AcceptActionUsage",
        (SysmlElementKind::AssignAction, _) => "AssignmentActionUsage",
        (SysmlElementKind::LoopAction, _) => "WhileLoopActionUsage",
        (SysmlElementKind::IfAction, _) => "IfActionUsage",
        (SysmlElementKind::TerminateAction, _) => "TerminateActionUsage",
        (SysmlElementKind::ExhibitState, _) => "ExhibitStateUsage",
        (SysmlElementKind::Comment, _) => "Comment",
        (SysmlElementKind::TextualRep, _) => "TextualRepresentation",
        (SysmlElementKind::Alias, _) => "Alias",
        (SysmlElementKind::Filter, _) => "Filter",
        _ => "Usage",
    }
}

pub fn spec_for_generic(kind: SysmlElementKind, is_def: bool) -> &'static MetaclassSpec {
    let mc = metaclass_for_generic(kind, is_def);
    spec_for_metaclass(mc).unwrap_or(&FALLBACK_SPEC)
}

/// Normative OMG SysML v2.0 Section 8.2.3 clause for a Section 8.3 metaclass.
pub fn clause_for_metaclass(metaclass: &str) -> &'static str {
    match metaclass {
        "Dependency" => "8.2.3.3",
        "Comment" | "Documentation" | "TextualRepresentation" => "8.2.3.4",
        "Package" | "LibraryPackage" | "Alias" | "Import" => "8.2.3.5",
        "AttributeDefinition" | "AttributeUsage" => "8.2.3.7",
        "EnumerationDefinition" | "EnumerationUsage" => "8.2.3.8",
        "OccurrenceDefinition" | "OccurrenceUsage" | "EventOccurrenceUsage" => "8.2.3.9",
        "ItemDefinition" | "ItemUsage" => "8.2.3.10",
        "PartDefinition" | "PartUsage" => "8.2.3.11",
        "PortDefinition"
        | "PortUsage"
        | "ConjugatedPortDefinition"
        | "PortConjugation"
        | "ConjugatedPortTyping" => "8.2.3.12",
        "ConnectionDefinition" | "ConnectionUsage" | "BindingConnectorAsUsage" => "8.2.3.13",
        "InterfaceDefinition" | "InterfaceUsage" => "8.2.3.14",
        "AllocationDefinition" | "AllocationUsage" => "8.2.3.15",
        "FlowDefinition" | "FlowUsage" | "SuccessionFlowUsage" => "8.2.3.16",
        "ActionDefinition"
        | "ActionUsage"
        | "PerformActionUsage"
        | "AcceptActionUsage"
        | "SendActionUsage"
        | "AssignmentActionUsage"
        | "IfActionUsage"
        | "WhileLoopActionUsage"
        | "ForLoopActionUsage"
        | "TerminateActionUsage"
        | "ForkNode"
        | "JoinNode"
        | "DecisionNode"
        | "MergeNode" => "8.2.3.17",
        "StateDefinition" | "StateUsage" | "ExhibitStateUsage" | "TransitionUsage" => "8.2.3.18",
        "CalculationDefinition" | "CalculationUsage" => "8.2.3.19",
        "ConstraintDefinition" | "ConstraintUsage" | "AssertConstraintUsage" => "8.2.3.20",
        "RequirementDefinition"
        | "RequirementUsage"
        | "SatisfyRequirementUsage"
        | "ConcernDefinition"
        | "ConcernUsage" => "8.2.3.21",
        "CaseDefinition" | "CaseUsage" => "8.2.3.22",
        "AnalysisCaseDefinition" | "AnalysisCaseUsage" => "8.2.3.23",
        "VerificationCaseDefinition" | "VerificationCaseUsage" => "8.2.3.24",
        "UseCaseDefinition" | "UseCaseUsage" | "IncludeUseCaseUsage" => "8.2.3.25",
        "ViewDefinition"
        | "ViewUsage"
        | "ViewpointDefinition"
        | "ViewpointUsage"
        | "RenderingDefinition"
        | "RenderingUsage" => "8.2.3.26",
        "MetadataDefinition" | "MetadataUsage" => "8.2.3.27",
        _ => "8.2.3.6",
    }
}

/// Allowed normative graphical compartments (derived from `SysML-graphical-bnf.kgbnf`).
pub fn allowed_compartments_for_metaclass(metaclass: &str) -> &'static [&'static str] {
    match metaclass {
        "PartDefinition" | "PartUsage" => &[
            "attributes-compartment",
            "parts-compartment",
            "ports-compartment",
            "actions-compartment",
            "states-compartment",
            "constraints-compartment",
            "documentation-compartment",
        ],
        "StateDefinition" | "StateUsage" => &[
            "entry-action-1",
            "do-action",
            "exit-action",
            "states-compartment",
            "attributes-compartment",
            "constraints-compartment",
            "documentation-compartment",
        ],
        "ActionDefinition" | "ActionUsage" => &[
            "actions-compartment",
            "directed-features-compartment",
            "attributes-compartment",
            "constraints-compartment",
            "documentation-compartment",
        ],
        "RequirementDefinition" | "RequirementUsage" => &[
            "assume-constraints-compartment",
            "require-constraints-compartment",
            "attributes-compartment",
            "frames-compartment",
            "actors-compartment",
            "stakeholders-compartment",
            "documentation-compartment",
        ],
        "ViewDefinition" | "ViewUsage" => &[
            "exposes-compartment",
            "filters-compartment",
            "documentation-compartment",
        ],
        _ => &["attributes-compartment", "documentation-compartment"],
    }
}

/// Single normative edge visual style table shared by SVG export and interactive canvas.
pub const fn edge_style_for(kind: RelationshipKind) -> EdgeVisualSpec {
    match kind {
        RelationshipKind::Connection => EdgeVisualSpec {
            line: LineStyle::Solid,
            arrow: EdgeArrowSpec::None,
            default_label: None,
        },
        RelationshipKind::Interface => EdgeVisualSpec {
            line: LineStyle::Solid,
            arrow: EdgeArrowSpec::None,
            default_label: None,
        },
        RelationshipKind::Binding => EdgeVisualSpec {
            line: LineStyle::Solid,
            arrow: EdgeArrowSpec::None,
            default_label: Some("="),
        },
        RelationshipKind::Annotation => EdgeVisualSpec {
            line: LineStyle::Dashed,
            arrow: EdgeArrowSpec::None,
            default_label: None,
        },
        RelationshipKind::Flow => EdgeVisualSpec {
            line: LineStyle::Solid,
            arrow: EdgeArrowSpec::FilledTriangle,
            default_label: Some("«flow»"),
        },
        RelationshipKind::SuccessionFlow => EdgeVisualSpec {
            line: LineStyle::Dashed,
            arrow: EdgeArrowSpec::FilledTriangle,
            default_label: Some("«succession flow»"),
        },
        RelationshipKind::Message => EdgeVisualSpec {
            line: LineStyle::Solid,
            arrow: EdgeArrowSpec::FilledTriangle,
            default_label: None,
        },
        RelationshipKind::Causation => EdgeVisualSpec {
            line: LineStyle::Solid,
            arrow: EdgeArrowSpec::FilledTriangle,
            default_label: Some("«causation»"),
        },
        RelationshipKind::Specialization => EdgeVisualSpec {
            line: LineStyle::Solid,
            arrow: EdgeArrowSpec::HollowTriangle,
            default_label: None,
        },
        RelationshipKind::FeatureTyping => EdgeVisualSpec {
            line: LineStyle::Solid,
            arrow: EdgeArrowSpec::HollowTriangleColon,
            default_label: None,
        },
        RelationshipKind::Composition => EdgeVisualSpec {
            line: LineStyle::Solid,
            arrow: EdgeArrowSpec::FilledDiamondStart,
            default_label: None,
        },
        RelationshipKind::Membership => EdgeVisualSpec {
            line: LineStyle::Solid,
            arrow: EdgeArrowSpec::CirclePlusStart,
            default_label: None,
        },
        RelationshipKind::ReferenceMembership => EdgeVisualSpec {
            line: LineStyle::Solid,
            arrow: EdgeArrowSpec::HollowDiamondStart,
            default_label: None,
        },
        RelationshipKind::Allocate => EdgeVisualSpec {
            line: LineStyle::Solid,
            arrow: EdgeArrowSpec::OpenV,
            default_label: Some("«allocate»"),
        },
        RelationshipKind::Transition => EdgeVisualSpec {
            line: LineStyle::Solid,
            arrow: EdgeArrowSpec::OpenV,
            default_label: None,
        },
        RelationshipKind::Succession => EdgeVisualSpec {
            line: LineStyle::Dashed,
            arrow: EdgeArrowSpec::OpenV,
            default_label: Some("«then»"),
        },
        RelationshipKind::Dependency => EdgeVisualSpec {
            line: LineStyle::Dashed,
            arrow: EdgeArrowSpec::OpenV,
            default_label: Some("«dependency»"),
        },
        RelationshipKind::Import => EdgeVisualSpec {
            line: LineStyle::Dashed,
            arrow: EdgeArrowSpec::OpenV,
            default_label: Some("«import»"),
        },
        RelationshipKind::Expose => EdgeVisualSpec {
            line: LineStyle::Dashed,
            arrow: EdgeArrowSpec::OpenV,
            default_label: Some("«expose»"),
        },
        RelationshipKind::Include => EdgeVisualSpec {
            line: LineStyle::Solid,
            arrow: EdgeArrowSpec::OpenV,
            default_label: Some("«include»"),
        },
        RelationshipKind::Frame => EdgeVisualSpec {
            line: LineStyle::Solid,
            arrow: EdgeArrowSpec::OpenV,
            default_label: Some("«frame»"),
        },
        RelationshipKind::Satisfy => EdgeVisualSpec {
            line: LineStyle::Solid,
            arrow: EdgeArrowSpec::OpenV,
            default_label: Some("«satisfy»"),
        },
        RelationshipKind::Verify => EdgeVisualSpec {
            line: LineStyle::Solid,
            arrow: EdgeArrowSpec::OpenV,
            default_label: Some("«verify»"),
        },
        RelationshipKind::Derivation => EdgeVisualSpec {
            line: LineStyle::Dashed,
            arrow: EdgeArrowSpec::OpenV,
            default_label: Some("«derivation»"),
        },
        RelationshipKind::Refinement => EdgeVisualSpec {
            line: LineStyle::Dashed,
            arrow: EdgeArrowSpec::OpenV,
            default_label: Some("«refine»"),
        },
        RelationshipKind::Subsetting => EdgeVisualSpec {
            line: LineStyle::Solid,
            arrow: EdgeArrowSpec::HollowTriangle,
            default_label: None,
        },
        RelationshipKind::Redefinition => EdgeVisualSpec {
            line: LineStyle::Solid,
            arrow: EdgeArrowSpec::HollowTriangleBar,
            default_label: None,
        },
        RelationshipKind::ReferenceSubsetting => EdgeVisualSpec {
            line: LineStyle::Solid,
            arrow: EdgeArrowSpec::HollowTriangleDoubleColon,
            default_label: None,
        },
    }
}
