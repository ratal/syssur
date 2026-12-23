use crate::views::{TabViewMode, ViewScope};
use std::collections::BTreeSet;
use syssur_model::{
    ActionNode, ActionNodeKind, DefinitionGraph, ElementId, PartUsage, StateNode, SysmlElementKind,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ScopeChild {
    pub(super) label: String,
    pub(super) tag: String,
    pub(super) scope: ViewScope,
    pub(super) preferred_mode: Option<TabViewMode>,
    pub(super) has_children: bool,
}

pub(super) const MAX_SCOPE_DRILL_DEPTH: usize = 6;

pub(super) fn scope_key(scope: &ViewScope) -> String {
    match scope {
        ViewScope::Workspace => "__workspace__".to_string(),
        ViewScope::AdHocRoot(id) => format!("root:{}", id.as_str()),
        ViewScope::SysmlView(id) => format!("view:{}", id.as_str()),
    }
}

fn is_stdlib_id(graph: &DefinitionGraph, id: &ElementId) -> bool {
    let top_pkg = id.as_str().split("::").next().unwrap_or(id.as_str());
    let top_id = ElementId::new(top_pkg);
    graph
        .packages
        .get(&top_id)
        .is_some_and(|p| p.is_library && p.is_standard)
}

fn is_direct_child_id(parent: Option<&ElementId>, child: &ElementId) -> bool {
    match parent {
        None => !child.as_str().contains("::"),
        Some(pid) => child
            .as_str()
            .strip_prefix(&format!("{}::", pid.as_str()))
            .is_some_and(|rest| !rest.contains("::")),
    }
}

fn find_part_usage_by_id<'a>(parts: &'a [PartUsage], target: &ElementId) -> Option<&'a PartUsage> {
    for p in parts {
        if &p.id == target {
            return Some(p);
        }
        if let Some(found) = find_part_usage_by_id(&p.nested_parts, target) {
            return Some(found);
        }
    }
    None
}

fn find_part_usage_in_graph<'a>(
    graph: &'a DefinitionGraph,
    target: &ElementId,
) -> Option<&'a PartUsage> {
    if let Some(p) = graph.top_level_parts.get(target) {
        return Some(p);
    }
    for p in graph.top_level_parts.values() {
        if let Some(found) = find_part_usage_by_id(&p.nested_parts, target) {
            return Some(found);
        }
    }
    for def in graph.part_defs.values() {
        if let Some(found) = find_part_usage_by_id(&def.parts, target) {
            return Some(found);
        }
    }
    None
}

fn find_action_by_id<'a>(actions: &'a [ActionNode], target: &ElementId) -> Option<&'a ActionNode> {
    for a in actions {
        if &a.id == target {
            return Some(a);
        }
        if let Some(found) = find_action_by_id(&a.children, target) {
            return Some(found);
        }
    }
    None
}

fn find_action_in_graph<'a>(
    graph: &'a DefinitionGraph,
    target: &ElementId,
) -> Option<&'a ActionNode> {
    if let Some(a) = graph.actions.get(target) {
        return Some(a);
    }
    for a in graph.actions.values() {
        if let Some(found) = find_action_by_id(&a.children, target) {
            return Some(found);
        }
    }
    None
}

fn find_state_by_id<'a>(states: &'a [StateNode], target: &ElementId) -> Option<&'a StateNode> {
    for s in states {
        if &s.id == target {
            return Some(s);
        }
        if let Some(found) = find_state_by_id(&s.children, target) {
            return Some(found);
        }
    }
    None
}

fn find_state_in_graph<'a>(
    graph: &'a DefinitionGraph,
    target: &ElementId,
) -> Option<&'a StateNode> {
    if let Some(s) = graph.states.get(target) {
        return Some(s);
    }
    for s in graph.states.values() {
        if let Some(found) = find_state_by_id(&s.children, target) {
            return Some(found);
        }
    }
    None
}

