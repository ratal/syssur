use super::*;

pub(super) fn emit_structural_extra_edges(
    graph: &DefinitionGraph,
    filter: Option<&ViewFilter>,
    expanded_keys: &BTreeSet<String>,
    input: &mut LayoutInput,
) {
    emit_annotation_edges(graph, filter, input);
    emit_package_import_edges(graph, filter, input);
    emit_definition_specialization_edges(graph, filter, expanded_keys, input);
    emit_view_relationship_edges(graph, filter, expanded_keys, input);
    emit_semantic_relationship_edges(graph, filter, input);
}

fn emit_annotation_edges(
    graph: &DefinitionGraph,
    filter: Option<&ViewFilter>,
    input: &mut LayoutInput,
) {
    // Annotation links from CommentNote elements with `about ...` (Table 2 / 8.2.3.4),
    // and implicit owner anchoring when a comment has no explicit `about` clause.
    if filter.is_none_or(|f| f.allows_relationship(RelationshipKind::Annotation)) {
        let note_nodes: Vec<(
            InstancePath,
            ElementId,
            Option<InstancePath>,
            syssur_model::Span,
        )> = input
            .nodes
            .iter()
            .filter(|n| n.shape == NodeShape::CommentNote)
            .filter_map(|n| {
                let eid = n.path.leaf()?.clone();
                let elem = graph.generic_elements.get(&eid)?;
                Some((n.path.clone(), eid, n.parent.clone(), elem.span.clone()))
            })
            .collect();
        let mut seen_anno = BTreeSet::new();
        for (note_path, elem_id, note_parent, elem_span) in note_nodes {
            let Some(elem) = graph.generic_elements.get(&elem_id) else {
                continue;
            };
            if elem.annotated_elements.is_empty() {
                let mut cur = elem_id.as_str();
                let mut owner_match: Option<InstancePath> = None;
                let mut pkg_fallback: Option<InstancePath> = None;
                while let Some((anc, _)) = cur.rsplit_once("::") {
                    if let Some(target_node) = input.nodes.iter().find(|n| {
                        n.path != note_path
                            && n.shape != NodeShape::CommentNote
                            && (n.path.leaf().is_some_and(|l| l.as_str() == anc)
                                || n.path.canonical_key() == anc)
                    }) {
                        if target_node.shape != NodeShape::PackageFolder {
                            owner_match = Some(target_node.path.clone());
                            break;
                        } else if pkg_fallback.is_none()
                            && note_parent.as_ref() != Some(&target_node.path)
                        {
                            pkg_fallback = Some(target_node.path.clone());
                        }
                    }
                    cur = anc;
                }
                if let Some(target_path) = owner_match.or(pkg_fallback) {
                    if seen_anno.insert((note_path.canonical_key(), target_path.canonical_key())) {
                        input.edges.push(LayoutEdgeSpec {
                            id: format!("anno#{elem_id}#owner"),
                            source_node: note_path,
                            source_port: None,
                            target_node: target_path,
                            target_port: None,
                            kind: RelationshipKind::Annotation,
                            label: None,
                            guard: None,
                            end_labels: None,
                            span: elem_span,
                        });
                    }
                }
                continue;
            }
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
                    if seen_anno
                        .insert((note_path.canonical_key(), target_node.path.canonical_key()))
                    {
                        input.edges.push(LayoutEdgeSpec {
                            id: format!("anno#{elem_id}#{}", seen_anno.len()),
                            source_node: note_path.clone(),
                            source_port: None,
                            target_node: target_node.path.clone(),
                            target_port: None,
                            kind: RelationshipKind::Annotation,
                            label: None,
                            guard: None,
                            end_labels: None,
                            span: elem_span.clone(),
                        });
                    }
                }
            }
        }
    }
}

fn emit_package_import_edges(
    graph: &DefinitionGraph,
    filter: Option<&ViewFilter>,
    input: &mut LayoutInput,
) {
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
                            visible_pkgs
                                .iter()
                                .find(|(_, cand)| cand != pkg_id && cand.short_name() == imp_short)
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
                                end_labels: None,
                                span: pkg.span.clone(),
                            });
                        }
                    }
                }
            }
        }
    }
}

fn emit_definition_specialization_edges(
    graph: &DefinitionGraph,
    filter: Option<&ViewFilter>,
    expanded_keys: &BTreeSet<String>,
    input: &mut LayoutInput,
) {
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
                    if sup_act.id != act.id && expanded_keys.contains(&sup_path.canonical_key()) {
                        input.edges.push(LayoutEdgeSpec {
                            id: format!("act_spec#{aidx}#{sidx}"),
                            source_node: act_path.clone(),
                            source_port: None,
                            target_node: sup_path,
                            target_port: None,
                            kind: RelationshipKind::Specialization,
                            label: None,
                            guard: None,
                            end_labels: None,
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
                            label: None,
                            guard: None,
                            end_labels: None,
                            span: st.span.clone(),
                        });
                    }
                }
            }
        }
    }
}

