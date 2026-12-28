mod edges;
mod filtered;
pub(crate) mod generic_nodes;
pub(crate) mod helpers;
mod relationships;
mod scope;
mod semantic_nodes;

use generic_nodes::{
    collect_instantiated_part_defs, expand_case_element_children, is_case_element_kind,
    push_generic_element_node, push_view_node,
};
pub use helpers::split_port_ref;
use helpers::{
    collect_layout_nodes_filtered, resolve_connection_endpoint, sysml_metaclass_for_generic,
    FilteredLayoutCollect, LayoutAccumulator,
};

use super::requirements::{
    push_requirement_node_recursive, resolve_trace_target_context, resolve_visible_requirement_path,
};
use super::sizing::{
    fit_generic_element_size, fit_labeled_box_size, fit_package_folder_size, fit_part_block_size,
    part_block_container_top_inset, PartBlockSizing, PACKAGE_CONTAINER_HEADER_H,
};
use super::NodeMeta;
use super::ViewScope;
use std::collections::{BTreeMap, BTreeSet};
use syssur_layout::{LayoutEdgeSpec, LayoutInput, LayoutNodeSpec, NodeShape};
use syssur_model::{
    DefinitionGraph, ElementId, FeatureOrigin, InstanceNode, InstancePath, RelationshipKind,
    SysmlElementKind, ViewFilter, ViewKind,
};

pub(crate) use edges::emit_semantic_relationship_edges;
use edges::emit_structural_extra_edges;
use filtered::{
    nest_occurrence_children, populate_filtered_structural_nodes, FilteredStructuralOpts,
};
pub(crate) use semantic_nodes::populate_semantic_fallback_nodes;
pub(crate) use semantic_nodes::populate_semantic_membership_compartments;

pub(super) fn build_structural_layout(
    graph: &DefinitionGraph,
    scope: &ViewScope,
    view_kind: ViewKind,
    filter: Option<&ViewFilter>,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) {
    let mut expanded_keys = BTreeSet::new();
    scope::populate_nodes(
        graph,
        scope,
        view_kind,
        filter,
        &mut expanded_keys,
        input,
        meta,
    );
    populate_semantic_fallback_nodes(graph, scope, view_kind, filter, input, meta);
    populate_semantic_membership_compartments(graph, input, meta);
    relationships::emit(
        graph,
        scope,
        view_kind,
        filter,
        &mut expanded_keys,
        input,
        meta,
    );
}
