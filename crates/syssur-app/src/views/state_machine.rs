use super::sizing::fit_labeled_box_size;
use super::ViewScope;
use crate::canvas::NodeMeta;
use std::collections::BTreeMap;
use syssur_layout::{LayoutEdgeSpec, LayoutInput, LayoutNodeSpec, NodeShape};
use syssur_model::{
    DefinitionGraph, FeatureOrigin, InstancePath, RelationshipKind, StateNode, ViewFilter,
};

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
    }

    let mut path_by_name: BTreeMap<String, InstancePath> = BTreeMap::new();
    let mut visited_defs = std::collections::BTreeSet::new();
    for root in roots {
        collect_state_nodes_recursive(
            graph,
            root,
            None,
            &mut visited_defs,
            &mut path_by_name,
            input,
            meta,
        );
    }

    for (idx, tr) in graph.transitions.iter().enumerate() {
        let start_key = format!("{}::start", tr.owner_scope);
        if tr.source == "start"
            && path_by_name.contains_key(&tr.target)
            && !path_by_name.contains_key(&start_key)
        {
            let parent = path_by_name.get(tr.owner_scope.short_name()).cloned();
            let start_id = tr.owner_scope.child("start");
            let p = match &parent {
                Some(parent_path) => parent_path.push(start_id),
                None => InstancePath::root(start_id),
            };
            path_by_name.insert(start_key.clone(), p.clone());
            input.nodes.push(LayoutNodeSpec {
                path: p.clone(),
                parent,
                label: "start".to_string(),
                shape: NodeShape::StartCircle,
                width: 26.0,
                height: 26.0,
                header_height: 0.0,
                ports: vec![],
                span: tr.span.clone(),
            });
            meta.insert(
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
                },
            );
        }

        let src_lookup = if tr.source == "start" {
            start_key.as_str()
        } else {
            tr.source.as_str()
        };
        if let (Some(src), Some(dst)) = (
            path_by_name.get(src_lookup),
            path_by_name.get(&tr.target),
        ) {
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
            input.edges.push(LayoutEdgeSpec {
                id: format!("{}#{idx}", tr.id),
                source_node: src.clone(),
                source_port: None,
                target_node: dst.clone(),
                target_port: None,
                kind: RelationshipKind::Transition,
                label: edge_label,
                guard: tr.guard.clone(),
                span: tr.span.clone(),
            });
        }
    }
}

fn collect_state_nodes_recursive(
    graph: &DefinitionGraph,
    node: &StateNode,
    parent: Option<&InstancePath>,
    visited_defs: &mut std::collections::BTreeSet<syssur_model::ElementId>,
    path_by_name: &mut BTreeMap<String, InstancePath>,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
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
        if visited_defs.insert(def.id.clone()) {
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
    if let Some(ref entry) = node
        .entry_action
        .as_ref()
        .or_else(|| type_def_node.and_then(|d| d.entry_action.as_ref()))
    {
        attributes.push(format!("entry / {entry}"));
    }
    if let Some(ref do_act) = node
        .do_action
        .as_ref()
        .or_else(|| type_def_node.and_then(|d| d.do_action.as_ref()))
    {
        attributes.push(format!("do / {do_act}"));
    }
    if let Some(ref exit) = node
        .exit_action
        .as_ref()
        .or_else(|| type_def_node.and_then(|d| d.exit_action.as_ref()))
    {
        attributes.push(format!("exit / {exit}"));
    }
    let (mut w, mut h) = fit_labeled_box_size(&stereotype, &node.name, !eff_children.is_empty(), 130.0);
    if !attributes.is_empty() && eff_children.is_empty() {
        let attr_w = attributes
            .iter()
            .map(|a| a.chars().count() as f32 * 6.8 + 20.0)
            .fold(0.0f32, f32::max);
        w = w.max(attr_w).min(420.0);
        h = h.max(46.0 + attributes.len() as f32 * 14.5 + 8.0);
    }
    path_by_name.insert(node.name.clone(), path.clone());
    meta.insert(
        path.canonical_key(),
        NodeMeta {
            is_def: node.is_def,
            type_name: node.type_def.as_ref().map(|d| d.short_name().to_string()),
            type_def: node.type_def.clone().or_else(|| Some(node.id.clone())),
            specializes: None,
            multiplicity: None,
            source_file: node.span.file.clone(),
            origin: FeatureOrigin::Owned,
            attributes,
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
        shape: NodeShape::StateBox,
        width: w,
        height: h,
        header_height: 0.0,
        ports: vec![],
        span: node.span.clone(),
    });
    for child in &eff_children {
        collect_state_nodes_recursive(
            graph,
            child,
            Some(&path),
            visited_defs,
            path_by_name,
            input,
            meta,
        );
    }
}
