use crate::SourceDialect;
use std::collections::BTreeMap;

/// Normalized UML4SysML element metaclass categories relevant to OMG Part 2b.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum V1Kind {
    Model,
    Package,
    Class,
    Association,
    AssociationClass,
    DataType,
    PrimitiveType,
    Enumeration,
    EnumerationLiteral,
    Signal,
    Property,
    Port,
    Connector,
    InformationFlow,
    InformationItem,
    Dependency,
    Abstraction,
    Realization,
    Usage,
    Constraint,
    InstanceSpecification,
    Slot,
    Comment,
    Operation,
    Parameter,
    StateMachine,
    Region,
    State,
    FinalState,
    Pseudostate,
    Transition,
    Trigger,
    CallEvent,
    SignalEvent,
    TimeEvent,
    ChangeEvent,
    OpaqueBehavior,
    Activity,
    InitialNode,
    ActivityFinalNode,
    FlowFinalNode,
    DecisionNode,
    MergeNode,
    ForkNode,
    JoinNode,
    CallBehaviorAction,
    CallOperationAction,
    OpaqueAction,
    AcceptEventAction,
    SendSignalAction,
    ActivityParameterNode,
    InputPin,
    OutputPin,
    ControlFlow,
    ObjectFlow,
    ActivityPartition,
    Interaction,
    Lifeline,
    Message,
    MessageOccurrenceSpecification,
    BehaviorExecutionSpecification,
    CombinedFragment,
    InteractionOperand,
    UseCase,
    Actor,
    Include,
    Extend,
    Profile,
    Other,
}

