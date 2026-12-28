use super::super::metaclass_spec::{spec_for_metaclass, MetaclassRole};
use super::super::sizing::{
    fit_generic_element_size, fit_labeled_box_size, fit_part_block_size, fit_requirement_card_size,
    part_block_container_top_inset, PartBlockSizing,
};
use super::super::{badges_for_element, standard_view_allows_metaclass, NodeMeta, ViewScope};
use super::helpers::format_single_line_doc;
use std::collections::{BTreeMap, BTreeSet};
use syssur_layout::{LayoutInput, LayoutNodeSpec, NodeShape};
use syssur_model::{
    DefinitionGraph, ElementId, FeatureOrigin, InstancePath, SemanticElement, ViewFilter, ViewKind,
};

fn normalize_semantic_id(raw: &str) -> String {
    let unquoted = raw
        .split("::")
        .map(|segment| segment.trim().trim_matches(['\'', '"']))
        .collect::<Vec<_>>()
        .join("::");
    let without_instance_suffix = unquoted
        .rsplit_once('#')
        .filter(|(_, suffix)| !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit()))
        .map_or(unquoted.as_str(), |(base, _)| base);
    without_instance_suffix.to_string()
}

fn filter_matches_id(filter: &ViewFilter, id: &ElementId) -> bool {
    if filter.expose_patterns.is_empty() || filter.matches_element(id) {
        return true;
    }
    let normalized_id = normalize_semantic_id(id.as_str());
    filter.expose_patterns.iter().any(|pattern| {
        let normalized = normalize_semantic_id(pattern);
        if let Some(prefix) = normalized.strip_suffix("::**") {
            normalized_id == prefix || normalized_id.starts_with(&format!("{prefix}::"))
        } else if let Some(prefix) = normalized.strip_suffix("::*") {
            normalized_id
                .strip_prefix(&format!("{prefix}::"))
                .is_some_and(|rest| !rest.contains("::"))
        } else {
            normalized_id == normalized || normalized_id.ends_with(&format!("::{normalized}"))
        }
    })
}

fn normalize_semantic_scope_id(raw: &str) -> String {
    raw.split("::")
        .map(|segment| segment.trim().trim_matches(['\'', '"']))
        .collect::<Vec<_>>()
        .join("::")
}

fn legacy_scope_contains(
    graph: &DefinitionGraph,
    scope: &ElementId,
    elem: &SemanticElement,
) -> bool {
    let expected = normalize_semantic_scope_id(scope.as_str());
    let spans = graph
        .packages
        .values()
        .filter(|item| normalize_semantic_scope_id(item.id.as_str()) == expected)
        .map(|item| &item.span)
        .chain(
            graph
                .part_defs
                .values()
                .filter(|item| normalize_semantic_scope_id(item.id.as_str()) == expected)
                .map(|item| &item.span),
        )
        .chain(
            graph
                .top_level_parts
                .values()
                .filter(|item| normalize_semantic_scope_id(item.id.as_str()) == expected)
                .map(|item| &item.span),
        )
        .chain(
            graph
                .actions
                .values()
                .filter(|item| normalize_semantic_scope_id(item.id.as_str()) == expected)
                .map(|item| &item.span),
        )
        .chain(
            graph
                .states
                .values()
                .filter(|item| normalize_semantic_scope_id(item.id.as_str()) == expected)
                .map(|item| &item.span),
        )
        .chain(
            graph
                .requirements
                .values()
                .filter(|item| normalize_semantic_scope_id(item.id.as_str()) == expected)
                .map(|item| &item.span),
        )
        .chain(
            graph
                .generic_elements
                .values()
                .filter(|item| normalize_semantic_scope_id(item.id.as_str()) == expected)
                .map(|item| &item.span),
        );
    spans.into_iter().any(|span| {
        span.file == elem.span.file && span.start <= elem.span.start && elem.span.start <= span.end
    })
}

