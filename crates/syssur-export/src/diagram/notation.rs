use super::{metaclass_spec, NodeMeta};
use std::collections::BTreeMap;
use syssur_layout::LayoutInput;
use syssur_model::{DefinitionGraph, ElementId, RelationshipKind, ViewKind};

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GraphicalLabelRole {
    Stereotype,
    Name,
    Type,
    Multiplicity,
    EndRole,
    EndMultiplicity,
    Guard,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GraphicalLabel {
    pub role: GraphicalLabelRole,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GraphicalCompartment {
    pub production: String,
    pub entries: Vec<String>,
    pub visible_entries: Vec<String>,
    pub overflow: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GraphicalNode {
    pub key: String,
    pub element_id: String,
    pub metaclass: Option<String>,
    pub production: Option<String>,
    pub shape: String,
    pub labels: Vec<GraphicalLabel>,
    pub compartments: Vec<GraphicalCompartment>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GraphicalLine {
    Solid,
    Dashed,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GraphicalEdge {
    pub id: String,
    pub source_element_id: String,
    pub target_element_id: String,
    pub kind: RelationshipKind,
    pub line: GraphicalLine,
    pub arrow: String,
    pub labels: Vec<GraphicalLabel>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GraphicalScene {
    pub nodes: BTreeMap<String, GraphicalNode>,
    pub edges: BTreeMap<String, GraphicalEdge>,
}

pub(crate) fn compartment_production(heading: &str) -> String {
    let normalized = heading.trim().to_ascii_lowercase().replace([' ', '_'], "-");
    match normalized.as_str() {
        "entry" => "entry-action-1".to_string(),
        "do" => "do-action".to_string(),
        "exit" => "exit-action".to_string(),
        "docs" | "doc" | "documentation" => "documentation-compartment".to_string(),
        "actors" => "actors-compartment".to_string(),
        "assume-constraints" => "assume-constraints-compartment".to_string(),
        "framed-concerns" | "frames" => "frames-compartment".to_string(),
        "require-constraints" => "require-constraints-compartment".to_string(),
        "state-actions" => "state-actions-compartment".to_string(),
        "viewpoints" => "viewpoints-compartment".to_string(),
        value if value.ends_with("-compartment") => value.to_string(),
        "items" => "items-compartment".to_string(),
        "requirements" => "requirements-compartment".to_string(),
        "subject" => "subject-compartment".to_string(),
        "stakeholders" => "stakeholders-compartment".to_string(),
        "rendering" => "rendering-compartment".to_string(),
        "views" => "views-compartment".to_string(),
        value if !value.is_empty() => format!("{value}-compartment"),
        _ => "attributes-compartment".to_string(),
    }
}

fn compartments(meta: &NodeMeta) -> Vec<GraphicalCompartment> {
    const MAX_VISIBLE_ENTRIES: usize = 18;
    let mut result = Vec::new();
    let mut section = "attributes-compartment".to_string();
    let mut entries: Vec<String> = Vec::new();
    let finish = |production: &str, entries: &mut Vec<String>, result: &mut Vec<_>| {
        if entries.is_empty() {
            return;
        }
        let values = std::mem::take(entries);
        let overflow = values.len() > MAX_VISIBLE_ENTRIES;
        let visible_entries = values.iter().take(MAX_VISIBLE_ENTRIES).cloned().collect();
        result.push(GraphicalCompartment {
            production: production.to_string(),
            visible_entries,
            overflow,
            entries: values,
        });
    };
    for item in &meta.attributes {
        if let Some(heading) = item.strip_prefix("## ") {
            finish(&section, &mut entries, &mut result);
            section = compartment_production(heading);
        } else {
            entries.push(item.clone());
        }
    }
    finish(&section, &mut entries, &mut result);
    result
}

pub fn production_for_metaclass(metaclass: &str) -> Option<&'static str> {
    Some(match metaclass {
        "PartDefinition" => "part-def",
        "PartUsage" => "part",
        "PortDefinition" | "ConjugatedPortDefinition" => "port-def",
        "PortUsage" => "port-usage",
        "ConnectionDefinition" => "connection-def",
        "ConnectionUsage" => "connection",
        "InterfaceDefinition" => "interface-def",
        "InterfaceUsage" => "interface",
        "AllocationDefinition" => "allocation-def",
        "AllocationUsage" => "allocation",
        "FlowDefinition" => "flow-def",
        "FlowUsage" => "flow",
        "SuccessionFlowUsage" => "succession-flow",
        "ActionDefinition" => "action-def",
        "ActionUsage" => "action",
        "PerformActionUsage" => "perform-action-usage",
        "AcceptActionUsage" => "accept-action-node",
        "SendActionUsage" => "send-action-node",
        "AssignmentActionUsage" => "assign-action-node",
        "TerminateActionUsage" => "terminate-node",
        "IfActionUsage" => "if-else-action-node",
        "WhileLoopActionUsage" => "while-loop-action-node",
        "ForLoopActionUsage" => "for-loop-action-node",
        "StateDefinition" => "state-def",
        "StateUsage" => "state",
        "ExhibitStateUsage" => "exhibit-state-usage",
        "TransitionUsage" => "transition",
        "CalculationDefinition" => "calc-def",
        "CalculationUsage" => "calc",
        "ConstraintDefinition" => "constraint-def",
        "ConstraintUsage" | "AssertConstraintUsage" => "constraint",
        "RequirementDefinition" => "requirement-def",
        "RequirementUsage" => "requirement",
        "SatisfyRequirementUsage" => "satisfy-requirement-usage",
        "ConcernDefinition" => "concern-def",
        "ConcernUsage" => "concern",
        "UseCaseDefinition" => "use-case-def",
        "UseCaseUsage" => "use-case",
        "IncludeUseCaseUsage" => "include-use-case-usage",
        "ViewDefinition" => "view-def",
        "ViewUsage" => "view",
        "MetadataDefinition" => "metadata-def",
        "MetadataUsage" => "metadata-feature-annotation-node",
        "Package" | "LibraryPackage" => "package-node",
        "Comment" => "comment-node",
        "TextualRepresentation" => "textual-representation-node",
        "AttributeDefinition" => "attribute-def",
        "AttributeUsage" => "attribute",
        "EnumerationDefinition" => "enumeration-def",
        "EnumerationUsage" => "enumeration",
        "OccurrenceDefinition" => "occurrence-def",
        "OccurrenceUsage" => "occurrence",
        "EventOccurrenceUsage" => "event-occurrence",
        "ItemDefinition" => "item-def",
        "ItemUsage" => "item",
        "DecisionNode" => "decision-node",
        "MergeNode" => "merge-node",
        "ForkNode" => "fork-node",
        "JoinNode" => "join-node",
        "VerificationCaseDefinition" => "verification-def",
        "VerificationCaseUsage" => "verification",
        "AnalysisCaseDefinition" => "analysis-def",
        "AnalysisCaseUsage" => "analysis",
        "ViewpointDefinition" => "viewpoint-def",
        "ViewpointUsage" => "viewpoint",
        _ => return None,
    })
}

pub fn build_graphical_scene(
    graph: &DefinitionGraph,
    input: &LayoutInput,
    meta: &BTreeMap<String, NodeMeta>,
) -> GraphicalScene {
    let mut result = GraphicalScene::default();
    let mut edge_occurrences: BTreeMap<String, usize> = BTreeMap::new();
    for node in &input.nodes {
        let key = node.path.canonical_key();
        let element_id = node
            .path
            .leaf()
            .map(|id| id.as_str().split('#').next().unwrap_or(id.as_str()))
            .unwrap_or(&key)
            .to_string();
        let semantic = graph.semantic.elements.get(&ElementId::new(&element_id));
        let metaclass = semantic.map(|element| element.metaclass.clone());
        let node_meta = meta.get(&key);
        let mut labels = Vec::new();
        if let Some(node_meta) = node_meta {
            if !node_meta.stereotype.is_empty() {
                labels.push(GraphicalLabel {
                    role: GraphicalLabelRole::Stereotype,
                    text: node_meta.stereotype.clone(),
                });
            }
            labels.push(GraphicalLabel {
                role: GraphicalLabelRole::Name,
                text: node.label.clone(),
            });
            if let Some(type_name) = &node_meta.type_name {
                labels.push(GraphicalLabel {
                    role: GraphicalLabelRole::Type,
                    text: type_name.clone(),
                });
            }
            if let Some(multiplicity) = node_meta.multiplicity {
                labels.push(GraphicalLabel {
                    role: GraphicalLabelRole::Multiplicity,
                    text: format!("{multiplicity}"),
                });
            }
        }
        result.nodes.insert(
            key.clone(),
            GraphicalNode {
                element_id,
                production: metaclass
                    .as_deref()
                    .and_then(|value| {
                        match (
                            value,
                            node_meta.map(|meta| meta.stereotype.as_str()).unwrap_or(""),
                        ) {
                            ("OccurrenceUsage", stereotype) if stereotype.contains("snapshot") => {
                                Some("snapshot")
                            }
                            ("OccurrenceUsage", stereotype) if stereotype.contains("timeslice") => {
                                Some("timeslice")
                            }
                            _ => production_for_metaclass(value),
                        }
                    })
                    .map(str::to_string),
                metaclass,
                shape: format!("{:?}", node.shape),
                labels,
                compartments: node_meta.map(compartments).unwrap_or_default(),
                key,
            },
        );
    }
    for edge in &input.edges {
        let visual = metaclass_spec::edge_style_for(edge.kind);
        let mut labels = Vec::new();
        if let Some(label) = &edge.label {
            labels.push(GraphicalLabel {
                role: GraphicalLabelRole::Name,
                text: label.clone(),
            });
        }
        if let Some(guard) = &edge.guard {
            labels.push(GraphicalLabel {
                role: GraphicalLabelRole::Guard,
                text: guard.clone(),
            });
        }
        if let Some(ends) = &edge.end_labels {
            for (text, role) in [
                (ends.source_role.as_ref(), GraphicalLabelRole::EndRole),
                (ends.target_role.as_ref(), GraphicalLabelRole::EndRole),
                (
                    ends.source_multiplicity.as_ref(),
                    GraphicalLabelRole::EndMultiplicity,
                ),
                (
                    ends.target_multiplicity.as_ref(),
                    GraphicalLabelRole::EndMultiplicity,
                ),
            ] {
                let Some(text) = text else {
                    continue;
                };
                labels.push(GraphicalLabel {
                    role,
                    text: text.clone(),
                });
            }
        }
        let base_id = format!(
            "{}->{}/{:?}",
            edge.source_node.canonical_key(),
            edge.target_node.canonical_key(),
            edge.kind
        );
        let occurrence = edge_occurrences.entry(base_id.clone()).or_default();
        *occurrence += 1;
        let canonical_id = if *occurrence == 1 {
            base_id
        } else {
            format!("{base_id}#{}", *occurrence)
        };
        result.edges.insert(
            canonical_id.clone(),
            GraphicalEdge {
                id: canonical_id,
                source_element_id: edge.source_node.canonical_key(),
                target_element_id: edge.target_node.canonical_key(),
                kind: edge.kind,
                line: match visual.line {
                    metaclass_spec::LineStyle::Solid => GraphicalLine::Solid,
                    metaclass_spec::LineStyle::Dashed => GraphicalLine::Dashed,
                },
                arrow: format!("{:?}", visual.arrow),
                labels,
            },
        );
    }
    result
}

pub fn standard_view_allows_metaclass(view: ViewKind, metaclass: &str) -> bool {
    match view {
        ViewKind::General | ViewKind::Geometry | ViewKind::Grid | ViewKind::Browser => true,
        ViewKind::Interconnection => matches!(
            metaclass,
            "PartDefinition"
                | "PartUsage"
                | "PortDefinition"
                | "PortUsage"
                | "ConjugatedPortDefinition"
                | "AttributeDefinition"
                | "AttributeUsage"
                | "ConnectionDefinition"
                | "ConnectionUsage"
                | "BindingConnectorAsUsage"
                | "InterfaceDefinition"
                | "InterfaceUsage"
                | "AllocationDefinition"
                | "AllocationUsage"
                | "FlowDefinition"
                | "FlowUsage"
                | "SuccessionFlowUsage"
        ),
        ViewKind::ActionFlow => matches!(
            metaclass,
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
                | "DecisionNode"
                | "MergeNode"
                | "ForkNode"
                | "JoinNode"
                | "FlowUsage"
                | "SuccessionFlowUsage"
                | "BindingConnectorAsUsage"
                | "PortUsage"
        ),
        ViewKind::StateTransition => matches!(
            metaclass,
            "StateDefinition"
                | "StateUsage"
                | "ExhibitStateUsage"
                | "TransitionUsage"
                | "ActionUsage"
                | "PerformActionUsage"
                | "AcceptActionUsage"
                | "SendActionUsage"
                | "AssignmentActionUsage"
        ),
        ViewKind::Sequence => matches!(
            metaclass,
            "PartUsage"
                | "PortUsage"
                | "OccurrenceDefinition"
                | "OccurrenceUsage"
                | "EventOccurrenceUsage"
                | "FlowUsage"
                | "SuccessionFlowUsage"
                | "ViewUsage"
        ),
    }
}

pub fn standard_view_allows_relationship(view: ViewKind, kind: RelationshipKind) -> bool {
    match view {
        ViewKind::General => true,
        ViewKind::Interconnection => matches!(
            kind,
            RelationshipKind::Connection
                | RelationshipKind::Interface
                | RelationshipKind::Flow
                | RelationshipKind::SuccessionFlow
                | RelationshipKind::Binding
                | RelationshipKind::Allocate
                | RelationshipKind::Membership
                | RelationshipKind::ReferenceMembership
        ),
        ViewKind::ActionFlow => matches!(
            kind,
            RelationshipKind::Flow
                | RelationshipKind::SuccessionFlow
                | RelationshipKind::Binding
                | RelationshipKind::Succession
                | RelationshipKind::Transition
        ),
        ViewKind::StateTransition => matches!(
            kind,
            RelationshipKind::Transition
                | RelationshipKind::Succession
                | RelationshipKind::Membership
        ),
        ViewKind::Sequence => matches!(
            kind,
            RelationshipKind::Message
                | RelationshipKind::Flow
                | RelationshipKind::Succession
                | RelationshipKind::SuccessionFlow
        ),
        ViewKind::Geometry | ViewKind::Grid | ViewKind::Browser => true,
    }
}
