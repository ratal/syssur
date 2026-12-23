use super::*;

pub(super) fn populate_nodes(
    graph: &DefinitionGraph,
    scope: &ViewScope,
    view_kind: ViewKind,
    filter: Option<&ViewFilter>,
    expanded_keys: &mut BTreeSet<String>,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) {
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
                expanded_keys,
                input,
                meta,
            );
        }
        ViewScope::Workspace => populate_workspace_nodes(
            graph,
            view_kind,
            include_root_parent,
            expanded_keys,
            input,
            meta,
        ),
        ViewScope::AdHocRoot(root_id) => populate_ad_hoc_root(
            graph,
            root_id,
            view_kind,
            include_root_parent,
            expanded_keys,
            input,
            meta,
        ),
    }
}

fn populate_workspace_nodes(
    graph: &DefinitionGraph,
    view_kind: ViewKind,
    include_root_parent: bool,
    expanded_keys: &mut BTreeSet<String>,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) {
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
        expanded_keys,
        input,
        meta,
    );
}

fn populate_ad_hoc_root(
    graph: &DefinitionGraph,
    root_id: &ElementId,
    view_kind: ViewKind,
    include_root_parent: bool,
    expanded_keys: &mut BTreeSet<String>,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) {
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
                seen_keys: expanded_keys,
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
                push_generic_element_node(graph, g, expanded_keys, input, meta);
            }
            nest_occurrence_children(graph, input, meta);
        }
    } else if graph.packages.contains_key(root_id) {
        populate_package_root(
            graph,
            root_id,
            view_kind,
            include_root_parent,
            expanded_keys,
            input,
            meta,
        );
    } else if let Some(elem) = graph.generic_elements.get(root_id) {
        populate_generic_root(graph, root_id, elem, expanded_keys, input, meta);
    } else if let Some(req) = graph.requirements.get(root_id) {
        let mut extra_count = 0usize;
        push_requirement_node_recursive(
            graph,
            req,
            expanded_keys,
            &mut extra_count,
            48,
            input,
            meta,
        );
    } else if let Some(view) = graph.views.get(root_id) {
        populate_view_root(graph, view, include_root_parent, expanded_keys, input, meta);
    }
}

fn populate_package_root(
    graph: &DefinitionGraph,
    root_id: &ElementId,
    view_kind: ViewKind,
    include_root_parent: bool,
    expanded_keys: &mut BTreeSet<String>,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) {
    let Some(pkg) = graph.packages.get(root_id) else {
        return;
    };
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
        expanded_keys,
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
                        badges: super::super::badges_for_element(graph, &pkg.id),
                        icon_uri: None,
                    },
                );
            }
        }
    }
}

fn populate_generic_root(
    graph: &DefinitionGraph,
    root_id: &ElementId,
    elem: &syssur_model::SysmlElement,
    expanded_keys: &mut BTreeSet<String>,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) {
    push_generic_element_node(graph, elem, expanded_keys, input, meta);
    if is_case_element_kind(elem.kind) {
        expand_case_element_children(graph, elem, expanded_keys, input, meta);
    }
    if matches!(
        elem.kind,
        SysmlElementKind::Occurrence
            | SysmlElementKind::Timeslice
            | SysmlElementKind::Snapshot
            | SysmlElementKind::Item
    ) {
        populate_occurrence_root(graph, root_id, elem, expanded_keys, input, meta);
    }
    if elem.kind == SysmlElementKind::Allocation {
        populate_allocation_root(graph, elem, expanded_keys, input, meta);
    }
    if elem.kind == SysmlElementKind::Viewpoint {
        populate_viewpoint_root(graph, root_id, elem, expanded_keys, input, meta);
    }
}

fn populate_occurrence_root(
    graph: &DefinitionGraph,
    root_id: &ElementId,
    elem: &syssur_model::SysmlElement,
    expanded_keys: &mut BTreeSet<String>,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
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
        push_generic_element_node(graph, g, expanded_keys, input, meta);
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
                d.is_def && (d.id.short_name() == r.short_name() || d.name == r.short_name())
            })
        });
        if let Some(def_elem) = def_elem {
            push_generic_element_node(graph, def_elem, expanded_keys, input, meta);
        }
    }
    nest_occurrence_children(graph, input, meta);
}

