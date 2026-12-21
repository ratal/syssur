use super::tree::short_kind_tag;
use syssur_model::{ActionNode, DefinitionGraph, ElementId, PackageNode, StateNode};

pub(super) fn is_direct_pkg_child(parent_id: &ElementId, child_id: &ElementId) -> bool {
    let prefix = format!("{}::", parent_id.as_str());
    child_id
        .as_str()
        .strip_prefix(&prefix)
        .is_some_and(|rest| !rest.contains("::"))
}

pub(super) fn is_direct_namespace_child(
    parent_id: Option<&ElementId>,
    child_id: &ElementId,
) -> bool {
    match parent_id {
        Some(pid) => is_direct_pkg_child(pid, child_id),
        None => !child_id.as_str().contains("::"),
    }
}

pub(super) fn matches_filter_fields(
    q: &str,
    name: &str,
    id: &ElementId,
    extra: Option<&str>,
    kind: &str,
) -> bool {
    if q.is_empty() {
        return true;
    }
    name.to_ascii_lowercase().contains(q)
        || id.as_str().to_ascii_lowercase().contains(q)
        || kind.to_ascii_lowercase().contains(q)
        || extra.is_some_and(|e| e.to_ascii_lowercase().contains(q))
}

pub(super) fn part_matches_filter(part: &syssur_model::PartUsage, q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    let ty = part.type_def.as_ref().map(|t| t.as_str());
    matches_filter_fields(q, &part.name, &part.id, ty, "part")
        || part.nested_parts.iter().any(|c| part_matches_filter(c, q))
}

pub(super) fn action_matches_filter(act: &ActionNode, q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    matches_filter_fields(q, &act.name, &act.id, None, "action")
        || act.children.iter().any(|c| action_matches_filter(c, q))
}

pub(super) fn state_matches_filter(st: &StateNode, q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    matches_filter_fields(q, &st.name, &st.id, None, "state")
        || st.children.iter().any(|c| state_matches_filter(c, q))
}

pub(super) fn package_matches_filter(graph: &DefinitionGraph, pkg: &PackageNode, q: &str) -> bool {
    if matches_filter_fields(q, &pkg.name, &pkg.id, None, "pkg") {
        return true;
    }
    graph
        .packages
        .values()
        .filter(|p| is_direct_pkg_child(&pkg.id, &p.id))
        .any(|c| package_matches_filter(graph, c, q))
        || graph
            .views
            .values()
            .filter(|v| is_direct_pkg_child(&pkg.id, &v.id))
            .any(|v| matches_filter_fields(q, &v.name, &v.id, None, "view"))
        || graph
            .part_defs
            .values()
            .filter(|d| is_direct_pkg_child(&pkg.id, &d.id))
            .any(|d| matches_filter_fields(q, &d.name, &d.id, None, "part def"))
        || graph
            .top_level_parts
            .values()
            .filter(|p| is_direct_pkg_child(&pkg.id, &p.id))
            .any(|p| part_matches_filter(p, q))
        || graph
            .port_defs
            .values()
            .filter(|p| is_direct_pkg_child(&pkg.id, &p.id))
            .any(|p| matches_filter_fields(q, &p.name, &p.id, None, "port def"))
        || graph
            .actions
            .values()
            .filter(|a| is_direct_pkg_child(&pkg.id, &a.id))
            .any(|a| action_matches_filter(a, q))
        || graph
            .states
            .values()
            .filter(|s| is_direct_pkg_child(&pkg.id, &s.id))
            .any(|s| state_matches_filter(s, q))
        || graph
            .requirements
            .values()
            .filter(|r| is_direct_pkg_child(&pkg.id, &r.id))
            .any(|r| matches_filter_fields(q, &r.name, &r.id, r.short_id.as_deref(), "requirement"))
        || graph
            .generic_elements
            .values()
            .filter(|g| is_direct_pkg_child(&pkg.id, &g.id))
            .any(|g| {
                matches_filter_fields(
                    q,
                    &g.name,
                    &g.id,
                    g.type_ref.as_ref().map(|t| t.as_str()),
                    short_kind_tag(g.kind, g.is_def),
                )
            })
}
