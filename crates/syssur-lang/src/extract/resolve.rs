//! Semantic resolution pass (OMG SysML v2 Section 8.4) backed by `sysmlv2_model::ResolvedModel`.
//!
//! Enriches the extracted `DefinitionGraph` using the already-computed `ResolvedModel` without
//! re-parsing source files:
//! - Canonicalizes `type_def` / `specializes` across imports and aliases (Tables 31–32).
//! - Adds missing deduplicated `perform`, `exhibit`, `include`, `satisfy`, `dependency`,
//!   `connector`, `interface`, `allocation`, `flow`, `binding`, and `transition` edges.
//! - Acts as a safety net ensuring concrete named user elements (e.g. nested `analysis`,
//!   `verification`, `requirement`, `state`, `action`, `attribute def`) are present in the graph.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use sysmlv2_model::json::{ElementRef, ResolvedModel};
use syssur_model::{
    ActionNode, ActionNodeKind, ConnectionEdge, DefinitionGraph, ElementId, RelationshipKind, Span,
    StateNode, SysmlElement, SysmlElementKind, TraceLink,
};

fn span_from_resolved(resolved: &ResolvedModel, e: ElementRef) -> Option<Span> {
    let (file, start, end) = resolved.declaration_position(e)?;
    Some(Span::new(file, start as usize, end as usize))
}

fn canonical_id(resolved: &mut ResolvedModel, e: ElementRef) -> Option<ElementId> {
    resolved
        .element_qualified_name(e)
        .filter(|q| !q.is_empty())
        .map(ElementId::new)
        .or_else(|| {
            resolved
                .element_name(e)
                .filter(|n| !n.is_empty())
                .map(ElementId::new)
        })
}

fn short_endpoint(raw: &str) -> &str {
    raw.rsplit("::").next().unwrap_or(raw).trim()
}

fn edge_exists(
    existing: &HashSet<(RelationshipKind, String, String)>,
    kind: RelationshipKind,
    src: &str,
    dst: &str,
) -> bool {
    let s_full = src.trim().to_ascii_lowercase();
    let d_full = dst.trim().to_ascii_lowercase();
    let s_short = short_endpoint(src).to_ascii_lowercase();
    let d_short = short_endpoint(dst).to_ascii_lowercase();
    existing.contains(&(kind, s_full.clone(), d_full.clone()))
        || existing.contains(&(kind, s_short.clone(), d_short.clone()))
        || existing.contains(&(kind, d_full, s_full))
        || existing.contains(&(kind, d_short, s_short))
}

fn record_edge(
    existing: &mut HashSet<(RelationshipKind, String, String)>,
    kind: RelationshipKind,
    src: &str,
    dst: &str,
) {
    existing.insert((
        kind,
        src.trim().to_ascii_lowercase(),
        dst.trim().to_ascii_lowercase(),
    ));
    existing.insert((
        kind,
        short_endpoint(src).to_ascii_lowercase(),
        short_endpoint(dst).to_ascii_lowercase(),
    ));
}

fn push_unique_id(list: &mut Vec<ElementId>, id: ElementId) {
    let short = id.short_name();
    if let Some(pos) = list
        .iter()
        .position(|cur| cur.as_str() == id.as_str() || cur.short_name() == short)
    {
        // Prefer the more qualified canonical identifier when available.
        if !list[pos].as_str().contains("::") && id.as_str().contains("::") {
            list[pos] = id;
        }
    } else {
        list.push(id);
    }
}

fn update_type_ref(slot: &mut Option<ElementId>, resolved_id: ElementId) {
    match slot {
        None => *slot = Some(resolved_id),
        Some(cur) if !cur.as_str().contains("::") && resolved_id.as_str().contains("::") => {
            *slot = Some(resolved_id);
        }
        _ => {}
    }
}