fn emit_view_relationship_edges(
    graph: &DefinitionGraph,
    filter: Option<&ViewFilter>,
    expanded_keys: &BTreeSet<String>,
    input: &mut LayoutInput,
) {
    // View definition / usage relationships (OMG SysML v2.0 Table 24 & Table 25)
    let mut seen_exposes = BTreeSet::new();
    for (vidx, view) in graph.views.values().enumerate() {
        let view_path = InstancePath::root(view.id.clone());
        if !expanded_keys.contains(&view_path.canonical_key()) {
            continue;
        }
        for (bidx, base_id) in view.base_views.iter().enumerate() {
            if filter.is_some_and(|f| !f.allows_relationship(RelationshipKind::Specialization)) {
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
                if base_view.id != view.id && expanded_keys.contains(&base_path.canonical_key()) {
                    let vb_kind = if view.is_usage {
                        RelationshipKind::FeatureTyping
                    } else {
                        RelationshipKind::Specialization
                    };
                    input.edges.push(LayoutEdgeSpec {
                        id: format!("view_base#{vidx}#{bidx}"),
                        source_node: view_path.clone(),
                        source_port: None,
                        target_node: base_path,
                        target_port: None,
                        kind: vb_kind,
                        label: None,
                        guard: None,
                        end_labels: None,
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
                    if seen_exposes.insert((view_path.canonical_key(), target.path.canonical_key()))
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
                            end_labels: None,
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
                            end_labels: None,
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
                        end_labels: None,
                        span: view.span.clone(),
                    });
                }
            }
        }
    }
}

