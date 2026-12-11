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
    Activity,
    Interaction,
    UseCase,
    Actor,
    Profile,
    Unknown,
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
            "StateMachine" => Self::StateMachine,
            "Activity" => Self::Activity,
            "Interaction" => Self::Interaction,
            "UseCase" => Self::UseCase,
            "Actor" => Self::Actor,
            "Profile" => Self::Profile,
            _ => Self::Unknown,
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
            Self::Activity => "uml:Activity",
            Self::Interaction => "uml:Interaction",
            Self::UseCase => "uml:UseCase",
            Self::Actor => "uml:Actor",
            Self::Profile => "uml:Profile",
            Self::Unknown => "uml:Element",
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

#[derive(Clone, Debug)]
pub struct V1Element {
    pub xmi_id: String,
    pub kind: V1Kind,
    pub raw_type: String,
    pub name: String,
    pub owner_id: Option<String>,
    pub children_ids: Vec<String>,
    pub is_abstract: bool,
    pub is_conjugated: bool,
    pub is_service: bool,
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
    pub connector_ends: Vec<V1ConnectorEnd>,
    pub conveyed_ids: Vec<String>,
    pub info_source_ids: Vec<String>,
    pub info_target_ids: Vec<String>,
    pub annotated_ids: Vec<String>,
    pub comment_body: Option<String>,
    pub constraint_expr: Option<String>,
    pub classifier_ids: Vec<String>,
    pub defining_feature_id: Option<String>,
    pub slot_values: Vec<V1SlotValue>,
    pub stereotypes: Vec<V1StereotypeApp>,
}

impl V1Element {
    pub fn has_stereotype(&self, canonical: &str) -> bool {
        let needle = canonical.to_ascii_lowercase();
        self.stereotypes
            .iter()
            .any(|s| s.canonical_name == needle)
    }

    pub fn stereotype(&self, canonical: &str) -> Option<&V1StereotypeApp> {
        let needle = canonical.to_ascii_lowercase();
        self.stereotypes
            .iter()
            .find(|s| s.canonical_name == needle)
    }

    pub fn stereotype_names(&self) -> Vec<String> {
        self.stereotypes
            .iter()
            .map(|s| s.display_name.clone())
            .collect()
    }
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
    pub skipped: Vec<SkippedEntry>,
}

impl V1Model {
    pub fn get(&self, id: &str) -> Option<&V1Element> {
        self.elements.get(id)
    }
}
