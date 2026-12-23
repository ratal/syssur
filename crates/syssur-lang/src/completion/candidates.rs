use super::{CompletionItem, CompletionKind};
use crate::stdlib_catalog::{stdlib_catalog, LibrarySymbol};
use std::collections::BTreeMap;
use syssur_model::{DefinitionGraph, ElementId, SysmlElementKind};

mod definitions;
mod features;
mod metadata;
mod namespaces;

pub(super) struct CandidateSources<'a> {
    pub(super) graph: &'a DefinitionGraph,
    pub(super) external_libs: &'a BTreeMap<String, Vec<LibrarySymbol>>,
    pub(super) include_stdlib: bool,
}

use super::context::cached_stdlib_symbols;

pub(super) fn push_candidate(
    out: &mut Vec<CompletionItem>,
    label: impl Into<String>,
    insert_text: impl Into<String>,
    kind: CompletionKind,
    detail: Option<String>,
    documentation: Option<String>,
    sort_rank: u8,
) {
    out.push(CompletionItem {
        label: label.into(),
        insert_text: insert_text.into(),
        kind,
        detail,
        documentation,
        sort_rank,
    });
}

pub(super) use definitions::{push_graph_definitions, push_stdlib_types};
pub(super) use features::push_feature_chain_members;
pub(super) use metadata::{push_import_candidates, push_metadata_candidates};
pub(super) use namespaces::push_namespace_members;
