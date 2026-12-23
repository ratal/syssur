//! Identity tracking, rename reconciliation, override remapping, and safe parent-scope
//! fallback across live reparses (including shadow-repaired and temporarily broken edits).

use super::ViewTabState;
use crate::ui::inspector::SelectedTarget;
use crate::views::ViewScope;
use std::collections::{BTreeMap, BTreeSet};
use syssur_model::{
    ActionNode, DefinitionGraph, DiagnosticSeverity, ElementId, InstancePath, PartUsage, StateNode,
    SysmlElementKind,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ElementKindTag {
    Package,
    PartDef,
    PortDef,
    PartUsage,
    Action,
    State,
    Sequence,
    Requirement,
    View,
    Generic(u8),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ElementIdentity {
    pub(crate) id: ElementId,
    pub(crate) kind: ElementKindTag,
    pub(crate) file: String,
    pub(crate) span_start: usize,
    pub(crate) span_end: usize,
    pub(crate) parent_prefix: String,
    pub(crate) sibling_index: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ExplicitRenameHint {
    pub(crate) file: String,
    pub(crate) old_name: String,
    pub(crate) new_name: String,
}

fn parent_prefix_of(id: &ElementId) -> String {
    match id.as_str().rsplit_once("::") {
        Some((parent, _)) => parent.to_string(),
        None => String::new(),
    }
}

fn push_part_usages(out: &mut Vec<ElementIdentity>, usages: &[PartUsage]) {
    for u in usages {
        if u.span.file.starts_with("<stdlib>") {
            continue;
        }
        out.push(ElementIdentity {
            id: u.id.clone(),
            kind: ElementKindTag::PartUsage,
            file: u.span.file.clone(),
            span_start: u.span.start,
            span_end: u.span.end,
            parent_prefix: parent_prefix_of(&u.id),
            sibling_index: 0,
        });
        push_part_usages(out, &u.nested_parts);
    }
}

fn push_actions(out: &mut Vec<ElementIdentity>, actions: &[ActionNode]) {
    for a in actions {
        if a.span.file.starts_with("<stdlib>") {
            continue;
        }
        out.push(ElementIdentity {
            id: a.id.clone(),
            kind: ElementKindTag::Action,
            file: a.span.file.clone(),
            span_start: a.span.start,
            span_end: a.span.end,
            parent_prefix: parent_prefix_of(&a.id),
            sibling_index: 0,
        });
        push_actions(out, &a.children);
    }
}

fn push_states(out: &mut Vec<ElementIdentity>, states: &[StateNode]) {
    for s in states {
        if s.span.file.starts_with("<stdlib>") {
            continue;
        }
        out.push(ElementIdentity {
            id: s.id.clone(),
            kind: ElementKindTag::State,
            file: s.span.file.clone(),
            span_start: s.span.start,
            span_end: s.span.end,
            parent_prefix: parent_prefix_of(&s.id),
            sibling_index: 0,
        });
        push_states(out, &s.children);
    }
}

/// Builds a deterministic identity index of all non-stdlib elements in `graph`,
/// assigning `sibling_index` by declaration offset within `(file, kind, parent_prefix)`.
pub(crate) fn build_element_index(graph: &DefinitionGraph) -> BTreeMap<ElementId, ElementIdentity> {
    let mut entries = Vec::new();

    for p in graph.packages.values() {
        if p.is_library || p.span.file.starts_with("<stdlib>") {
            continue;
        }
        entries.push(ElementIdentity {
            id: p.id.clone(),
            kind: ElementKindTag::Package,
            file: p.span.file.clone(),
            span_start: p.span.start,
            span_end: p.span.end,
            parent_prefix: parent_prefix_of(&p.id),
            sibling_index: 0,
        });
    }

    for pd in graph.part_defs.values() {
        if pd.span.file.starts_with("<stdlib>") {
            continue;
        }
        entries.push(ElementIdentity {
            id: pd.id.clone(),
            kind: ElementKindTag::PartDef,
            file: pd.span.file.clone(),
            span_start: pd.span.start,
            span_end: pd.span.end,
            parent_prefix: parent_prefix_of(&pd.id),
            sibling_index: 0,
        });
        push_part_usages(&mut entries, &pd.parts);
    }

    for pd in graph.port_defs.values() {
        if pd.span.file.starts_with("<stdlib>") {
            continue;
        }
        entries.push(ElementIdentity {
            id: pd.id.clone(),
            kind: ElementKindTag::PortDef,
            file: pd.span.file.clone(),
            span_start: pd.span.start,
            span_end: pd.span.end,
            parent_prefix: parent_prefix_of(&pd.id),
            sibling_index: 0,
        });
    }

    for pu in graph.top_level_parts.values() {
        if pu.span.file.starts_with("<stdlib>") {
            continue;
        }
        entries.push(ElementIdentity {
            id: pu.id.clone(),
            kind: ElementKindTag::PartUsage,
            file: pu.span.file.clone(),
            span_start: pu.span.start,
            span_end: pu.span.end,
            parent_prefix: parent_prefix_of(&pu.id),
            sibling_index: 0,
        });
        push_part_usages(&mut entries, &pu.nested_parts);
    }

    for a in graph.actions.values() {
        if a.span.file.starts_with("<stdlib>") {
            continue;
        }
        entries.push(ElementIdentity {
            id: a.id.clone(),
            kind: ElementKindTag::Action,
            file: a.span.file.clone(),
            span_start: a.span.start,
            span_end: a.span.end,
            parent_prefix: parent_prefix_of(&a.id),
            sibling_index: 0,
        });
        push_actions(&mut entries, &a.children);
    }

    for s in graph.states.values() {
        if s.span.file.starts_with("<stdlib>") {
            continue;
        }
        entries.push(ElementIdentity {
            id: s.id.clone(),
            kind: ElementKindTag::State,
            file: s.span.file.clone(),
            span_start: s.span.start,
            span_end: s.span.end,
            parent_prefix: parent_prefix_of(&s.id),
            sibling_index: 0,
        });
        push_states(&mut entries, &s.children);
    }

    for seq in graph.sequences.values() {
        if seq.span.file.starts_with("<stdlib>") {
            continue;
        }
        entries.push(ElementIdentity {
            id: seq.id.clone(),
            kind: ElementKindTag::Sequence,
            file: seq.span.file.clone(),
            span_start: seq.span.start,
            span_end: seq.span.end,
            parent_prefix: parent_prefix_of(&seq.id),
            sibling_index: 0,
        });
    }

    for req in graph.requirements.values() {
        if req.span.file.starts_with("<stdlib>") {
            continue;
        }
        entries.push(ElementIdentity {
            id: req.id.clone(),
            kind: ElementKindTag::Requirement,
            file: req.span.file.clone(),
            span_start: req.span.start,
            span_end: req.span.end,
            parent_prefix: parent_prefix_of(&req.id),
            sibling_index: 0,
        });
    }

    for v in graph.views.values() {
        if v.span.file.starts_with("<stdlib>") {
            continue;
        }
        entries.push(ElementIdentity {
            id: v.id.clone(),
            kind: ElementKindTag::View,
            file: v.span.file.clone(),
            span_start: v.span.start,
            span_end: v.span.end,
            parent_prefix: parent_prefix_of(&v.id),
            sibling_index: 0,
        });
    }

    for el in graph.generic_elements.values() {
        if el.span.file.starts_with("<stdlib>")
            || matches!(
                el.kind,
                SysmlElementKind::Comment | SysmlElementKind::TextualRep
            )
        {
            continue;
        }
        entries.push(ElementIdentity {
            id: el.id.clone(),
            kind: ElementKindTag::Generic(el.kind as u8),
            file: el.span.file.clone(),
            span_start: el.span.start,
            span_end: el.span.end,
            parent_prefix: parent_prefix_of(&el.id),
            sibling_index: 0,
        });
    }

    // Group by (file, kind, parent_prefix) and assign deterministic sibling_index by span_start.
    let mut groups: BTreeMap<(String, ElementKindTag, String), Vec<usize>> = BTreeMap::new();
    for (idx, ent) in entries.iter().enumerate() {
        groups
            .entry((ent.file.clone(), ent.kind, ent.parent_prefix.clone()))
            .or_default()
            .push(idx);
    }
    for indices in groups.values_mut() {
        indices.sort_by_key(|&i| (entries[i].span_start, entries[i].span_end));
        for (sib, &i) in indices.iter().enumerate() {
            entries[i].sibling_index = sib;
        }
    }

    let mut map = BTreeMap::new();
    for ent in entries {
        map.entry(ent.id.clone()).or_insert(ent);
    }
    map
}

/// Computes `old_id -> new_id` renames between two reparses, incorporating saved
/// `last_valid_anchor` identities so mid-edit blank names reconnect cleanly.
pub(crate) fn compute_rename_map(
    old_index: &BTreeMap<ElementId, ElementIdentity>,
    new_index: &BTreeMap<ElementId, ElementIdentity>,
    pending_anchors: &[ElementIdentity],
    explicit_hint: Option<&ExplicitRenameHint>,
) -> BTreeMap<ElementId, ElementId> {
    let mut rename_map: BTreeMap<ElementId, ElementId> = BTreeMap::new();
    let mut used_new: BTreeSet<ElementId> = BTreeSet::new();

    // Collect vanished IDs from old_index plus any pending tab anchors missing in new_index.
    let mut vanished: Vec<&ElementIdentity> = old_index
        .values()
        .filter(|ent| !new_index.contains_key(&ent.id))
        .collect();
    let mut seen_vanished: BTreeSet<&ElementId> = vanished.iter().map(|e| &e.id).collect();
    for anchor in pending_anchors {
        if !new_index.contains_key(&anchor.id) && seen_vanished.insert(&anchor.id) {
            vanished.push(anchor);
        }
    }

    let appeared: Vec<&ElementIdentity> = new_index
        .values()
        .filter(|ent| !old_index.contains_key(&ent.id))
        .collect();

    if vanished.is_empty() || appeared.is_empty() {
        return rename_map;
    }

    // Pass 1: explicit RenameElement command hint.
    if let Some(hint) = explicit_hint {
        for v in &vanished {
            if rename_map.contains_key(&v.id)
                || v.file != hint.file
                || v.id.short_name() != hint.old_name
            {
                continue;
            }
            if let Some(a) = appeared.iter().find(|a| {
                !used_new.contains(&a.id)
                    && a.file == hint.file
                    && a.id.short_name() == hint.new_name
                    && a.kind == v.kind
                    && a.parent_prefix == v.parent_prefix
            }) {
                rename_map.insert(v.id.clone(), a.id.clone());
                used_new.insert(a.id.clone());
            }
        }
    }

    // Pass 2: exact declaration span_start match in same (file, kind, parent_prefix).
    for v in &vanished {
        if rename_map.contains_key(&v.id) {
            continue;
        }
        let matches: Vec<&&ElementIdentity> = appeared
            .iter()
            .filter(|a| {
                !used_new.contains(&a.id)
                    && a.file == v.file
                    && a.kind == v.kind
                    && a.parent_prefix == v.parent_prefix
                    && a.span_start == v.span_start
            })
            .collect();
        if matches.len() == 1 {
            let target = matches[0];
            rename_map.insert(v.id.clone(), target.id.clone());
            used_new.insert(target.id.clone());
        }
    }

    // Pass 3: sibling_index match within same (file, kind, parent_prefix)
    // (handles cases where lines above were also edited).
    let mut unmatched_v_by_group: BTreeMap<(&str, ElementKindTag, &str), Vec<&ElementIdentity>> =
        BTreeMap::new();
    for v in &vanished {
        if !rename_map.contains_key(&v.id) {
            unmatched_v_by_group
                .entry((&v.file, v.kind, &v.parent_prefix))
                .or_default()
                .push(v);
        }
    }
    for ((file, kind, parent), vs) in unmatched_v_by_group {
        let mut group_appeared: Vec<&ElementIdentity> = appeared
            .iter()
            .copied()
            .filter(|a| {
                !used_new.contains(&a.id)
                    && a.file == file
                    && a.kind == kind
                    && a.parent_prefix == parent
            })
            .collect();
        if group_appeared.is_empty() {
            continue;
        }
        if vs.len() == 1 && group_appeared.len() == 1 {
            let v = vs[0];
            let a = group_appeared[0];
            rename_map.insert(v.id.clone(), a.id.clone());
            used_new.insert(a.id.clone());
            continue;
        }
        group_appeared.sort_by_key(|a| a.sibling_index);
        for v in vs {
            if let Some(a) = group_appeared
                .iter()
                .copied()
                .filter(|a| !used_new.contains(&a.id) && a.sibling_index == v.sibling_index)
                .min_by_key(|a| a.span_start.abs_diff(v.span_start))
            {
                rename_map.insert(v.id.clone(), a.id.clone());
                used_new.insert(a.id.clone());
            }
        }
    }

    // Pass 4: cascade parent prefix renames to child IDs present in new_index.
    let parent_pairs: Vec<(ElementId, ElementId)> = rename_map
        .iter()
        .map(|(old, new)| (old.clone(), new.clone()))
        .collect();
    for v in &vanished {
        if rename_map.contains_key(&v.id) {
            continue;
        }
        for (old_parent, new_parent) in &parent_pairs {
            let old_pfx = format!("{}::", old_parent.as_str());
            if let Some(rest) = v.id.as_str().strip_prefix(&old_pfx) {
                let candidate = ElementId::new(format!("{}::{rest}", new_parent.as_str()));
                if new_index.contains_key(&candidate) && !used_new.contains(&candidate) {
                    rename_map.insert(v.id.clone(), candidate.clone());
                    used_new.insert(candidate);
                    break;
                }
            }
        }
    }

    rename_map
}

fn remap_element_id(id: &ElementId, rename_map: &BTreeMap<ElementId, ElementId>) -> ElementId {
    if let Some(mapped) = rename_map.get(id) {
        return mapped.clone();
    }
    let raw = id.as_str();
    let mut best: Option<(&str, &str)> = None;
    for (old, new) in rename_map {
        let pfx = old.as_str();
        if raw.len() > pfx.len()
            && raw.starts_with(pfx)
            && raw[pfx.len()..].starts_with("::")
            && best.is_none_or(|(b, _)| pfx.len() > b.len())
        {
            best = Some((pfx, new.as_str()));
        }
    }
    if let Some((old_pfx, new_pfx)) = best {
        ElementId::new(format!("{new_pfx}{}", &raw[old_pfx.len()..]))
    } else {
        id.clone()
    }
}

fn remap_path_segment(seg: &str, rename_map: &BTreeMap<ElementId, ElementId>) -> String {
    let (base, suffix) = match seg.find('[') {
        Some(idx) => (&seg[..idx], &seg[idx..]),
        None => (seg, ""),
    };
    let mapped = remap_element_id(&ElementId::new(base), rename_map);
    format!("{}{suffix}", mapped.as_str())
}

pub(crate) fn remap_key_string(key: &str, rename_map: &BTreeMap<ElementId, ElementId>) -> String {
    if rename_map.is_empty() || key.is_empty() {
        return key.to_string();
    }
    if key.contains('/') {
        key.split('/')
            .map(|seg| remap_path_segment(seg, rename_map))
            .collect::<Vec<_>>()
            .join("/")
    } else {
        remap_path_segment(key, rename_map)
    }
}

fn remap_edge_key(key: &str, rename_map: &BTreeMap<ElementId, ElementId>) -> String {
    if let Some((lhs, rhs)) = key.split_once("->") {
        format!(
            "{}->{}",
            remap_key_string(lhs, rename_map),
            remap_key_string(rhs, rename_map)
        )
    } else {
        remap_key_string(key, rename_map)
    }
}

pub(crate) fn remap_instance_path(
    path: &InstancePath,
    rename_map: &BTreeMap<ElementId, ElementId>,
) -> InstancePath {
    InstancePath(
        path.0
            .iter()
            .map(|seg| ElementId::new(remap_path_segment(seg.as_str(), rename_map)))
            .collect(),
    )
}

pub(crate) fn remap_tab_overrides(
    tab: &mut ViewTabState,
    rename_map: &BTreeMap<ElementId, ElementId>,
) {
    if rename_map.is_empty() {
        return;
    }
    tab.node_positions = std::mem::take(&mut tab.node_positions)
        .into_iter()
        .map(|(k, v)| (remap_key_string(&k, rename_map), v))
        .collect();
    tab.node_size_overrides = std::mem::take(&mut tab.node_size_overrides)
        .into_iter()
        .map(|(k, v)| (remap_key_string(&k, rename_map), v))
        .collect();
    tab.port_overrides = std::mem::take(&mut tab.port_overrides)
        .into_iter()
        .map(|((nk, pn), v)| ((remap_key_string(&nk, rename_map), pn), v))
        .collect();
    tab.edge_overrides = std::mem::take(&mut tab.edge_overrides)
        .into_iter()
        .map(|(k, v)| (remap_edge_key(&k, rename_map), v))
        .collect();
    tab.edge_anchor_overrides = std::mem::take(&mut tab.edge_anchor_overrides)
        .into_iter()
        .map(|(k, v)| (remap_edge_key(&k, rename_map), v))
        .collect();

    if let Some(ref mut path) = tab.canvas.selected {
        *path = remap_instance_path(path, rename_map);
    }
    tab.canvas.selected_nodes = std::mem::take(&mut tab.canvas.selected_nodes)
        .into_iter()
        .map(|k| remap_key_string(&k, rename_map))
        .collect();
    if let Some((ref mut nk, _)) = tab.canvas.selected_port {
        *nk = remap_key_string(nk, rename_map);
    }
}

pub(crate) fn remap_selected_target(
    target: &mut SelectedTarget,
    rename_map: &BTreeMap<ElementId, ElementId>,
) {
    if rename_map.is_empty() {
        return;
    }
    match target {
        SelectedTarget::Element(id) => {
            *id = remap_element_id(id, rename_map);
        }
        SelectedTarget::Node { path, element_id } => {
            *path = remap_instance_path(path, rename_map);
            *element_id = remap_element_id(element_id, rename_map);
        }
        SelectedTarget::Port { node_key, .. } => {
            *node_key = remap_key_string(node_key, rename_map);
        }
        SelectedTarget::None | SelectedTarget::Edge { .. } | SelectedTarget::LibraryItem { .. } => {
        }
    }
}

fn find_nested_part_usage(usages: &[PartUsage], id: &ElementId) -> bool {
    usages
        .iter()
        .any(|u| &u.id == id || find_nested_part_usage(&u.nested_parts, id))
}

fn find_nested_action(actions: &[ActionNode], id: &ElementId) -> bool {
    actions
        .iter()
        .any(|a| &a.id == id || find_nested_action(&a.children, id))
}

fn find_nested_state(states: &[StateNode], id: &ElementId) -> bool {
    states
        .iter()
        .any(|s| &s.id == id || find_nested_state(&s.children, id))
}

pub(crate) fn scope_exists_in_graph(graph: &DefinitionGraph, scope: &ViewScope) -> bool {
    match scope {
        ViewScope::Workspace => true,
        ViewScope::SysmlView(vid) => graph.views.contains_key(vid),
        ViewScope::AdHocRoot(id) => {
            graph.packages.contains_key(id)
                || graph.part_defs.contains_key(id)
                || graph.port_defs.contains_key(id)
                || graph.top_level_parts.contains_key(id)
                || graph.actions.contains_key(id)
                || graph.states.contains_key(id)
                || graph.sequences.contains_key(id)
                || graph.requirements.contains_key(id)
                || graph.views.contains_key(id)
                || graph.generic_elements.contains_key(id)
                || graph
                    .part_defs
                    .values()
                    .any(|pd| find_nested_part_usage(&pd.parts, id))
                || graph
                    .top_level_parts
                    .values()
                    .any(|pu| find_nested_part_usage(&pu.nested_parts, id))
                || graph
                    .actions
                    .values()
                    .any(|a| find_nested_action(&a.children, id))
                || graph
                    .states
                    .values()
                    .any(|s| find_nested_state(&s.children, id))
        }
    }
}

pub(crate) fn nearest_existing_parent_scope(
    graph: &DefinitionGraph,
    scope: &ViewScope,
) -> (ViewScope, String) {
    let start_id = match scope {
        ViewScope::Workspace => return (ViewScope::Workspace, "Workspace".to_string()),
        ViewScope::SysmlView(id) | ViewScope::AdHocRoot(id) => id.as_str(),
    };
    let mut cur = start_id;
    while let Some((parent, _)) = cur.rsplit_once("::") {
        let pid = ElementId::new(parent);
        if graph.views.contains_key(&pid) {
            return (ViewScope::SysmlView(pid.clone()), pid.short_name().into());
        }
        let candidate = ViewScope::AdHocRoot(pid.clone());
        if scope_exists_in_graph(graph, &candidate) {
            return (candidate, pid.short_name().into());
        }
        cur = parent;
    }
    (ViewScope::Workspace, "Workspace".to_string())
}

pub(crate) fn has_syntax_errors_for_file(graph: &DefinitionGraph, file: Option<&str>) -> bool {
    graph.diagnostics.iter().any(|d| {
        !d.is_lint
            && d.severity == DiagnosticSeverity::Error
            && file.is_none_or(|f| d.span.file == f)
    })
}

/// Returns `true` when the declaration starting near `span_start` in `src` has a SysML v2
/// block/definition keyword whose name was temporarily erased (e.g. `part def  {`).
pub(crate) fn source_has_blank_declaration_near(src: &str, span_start: usize) -> bool {
    if span_start >= src.len() {
        return false;
    }
    let mut start = span_start;
    while !src.is_char_boundary(start) && start > 0 {
        start -= 1;
    }
    let rest = &src[start..];
    let head = rest.split(['{', ';', '\n']).next().unwrap_or("").trim();
    let after_vis = head
        .strip_prefix("private ")
        .or_else(|| head.strip_prefix("public "))
        .or_else(|| head.strip_prefix("protected "))
        .unwrap_or(head)
        .trim_start();
    let head_stripped = after_vis
        .strip_prefix("abstract ")
        .unwrap_or(after_vis)
        .trim();
    matches!(
        head_stripped,
        "package"
            | "library package"
            | "part def"
            | "part"
            | "port def"
            | "port"
            | "item def"
            | "item"
            | "action def"
            | "action"
            | "state def"
            | "state"
            | "requirement def"
            | "requirement"
            | "constraint def"
            | "constraint"
            | "calc def"
            | "calc"
            | "use case def"
            | "use case"
            | "view def"
            | "view"
            | "viewpoint def"
            | "viewpoint"
            | "concern def"
            | "concern"
            | "occurrence def"
            | "occurrence"
            | "interface def"
            | "interface"
            | "connection def"
            | "connection"
            | "allocation def"
            | "allocation"
            | "enum def"
            | "enumeration def"
            | "metadata def"
    )
}

pub(crate) fn scope_element_id(scope: &ViewScope) -> Option<&ElementId> {
    match scope {
        ViewScope::Workspace => None,
        ViewScope::SysmlView(id) | ViewScope::AdHocRoot(id) => Some(id),
    }
}

pub(crate) fn remap_view_scope(
    scope: &ViewScope,
    rename_map: &BTreeMap<ElementId, ElementId>,
) -> Option<(ViewScope, ElementId, ElementId)> {
    match scope {
        ViewScope::Workspace => None,
        ViewScope::SysmlView(id) => {
            let new_id = remap_element_id(id, rename_map);
            (new_id != *id).then(|| (ViewScope::SysmlView(new_id.clone()), id.clone(), new_id))
        }
        ViewScope::AdHocRoot(id) => {
            let new_id = remap_element_id(id, rename_map);
            (new_id != *id).then(|| (ViewScope::AdHocRoot(new_id.clone()), id.clone(), new_id))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use syssur_lang::SysmlEngine;

    fn parse(src: &str) -> DefinitionGraph {
        let mut files = BTreeMap::new();
        files.insert("m.sysml".to_string(), src.to_string());
        SysmlEngine::parse_workspace(&files).graph
    }

    #[test]
    fn compute_rename_map_tracks_span_sibling_pending_anchor_and_cascade() {
        let old_g = parse(
            "package Pkg {\n    part def OldBlock {\n        part sub;\n    }\n    part def Other;\n}\n",
        );
        let new_g = parse(
            "package Pkg {\n    part def NewBlock {\n        part sub;\n    }\n    part def Other;\n}\n",
        );
        let old_idx = build_element_index(&old_g);
        let new_idx = build_element_index(&new_g);
        let rmap = compute_rename_map(&old_idx, &new_idx, &[], None);
        assert_eq!(
            rmap.get(&ElementId::new("Pkg::OldBlock")),
            Some(&ElementId::new("Pkg::NewBlock"))
        );
        assert_eq!(
            rmap.get(&ElementId::new("Pkg::OldBlock::sub")),
            Some(&ElementId::new("Pkg::NewBlock::sub"))
        );

        // Simulate mid-edit blank name where old_index no longer has OldBlock, only anchor does.
        let mid_g = parse("package Pkg {\n    part def Other;\n}\n");
        let mid_idx = build_element_index(&mid_g);
        let anchor = old_idx
            .get(&ElementId::new("Pkg::OldBlock"))
            .cloned()
            .unwrap();
        let rmap_recover = compute_rename_map(&mid_idx, &new_idx, &[anchor], None);
        assert_eq!(
            rmap_recover.get(&ElementId::new("Pkg::OldBlock")),
            Some(&ElementId::new("Pkg::NewBlock"))
        );

        assert_eq!(
            remap_key_string("Pkg::OldBlock/Pkg::OldBlock::sub", &rmap),
            "Pkg::NewBlock/Pkg::NewBlock::sub"
        );
    }

    #[test]
    fn nearest_existing_parent_scope_walks_up_to_package_and_workspace() {
        let g = parse("package Pkg {\n    part def Parent;\n}\n");
        let (fallback, title) = nearest_existing_parent_scope(
            &g,
            &ViewScope::AdHocRoot(ElementId::new("Pkg::Parent::Gone")),
        );
        assert_eq!(
            fallback,
            ViewScope::AdHocRoot(ElementId::new("Pkg::Parent"))
        );
        assert_eq!(title, "Parent");

        let (pkg_fb, pkg_title) =
            nearest_existing_parent_scope(&g, &ViewScope::AdHocRoot(ElementId::new("Pkg::Gone")));
        assert_eq!(pkg_fb, ViewScope::AdHocRoot(ElementId::new("Pkg")));
        assert_eq!(pkg_title, "Pkg");

        let (ws_fb, ws_title) =
            nearest_existing_parent_scope(&g, &ViewScope::AdHocRoot(ElementId::new("NoPkg::Gone")));
        assert_eq!(ws_fb, ViewScope::Workspace);
        assert_eq!(ws_title, "Workspace");
    }
}
