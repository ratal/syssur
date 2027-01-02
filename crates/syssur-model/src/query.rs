//! Immutable lookup indexes for graph snapshots.
//!
//! [`DefinitionGraph`] and [`SemanticGraph`] are mutable, serialized projections. Keeping
//! derived indexes outside them avoids stale caches when callers build or transform a graph.
//! Build one index after mutation, then reuse it for every query made from that snapshot.
#![warn(missing_docs)]

use crate::elements::{
    ActionNode, AttributeUsage, PartDef, PartUsage, PortDef, PortUsage, RequirementNode,
    SequenceNode, StateNode,
};
use crate::graph::{
    collect_attributes_recursive, collect_parts_recursive, collect_ports_recursive,
    DefinitionGraph, DefinitionResolver,
};
use crate::ids::ElementId;
use crate::semantic::{SemanticElement, SemanticGraph, SemanticRelationship};
use crate::RelationshipKind;
use crate::SysmlElementKind;
use std::collections::{btree_map::Entry, BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct UniqueIdIndex {
    entries: BTreeMap<String, Option<ElementId>>,
}

impl UniqueIdIndex {
    fn insert(&mut self, name: impl Into<String>, id: &ElementId) {
        let name = name.into();
        if name.is_empty() {
            return;
        }
        match self.entries.entry(name) {
            Entry::Vacant(entry) => {
                entry.insert(Some(id.clone()));
            }
            Entry::Occupied(mut entry) => {
                if entry.get().as_ref().is_some_and(|existing| existing != id) {
                    entry.insert(None);
                }
            }
        }
    }

    fn get(&self, name: &str) -> Option<&ElementId> {
        self.entries.get(name).and_then(Option::as_ref)
    }
}

fn index_names<T>(entries: &BTreeMap<ElementId, T>, name: impl Fn(&T) -> &str) -> UniqueIdIndex {
    let mut index = UniqueIdIndex::default();
    for (id, value) in entries {
        index.insert(name(value), id);
        index.insert(id.short_name(), id);
    }
    index
}

/// Indexes a semantic graph by owner, metaclass, name, and relationship end.
///
/// The index borrows one graph snapshot, returns borrowed result slices, and cannot be paired
/// with a different graph. It is not serialized and is rebuilt after graph mutation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemanticGraphIndex<'a> {
    elements_by_owner: BTreeMap<ElementId, Vec<&'a SemanticElement>>,
    elements_by_metaclass: BTreeMap<String, Vec<&'a SemanticElement>>,
    elements_by_name: BTreeMap<String, Vec<&'a SemanticElement>>,
    relationships_by_owner: BTreeMap<ElementId, Vec<(usize, &'a SemanticRelationship)>>,
    relationships_by_source: BTreeMap<String, Vec<(usize, &'a SemanticRelationship)>>,
    relationships_by_target: BTreeMap<String, Vec<(usize, &'a SemanticRelationship)>>,
    relationships_by_metaclass: BTreeMap<String, Vec<(usize, &'a SemanticRelationship)>>,
    relationships_by_kind: BTreeMap<RelationshipKind, Vec<(usize, &'a SemanticRelationship)>>,
    relationships_by_file: BTreeMap<String, Vec<(usize, &'a SemanticRelationship)>>,
}

impl<'a> SemanticGraphIndex<'a> {
    /// Builds all semantic indexes in one pass over the graph.
    #[must_use]
    pub fn new(graph: &'a SemanticGraph) -> Self {
        let mut index = Self {
            elements_by_owner: BTreeMap::new(),
            elements_by_metaclass: BTreeMap::new(),
            elements_by_name: BTreeMap::new(),
            relationships_by_owner: BTreeMap::new(),
            relationships_by_source: BTreeMap::new(),
            relationships_by_target: BTreeMap::new(),
            relationships_by_metaclass: BTreeMap::new(),
            relationships_by_kind: BTreeMap::new(),
            relationships_by_file: BTreeMap::new(),
        };
        for element in graph.elements.values() {
            if let Some(owner) = &element.owner {
                index
                    .elements_by_owner
                    .entry(owner.clone())
                    .or_default()
                    .push(element);
            }
            index
                .elements_by_metaclass
                .entry(element.metaclass.clone())
                .or_default()
                .push(element);
            if let Some(name) = &element.name {
                push_unique(&mut index.elements_by_name, name.clone(), element);
            }
            if let Some(short_name) = &element.short_name {
                push_unique(&mut index.elements_by_name, short_name.clone(), element);
            }
        }

        for (position, relationship) in graph.relationships.iter().enumerate() {
            if let Some(owner) = &relationship.owner {
                index
                    .relationships_by_owner
                    .entry(owner.clone())
                    .or_default()
                    .push((position, relationship));
            }
            index
                .relationships_by_source
                .entry(relationship.source.clone())
                .or_default()
                .push((position, relationship));
            index
                .relationships_by_target
                .entry(relationship.target.clone())
                .or_default()
                .push((position, relationship));
            index
                .relationships_by_metaclass
                .entry(relationship.metaclass.clone())
                .or_default()
                .push((position, relationship));
            index
                .relationships_by_kind
                .entry(relationship.kind)
                .or_default()
                .push((position, relationship));
            index
                .relationships_by_file
                .entry(relationship.span.file.clone())
                .or_default()
                .push((position, relationship));
        }
        index
    }

    /// Elements directly owned by `owner`, in canonical ID order.
    #[must_use]
    pub fn children_of(&self, owner: &ElementId) -> &[&'a SemanticElement] {
        self.elements_by_owner.get(owner).map_or(&[], Vec::as_slice)
    }

    /// Elements with the exact OMG `metaclass`, in canonical ID order.
    #[must_use]
    pub fn elements_by_metaclass(&self, metaclass: &str) -> &[&'a SemanticElement] {
        self.elements_by_metaclass
            .get(metaclass)
            .map_or(&[], Vec::as_slice)
    }

    /// Elements sharing a declared or qualified short name, in canonical ID order.
    #[must_use]
    pub fn elements_by_name(&self, name: &str) -> &[&'a SemanticElement] {
        self.elements_by_name.get(name).map_or(&[], Vec::as_slice)
    }

    /// Relationships directly owned by `owner`, paired with original positions.
    #[must_use]
    pub fn relationships_by_owner(
        &self,
        owner: &ElementId,
    ) -> &[(usize, &'a SemanticRelationship)] {
        self.relationships_by_owner
            .get(owner)
            .map_or(&[], Vec::as_slice)
    }

    /// Relationships with source `source`, paired with original positions.
    #[must_use]
    pub fn relationships_by_source(&self, source: &str) -> &[(usize, &'a SemanticRelationship)] {
        self.relationships_by_source
            .get(source)
            .map_or(&[], Vec::as_slice)
    }

    /// Relationships with target `target`, paired with original positions.
    #[must_use]
    pub fn relationships_by_target(&self, target: &str) -> &[(usize, &'a SemanticRelationship)] {
        self.relationships_by_target
            .get(target)
            .map_or(&[], Vec::as_slice)
    }

    /// Relationships with exact OMG `metaclass`, paired with original positions.
    #[must_use]
    pub fn relationships_by_metaclass(
        &self,
        metaclass: &str,
    ) -> &[(usize, &'a SemanticRelationship)] {
        self.relationships_by_metaclass
            .get(metaclass)
            .map_or(&[], Vec::as_slice)
    }

    /// Relationships with `kind`, paired with original positions.
    #[must_use]
    pub fn relationships_by_kind(
        &self,
        kind: RelationshipKind,
    ) -> &[(usize, &'a SemanticRelationship)] {
        self.relationships_by_kind
            .get(&kind)
            .map_or(&[], Vec::as_slice)
    }

    /// Relationships attributed to `file`, paired with original positions.
    #[must_use]
    pub fn relationships_by_file(&self, file: &str) -> &[(usize, &'a SemanticRelationship)] {
        self.relationships_by_file
            .get(file)
            .map_or(&[], Vec::as_slice)
    }
}

fn push_unique<'a>(
    map: &mut BTreeMap<String, Vec<&'a SemanticElement>>,
    key: String,
    element: &'a SemanticElement,
) {
    let entries = map.entry(key).or_default();
    if entries.last().is_some_and(|last| last.id == element.id) {
        return;
    }
    if !entries.iter().any(|existing| existing.id == element.id) {
        entries.push(element);
    }
}

/// Indexes exact and short-name lookup for a [`DefinitionGraph`].
///
/// Short-name ambiguity is represented explicitly: an ambiguous name returns `None`, as
/// do the existing linear `DefinitionGraph::resolve_*` methods.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DefinitionGraphIndex {
    aliases_by_id: BTreeMap<ElementId, ElementId>,
    aliases_by_name: UniqueIdIndex,
    part_defs_by_name: UniqueIdIndex,
    port_defs_by_name: UniqueIdIndex,
    actions_by_name: UniqueIdIndex,
    states_by_name: UniqueIdIndex,
    sequences_by_name: UniqueIdIndex,
    requirements_by_name: UniqueIdIndex,
}

impl DefinitionGraphIndex {
    /// Builds an immutable query index from `graph`.
    #[must_use]
    pub fn new(graph: &DefinitionGraph) -> Self {
        let mut aliases_by_name = UniqueIdIndex::default();
        let mut aliases_by_id = BTreeMap::new();
        for (id, element) in &graph.generic_elements {
            if element.kind != SysmlElementKind::Alias {
                continue;
            }
            let Some(target) = &element.type_ref else {
                continue;
            };
            aliases_by_id.insert(id.clone(), target.clone());
            // Preserve ambiguity by indexing alias *identities*, then dereference the
            // uniquely selected alias to its target during resolution.
            aliases_by_name.insert(&element.name, id);
            aliases_by_name.insert(id.short_name(), id);
        }

        Self {
            aliases_by_id,
            aliases_by_name,
            part_defs_by_name: index_names(&graph.part_defs, |value| &value.name),
            port_defs_by_name: index_names(&graph.port_defs, |value| &value.name),
            actions_by_name: index_names(&graph.actions, |value| &value.name),
            states_by_name: index_names(&graph.states, |value| &value.name),
            sequences_by_name: index_names(&graph.sequences, |value| &value.name),
            requirements_by_name: index_names(&graph.requirements, |value| &value.name),
        }
    }

    /// Follows alias chains with cycle detection, matching the compatibility resolver.
    #[must_use]
    pub fn resolve_alias(&self, target: &ElementId) -> ElementId {
        let mut current = target.clone();
        let mut visited = BTreeSet::new();
        while visited.insert(current.clone()) {
            let next = self.aliases_by_id.get(&current).cloned().or_else(|| {
                self.aliases_by_name
                    .get(current.short_name())
                    .and_then(|alias_id| self.aliases_by_id.get(alias_id))
                    .cloned()
            });
            match next {
                Some(next) if next != current => current = next,
                _ => break,
            }
        }
        current
    }

    /// Resolves a part definition exactly, through a unique alias, or by unique short name.
    #[must_use]
    pub fn resolve_part_def<'a>(
        &self,
        graph: &'a DefinitionGraph,
        target: &ElementId,
    ) -> Option<&'a PartDef> {
        resolve_indexed(
            &graph.part_defs,
            &self.part_defs_by_name,
            self.resolve_alias(target),
        )
    }

    /// Resolves a port definition exactly, through a unique alias, or by unique short name.
    #[must_use]
    pub fn resolve_port_def<'a>(
        &self,
        graph: &'a DefinitionGraph,
        target: &ElementId,
    ) -> Option<&'a PortDef> {
        resolve_indexed(
            &graph.port_defs,
            &self.port_defs_by_name,
            self.resolve_alias(target),
        )
    }

    /// Resolves an action exactly, through a unique alias, or by unique short name.
    #[must_use]
    pub fn resolve_action<'a>(
        &self,
        graph: &'a DefinitionGraph,
        target: &ElementId,
    ) -> Option<&'a ActionNode> {
        resolve_indexed(
            &graph.actions,
            &self.actions_by_name,
            self.resolve_alias(target),
        )
    }

    /// Resolves a state exactly, through a unique alias, or by unique short name.
    #[must_use]
    pub fn resolve_state<'a>(
        &self,
        graph: &'a DefinitionGraph,
        target: &ElementId,
    ) -> Option<&'a StateNode> {
        resolve_indexed(
            &graph.states,
            &self.states_by_name,
            self.resolve_alias(target),
        )
    }

    /// Resolves a sequence exactly, through a unique alias, or by unique short name.
    #[must_use]
    pub fn resolve_sequence<'a>(
        &self,
        graph: &'a DefinitionGraph,
        target: &ElementId,
    ) -> Option<&'a SequenceNode> {
        resolve_indexed(
            &graph.sequences,
            &self.sequences_by_name,
            self.resolve_alias(target),
        )
    }

    /// Resolves a requirement exactly, through a unique alias, or by unique short name.
    #[must_use]
    pub fn resolve_requirement<'a>(
        &self,
        graph: &'a DefinitionGraph,
        target: &ElementId,
    ) -> Option<&'a RequirementNode> {
        resolve_indexed(
            &graph.requirements,
            &self.requirements_by_name,
            self.resolve_alias(target),
        )
    }
}