pub(crate) fn emit_semantic_relationship_edges(
    graph: &DefinitionGraph,
    filter: Option<&ViewFilter>,
    input: &mut LayoutInput,
) {
    if !graph.semantic.relationships.is_empty() {
        let semantic_index = graph.semantic.index();
        let mut existing_edge_keys: std::collections::HashSet<(String, String, RelationshipKind)> =
            input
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
            let normalized = raw
                .split("::")
                .map(|seg| seg.trim().trim_matches(|c| c == '\'' || c == '"'))
                .collect::<Vec<_>>()
                .join("::");
            normalized
                .rsplit_once('#')
                .filter(|(_, suffix)| {
                    !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit())
                })
                .map_or(normalized.clone(), |(base, _)| base.to_string())
        };
        let node_by_id: BTreeMap<String, InstancePath> = input
            .nodes
            .iter()
            .filter_map(|n| Some((norm_sem(n.path.leaf()?.as_str()), n.path.clone())))
            .collect();
        let mut nodes_by_label: BTreeMap<String, Vec<InstancePath>> = BTreeMap::new();
        for n in &input.nodes {
            let full_lbl = norm_sem(&n.label).to_ascii_lowercase();
            nodes_by_label
                .entry(full_lbl.clone())
                .or_default()
                .push(n.path.clone());
            let base_lbl = full_lbl.split('[').next().unwrap_or(&full_lbl).trim();
            if base_lbl != full_lbl && !base_lbl.is_empty() {
                nodes_by_label
                    .entry(base_lbl.to_string())
                    .or_default()
                    .push(n.path.clone());
            }
            if let Some((_, tail)) = base_lbl.rsplit_once('.') {
                nodes_by_label
                    .entry(tail.to_string())
                    .or_default()
                    .push(n.path.clone());
            }
        }
        let source_files: std::collections::HashSet<&str> = input
            .nodes
            .iter()
            .map(|node| node.span.file.as_str())
            .collect();
        let visible_owner_path = |owner: &ElementId| -> Option<InstancePath> {
            let mut current = Some(owner);
            while let Some(candidate) = current {
                if let Some(path) = node_by_id.get(&norm_sem(candidate.as_str())) {
                    return Some(path.clone());
                }
                current = graph
                    .semantic
                    .elements
                    .get(candidate)
                    .and_then(|element| element.owner.as_ref());
            }
            None
        };
        let resolve_sem_node = |raw: &str,
                                owner: Option<&ElementId>,
                                anchor_owner: bool|
         -> Option<(InstancePath, bool)> {
            let low = norm_sem(raw);
            if let Some(p) = node_by_id.get(&low) {
                return Some((p.clone(), true));
            }
            if let Some(owner) = owner {
                let short = raw
                    .trim()
                    .rsplit("::")
                    .next()
                    .unwrap_or(raw)
                    .rsplit('.')
                    .next()
                    .unwrap_or(raw);
                let owned_candidates: Vec<_> = semantic_index
                    .elements_by_name(short)
                    .iter()
                    .copied()
                    .filter(|element| {
                        let mut current = Some(*element);
                        while let Some(candidate) = current {
                            if candidate.id == *owner {
                                return true;
                            }
                            current = candidate
                                .owner
                                .as_ref()
                                .and_then(|id| graph.semantic.elements.get(id));
                        }
                        false
                    })
                    .filter_map(|element| {
                        node_by_id
                            .get(&norm_sem(element.id.as_str()))
                            .cloned()
                            .map(|path| (path, element.id.clone()))
                    })
                    .collect();
                if owned_candidates.len() == 1 {
                    return Some((owned_candidates[0].0.clone(), true));
                }
                if anchor_owner {
                    if let Some(owner_path) = visible_owner_path(owner) {
                        return Some((owner_path, false));
                    }
                }
                if !owned_candidates.is_empty()
                    || !semantic_index.elements_by_name(short).is_empty()
                {
                    return None;
                }
            }
            if low.contains("::") || graph.semantic.elements.contains_key(&ElementId::new(&low)) {
                return None;
            }
            let short = raw
                .trim()
                .rsplit("::")
                .next()
                .unwrap_or(raw)
                .rsplit('.')
                .next()
                .unwrap_or(raw);
            let candidates = nodes_by_label.get(&norm_sem(short).to_ascii_lowercase())?;
            (candidates.len() == 1).then(|| (candidates[0].clone(), false))
        };
        let node_parents: BTreeMap<String, Option<String>> = input
            .nodes
            .iter()
            .map(|n| {
                (
                    n.path.canonical_key(),
                    n.parent.as_ref().map(InstancePath::canonical_key),
                )
            })
            .collect();
        let mut relationship_positions: Vec<_> = source_files
            .iter()
            .flat_map(|file| semantic_index.relationships_by_file(file).iter())
            .copied()
            .collect();
        relationship_positions.sort_unstable_by_key(|(position, _)| *position);
        relationship_positions.dedup_by_key(|(position, _)| *position);
        for (ridx, rel) in relationship_positions {
            if rel.span.file.starts_with("<stdlib>")
                || !source_files.contains(rel.span.file.as_str())
            {
                continue;
            }
            let is_feature_rel = matches!(
                rel.kind,
                RelationshipKind::FeatureTyping
                    | RelationshipKind::Subsetting
                    | RelationshipKind::Redefinition
            ) || matches!(
                rel.metaclass.as_str(),
                "FeatureTyping" | "ConjugatedPortTyping"
            );
            if filter.is_some_and(|f| !f.allows_relationship(rel.kind)) {
                continue;
            }
            let (Some((src, src_exact)), Some((dst, dst_exact))) = (
                resolve_sem_node(
                    &rel.source,
                    rel.owner.as_ref(),
                    rel.metaclass.ends_with("Membership"),
                ),
                resolve_sem_node(
                    &rel.target,
                    rel.owner.as_ref(),
                    rel.metaclass.ends_with("Membership"),
                ),
            ) else {
                continue;
            };
            if src == dst {
                continue;
            }
            let sk = src.canonical_key();
            let dk = dst.canonical_key();
            if is_feature_rel {
                // Only emit feature-level typing/subsetting/redefinition arrows between
                // peer nodes in the same container (avoiding spaghetti across nested parts).
                let sp = node_parents.get(&sk).and_then(|p| p.as_deref());
                let dp = node_parents.get(&dk).and_then(|p| p.as_deref());
                if (sp != dp && !(src_exact && dst_exact))
                    || sk.starts_with(&format!("{dk}/"))
                    || dk.starts_with(&format!("{sk}/"))
                    || existing_edge_keys.contains(&(
                        sk.clone(),
                        dk.clone(),
                        RelationshipKind::Specialization,
                    ))
                    || existing_edge_keys.contains(&(
                        dk.clone(),
                        sk.clone(),
                        RelationshipKind::Specialization,
                    ))
                    || existing_edge_keys.contains(&(
                        sk.clone(),
                        dk.clone(),
                        RelationshipKind::FeatureTyping,
                    ))
                    || existing_edge_keys.contains(&(
                        dk.clone(),
                        sk.clone(),
                        RelationshipKind::FeatureTyping,
                    ))
                {
                    continue;
                }
            }
            if existing_edge_keys.contains(&(sk.clone(), dk.clone(), rel.kind))
                || (matches!(
                    rel.kind,
                    RelationshipKind::Connection
                        | RelationshipKind::Interface
                        | RelationshipKind::Binding
                ) && existing_edge_keys.contains(&(dk.clone(), sk.clone(), rel.kind)))
            {
                continue;
            }
            existing_edge_keys.insert((sk, dk, rel.kind));
            let label = if matches!(
                rel.kind,
                RelationshipKind::Specialization
                    | RelationshipKind::FeatureTyping
                    | RelationshipKind::Subsetting
                    | RelationshipKind::Redefinition
                    | RelationshipKind::ReferenceSubsetting
            ) {
                None
            } else {
                let default_lbl = super::super::metaclass_spec::edge_style_for(rel.kind)
                    .default_label
                    .map(str::to_string);
                rel.name.clone().or(default_lbl)
            };
            input.edges.push(LayoutEdgeSpec {
                id: format!("sem_rel#{ridx}"),
                source_node: src,
                source_port: None,
                target_node: dst,
                target_port: None,
                kind: rel.kind,
                label,
                guard: None,
                end_labels: None,
                span: rel.span.clone(),
            });
        }
    }
}
