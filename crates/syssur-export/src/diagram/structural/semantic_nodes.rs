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

fn is_standalone_node(metaclass: &str) -> bool {
    let Some(spec) = spec_for_metaclass(metaclass) else {
        return false;
    };
    if spec.role != MetaclassRole::Node {
        return false;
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
) -> bool {
    if elem.span.file.starts_with("<stdlib>") || elem.name.is_none() {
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
            false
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
    let by_normalized: BTreeMap<String, &SemanticElement> = graph
        .semantic
        .elements
        .values()
        .map(|elem| (normalize_semantic_id(elem.id.as_str()), elem))
        .collect();
    let mut out = BTreeMap::new();
    for node in &input.nodes {
        let Some(leaf) = node.path.leaf() else {
            continue;
        };
        let elem = by_normalized
            .get(&normalize_semantic_id(leaf.as_str()))
            .copied()
            .or_else(|| {
                by_span
                    .get(&(node.span.file.clone(), node.span.start, node.span.end))
                    .and_then(|candidates| candidates.first().copied())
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

pub(crate) fn populate_semantic_fallback_nodes(
    graph: &DefinitionGraph,
    scope: &ViewScope,
    view_kind: ViewKind,
    filter: Option<&ViewFilter>,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) {
    let mut paths_by_id = semantic_ids_on_nodes(graph, input);
    let mut pending: Vec<&SemanticElement> = graph
        .semantic
        .elements
        .values()
        .filter(|elem| {
            is_standalone_node(&elem.metaclass)
                && standard_view_allows_metaclass(view_kind, &elem.metaclass)
                && semantic_scope_allows(graph, scope, filter, elem)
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
        if elem.owner.is_some() && parent.is_none() {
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
            let Some(parent) = parent else {
                next.push(elem);
                continue;
            };
            let spec = spec_for_metaclass(&elem.metaclass).expect("checked semantic node spec");
            push_semantic_element_node(
                graph,
                elem,
                Some(parent),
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
    let label = elem.name.clone().unwrap_or_default();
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