fn is_standalone_node(elem: &SemanticElement, end_feature_targets: &BTreeSet<String>) -> bool {
    let metaclass = elem.metaclass.as_str();
    let Some(spec) = spec_for_metaclass(metaclass) else {
        return false;
    };
    if spec.role != MetaclassRole::Node {
        return false;
    }
    if metaclass == "ReferenceUsage" {
        return end_feature_targets.contains(elem.id.as_str());
    }
    !matches!(
        metaclass,
        "Definition"
            | "Usage"
            | "ReferenceUsage"
            | "AttributeUsage"
            | "EnumerationUsage"
            | "PortUsage"
            | "EventOccurrenceUsage"
            | "MetadataUsage"
            | "Comment"
            | "Documentation"
            | "TextualRepresentation"
            | "Package"
            | "LibraryPackage"
            | "ConjugatedPortDefinition"
    )
}

fn semantic_scope_allows(
    graph: &DefinitionGraph,
    scope: &ViewScope,
    filter: Option<&ViewFilter>,
    elem: &SemanticElement,
    renderable_reference_sources: &BTreeSet<String>,
) -> bool {
    if elem.span.file.starts_with("<stdlib>") {
        return false;
    }
    let has_renderable_reference = matches!(
        elem.metaclass.as_str(),
        "PerformActionUsage" | "ExhibitStateUsage" | "IncludeUseCaseUsage"
    ) && renderable_reference_sources.contains(elem.id.as_str());
    if elem.name.is_none() && !has_renderable_reference {
        return false;
    }
    if let Some(filter) = filter {
        if !filter_matches_id(filter, &elem.id)
            || !super::super::filter_allows_element(graph, filter, &elem.id, &elem.metaclass)
        {
            return false;
        }
    }
    match scope {
        ViewScope::SysmlView(_) | ViewScope::Workspace => true,
        ViewScope::AdHocRoot(root) => {
            let normalized_root = normalize_semantic_id(root.as_str());
            let normalized_id = normalize_semantic_id(elem.id.as_str());
            if normalized_id == normalized_root
                || normalized_id.starts_with(&format!("{normalized_root}::"))
            {
                return true;
            }
            let mut owner = elem.owner.as_ref();
            while let Some(current) = owner {
                let normalized_owner = normalize_semantic_id(current.as_str());
                if normalized_owner == normalized_root
                    || normalized_owner.starts_with(&format!("{normalized_root}::"))
                {
                    return true;
                }
                owner = graph
                    .semantic
                    .elements
                    .get(current)
                    .and_then(|parent| parent.owner.as_ref());
            }
            legacy_scope_contains(graph, root, elem)
        }
    }
}

fn semantic_ids_on_nodes(
    graph: &DefinitionGraph,
    input: &LayoutInput,
) -> BTreeMap<String, InstancePath> {
    let by_span: BTreeMap<(String, usize, usize), Vec<&SemanticElement>> = graph
        .semantic
        .elements
        .values()
        .fold(BTreeMap::new(), |mut acc, elem| {
            acc.entry((elem.span.file.clone(), elem.span.start, elem.span.end))
                .or_default()
                .push(elem);
            acc
        });
    let by_normalized: BTreeMap<String, Vec<&SemanticElement>> = graph
        .semantic
        .elements
        .values()
        .fold(BTreeMap::new(), |mut out, elem| {
            out.entry(normalize_semantic_id(elem.id.as_str()))
                .or_default()
                .push(elem);
            out
        });
    let mut out = BTreeMap::new();
    for node in &input.nodes {
        let Some(leaf) = node.path.leaf() else {
            continue;
        };
        let matches_shape = |elem: &&SemanticElement| {
            spec_for_metaclass(&elem.metaclass).is_none_or(|spec| {
                spec.shape == node.shape
                    || (elem.metaclass == "PartUsage" && node.shape == NodeShape::ActorStickFigure)
            })
        };
        let normalized = by_normalized
            .get(&normalize_semantic_id(leaf.as_str()))
            .into_iter()
            .flatten();
        let elem = normalized
            .clone()
            .copied()
            .filter(matches_shape)
            .find(|elem| {
                elem.span.file == node.span.file
                    && node.span.start <= elem.span.start
                    && elem.span.start <= node.span.end
            })
            .or_else(|| normalized.copied().find(matches_shape))
            .or_else(|| {
                by_span
                    .get(&(node.span.file.clone(), node.span.start, node.span.end))
                    .into_iter()
                    .flatten()
                    .copied()
                    .find(matches_shape)
            });
        if let Some(elem) = elem {
            out.entry(elem.id.as_str().to_string())
                .or_insert_with(|| node.path.clone());
        }
    }
    out
}

