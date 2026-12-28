use super::sizing::fit_labeled_box_size;
use super::NodeMeta;
use super::ViewScope;
use std::collections::{BTreeMap, BTreeSet};
use syssur_layout::{LayoutEdgeSpec, LayoutInput, LayoutNodeSpec, NodeShape};
use syssur_model::{
    DefinitionGraph, ElementId, FeatureOrigin, InstancePath, RelationshipKind, StateNode,
    ViewFilter, ViewKind,
};

struct StateCollectCtx<'a> {
    scoped_paths: BTreeMap<ElementId, InstancePath>,
    def_to_usage_scope: BTreeMap<ElementId, InstancePath>,
    entry_by_scope: BTreeMap<ElementId, String>,
    path_by_name: BTreeMap<String, InstancePath>,
    visited_defs: BTreeSet<ElementId>,
    input: &'a mut LayoutInput,
    meta: &'a mut BTreeMap<String, NodeMeta>,
}

fn resolve_state_endpoint(
    raw: &str,
    owner_scope: &ElementId,
    ctx: &StateCollectCtx<'_>,
) -> Option<InstancePath> {
    let owner_path = ctx
        .scoped_paths
        .get(owner_scope)
        .or_else(|| ctx.def_to_usage_scope.get(owner_scope));

    if raw.contains('.') {
        let segments: Vec<&str> = raw.split('.').filter(|s| !s.is_empty()).collect();
        if !segments.is_empty() {
            let chained = segments
                .iter()
                .fold(owner_scope.clone(), |acc, seg| acc.child(seg));
            if let Some(p) = ctx.scoped_paths.get(&chained) {
                return Some(p.clone());
            }
            let suffix_matches = |path: &InstancePath| -> bool {
                path.0.len() >= segments.len()
                    && path.0[path.0.len() - segments.len()..]
                        .iter()
                        .zip(segments.iter())
                        .all(|(id, seg)| id.short_name() == *seg)
            };
            if let Some(op) = owner_path {
                if let Some(found) = ctx.input.nodes.iter().find(|n| {
                    suffix_matches(&n.path)
                        && n.path.0.len() >= op.0.len()
                        && n.path.0[..op.0.len()] == op.0[..]
                }) {
                    return Some(found.path.clone());
                }
            }
            if let Some(found) = ctx.input.nodes.iter().find(|n| suffix_matches(&n.path)) {
                return Some(found.path.clone());
            }
        }
    }

    if let Some(p) = ctx.scoped_paths.get(&owner_scope.child(raw)) {
        return Some(p.clone());
    }
    if let Some(op) = owner_path {
        if let Some(found) = ctx
            .input
            .nodes
            .iter()
            .find(|n| n.parent.as_ref() == Some(op) && n.label == raw)
        {
            return Some(found.path.clone());
        }
    }
    ctx.path_by_name.get(raw).cloned()
}

