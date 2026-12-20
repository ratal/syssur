mod generic_nodes;
mod helpers;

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

struct FilteredStructuralOpts<'a> {
    view_kind: ViewKind,
    include_root_parent: bool,
    filter: &'a ViewFilter,
    max_part_defs: usize,
    max_extras: usize,
    active_view_id: Option<&'a ElementId>,
}

fn populate_filtered_structural_nodes(
    graph: &DefinitionGraph,
    opts: &FilteredStructuralOpts<'_>,
    expanded_keys: &mut BTreeSet<String>,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) {
    let FilteredStructuralOpts {
        view_kind,
        include_root_parent,
        filter,
        max_part_defs,
        max_extras,
        active_view_id,
    } = *opts;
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
    if view_kind == ViewKind::General
        && filter.allows_metaclass("Package")
        && !filter.expose_patterns.is_empty()
    {
        let explicit_pkg_filter = filter.element_filters.iter().any(|f| f.contains("Package"));
        let mut matched_pkgs: Vec<&syssur_model::PackageNode> = graph
            .packages
            .values()
            .filter(|pkg| {
                if !filter.matches_element(&pkg.id) {
                    return false;
                }
                let is_exact = filter.expose_patterns.iter().any(|p| {
                    !p.ends_with("::*")
                        && !p.ends_with("::**")
                        && (p == pkg.id.as_str() || pkg.id.as_str().ends_with(&format!("::{p}")))
                });
                let is_recursive_root = filter.expose_patterns.iter().any(|p| {
                    p.strip_suffix("::**").is_some_and(|prefix| {
                        pkg.id.as_str() == prefix
                            || pkg.id.as_str().ends_with(&format!("::{prefix}"))
                    })
                });
                if is_recursive_root && !is_exact && !explicit_pkg_filter {
                    let has_child_pkgs = graph.packages.keys().any(|other| {
                        other != &pkg.id
                            && other
                                .as_str()
                                .starts_with(&format!("{}::", pkg.id.as_str()))
                    });
                    let has_direct_parts = graph.part_defs.keys().any(|id| {
                        id.as_str()
                            .strip_prefix(&format!("{}::", pkg.id.as_str()))
                            .is_some_and(|r| !r.contains("::"))
                    });
                    return has_child_pkgs && !has_direct_parts;
                }
                true
            })
            .collect();
        matched_pkgs.sort_by(|a, b| {
            let depth_a = a.id.as_str().matches("::").count();
            let depth_b = b.id.as_str().matches("::").count();
            depth_a
                .cmp(&depth_b)
                .then_with(|| a.span.cmp(&b.span))
                .then_with(|| a.id.cmp(&b.id))
        });
        let matched_pkg_ids: BTreeSet<ElementId> =
            matched_pkgs.iter().map(|p| p.id.clone()).collect();
        for pkg in matched_pkgs {
            let path = InstancePath::root(pkg.id.clone());
            if !expanded_keys.insert(path.canonical_key()) {
                continue;
            }
            let parent_pkg = pkg
                .id
                .as_str()
                .rsplit_once("::")
                .map(|(p, _)| ElementId::new(p))
                .filter(|pid| matched_pkg_ids.contains(pid));
            let has_child_nodes = matched_pkg_ids.iter().any(|other| {
                other != &pkg.id
                    && other
                        .as_str()
                        .rsplit_once("::")
                        .is_some_and(|(p, _)| p == pkg.id.as_str())
            });
            let (width, height) = fit_package_folder_size(&pkg.name, &[], has_child_nodes);
            input.nodes.push(LayoutNodeSpec {
                path: path.clone(),
                parent: parent_pkg.map(InstancePath::root),
                label: pkg.name.clone(),
                shape: NodeShape::PackageFolder,
                width,
                height,
                header_height: if has_child_nodes {
                    PACKAGE_CONTAINER_HEADER_H
                } else {
                    0.0
                },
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
                },
            );
        }
    }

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
                        FilteredLayoutCollect {
                            is_compound_root: include_root_parent,
                            filter: Some(filter),
                            expand_matched_descendants,
                        },
                        &mut LayoutAccumulator {
                            seen_keys: expanded_keys,
                            input,
                            meta,
                        },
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
                    FilteredLayoutCollect {
                        is_compound_root: include_root_parent,
                        filter: Some(filter),
                        expand_matched_descendants,
                    },
                    &mut LayoutAccumulator {
                        seen_keys: expanded_keys,
                        input,
                        meta,
                    },
                );
            }
        }
    }

    if input.nodes.len() == before_count
        && filter.allows_metaclass("PartDefinition")
        && filter.filter_exprs.is_empty()
    {
        for root in part_def_roots.iter().take(max_part_defs) {
            if let Some(tree) = InstanceNode::expand_from_graph(graph, root, max_depth) {
                collect_layout_nodes_filtered(
                    graph,
                    &tree,
                    None,
                    FilteredLayoutCollect {
                        is_compound_root: include_root_parent,
                        filter: Some(filter),
                        expand_matched_descendants,
                    },
                    &mut LayoutAccumulator {
                        seen_keys: expanded_keys,
                        input,
                        meta,
                    },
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
        if super::filter_allows_element(graph, filter, &req.id, req_meta)
            && filter.matches_element(&req.id)
        {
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
        if super::filter_allows_element(graph, filter, &st.id, st_meta)
            && filter.matches_element(&st.id)
        {
            let path = InstancePath::root(st.id.clone());
            if expanded_keys.insert(path.canonical_key()) {
                extra_count += 1;
                let st_stereo = match (st.is_def, st.is_parallel) {
                    (true, true) => "«parallel state def»".to_string(),
                    (true, false) => "«state def»".to_string(),
                    (false, true) => "«parallel state»".to_string(),
                    (false, false) => "«state»".to_string(),
                };
                let mut st_attrs = Vec::new();
                if let Some(ref e) = st.entry_action {
                    if e == "entry" {
                        st_attrs.push("entry".to_string());
                    } else {
                        st_attrs.push(format!("entry / {e}"));
                    }
                }
                if let Some(ref d) = st.do_action {
                    st_attrs.push(format!("do / {d}"));
                }
                if let Some(ref x) = st.exit_action {
                    st_attrs.push(format!("exit / {x}"));
                }
                for feat in &st.owned_features {
                    if !st_attrs.contains(feat) {
                        st_attrs.push(feat.clone());
                    }
                }
                let (mut width, mut height) =
                    fit_labeled_box_size(&st_stereo, &st.name, false, 130.0);
                if !st_attrs.is_empty() {
                    let attr_w = st_attrs
                        .iter()
                        .map(|a| a.chars().count() as f32 * 6.8 + 20.0)
                        .fold(0.0f32, f32::max);
                    width = width.max(attr_w).min(420.0);
                    height = height.max(46.0 + st_attrs.len() as f32 * 14.5 + 8.0);
                }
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
                let st_specializes = if st.specializes.is_empty() {
                    None
                } else {
                    Some(
                        st.specializes
                            .iter()
                            .map(|s| s.short_name())
                            .collect::<Vec<_>>()
                            .join(", "),
                    )
                };
                meta.insert(
                    path.canonical_key(),
                    NodeMeta {
                        is_def: st.is_def,
                        type_name: st.type_def.as_ref().map(|t| t.short_name().to_string()),
                        type_def: st.type_def.clone().or_else(|| Some(st.id.clone())),
                        specializes: st_specializes,
                        multiplicity: None,
                        source_file: st.span.file.clone(),
                        origin: FeatureOrigin::Owned,
                        attributes: st_attrs,
                        short_id: None,
                        doc: st.doc.clone(),
                        stereotype: st_stereo,
                        badges: super::badges_for_element(graph, &st.id),
                    },
                );
            }
        }
    }

    for elem in graph.generic_elements.values() {
        if extra_count >= max_extras {
            break;
        }
        if matches!(
            elem.kind,
            SysmlElementKind::Actor
                | SysmlElementKind::Subject
                | SysmlElementKind::Stakeholder
                | SysmlElementKind::IncludeUseCase
        ) {
            if let Some((parent_raw, _)) = elem.id.as_str().rsplit_once("::") {
                if graph
                    .generic_elements
                    .contains_key(&ElementId::new(parent_raw))
                {
                    continue;
                }
            }
        }
        let elem_metaclass = sysml_metaclass_for_generic(elem.kind, elem.is_def);
        if !super::filter_allows_element(graph, filter, &elem.id, elem_metaclass) {
            continue;
        }
        if !filter.matches_element(&elem.id) {
            continue;
        }
        if push_generic_element_node(graph, elem, expanded_keys, input, meta) {
            extra_count += 1;
            if is_case_element_kind(elem.kind) {
                expand_case_element_children(graph, elem, expanded_keys, input, meta);
            }
        }
    }

    for pd in graph.port_defs.values() {
        if extra_count >= max_extras {
            break;
        }
        if !super::filter_allows_element(graph, filter, &pd.id, "PortDefinition")
            || !filter.matches_element(&pd.id)
        {
            continue;
        }
        let path = InstancePath::root(pd.id.clone());
        if !expanded_keys.insert(path.canonical_key()) {
            continue;
        }
        extra_count += 1;
        let specializes = if pd.specializes.is_empty() {
            None
        } else {
            Some(
                pd.specializes
                    .iter()
                    .map(|s| s.short_name())
                    .collect::<Vec<_>>()
                    .join(", "),
            )
        };
        let (mut width, mut height) = fit_generic_element_size(
            "«port def»",
            &pd.name,
            specializes.as_deref(),
            NodeShape::GenericElement,
            false,
        );
        if !pd.features.is_empty() {
            let feat_w = pd
                .features
                .iter()
                .take(8)
                .map(|f| f.chars().count() as f32 * 6.8 + 20.0)
                .fold(0.0f32, f32::max);
            width = width.max(feat_w).min(420.0);
            let shown = pd.features.len().min(8) + usize::from(pd.features.len() > 8);
            height = height.max(44.0 + shown as f32 * 14.5 + 8.0);
        }
        input.nodes.push(LayoutNodeSpec {
            path: path.clone(),
            parent: None,
            label: pd.name.clone(),
            shape: NodeShape::GenericElement,
            width,
            height,
            header_height: 0.0,
            ports: vec![],
            span: pd.span.clone(),
        });
        meta.insert(
            path.canonical_key(),
            NodeMeta {
                is_def: true,
                type_name: None,
                type_def: Some(pd.id.clone()),
                specializes,
                multiplicity: None,
                source_file: pd.span.file.clone(),
                origin: FeatureOrigin::Owned,
                attributes: pd.features.clone(),
                short_id: None,
                doc: None,
                stereotype: "«port def»".to_string(),
                badges: super::badges_for_element(graph, &pd.id),
            },
        );
    }

    for act in graph.actions.values() {
        if extra_count >= max_extras {
            break;
        }
        // Keep only package/part-level actions in General view (skip internal control steps
        // whose owning action is already present in `graph.actions`).
        if act
            .id
            .as_str()
            .rsplit_once("::")
            .is_some_and(|(parent, _)| graph.actions.contains_key(&ElementId::new(parent)))
        {
            continue;
        }
        let act_meta = if act.is_def {
            "ActionDefinition"
        } else {
            "ActionUsage"
        };
        if !super::filter_allows_element(graph, filter, &act.id, act_meta)
            || !filter.matches_element(&act.id)
        {
            continue;
        }
        let path = InstancePath::root(act.id.clone());
        if !expanded_keys.insert(path.canonical_key()) {
            continue;
        }
        extra_count += 1;
        let is_individual = graph
            .element_modifiers
            .get(&act.id)
            .is_some_and(|m| m.is_individual);
        let act_stereo = match (act.kind, act.is_def, is_individual) {
            (_, true, true) => "«individual action def»",
            (_, true, false) => "«action def»",
            (syssur_model::ActionNodeKind::Perform, false, _) => "«perform action»",
            (_, false, true) => "«individual action»",
            (_, false, false) => "«action»",
        };
        let mut act_attrs = Vec::new();
        for p in &act.params {
            let dir = match p.direction {
                syssur_model::PortDirection::In => "in ",
                syssur_model::PortDirection::Out => "out ",
                syssur_model::PortDirection::InOut => "inout ",
            };
            let ty = p
                .port_def
                .as_ref()
                .map(|t| format!(" : {}", t.short_name()))
                .unwrap_or_default();
            act_attrs.push(format!("{dir}{}{ty}", p.name));
        }
        if let Some(ref ret) = act.return_param {
            act_attrs.push(format!("return {ret}"));
        }
        if !act.children.is_empty() {
            act_attrs.push("## actions".to_string());
            for ch in act.children.iter().take(12) {
                if let Some(ref d) = ch.detail {
                    if d.to_ascii_lowercase()
                        .contains(&ch.name.to_ascii_lowercase())
                    {
                        act_attrs.push(d.clone());
                    } else {
                        act_attrs.push(format!("{}: {d}", ch.name));
                    }
                } else {
                    act_attrs.push(ch.name.clone());
                }
            }
        }
        let (mut width, mut height) =
            fit_labeled_box_size(act_stereo, &act.name, !act.is_def, 130.0);
        if !act_attrs.is_empty() {
            let attr_w = act_attrs
                .iter()
                .take(10)
                .map(|a| a.chars().count() as f32 * 6.8 + 20.0)
                .fold(0.0f32, f32::max);
            width = width.max(attr_w).min(420.0);
            let shown = act_attrs.len().min(10) + usize::from(act_attrs.len() > 10);
            height = height.max(46.0 + shown as f32 * 14.5 + 8.0);
        }
        input.nodes.push(LayoutNodeSpec {
            path: path.clone(),
            parent: None,
            label: act.name.clone(),
            shape: NodeShape::ActionBox,
            width,
            height,
            header_height: 0.0,
            ports: vec![],
            span: act.span.clone(),
        });
        let act_specializes = if act.specializes.is_empty() {
            None
        } else {
            Some(
                act.specializes
                    .iter()
                    .map(|s| s.short_name())
                    .collect::<Vec<_>>()
                    .join(", "),
            )
        };
        meta.insert(
            path.canonical_key(),
            NodeMeta {
                is_def: act.is_def,
                type_name: act.type_def.as_ref().map(|t| t.short_name().to_string()),
                type_def: act.type_def.clone().or_else(|| Some(act.id.clone())),
                specializes: act_specializes,
                multiplicity: None,
                source_file: act.span.file.clone(),
                origin: FeatureOrigin::Owned,
                attributes: act_attrs,
                short_id: None,
                doc: act.doc.clone(),
                stereotype: act_stereo.to_string(),
                badges: super::badges_for_element(graph, &act.id),
            },
        );
    }

    for view in graph.views.values() {
        if extra_count >= max_extras {
            break;
        }
        if active_view_id == Some(&view.id) {
            continue;
        }
        let vmeta = if view.is_usage {
            "ViewUsage"
        } else {
            "ViewDefinition"
        };
        if !super::filter_allows_element(graph, filter, &view.id, vmeta) {
            continue;
        }
        if !filter.matches_element(&view.id) {
            continue;
        }
        if push_view_node(graph, view, expanded_keys, input, meta) {
            extra_count += 1;
        }
    }

    // Nest child Table 7 occurrences / timeslices / snapshots / events inside their visible
    // owning occurrence, item, timeslice, or part block container.
    nest_occurrence_children(graph, input, meta);

    // Nest root diagram elements inside their owning visible PackageFolder when present
    // (e.g. `Definitions::Vehicle` inside `Definitions`, `Usages::vehicle` inside `Usages`).
    let visible_pkg_ids: BTreeSet<ElementId> = input
        .nodes
        .iter()
        .filter(|n| n.shape == NodeShape::PackageFolder)
        .filter_map(|n| n.path.leaf().cloned())
        .collect();
    if !visible_pkg_ids.is_empty() {
        let mut pkgs_with_children: BTreeSet<ElementId> = BTreeSet::new();
        for node in &mut input.nodes {
            if node.parent.is_some() {
                continue;
            }
            if let Some(leaf) = node.path.leaf() {
                if let Some((owner_pkg, _)) = leaf.as_str().rsplit_once("::") {
                    let owner_id = ElementId::new(owner_pkg);
                    if visible_pkg_ids.contains(&owner_id) {
                        node.parent = Some(InstancePath::root(owner_id.clone()));
                        pkgs_with_children.insert(owner_id);
                    }
                }
            }
        }
        for node in &mut input.nodes {
            if node.shape == NodeShape::PackageFolder
                && node
                    .path
                    .leaf()
                    .is_some_and(|id| pkgs_with_children.contains(id))
            {
                node.header_height = PACKAGE_CONTAINER_HEADER_H;
                let (w, h) = fit_package_folder_size(&node.label, &[], true);
                node.width = node.width.max(w);
                node.height = node.height.max(h);
            }
        }
    }
}

fn nest_occurrence_children(
    graph: &DefinitionGraph,
    input: &mut LayoutInput,
    meta: &BTreeMap<String, NodeMeta>,
) {
    let visible_owners: BTreeMap<ElementId, InstancePath> = input
        .nodes
        .iter()
        .filter(|n| matches!(n.shape, NodeShape::GenericElement | NodeShape::PartBlock))
        .filter_map(|n| Some((n.path.leaf()?.clone(), n.path.clone())))
        .collect();
    if visible_owners.is_empty() {
        return;
    }

    let mut parent_keys_with_children: BTreeSet<String> = BTreeSet::new();
    for node in &mut input.nodes {
        if node.parent.is_some() {
            continue;
        }
        let Some(leaf) = node.path.leaf() else {
            continue;
        };
        let is_table7_child = graph.generic_elements.get(leaf).is_some_and(|e| {
            matches!(
                e.kind,
                SysmlElementKind::Occurrence
                    | SysmlElementKind::Timeslice
                    | SysmlElementKind::Snapshot
                    | SysmlElementKind::EventOccurrence
            )
        });
        if !is_table7_child {
            continue;
        }
        if let Some((owner_raw, _)) = leaf.as_str().rsplit_once("::") {
            let owner_id = ElementId::new(owner_raw);
            if owner_id != *leaf {
                if let Some(owner_path) = visible_owners.get(&owner_id) {
                    node.parent = Some(owner_path.clone());
                    parent_keys_with_children.insert(owner_path.canonical_key());
                }
            }
        }
    }

    for node in &mut input.nodes {
        let key = node.path.canonical_key();
        if !parent_keys_with_children.contains(&key) {
            continue;
        }
        if node.shape == NodeShape::GenericElement {
            let attr_count = meta.get(&key).map_or(0, |m| m.attributes.len().min(8));
            let needed_hdr = if attr_count > 0 {
                32.0 + (attr_count as f32) * 14.5 + 26.0
            } else {
                48.0
            };
            node.header_height = node.header_height.max(needed_hdr);
        } else if node.shape == NodeShape::PartBlock {
            node.header_height = node.header_height.max(46.0);
        }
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
                                    kind: RelationshipKind::Specialization,
                                    label: Some("«type»".to_string()),
                                    guard: None,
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
    let mut external_alloc_notes: Vec<(InstancePath, String)> = Vec::new();
    let ad_hoc_root_id = match scope {
        ViewScope::AdHocRoot(id) => Some(id),
        ViewScope::SysmlView(_) => None,
    };

    for (idx, conn) in graph.connections.iter().enumerate() {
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
                            label: Some(":>".to_string()),
                            guard: None,
                            span: pd.span.clone(),
                        });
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
            if let Some(ref tr) = elem.type_ref {
                if let Some(target_node) = resolve_target(tr) {
                    if target_node != sub_node {
                        input.edges.push(LayoutEdgeSpec {
                            id: format!("gen_type#{idx}#{}", tr.short_name()),
                            source_node: sub_node.clone(),
                            source_port: None,
                            target_node,
                            target_port: None,
                            kind: RelationshipKind::Specialization,
                            label: Some("typed by".to_string()),
                            guard: None,
                            span: elem.span.clone(),
                        });
                    }
                }
            }
            for sup in &elem.specializes {
                if let Some(sup_node) = resolve_target(sup) {
                    if sup_node != sub_node {
                        input.edges.push(LayoutEdgeSpec {
                            id: format!("gen_spec#{idx}#{}", sup.short_name()),
                            source_node: sub_node.clone(),
                            source_port: None,
                            target_node: sup_node,
                            target_port: None,
                            kind: RelationshipKind::Specialization,
                            label: Some(":>".to_string()),
                            guard: None,
                            span: elem.span.clone(),
                        });
                    }
                }
            }
        }

        // Annotation links from CommentNote elements with `about ...` (Table 2 / 8.2.3.4)
        if filter.is_none_or(|f| f.allows_relationship(RelationshipKind::Annotation)) {
            let note_nodes: Vec<(InstancePath, ElementId, syssur_model::Span)> = input
                .nodes
                .iter()
                .filter(|n| n.shape == NodeShape::CommentNote)
                .filter_map(|n| {
                    let eid = n.path.leaf()?.clone();
                    let elem = graph.generic_elements.get(&eid)?;
                    if elem.annotated_elements.is_empty() {
                        None
                    } else {
                        Some((n.path.clone(), eid, elem.span.clone()))
                    }
                })
                .collect();
            let mut seen_anno = BTreeSet::new();
            for (note_path, elem_id, elem_span) in note_nodes {
                if let Some(elem) = graph.generic_elements.get(&elem_id) {
                    for target_ref in &elem.annotated_elements {
                        let target_raw = target_ref.as_str();
                        let target_short = target_ref.short_name();
                        let owner_seg = target_raw.split("::").next().unwrap_or(target_raw);
                        let resolved = input
                            .nodes
                            .iter()
                            .find(|n| {
                                n.path != note_path
                                    && (n.path.leaf() == Some(target_ref)
                                        || n.path.canonical_key() == target_raw)
                            })
                            .or_else(|| {
                                input.nodes.iter().find(|n| {
                                    n.path != note_path
                                        && n.path.leaf().is_some_and(|l| {
                                            l.as_str().ends_with(&format!("::{target_raw}"))
                                        })
                                })
                            })
                            .or_else(|| {
                                input.nodes.iter().find(|n| {
                                    n.path != note_path
                                        && (n.label == target_short
                                            || n.path
                                                .leaf()
                                                .is_some_and(|l| l.short_name() == target_short))
                                })
                            })
                            .or_else(|| {
                                target_raw.contains("::").then(|| {
                                    input.nodes.iter().find(|n| {
                                        n.path != note_path
                                            && (n.label == owner_seg
                                                || n.path
                                                    .leaf()
                                                    .is_some_and(|l| l.short_name() == owner_seg))
                                    })
                                })?
                            });
                        if let Some(target_node) = resolved {
                            if seen_anno.insert((
                                note_path.canonical_key(),
                                target_node.path.canonical_key(),
                            )) {
                                input.edges.push(LayoutEdgeSpec {
                                    id: format!("anno#{elem_id}#{}", seen_anno.len()),
                                    source_node: note_path.clone(),
                                    source_port: None,
                                    target_node: target_node.path.clone(),
                                    target_port: None,
                                    kind: RelationshipKind::Annotation,
                                    label: None,
                                    guard: None,
                                    span: elem_span.clone(),
                                });
                            }
                        }
                    }
                }
            }
        }

        // Package import edges (Table 3 Row 9 / 8.2.3.5)
        if filter.is_none_or(|f| f.allows_relationship(RelationshipKind::Import)) {
            let visible_pkgs: Vec<(InstancePath, ElementId)> = input
                .nodes
                .iter()
                .filter(|n| n.shape == NodeShape::PackageFolder)
                .filter_map(|n| Some((n.path.clone(), n.path.leaf()?.clone())))
                .collect();
            let mut seen_imports = BTreeSet::new();
            for (pkg_path, pkg_id) in &visible_pkgs {
                if let Some(pkg) = graph.packages.get(pkg_id) {
                    for (idx, imp) in pkg.import_entries.iter().enumerate() {
                        let imp_short = imp.target.rsplit("::").next().unwrap_or(&imp.target);
                        let target_pkg = visible_pkgs
                            .iter()
                            .find(|(_, cand)| cand != pkg_id && cand.as_str() == imp.target)
                            .or_else(|| {
                                visible_pkgs.iter().find(|(_, cand)| {
                                    cand != pkg_id
                                        && cand.as_str().ends_with(&format!("::{}", imp.target))
                                })
                            })
                            .or_else(|| {
                                visible_pkgs.iter().find(|(_, cand)| {
                                    cand != pkg_id && cand.short_name() == imp_short
                                })
                            });
                        if let Some((target_path, _)) = target_pkg {
                            if seen_imports
                                .insert((pkg_path.canonical_key(), target_path.canonical_key()))
                            {
                                let prefix = if imp.is_private {
                                    "«private import»"
                                } else {
                                    "«import»"
                                };
                                let suffix = if imp.is_recursive {
                                    " **"
                                } else if imp.is_namespace {
                                    " *"
                                } else {
                                    ""
                                };
                                input.edges.push(LayoutEdgeSpec {
                                    id: format!("pkg_imp#{}#{idx}", pkg.id),
                                    source_node: pkg_path.clone(),
                                    source_port: None,
                                    target_node: target_path.clone(),
                                    target_port: None,
                                    kind: RelationshipKind::Import,
                                    label: Some(format!("{prefix}{suffix}")),
                                    guard: None,
                                    span: pkg.span.clone(),
                                });
                            }
                        }
                    }
                }
            }
        }

        // Port definition specialization relationships (OMG SysML v2.0 Table 10)
        if filter.is_none_or(|f| f.allows_relationship(RelationshipKind::Specialization)) {
            for (pidx, pd) in graph.port_defs.values().enumerate() {
                let pd_path = InstancePath::root(pd.id.clone());
                if !expanded_keys.contains(&pd_path.canonical_key()) {
                    continue;
                }
                for (sidx, sup_id) in pd.specializes.iter().enumerate() {
                    let sup_short = sup_id.short_name();
                    if let Some(sup_pd) = graph.port_defs.get(sup_id).or_else(|| {
                        graph.port_defs.values().find(|cand| {
                            cand.id != pd.id
                                && (cand.name == sup_short || cand.id.short_name() == sup_short)
                        })
                    }) {
                        let sup_path = InstancePath::root(sup_pd.id.clone());
                        if sup_pd.id != pd.id && expanded_keys.contains(&sup_path.canonical_key()) {
                            input.edges.push(LayoutEdgeSpec {
                                id: format!("port_spec#{pidx}#{sidx}"),
                                source_node: pd_path.clone(),
                                source_port: None,
                                target_node: sup_path,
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

        // Action definition / usage specialization relationships (OMG SysML v2.0 Table 15)
        if filter.is_none_or(|f| f.allows_relationship(RelationshipKind::Specialization)) {
            for (aidx, act) in graph.actions.values().enumerate() {
                let act_path = InstancePath::root(act.id.clone());
                if !expanded_keys.contains(&act_path.canonical_key()) {
                    continue;
                }
                for (sidx, sup_id) in act.specializes.iter().enumerate() {
                    let sup_short = sup_id.short_name();
                    if let Some(sup_act) = graph.actions.get(sup_id).or_else(|| {
                        graph.actions.values().find(|cand| {
                            cand.id != act.id
                                && (cand.name == sup_short || cand.id.short_name() == sup_short)
                        })
                    }) {
                        let sup_path = InstancePath::root(sup_act.id.clone());
                        if sup_act.id != act.id && expanded_keys.contains(&sup_path.canonical_key())
                        {
                            input.edges.push(LayoutEdgeSpec {
                                id: format!("act_spec#{aidx}#{sidx}"),
                                source_node: act_path.clone(),
                                source_port: None,
                                target_node: sup_path,
                                target_port: None,
                                kind: RelationshipKind::Specialization,
                                label: Some(":>".to_string()),
                                guard: None,
                                span: act.span.clone(),
                            });
                        }
                    }
                }
            }
        }

        // State definition / usage specialization relationships (OMG SysML v2.0 Table 17)
        if filter.is_none_or(|f| f.allows_relationship(RelationshipKind::Specialization)) {
            for (sidx, st) in graph.states.values().enumerate() {
                let st_path = InstancePath::root(st.id.clone());
                if !expanded_keys.contains(&st_path.canonical_key()) {
                    continue;
                }
                for (spidx, sup_id) in st.specializes.iter().enumerate() {
                    let sup_short = sup_id.short_name();
                    if let Some(sup_st) = graph.states.get(sup_id).or_else(|| {
                        graph.states.values().find(|cand| {
                            cand.id != st.id
                                && (cand.name == sup_short || cand.id.short_name() == sup_short)
                        })
                    }) {
                        let sup_path = InstancePath::root(sup_st.id.clone());
                        if sup_st.id != st.id && expanded_keys.contains(&sup_path.canonical_key()) {
                            input.edges.push(LayoutEdgeSpec {
                                id: format!("state_spec#{sidx}#{spidx}"),
                                source_node: st_path.clone(),
                                source_port: None,
                                target_node: sup_path,
                                target_port: None,
                                kind: RelationshipKind::Specialization,
                                label: Some(":>".to_string()),
                                guard: None,
                                span: st.span.clone(),
                            });
                        }
                    }
                }
            }
        }

        // View definition / usage relationships (OMG SysML v2.0 Table 24 & Table 25)
        let mut seen_exposes = BTreeSet::new();
        for (vidx, view) in graph.views.values().enumerate() {
            let view_path = InstancePath::root(view.id.clone());
            if !expanded_keys.contains(&view_path.canonical_key()) {
                continue;
            }
            for (bidx, base_id) in view.base_views.iter().enumerate() {
                if filter.is_some_and(|f| !f.allows_relationship(RelationshipKind::Specialization))
                {
                    break;
                }
                let base_short = base_id.short_name();
                if let Some(base_view) = graph.views.get(base_id).or_else(|| {
                    graph.views.values().find(|cand| {
                        cand.id != view.id
                            && (cand.name == base_short || cand.id.short_name() == base_short)
                    })
                }) {
                    let base_path = InstancePath::root(base_view.id.clone());
                    if base_view.id != view.id && expanded_keys.contains(&base_path.canonical_key())
                    {
                        input.edges.push(LayoutEdgeSpec {
                            id: format!("view_base#{vidx}#{bidx}"),
                            source_node: view_path.clone(),
                            source_port: None,
                            target_node: base_path,
                            target_port: None,
                            kind: RelationshipKind::Specialization,
                            label: Some(if view.is_usage { "«type»" } else { ":>" }.to_string()),
                            guard: None,
                            span: view.span.clone(),
                        });
                    }
                }
            }

            if filter.is_none_or(|f| f.allows_relationship(RelationshipKind::Expose)) {
                for (eidx, pat) in view.expose_patterns.iter().enumerate() {
                    let (pat_base, suffix) = if let Some(b) = pat.strip_suffix("::**") {
                        (b, " **")
                    } else if let Some(b) = pat.strip_suffix("::*") {
                        (b, " *")
                    } else {
                        (pat.as_str(), "")
                    };
                    let pat_short = pat_base.rsplit("::").next().unwrap_or(pat_base);
                    let target_node = input
                        .nodes
                        .iter()
                        .find(|n| {
                            n.path != view_path
                                && n.path.leaf().is_some_and(|leaf| leaf.as_str() == pat_base)
                        })
                        .or_else(|| {
                            input.nodes.iter().find(|n| {
                                n.path != view_path
                                    && n.path.leaf().is_some_and(|leaf| {
                                        leaf.as_str().ends_with(&format!("::{pat_base}"))
                                            || leaf.short_name() == pat_short
                                    })
                            })
                        });
                    if let Some(target) = target_node {
                        if seen_exposes
                            .insert((view_path.canonical_key(), target.path.canonical_key()))
                        {
                            input.edges.push(LayoutEdgeSpec {
                                id: format!("view_exp#{vidx}#{eidx}"),
                                source_node: view_path.clone(),
                                source_port: None,
                                target_node: target.path.clone(),
                                target_port: None,
                                kind: RelationshipKind::Expose,
                                label: Some(format!("«expose»{suffix}")),
                                guard: None,
                                span: view.span.clone(),
                            });
                        }
                    }
                }
            }

            if filter.is_none_or(|f| f.allows_relationship(RelationshipKind::Satisfy)) {
                for (sidx, vp) in view.viewpoints.iter().enumerate() {
                    let vp_tok = vp.split(':').next().unwrap_or(vp).trim();
                    let vp_short = vp_tok.rsplit("::").next().unwrap_or(vp_tok);
                    let vp_node = input.nodes.iter().find(|n| {
                        n.path != view_path
                            && n.path.leaf().is_some_and(|leaf| {
                                graph
                                    .generic_elements
                                    .get(leaf)
                                    .is_some_and(|g| g.kind == SysmlElementKind::Viewpoint)
                                    && (leaf.as_str() == vp_tok
                                        || leaf.as_str().ends_with(&format!("::{vp_tok}"))
                                        || leaf.short_name() == vp_short)
                            })
                    });
                    if let Some(target) = vp_node {
                        let already = input.edges.iter().any(|e| {
                            e.kind == RelationshipKind::Satisfy
                                && e.source_node == view_path
                                && e.target_node == target.path
                        });
                        if !already {
                            input.edges.push(LayoutEdgeSpec {
                                id: format!("view_sat#{vidx}#{sidx}"),
                                source_node: view_path.clone(),
                                source_port: None,
                                target_node: target.path.clone(),
                                target_port: None,
                                kind: RelationshipKind::Satisfy,
                                label: Some("«satisfy»".to_string()),
                                guard: None,
                                span: view.span.clone(),
                            });
                        }
                    }
                }
            }

            if let Some(ref rname) = view.rendering {
                if filter.is_none_or(|f| f.allows_relationship(RelationshipKind::Dependency)) {
                    let rshort = rname.rsplit("::").next().unwrap_or(rname);
                    let rnode = input.nodes.iter().find(|n| {
                        n.path != view_path
                            && n.path.leaf().is_some_and(|leaf| {
                                graph
                                    .generic_elements
                                    .get(leaf)
                                    .is_some_and(|g| g.kind == SysmlElementKind::Rendering)
                                    && (leaf.as_str() == rname
                                        || leaf.as_str().ends_with(&format!("::{rname}"))
                                        || leaf.short_name() == rshort)
                            })
                    });
                    if let Some(target) = rnode {
                        input.edges.push(LayoutEdgeSpec {
                            id: format!("view_ren#{vidx}"),
                            source_node: view_path.clone(),
                            source_port: None,
                            target_node: target.path.clone(),
                            target_port: None,
                            kind: RelationshipKind::Dependency,
                            label: Some("«render»".to_string()),
                            guard: None,
                            span: view.span.clone(),
                        });
                    }
                }
            }
        }

        // Generic Section 8.3 SemanticRelationship pass (Strangler Fig onto `graph.semantic`).
        // Emits any binary semantic relationship between two co-visible nodes not already
        // represented by a specialized builder above.
        if !graph.semantic.relationships.is_empty() {
            let mut existing_edge_keys: std::collections::HashSet<(
                String,
                String,
                RelationshipKind,
            )> = input
                .edges
                .iter()
                .map(|e| {
                    (
                        e.source_node.canonical_key(),
                        e.target_node.canonical_key(),
                        e.kind,
                    )
                })
                .collect();
            let norm_sem = |raw: &str| -> String {
                raw.split("::")
                    .map(|seg| seg.trim().trim_matches(|c| c == '\'' || c == '"'))
                    .collect::<Vec<_>>()
                    .join("::")
                    .to_ascii_lowercase()
            };
            let node_by_id: BTreeMap<String, InstancePath> = input
                .nodes
                .iter()
                .filter_map(|n| Some((norm_sem(n.path.leaf()?.as_str()), n.path.clone())))
                .collect();
            let mut node_by_label: BTreeMap<String, InstancePath> = BTreeMap::new();
            for n in &input.nodes {
                let full_lbl = norm_sem(&n.label);
                node_by_label
                    .entry(full_lbl.clone())
                    .or_insert_with(|| n.path.clone());
                let base_lbl = full_lbl.split('[').next().unwrap_or(&full_lbl).trim();
                if base_lbl != full_lbl && !base_lbl.is_empty() {
                    node_by_label
                        .entry(base_lbl.to_string())
                        .or_insert_with(|| n.path.clone());
                }
                if let Some((_, tail)) = base_lbl.rsplit_once('.') {
                    node_by_label
                        .entry(tail.to_string())
                        .or_insert_with(|| n.path.clone());
                }
            }
            let resolve_sem_node = |raw: &str| -> Option<InstancePath> {
                let low = norm_sem(raw);
                if let Some(p) = node_by_id.get(&low) {
                    return Some(p.clone());
                }
                let short = raw
                    .trim()
                    .rsplit("::")
                    .next()
                    .unwrap_or(raw)
                    .rsplit('.')
                    .next()
                    .unwrap_or(raw);
                node_by_label.get(&norm_sem(short)).cloned()
            };
            for (ridx, rel) in graph.semantic.relationships.iter().enumerate() {
                if matches!(
                    rel.kind,
                    RelationshipKind::Subsetting | RelationshipKind::Redefinition
                ) || matches!(
                    rel.metaclass.as_str(),
                    "FeatureTyping" | "ConjugatedPortTyping"
                ) {
                    continue;
                }
                if filter.is_some_and(|f| !f.allows_relationship(rel.kind)) {
                    continue;
                }
                let (Some(src), Some(dst)) =
                    (resolve_sem_node(&rel.source), resolve_sem_node(&rel.target))
                else {
                    continue;
                };
                if src == dst {
                    continue;
                }
                let sk = src.canonical_key();
                let dk = dst.canonical_key();
                if existing_edge_keys.contains(&(sk.clone(), dk.clone(), rel.kind))
                    || existing_edge_keys.contains(&(dk.clone(), sk.clone(), rel.kind))
                {
                    continue;
                }
                existing_edge_keys.insert((sk, dk, rel.kind));
                let default_lbl = super::metaclass_spec::edge_style_for(rel.kind)
                    .default_label
                    .map(str::to_string);
                input.edges.push(LayoutEdgeSpec {
                    id: format!("sem_rel#{ridx}"),
                    source_node: src,
                    source_port: None,
                    target_node: dst,
                    target_port: None,
                    kind: rel.kind,
                    label: rel.name.clone().or(default_lbl),
                    guard: None,
                    span: rel.span.clone(),
                });
            }
        }
    }
}
