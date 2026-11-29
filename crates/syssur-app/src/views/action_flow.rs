use super::sizing::fit_action_box_size;
use super::structural::split_port_ref;
use super::ViewScope;
use crate::canvas::NodeMeta;
use std::collections::BTreeMap;
use syssur_layout::{LayoutEdgeSpec, LayoutInput, LayoutNodeSpec, LayoutPortSpec, NodeShape};
use syssur_model::{
    ActionNode, ActionNodeKind, DefinitionGraph, ElementId, FeatureOrigin, InstancePath,
    PortUsage, RelationshipKind, ViewFilter,
};

pub(super) fn build_action_flow_layout(
    graph: &DefinitionGraph,
    scope: &ViewScope,
    filter: Option<&ViewFilter>,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) {
    let mut roots: Vec<&ActionNode> = Vec::new();
    match scope {
        ViewScope::AdHocRoot(id) => {
            if let Some(a) = graph.resolve_action(id) {
                roots.push(a);
            }
        }
        ViewScope::SysmlView(_) => {
            for act in graph.actions.values() {
                if filter.is_none_or(|f| f.matches_element(&act.id)) {
                    roots.push(act);
                }
            }
        }
    }

    let mut visible_scopes: std::collections::BTreeSet<ElementId> =
        std::collections::BTreeSet::new();
    let mut path_by_scope_name: BTreeMap<(ElementId, String), InstancePath> = BTreeMap::new();
    let mut path_by_name: BTreeMap<String, InstancePath> = BTreeMap::new();
    for root in roots {
        collect_action_nodes_recursive(
            graph,
            root,
            None,
            &mut visible_scopes,
            &mut path_by_scope_name,
            &mut path_by_name,
            input,
            meta,
        );
    }

    for (idx, succ) in graph.successions.iter().enumerate() {
        if !visible_scopes.contains(&succ.owner_scope) {
            continue;
        }
        let src = path_by_scope_name
            .get(&(succ.owner_scope.clone(), succ.source.clone()))
            .or_else(|| path_by_name.get(&succ.source));
        let dst = path_by_scope_name
            .get(&(succ.owner_scope.clone(), succ.target.clone()))
            .or_else(|| path_by_name.get(&succ.target));
        if let (Some(src), Some(dst)) = (src, dst) {
            input.edges.push(LayoutEdgeSpec {
                id: format!("{}#{idx}", succ.id),
                source_node: src.clone(),
                source_port: None,
                target_node: dst.clone(),
                target_port: None,
                kind: RelationshipKind::Succession,
                label: None,
                guard: succ.guard.clone(),
                span: succ.span.clone(),
            });
        }
    }

    for (idx, conn) in graph.connections.iter().enumerate() {
        if !matches!(
            conn.kind,
            RelationshipKind::Flow | RelationshipKind::SuccessionFlow
        ) || !visible_scopes.contains(&conn.owner_scope)
        {
            continue;
        }
        let (src_part, src_port) = split_port_ref(&conn.source_path);
        let (dst_part, dst_port) = split_port_ref(&conn.target_path);
        let src = path_by_scope_name
            .get(&(conn.owner_scope.clone(), src_part.to_string()))
            .or_else(|| path_by_name.get(src_part));
        let dst = path_by_scope_name
            .get(&(conn.owner_scope.clone(), dst_part.to_string()))
            .or_else(|| path_by_name.get(dst_part));
        if let (Some(src), Some(dst)) = (src, dst) {
            let flow_label = match (src_port, dst_port) {
                (Some(sp), Some(tp)) => Some(format!("{sp} to {tp}")),
                _ => conn.name.clone(),
            };
            input.edges.push(LayoutEdgeSpec {
                id: format!("{}#flow_{idx}", conn.id),
                source_node: src.clone(),
                source_port: src_port.map(str::to_string),
                target_node: dst.clone(),
                target_port: dst_port.map(str::to_string),
                kind: conn.kind,
                label: flow_label,
                guard: None,
                span: conn.span.clone(),
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_action_nodes_recursive(
    graph: &DefinitionGraph,
    node: &ActionNode,
    parent: Option<&InstancePath>,
    visible_scopes: &mut std::collections::BTreeSet<ElementId>,
    path_by_scope_name: &mut BTreeMap<(ElementId, String), InstancePath>,
    path_by_name: &mut BTreeMap<String, InstancePath>,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) {
    let path = match parent {
        Some(p) => p.push(node.id.clone()),
        None => InstancePath::root(node.id.clone()),
    };
    let type_name = node.type_def.as_ref().map(|id| id.short_name().to_string());
    let stereotype = match (node.kind, node.is_def) {
        (ActionNodeKind::Action, true) => "«action def»".to_string(),
        (ActionNodeKind::Action, false) => "«action»".to_string(),
        (ActionNodeKind::Perform, _) => "«perform action»".to_string(),
        (ActionNodeKind::Accept, _) => "«accept action»".to_string(),
        (ActionNodeKind::Send, _) => "«send action»".to_string(),
        (ActionNodeKind::Assign, _) => "«assign»".to_string(),
        (ActionNodeKind::If, _) => "«if»".to_string(),
        (ActionNodeKind::WhileLoop, _) => "«while»".to_string(),
        (ActionNodeKind::ForLoop, _) => "«for»".to_string(),
        _ => format!("«{:?}»", node.kind),
    };
    let is_action_box = matches!(
        node.kind,
        ActionNodeKind::Action
            | ActionNodeKind::Perform
            | ActionNodeKind::Accept
            | ActionNodeKind::Send
            | ActionNodeKind::Assign
            | ActionNodeKind::If
            | ActionNodeKind::WhileLoop
            | ActionNodeKind::ForLoop
    );
    let effective_params: Vec<PortUsage> = if !is_action_box {
        Vec::new()
    } else if !node.params.is_empty() {
        node.params.clone()
    } else if let Some(ref td) = node.type_def {
        graph
            .resolve_action(td)
            .map(|def| def.params.clone())
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let ports: Vec<LayoutPortSpec> = effective_params
        .iter()
        .map(|p| LayoutPortSpec {
            name: p.name.clone(),
            direction: p.direction.effective_direction(p.is_conjugated),
            is_conjugated: p.is_conjugated,
            type_label: p.port_def.as_ref().map(|d| d.short_name().to_string()),
            span: p.span.clone(),
        })
        .collect();

    let mut attrs = Vec::new();
    if let Some(ref d) = node.detail {
        if d != &node.name {
            attrs.push(d.clone());
        }
    }
    if let Some(ref r) = node.return_param {
        attrs.push(format!("return {r}"));
    }

    let (shape, width, height) = match node.kind {
        ActionNodeKind::Action
        | ActionNodeKind::Perform
        | ActionNodeKind::Accept
        | ActionNodeKind::Send
        | ActionNodeKind::Assign
        | ActionNodeKind::If
        | ActionNodeKind::WhileLoop
        | ActionNodeKind::ForLoop => {
            let (mut w, mut h) = fit_action_box_size(
                &node.name,
                type_name.as_deref(),
                &stereotype,
                &ports,
                !node.children.is_empty(),
            );
            if !attrs.is_empty() && node.children.is_empty() {
                let attr_w = attrs
                    .iter()
                    .map(|a| a.chars().count() as f32 * 6.8 + 20.0)
                    .fold(0.0f32, f32::max);
                w = w.max(attr_w).min(420.0);
                h = h.max(46.0 + attrs.len() as f32 * 14.5 + 8.0);
            }
            (NodeShape::ActionBox, w, h)
        }
        ActionNodeKind::Start => (NodeShape::StartCircle, 26.0, 26.0),
        ActionNodeKind::Done => (NodeShape::DoneBullseye, 28.0, 28.0),
        ActionNodeKind::Fork | ActionNodeKind::Join => (NodeShape::ForkJoinBar, 140.0, 14.0),
        ActionNodeKind::Decide => (NodeShape::DecideDiamond, 34.0, 34.0),
        ActionNodeKind::Merge => (NodeShape::MergeDiamond, 34.0, 34.0),
        ActionNodeKind::Terminate => (NodeShape::TerminateCross, 28.0, 28.0),
    };

    visible_scopes.insert(node.id.clone());
    if let Some(owner_id) = parent.and_then(|p| p.0.last()) {
        path_by_scope_name.insert((owner_id.clone(), node.name.clone()), path.clone());
    } else {
        path_by_scope_name.insert((node.id.clone(), node.name.clone()), path.clone());
    }
    path_by_name.insert(node.name.clone(), path.clone());
    meta.insert(
        path.canonical_key(),
        NodeMeta {
            is_def: node.is_def,
            type_name,
            type_def: node.type_def.clone().or_else(|| Some(node.id.clone())),
            specializes: None,
            multiplicity: None,
            source_file: node.span.file.clone(),
            origin: FeatureOrigin::Owned,
            attributes: attrs,
            short_id: None,
            doc: node.doc.clone(),
            stereotype,
            badges: Vec::new(),
        },
    );
    input.nodes.push(LayoutNodeSpec {
        path: path.clone(),
        parent: parent.cloned(),
        label: node.name.clone(),
        shape,
        width,
        height,
        header_height: 0.0,
        ports,
        span: node.span.clone(),
    });

    for child in &node.children {
        collect_action_nodes_recursive(
            graph,
            child,
            Some(&path),
            visible_scopes,
            path_by_scope_name,
            path_by_name,
            input,
            meta,
        );
    }
}