fn generic_scope_tag(kind: SysmlElementKind) -> Option<&'static str> {
    match kind {
        SysmlElementKind::Comment
        | SysmlElementKind::Alias
        | SysmlElementKind::Attribute
        | SysmlElementKind::TextualRep => None,
        SysmlElementKind::Enum => Some("enum"),
        SysmlElementKind::Item => Some("item"),
        SysmlElementKind::Occurrence => Some("occ"),
        SysmlElementKind::Connection => Some("conn"),
        SysmlElementKind::Interface => Some("iface"),
        SysmlElementKind::Allocation => Some("alloc"),
        SysmlElementKind::Flow => Some("flow"),
        SysmlElementKind::Constraint | SysmlElementKind::AssertConstraint => Some("constraint"),
        SysmlElementKind::Concern => Some("concern"),
        SysmlElementKind::Calc => Some("calc"),
        SysmlElementKind::Case => Some("case"),
        SysmlElementKind::UseCase | SysmlElementKind::IncludeUseCase => Some("use case"),
        SysmlElementKind::AnalysisCase => Some("analysis"),
        SysmlElementKind::VerificationCase => Some("verify"),
        SysmlElementKind::Viewpoint => Some("viewpoint"),
        SysmlElementKind::Rendering => Some("rendering"),
        SysmlElementKind::Metadata => Some("metadata"),
        SysmlElementKind::Filter => Some("filter"),
        SysmlElementKind::PerformAction => Some("perform"),
        SysmlElementKind::AcceptAction => Some("accept"),
        SysmlElementKind::SendAction => Some("send"),
        SysmlElementKind::AssignAction => Some("assign"),
        SysmlElementKind::TerminateAction => Some("terminate"),
        SysmlElementKind::IfAction => Some("if"),
        SysmlElementKind::LoopAction => Some("loop"),
        SysmlElementKind::ExhibitState => Some("exhibit"),
        SysmlElementKind::Subject => Some("subject"),
        SysmlElementKind::Actor => Some("actor"),
        SysmlElementKind::Stakeholder => Some("stakeholder"),
        SysmlElementKind::EventOccurrence => Some("event"),
        SysmlElementKind::Timeslice => Some("timeslice"),
        SysmlElementKind::Snapshot => Some("snapshot"),
        SysmlElementKind::RefUsage => Some("ref"),
    }
}