impl V1Kind {
    pub fn from_uml_type(raw: &str) -> Self {
        let short = raw
            .rsplit(':')
            .next()
            .unwrap_or(raw)
            .rsplit('/')
            .next()
            .unwrap_or(raw)
            .trim();
        match short {
            "Model" => Self::Model,
            "Package" => Self::Package,
            "Class" => Self::Class,
            "Association" => Self::Association,
            "AssociationClass" => Self::AssociationClass,
            "DataType" => Self::DataType,
            "PrimitiveType" => Self::PrimitiveType,
            "Enumeration" => Self::Enumeration,
            "EnumerationLiteral" => Self::EnumerationLiteral,
            "Signal" => Self::Signal,
            "Property" | "ExtensionEnd" => Self::Property,
            "Port" => Self::Port,
            "Connector" => Self::Connector,
            "InformationFlow" => Self::InformationFlow,
            "InformationItem" => Self::InformationItem,
            "Dependency" => Self::Dependency,
            "Abstraction" => Self::Abstraction,
            "Realization" | "InterfaceRealization" => Self::Realization,
            "Usage" => Self::Usage,
            "Constraint" => Self::Constraint,
            "InstanceSpecification" => Self::InstanceSpecification,
            "Slot" => Self::Slot,
            "Comment" => Self::Comment,
            "Operation" => Self::Operation,
            "Parameter" => Self::Parameter,
            "StateMachine" | "ProtocolStateMachine" => Self::StateMachine,
            "Region" => Self::Region,
            "State" => Self::State,
            "FinalState" => Self::FinalState,
            "Pseudostate" => Self::Pseudostate,
            "Transition" | "ProtocolTransition" => Self::Transition,
            "Trigger" => Self::Trigger,
            "CallEvent" => Self::CallEvent,
            "SignalEvent" => Self::SignalEvent,
            "TimeEvent" => Self::TimeEvent,
            "ChangeEvent" => Self::ChangeEvent,
            "OpaqueBehavior" | "FunctionBehavior" => Self::OpaqueBehavior,
            "Activity" => Self::Activity,
            "InitialNode" => Self::InitialNode,
            "ActivityFinalNode" => Self::ActivityFinalNode,
            "FlowFinalNode" => Self::FlowFinalNode,
            "DecisionNode" => Self::DecisionNode,
            "MergeNode" => Self::MergeNode,
            "ForkNode" => Self::ForkNode,
            "JoinNode" => Self::JoinNode,
            "CallBehaviorAction" => Self::CallBehaviorAction,
            "CallOperationAction" => Self::CallOperationAction,
            "OpaqueAction" => Self::OpaqueAction,
            "AcceptEventAction" | "AcceptCallAction" => Self::AcceptEventAction,
            "SendSignalAction" | "BroadcastSignalAction" => Self::SendSignalAction,
            "ActivityParameterNode" => Self::ActivityParameterNode,
            "InputPin" | "ValuePin" | "ActionInputPin" => Self::InputPin,
            "OutputPin" => Self::OutputPin,
            "ControlFlow" => Self::ControlFlow,
            "ObjectFlow" => Self::ObjectFlow,
            "ActivityPartition" => Self::ActivityPartition,
            "Interaction" => Self::Interaction,
            "Lifeline" => Self::Lifeline,
            "Message" => Self::Message,
            "MessageOccurrenceSpecification" | "OccurrenceSpecification" => {
                Self::MessageOccurrenceSpecification
            }
            "BehaviorExecutionSpecification"
            | "ActionExecutionSpecification"
            | "ExecutionOccurrenceSpecification" => Self::BehaviorExecutionSpecification,
            "CombinedFragment" => Self::CombinedFragment,
            "InteractionOperand" => Self::InteractionOperand,
            "UseCase" => Self::UseCase,
            "Actor" => Self::Actor,
            "Include" => Self::Include,
            "Extend" => Self::Extend,
            "Profile" => Self::Profile,
            _ => Self::Other,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Model => "uml:Model",
            Self::Package => "uml:Package",
            Self::Class => "uml:Class",
            Self::Association => "uml:Association",
            Self::AssociationClass => "uml:AssociationClass",
            Self::DataType => "uml:DataType",
            Self::PrimitiveType => "uml:PrimitiveType",
            Self::Enumeration => "uml:Enumeration",
            Self::EnumerationLiteral => "uml:EnumerationLiteral",
            Self::Signal => "uml:Signal",
            Self::Property => "uml:Property",
            Self::Port => "uml:Port",
            Self::Connector => "uml:Connector",
            Self::InformationFlow => "uml:InformationFlow",
            Self::InformationItem => "uml:InformationItem",
            Self::Dependency => "uml:Dependency",
            Self::Abstraction => "uml:Abstraction",
            Self::Realization => "uml:Realization",
            Self::Usage => "uml:Usage",
            Self::Constraint => "uml:Constraint",
            Self::InstanceSpecification => "uml:InstanceSpecification",
            Self::Slot => "uml:Slot",
            Self::Comment => "uml:Comment",
            Self::Operation => "uml:Operation",
            Self::Parameter => "uml:Parameter",
            Self::StateMachine => "uml:StateMachine",
            Self::Region => "uml:Region",
            Self::State => "uml:State",
            Self::FinalState => "uml:FinalState",
            Self::Pseudostate => "uml:Pseudostate",
            Self::Transition => "uml:Transition",
            Self::Trigger => "uml:Trigger",
            Self::CallEvent => "uml:CallEvent",
            Self::SignalEvent => "uml:SignalEvent",
            Self::TimeEvent => "uml:TimeEvent",
            Self::ChangeEvent => "uml:ChangeEvent",
            Self::OpaqueBehavior => "uml:OpaqueBehavior",
            Self::Activity => "uml:Activity",
            Self::InitialNode => "uml:InitialNode",
            Self::ActivityFinalNode => "uml:ActivityFinalNode",
            Self::FlowFinalNode => "uml:FlowFinalNode",
            Self::DecisionNode => "uml:DecisionNode",
            Self::MergeNode => "uml:MergeNode",
            Self::ForkNode => "uml:ForkNode",
            Self::JoinNode => "uml:JoinNode",
            Self::CallBehaviorAction => "uml:CallBehaviorAction",
            Self::CallOperationAction => "uml:CallOperationAction",
            Self::OpaqueAction => "uml:OpaqueAction",
            Self::AcceptEventAction => "uml:AcceptEventAction",
            Self::SendSignalAction => "uml:SendSignalAction",
            Self::ActivityParameterNode => "uml:ActivityParameterNode",
            Self::InputPin => "uml:InputPin",
            Self::OutputPin => "uml:OutputPin",
            Self::ControlFlow => "uml:ControlFlow",
            Self::ObjectFlow => "uml:ObjectFlow",
            Self::ActivityPartition => "uml:ActivityPartition",
            Self::Interaction => "uml:Interaction",
            Self::Lifeline => "uml:Lifeline",
            Self::Message => "uml:Message",
            Self::MessageOccurrenceSpecification => "uml:MessageOccurrenceSpecification",
            Self::BehaviorExecutionSpecification => "uml:BehaviorExecutionSpecification",
            Self::CombinedFragment => "uml:CombinedFragment",
            Self::InteractionOperand => "uml:InteractionOperand",
            Self::UseCase => "uml:UseCase",
            Self::Actor => "uml:Actor",
            Self::Include => "uml:Include",
            Self::Extend => "uml:Extend",
            Self::Profile => "uml:Profile",
            Self::Other => "uml:Element",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AggregationKind {
    #[default]
    None,
    Shared,
    Composite,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct V1ConnectorEnd {
    pub role_id: Option<String>,
    pub part_with_port_id: Option<String>,
    pub property_path_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum V1SlotValue {
    Literal(String),
    InstanceRef(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct V1StereotypeApp {
    /// Canonical lowercase stereotype name (e.g. `block`, `interfaceblock`, `requirement`).
    pub canonical_name: String,
    /// Original display name as serialized in XMI.
    pub display_name: String,
    pub tags: BTreeMap<String, String>,
    pub ref_tags: BTreeMap<String, Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum V1Value {
    Literal(String),
    Reference {
        target: String,
        external: bool,
    },
    Owned(String),
    Structured {
        attributes: BTreeMap<String, String>,
        text: Option<String>,
    },
}

#[derive(Clone, Debug)]
pub struct V1Element {
    pub xmi_id: String,
    pub kind: V1Kind,
    pub raw_type: String,
    pub xml_tag: String,
    pub namespace_uri: Option<String>,
    pub name: String,
    pub owner_id: Option<String>,
    pub children_ids: Vec<String>,
    pub is_abstract: bool,
    pub is_conjugated: bool,
    pub is_service: bool,
    pub is_association_end: bool,
    pub visibility: String,
    pub aggregation: AggregationKind,
    pub direction: Option<String>,
    pub type_ref: Option<String>,
    pub type_primitive: Option<String>,
    pub lower: Option<String>,
    pub upper: Option<String>,
    pub default_value: Option<String>,
    pub general_ids: Vec<String>,
    pub subsetted_ids: Vec<String>,
    pub redefined_ids: Vec<String>,
    pub client_ids: Vec<String>,
    pub supplier_ids: Vec<String>,
    pub member_end_ids: Vec<String>,
    pub connector_ends: Vec<V1ConnectorEnd>,
    pub conveyed_ids: Vec<String>,
    pub represented_ids: Vec<String>,
    pub info_source_ids: Vec<String>,
    pub info_target_ids: Vec<String>,
    pub annotated_ids: Vec<String>,
    pub comment_body: Option<String>,
    pub constraint_expr: Option<String>,
    pub classifier_ids: Vec<String>,
    pub defining_feature_id: Option<String>,
    pub slot_values: Vec<V1SlotValue>,
    // --- Phase 5B behavioral fields ---
    pub pseudostate_kind: Option<String>,
    pub source_id: Option<String>,
    pub target_id: Option<String>,
    pub guard_expr: Option<String>,
    pub trigger_text: Option<String>,
    pub trigger_event_id: Option<String>,
    pub effect_text: Option<String>,
    pub entry_behavior: Option<String>,
    pub do_behavior: Option<String>,
    pub exit_behavior: Option<String>,
    pub behavior_ref_id: Option<String>,
    pub signal_ref_id: Option<String>,
    pub represents_id: Option<String>,
    pub covered_ids: Vec<String>,
    pub send_event_id: Option<String>,
    pub receive_event_id: Option<String>,
    pub message_sort: Option<String>,
    pub interaction_operator: Option<String>,
    pub body_text: Option<String>,
    pub parameter_ref_id: Option<String>,
    pub stereotypes: Vec<V1StereotypeApp>,
    pub attributes: BTreeMap<String, String>,
    pub properties: BTreeMap<String, Vec<V1Value>>,
}

impl V1Element {
    pub fn metaclass(&self) -> &str {
        self.raw_type
            .rsplit(':')
            .next()
            .unwrap_or(&self.raw_type)
            .rsplit('/')
            .next()
            .unwrap_or(&self.raw_type)
            .trim()
    }

    pub fn is_legacy_auxiliary(&self) -> bool {
        matches!(
            self.xml_tag.as_str(),
            "defaultValue"
                | "lowerValue"
                | "upperValue"
                | "specification"
                | "guard"
                | "effect"
                | "entry"
                | "doActivity"
                | "exit"
                | "body"
                | "operand"
                | "argument"
                | "result"
                | "input"
                | "output"
        )
    }

    pub fn internal_references(&self) -> impl Iterator<Item = &str> {
        self.properties.values().flatten().filter_map(|value| {
            if let V1Value::Reference {
                target,
                external: false,
            } = value
            {
                Some(target.as_str())
            } else {
                None
            }
        })
    }

    pub fn has_stereotype(&self, canonical: &str) -> bool {
        let needle = canonical.to_ascii_lowercase();
        self.stereotypes.iter().any(|s| s.canonical_name == needle)
    }

    pub fn stereotype(&self, canonical: &str) -> Option<&V1StereotypeApp> {
        let needle = canonical.to_ascii_lowercase();
        self.stereotypes.iter().find(|s| s.canonical_name == needle)
    }

    pub fn stereotype_names(&self) -> Vec<String> {
        self.stereotypes
            .iter()
            .map(|s| s.display_name.clone())
            .collect()
    }
}

/// Normalized SysML v1 diagram kinds mapped onto SysML v2 StandardViewDefinitions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum V1DiagramKind {
    BlockDefinition,
    InternalBlock,
    Parametric,
    Requirement,
    Activity,
    StateMachine,
    Sequence,
    UseCase,
    Package,
    Other,
}

impl V1DiagramKind {
    pub fn from_tool_type(raw: &str) -> Self {
        let lower = raw.trim().to_ascii_lowercase();
        if lower.contains("internal block")
            || lower.contains("internalblock")
            || lower.contains("ibd")
            || lower.contains("compositestructure")
        {
            Self::InternalBlock
        } else if lower.contains("parametric") || lower.contains("::par") {
            Self::Parametric
        } else if lower.contains("state") {
            Self::StateMachine
        } else if lower.contains("activity") || lower.contains("actdiagram") {
            Self::Activity
        } else if lower.contains("sequence") || lower.contains("interaction") {
            Self::Sequence
        } else if lower.contains("requirement")
            || lower.contains("table")
            || lower.contains("matrix")
        {
            Self::Requirement
        } else if lower.contains("use case") || lower.contains("usecase") {
            Self::UseCase
        } else if lower.contains("package") {
            Self::Package
        } else if lower.contains("block")
            || lower.contains("bdd")
            || lower.contains("class")
            || lower == "logical"
        {
            Self::BlockDefinition
        } else {
            Self::Other
        }
    }

    pub fn v2_standard_view(self) -> &'static str {
        match self {
            Self::BlockDefinition | Self::UseCase | Self::Package | Self::Other => "GeneralView",
            Self::InternalBlock | Self::Parametric => "InterconnectionView",
            Self::Activity => "ActionFlowView",
            Self::StateMachine => "StateTransitionView",
            Self::Sequence => "SequenceView",
            Self::Requirement => "GridView",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::BlockDefinition => "BDD",
            Self::InternalBlock => "IBD",
            Self::Parametric => "PAR",
            Self::Requirement => "REQ",
            Self::Activity => "ACT",
            Self::StateMachine => "STM",
            Self::Sequence => "SEQ",
            Self::UseCase => "UC",
            Self::Package => "PKG",
            Self::Other => "Diagram",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct V1DiagramNode {
    pub element_id: String,
    pub x: f32,
    pub y: f32,
    pub w: Option<f32>,
    pub h: Option<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct V1DiagramEdge {
    pub element_id: String,
    pub source_element_id: Option<String>,
    pub target_element_id: Option<String>,
    pub waypoints: Vec<(f32, f32)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct V1Diagram {
    pub id: String,
    pub name: String,
    pub kind: V1DiagramKind,
    pub owner_id: Option<String>,
    pub nodes: Vec<V1DiagramNode>,
    pub edges: Vec<V1DiagramEdge>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkippedEntry {
    pub xmi_id: String,
    pub name: String,
    pub kind: String,
    pub reason: String,
}

#[derive(Clone, Debug)]
pub struct V1Model {
    pub source_filename: String,
    pub detected_dialect: SourceDialect,
    pub root_ids: Vec<String>,
    pub elements: BTreeMap<String, V1Element>,
    pub diagrams: Vec<V1Diagram>,
    pub skipped: Vec<SkippedEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct V1ValidationIssue {
    pub code: &'static str,
    pub element_id: Option<String>,
    pub message: String,
}

impl V1Model {
    pub fn get(&self, id: &str) -> Option<&V1Element> {
        self.elements.get(id)
    }

    pub fn metaclasses(&self) -> BTreeMap<String, usize> {
        let mut metaclasses = BTreeMap::new();
        for element in self.elements.values() {
            *metaclasses
                .entry(element.metaclass().to_string())
                .or_insert(0) += 1;
        }
        metaclasses
    }

    pub fn validate(&self) -> Vec<V1ValidationIssue> {
        let mut issues = Vec::new();
        for root in &self.root_ids {
            if !self.elements.contains_key(root) {
                issues.push(V1ValidationIssue {
                    code: "missing-root",
                    element_id: Some(root.clone()),
                    message: format!("root element {root} is not present"),
                });
            }
        }
        for (id, element) in &self.elements {
            if id != &element.xmi_id {
                issues.push(V1ValidationIssue {
                    code: "element-id-key-mismatch",
                    element_id: Some(id.clone()),
                    message: format!("map key {id} differs from xmi:id {}", element.xmi_id),
                });
            }
            if element.metaclass().is_empty() {
                issues.push(V1ValidationIssue {
                    code: "missing-metaclass",
                    element_id: Some(id.clone()),
                    message: format!("element {id} has no UML4SysML metaclass"),
                });
            }
            if let Some(owner) = &element.owner_id {
                if !self.elements.contains_key(owner) {
                    issues.push(V1ValidationIssue {
                        code: "dangling-owner",
                        element_id: Some(id.clone()),
                        message: format!("{id} has missing owner {owner}"),
                    });
                } else if self
                    .elements
                    .get(owner)
                    .is_some_and(|owner| !owner.children_ids.contains(id))
                {
                    issues.push(V1ValidationIssue {
                        code: "ownership-not-reciprocal",
                        element_id: Some(id.clone()),
                        message: format!(
                            "{id} records owner {owner}, but the owner does not own it"
                        ),
                    });
                }
            }
            for child in &element.children_ids {
                if !self.elements.contains_key(child) {
                    issues.push(V1ValidationIssue {
                        code: "dangling-owned-element",
                        element_id: Some(id.clone()),
                        message: format!("{id} owns missing element {child}"),
                    });
                } else if self
                    .elements
                    .get(child)
                    .and_then(|child| child.owner_id.as_deref())
                    != Some(id.as_str())
                {
                    issues.push(V1ValidationIssue {
                        code: "ownership-not-reciprocal",
                        element_id: Some(id.clone()),
                        message: format!(
                            "{id} owns {child}, but the child records a different owner"
                        ),
                    });
                }
            }
            for target in element.internal_references() {
                if !self.elements.contains_key(target) {
                    issues.push(V1ValidationIssue {
                        code: "dangling-reference",
                        element_id: Some(id.clone()),
                        message: format!("{id} references missing element {target}"),
                    });
                }
            }
        }
        issues
    }
}
