use super::sizing::fit_action_box_size;
use super::structural::split_port_ref;
use super::NodeMeta;
use super::ViewScope;
use std::collections::BTreeMap;
use syssur_layout::{LayoutEdgeSpec, LayoutInput, LayoutNodeSpec, LayoutPortSpec, NodeShape};
use syssur_model::{
    ActionNode, ActionNodeKind, DefinitionGraph, ElementId, FeatureOrigin, InstancePath, PortUsage,
    RelationshipKind, ViewFilter, ViewKind,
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
        ViewScope::Workspace => {
            for act in graph.actions.values() {
                if act.span.file.starts_with("<stdlib>")
                    || filter.is_some_and(|f| !f.matches_element(&act.id))
                {
                    continue;
                }
                let mut cur = act.id.as_str();
                let mut has_parent = false;
                while let Some((anc, _)) = cur.rsplit_once("::") {
                    if graph.actions.contains_key(&ElementId::new(anc)) {
                        has_parent = true;
                        break;
                    }
                    cur = anc;
                }
                if !has_parent {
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
        let start_idx = state.input.nodes.len();
        collect_action_nodes_recursive(graph, root, None, &mut state);
        apply_swimlane_partitions(graph, root, start_idx, &mut state);
    }
    let visible_scopes = state.visible_scopes;
    let path_by_scope_id = state.path_by_scope_id;
    let path_by_scope_name = state.path_by_scope_name;
    let path_by_name = state.path_by_name;
    let input = state.input;
    let collected_meta = state.meta;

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
                end_labels: None,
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
                end_labels: conn.end_labels.clone(),
                span: conn.span.clone(),
            });
        }
    }
    super::structural::populate_semantic_fallback_nodes(
        graph,
        scope,
        ViewKind::ActionFlow,
        filter,
        input,
        collected_meta,
    );
    super::structural::populate_semantic_membership_compartments(graph, input, collected_meta);
    super::structural::emit_semantic_relationship_edges(graph, filter, input);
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
            icon_uri: None,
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

fn parse_perform_feature_line(line: &str) -> Option<(String, Option<String>)> {
    let rest = line.trim().strip_prefix("perform ")?.trim();
    let rest = rest.strip_prefix("action ").unwrap_or(rest).trim();
    let (lhs, rhs) = match rest.split_once(':') {
        Some((l, r)) => (
            l.trim(),
            Some(r.trim().trim_end_matches(';').trim().to_string()),
        ),
        None => (rest.trim_end_matches(';').trim(), None),
    };
    let name = lhs.split_whitespace().next()?.to_string();
    if name.is_empty() {
        None
    } else {
        Some((name, rhs.filter(|s| !s.is_empty())))
    }
}

fn index_owned_performs(
    owner_id: &ElementId,
    owned_features: &[String],
    out: &mut BTreeMap<String, (ElementId, String)>,
) {
    let lane_label = owner_id.short_name().to_string();
    for feat in owned_features {
        if let Some((name, ty_opt)) = parse_perform_feature_line(feat) {
            out.entry(name)
                .or_insert_with(|| (owner_id.clone(), lane_label.clone()));
            if let Some(ty) = ty_opt {
                let short = ty.rsplit("::").next().unwrap_or(&ty).to_string();
                out.entry(short)
                    .or_insert_with(|| (owner_id.clone(), lane_label.clone()));
            }
        }
    }
}

/// Groups direct child actions of `root` into swimlane partition containers when 2+ distinct
/// owning parts perform those actions via `perform action` declarations (Table 15 partitions).
fn apply_swimlane_partitions(
    graph: &DefinitionGraph,
    root: &ActionNode,
    start_idx: usize,
    state: &mut ActionCollectState<'_>,
) {
    let mut part_by_action: BTreeMap<String, (ElementId, String)> = BTreeMap::new();
    for pd in graph.part_defs.values() {
        index_owned_performs(&pd.id, &pd.owned_features, &mut part_by_action);
    }
    for pu in graph.top_level_parts.values() {
        index_owned_performs(&pu.id, &pu.owned_features, &mut part_by_action);
        for sp in &pu.nested_parts {
            index_owned_performs(&sp.id, &sp.owned_features, &mut part_by_action);
        }
    }
    for act in graph.actions.values() {
        if act.kind != ActionNodeKind::Perform {
            continue;
        }
        let Some((owner_raw, _)) = act.id.as_str().rsplit_once("::") else {
            continue;
        };
        let owner_id = ElementId::new(owner_raw);
        let is_part = graph.part_defs.contains_key(&owner_id)
            || graph.top_level_parts.contains_key(&owner_id)
            || graph
                .part_defs
                .values()
                .any(|pd| pd.parts.iter().any(|p| p.id == owner_id))
            || graph
                .top_level_parts
                .values()
                .any(|p| p.id == owner_id || p.nested_parts.iter().any(|sp| sp.id == owner_id));
        if !is_part {
            continue;
        }
        let lane_label = owner_id.short_name().to_string();
        part_by_action.insert(act.name.clone(), (owner_id.clone(), lane_label.clone()));
        if let Some(ref td) = act.type_def {
            part_by_action.insert(
                td.short_name().to_string(),
                (owner_id.clone(), lane_label.clone()),
            );
            part_by_action.insert(
                td.as_str().to_string(),
                (owner_id.clone(), lane_label.clone()),
            );
        }
    }
    if part_by_action.is_empty() {
        return;
    }

    let root_path = InstancePath::root(root.id.clone());
    let mut child_lanes: Vec<(usize, ElementId, String)> = Vec::new();
    let mut distinct_lanes: BTreeMap<ElementId, String> = BTreeMap::new();
    for (idx, node) in state.input.nodes.iter().enumerate().skip(start_idx) {
        if node.parent.as_ref() != Some(&root_path) || node.shape != NodeShape::ActionBox {
            continue;
        }
        let matched = part_by_action.get(&node.label).or_else(|| {
            node.path
                .0
                .last()
                .and_then(|id| part_by_action.get(id.as_str()))
        });
        if let Some((owner_id, label)) = matched {
            distinct_lanes.insert(owner_id.clone(), label.clone());
            child_lanes.push((idx, owner_id.clone(), label.clone()));
        }
    }

    if distinct_lanes.len() < 2 {
        return;
    }

    let mut lane_paths: BTreeMap<ElementId, InstancePath> = BTreeMap::new();
    for (owner_id, label) in distinct_lanes {
        let lane_id = root.id.child(&format!("lane_{label}"));
        let lane_path = root_path.push(lane_id.clone());
        state.meta.insert(
            lane_path.canonical_key(),
            NodeMeta {
                is_def: false,
                type_name: None,
                type_def: Some(owner_id.clone()),
                specializes: None,
                multiplicity: None,
                source_file: root.span.file.clone(),
                origin: FeatureOrigin::Owned,
                attributes: Vec::new(),
                short_id: None,
                doc: None,
                stereotype: "«swimlane»".to_string(),
                badges: Vec::new(),
                icon_uri: None,
            },
        );
        state.input.nodes.push(LayoutNodeSpec {
            path: lane_path.clone(),
            parent: Some(root_path.clone()),
            label,
            shape: NodeShape::PartBlock,
            width: 220.0,
            height: 120.0,
            header_height: 30.0,
            ports: Vec::new(),
            span: root.span.clone(),
        });
        lane_paths.insert(owner_id, lane_path);
    }

    for (idx, owner_id, _) in child_lanes {
        if let Some(lp) = lane_paths.get(&owner_id) {
            state.input.nodes[idx].parent = Some(lp.clone());
        }
    }
}