pub(super) fn scope_direct_children_raw(
    graph: &DefinitionGraph,
    scope: &ViewScope,
) -> Vec<(String, String, ViewScope, Option<TabViewMode>)> {
    let mut out: Vec<(String, String, ViewScope, Option<TabViewMode>)> = Vec::new();
    let mut seen: BTreeSet<ElementId> = BTreeSet::new();

    if let ViewScope::SysmlView(vid) = scope {
        if let Some(view) = graph.views.get(vid) {
            let mut children: Vec<_> = view.child_views.iter().collect();
            children.sort_by(|a, b| a.as_str().cmp(b.as_str()));
            for cid in children {
                if !seen.insert(cid.clone()) {
                    continue;
                }
                let (label, mode) = match graph.views.get(cid) {
                    Some(cv) => (cv.name.clone(), Some(TabViewMode::from_view_kind(cv.kind))),
                    None => (cid.short_name().to_string(), None),
                };
                out.push((
                    label,
                    "view".to_string(),
                    ViewScope::SysmlView(cid.clone()),
                    mode,
                ));
            }
        }
        return out;
    }

    let parent: Option<&ElementId> = match scope {
        ViewScope::Workspace => None,
        ViewScope::AdHocRoot(id) => Some(id),
        ViewScope::SysmlView(_) => unreachable!(),
    };

    // 1. Non-stdlib packages.
    let mut pkgs: Vec<_> = graph
        .packages
        .values()
        .filter(|p| !(p.is_library && p.is_standard))
        .filter(|p| is_direct_child_id(parent, &p.id))
        .filter(|p| !is_stdlib_id(graph, &p.id))
        .collect();
    pkgs.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    for p in pkgs {
        if seen.insert(p.id.clone()) {
            out.push((
                p.name.clone(),
                "pkg".to_string(),
                ViewScope::AdHocRoot(p.id.clone()),
                None,
            ));
        }
    }

    // 2. Declared view usages.
    let mut views: Vec<_> = graph
        .views
        .values()
        .filter(|v| v.is_usage)
        .filter(|v| is_direct_child_id(parent, &v.id))
        .filter(|v| !is_stdlib_id(graph, &v.id))
        .collect();
    views.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    for v in views {
        if seen.insert(v.id.clone()) {
            out.push((
                v.name.clone(),
                "view".to_string(),
                ViewScope::SysmlView(v.id.clone()),
                Some(TabViewMode::from_view_kind(v.kind)),
            ));
        }
    }

    // 3. Part definitions.
    let mut part_defs: Vec<_> = graph
        .part_defs
        .values()
        .filter(|d| is_direct_child_id(parent, &d.id))
        .filter(|d| !is_stdlib_id(graph, &d.id))
        .collect();
    part_defs.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    for d in part_defs {
        if seen.insert(d.id.clone()) {
            out.push((
                d.name.clone(),
                "part def".to_string(),
                ViewScope::AdHocRoot(d.id.clone()),
                None,
            ));
        }
    }

    // 4. Part usages (top-level or nested inside a PartDef/PartUsage).
    let mut part_usages: Vec<&PartUsage> = graph
        .top_level_parts
        .values()
        .filter(|p| is_direct_child_id(parent, &p.id))
        .filter(|p| !is_stdlib_id(graph, &p.id))
        .collect();
    if let Some(pid) = parent {
        if let Some(def) = graph.part_defs.get(pid) {
            part_usages.extend(def.parts.iter());
        } else if let Some(pu) = find_part_usage_in_graph(graph, pid) {
            part_usages.extend(pu.nested_parts.iter());
        }
    }
    part_usages.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    for p in part_usages {
        if seen.insert(p.id.clone()) {
            out.push((
                p.name.clone(),
                "part".to_string(),
                ViewScope::AdHocRoot(p.id.clone()),
                None,
            ));
        }
    }

    // 5. Actions (excluding control nodes).
    let mut actions: Vec<&ActionNode> = graph
        .actions
        .values()
        .filter(|a| is_direct_child_id(parent, &a.id))
        .filter(|a| !is_stdlib_id(graph, &a.id))
        .collect();
    if let Some(pid) = parent {
        if let Some(act) = find_action_in_graph(graph, pid) {
            actions.extend(
                act.children
                    .iter()
                    .filter(|c| c.kind == ActionNodeKind::Action),
            );
        }
    }
    actions.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    for a in actions {
        if seen.insert(a.id.clone()) {
            out.push((
                a.name.clone(),
                "action".to_string(),
                ViewScope::AdHocRoot(a.id.clone()),
                None,
            ));
        }
    }

    // 6. States.
    let mut states: Vec<&StateNode> = graph
        .states
        .values()
        .filter(|s| is_direct_child_id(parent, &s.id))
        .filter(|s| !is_stdlib_id(graph, &s.id))
        .collect();
    if let Some(pid) = parent {
        if let Some(st) = find_state_in_graph(graph, pid) {
            states.extend(st.children.iter());
        }
    }
    states.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    for s in states {
        if seen.insert(s.id.clone()) {
            out.push((
                s.name.clone(),
                "state".to_string(),
                ViewScope::AdHocRoot(s.id.clone()),
                None,
            ));
        }
    }

    // 7. Sequences.
    let mut seqs: Vec<_> = graph
        .sequences
        .values()
        .filter(|s| is_direct_child_id(parent, &s.id))
        .filter(|s| !is_stdlib_id(graph, &s.id))
        .collect();
    seqs.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    for s in seqs {
        if seen.insert(s.id.clone()) {
            out.push((
                s.name.clone(),
                "seq".to_string(),
                ViewScope::AdHocRoot(s.id.clone()),
                None,
            ));
        }
    }

    // 8. Requirements.
    let mut reqs: Vec<_> = graph
        .requirements
        .values()
        .filter(|r| is_direct_child_id(parent, &r.id))
        .filter(|r| !is_stdlib_id(graph, &r.id))
        .collect();
    reqs.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    for r in reqs {
        if seen.insert(r.id.clone()) {
            out.push((
                r.name.clone(),
                "req".to_string(),
                ViewScope::AdHocRoot(r.id.clone()),
                None,
            ));
        }
    }

    // 9. Generic scope-worthy elements.
    let mut generics: Vec<_> = graph
        .generic_elements
        .values()
        .filter(|g| is_direct_child_id(parent, &g.id))
        .filter(|g| !is_stdlib_id(graph, &g.id))
        .filter_map(|g| generic_scope_tag(g.kind).map(|tag| (g, tag)))
        .collect();
    generics.sort_by(|a, b| a.0.name.cmp(&b.0.name).then_with(|| a.0.id.cmp(&b.0.id)));
    for (g, tag) in generics {
        if seen.insert(g.id.clone()) {
            out.push((
                g.name.clone(),
                tag.to_string(),
                ViewScope::AdHocRoot(g.id.clone()),
                None,
            ));
        }
    }

    out
}

