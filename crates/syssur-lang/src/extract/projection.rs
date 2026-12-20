//! Uniform OMG SysML v2.0 Section 8.3 projection from `sysmlv2_model::ResolvedModel`
//! into `syssur_model::SemanticGraph` (compatible with `wasm32-unknown-unknown`).

use std::collections::HashSet;
use sysmlv2_model::json::{ElementRef, ResolvedModel};
use syssur_model::{
    DefinitionGraph, ElementId, RelationshipKind, SemanticElement, SemanticRelationship, Span,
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

fn owner_id(resolved: &mut ResolvedModel, e: ElementRef) -> Option<ElementId> {
    let owner = resolved.owner(e)?;
    canonical_id(resolved, owner)
}

fn push_unique(list: &mut Vec<ElementId>, id: ElementId) {
    if !list.iter().any(|existing| existing == &id) {
        list.push(id);
    }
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

fn connector_relationship_kind(metaclass: &str) -> Option<RelationshipKind> {
    Some(match metaclass {
        "ConnectionUsage" => RelationshipKind::Connection,
        "InterfaceUsage" => RelationshipKind::Interface,
        "AllocationUsage" => RelationshipKind::Allocate,
        "FlowUsage" => RelationshipKind::Flow,
        "SuccessionFlowUsage" => RelationshipKind::SuccessionFlow,
        "BindingConnectorAsUsage" => RelationshipKind::Binding,
        _ => return None,
    })
}

fn push_rel(
    rels: &mut Vec<SemanticRelationship>,
    seen: &mut HashSet<(RelationshipKind, String, String)>,
    rel: SemanticRelationship,
) {
    let key = (
        rel.kind,
        rel.source.to_ascii_lowercase(),
        rel.target.to_ascii_lowercase(),
    );
    if rel.source != rel.target && seen.insert(key) {
        rels.push(rel);
    }
}

/// Projects every resolved user element and binary semantic relationship from
/// `sysmlv2_model::ResolvedModel` into `graph.semantic`.
pub(crate) fn build_semantic_graph_from_resolved(
    resolved: &mut ResolvedModel,
    unit_files: &[String],
    graph: &mut DefinitionGraph,
) {
    let user_elems: Vec<ElementRef> = resolved.user_elements().collect();
    if user_elems.is_empty() {
        return;
    }

    let mut seen_rels: HashSet<(RelationshipKind, String, String)> = HashSet::new();

    for &e in &user_elems {
        let metaclass = resolved.element_type(e).to_string();
        let Some(span) = span_from_resolved(resolved, e) else {
            continue;
        };
        let owner = owner_id(resolved, e);
        let name = resolved.element_name(e).map(str::to_string);
        let qid_opt = canonical_id(resolved, e);
        let is_def = metaclass.ends_with("Definition")
            || matches!(metaclass.as_str(), "Package" | "LibraryPackage");

        // 1. Store named user elements in `graph.semantic.elements`.
        if let Some(ref qid) = qid_opt {
            if !graph.semantic.elements.contains_key(qid) {
                let doc = resolved
                    .element_docs(e)
                    .into_iter()
                    .map(|(_, body)| body)
                    .next();
                let mut type_refs = Vec::new();
                let mut specializes = Vec::new();
                let mut subsets = Vec::new();
                let mut redefines = Vec::new();
                let mut references = Vec::new();

                for (rel_ty, target_ref) in resolved.explicit_specializations(e) {
                    let Some(tid) = canonical_id(resolved, target_ref) else {
                        continue;
                    };
                    let (slot, rel_kind) = match rel_ty {
                        "FeatureTyping" | "ConjugatedPortTyping" => {
                            (&mut type_refs, Some(RelationshipKind::Specialization))
                        }
                        "Subclassification" => {
                            (&mut specializes, Some(RelationshipKind::Specialization))
                        }
                        "Subsetting" => (&mut subsets, Some(RelationshipKind::Subsetting)),
                        "Redefinition" => (&mut redefines, Some(RelationshipKind::Redefinition)),
                        "ReferenceSubsetting" => {
                            (&mut references, Some(RelationshipKind::ReferenceSubsetting))
                        }
                        _ => continue,
                    };
                    push_unique(slot, tid.clone());
                    if let Some(kind) = rel_kind {
                        if name.is_some() {
                            let next_idx = seen_rels.len();
                            push_rel(
                                &mut graph.semantic.relationships,
                                &mut seen_rels,
                                SemanticRelationship {
                                    id: qid.child(&format!("rel_{rel_ty}_{next_idx}")),
                                    metaclass: rel_ty.to_string(),
                                    kind,
                                    name: None,
                                    owner: owner.clone(),
                                    source: qid.0.clone(),
                                    target: tid.0,
                                    span: span.clone(),
                                },
                            );
                        }
                    }
                }

                graph.semantic.elements.insert(
                    qid.clone(),
                    SemanticElement {
                        id: qid.clone(),
                        metaclass: metaclass.clone(),
                        name: name.clone(),
                        short_name: None,
                        owner: owner.clone(),
                        is_def,
                        doc,
                        type_refs,
                        specializes,
                        subsets,
                        redefines,
                        references,
                        span: span.clone(),
                    },
                );
            }
        }

        // 2. Perform / Exhibit / Include references.
        if let Some((kind, lbl)) = match metaclass.as_str() {
            "PerformActionUsage" => Some((
                RelationshipKind::ReferenceSubsetting,
                Some("«perform»".to_string()),
            )),
            "ExhibitStateUsage" => Some((
                RelationshipKind::ReferenceSubsetting,
                Some("«exhibit»".to_string()),
            )),
            "IncludeUseCaseUsage" => Some((RelationshipKind::Include, None)),
            _ => None,
        } {
            if let Some(ref own) = owner {
                for chain in resolved.referenced_features(e) {
                    let Some(&last) = chain.last() else {
                        continue;
                    };
                    let Some(tid) = canonical_id(resolved, last) else {
                        continue;
                    };
                    let next_idx = seen_rels.len();
                    push_rel(
                        &mut graph.semantic.relationships,
                        &mut seen_rels,
                        SemanticRelationship {
                            id: own.child(&format!("sem_{metaclass}_{next_idx}")),
                            metaclass: metaclass.clone(),
                            kind,
                            name: lbl.clone(),
                            owner: owner.clone(),
                            source: own.0.clone(),
                            target: tid.0,
                            span: span.clone(),
                        },
                    );
                }
            }
        }

        // 3. Binary connectors / interfaces / allocations / flows / bindings.
        if let Some(kind) = connector_relationship_kind(&metaclass) {
            let ends = resolved.connector_end_targets(e);
            if ends.len() == 2 {
                let src =
                    format_chain(resolved, &ends[0].chain).or_else(|| ends[0].spelling.clone());
                let dst =
                    format_chain(resolved, &ends[1].chain).or_else(|| ends[1].spelling.clone());
                if let (Some(source), Some(target)) = (src, dst) {
                    let rel_id = qid_opt.clone().unwrap_or_else(|| {
                        let base = owner.clone().unwrap_or_else(|| ElementId::new(""));
                        base.child(&format!("sem_{metaclass}_{}", seen_rels.len()))
                    });
                    push_rel(
                        &mut graph.semantic.relationships,
                        &mut seen_rels,
                        SemanticRelationship {
                            id: rel_id,
                            metaclass: metaclass.clone(),
                            kind,
                            name: name.clone(),
                            owner: owner.clone(),
                            source,
                            target,
                            span: span.clone(),
                        },
                    );
                }
            }
        }

        // 4. Dependencies.
        if metaclass == "Dependency" {
            let (clients, suppliers) = resolved.dependency_ends(e);
            let base = owner.clone().unwrap_or_else(|| ElementId::new(""));
            for c in &clients {
                let Some(cid) = canonical_id(resolved, *c) else {
                    continue;
                };
                for s in &suppliers {
                    let Some(sid) = canonical_id(resolved, *s) else {
                        continue;
                    };
                    let next_idx = seen_rels.len();
                    push_rel(
                        &mut graph.semantic.relationships,
                        &mut seen_rels,
                        SemanticRelationship {
                            id: base.child(&format!("sem_dep_{next_idx}")),
                            metaclass: metaclass.clone(),
                            kind: RelationshipKind::Dependency,
                            name: name.clone(),
                            owner: owner.clone(),
                            source: cid.0.clone(),
                            target: sid.0,
                            span: span.clone(),
                        },
                    );
                }
            }
        }

        // 5. State transitions (or guarded action successions inside an action scope).
        if metaclass == "TransitionUsage" {
            let parts = resolved.transition_parts(e);
            let src_ref = parts
                .source
                .or_else(|| resolved.implicit_transition_source(e));
            let in_action = resolved.owner(e).is_some_and(|o| {
                matches!(resolved.element_type(o), "ActionDefinition" | "ActionUsage")
            });
            let rel_kind = if in_action {
                RelationshipKind::Succession
            } else {
                RelationshipKind::Transition
            };
            if let (Some(sref), Some(tref)) = (src_ref, parts.target) {
                if let (Some(sid), Some(tid)) =
                    (canonical_id(resolved, sref), canonical_id(resolved, tref))
                {
                    let base = owner.clone().unwrap_or_else(|| ElementId::new(""));
                    let next_idx = seen_rels.len();
                    push_rel(
                        &mut graph.semantic.relationships,
                        &mut seen_rels,
                        SemanticRelationship {
                            id: base.child(&format!("sem_tr_{next_idx}")),
                            metaclass: metaclass.clone(),
                            kind: rel_kind,
                            name: name.clone(),
                            owner: owner.clone(),
                            source: sid.0,
                            target: tid.0,
                            span: span.clone(),
                        },
                    );
                }
            }
        }
    }

    // 6. Satisfy links via `resolved.satisfactions()`.
    for sat in resolved.satisfactions() {
        let file = unit_files
            .get(sat.unit)
            .cloned()
            .unwrap_or_else(|| "<workspace>".to_string());
        let span = Span::new(file, sat.span.start as usize, sat.span.end as usize);
        let (Some(req_id), Some(tgt_id)) = (
            canonical_id(resolved, sat.requirement),
            canonical_id(resolved, sat.target),
        ) else {
            continue;
        };
        let next_idx = seen_rels.len();
        push_rel(
            &mut graph.semantic.relationships,
            &mut seen_rels,
            SemanticRelationship {
                id: tgt_id.child(&format!("sem_sat_{next_idx}")),
                metaclass: "SatisfyRequirementUsage".to_string(),
                kind: RelationshipKind::Satisfy,
                name: Some("«satisfy»".to_string()),
                owner: None,
                source: tgt_id.0,
                target: req_id.0,
                span,
            },
        );
    }
}
