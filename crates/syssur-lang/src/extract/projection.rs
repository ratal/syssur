//! Uniform OMG SysML v2.0 Section 8.3 projection from `sysmlv2_model::ResolvedModel`
//! into `syssur_model::SemanticGraph` (compatible with `wasm32-unknown-unknown`).

use std::collections::{BTreeMap, HashSet};
use sysmlv2_model::json::{ElementRef, ResolvedModel};
use syssur_model::{
    CanonicalModel, DefinitionGraph, ElementId, RelationshipKind, SemanticElement,
    SemanticRelationship, Span,
};

fn line_starts(source: &str) -> Vec<usize> {
    std::iter::once(0)
        .chain(
            source
                .match_indices('\n')
                .map(|(offset, newline)| offset + newline.len()),
        )
        .collect()
}

fn line_col_to_byte_offset(
    source: &str,
    line_starts: &[usize],
    line: usize,
    column: usize,
) -> usize {
    let line_start = line_starts
        .get(line.saturating_sub(1))
        .copied()
        .unwrap_or(source.len());
    line_start
        .saturating_add(column.saturating_sub(1))
        .min(source.len())
}

fn span_from_resolved(
    resolved: &ResolvedModel,
    e: ElementRef,
    source_files: &BTreeMap<String, String>,
    external_libraries: &BTreeMap<String, String>,
    line_starts_by_file: &BTreeMap<String, Vec<usize>>,
) -> Option<Span> {
    let (file, line, column) = resolved.declaration_position(e)?;
    let source = source_files
        .get(file)
        .or_else(|| external_libraries.get(file))?;
    let line_starts = line_starts_by_file.get(file)?;
    let start = line_col_to_byte_offset(source, line_starts, line as usize, column as usize);
    Some(Span::new(file, start, start))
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
    source_files: &BTreeMap<String, String>,
    external_libraries: &BTreeMap<String, String>,
    graph: &mut DefinitionGraph,
) {
    let line_starts_by_file: BTreeMap<String, Vec<usize>> = external_libraries
        .iter()
        .chain(source_files.iter())
        .map(|(file, source)| (file.clone(), line_starts(source)))
        .collect();
    let user_elems: Vec<ElementRef> = resolved.user_elements().collect();
    if user_elems.is_empty() {
        return;
    }

    let mut seen_rels: HashSet<(RelationshipKind, String, String)> = HashSet::new();

    for &e in &user_elems {
        let metaclass = resolved.element_type(e).to_string();
        let Some(span) = span_from_resolved(
            resolved,
            e,
            source_files,
            external_libraries,
            &line_starts_by_file,
        ) else {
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
                            (&mut type_refs, Some(RelationshipKind::FeatureTyping))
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

pub(crate) fn project_canonical_semantics(canonical: &CanonicalModel, graph: &mut DefinitionGraph) {
    let kind = |metaclass: &str| match metaclass {
        "Subclassification" => Some(RelationshipKind::Specialization),
        "FeatureTyping"
        | "ConjugatedPortTyping"
        | "TypeFeaturing"
        | "Conjugation"
        | "PortConjugation" => Some(RelationshipKind::FeatureTyping),
        "Subsetting" | "Intersecting" | "Unioning" | "CrossSubsetting" | "Differencing"
        | "Disjoining" | "FeatureInverting" | "FeatureChaining" => {
            Some(RelationshipKind::Subsetting)
        }
        "Redefinition" => Some(RelationshipKind::Redefinition),
        "ReferenceSubsetting" => Some(RelationshipKind::ReferenceSubsetting),
        "BindingConnector" => Some(RelationshipKind::Binding),
        "FeatureValue" => Some(RelationshipKind::ReferenceMembership),
        "Dependency" => Some(RelationshipKind::Dependency),
        metaclass if metaclass.ends_with("Import") => Some(RelationshipKind::Import),
        metaclass if metaclass.ends_with("Membership") => Some(RelationshipKind::Membership),
        _ => None,
    };
    let semantic_id = |id: &str| {
        canonical
            .elements
            .get(id)
            .and_then(|element| element.qualified_name.clone())
            .unwrap_or_else(|| id.to_string())
    };
    let semantic_span = |id: &str| {
        let mut frontier = vec![id.to_string()];
        let mut seen = HashSet::new();
        while let Some(current) = frontier.pop() {
            if !seen.insert(current.clone()) {
                continue;
            }
            let Some(element) = canonical.elements.get(&current) else {
                continue;
            };
            if let Some(span) = &element.source_span {
                return Some(Span::new(
                    span.file.clone(),
                    span.start.unwrap_or(0),
                    span.end.unwrap_or(0),
                ));
            }
            if let Some(owner) = &element.owner {
                frontier.push(owner.clone());
            }
            if let Some(owner) = &element.owning_relationship {
                frontier.push(owner.clone());
            }
        }

        None
    };
    let mut relationship_keys: HashSet<(RelationshipKind, String, String)> = graph
        .semantic
        .relationships
        .iter()
        .map(|relationship| {
            (
                relationship.kind,
                relationship.source.clone(),
                relationship.target.clone(),
            )
        })
        .collect();
    for relationship in canonical.semantic_relationships() {
        let Some(kind) = kind(&relationship.metaclass) else {
            continue;
        };
        let span = semantic_span(&relationship.id)
            .or_else(|| relationship.owner.as_deref().and_then(semantic_span))
            .or_else(|| relationship.sources.iter().find_map(|id| semantic_span(id)))
            .or_else(|| relationship.targets.iter().find_map(|id| semantic_span(id)));
        let Some(span) = span else {
            continue;
        };
        let owner = relationship
            .owner
            .as_deref()
            .map(semantic_id)
            .map(ElementId::new);
        for (index, source_id) in relationship.sources.iter().enumerate() {
            for (target_index, target_id) in relationship.targets.iter().enumerate() {
                let source = semantic_id(source_id);
                let target = semantic_id(target_id);
                let key = (kind, source.clone(), target.clone());
                if !relationship_keys.insert(key) {
                    continue;
                }
                let relation_id = ElementId::new(&relationship.id)
                    .child(&format!("canonical_{index}_{target_index}"));
                graph.semantic.relationships.push(SemanticRelationship {
                    id: relation_id,
                    metaclass: relationship.metaclass.clone(),
                    kind,
                    name: canonical
                        .elements
                        .get(&relationship.id)
                        .and_then(|element| element.name.clone()),
                    owner: owner.clone(),
                    source,
                    target,
                    span: span.clone(),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{line_col_to_byte_offset, line_starts};

    #[test]
    fn resolved_line_columns_are_converted_to_byte_offsets() {
        let source = "first\n\u{03a9} action;\nlast\n";
        let starts = line_starts(source);

        assert_eq!(starts, vec![0, 6, 17, 22]);
        assert_eq!(line_col_to_byte_offset(source, &starts, 1, 1), 0);
        assert_eq!(line_col_to_byte_offset(source, &starts, 2, 1), 6);
        assert_eq!(line_col_to_byte_offset(source, &starts, 2, 3), 8);
        assert_eq!(line_col_to_byte_offset(source, &starts, 3, 1), 17);
        assert_eq!(line_col_to_byte_offset(source, &starts, 9, 1), source.len());
    }
}
