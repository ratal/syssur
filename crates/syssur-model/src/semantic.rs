//! Uniform OMG SysML v2.0 Section 8.3 semantic graph.
//!
//! Stores every resolved user element indexed by its canonical `ElementId`
//! and exact OMG 8.3 metaclass name alongside typed binary relationships.
//! Forms the single future-proof source of truth for diagram export and
//! normative conformance checking (Strangler Fig migration from legacy
//! `DefinitionGraph` collections).

use crate::elements::RelationshipKind;
use crate::ids::{ElementId, Span};
use crate::SemanticGraphIndex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Resolved SysML v2.0 Section 8.3 model element.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SemanticElement {
    pub id: ElementId,
    pub metaclass: String,
    pub name: Option<String>,
    pub short_name: Option<String>,
    pub owner: Option<ElementId>,
    pub is_def: bool,
    pub doc: Option<String>,
    #[serde(default)]
    pub type_refs: Vec<ElementId>,
    #[serde(default)]
    pub specializes: Vec<ElementId>,
    #[serde(default)]
    pub subsets: Vec<ElementId>,
    #[serde(default)]
    pub redefines: Vec<ElementId>,
    #[serde(default)]
    pub references: Vec<ElementId>,
    pub span: Span,
}

/// Resolved binary SysML v2.0 Section 8.3 semantic relationship.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SemanticRelationship {
    pub id: ElementId,
    pub metaclass: String,
    pub kind: RelationshipKind,
    pub name: Option<String>,
    pub owner: Option<ElementId>,
    pub source: String,
    pub target: String,
    pub span: Span,
}

/// Uniform Section 8.3 semantic graph backing diagram export and conformance checks.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SemanticGraph {
    pub elements: BTreeMap<ElementId, SemanticElement>,
    pub relationships: Vec<SemanticRelationship>,
}

impl SemanticGraph {
    /// Builds immutable owner, metaclass, name, and relationship indexes.
    ///
    /// Rebuild the index after mutating the semantic graph.
    #[must_use]
    pub fn index(&self) -> SemanticGraphIndex<'_> {
        SemanticGraphIndex::new(self)
    }

    /// Returns `true` when the graph has no elements or relationships.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.elements.is_empty() && self.relationships.is_empty()
    }

    pub fn children_of(&self, owner: &ElementId) -> Vec<&SemanticElement> {
        self.elements
            .values()
            .filter(|e| e.owner.as_ref() == Some(owner))
            .collect()
    }

    pub fn elements_by_metaclass(&self, mc: &str) -> Vec<&SemanticElement> {
        self.elements
            .values()
            .filter(|e| e.metaclass == mc)
            .collect()
    }
}