fn collect_existing_span_starts(graph: &DefinitionGraph) -> BTreeSet<(String, usize)> {
    let mut set = BTreeSet::new();
    for p in graph.packages.values() {
        set.insert((p.span.file.clone(), p.span.start));
    }
    for pd in graph.part_defs.values() {
        set.insert((pd.span.file.clone(), pd.span.start));
    }
    for pd in graph.port_defs.values() {
        set.insert((pd.span.file.clone(), pd.span.start));
    }
    for p in graph.top_level_parts.values() {
        set.insert((p.span.file.clone(), p.span.start));
    }
    for a in graph.actions.values() {
        set.insert((a.span.file.clone(), a.span.start));
    }
    for s in graph.states.values() {
        set.insert((s.span.file.clone(), s.span.start));
    }
    for r in graph.requirements.values() {
        set.insert((r.span.file.clone(), r.span.start));
    }
    for g in graph.generic_elements.values() {
        set.insert((g.span.file.clone(), g.span.start));
    }
    for v in graph.views.values() {
        set.insert((v.span.file.clone(), v.span.start));
    }
    set
}

fn owner_element_id(resolved: &mut ResolvedModel, e: ElementRef) -> Option<ElementId> {
    let owner = resolved.owner(e)?;
    canonical_id(resolved, owner)
}

fn generic_kind_for_xmi(ty: &str) -> Option<(SysmlElementKind, bool)> {
    Some(match ty {
        "AttributeDefinition" => (SysmlElementKind::Attribute, true),
        "EnumerationDefinition" => (SysmlElementKind::Enum, true),
        "ItemDefinition" => (SysmlElementKind::Item, true),
        "OccurrenceDefinition" => (SysmlElementKind::Occurrence, true),
        "CalculationDefinition" => (SysmlElementKind::Calc, true),
        "ConstraintDefinition" => (SysmlElementKind::Constraint, true),
        "ConcernDefinition" => (SysmlElementKind::Concern, true),
        "CaseDefinition" => (SysmlElementKind::Case, true),
        "AnalysisCaseDefinition" => (SysmlElementKind::AnalysisCase, true),
        "AnalysisCaseUsage" => (SysmlElementKind::AnalysisCase, false),
        "VerificationCaseDefinition" => (SysmlElementKind::VerificationCase, true),
        "VerificationCaseUsage" => (SysmlElementKind::VerificationCase, false),
        "UseCaseDefinition" => (SysmlElementKind::UseCase, true),
        "UseCaseUsage" => (SysmlElementKind::UseCase, false),
        "InterfaceDefinition" => (SysmlElementKind::Interface, true),
        "InterfaceUsage" => (SysmlElementKind::Interface, false),
        "ConnectionDefinition" => (SysmlElementKind::Connection, true),
        "ConnectionUsage" => (SysmlElementKind::Connection, false),
        "AllocationDefinition" => (SysmlElementKind::Allocation, true),
        "AllocationUsage" => (SysmlElementKind::Allocation, false),
        "FlowDefinition" => (SysmlElementKind::Flow, true),
        "FlowUsage" => (SysmlElementKind::Flow, false),
        "MetadataDefinition" => (SysmlElementKind::Metadata, true),
        "ViewpointDefinition" => (SysmlElementKind::Viewpoint, true),
        "RenderingDefinition" => (SysmlElementKind::Rendering, true),
        _ => return None,
    })
}

fn relationship_kind_for_connector_xmi(ty: &str) -> Option<RelationshipKind> {
    Some(match ty {
        "ConnectionUsage" => RelationshipKind::Connection,
        "InterfaceUsage" => RelationshipKind::Interface,
        "AllocationUsage" => RelationshipKind::Allocate,
        "FlowUsage" => RelationshipKind::Flow,
        "SuccessionFlowUsage" => RelationshipKind::SuccessionFlow,
        "BindingConnectorAsUsage" => RelationshipKind::Binding,
        _ => return None,
    })
}

fn format_chain(resolved: &mut ResolvedModel, chain: &[ElementRef]) -> Option<String> {
    let mut parts = Vec::with_capacity(chain.len());
    for &elem in chain {
        let name = resolved.element_name(elem)?;
        parts.push(name.to_string());
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("."))
    }
}