fn scope_has_children(graph: &DefinitionGraph, scope: &ViewScope) -> bool {
    !scope_direct_children_raw(graph, scope).is_empty()
}

/// Returns direct drill-down children for `scope` in the Scope Path popover.
pub(crate) fn scope_direct_children(graph: &DefinitionGraph, scope: &ViewScope) -> Vec<ScopeChild> {
    scope_direct_children_raw(graph, scope)
        .into_iter()
        .map(|(label, tag, child_scope, preferred_mode)| {
            let has_children = scope_has_children(graph, &child_scope);
            ScopeChild {
                label,
                tag,
                scope: child_scope,
                preferred_mode,
                has_children,
            }
        })
        .collect()
}

pub(crate) fn scope_ancestor_chain(
    graph: &DefinitionGraph,
    scope: &ViewScope,
) -> Vec<(String, String, ViewScope)> {
    let mut chain = vec![(
        "Workspace".to_string(),
        "all".to_string(),
        ViewScope::Workspace,
    )];
    let target_id = match scope {
        ViewScope::Workspace => return chain,
        ViewScope::AdHocRoot(id) | ViewScope::SysmlView(id) => id,
    };
    let parts: Vec<&str> = target_id.as_str().split("::").collect();
    let mut acc = String::new();
    for (idx, part) in parts.iter().enumerate() {
        if idx > 0 {
            acc.push_str("::");
        }
        acc.push_str(part);
        let eid = ElementId::new(&acc);
        let is_last = idx + 1 == parts.len();
        let (tag, node_scope) = if is_last && matches!(scope, ViewScope::SysmlView(_)) {
            ("view".to_string(), ViewScope::SysmlView(eid))
        } else if graph.packages.contains_key(&eid) {
            ("pkg".to_string(), ViewScope::AdHocRoot(eid))
        } else if graph.views.contains_key(&eid) {
            ("view".to_string(), ViewScope::SysmlView(eid))
        } else if graph.part_defs.contains_key(&eid) {
            ("part def".to_string(), ViewScope::AdHocRoot(eid))
        } else if find_part_usage_in_graph(graph, &eid).is_some() {
            ("part".to_string(), ViewScope::AdHocRoot(eid))
        } else if graph.requirements.contains_key(&eid) {
            ("req".to_string(), ViewScope::AdHocRoot(eid))
        } else if graph.actions.contains_key(&eid) || find_action_in_graph(graph, &eid).is_some() {
            ("action".to_string(), ViewScope::AdHocRoot(eid))
        } else if graph.states.contains_key(&eid) || find_state_in_graph(graph, &eid).is_some() {
            ("state".to_string(), ViewScope::AdHocRoot(eid))
        } else if graph.sequences.contains_key(&eid) {
            ("seq".to_string(), ViewScope::AdHocRoot(eid))
        } else {
            ("elem".to_string(), ViewScope::AdHocRoot(eid))
        };
        chain.push(((*part).to_string(), tag, node_scope));
    }
    chain
}
