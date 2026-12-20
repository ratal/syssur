use super::sizing::fit_action_box_size;
use super::structural::split_port_ref;
use super::NodeMeta;
use super::ViewScope;
use std::collections::BTreeMap;
use syssur_layout::{LayoutEdgeSpec, LayoutInput, LayoutNodeSpec, LayoutPortSpec, NodeShape};
use syssur_model::{
    ActionNode, ActionNodeKind, DefinitionGraph, ElementId, FeatureOrigin, InstancePath, PortUsage,
    RelationshipKind, ViewFilter,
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
            } else {
                let prefix = format!("{id}::");
                for act in graph.actions.values() {
                    if act.id.as_str().starts_with(&prefix) {
                        roots.push(act);
                    }
                }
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

    let mut state = ActionCollectState {
        visible_scopes: std::collections::BTreeSet::new(),
        path_by_scope_id: BTreeMap::new(),
        path_by_scope_name: BTreeMap::new(),
        path_by_name: BTreeMap::new(),
        input,
        meta,
    };
    for root in roots {
        collect_action_nodes_recursive(graph, root, None, &mut state);
    }
    let visible_scopes = state.visible_scopes;
    let path_by_scope_id = state.path_by_scope_id;
    let path_by_scope_name = state.path_by_scope_name;
    let path_by_name = state.path_by_name;
    let input = state.input;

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

    let resolve_endpoint = |raw_path: &str,
                            owner_scope: &ElementId,
                            nodes: &[LayoutNodeSpec]|
     -> Option<(InstancePath, Option<String>)> {
        let (part, port_opt) = split_port_ref(raw_path);
        if let Some(port_name) = port_opt {
            let node_path = path_by_scope_name
                .get(&(owner_scope.clone(), part.to_string()))
                .or_else(|| path_by_name.get(part))?;
            return Some((node_path.clone(), Some(port_name.to_string())));
        }
        let owner_path = path_by_scope_id.get(owner_scope);
        if let Some(child_path) = path_by_scope_name.get(&(owner_scope.clone(), part.to_string())) {
            if owner_path != Some(child_path) {
                return Some((child_path.clone(), None));
            }
        }
        if let Some(op) = owner_path {
            let has_owner_param = nodes
                .iter()
                .find(|n| &n.path == op)
                .is_some_and(|n| n.ports.iter().any(|p| p.name == part));
            if has_owner_param {
                return Some((op.clone(), Some(part.to_string())));
            }
        }
        path_by_name
            .get(part)
            .filter(|p| owner_path != Some(*p))
            .map(|p| (p.clone(), None))
    };

    for (idx, conn) in graph.connections.iter().enumerate() {
        if !matches!(
            conn.kind,
            RelationshipKind::Flow | RelationshipKind::SuccessionFlow | RelationshipKind::Binding
        ) || !visible_scopes.contains(&conn.owner_scope)
        {
            continue;
        }
        let src_ep = resolve_endpoint(&conn.source_path, &conn.owner_scope, &input.nodes);
        let dst_ep = resolve_endpoint(&conn.target_path, &conn.owner_scope, &input.nodes);
        if let (Some((src_node, src_port)), Some((dst_node, dst_port))) = (src_ep, dst_ep) {
            ensure_action_pin(
                &mut input.nodes,
                &src_node,
                src_port.as_deref(),
                true,
                &conn.span,
            );
            ensure_action_pin(
                &mut input.nodes,
                &dst_node,
                dst_port.as_deref(),
                false,
                &conn.span,
            );
            let label = if conn.kind == RelationshipKind::Binding {
                conn.name
                    .as_ref()
                    .map(|n| format!("{n} ="))
                    .or_else(|| Some("=".to_string()))
            } else {
                match (src_port.as_deref(), dst_port.as_deref()) {
                    (Some(sp), Some(tp)) => Some(format!("{sp} to {tp}")),
                    _ => conn.name.clone(),
                }
            };
            let suffix = if conn.kind == RelationshipKind::Binding {
                "bind"
            } else {
                "flow"
            };
            input.edges.push(LayoutEdgeSpec {
                id: format!("{}#{suffix}_{idx}", conn.id),
                source_node: src_node,
                source_port: src_port,
                target_node: dst_node,
                target_port: dst_port,
                kind: conn.kind,
                label,
                guard: None,
                span: conn.span.clone(),
            });
        }
    }
}

fn ensure_action_pin(
    nodes: &mut [LayoutNodeSpec],
    node_path: &InstancePath,
    port_name: Option<&str>,
    is_source: bool,
    span: &syssur_model::Span,
) {
    let Some(pname) = port_name else {
        return;
    };
    let Some(node) = nodes.iter_mut().find(|n| &n.path == node_path) else {
        return;
    };
    if node.ports.iter().any(|p| p.name == pname) {
        return;
    }
    let direction = if matches!(pname, "payload" | "receiver" | "sender") || !is_source {
        syssur_model::PortDirection::In
    } else {
        syssur_model::PortDirection::Out
    };
    node.ports.push(LayoutPortSpec {
        name: pname.to_string(),
        direction,
        is_conjugated: false,
        type_label: None,
        span: span.clone(),
    });
    if node.shape == NodeShape::ActionBox {
        let same_side = node
            .ports
            .iter()
            .filter(|p| p.direction == direction)
            .count();
        let min_h = 34.0 + same_side as f32 * 22.0;
        if node.height < min_h {
            node.height = min_h;
        }
    }
}

struct ActionCollectState<'a> {
    visible_scopes: std::collections::BTreeSet<ElementId>,
    path_by_scope_id: BTreeMap<ElementId, InstancePath>,
    path_by_scope_name: BTreeMap<(ElementId, String), InstancePath>,
    path_by_name: BTreeMap<String, InstancePath>,
    input: &'a mut LayoutInput,
    meta: &'a mut BTreeMap<String, NodeMeta>,
}

fn collect_action_nodes_recursive(
    graph: &DefinitionGraph,
    node: &ActionNode,
    parent: Option<&InstancePath>,
    state: &mut ActionCollectState<'_>,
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
    } else {
        let mut merged = Vec::new();
        if let Some(ref td) = node.type_def {
            if let Some(def) = graph.resolve_action(td) {
                for p in &def.params {
                    if !node.params.iter().any(|own| own.name == p.name) {
                        merged.push(p.clone());
                    }
                }
            }
        }
        merged.extend(node.params.iter().cloned());
        merged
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
        if !d.is_empty() && d != &node.name && !attrs.contains(d) {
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

    state.visible_scopes.insert(node.id.clone());
    state.path_by_scope_id.insert(node.id.clone(), path.clone());
    if let Some(owner_id) = parent.and_then(|p| p.0.last()) {
        state
            .path_by_scope_name
            .insert((owner_id.clone(), node.name.clone()), path.clone());
    } else {
        state
            .path_by_scope_name
            .insert((node.id.clone(), node.name.clone()), path.clone());
    }
    state.path_by_name.insert(node.name.clone(), path.clone());
    state.meta.insert(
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
    state.input.nodes.push(LayoutNodeSpec {
        path: path.clone(),
        parent: parent.cloned(),
        label: node.name.clone(),
        shape,
        width,
        height,
        header_height: if !node.children.is_empty() { 36.0 } else { 0.0 },
        ports,
        span: node.span.clone(),
    });

    for child in &node.children {
        collect_action_nodes_recursive(graph, child, Some(&path), state);
    }
}
