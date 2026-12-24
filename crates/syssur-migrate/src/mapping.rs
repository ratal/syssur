use crate::v1_ir::{V1Element, V1Kind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::OnceLock;

pub const MAPPING_SUBSET_JSON: &str = include_str!("../mapping-subset.json");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MappingSupportLevel {
    Normative,
    Structural,
    Partial,
    Nonnormative,
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MappingRule {
    pub source_kind: String,
    pub support_level: MappingSupportLevel,
    pub dependencies: Vec<String>,
    pub target_kind: Option<String>,
    pub limitations: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MappingSubsetManifest {
    pub schema_version: u32,
    pub specification: String,
    pub scope: String,
    pub rules: BTreeMap<String, MappingRule>,
}

pub fn mapping_subset_manifest() -> &'static MappingSubsetManifest {
    static MANIFEST: OnceLock<MappingSubsetManifest> = OnceLock::new();
    MANIFEST.get_or_init(|| {
        serde_json::from_str(MAPPING_SUBSET_JSON)
            .expect("embedded syssur-migrate mapping-subset.json must be valid")
    })
}

pub(crate) fn rule_id_for_element(el: &V1Element) -> &'static str {
    for stereotype in [
        "derivereqt",
        "trace",
        "verify",
        "allocate",
        "refine",
        "satisfy",
    ] {
        if el.has_stereotype(stereotype) {
            return match stereotype {
                "derivereqt" => "sysml:DeriveReqt",
                "trace" => "sysml:Trace",
                "verify" => "sysml:Verify.dependency",
                "allocate" => "sysml:Allocate",
                "refine" => "sysml:Refine",
                "satisfy" => "sysml:Satisfy",
                _ => unreachable!(),
            };
        }
    }
    match el.kind {
        V1Kind::Association => "uml:Association",
        V1Kind::AssociationClass => "uml:AssociationClass",
        V1Kind::InformationItem => "uml:InformationItem",
        V1Kind::Constraint => "uml:Constraint.textual",
        V1Kind::Model => "uml:Model",
        V1Kind::Package => "uml:Package",
        V1Kind::Comment => "uml:Comment",
        V1Kind::Class => "uml:Class",
        V1Kind::DataType => "uml:DataType",
        V1Kind::PrimitiveType => "uml:PrimitiveType",
        V1Kind::Enumeration => "uml:Enumeration",
        V1Kind::EnumerationLiteral => "uml:EnumerationLiteral",
        V1Kind::Signal => "uml:Signal",
        V1Kind::Property => "uml:Property",
        V1Kind::Port => "uml:Port",
        V1Kind::Connector => "uml:Connector",
        V1Kind::InformationFlow => "uml:InformationFlow",
        V1Kind::InstanceSpecification => "uml:InstanceSpecification",
        V1Kind::Dependency | V1Kind::Abstraction | V1Kind::Realization | V1Kind::Usage => {
            "uml:Dependency"
        }
        V1Kind::Operation
        | V1Kind::StateMachine
        | V1Kind::Region
        | V1Kind::State
        | V1Kind::FinalState
        | V1Kind::Pseudostate
        | V1Kind::Transition
        | V1Kind::OpaqueBehavior
        | V1Kind::Activity
        | V1Kind::InitialNode
        | V1Kind::ActivityFinalNode
        | V1Kind::FlowFinalNode
        | V1Kind::DecisionNode
        | V1Kind::MergeNode
        | V1Kind::ForkNode
        | V1Kind::JoinNode
        | V1Kind::CallBehaviorAction
        | V1Kind::CallOperationAction
        | V1Kind::OpaqueAction
        | V1Kind::AcceptEventAction
        | V1Kind::SendSignalAction
        | V1Kind::ActivityParameterNode
        | V1Kind::InputPin
        | V1Kind::OutputPin
        | V1Kind::ControlFlow
        | V1Kind::ObjectFlow
        | V1Kind::ActivityPartition
        | V1Kind::Interaction
        | V1Kind::Lifeline
        | V1Kind::Message
        | V1Kind::MessageOccurrenceSpecification
        | V1Kind::BehaviorExecutionSpecification
        | V1Kind::CombinedFragment
        | V1Kind::InteractionOperand
        | V1Kind::UseCase
        | V1Kind::Actor
        | V1Kind::Include
        | V1Kind::Extend => "uml:Behavior",
        V1Kind::Profile
        | V1Kind::Slot
        | V1Kind::Parameter
        | V1Kind::Trigger
        | V1Kind::CallEvent
        | V1Kind::SignalEvent
        | V1Kind::TimeEvent
        | V1Kind::ChangeEvent => "tool:Profile.skip",
        V1Kind::Unknown => "uml:Element.unclassified",
    }
}

pub(crate) fn rule(rule_id: &str) -> &'static MappingRule {
    mapping_subset_manifest()
        .rules
        .get(rule_id)
        .expect("all syssur-migrate mapping rule ids must exist in mapping-subset.json")
}