pub(crate) fn enrich_graph_from_resolved(
    resolved: &mut ResolvedModel,
    unit_files: &[String],
    graph: &mut DefinitionGraph,
) {
    let user_elems: Vec<ElementRef> = resolved.user_elements().collect();
    if user_elems.is_empty() {
        return;
    }

    // Track already-extracted elements by exact source span start and by canonical ID.
    let mut known_spans = collect_existing_span_starts(graph);
    let mut existing_conn_spans: BTreeSet<(String, usize)> = graph
        .connections
        .iter()
        .map(|c| (c.span.file.clone(), c.span.start))
        .collect();
    let mut existing_trace_spans: BTreeSet<(String, usize)> = graph
        .trace_links
        .iter()
        .map(|t| (t.span.file.clone(), t.span.start))
        .collect();
    let mut existing_edges: HashSet<(RelationshipKind, String, String)> = HashSet::new();
    for c in &graph.connections {
        record_edge(&mut existing_edges, c.kind, &c.source_path, &c.target_path);
    }
    for t in &graph.trace_links {
        record_edge(
            &mut existing_edges,
            t.kind,
            t.requirement.as_str(),
            &t.target,
        );
    }
    let mut existing_transitions: BTreeSet<(String, String, String)> = graph
        .transitions
        .iter()
        .map(|t| {
            (
                t.owner_scope.as_str().to_ascii_lowercase(),
                t.source.to_ascii_lowercase(),
                t.target.to_ascii_lowercase(),
            )
        })
        .collect();

    // Map source span -> existing ElementId for fast canonical lookup.
    let mut id_by_span: BTreeMap<(String, usize), ElementId> = BTreeMap::new();
    for pd in graph.part_defs.values() {
        id_by_span.insert((pd.span.file.clone(), pd.span.start), pd.id.clone());
    }
    for pd in graph.port_defs.values() {
        id_by_span.insert((pd.span.file.clone(), pd.span.start), pd.id.clone());
    }
    for p in graph.top_level_parts.values() {
        id_by_span.insert((p.span.file.clone(), p.span.start), p.id.clone());
    }
    for a in graph.actions.values() {
        id_by_span.insert((a.span.file.clone(), a.span.start), a.id.clone());
    }
    for s in graph.states.values() {
        id_by_span.insert((s.span.file.clone(), s.span.start), s.id.clone());
    }
    for r in graph.requirements.values() {
        id_by_span.insert((r.span.file.clone(), r.span.start), r.id.clone());
    }
    for g in graph.generic_elements.values() {
        id_by_span.insert((g.span.file.clone(), g.span.start), g.id.clone());
    }

    // 1. Canonicalize typing/specialization/redefinition & ensure concrete named elements exist.
    for &e in &user_elems {
        let ty = resolved.element_type(e);
        let Some(span) = span_from_resolved(resolved, e) else {
            continue;
        };
        let Some(qid) = canonical_id(resolved, e) else {
            continue;
        };
        let target_id = id_by_span
            .get(&(span.file.clone(), span.start))
            .cloned()
            .unwrap_or_else(|| qid.clone());

        let specs = resolved.explicit_specializations(e);
        for (rel_ty, target_ref) in &specs {
            let Some(resolved_target) = canonical_id(resolved, *target_ref) else {
                continue;
            };
            match *rel_ty {
                "FeatureTyping" | "ConjugatedPortTyping" => {
                    if let Some(p) = graph.top_level_parts.get_mut(&target_id) {
                        update_type_ref(&mut p.type_def, resolved_target.clone());
                    }
                    if let Some(a) = graph.actions.get_mut(&target_id) {
                        update_type_ref(&mut a.type_def, resolved_target.clone());
                    }
                    if let Some(s) = graph.states.get_mut(&target_id) {
                        update_type_ref(&mut s.type_def, resolved_target.clone());
                    }
                    if let Some(r) = graph.requirements.get_mut(&target_id) {
                        update_type_ref(&mut r.type_def, resolved_target.clone());
                    }
                    if let Some(g) = graph.generic_elements.get_mut(&target_id) {
                        update_type_ref(&mut g.type_ref, resolved_target);
                    }
                }
                "Subclassification" | "Subsetting" | "Redefinition" => {
                    if let Some(pd) = graph.part_defs.get_mut(&target_id) {
                        push_unique_id(&mut pd.specializes, resolved_target.clone());
                    }
                    if let Some(pd) = graph.port_defs.get_mut(&target_id) {
                        push_unique_id(&mut pd.specializes, resolved_target.clone());
                    }
                    if let Some(a) = graph.actions.get_mut(&target_id) {
                        push_unique_id(&mut a.specializes, resolved_target.clone());
                    }
                    if let Some(s) = graph.states.get_mut(&target_id) {
                        push_unique_id(&mut s.specializes, resolved_target.clone());
                    }
                    if let Some(g) = graph.generic_elements.get_mut(&target_id) {
                        push_unique_id(&mut g.specializes, resolved_target);
                    }
                }
                _ => {}
            }
        }

        // Safety net for named user elements missed by syntax-only extraction.
        let span_key = (span.file.clone(), span.start);
        if !known_spans.contains(&span_key) {
            let Some(name) = resolved.element_name(e).map(str::to_string) else {
                continue;
            };
            let doc = resolved
                .element_docs(e)
                .into_iter()
                .map(|(_, body)| body)
                .next();
            let mut type_ref = None;
            let mut specializes = Vec::new();
            for (rel_ty, target_ref) in &specs {
                if let Some(rt) = canonical_id(resolved, *target_ref) {
                    if matches!(*rel_ty, "FeatureTyping" | "ConjugatedPortTyping") {
                        update_type_ref(&mut type_ref, rt);
                    } else if matches!(*rel_ty, "Subclassification" | "Subsetting") {
                        push_unique_id(&mut specializes, rt);
                    }
                }
            }

            if let Some((gkind, is_def)) = generic_kind_for_xmi(ty) {
                if !graph.generic_elements.contains_key(&qid) {
                    graph.generic_elements.insert(
                        qid.clone(),
                        SysmlElement {
                            id: qid.clone(),
                            name,
                            kind: gkind,
                            is_def,
                            short_id: None,
                            type_ref,
                            specializes,
                            doc,
                            is_anonymous: false,
                            annotated_elements: vec![],
                            locale: None,
                            language: None,
                            custom_keyword: None,
                            custom_keywords: vec![],
                            members: vec![],
                            result_expr: None,
                            span,
                        },
                    );
                    known_spans.insert(span_key);
                    id_by_span.insert(
                        (
                            graph.generic_elements[&qid].span.file.clone(),
                            graph.generic_elements[&qid].span.start,
                        ),
                        qid,
                    );
                }
            } else if ty == "ActionUsage" && !graph.actions.contains_key(&qid) {
                // Avoid flooding top-level `actions` with anonymous/internal control steps
                // when the owning element is already an action.
                let owner_is_action = resolved.owner(e).is_some_and(|o| {
                    matches!(resolved.element_type(o), "ActionDefinition" | "ActionUsage")
                });
                if !owner_is_action {
                    graph.actions.insert(
                        qid.clone(),
                        ActionNode {
                            id: qid.clone(),
                            name,
                            kind: ActionNodeKind::Action,
                            is_def: false,
                            type_def: type_ref,
                            specializes,
                            params: vec![],
                            detail: None,
                            return_param: None,
                            doc,
                            children: vec![],
                            span,
                        },
                    );
                    known_spans.insert(span_key);
                }
            } else if ty == "StateUsage" && !graph.states.contains_key(&qid) {
                let owner_is_state = resolved.owner(e).is_some_and(|o| {
                    matches!(resolved.element_type(o), "StateDefinition" | "StateUsage")
                });
                if !owner_is_state {
                    graph.states.insert(
                        qid.clone(),
                        StateNode {
                            id: qid.clone(),
                            name,
                            is_def: false,
                            type_def: type_ref,
                            specializes,
                            is_parallel: false,
                            entry_action: None,
                            do_action: None,
                            exit_action: None,
                            owned_features: vec![],
                            doc,
                            children: vec![],
                            span,
                        },
                    );
                    known_spans.insert(span_key);
                }
            }
        }
    }

    // 2. Enrich Perform / Exhibit / Include references via `referenced_features` (8.4.15–8.4.20).
    for &e in &user_elems {
        let ty = resolved.element_type(e);
        let (rel_kind, rel_label) = match ty {
            "PerformActionUsage" => (
                RelationshipKind::ReferenceSubsetting,
                Some("«perform»".to_string()),
            ),
            "ExhibitStateUsage" => (
                RelationshipKind::ReferenceSubsetting,
                Some("«exhibit»".to_string()),
            ),
            "IncludeUseCaseUsage" => (RelationshipKind::Include, None),
            _ => continue,
        };
        let Some(owner_id) = owner_element_id(resolved, e) else {
            continue;
        };
        let Some(span) = span_from_resolved(resolved, e) else {
            continue;
        };
        for chain in resolved.referenced_features(e) {
            let Some(&last) = chain.last() else {
                continue;
            };
            let Some(target_id) = canonical_id(resolved, last) else {
                continue;
            };
            if target_id == owner_id
                || edge_exists(
                    &existing_edges,
                    rel_kind,
                    owner_id.as_str(),
                    target_id.as_str(),
                )
            {
                continue;
            }
            record_edge(
                &mut existing_edges,
                rel_kind,
                owner_id.as_str(),
                target_id.as_str(),
            );
            graph.connections.push(ConnectionEdge {
                id: owner_id.child(&format!(
                    "resolved_{rel_kind:?}_{}",
                    graph.connections.len()
                )),
                name: rel_label.clone(),
                kind: rel_kind,
                interface_def: None,
                owner_scope: owner_id.clone(),
                source_path: owner_id.0.clone(),
                target_path: target_id.0,
                end_labels: None,
                is_definition: false,
                span: span.clone(),
            });
        }
    }

    // 3. Enrich binary Connector / Interface / Allocation / Flow / Binding edges (8.4.9–8.4.14).
    for &e in &user_elems {
        let ty = resolved.element_type(e);
        let Some(kind) = relationship_kind_for_connector_xmi(ty) else {
            continue;
        };
        let Some(span) = span_from_resolved(resolved, e) else {
            continue;
        };
        if existing_conn_spans.contains(&(span.file.clone(), span.start)) {
            continue;
        }
        let ends = resolved.connector_end_targets(e);
        if ends.len() != 2 {
            continue;
        }
        let src_opt = format_chain(resolved, &ends[0].chain).or_else(|| ends[0].spelling.clone());
        let dst_opt = format_chain(resolved, &ends[1].chain).or_else(|| ends[1].spelling.clone());
        let (Some(src), Some(dst)) = (src_opt, dst_opt) else {
            continue;
        };
        if edge_exists(&existing_edges, kind, &src, &dst) {
            continue;
        }
        let owner_scope = owner_element_id(resolved, e).unwrap_or_else(|| ElementId::new(""));
        let edge_id = owner_scope.child(&format!("resolved_{kind:?}_{}", graph.connections.len()));
        let name = resolved.element_name(e).map(str::to_string);
        record_edge(&mut existing_edges, kind, &src, &dst);
        existing_conn_spans.insert((span.file.clone(), span.start));
        graph.connections.push(ConnectionEdge {
            id: edge_id,
            name,
            kind,
            interface_def: None,
            owner_scope,
            source_path: src,
            target_path: dst,
            end_labels: None,
            is_definition: false,
            span,
        });
    }

    // 4. Enrich dependencies via `dependency_ends`.
    for &e in &user_elems {
        if resolved.element_type(e) != "Dependency" {
            continue;
        }
        let Some(span) = span_from_resolved(resolved, e) else {
            continue;
        };
        if existing_conn_spans.contains(&(span.file.clone(), span.start)) {
            continue;
        }
        let (clients, suppliers) = resolved.dependency_ends(e);
        let owner_scope = owner_element_id(resolved, e).unwrap_or_else(|| ElementId::new(""));
        let name = resolved.element_name(e).map(str::to_string);
        for c in &clients {
            let Some(cid) = canonical_id(resolved, *c) else {
                continue;
            };
            for s in &suppliers {
                let Some(sid) = canonical_id(resolved, *s) else {
                    continue;
                };
                if edge_exists(
                    &existing_edges,
                    RelationshipKind::Dependency,
                    cid.as_str(),
                    sid.as_str(),
                ) {
                    continue;
                }
                record_edge(
                    &mut existing_edges,
                    RelationshipKind::Dependency,
                    cid.as_str(),
                    sid.as_str(),
                );
                graph.connections.push(ConnectionEdge {
                    id: owner_scope.child(&format!("resolved_dep_{}", graph.connections.len())),
                    name: name.clone(),
                    kind: RelationshipKind::Dependency,
                    interface_def: None,
                    owner_scope: owner_scope.clone(),
                    source_path: cid.0.clone(),
                    target_path: sid.0,
                    end_labels: None,
                    is_definition: false,
                    span: span.clone(),
                });
            }
        }
    }

    // 5. Enrich `satisfy` links via `resolved.satisfactions()`.
    for sat in resolved.satisfactions() {
        let file = unit_files
            .get(sat.unit)
            .cloned()
            .unwrap_or_else(|| "<workspace>".to_string());
        let span = Span::new(file, sat.span.start as usize, sat.span.end as usize);
        if existing_trace_spans.contains(&(span.file.clone(), span.start)) {
            continue;
        }
        let Some(req_id) = canonical_id(resolved, sat.requirement) else {
            continue;
        };
        let Some(tgt_id) = canonical_id(resolved, sat.target) else {
            continue;
        };
        if edge_exists(
            &existing_edges,
            RelationshipKind::Satisfy,
            tgt_id.as_str(),
            req_id.as_str(),
        ) {
            continue;
        }
        existing_trace_spans.insert((span.file.clone(), span.start));
        record_edge(
            &mut existing_edges,
            RelationshipKind::Satisfy,
            tgt_id.as_str(),
            req_id.as_str(),
        );
        graph.trace_links.push(TraceLink {
            kind: RelationshipKind::Satisfy,
            requirement: req_id,
            target: tgt_id.0,
            is_asserted: false,
            is_negated: sat.negated,
            span,
        });
    }

    // 6. Fill implicit-source state transitions via `implicit_transition_source` + `transition_parts`.
    for &e in &user_elems {
        if resolved.element_type(e) != "TransitionUsage" {
            continue;
        }
        let Some(owner_id) = owner_element_id(resolved, e) else {
            continue;
        };
        if !graph.states.contains_key(&owner_id) {
            continue;
        }
        let parts = resolved.transition_parts(e);
        let src_ref = parts
            .source
            .or_else(|| resolved.implicit_transition_source(e));
        let (Some(sref), Some(tref)) = (src_ref, parts.target) else {
            continue;
        };
        let (Some(src), Some(dst)) = (
            resolved.element_name(sref).map(str::to_string),
            resolved.element_name(tref).map(str::to_string),
        ) else {
            continue;
        };
        let tkey = (
            owner_id.as_str().to_ascii_lowercase(),
            src.to_ascii_lowercase(),
            dst.to_ascii_lowercase(),
        );
        if existing_transitions.insert(tkey) {
            if let Some(span) = span_from_resolved(resolved, e) {
                graph.transitions.push(syssur_model::TransitionEdge {
                    id: owner_id.child(&format!("resolved_tr_{}", graph.transitions.len())),
                    owner_scope: owner_id,
                    name: resolved.element_name(e).map(str::to_string),
                    source: src,
                    target: dst,
                    trigger: parts
                        .trigger
                        .and_then(|tr| resolved.element_name(tr).map(str::to_string)),
                    guard: None,
                    effect: parts
                        .effect
                        .and_then(|ef| resolved.element_name(ef).map(str::to_string)),
                    span,
                });
            }
        }
    }
}
