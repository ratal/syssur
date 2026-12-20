use super::*;

pub(super) struct FilteredStructuralOpts<'a> {
    pub(super) view_kind: ViewKind,
    pub(super) include_root_parent: bool,
    pub(super) filter: &'a ViewFilter,
    pub(super) max_part_defs: usize,
    pub(super) max_extras: usize,
    pub(super) active_view_id: Option<&'a ElementId>,
    pub(super) show_root_packages: bool,
}

pub(super) fn populate_filtered_structural_nodes(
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
        show_root_packages,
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
                if !show_root_packages && is_recursive_root && !is_exact && !explicit_pkg_filter {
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
                    badges: super::super::badges_for_element(graph, &pkg.id),
                    icon_uri: None,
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
                            compact_leaf_parts: show_root_packages,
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
                        compact_leaf_parts: show_root_packages,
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
                        compact_leaf_parts: show_root_packages,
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
        if super::super::filter_allows_element(graph, filter, &req.id, req_meta)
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
        if super::super::filter_allows_element(graph, filter, &st.id, st_meta)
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
                        badges: super::super::badges_for_element(graph, &st.id),
                        icon_uri: None,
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
        if !super::super::filter_allows_element(graph, filter, &elem.id, elem_metaclass) {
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
        if !super::super::filter_allows_element(graph, filter, &pd.id, "PortDefinition")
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
                badges: super::super::badges_for_element(graph, &pd.id),
                icon_uri: None,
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
        if !super::super::filter_allows_element(graph, filter, &act.id, act_meta)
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
                badges: super::super::badges_for_element(graph, &act.id),
                icon_uri: None,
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
        if !super::super::filter_allows_element(graph, filter, &view.id, vmeta) {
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

    // Nest root diagram elements (and deeply nested unparented nodes such as comments inside
    // parts) inside their nearest visible owning PackageFolder when present.
    let visible_pkg_paths: BTreeMap<ElementId, InstancePath> = input
        .nodes
        .iter()
        .filter(|n| n.shape == NodeShape::PackageFolder)
        .filter_map(|n| Some((n.path.leaf()?.clone(), n.path.clone())))
        .collect();
    if !visible_pkg_paths.is_empty() {
        let mut pkgs_with_children: BTreeSet<ElementId> = BTreeSet::new();
        for node in &mut input.nodes {
            if node.parent.is_some() {
                continue;
            }
            if let Some(leaf) = node.path.leaf().cloned() {
                let mut cur = leaf.as_str();
                while let Some((owner_pkg, _)) = cur.rsplit_once("::") {
                    let owner_id = ElementId::new(owner_pkg);
                    if let Some(pkg_path) = visible_pkg_paths.get(&owner_id) {
                        if pkg_path != &node.path {
                            node.parent = Some(pkg_path.clone());
                            pkgs_with_children.insert(owner_id);
                            break;
                        }
                    }
                    cur = owner_pkg;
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

pub(super) fn nest_occurrence_children(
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
        let is_nestable_child = graph.generic_elements.get(leaf).is_some_and(|e| {
            matches!(
                e.kind,
                SysmlElementKind::Occurrence
                    | SysmlElementKind::Timeslice
                    | SysmlElementKind::Snapshot
                    | SysmlElementKind::EventOccurrence
            ) || (e.kind == SysmlElementKind::Connection && !e.is_def)
        });
        if !is_nestable_child {
            continue;
        }
        if let Some((owner_raw, _)) = leaf.as_str().rsplit_once("::") {
            let owner_id = ElementId::new(owner_raw);
            if owner_id != *leaf {
                let owner_is_connection = graph
                    .generic_elements
                    .get(&owner_id)
                    .is_some_and(|e| e.kind == SysmlElementKind::Connection);
                let is_connection_child = graph
                    .generic_elements
                    .get(leaf)
                    .is_some_and(|e| e.kind == SysmlElementKind::Connection);
                if is_connection_child && owner_is_connection {
                    continue;
                }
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
            let needed_hdr = meta.get(&key).map_or(48.0, |m| {
                if m.attributes.is_empty() {
                    48.0
                } else {
                    let mut h = 34.0;
                    for (idx, item) in m.attributes.iter().take(6).enumerate() {
                        if item.starts_with("## ") {
                            h += if idx > 0 { 16.0 } else { 13.0 };
                        } else {
                            h += 14.5;
                        }
                    }
                    h + 14.0
                }
            });
            node.header_height = node.header_height.max(needed_hdr);
        } else if node.shape == NodeShape::PartBlock {
            node.header_height = node.header_height.max(46.0);
        }
    }
}
