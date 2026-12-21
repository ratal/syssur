mod edges;
mod filtered;
pub(crate) mod generic_nodes;
pub(crate) mod helpers;

use generic_nodes::{
    collect_instantiated_part_defs, expand_case_element_children, is_case_element_kind,
    push_generic_element_node, push_view_node,
};
pub use helpers::split_port_ref;
use helpers::{
    collect_layout_nodes_filtered, resolve_connection_endpoint, sysml_metaclass_for_generic,
    FilteredLayoutCollect, LayoutAccumulator,
};

use super::requirements::{
    push_requirement_node_recursive, resolve_trace_target_context, resolve_visible_requirement_path,
};
use super::sizing::{
    fit_generic_element_size, fit_labeled_box_size, fit_package_folder_size, fit_part_block_size,
    part_block_container_top_inset, PartBlockSizing, PACKAGE_CONTAINER_HEADER_H,
};
use super::NodeMeta;
use super::ViewScope;
use std::collections::{BTreeMap, BTreeSet};
use syssur_layout::{LayoutEdgeSpec, LayoutInput, LayoutNodeSpec, NodeShape};
use syssur_model::{
    DefinitionGraph, ElementId, FeatureOrigin, InstanceNode, InstancePath, RelationshipKind,
    SysmlElementKind, ViewFilter, ViewKind,
};