pub(super) fn build_state_transition_layout(
    graph: &DefinitionGraph,
    scope: &ViewScope,
    filter: Option<&ViewFilter>,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) {
    let mut roots: Vec<&StateNode> = Vec::new();
    match scope {
        ViewScope::AdHocRoot(id) => {
            if let Some(s) = graph.resolve_state(id) {
                roots.push(s);
            }
        }
        ViewScope::SysmlView(_) => {
            for st in graph.states.values() {
                if filter.is_none_or(|f| f.matches_element(&st.id)) {
                    roots.push(st);
                }
            }
        }
        ViewScope::Workspace => {
            for st in graph.states.values() {
                if st.span.file.starts_with("<stdlib>")
                    || filter.is_some_and(|f| !f.matches_element(&st.id))
                {
                    continue;
                }
                let mut cur = st.id.as_str();
                let mut has_parent = false;
                while let Some((anc, _)) = cur.rsplit_once("::") {
                    if graph.states.contains_key(&ElementId::new(anc)) {
                        has_parent = true;
                        break;
                    }
                    cur = anc;
                }
                if !has_parent {
                    roots.push(st);
                }
            }
        }
    }

    let mut ctx = StateCollectCtx {
        scoped_paths: BTreeMap::new(),
        def_to_usage_scope: BTreeMap::new(),
        entry_by_scope: BTreeMap::new(),
        path_by_name: BTreeMap::new(),
        visited_defs: BTreeSet::new(),
        input,
        meta,
    };
    for root in roots {
        collect_state_nodes_recursive(graph, root, None, &mut ctx);
    }

    let mut pseudo_nodes: BTreeMap<String, InstancePath> = BTreeMap::new();
    for (idx, tr) in graph.transitions.iter().enumerate() {
        let Some(owner_path) = ctx
            .scoped_paths
            .get(&tr.owner_scope)
            .or_else(|| ctx.def_to_usage_scope.get(&tr.owner_scope))
            .cloned()
        else {
            continue;
        };

        let is_initial = tr.source == "start"
            || ctx
                .entry_by_scope
                .get(&tr.owner_scope)
                .is_some_and(|e| e == &tr.source);
        let dst = if tr.target == "done" {
            None
        } else {
            resolve_state_endpoint(&tr.target, &tr.owner_scope, &ctx)
        };

        let src = if is_initial {
            if tr.target != "done" && dst.is_none() {
                continue;
            }
            let start_key = format!("{}::start", tr.owner_scope);
            let p = pseudo_nodes
                .entry(start_key)
                .or_insert_with(|| {
                    let start_id = tr.owner_scope.child("start");
                    let p = owner_path.push(start_id);
                    ctx.input.nodes.push(LayoutNodeSpec {
                        path: p.clone(),
                        parent: Some(owner_path.clone()),
                        label: "start".to_string(),
                        shape: NodeShape::StartCircle,
                        width: 26.0,
                        height: 26.0,
                        header_height: 0.0,
                        ports: vec![],
                        span: tr.span.clone(),
                    });
                    ctx.meta.insert(
                        p.canonical_key(),
                        NodeMeta {
                            is_def: false,
                            type_name: None,
                            type_def: None,
                            specializes: None,
                            multiplicity: None,
                            source_file: tr.span.file.clone(),
                            origin: FeatureOrigin::Owned,
                            attributes: vec![],
                            short_id: None,
                            doc: None,
                            stereotype: "«start»".to_string(),
                            badges: Vec::new(),
                            icon_uri: None,
                        },
                    );
                    p
                })
                .clone();
            Some(p)
        } else {
            resolve_state_endpoint(&tr.source, &tr.owner_scope, &ctx)
        };

        let dst = if tr.target == "done" && src.is_some() {
            let done_key = format!("{}::done", tr.owner_scope);
            let p = pseudo_nodes
                .entry(done_key)
                .or_insert_with(|| {
                    let done_id = tr.owner_scope.child("done");
                    let p = owner_path.push(done_id);
                    ctx.input.nodes.push(LayoutNodeSpec {
                        path: p.clone(),
                        parent: Some(owner_path.clone()),
                        label: "done".to_string(),
                        shape: NodeShape::DoneBullseye,
                        width: 26.0,
                        height: 26.0,
                        header_height: 0.0,
                        ports: vec![],
                        span: tr.span.clone(),
                    });
                    ctx.meta.insert(
                        p.canonical_key(),
                        NodeMeta {
                            is_def: false,
                            type_name: None,
                            type_def: None,
                            specializes: None,
                            multiplicity: None,
                            source_file: tr.span.file.clone(),
                            origin: FeatureOrigin::Owned,
                            attributes: vec![],
                            short_id: None,
                            doc: None,
                            stereotype: "«done»".to_string(),
                            badges: Vec::new(),
                            icon_uri: None,
                        },
                    );
                    p
                })
                .clone();
            Some(p)
        } else {
            dst
        };

        if let (Some(src), Some(dst)) = (src, dst) {
            let mut label_parts = Vec::new();
            if let Some(ref trig) = tr.trigger {
                label_parts.push(trig.clone());
            }
            if let Some(ref eff) = tr.effect {
                label_parts.push(format!("/ {eff}"));
            }
            let edge_label = if !label_parts.is_empty() {
                Some(label_parts.join(" "))
            } else {
                tr.name.clone()
            };
            ctx.input.edges.push(LayoutEdgeSpec {
                id: format!("{}#{idx}", tr.id),
                source_node: src,
                source_port: None,
                target_node: dst,
                target_port: None,
                kind: RelationshipKind::Transition,
                label: edge_label,
                guard: tr.guard.clone(),
                end_labels: None,
                span: tr.span.clone(),
            });
        }
    }
    super::structural::populate_semantic_fallback_nodes(
        graph,
        scope,
        ViewKind::StateTransition,
        filter,
        ctx.input,
        ctx.meta,
    );
    super::structural::populate_semantic_membership_compartments(graph, ctx.input, ctx.meta);
    super::structural::emit_semantic_relationship_edges(graph, filter, ctx.input);
}

