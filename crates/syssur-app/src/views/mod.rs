mod action_flow;
mod requirements;
mod sequence;
pub(crate) mod sizing;
mod state_machine;
mod structural;
#[cfg(test)]
mod tests;

pub(crate) use structural::split_port_ref;

use crate::canvas::NodeMeta;
use std::collections::BTreeMap;
use syssur_layout::{LayoutDirection, LayoutInput};
use syssur_model::{DefinitionGraph, ElementId, ViewFilter, ViewKind};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ViewScope {
    SysmlView(ElementId),
    AdHocRoot(ElementId),
}

pub(crate) fn default_direction_for_view(kind: ViewKind) -> LayoutDirection {
    match kind {
        ViewKind::General | ViewKind::ActionFlow | ViewKind::StateTransition => {
            LayoutDirection::TopToBottom
        }
        ViewKind::Interconnection | ViewKind::Sequence => LayoutDirection::LeftToRight,
    }
}

pub(crate) fn build_layout_input_for_view(
    graph: &DefinitionGraph,
    scope: &ViewScope,
    view_kind: ViewKind,
    direction: LayoutDirection,
) -> (LayoutInput, BTreeMap<String, NodeMeta>) {
    let filter = match scope {
        ViewScope::SysmlView(vid) => graph.views.get(vid).map(|v| ViewFilter {
            expose_patterns: v.expose_patterns.clone(),
            element_filters: v.element_filters.clone(),
            include_relationships: v.include_relationships.clone(),
        }),
        ViewScope::AdHocRoot(_) => None,
    };

    let mut input = LayoutInput {
        direction,
        target_aspect_ratio: 0.0,
        nodes: Vec::new(),
        edges: Vec::new(),
    };
    let mut meta = BTreeMap::new();

    match view_kind {
        ViewKind::ActionFlow => {
            action_flow::build_action_flow_layout(graph, scope, filter.as_ref(), &mut input, &mut meta);
        }
        ViewKind::StateTransition => {
            state_machine::build_state_transition_layout(graph, scope, filter.as_ref(), &mut input, &mut meta);
        }
        ViewKind::Sequence => {
            sequence::build_sequence_layout(graph, scope, filter.as_ref(), &mut input, &mut meta);
        }
        ViewKind::General | ViewKind::Interconnection => {
            structural::build_structural_layout(
                graph,
                scope,
                view_kind,
                filter.as_ref(),
                &mut input,
                &mut meta,
            );
        }
    }

    (input, meta)
}