use edges::{emit_structural_extra_edges, prune_redundant_connection_def_boxes};
use filtered::{
    nest_occurrence_children, populate_filtered_structural_nodes, FilteredStructuralOpts,
};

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
        ViewScope::SysmlView(active_vid) => {
            let f = filter.cloned().unwrap_or_default();
            populate_filtered_structural_nodes(
                graph,
                &FilteredStructuralOpts {
                    view_kind,
                    include_root_parent,
                    filter: &f,
                    max_part_defs: 48,
                    max_extras: usize::MAX,
                    active_view_id: Some(active_vid),
                    show_root_packages: false,
                },
                &mut expanded_keys,
                input,
                meta,
            );
        }
        ViewScope::Workspace => {
            let mut expose_patterns = Vec::new();
            for pkg in graph.packages.values() {
                if !pkg.span.file.starts_with("<stdlib>") && !pkg.id.as_str().contains("::") {
                    expose_patterns.push(pkg.id.as_str().to_string());
                    expose_patterns.push(format!("{}::**", pkg.id.as_str()));
                }
            }
            for id in graph
                .part_defs
                .keys()
                .chain(graph.top_level_parts.keys())
                .chain(graph.generic_elements.keys())
                .chain(graph.actions.keys())
                .chain(graph.states.keys())
                .chain(graph.requirements.keys())
                .chain(graph.port_defs.keys())
                .chain(graph.views.keys())
            {
                if !id.as_str().contains("::") {
                    expose_patterns.push(id.as_str().to_string());
                }
            }
            let ws_filter = ViewFilter {
                expose_patterns,
                element_filters: Vec::new(),
                filter_exprs: Vec::new(),
                include_relationships: Vec::new(),
            };
            populate_filtered_structural_nodes(
                graph,
                &FilteredStructuralOpts {
                    view_kind,
                    include_root_parent,
                    filter: &ws_filter,
                    max_part_defs: 512,
                    max_extras: 512,
                    active_view_id: None,
                    show_root_packages: true,
                },
                &mut expanded_keys,
                input,
                meta,
            );
        }
        ViewScope::AdHocRoot(root_id) => {
            let prefer_pkg = view_kind == ViewKind::General && graph.packages.contains_key(root_id);
            if let Some(tree) = (!prefer_pkg)
                .then(|| InstanceNode::expand_from_graph(graph, root_id, 4))
                .flatten()
            {
                collect_layout_nodes_filtered(
                    graph,
                    &tree,
                    None,
                    FilteredLayoutCollect {
                        is_compound_root: include_root_parent,
                        filter: None,
                        expand_matched_descendants: view_kind == ViewKind::Interconnection,
                        compact_leaf_parts: false,
                    },
                    &mut LayoutAccumulator {
                        seen_keys: &mut expanded_keys,
                        input,
                        meta,
                    },
                );
                // Also surface nested Table 7 timeslices / snapshots / occurrences owned by this part
                let prefix = format!("{}::", root_id.as_str());
                let mut nested_occ: Vec<_> = graph
                    .generic_elements
                    .values()
                    .filter(|g| {
                        g.id.as_str().starts_with(&prefix)
                            && matches!(
                                g.kind,
                                SysmlElementKind::Occurrence
                                    | SysmlElementKind::Timeslice
                                    | SysmlElementKind::Snapshot
                                    | SysmlElementKind::EventOccurrence
                            )
                    })
                    .cloned()
                    .collect();
                if !nested_occ.is_empty() {
                    nested_occ.sort_by_key(|g| g.id.as_str().matches("::").count());
                    for g in &nested_occ {
                        push_generic_element_node(graph, g, &mut expanded_keys, input, meta);
                    }
                    nest_occurrence_children(graph, input, meta);
                }
            } else if let Some(pkg) = graph.packages.get(root_id) {
                let mut expose_patterns = vec![format!("{}::**", root_id.as_str())];
                for m in &pkg.filtered_members {
                    expose_patterns.push(m.as_str().to_string());
                }
                let pkg_filter = ViewFilter {
                    expose_patterns,
                    element_filters: Vec::new(),
                    filter_exprs: pkg.filter_exprs.clone(),
                    include_relationships: Vec::new(),
                };
                populate_filtered_structural_nodes(
                    graph,
                    &FilteredStructuralOpts {
                        view_kind,
                        include_root_parent,
                        filter: &pkg_filter,
                        max_part_defs: 256,
                        max_extras: 256,
                        active_view_id: None,
                        show_root_packages: false,
                    },
                    &mut expanded_keys,
                    input,
                    meta,
                );
                if input.nodes.is_empty() {
                    if let Some(pkg) = graph.packages.get(root_id) {
                        let path = InstancePath::root(pkg.id.clone());
                        if expanded_keys.insert(path.canonical_key()) {
                            let (width, height) = fit_package_folder_size(&pkg.name, &[], false);
                            input.nodes.push(LayoutNodeSpec {
                                path: path.clone(),
                                parent: None,
                                label: pkg.name.clone(),
                                shape: NodeShape::PackageFolder,
                                width,
                                height,
                                header_height: 0.0,
                                ports: vec![],
                                span: pkg.span.clone(),
                            });
                            meta.insert(
                                path.canonical_key(),
                                NodeMeta {
                                    is_def: false,
                                    type_name: None,
                                    type_def: Some(pkg.id.clone()),
                                    specializes: None,
                                    multiplicity: None,
                                    source_file: pkg.span.file.clone(),
                                    origin: FeatureOrigin::Owned,
                                    attributes: vec![],
                                    short_id: None,
                                    doc: None,
                                    stereotype: pkg.stereotype().to_string(),
                                    badges: super::badges_for_element(graph, &pkg.id),
                                    icon_uri: None,
                                },
                            );
                        }
                    }
                }
            } else if let Some(elem) = graph.generic_elements.get(root_id) {
                push_generic_element_node(graph, elem, &mut expanded_keys, input, meta);
                if is_case_element_kind(elem.kind) {
                    expand_case_element_children(graph, elem, &mut expanded_keys, input, meta);
                }
                if matches!(
                    elem.kind,
                    SysmlElementKind::Occurrence
                        | SysmlElementKind::Timeslice
                        | SysmlElementKind::Snapshot
                        | SysmlElementKind::Item
                ) {
                    let prefix = format!("{}::", root_id.as_str());
                    let mut nested: Vec<_> = graph
                        .generic_elements
                        .values()
                        .filter(|g| g.id.as_str().starts_with(&prefix))
                        .cloned()
                        .collect();
                    nested.sort_by_key(|g| g.id.as_str().matches("::").count());
                    for g in &nested {
                        push_generic_element_node(graph, g, &mut expanded_keys, input, meta);
                    }
                    // Also include referenced typed-by / specialized definitions for Table 7 context
                    let mut refs_to_show = Vec::new();
                    if let Some(ref tr) = elem.type_ref {
                        refs_to_show.push(tr.clone());
                    }
                    refs_to_show.extend(elem.specializes.iter().cloned());
                    for g in &nested {
                        if let Some(ref tr) = g.type_ref {
                            refs_to_show.push(tr.clone());
                        }
                        refs_to_show.extend(g.specializes.iter().cloned());
                    }
                    for r in refs_to_show {
                        let def_elem = graph.generic_elements.get(&r).or_else(|| {
                            graph.generic_elements.values().find(|d| {
                                d.is_def
                                    && (d.id.short_name() == r.short_name()
                                        || d.name == r.short_name())
                            })
                        });
                        if let Some(def_elem) = def_elem {
                            push_generic_element_node(
                                graph,
                                def_elem,
                                &mut expanded_keys,
                                input,
                                meta,
                            );
                        }
                    }
                    nest_occurrence_children(graph, input, meta);
                }
                if elem.kind == SysmlElementKind::Allocation {
                    let mut alloc_refs: Vec<ElementId> = elem.specializes.clone();
                    if let Some(ref tr) = elem.type_ref {
                        alloc_refs.push(tr.clone());
                    }
                    for r in alloc_refs {
                        let def_elem = graph.generic_elements.get(&r).or_else(|| {
                            graph.generic_elements.values().find(|d| {
                                d.is_def
                                    && (d.id.short_name() == r.short_name()
                                        || d.name == r.short_name())
                            })
                        });
                        if let Some(def_elem) = def_elem {
                            push_generic_element_node(
                                graph,
                                def_elem,
                                &mut expanded_keys,
                                input,
                                meta,
                            );
                        }
                    }
                    if !elem.is_def {
                        let matching_conns: Vec<_> = graph
                            .connections
                            .iter()
                            .filter(|c| c.kind == RelationshipKind::Allocate && c.id == elem.id)
                            .collect();
                        for conn in matching_conns {
                            for ep in [&conn.source_path, &conn.target_path] {
                                let root_seg = ep.split('.').next().unwrap_or(ep);
                                let candidate = graph
                                    .top_level_parts
                                    .keys()
                                    .find(|id| {
                                        id.short_name() == root_seg
                                            && id.as_str().starts_with(&format!(
                                                "{}::",
                                                conn.owner_scope.as_str()
                                            ))
                                    })
                                    .or_else(|| {
                                        graph
                                            .top_level_parts
                                            .keys()
                                            .find(|id| id.short_name() == root_seg)
                                    })
                                    .or_else(|| {
                                        graph
                                            .part_defs
                                            .keys()
                                            .find(|id| id.short_name() == root_seg)
                                    })
                                    .cloned();
                                if let Some(part_id) = candidate {
                                    if let Some(tree) =
                                        InstanceNode::expand_from_graph(graph, &part_id, 3)
                                    {
                                        collect_layout_nodes_filtered(
                                            graph,
                                            &tree,
                                            None,
                                            FilteredLayoutCollect {
                                                is_compound_root: false,
                                                filter: None,
                                                expand_matched_descendants: true,
                                                compact_leaf_parts: false,
                                            },
                                            &mut LayoutAccumulator {
                                                seen_keys: &mut expanded_keys,
                                                input,
                                                meta,
                                            },
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
                if elem.kind == SysmlElementKind::Viewpoint {
                    let vp_path = InstancePath::root(elem.id.clone());
                    let prefix = format!("{}::", root_id.as_str());
                    let nested: Vec<_> = graph
                        .generic_elements
                        .values()
                        .filter(|g| g.id.as_str().starts_with(&prefix))
                        .cloned()
                        .collect();
                    for (idx, g) in nested.iter().enumerate() {
                        push_generic_element_node(graph, g, &mut expanded_keys, input, meta);
                        let child_path = InstancePath::root(g.id.clone());
                        let (vp_kind, vp_lbl) = if g.kind == SysmlElementKind::Concern {
                            (RelationshipKind::Frame, Some("«frame»".to_string()))
                        } else {
                            (RelationshipKind::Composition, None)
                        };
                        input.edges.push(LayoutEdgeSpec {
                            id: format!("vp_comp#{idx}"),
                            source_node: vp_path.clone(),
                            source_port: None,
                            target_node: child_path.clone(),
                            target_port: None,
                            kind: vp_kind,
                            label: vp_lbl,
                            guard: None,
                            end_labels: None,
                            span: g.span.clone(),
                        });
                        if let Some(ref tr) = g.type_ref {
                            let def_elem = graph.generic_elements.get(tr).or_else(|| {
                                graph.generic_elements.values().find(|d| {
                                    d.is_def
                                        && (d.id.short_name() == tr.short_name()
                                            || d.name == tr.short_name())
                                })
                            });
                            if let Some(def_elem) = def_elem {
                                push_generic_element_node(
                                    graph,
                                    def_elem,
                                    &mut expanded_keys,
                                    input,
                                    meta,
                                );
                                input.edges.push(LayoutEdgeSpec {
                                    id: format!("vp_type#{idx}"),
                                    source_node: child_path,
                                    source_port: None,
                                    target_node: InstancePath::root(def_elem.id.clone()),
                                    target_port: None,
                                    kind: RelationshipKind::FeatureTyping,
                                    label: None,
                                    guard: None,
                                    end_labels: None,
                                    span: g.span.clone(),
                                });
                            }
                        }
                    }
                    for (idx, link) in graph.trace_links.iter().enumerate() {
                        if link.requirement == elem.id || link.requirement.short_name() == elem.name
                        {
                            let resolved = resolve_trace_target_context(
                                graph,
                                &link.target,
                                link.kind,
                                &link.span.file,
                            );
                            let path = InstancePath::root(resolved.element_id.clone());
                            if expanded_keys.insert(path.canonical_key()) {
                                let (width, height) = if resolved.shape == NodeShape::PartBlock {
                                    fit_part_block_size(&PartBlockSizing {
                                        stereotype: &resolved.stereotype,
                                        label: &resolved.label,
                                        type_name: resolved.type_name.as_deref(),
                                        specializes: None,
                                        multiplicity: None,
                                        origin: &FeatureOrigin::Owned,
                                        attributes: &resolved.attributes,
                                        port_count: 0,
                                    })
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
                                        badges: Vec::new(),
                                        icon_uri: None,
                                    },
                                );
                            }
                            let lbl = if link.kind == RelationshipKind::Verify {
                                "«verify»"
                            } else {
                                "«satisfy»"
                            };
                            input.edges.push(LayoutEdgeSpec {
                                id: format!("vp_trace#{idx}"),
                                source_node: path,
                                source_port: None,
                                target_node: vp_path.clone(),
                                target_port: None,
                                kind: link.kind,
                                label: Some(lbl.to_string()),
                                guard: None,
                                end_labels: None,
                                span: link.span.clone(),
                            });
                        }
                    }
                }
            } else if let Some(req) = graph.requirements.get(root_id) {
                let mut extra_count = 0usize;
                push_requirement_node_recursive(
                    graph,
                    req,
                    &mut expanded_keys,
                    &mut extra_count,
                    48,
                    input,
                    meta,
                );
            } else if let Some(view) = graph.views.get(root_id) {
                push_view_node(graph, view, &mut expanded_keys, input, meta);
                for base_id in &view.base_views {
                    if let Some(base_view) = graph.views.get(base_id).or_else(|| {
                        let s = base_id.short_name();
                        graph
                            .views
                            .values()
                            .find(|v| v.name == s || v.id.short_name() == s)
                    }) {
                        push_view_node(graph, base_view, &mut expanded_keys, input, meta);
                    }
                }
                if let Some(ref rname) = view.rendering {
                    let rshort = rname.rsplit("::").next().unwrap_or(rname);
                    if let Some(rend) =
                        graph
                            .generic_elements
                            .get(&ElementId::new(rname))
                            .or_else(|| {
                                graph.generic_elements.values().find(|g| {
                                    g.kind == SysmlElementKind::Rendering
                                        && (g.name == rshort || g.id.short_name() == rshort)
                                })
                            })
                    {
                        push_generic_element_node(graph, rend, &mut expanded_keys, input, meta);
                    }
                }
                for vp in &view.viewpoints {
                    let vp_tok = vp.split(':').next().unwrap_or(vp).trim();
                    let vp_short = vp_tok.rsplit("::").next().unwrap_or(vp_tok);
                    if let Some(vpe) =
                        graph
                            .generic_elements
                            .get(&ElementId::new(vp_tok))
                            .or_else(|| {
                                graph.generic_elements.values().find(|g| {
                                    g.kind == SysmlElementKind::Viewpoint
                                        && (g.name == vp_short || g.id.short_name() == vp_short)
                                })
                            })
                    {
                        push_generic_element_node(graph, vpe, &mut expanded_keys, input, meta);
                    }
                }
                let mut pushed_exposed = 0usize;
                for pat in &view.expose_patterns {
                    if pushed_exposed >= 24 {
                        break;
                    }
                    let pat_base = pat.trim_end_matches("::**").trim_end_matches("::*").trim();
                    let pat_short = pat_base.rsplit("::").next().unwrap_or(pat_base);
                    if let Some(pd) = graph
                        .part_defs
                        .get(&ElementId::new(pat_base))
                        .or_else(|| graph.part_defs.values().find(|p| p.name == pat_short))
                    {
                        if let Some(tree) = InstanceNode::expand_from_graph(graph, &pd.id, 1) {
                            collect_layout_nodes_filtered(
                                graph,
                                &tree,
                                None,
                                FilteredLayoutCollect {
                                    is_compound_root: include_root_parent,
                                    filter: None,
                                    expand_matched_descendants: false,
                                    compact_leaf_parts: false,
                                },
                                &mut LayoutAccumulator {
                                    seen_keys: &mut expanded_keys,
                                    input,
                                    meta,
                                },
                            );
                            pushed_exposed += 1;
                        }
                    } else if let Some(req) = graph
                        .requirements
                        .get(&ElementId::new(pat_base))
                        .or_else(|| graph.requirements.values().find(|r| r.name == pat_short))
                    {
                        push_requirement_node_recursive(
                            graph,
                            req,
                            &mut expanded_keys,
                            &mut pushed_exposed,
                            24,
                            input,
                            meta,
                        );
                    } else if let Some(v) = graph
                        .views
                        .get(&ElementId::new(pat_base))
                        .or_else(|| graph.views.values().find(|v| v.name == pat_short))
                    {
                        if push_view_node(graph, v, &mut expanded_keys, input, meta) {
                            pushed_exposed += 1;
                        }
                    } else if let Some(g) = graph
                        .generic_elements
                        .get(&ElementId::new(pat_base))
                        .or_else(|| {
                            graph
                                .generic_elements
                                .values()
                                .find(|g| g.name == pat_short)
                        })
                    {
                        if push_generic_element_node(graph, g, &mut expanded_keys, input, meta) {
                            pushed_exposed += 1;
                        }
                    }
                }
            }
        }
    }

    let visible_by_short: BTreeMap<String, InstancePath> = input
        .nodes
        .iter()
        .map(|n| (n.label.clone(), n.path.clone()))
        .collect();

    let mut rendered_alloc_usage_ids: BTreeSet<ElementId> = BTreeSet::new();
    let mut rendered_conn_def_ids: BTreeSet<ElementId> = BTreeSet::new();
    let mut external_alloc_notes: Vec<(InstancePath, String)> = Vec::new();
    let ad_hoc_root_id = match scope {
        ViewScope::AdHocRoot(id) => Some(id),
        ViewScope::SysmlView(_) | ViewScope::Workspace => None,
    };

    for (idx, conn) in graph.connections.iter().enumerate() {
        if conn.is_definition && view_kind == ViewKind::Interconnection {
            continue;
        }
        if let Some(f) = filter {
            if !f.allows_relationship(conn.kind) {
                continue;
            }
        }
        let src_ep = resolve_connection_endpoint(
            &conn.source_path,
            &conn.owner_scope,
            &input.nodes,
            &visible_by_short,
        );
        let dst_ep = resolve_connection_endpoint(
            &conn.target_path,
            &conn.owner_scope,
            &input.nodes,
            &visible_by_short,
        );
        match (src_ep, dst_ep) {
            (Some((src_node, src_port)), Some((dst_node, dst_port))) => {
                if conn.kind == RelationshipKind::Allocate {
                    rendered_alloc_usage_ids.insert(conn.id.clone());
                }
                if conn.is_definition {
                    rendered_conn_def_ids.insert(conn.id.clone());
                }
                let label = if conn.kind == RelationshipKind::Allocate {
                    match (&conn.name, &conn.interface_def) {
                        (Some(n), Some(idef)) => {
                            Some(format!("«allocate» {n} : {}", idef.short_name()))
                        }
                        (Some(n), None) => Some(format!("«allocate» {n}")),
                        (None, Some(idef)) => Some(format!("«allocate» : {}", idef.short_name())),
                        (None, None) => Some("«allocate»".into()),
                    }
                } else {
                    match (&conn.name, &conn.interface_def) {
                        (Some(n), Some(idef)) => Some(format!("{n} : {}", idef.short_name())),
                        (Some(n), None) => Some(n.clone()),
                        (None, Some(idef)) => Some(format!(": {}", idef.short_name())),
                        (None, None) => match conn.kind {
                            RelationshipKind::Flow => Some("«flow»".into()),
                            RelationshipKind::SuccessionFlow => Some("«succession flow»".into()),
                            RelationshipKind::Dependency => Some("«dependency»".into()),
                            RelationshipKind::Derivation => Some("«derivation»".into()),
                            RelationshipKind::Causation => Some("«causation»".into()),
                            RelationshipKind::Refinement => Some("«refine»".into()),
                            RelationshipKind::Binding => Some("=".into()),
                            _ => None,
                        },
                    }
                };
                input.edges.push(LayoutEdgeSpec {
                    id: format!("{}#{idx}", conn.id),
                    source_node: src_node,
                    source_port: src_port,
                    target_node: dst_node,
                    target_port: dst_port,
                    kind: conn.kind,
                    label,
                    guard: None,
                    end_labels: conn.end_labels.clone(),
                    span: conn.span.clone(),
                });
            }
            (Some((src_node, None)), None) if conn.kind == RelationshipKind::Allocate => {
                let owner_short = conn.owner_scope.short_name();
                let target_lbl = if graph.top_level_parts.contains_key(&conn.owner_scope)
                    && !owner_short.is_empty()
                    && !conn.target_path.starts_with(&format!("{owner_short}."))
                    && conn.target_path != owner_short
                {
                    format!("{owner_short}.{}", conn.target_path)
                } else {
                    conn.target_path.clone()
                };
                external_alloc_notes.push((src_node, format!("allocatedTo {target_lbl}")));
            }
            (None, Some((dst_node, None))) if conn.kind == RelationshipKind::Allocate => {
                external_alloc_notes
                    .push((dst_node, format!("allocatedFrom {}", conn.source_path)));
            }
            _ => {}
        }
    }

    for (node_path, note) in external_alloc_notes {
        let key = node_path.canonical_key();
        if let Some(m) = meta.get_mut(&key) {
            if !m.attributes.contains(&note) {
                m.attributes.push(note);
                if let Some(n) = input.nodes.iter_mut().find(|n| n.path == node_path) {
                    if n.shape == NodeShape::PartBlock {
                        let (w, h) = fit_part_block_size(&PartBlockSizing {
                            stereotype: &m.stereotype,
                            label: &n.label,
                            type_name: m.type_name.as_deref(),
                            specializes: m.specializes.as_deref(),
                            multiplicity: m.multiplicity,
                            origin: &m.origin,
                            attributes: &m.attributes,
                            port_count: n.ports.len(),
                        });
                        n.width = n.width.max(w);
                        n.height = n.height.max(h);
                        n.header_height = n
                            .header_height
                            .max(part_block_container_top_inset(&m.origin, &m.attributes));
                    }
                }
            }
        }
    }

    // Per OMG SysML v2 Table 13, binary allocation usages that already render as dashed
    // `«allocate»` arrows between visible ends do not need a redundant floating box.
    if !rendered_alloc_usage_ids.is_empty() {
        let mut removed_keys = Vec::new();
        input.nodes.retain(|n| {
            let Some(leaf) = n.path.leaf() else {
                return true;
            };
            let is_redundant_alloc_box = n.shape == NodeShape::GenericElement
                && rendered_alloc_usage_ids.contains(leaf)
                && ad_hoc_root_id != Some(leaf)
                && graph
                    .generic_elements
                    .get(leaf)
                    .is_some_and(|e| e.kind == SysmlElementKind::Allocation && !e.is_def);
            if is_redundant_alloc_box {
                removed_keys.push(n.path.canonical_key());
                false
            } else {
                true
            }
        });
        for k in removed_keys {
            expanded_keys.remove(&k);
            meta.remove(&k);
        }
    }

    if view_kind == ViewKind::General {
        let mut related_by_target: BTreeMap<String, InstancePath> = BTreeMap::new();
        for (idx, link) in graph.trace_links.iter().enumerate() {
            if link.kind != RelationshipKind::Satisfy && link.kind != RelationshipKind::Verify {
                continue;
            }
            let target_leaf = link.target.rsplit('.').next().unwrap_or(&link.target);
            if let Some(req_node) =
                resolve_visible_requirement_path(&link.requirement, &input.nodes)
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
                                fit_part_block_size(&PartBlockSizing {
                                    stereotype: &resolved.stereotype,
                                    label: &resolved.label,
                                    type_name: resolved.type_name.as_deref(),
                                    specializes: None,
                                    multiplicity: None,
                                    origin: &FeatureOrigin::Owned,
                                    attributes: &resolved.attributes,
                                    port_count: 0,
                                })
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
                                    badges: Vec::new(),
                                    icon_uri: None,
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
                    end_labels: None,
                    span: link.span.clone(),
                });
            }
        }

        for (idx, req) in graph.requirements.values().enumerate() {
            let src_path = InstancePath::root(req.id.clone());
            if !expanded_keys.contains(&src_path.canonical_key()) {
                continue;
            }
            if req.is_usage {
                if let Some(ref td) = req.type_def {
                    if let Some(def_req) = graph.resolve_requirement(td) {
                        if def_req.id != req.id {
                            let dst_path = InstancePath::root(def_req.id.clone());
                            if expanded_keys.contains(&dst_path.canonical_key()) {
                                input.edges.push(LayoutEdgeSpec {
                                    id: format!("req_type#{idx}"),
                                    source_node: src_path.clone(),
                                    source_port: None,
                                    target_node: dst_path,
                                    target_port: None,
                                    kind: RelationshipKind::FeatureTyping,
                                    label: None,
                                    guard: None,
                                    end_labels: None,
                                    span: req.span.clone(),
                                });
                            }
                        }
                    }
                }
            }
            for (fidx, fc) in req.framed_concerns.iter().enumerate() {
                let short = fc.short_name();
                if let Some(target_elem) = graph
                    .generic_elements
                    .get(fc)
                    .or_else(|| graph.generic_elements.values().find(|g| g.name == short))
                {
                    let concern_path = InstancePath::root(target_elem.id.clone());
                    if expanded_keys.contains(&concern_path.canonical_key()) {
                        input.edges.push(LayoutEdgeSpec {
                            id: format!("req_frame#{idx}#{fidx}"),
                            source_node: src_path.clone(),
                            source_port: None,
                            target_node: concern_path,
                            target_port: None,
                            kind: RelationshipKind::Frame,
                            label: Some("«frame»".to_string()),
                            guard: None,
                            end_labels: None,
                            span: req.span.clone(),
                        });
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
                            label: None,
                            guard: None,
                            end_labels: None,
                            span: pd.span.clone(),
                        });
                    }
                }
            }
        }

        for (idx, p) in graph.top_level_parts.values().enumerate() {
            let usage_path = InstancePath::root(p.id.clone());
            if !expanded_keys.contains(&usage_path.canonical_key()) {
                continue;
            }
            let usage_parent = input
                .nodes
                .iter()
                .find(|n| n.path == usage_path)
                .and_then(|n| n.parent.clone());
            if filter.is_none_or(|f| {
                f.allows_relationship(RelationshipKind::FeatureTyping)
                    || f.allows_relationship(RelationshipKind::Specialization)
            }) {
                if let Some(ref td) = p.type_def {
                    let def_node = graph
                        .resolve_part_def(td)
                        .map(|d| InstancePath::root(d.id.clone()))
                        .filter(|dp| expanded_keys.contains(&dp.canonical_key()))
                        .or_else(|| visible_by_short.get(td.short_name()).cloned());
                    if let Some(def_node) = def_node {
                        if def_node != usage_path {
                            let def_parent = input
                                .nodes
                                .iter()
                                .find(|n| n.path == def_node)
                                .and_then(|n| n.parent.clone());
                            let def_is_part_block = input
                                .nodes
                                .iter()
                                .any(|n| n.path == def_node && n.shape == NodeShape::PartBlock);
                            if def_is_part_block
                                && def_parent == usage_parent
                                && !def_node
                                    .canonical_key()
                                    .starts_with(&format!("{}/", usage_path.canonical_key()))
                                && !usage_path
                                    .canonical_key()
                                    .starts_with(&format!("{}/", def_node.canonical_key()))
                            {
                                input.edges.push(LayoutEdgeSpec {
                                    id: format!("part_type#{idx}#{}", td.short_name()),
                                    source_node: usage_path.clone(),
                                    source_port: None,
                                    target_node: def_node,
                                    target_port: None,
                                    kind: RelationshipKind::FeatureTyping,
                                    label: None,
                                    guard: None,
                                    end_labels: None,
                                    span: p.span.clone(),
                                });
                            }
                        }
                    }
                }
            }
            let origin_edge = match &p.origin {
                FeatureOrigin::Subsetted(t) => Some((RelationshipKind::Subsetting, t)),
                FeatureOrigin::Redefined(t) => Some((RelationshipKind::Redefinition, t)),
                FeatureOrigin::Owned | FeatureOrigin::Inherited(_) => None,
            };
            if let Some((kind, target)) = origin_edge {
                if filter.is_none_or(|f| f.allows_relationship(kind)) {
                    let scope_prefix = p.id.as_str().rsplit_once("::").map(|(pr, _)| pr);
                    let target_node = Some(InstancePath::root(target.clone()))
                        .filter(|tp| expanded_keys.contains(&tp.canonical_key()))
                        .or_else(|| {
                            scope_prefix
                                .map(|pr| {
                                    InstancePath::root(ElementId::new(format!(
                                        "{pr}::{}",
                                        target.short_name()
                                    )))
                                })
                                .filter(|tp| expanded_keys.contains(&tp.canonical_key()))
                        })
                        .or_else(|| visible_by_short.get(target.short_name()).cloned());
                    if let Some(target_node) = target_node {
                        let target_parent = input
                            .nodes
                            .iter()
                            .find(|n| n.path == target_node)
                            .and_then(|n| n.parent.clone());
                        if target_node != usage_path && target_parent == usage_parent {
                            input.edges.push(LayoutEdgeSpec {
                                id: format!("part_orig#{idx}#{}", target.short_name()),
                                source_node: usage_path.clone(),
                                source_port: None,
                                target_node,
                                target_port: None,
                                kind,
                                label: None,
                                guard: None,
                                end_labels: None,
                                span: p.span.clone(),
                            });
                        }
                    }
                }
            }
        }

        for (idx, elem) in graph.generic_elements.values().enumerate() {
            let elem_path = InstancePath::root(elem.id.clone());
            let sub_node = if expanded_keys.contains(&elem_path.canonical_key()) {
                Some(elem_path)
            } else {
                visible_by_short.get(&elem.name).cloned()
            };
            let Some(sub_node) = sub_node else {
                continue;
            };
            let scope_prefix = elem.id.as_str().rsplit_once("::").map(|(p, _)| p);
            let resolve_target = |target: &ElementId| -> Option<InstancePath> {
                let exact = InstancePath::root(target.clone());
                if expanded_keys.contains(&exact.canonical_key()) {
                    return Some(exact);
                }
                if let Some(prefix) = scope_prefix {
                    let sibling = InstancePath::root(ElementId::new(format!(
                        "{prefix}::{}",
                        target.short_name()
                    )));
                    if expanded_keys.contains(&sibling.canonical_key()) {
                        return Some(sibling);
                    }
                }
                visible_by_short.get(target.short_name()).cloned()
            };
            let mut emitted_type_target: Option<InstancePath> = None;
            if let Some(ref tr) = elem.type_ref {
                if let Some(target_node) = resolve_target(tr) {
                    if target_node != sub_node {
                        emitted_type_target = Some(target_node.clone());
                        input.edges.push(LayoutEdgeSpec {
                            id: format!("gen_type#{idx}#{}", tr.short_name()),
                            source_node: sub_node.clone(),
                            source_port: None,
                            target_node,
                            target_port: None,
                            kind: RelationshipKind::FeatureTyping,
                            label: None,
                            guard: None,
                            end_labels: None,
                            span: elem.span.clone(),
                        });
                    }
                }
            }
            for sup in &elem.specializes {
                if let Some(sup_node) = resolve_target(sup) {
                    if sup_node != sub_node && emitted_type_target.as_ref() != Some(&sup_node) {
                        input.edges.push(LayoutEdgeSpec {
                            id: format!("gen_spec#{idx}#{}", sup.short_name()),
                            source_node: sub_node.clone(),
                            source_port: None,
                            target_node: sup_node,
                            target_port: None,
                            kind: RelationshipKind::Specialization,
                            label: None,
                            guard: None,
                            end_labels: None,
                            span: elem.span.clone(),
                        });
                    }
                }
            }
        }

        emit_structural_extra_edges(graph, filter, &expanded_keys, input);
        prune_redundant_connection_def_boxes(
            graph,
            &rendered_conn_def_ids,
            ad_hoc_root_id,
            &mut expanded_keys,
            input,
            meta,
        );

        // Deduplicate edges preserving deterministic order and upgrading empty labels.
        // For multi-instance connectors/allocations/flows, preserve distinct declarations
        // (differing by label or AST span) so e.g. `allocation1` and `allocation2` both remain.
        type EdgeDedupKey = (
            String,
            Option<String>,
            String,
            Option<String>,
            RelationshipKind,
            Option<(String, usize, usize)>,
        );
        let mut seen_idx: std::collections::HashMap<EdgeDedupKey, usize> =
            std::collections::HashMap::new();
        let mut deduped: Vec<LayoutEdgeSpec> = Vec::with_capacity(input.edges.len());
        for edge in input.edges.drain(..) {
            let distinct_tag = matches!(
                edge.kind,
                RelationshipKind::Allocate
                    | RelationshipKind::Connection
                    | RelationshipKind::Interface
                    | RelationshipKind::Flow
                    | RelationshipKind::SuccessionFlow
                    | RelationshipKind::Binding
                    | RelationshipKind::Message
            )
            .then(|| {
                (
                    edge.label.clone().unwrap_or_default(),
                    edge.span.start,
                    edge.span.end,
                )
            });
            let key = (
                edge.source_node.canonical_key(),
                edge.source_port.clone(),
                edge.target_node.canonical_key(),
                edge.target_port.clone(),
                edge.kind,
                distinct_tag,
            );
            if let Some(&pos) = seen_idx.get(&key) {
                let has_better_label = deduped[pos]
                    .label
                    .as_deref()
                    .is_none_or(|l| l.trim().is_empty())
                    && edge.label.as_deref().is_some_and(|l| !l.trim().is_empty());
                if has_better_label {
                    deduped[pos].label = edge.label;
                }
                if deduped[pos].end_labels.is_none() && edge.end_labels.is_some() {
                    deduped[pos].end_labels = edge.end_labels;
                }
            } else {
                seen_idx.insert(key, deduped.len());
                deduped.push(edge);
            }
        }
        input.edges = deduped;
    }
}