fn populate_allocation_root(
    graph: &DefinitionGraph,
    elem: &syssur_model::SysmlElement,
    expanded_keys: &mut BTreeSet<String>,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) {
    let mut alloc_refs: Vec<ElementId> = elem.specializes.clone();
    if let Some(ref tr) = elem.type_ref {
        alloc_refs.push(tr.clone());
    }
    for r in alloc_refs {
        let def_elem = graph.generic_elements.get(&r).or_else(|| {
            graph.generic_elements.values().find(|d| {
                d.is_def && (d.id.short_name() == r.short_name() || d.name == r.short_name())
            })
        });
        if let Some(def_elem) = def_elem {
            push_generic_element_node(graph, def_elem, expanded_keys, input, meta);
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
                            && id
                                .as_str()
                                .starts_with(&format!("{}::", conn.owner_scope.as_str()))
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
                    if let Some(tree) = InstanceNode::expand_from_graph(graph, &part_id, 3) {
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
                                seen_keys: expanded_keys,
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

fn populate_viewpoint_root(
    graph: &DefinitionGraph,
    root_id: &ElementId,
    elem: &syssur_model::SysmlElement,
    expanded_keys: &mut BTreeSet<String>,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) {
    let vp_path = InstancePath::root(elem.id.clone());
    let prefix = format!("{}::", root_id.as_str());
    let nested: Vec<_> = graph
        .generic_elements
        .values()
        .filter(|g| g.id.as_str().starts_with(&prefix))
        .cloned()
        .collect();
    for (idx, g) in nested.iter().enumerate() {
        push_generic_element_node(graph, g, expanded_keys, input, meta);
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
                    d.is_def && (d.id.short_name() == tr.short_name() || d.name == tr.short_name())
                })
            });
            if let Some(def_elem) = def_elem {
                push_generic_element_node(graph, def_elem, expanded_keys, input, meta);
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
        if link.requirement == elem.id || link.requirement.short_name() == elem.name {
            let resolved =
                resolve_trace_target_context(graph, &link.target, link.kind, &link.span.file);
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
                    part_block_container_top_inset(&FeatureOrigin::Owned, &resolved.attributes)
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

fn populate_view_root(
    graph: &DefinitionGraph,
    view: &syssur_model::ViewDef,
    include_root_parent: bool,
    expanded_keys: &mut BTreeSet<String>,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) {
    push_view_node(graph, view, expanded_keys, input, meta);
    for base_id in &view.base_views {
        if let Some(base_view) = graph.views.get(base_id).or_else(|| {
            let s = base_id.short_name();
            graph
                .views
                .values()
                .find(|v| v.name == s || v.id.short_name() == s)
        }) {
            push_view_node(graph, base_view, expanded_keys, input, meta);
        }
    }
    if let Some(ref rname) = view.rendering {
        let rshort = rname.rsplit("::").next().unwrap_or(rname);
        if let Some(rend) = graph
            .generic_elements
            .get(&ElementId::new(rname))
            .or_else(|| {
                graph.generic_elements.values().find(|g| {
                    g.kind == SysmlElementKind::Rendering
                        && (g.name == rshort || g.id.short_name() == rshort)
                })
            })
        {
            push_generic_element_node(graph, rend, expanded_keys, input, meta);
        }
    }
    for vp in &view.viewpoints {
        let vp_tok = vp.split(':').next().unwrap_or(vp).trim();
        let vp_short = vp_tok.rsplit("::").next().unwrap_or(vp_tok);
        if let Some(vpe) = graph
            .generic_elements
            .get(&ElementId::new(vp_tok))
            .or_else(|| {
                graph.generic_elements.values().find(|g| {
                    g.kind == SysmlElementKind::Viewpoint
                        && (g.name == vp_short || g.id.short_name() == vp_short)
                })
            })
        {
            push_generic_element_node(graph, vpe, expanded_keys, input, meta);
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
                        seen_keys: expanded_keys,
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
                expanded_keys,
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
            if push_view_node(graph, v, expanded_keys, input, meta) {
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
            if push_generic_element_node(graph, g, expanded_keys, input, meta) {
                pushed_exposed += 1;
            }
        }
    }
}