fn visible_semantic_owner(
    graph: &DefinitionGraph,
    owner: &ElementId,
    paths_by_id: &BTreeMap<String, InstancePath>,
) -> Option<InstancePath> {
    let mut current = Some(owner);
    while let Some(candidate) = current {
        if let Some(path) = paths_by_id.get(candidate.as_str()).or_else(|| {
            paths_by_id
                .iter()
                .find(|(id, _)| {
                    normalize_semantic_id(id) == normalize_semantic_id(candidate.as_str())
                })
                .map(|(_, path)| path)
        }) {
            return Some(path.clone());
        }
        current = graph
            .semantic
            .elements
            .get(candidate)
            .and_then(|element| element.owner.as_ref());
    }
    None
}

fn is_semantic_scope_root(scope: &ViewScope, owner: &ElementId) -> bool {
    matches!(
        scope,
        ViewScope::AdHocRoot(root)
            if normalize_semantic_id(root.as_str()) == normalize_semantic_id(owner.as_str())
    )
}

pub(crate) fn populate_semantic_fallback_nodes(
    graph: &DefinitionGraph,
    scope: &ViewScope,
    view_kind: ViewKind,
    filter: Option<&ViewFilter>,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) {
    let end_feature_targets: BTreeSet<String> = graph
        .semantic
        .relationships
        .iter()
        .filter(|relationship| relationship.metaclass == "EndFeatureMembership")
        .map(|relationship| relationship.target.clone())
        .collect();
    let renderable_reference_sources: BTreeSet<String> = graph
        .semantic
        .relationships
        .iter()
        .filter(|relationship| {
            matches!(
                relationship.kind,
                syssur_model::RelationshipKind::ReferenceSubsetting
                    | syssur_model::RelationshipKind::Include
            )
        })
        .map(|relationship| relationship.source.clone())
        .collect();
    let mut paths_by_id = semantic_ids_on_nodes(graph, input);
    let mut pending: Vec<&SemanticElement> = graph
        .semantic
        .elements
        .values()
        .filter(|elem| {
            is_standalone_node(elem, &end_feature_targets)
                && standard_view_allows_metaclass(view_kind, &elem.metaclass)
                && semantic_scope_allows(graph, scope, filter, elem, &renderable_reference_sources)
        })
        .filter(|elem| !paths_by_id.contains_key(elem.id.as_str()))
        .collect();
    pending.sort_by_key(|elem| elem.id.as_str().matches("::").count());

    let mut unresolved = Vec::new();
    for elem in pending {
        let Some(spec) = spec_for_metaclass(&elem.metaclass) else {
            continue;
        };
        let parent = elem
            .owner
            .as_ref()
            .and_then(|owner| visible_semantic_owner(graph, owner, &paths_by_id));
        if elem
            .owner
            .as_ref()
            .is_some_and(|owner| parent.is_none() && !is_semantic_scope_root(scope, owner))
        {
            unresolved.push(elem);
            continue;
        }
        push_semantic_element_node(
            graph,
            elem,
            parent,
            spec.shape,
            spec.stereotype,
            input,
            meta,
        );
        paths_by_id.insert(
            elem.id.as_str().to_string(),
            input
                .nodes
                .last()
                .expect("semantic fallback node")
                .path
                .clone(),
        );
    }

    while !unresolved.is_empty() {
        let before = unresolved.len();
        let current = std::mem::take(&mut unresolved);
        let mut next = Vec::new();
        for elem in current {
            let parent = elem
                .owner
                .as_ref()
                .and_then(|owner| visible_semantic_owner(graph, owner, &paths_by_id));
            if elem
                .owner
                .as_ref()
                .is_some_and(|owner| parent.is_none() && !is_semantic_scope_root(scope, owner))
            {
                next.push(elem);
                continue;
            }
            let spec = spec_for_metaclass(&elem.metaclass).expect("checked semantic node spec");
            push_semantic_element_node(
                graph,
                elem,
                parent,
                spec.shape,
                spec.stereotype,
                input,
                meta,
            );
            paths_by_id.insert(
                elem.id.as_str().to_string(),
                input
                    .nodes
                    .last()
                    .expect("semantic fallback node")
                    .path
                    .clone(),
            );
        }
        unresolved = next;
        if unresolved.len() == before {
            break;
        }
    }

    let parents: BTreeSet<String> = input
        .nodes
        .iter()
        .filter_map(|node| node.parent.as_ref().map(InstancePath::canonical_key))
        .collect();
    for node in &mut input.nodes {
        if !parents.contains(&node.path.canonical_key()) {
            continue;
        }
        match node.shape {
            NodeShape::PartBlock => node.header_height = node.header_height.max(46.0),
            NodeShape::ActionBox | NodeShape::StateBox | NodeShape::GenericElement => {
                node.header_height = node.header_height.max(36.0)
            }
            _ => {}
        }
    }
}

