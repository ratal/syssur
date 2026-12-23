use super::*;

struct ConnectionEdgeCtx<'a> {
    graph: &'a DefinitionGraph,
    scope: &'a ViewScope,
    view_kind: ViewKind,
    filter: Option<&'a ViewFilter>,
}

pub(super) fn emit(
    graph: &DefinitionGraph,
    scope: &ViewScope,
    view_kind: ViewKind,
    filter: Option<&ViewFilter>,
    expanded_keys: &mut BTreeSet<String>,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) {
    let visible_by_short: BTreeMap<String, InstancePath> = input
        .nodes
        .iter()
        .map(|n| (n.label.clone(), n.path.clone()))
        .collect();

    let rendered_conn_def_ids = emit_connection_edges(
        ConnectionEdgeCtx {
            graph,
            scope,
            view_kind,
            filter,
        },
        &visible_by_short,
        expanded_keys,
        input,
        meta,
    );
    if view_kind == ViewKind::General {
        emit_trace_edges(graph, expanded_keys, input, meta);
        emit_requirement_edges(graph, expanded_keys, input);
        emit_part_definition_edges(graph, &visible_by_short, expanded_keys, input);
        emit_part_usage_edges(graph, filter, &visible_by_short, expanded_keys, input);
        emit_generic_typing_edges(graph, &visible_by_short, expanded_keys, input);
        finalize_edges(
            graph,
            scope,
            filter,
            &rendered_conn_def_ids,
            expanded_keys,
            input,
            meta,
        );
    }
}

fn emit_connection_edges(
    ctx: ConnectionEdgeCtx<'_>,
    visible_by_short: &BTreeMap<String, InstancePath>,
    expanded_keys: &mut BTreeSet<String>,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) -> BTreeSet<ElementId> {
    let ConnectionEdgeCtx {
        graph,
        scope,
        view_kind,
        filter,
    } = ctx;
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
            visible_by_short,
        );
        let dst_ep = resolve_connection_endpoint(
            &conn.target_path,
            &conn.owner_scope,
            &input.nodes,
            visible_by_short,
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
    rendered_conn_def_ids
}

fn emit_trace_edges(
    graph: &DefinitionGraph,
    expanded_keys: &mut BTreeSet<String>,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) {
    let mut related_by_target: BTreeMap<String, InstancePath> = BTreeMap::new();
    for (idx, link) in graph.trace_links.iter().enumerate() {
        if link.kind != RelationshipKind::Satisfy && link.kind != RelationshipKind::Verify {
            continue;
        }
        let target_leaf = link.target.rsplit('.').next().unwrap_or(&link.target);
        if let Some(req_node) = resolve_visible_requirement_path(&link.requirement, &input.nodes) {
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
}

fn emit_requirement_edges(
    graph: &DefinitionGraph,
    expanded_keys: &BTreeSet<String>,
    input: &mut LayoutInput,
) {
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
}

fn emit_part_definition_edges(
    graph: &DefinitionGraph,
    visible_by_short: &BTreeMap<String, InstancePath>,
    expanded_keys: &BTreeSet<String>,
    input: &mut LayoutInput,
) {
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
}

fn emit_part_usage_edges(
    graph: &DefinitionGraph,
    filter: Option<&ViewFilter>,
    visible_by_short: &BTreeMap<String, InstancePath>,
    expanded_keys: &BTreeSet<String>,
    input: &mut LayoutInput,
) {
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
}

fn emit_generic_typing_edges(
    graph: &DefinitionGraph,
    visible_by_short: &BTreeMap<String, InstancePath>,
    expanded_keys: &BTreeSet<String>,
    input: &mut LayoutInput,
) {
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
}

fn finalize_edges(
    graph: &DefinitionGraph,
    scope: &ViewScope,
    filter: Option<&ViewFilter>,
    rendered_conn_def_ids: &BTreeSet<ElementId>,
    expanded_keys: &mut BTreeSet<String>,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) {
    let ad_hoc_root_id = match scope {
        ViewScope::AdHocRoot(id) => Some(id),
        ViewScope::SysmlView(_) | ViewScope::Workspace => None,
    };
    emit_structural_extra_edges(graph, filter, expanded_keys, input);
    prune_redundant_connection_def_boxes(
        graph,
        rendered_conn_def_ids,
        ad_hoc_root_id,
        expanded_keys,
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
