use super::requirements::{
    push_requirement_node_recursive, resolve_trace_target_context,
    resolve_visible_requirement_path,
};
use super::sizing::{
    fit_generic_element_size, fit_labeled_box_size, fit_part_block_size, fit_requirement_card_size,
    part_block_container_top_inset,
};
use super::ViewScope;
use crate::canvas::NodeMeta;
use std::collections::{BTreeMap, BTreeSet};
use syssur_layout::{LayoutEdgeSpec, LayoutInput, LayoutNodeSpec, LayoutPortSpec, NodeShape};
use syssur_model::{
    DefinitionGraph, ElementId, FeatureOrigin, InstanceNode, InstancePath, RelationshipKind,
    SysmlElementKind, ViewFilter, ViewKind,
};

fn collect_instantiated_part_defs(
    graph: &DefinitionGraph,
    filter: &ViewFilter,
) -> BTreeSet<ElementId> {
    fn visit_usage(
        graph: &DefinitionGraph,
        u: &syssur_model::PartUsage,
        out: &mut BTreeSet<ElementId>,
    ) {
        if let Some(ref td) = u.type_def {
            out.insert(td.clone());
            if let Some(pd) = graph.resolve_part_def(td) {
                out.insert(pd.id.clone());
            }
        }
        for child in &u.nested_parts {
            visit_usage(graph, child, out);
        }
    }

    let mut out = BTreeSet::new();
    for pd in graph.part_defs.values() {
        if !filter.matches_element(&pd.id) {
            continue;
        }
        for u in &pd.parts {
            visit_usage(graph, u, &mut out);
        }
    }
    for u in graph.top_level_parts.values() {
        if !filter.matches_element(&u.id) {
            continue;
        }
        visit_usage(graph, u, &mut out);
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn populate_filtered_structural_nodes(
    graph: &DefinitionGraph,
    view_kind: ViewKind,
    include_root_parent: bool,
    filter: &ViewFilter,
    max_part_defs: usize,
    max_extras: usize,
    expanded_keys: &mut BTreeSet<String>,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) {
    let part_def_roots: Vec<ElementId> = graph
        .part_defs
        .keys()
        .filter(|id| filter.matches_element(id))
        .cloned()
        .collect();
    let instantiated_types = collect_instantiated_part_defs(graph, filter);

    let max_depth = if view_kind == ViewKind::Interconnection {
        4
    } else {
        2
    };
    let expand_matched_descendants = view_kind == ViewKind::Interconnection;

    let before_count = input.nodes.len();
    let mut shown_part_defs = 0usize;
    if filter.allows_metaclass("PartDefinition") {
        for root in &part_def_roots {
            if shown_part_defs >= max_part_defs {
                break;
            }
            if let Some(tree) = InstanceNode::expand_from_graph(graph, root, max_depth) {
                if !filter.expose_patterns.is_empty()
                    || !tree.children.is_empty()
                    || !instantiated_types.contains(root)
                    || graph.part_defs.len() <= 6
                {
                    shown_part_defs += 1;
                    collect_layout_nodes_filtered(
                        graph,
                        &tree,
                        None,
                        include_root_parent,
                        Some(filter),
                        expand_matched_descendants,
                        expanded_keys,
                        input,
                        meta,
                    );
                }
            }
        }
    }

    if filter.allows_metaclass("PartUsage") {
        for root_id in graph.top_level_parts.keys() {
            let root_prefix = format!("{}::", root_id.as_str());
            let root_relevant = filter.expose_patterns.is_empty()
                || filter.matches_element(root_id)
                || filter
                    .expose_patterns
                    .iter()
                    .any(|p| p.starts_with(&root_prefix));
            if !root_relevant {
                continue;
            }
            if let Some(tree) = InstanceNode::expand_from_graph(graph, root_id, max_depth.max(3)) {
                collect_layout_nodes_filtered(
                    graph,
                    &tree,
                    None,
                    include_root_parent,
                    Some(filter),
                    expand_matched_descendants,
                    expanded_keys,
                    input,
                    meta,
                );
            }
        }
    }

    if input.nodes.len() == before_count && filter.allows_metaclass("PartDefinition") {
        for root in part_def_roots.iter().take(max_part_defs) {
            if let Some(tree) = InstanceNode::expand_from_graph(graph, root, max_depth) {
                collect_layout_nodes_filtered(
                    graph,
                    &tree,
                    None,
                    include_root_parent,
                    Some(filter),
                    expand_matched_descendants,
                    expanded_keys,
                    input,
                    meta,
                );
            }
        }
    }

    if view_kind != ViewKind::General {
        return;
    }

    let mut extra_count = 0usize;
    for req in graph.requirements.values() {
        if extra_count >= max_extras {
            break;
        }
        let req_meta = if req.is_usage {
            "RequirementUsage"
        } else {
            "RequirementDefinition"
        };
        if filter.allows_metaclass(req_meta) && filter.matches_element(&req.id) {
            push_requirement_node_recursive(
                graph,
                req,
                expanded_keys,
                &mut extra_count,
                max_extras,
                input,
                meta,
            );
        }
    }

    for st in graph.states.values() {
        if extra_count >= max_extras {
            break;
        }
        let st_meta = if st.is_def {
            "StateDefinition"
        } else {
            "StateUsage"
        };
        if filter.allows_metaclass(st_meta) && filter.matches_element(&st.id) {
            let path = InstancePath::root(st.id.clone());
            if expanded_keys.insert(path.canonical_key()) {
                extra_count += 1;
                let st_stereo = if st.is_def {
                    "«state def»".to_string()
                } else {
                    "«state»".to_string()
                };
                let (width, height) = fit_labeled_box_size(&st_stereo, &st.name, false, 130.0);
                input.nodes.push(LayoutNodeSpec {
                    path: path.clone(),
                    parent: None,
                    label: st.name.clone(),
                    shape: NodeShape::StateBox,
                    width,
                    height,
                    header_height: 0.0,
                    ports: vec![],
                    span: st.span.clone(),
                });
                meta.insert(
                    path.canonical_key(),
                    NodeMeta {
                        is_def: st.is_def,
                        type_name: None,
                        type_def: Some(st.id.clone()),
                        specializes: None,
                        multiplicity: None,
                        source_file: st.span.file.clone(),
                        origin: FeatureOrigin::Owned,
                        attributes: vec![],
                        short_id: None,
                        doc: st.doc.clone(),
                        stereotype: st_stereo,
                    },
                );
            }
        }
    }

    for elem in graph.generic_elements.values() {
        if extra_count >= max_extras {
            break;
        }
        let elem_metaclass = sysml_metaclass_for_generic(elem.kind, elem.is_def);
        if !filter.allows_metaclass(elem_metaclass) {
            continue;
        }
        if !filter.matches_element(&elem.id) {
            continue;
        }
        let path = InstancePath::root(elem.id.clone());
        if !expanded_keys.insert(path.canonical_key()) {
            continue;
        }
        extra_count += 1;
        let (shape, stereo) = match elem.kind {
            SysmlElementKind::Constraint | SysmlElementKind::Concern => {
                (NodeShape::ConstraintCard, "«constraint»")
            }
            SysmlElementKind::UseCase
            | SysmlElementKind::AnalysisCase
            | SysmlElementKind::VerificationCase
            | SysmlElementKind::Case => (
                NodeShape::CaseOval,
                match elem.kind {
                    SysmlElementKind::UseCase => "«use case»",
                    SysmlElementKind::AnalysisCase => "«analysis»",
                    SysmlElementKind::VerificationCase => "«verification»",
                    _ => "«case»",
                },
            ),
            _ => (
                NodeShape::GenericElement,
                match elem.kind {
                    SysmlElementKind::Item => "«item»",
                    SysmlElementKind::Attribute => "«attribute»",
                    SysmlElementKind::Enum => "«enum»",
                    SysmlElementKind::Occurrence => "«occurrence»",
                    SysmlElementKind::Calc => "«calc»",
                    SysmlElementKind::Interface => "«interface»",
                    SysmlElementKind::Viewpoint => "«viewpoint»",
                    SysmlElementKind::Metadata => "«metadata»",
                    SysmlElementKind::Comment => "«comment»",
                    _ => "«element»",
                },
            ),
        };
        let type_name = elem.type_ref.as_ref().map(|t| t.short_name().to_string());
        let (width, height) = if shape == NodeShape::ConstraintCard {
            fit_requirement_card_size(
                stereo,
                elem.short_id.as_deref(),
                &elem.name,
                type_name.as_deref(),
                &[],
                elem.doc.as_deref(),
            )
        } else {
            fit_generic_element_size(
                stereo,
                &elem.name,
                type_name.as_deref(),
                shape,
                elem.doc.is_some(),
            )
        };
        input.nodes.push(LayoutNodeSpec {
            path: path.clone(),
            parent: None,
            label: elem.name.clone(),
            shape,
            width,
            height,
            header_height: 0.0,
            ports: vec![],
            span: elem.span.clone(),
        });
        meta.insert(
            path.canonical_key(),
            NodeMeta {
                is_def: elem.is_def,
                type_name,
                type_def: Some(elem.id.clone()),
                specializes: None,
                multiplicity: None,
                source_file: elem.span.file.clone(),
                origin: FeatureOrigin::Owned,
                attributes: vec![],
                short_id: elem.short_id.clone(),
                doc: elem.doc.clone(),
                stereotype: stereo.to_string(),
            },
        );
    }
}

pub(super) fn build_structural_layout(
    graph: &DefinitionGraph,
    scope: &ViewScope,
    view_kind: ViewKind,
    filter: Option<&ViewFilter>,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) {
    let mut expanded_keys = BTreeSet::new();
    let include_root_parent = view_kind == ViewKind::Interconnection;

    match scope {
        ViewScope::SysmlView(_) => {
            let f = filter.cloned().unwrap_or_default();
            populate_filtered_structural_nodes(
                graph,
                view_kind,
                include_root_parent,
                &f,
                48,
                usize::MAX,
                &mut expanded_keys,
                input,
                meta,
            );
        }
        ViewScope::AdHocRoot(root_id) => {
            if let Some(tree) = InstanceNode::expand_from_graph(graph, root_id, 4) {
                collect_layout_nodes_filtered(
                    graph,
                    &tree,
                    None,
                    include_root_parent,
                    None,
                    view_kind == ViewKind::Interconnection,
                    &mut expanded_keys,
                    input,
                    meta,
                );
            } else if graph.packages.contains_key(root_id) {
                let pkg_filter = ViewFilter {
                    expose_patterns: vec![format!("{}::**", root_id.as_str())],
                    element_filters: Vec::new(),
                    include_relationships: Vec::new(),
                };
                populate_filtered_structural_nodes(
                    graph,
                    view_kind,
                    include_root_parent,
                    &pkg_filter,
                    48,
                    48,
                    &mut expanded_keys,
                    input,
                    meta,
                );
            }
        }
    }

    let visible_by_short: BTreeMap<String, InstancePath> = input
        .nodes
        .iter()
        .map(|n| (n.label.clone(), n.path.clone()))
        .collect();

    for (idx, conn) in graph.connections.iter().enumerate() {
        if let Some(f) = filter {
            if !f.allows_relationship(conn.kind) {
                continue;
            }
        }
        let (src_part, src_port) = split_port_ref(&conn.source_path);
        let (dst_part, dst_port) = split_port_ref(&conn.target_path);
        if let (Some(src_node), Some(dst_node)) = (
            resolve_connection_node_path(src_part, &conn.owner_scope, &input.nodes, &visible_by_short),
            resolve_connection_node_path(dst_part, &conn.owner_scope, &input.nodes, &visible_by_short),
        ) {
            input.edges.push(LayoutEdgeSpec {
                id: format!("{}#{idx}", conn.id),
                source_node: src_node.clone(),
                source_port: src_port.map(str::to_string),
                target_node: dst_node.clone(),
                target_port: dst_port.map(str::to_string),
                kind: conn.kind,
                label: match (&conn.name, &conn.interface_def) {
                    (Some(n), Some(idef)) => Some(format!("{n} : {}", idef.short_name())),
                    (Some(n), None) => Some(n.clone()),
                    (None, Some(idef)) => Some(format!(": {}", idef.short_name())),
                    (None, None) => match conn.kind {
                        RelationshipKind::Flow => Some("«flow»".into()),
                        RelationshipKind::Allocate => Some("«allocate»".into()),
                        RelationshipKind::Dependency => Some("«dependency»".into()),
                        RelationshipKind::Binding => Some("=".into()),
                        _ => None,
                    },
                },
                guard: None,
                span: conn.span.clone(),
            });
        }
    }

    if view_kind == ViewKind::General {
        let mut related_by_target: BTreeMap<String, InstancePath> = BTreeMap::new();
        for (idx, link) in graph.trace_links.iter().enumerate() {
            if link.kind != RelationshipKind::Satisfy && link.kind != RelationshipKind::Verify {
                continue;
            }
            let target_leaf = link.target.rsplit('.').next().unwrap_or(&link.target);
            if let Some(req_node) = resolve_visible_requirement_path(&link.requirement, &input.nodes)
            {
                let target_is_simple = !link.target.contains("::") && !link.target.contains('.');
                let exact_target_id = ElementId::new(&link.target);
                let part_node = related_by_target
                    .get(&link.target)
                    .cloned()
                    .or_else(|| {
                        input
                            .nodes
                            .iter()
                            .find(|n| {
                                n.shape != NodeShape::RequirementCard
                                    && (n.path.leaf() == Some(&exact_target_id)
                                        || (target_is_simple && n.label == target_leaf))
                            })
                            .map(|n| n.path.clone())
                    })
                    .unwrap_or_else(|| {
                        let resolved = resolve_trace_target_context(
                            graph,
                            &link.target,
                            link.kind,
                            &link.span.file,
                        );
                        let path = InstancePath::root(resolved.element_id.clone());
                        if expanded_keys.insert(path.canonical_key()) {
                            let (width, height) = if resolved.shape == NodeShape::PartBlock {
                                fit_part_block_size(
                                    &resolved.stereotype,
                                    &resolved.label,
                                    resolved.type_name.as_deref(),
                                    None,
                                    None,
                                    &FeatureOrigin::Owned,
                                    &resolved.attributes,
                                    0,
                                )
                            } else {
                                fit_generic_element_size(
                                    &resolved.stereotype,
                                    &resolved.label,
                                    resolved.type_name.as_deref(),
                                    resolved.shape,
                                    false,
                                )
                            };
                            let header_height = if resolved.shape == NodeShape::PartBlock {
                                part_block_container_top_inset(
                                    &FeatureOrigin::Owned,
                                    &resolved.attributes,
                                )
                            } else {
                                0.0
                            };
                            input.nodes.push(LayoutNodeSpec {
                                path: path.clone(),
                                parent: None,
                                label: resolved.label,
                                shape: resolved.shape,
                                width,
                                height,
                                header_height,
                                ports: vec![],
                                span: resolved.span,
                            });
                            meta.insert(
                                path.canonical_key(),
                                NodeMeta {
                                    is_def: resolved.is_def,
                                    type_name: resolved.type_name,
                                    type_def: resolved.type_def.or(Some(resolved.element_id)),
                                    specializes: None,
                                    multiplicity: None,
                                    source_file: resolved.source_file,
                                    origin: FeatureOrigin::Owned,
                                    attributes: resolved.attributes,
                                    short_id: None,
                                    doc: None,
                                    stereotype: resolved.stereotype,
                                },
                            );
                        }
                        related_by_target.insert(link.target.clone(), path.clone());
                        path
                    });

                let lbl = if link.kind == RelationshipKind::Verify {
                    "«verify»"
                } else if link.is_asserted && link.is_negated {
                    "«assert not satisfy»"
                } else if link.is_negated {
                    "«not satisfy»"
                } else if link.is_asserted {
                    "«assert satisfy»"
                } else {
                    "«satisfy»"
                };
                input.edges.push(LayoutEdgeSpec {
                    id: format!("trace#{idx}"),
                    source_node: part_node,
                    source_port: None,
                    target_node: req_node,
                    target_port: None,
                    kind: link.kind,
                    label: Some(lbl.to_string()),
                    guard: None,
                    span: link.span.clone(),
                });
            }
        }

        for (idx, req) in graph.requirements.values().enumerate() {
            if !req.is_usage {
                continue;
            }
            let src_path = InstancePath::root(req.id.clone());
            if !expanded_keys.contains(&src_path.canonical_key()) {
                continue;
            }
            if let Some(ref td) = req.type_def {
                if let Some(def_req) = graph.resolve_requirement(td) {
                    if def_req.id != req.id {
                        let dst_path = InstancePath::root(def_req.id.clone());
                        if expanded_keys.contains(&dst_path.canonical_key()) {
                            input.edges.push(LayoutEdgeSpec {
                                id: format!("req_type#{idx}"),
                                source_node: src_path,
                                source_port: None,
                                target_node: dst_path,
                                target_port: None,
                                kind: RelationshipKind::Specialization,
                                label: Some("typed by".to_string()),
                                guard: None,
                                span: req.span.clone(),
                            });
                        }
                    }
                }
            }
        }

        for (idx, pd) in graph.part_defs.values().enumerate() {
            let def_path = InstancePath::root(pd.id.clone());
            let sub_node = if expanded_keys.contains(&def_path.canonical_key()) {
                Some(def_path)
            } else {
                visible_by_short.get(&pd.name).cloned()
            };
            if let Some(sub_node) = sub_node {
                for sup in &pd.specializes {
                    let sup_resolved = graph
                        .resolve_part_def(sup)
                        .map(|s| InstancePath::root(s.id.clone()))
                        .filter(|p| expanded_keys.contains(&p.canonical_key()));
                    let sup_node =
                        sup_resolved.or_else(|| visible_by_short.get(sup.short_name()).cloned());
                    if let Some(sup_node) = sup_node {
                        input.edges.push(LayoutEdgeSpec {
                            id: format!("spec#{idx}#{}", sup.short_name()),
                            source_node: sub_node.clone(),
                            source_port: None,
                            target_node: sup_node,
                            target_port: None,
                            kind: RelationshipKind::Specialization,
                            label: Some(":>".to_string()),
                            guard: None,
                            span: pd.span.clone(),
                        });
                    }
                }
            }
        }
    }
}

fn find_part_multiplicity(graph: &DefinitionGraph, id: &ElementId) -> Option<u32> {
    let base = id.as_str().split('#').next().unwrap_or(id.as_str());
    let base_id = ElementId::new(base);
    fn search(u: &syssur_model::PartUsage, id: &ElementId) -> Option<u32> {
        if &u.id == id {
            return u.multiplicity;
        }
        u.nested_parts.iter().find_map(|c| search(c, id))
    }
    graph
        .top_level_parts
        .values()
        .find_map(|u| search(u, &base_id))
        .or_else(|| {
            graph
                .part_defs
                .values()
                .flat_map(|pd| pd.parts.iter())
                .find_map(|u| search(u, &base_id))
        })
}

fn format_part_stereotype(
    is_def: bool,
    mods: Option<&syssur_model::ElementModifiers>,
) -> String {
    let mut words = Vec::new();
    if let Some(m) = mods {
        if m.is_variation {
            words.push("variation");
        } else if m.is_variant {
            words.push("variant");
        }
        if m.is_abstract {
            words.push("abstract");
        }
        if m.is_individual {
            words.push("individual");
        }
        if m.is_ref {
            words.push("ref");
        }
    }
    words.push(if is_def { "part def" } else { "part" });
    format!("«{}»", words.join(" "))
}

fn sysml_metaclass_for_generic(kind: SysmlElementKind, is_def: bool) -> &'static str {
    match (kind, is_def) {
        (SysmlElementKind::Constraint, true) => "ConstraintDefinition",
        (SysmlElementKind::Constraint, false) => "ConstraintUsage",
        (SysmlElementKind::Concern, true) => "ConcernDefinition",
        (SysmlElementKind::Concern, false) => "ConcernUsage",
        (SysmlElementKind::UseCase, true) => "UseCaseDefinition",
        (SysmlElementKind::UseCase, false) => "UseCaseUsage",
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
        (SysmlElementKind::Occurrence, false) => "OccurrenceUsage",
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
        (SysmlElementKind::Flow, true) => "FlowConnectionDefinition",
        (SysmlElementKind::Flow, false) => "FlowConnectionUsage",
        (SysmlElementKind::Comment, _) => "Comment",
        (SysmlElementKind::Alias, _) => "Alias",
        (SysmlElementKind::Filter, _) => "Filter",
        _ => "Element",
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_layout_nodes_filtered(
    graph: &DefinitionGraph,
    node: &InstanceNode,
    parent_path: Option<&InstancePath>,
    is_compound_root: bool,
    filter: Option<&ViewFilter>,
    expand_matched_descendants: bool,
    seen_keys: &mut BTreeSet<String>,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) {
    let self_matches = filter.is_none_or(|f| {
        node.path.leaf().is_some_and(|leaf| {
            let type_ok = node.type_def.as_ref().is_some_and(|td| f.matches_element(td));
            f.matches_element(leaf) || type_ok
        })
    });

    if self_matches {
        let key = node.path.canonical_key();
        if seen_keys.insert(key.clone()) {
            let attributes: Vec<String> = node
                .attributes
                .iter()
                .map(|a| {
                    if matches!(a.origin, FeatureOrigin::Inherited(_)) {
                        format!("^{}", a.display_label())
                    } else {
                        a.display_label()
                    }
                })
                .collect();

            let ports: Vec<LayoutPortSpec> = node
                .ports
                .iter()
                .map(|p| LayoutPortSpec {
                    name: p.name.clone(),
                    direction: p.direction,
                    is_conjugated: p.is_conjugated,
                    type_label: p.port_def.as_ref().map(|d| d.short_name().to_string()),
                    span: p.span.clone(),
                })
                .collect();

            let leaf_id = node.path.leaf();
            let base_leaf = leaf_id.map(|leaf| {
                ElementId::new(leaf.as_str().split('#').next().unwrap_or(leaf.as_str()))
            });
            let is_def = node.path.0.len() == 1
                && leaf_id.is_some_and(|leaf| graph.part_defs.contains_key(leaf));
            let mods = base_leaf
                .as_ref()
                .and_then(|id| graph.element_modifiers.get(id));
            let stereotype = format_part_stereotype(is_def, mods);
            let specializes = if is_def {
                leaf_id
                    .and_then(|leaf| graph.part_defs.get(leaf))
                    .filter(|pd| !pd.specializes.is_empty())
                    .map(|pd| {
                        pd.specializes
                            .iter()
                            .map(|s| s.short_name())
                            .collect::<Vec<_>>()
                            .join(", ")
                    })
            } else {
                None
            };
            let multiplicity = if is_def {
                None
            } else {
                leaf_id.and_then(|leaf| find_part_multiplicity(graph, leaf))
            };
            let type_name = node.type_def.as_ref().map(|d| d.short_name().to_string());
            let (width, height) = fit_part_block_size(
                &stereotype,
                &node.label,
                type_name.as_deref(),
                specializes.as_deref(),
                multiplicity,
                &node.origin,
                &attributes,
                ports.len(),
            );
            let header_height = part_block_container_top_inset(&node.origin, &attributes);
            input.nodes.push(LayoutNodeSpec {
                path: node.path.clone(),
                parent: if is_compound_root {
                    None
                } else {
                    parent_path.cloned()
                },
                label: node.label.clone(),
                shape: NodeShape::PartBlock,
                width,
                height,
                header_height,
                ports,
                span: node.span.clone(),
            });

            let source_file = node
                .type_def
                .as_ref()
                .and_then(|td| graph.resolve_part_def(td))
                .map(|pd| pd.span.file.clone())
                .unwrap_or_else(|| node.span.file.clone());

            meta.insert(
                key,
                NodeMeta {
                    is_def,
                    type_name,
                    type_def: node.type_def.clone(),
                    specializes,
                    multiplicity,
                    source_file,
                    origin: node.origin.clone(),
                    attributes,
                    short_id: None,
                    doc: None,
                    stereotype,
                },
            );
        }
    }

    let next_parent = if self_matches {
        if is_compound_root || expand_matched_descendants || parent_path.is_none() {
            Some(&node.path)
        } else {
            parent_path
        }
    } else {
        parent_path
    };
    let child_filter = if self_matches && expand_matched_descendants {
        None
    } else {
        filter
    };

    for child in &node.children {
        collect_layout_nodes_filtered(
            graph,
            child,
            next_parent,
            false,
            child_filter,
            expand_matched_descendants,
            seen_keys,
            input,
            meta,
        );
    }
}

fn path_matches_segments(path: &InstancePath, segments: &[&str]) -> bool {
    if segments.is_empty() || path.0.len() < segments.len() {
        return false;
    }
    path.0[path.0.len() - segments.len()..]
        .iter()
        .zip(segments.iter())
        .all(|(id, seg)| id.short_name() == *seg)
}

fn resolve_connection_node_path(
    part_ref: &str,
    owner_scope: &ElementId,
    nodes: &[LayoutNodeSpec],
    visible_by_short: &BTreeMap<String, InstancePath>,
) -> Option<InstancePath> {
    let segments: Vec<&str> = part_ref.split('.').filter(|s| !s.is_empty()).collect();
    let owner_key = owner_scope.as_str();
    let owner_short = owner_scope.short_name();
    if !segments.is_empty() {
        if !owner_key.is_empty() {
            if let Some(found) = nodes.iter().find(|n| {
                path_matches_segments(&n.path, &segments)
                    && n.path
                        .0
                        .iter()
                        .any(|seg| seg.as_str() == owner_key || seg.short_name() == owner_short)
            }) {
                return Some(found.path.clone());
            }
        }
        if let Some(found) = nodes
            .iter()
            .find(|n| path_matches_segments(&n.path, &segments))
        {
            return Some(found.path.clone());
        }
    }
    let short = part_ref.rsplit('.').next().unwrap_or(part_ref);
    visible_by_short.get(short).cloned()
}

pub(crate) fn split_port_ref(path: &str) -> (&str, Option<&str>) {
    match path.rsplit_once('.') {
        Some((part, port)) => (part, Some(port)),
        None => (path, None),
    }
}