pub(crate) fn populate_semantic_membership_compartments(
    graph: &DefinitionGraph,
    input: &LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) {
    let relationships_by_source =
        super::helpers::semantic_membership_relationships_by_source(graph);
    let visible_semantic_ids: BTreeSet<String> =
        semantic_ids_on_nodes(graph, input).into_keys().collect();
    let by_normalized: BTreeMap<String, Vec<&SemanticElement>> = graph
        .semantic
        .elements
        .values()
        .fold(BTreeMap::new(), |mut out, element| {
            out.entry(normalize_semantic_id(element.id.as_str()))
                .or_default()
                .push(element);
            out
        });
    let by_file: BTreeMap<String, Vec<&SemanticElement>> =
        graph
            .semantic
            .elements
            .values()
            .fold(BTreeMap::new(), |mut out, element| {
                out.entry(element.span.file.clone())
                    .or_default()
                    .push(element);
                out
            });
    for node in &input.nodes {
        let Some(leaf) = node.path.leaf() else {
            continue;
        };
        let Some(node_meta) = meta.get_mut(&node.path.canonical_key()) else {
            continue;
        };
        let candidates: Vec<_> = graph
            .semantic
            .elements
            .get(leaf)
            .into_iter()
            .chain(
                by_normalized
                    .get(&normalize_semantic_id(leaf.as_str()))
                    .into_iter()
                    .flatten()
                    .copied(),
            )
            .collect();
        let rendered_ports: BTreeSet<String> =
            node.ports.iter().map(|port| port.name.clone()).collect();
        for element in &candidates {
            super::helpers::append_semantic_membership_compartments(
                graph,
                &relationships_by_source,
                &rendered_ports,
                &visible_semantic_ids,
                &element.id,
                None,
                &mut node_meta.attributes,
            );
        }
        let normalized_owners: BTreeSet<String> = candidates
            .iter()
            .map(|element| normalize_semantic_id(element.id.as_str()))
            .collect();
        for port in &node.ports {
            for element in by_file
                .get(&port.span.file)
                .into_iter()
                .flatten()
                .filter(|element| {
                    element.metaclass == "PortUsage"
                        && element
                            .name
                            .as_deref()
                            .is_some_and(|name| name == port.name)
                        && ((port.span.start <= element.span.start
                            && element.span.start <= port.span.end)
                            || element.owner.as_ref().is_some_and(|owner| {
                                normalized_owners.contains(&normalize_semantic_id(owner.as_str()))
                            }))
                })
            {
                super::helpers::append_semantic_membership_compartments(
                    graph,
                    &relationships_by_source,
                    &rendered_ports,
                    &visible_semantic_ids,
                    &element.id,
                    Some(&port.name),
                    &mut node_meta.attributes,
                );
            }
            for owner in &candidates {
                let expected = format!("{}::{}", owner.id, port.name);
                let normalized = normalize_semantic_id(&expected);
                let exact = graph
                    .semantic
                    .elements
                    .get(&ElementId::new(&expected))
                    .into_iter();
                let normalized = by_normalized
                    .get(&normalized)
                    .into_iter()
                    .flatten()
                    .copied();
                for element in exact.chain(normalized) {
                    if element.metaclass != "PortUsage" {
                        continue;
                    }
                    super::helpers::append_semantic_membership_compartments(
                        graph,
                        &relationships_by_source,
                        &rendered_ports,
                        &visible_semantic_ids,
                        &element.id,
                        Some(&port.name),
                        &mut node_meta.attributes,
                    );
                }
            }
        }
    }
}