fn resolve_indexed<'a, T>(
    entries: &'a BTreeMap<ElementId, T>,
    names: &UniqueIdIndex,
    resolved: ElementId,
) -> Option<&'a T> {
    entries.get(&resolved).or_else(|| {
        names
            .get(resolved.short_name())
            .and_then(|id| entries.get(id))
    })
}

/// A paired graph and index that cannot accidentally use two different snapshots.
///
/// Build it after all graph mutation, then reuse it for a complete rendering, analysis, or
/// command-planning operation.
#[derive(Clone, Debug)]
pub struct IndexedDefinitionGraph<'a> {
    graph: &'a DefinitionGraph,
    index: DefinitionGraphIndex,
}

impl<'a> IndexedDefinitionGraph<'a> {
    /// Pairs `graph` with a freshly built immutable index.
    #[must_use]
    pub fn new(graph: &'a DefinitionGraph) -> Self {
        Self {
            graph,
            index: DefinitionGraphIndex::new(graph),
        }
    }

    /// The underlying mutable-format graph snapshot.
    #[must_use]
    pub fn graph(&self) -> &'a DefinitionGraph {
        self.graph
    }

    /// The immutable semantic and legacy name index.
    #[must_use]
    pub fn index(&self) -> &DefinitionGraphIndex {
        &self.index
    }

    /// See [`DefinitionGraphIndex::resolve_alias`].
    #[must_use]
    pub fn resolve_alias(&self, target: &ElementId) -> ElementId {
        self.index.resolve_alias(target)
    }

    /// See [`DefinitionGraphIndex::resolve_part_def`].
    #[must_use]
    pub fn resolve_part_def(&self, target: &ElementId) -> Option<&'a PartDef> {
        self.index.resolve_part_def(self.graph, target)
    }

    /// See [`DefinitionGraphIndex::resolve_port_def`].
    #[must_use]
    pub fn resolve_port_def(&self, target: &ElementId) -> Option<&'a PortDef> {
        self.index.resolve_port_def(self.graph, target)
    }

    /// See [`DefinitionGraphIndex::resolve_action`].
    #[must_use]
    pub fn resolve_action(&self, target: &ElementId) -> Option<&'a ActionNode> {
        self.index.resolve_action(self.graph, target)
    }

    /// See [`DefinitionGraphIndex::resolve_state`].
    #[must_use]
    pub fn resolve_state(&self, target: &ElementId) -> Option<&'a StateNode> {
        self.index.resolve_state(self.graph, target)
    }

    /// See [`DefinitionGraphIndex::resolve_sequence`].
    #[must_use]
    pub fn resolve_sequence(&self, target: &ElementId) -> Option<&'a SequenceNode> {
        self.index.resolve_sequence(self.graph, target)
    }

    /// See [`DefinitionGraphIndex::resolve_requirement`].
    #[must_use]
    pub fn resolve_requirement(&self, target: &ElementId) -> Option<&'a RequirementNode> {
        self.index.resolve_requirement(self.graph, target)
    }

    /// Collects effective inherited parts using indexed resolution.
    #[must_use]
    pub fn effective_parts_for_def(&self, def_id: &ElementId) -> Vec<PartUsage> {
        collect_parts_recursive(self, def_id, &mut BTreeSet::new())
    }

    /// Collects effective inherited attributes using indexed resolution.
    #[must_use]
    pub fn effective_attributes_for_def(&self, def_id: &ElementId) -> Vec<AttributeUsage> {
        collect_attributes_recursive(self, def_id, &mut BTreeSet::new())
    }

    /// Collects effective inherited ports using indexed resolution.
    #[must_use]
    pub fn effective_ports_for_def(&self, def_id: &ElementId) -> Vec<PortUsage> {
        collect_ports_recursive(self, def_id, &mut BTreeSet::new())
    }
}