fn collect_state_nodes_recursive(
    graph: &DefinitionGraph,
    node: &StateNode,
    parent: Option<&InstancePath>,
    ctx: &mut StateCollectCtx<'_>,
) {
    let path = match parent {
        Some(p) => p.push(node.id.clone()),
        None => InstancePath::root(node.id.clone()),
    };
    let type_def_node = node
        .type_def
        .as_ref()
        .and_then(|td| graph.resolve_state(td));
    let eff_children: Vec<StateNode> = if !node.children.is_empty() {
        node.children.clone()
    } else if let Some(def) = type_def_node {
        if ctx.visited_defs.insert(def.id.clone()) {
            ctx.def_to_usage_scope.insert(def.id.clone(), path.clone());
            def.children.clone()
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    };
    let is_parallel = node.is_parallel || type_def_node.is_some_and(|d| d.is_parallel);
    let stereotype = match (node.is_def, is_parallel) {
        (true, true) => "«parallel state def»".to_string(),
        (true, false) => "«state def»".to_string(),
        (false, true) => "«parallel state»".to_string(),
        (false, false) => "«state»".to_string(),
    };
    let mut attributes = Vec::new();
    let entry_opt = node
        .entry_action
        .as_ref()
        .or_else(|| type_def_node.and_then(|d| d.entry_action.as_ref()));
    if let Some(entry) = entry_opt {
        attributes.push("## state actions".to_string());
        if entry != "entry" {
            attributes.push(format!("entry / {entry}"));
            let entry_short = entry.rsplit("::").next().unwrap_or(entry).to_string();
            ctx.entry_by_scope
                .insert(node.id.clone(), entry_short.clone());
            if let Some(def) = type_def_node {
                ctx.entry_by_scope.insert(def.id.clone(), entry_short);
            }
        }
    }
    if let Some(ref do_act) = node
        .do_action
        .as_ref()
        .or_else(|| type_def_node.and_then(|d| d.do_action.as_ref()))
    {
        if !attributes.iter().any(|item| item == "## state actions") {
            attributes.push("## state actions".to_string());
        }
        attributes.push(format!("do / {do_act}"));
    }
    if let Some(ref exit) = node
        .exit_action
        .as_ref()
        .or_else(|| type_def_node.and_then(|d| d.exit_action.as_ref()))
    {
        if !attributes.iter().any(|item| item == "## state actions") {
            attributes.push("## state actions".to_string());
        }
        attributes.push(format!("exit / {exit}"));
    }
    let own_feats: &[String] = if !node.owned_features.is_empty() {
        node.owned_features.as_slice()
    } else if let Some(def) = type_def_node {
        def.owned_features.as_slice()
    } else {
        &[]
    };
    for feat in own_feats {
        if !attributes.contains(feat) {
            attributes.push(feat.clone());
        }
    }
    let specializes = if node.specializes.is_empty() {
        None
    } else {
        Some(
            node.specializes
                .iter()
                .map(|s| s.short_name())
                .collect::<Vec<_>>()
                .join(", "),
        )
    };
    let (mut w, mut h) =
        fit_labeled_box_size(&stereotype, &node.name, !eff_children.is_empty(), 130.0);
    if !attributes.is_empty() && eff_children.is_empty() {
        let attr_w = attributes
            .iter()
            .map(|a| a.chars().count() as f32 * 6.8 + 20.0)
            .fold(0.0f32, f32::max);
        w = w.max(attr_w).min(420.0);
        h = h.max(46.0 + attributes.len() as f32 * 14.5 + 8.0);
    }
    ctx.scoped_paths.insert(node.id.clone(), path.clone());
    ctx.path_by_name.insert(node.name.clone(), path.clone());
    ctx.meta.insert(
        path.canonical_key(),
        NodeMeta {
            is_def: node.is_def,
            type_name: node.type_def.as_ref().map(|d| d.short_name().to_string()),
            type_def: node.type_def.clone().or_else(|| Some(node.id.clone())),
            specializes,
            multiplicity: None,
            source_file: node.span.file.clone(),
            origin: FeatureOrigin::Owned,
            attributes,
            short_id: None,
            doc: node.doc.clone(),
            stereotype,
            badges: Vec::new(),
            icon_uri: None,
        },
    );
    ctx.input.nodes.push(LayoutNodeSpec {
        path: path.clone(),
        parent: parent.cloned(),
        label: node.name.clone(),
        shape: NodeShape::StateBox,
        width: w,
        height: h,
        header_height: 0.0,
        ports: vec![],
        span: node.span.clone(),
    });
    for child in &eff_children {
        collect_state_nodes_recursive(graph, child, Some(&path), ctx);
    }
}