fn push_semantic_element_node(
    graph: &DefinitionGraph,
    elem: &SemanticElement,
    parent: Option<InstancePath>,
    shape: NodeShape,
    stereotype: &str,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) {
    let path = match parent.as_ref() {
        Some(parent) => parent.push(elem.id.clone()),
        None => InstancePath::root(elem.id.clone()),
    };
    let label = elem.name.clone().unwrap_or_else(|| {
        graph
            .semantic
            .relationships
            .iter()
            .find(|relationship| {
                relationship.source == elem.id.as_str()
                    && matches!(
                        relationship.kind,
                        syssur_model::RelationshipKind::ReferenceSubsetting
                            | syssur_model::RelationshipKind::Include
                    )
            })
            .map(|relationship| {
                relationship
                    .target
                    .rsplit("::")
                    .next()
                    .unwrap_or(&relationship.target)
            })
            .unwrap_or_else(|| {
                elem.metaclass
                    .rsplit("Usage")
                    .next()
                    .unwrap_or(&elem.metaclass)
            })
            .to_string()
    });
    let type_name = elem.type_refs.first().map(|id| id.short_name().to_string());
    let specializes = (!elem.specializes.is_empty()).then(|| {
        elem.specializes
            .iter()
            .map(|id| id.short_name())
            .collect::<Vec<_>>()
            .join(", ")
    });
    let mut attributes = Vec::new();
    if let Some(doc) = elem
        .doc
        .as_deref()
        .map(format_single_line_doc)
        .filter(|doc| !doc.is_empty())
    {
        attributes.push("## doc".to_string());
        attributes.push(doc);
    }
    let (width, height) = match shape {
        NodeShape::PartBlock => fit_part_block_size(&PartBlockSizing {
            stereotype,
            label: &label,
            type_name: type_name.as_deref(),
            specializes: specializes.as_deref(),
            multiplicity: None,
            origin: &FeatureOrigin::Owned,
            attributes: &attributes,
            port_count: 0,
        }),
        NodeShape::ActionBox | NodeShape::StateBox => {
            fit_labeled_box_size(stereotype, &label, false, 130.0)
        }
        NodeShape::RequirementCard | NodeShape::ConstraintCard => fit_requirement_card_size(
            stereotype,
            None,
            &label,
            type_name.as_deref(),
            &attributes,
            elem.doc.as_deref(),
        ),
        NodeShape::TerminateCross => (28.0, 28.0),
        NodeShape::StartCircle | NodeShape::DoneBullseye => (28.0, 28.0),
        NodeShape::ForkJoinBar => (140.0, 14.0),
        NodeShape::DecideDiamond | NodeShape::MergeDiamond => (34.0, 34.0),
        _ => fit_generic_element_size(
            stereotype,
            &label,
            type_name.as_deref(),
            shape,
            elem.doc.is_some(),
        ),
    };
    let header_height = if shape == NodeShape::PartBlock {
        part_block_container_top_inset(&FeatureOrigin::Owned, &attributes)
    } else {
        0.0
    };
    input.nodes.push(LayoutNodeSpec {
        path: path.clone(),
        parent,
        label: label.clone(),
        shape,
        width,
        height,
        header_height,
        ports: vec![],
        span: elem.span.clone(),
    });
    meta.insert(
        path.canonical_key(),
        NodeMeta {
            is_def: elem.is_def,
            type_name,
            type_def: elem
                .type_refs
                .first()
                .cloned()
                .or_else(|| Some(elem.id.clone())),
            specializes,
            multiplicity: None,
            source_file: elem.span.file.clone(),
            origin: FeatureOrigin::Owned,
            attributes,
            short_id: None,
            doc: elem.doc.clone(),
            stereotype: stereotype.to_string(),
            badges: badges_for_element(graph, &elem.id),
            icon_uri: None,
        },
    );
}