impl DefinitionResolver for IndexedDefinitionGraph<'_> {
    fn resolve_part_def(&self, target: &ElementId) -> Option<&PartDef> {
        IndexedDefinitionGraph::resolve_part_def(self, target)
    }

    fn resolve_port_def(&self, target: &ElementId) -> Option<&PortDef> {
        IndexedDefinitionGraph::resolve_port_def(self, target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PartDef, PortDef, Span};

    fn part(id: &str, name: &str) -> PartDef {
        PartDef {
            id: ElementId::new(id),
            name: name.to_string(),
            specializes: Vec::new(),
            ports: Vec::new(),
            parts: Vec::new(),
            attributes: Vec::new(),
            attribute_usages: Vec::new(),
            owned_features: Vec::new(),
            doc: None,
            span: Span::new("model.sysml", 0, 1),
        }
    }

    #[test]
    fn definition_index_matches_linear_resolution() {
        let mut graph = DefinitionGraph::default();
        graph
            .part_defs
            .insert(ElementId::new("A::Widget"), part("A::Widget", "Widget"));
        graph
            .part_defs
            .insert(ElementId::new("B::Sensor"), part("B::Sensor", "Sensor"));
        graph
            .part_defs
            .insert(ElementId::new("C::Sensor"), part("C::Sensor", "Sensor"));
        graph.port_defs.insert(
            ElementId::new("A::Power"),
            PortDef {
                id: ElementId::new("A::Power"),
                name: "Power".to_string(),
                specializes: Vec::new(),
                direction: crate::PortDirection::InOut,
                item_type: None,
                features: Vec::new(),
                nested_ports: Vec::new(),
                doc: None,
                span: Span::default(),
            },
        );
        graph.generic_elements.insert(
            ElementId::new("A::Alias"),
            crate::SysmlElement {
                id: ElementId::new("A::Alias"),
                name: "Alias".to_string(),
                kind: SysmlElementKind::Alias,
                is_def: false,
                short_id: None,
                type_ref: Some(ElementId::new("A::Widget")),
                specializes: Vec::new(),
                doc: None,
                is_anonymous: false,
                annotated_elements: Vec::new(),
                locale: None,
                language: None,
                custom_keyword: None,
                custom_keywords: Vec::new(),
                members: Vec::new(),
                result_expr: None,
                span: Span::default(),
            },
        );
        graph.generic_elements.insert(
            ElementId::new("B::OtherAlias"),
            crate::SysmlElement {
                id: ElementId::new("B::OtherAlias"),
                name: "Alias".to_string(),
                kind: SysmlElementKind::Alias,
                is_def: false,
                short_id: None,
                type_ref: Some(ElementId::new("A::Widget")),
                specializes: Vec::new(),
                doc: None,
                is_anonymous: false,
                annotated_elements: Vec::new(),
                locale: None,
                language: None,
                custom_keyword: None,
                custom_keywords: Vec::new(),
                members: Vec::new(),
                result_expr: None,
                span: Span::default(),
            },
        );
        let indexed = graph.indexed();
        for id in [
            "A::Widget",
            "Widget",
            "A::Alias",
            "B::OtherAlias",
            "Alias",
            "Sensor",
            "Missing",
        ] {
            let target = ElementId::new(id);
            assert_eq!(
                indexed.resolve_part_def(&target).map(|value| &value.id),
                graph.resolve_part_def(&target).map(|value| &value.id),
                "{id}"
            );
        }
        assert!(indexed.resolve_part_def(&ElementId::new("Alias")).is_none());
        assert!(indexed
            .resolve_part_def(&ElementId::new("Sensor"))
            .is_none());
        assert_eq!(
            indexed
                .resolve_port_def(&ElementId::new("Power"))
                .unwrap()
                .id,
            ElementId::new("A::Power")
        );
    }

    #[test]
    fn semantic_index_matches_linear_filters() {
        let mut graph = SemanticGraph::default();
        for (id, owner, metaclass, name) in [
            ("Pkg::a", Some("Pkg"), "PartUsage", "a"),
            ("Pkg::b", Some("Pkg"), "PartUsage", "b"),
            ("Other::c", Some("Other"), "RequirementUsage", "c"),
        ] {
            graph.elements.insert(
                ElementId::new(id),
                SemanticElement {
                    id: ElementId::new(id),
                    metaclass: metaclass.to_string(),
                    name: Some(name.to_string()),
                    short_name: Some(name.to_string()),
                    owner: owner.map(ElementId::new),
                    is_def: false,
                    doc: None,
                    type_refs: Vec::new(),
                    specializes: Vec::new(),
                    subsets: Vec::new(),
                    redefines: Vec::new(),
                    references: Vec::new(),
                    span: Span::new("model.sysml", 0, 1),
                },
            );
        }
        graph.relationships.push(SemanticRelationship {
            id: ElementId::new("rel::one"),
            metaclass: "FeatureTyping".to_string(),
            kind: RelationshipKind::FeatureTyping,
            name: None,
            owner: Some(ElementId::new("Pkg")),
            source: "Pkg::a".to_string(),
            target: "A::Type".to_string(),
            span: Span::new("model.sysml", 2, 3),
        });
        graph.relationships.push(SemanticRelationship {
            id: ElementId::new("rel::two"),
            metaclass: "Satisfy".to_string(),
            kind: RelationshipKind::Satisfy,
            name: None,
            owner: Some(ElementId::new("Other")),
            source: "Other::c".to_string(),
            target: "Pkg::b".to_string(),
            span: Span::new("model.sysml", 4, 5),
        });

        let index = graph.index();
        let owner = ElementId::new("Pkg");
        let indexed_children = index.children_of(&owner);
        let linear_children = graph.children_of(&owner);
        assert_eq!(
            indexed_children
                .iter()
                .map(|element| &element.id)
                .collect::<Vec<_>>(),
            linear_children
                .iter()
                .map(|element| &element.id)
                .collect::<Vec<_>>()
        );
        assert_eq!(
            index
                .elements_by_metaclass("PartUsage")
                .iter()
                .copied()
                .map(|element| element.id.as_str())
                .collect::<Vec<_>>(),
            ["Pkg::a", "Pkg::b"]
        );
        assert_eq!(
            index
                .relationships_by_source("Pkg::a")
                .iter()
                .map(|(position, _)| *position)
                .collect::<Vec<_>>(),
            [0]
        );
        assert_eq!(
            index
                .relationships_by_target("Pkg::b")
                .iter()
                .map(|(position, _)| *position)
                .collect::<Vec<_>>(),
            [1]
        );
        assert_eq!(
            index
                .relationships_by_owner(&ElementId::new("Other"))
                .iter()
                .map(|(position, _)| *position)
                .collect::<Vec<_>>(),
            [1]
        );
        assert_eq!(
            index
                .relationships_by_kind(RelationshipKind::Satisfy)
                .iter()
                .map(|(position, _)| *position)
                .collect::<Vec<_>>(),
            [1]
        );
        assert_eq!(index.relationships_by_file("model.sysml").len(), 2);
    }
}
