//! Pure data model, hierarchy tree builder, link roll-up, and CSV/Markdown exporters
//! for the hierarchical collapsible Relationship Heatmap Matrix.

use super::super::ViewScope;
use std::collections::{BTreeMap, BTreeSet};
use syssur_model::{DefinitionGraph, ElementId, RelationshipKind, SysmlElementKind};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum HeatmapPreset {
    #[default]
    All,
    Allocations,
    SatisfyVerify,
    ConnectionsFlows,
    StructureTyping,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum HeatmapAxisFilter {
    #[default]
    All,
    Requirements,
    Parts,
    Actions,
    States,
    UseCases,
}

impl HeatmapAxisFilter {
    pub(super) const ALL: [Self; 6] = [
        Self::All,
        Self::Requirements,
        Self::Parts,
        Self::Actions,
        Self::States,
        Self::UseCases,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Requirements => "Requirements",
            Self::Parts => "Parts",
            Self::Actions => "Actions",
            Self::States => "States",
            Self::UseCases => "Use Cases",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum HeatmapRelFilter {
    #[default]
    All,
    Allocate,
    Satisfy,
    Verify,
    Connection,
    Interface,
    Flow,
    Specialization,
    FeatureTyping,
    Dependency,
    Import,
}

impl HeatmapRelFilter {
    pub(super) const ALL: [Self; 11] = [
        Self::All,
        Self::Allocate,
        Self::Satisfy,
        Self::Verify,
        Self::Connection,
        Self::Interface,
        Self::Flow,
        Self::Specialization,
        Self::FeatureTyping,
        Self::Dependency,
        Self::Import,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Allocate => "Allocate",
            Self::Satisfy => "Satisfy",
            Self::Verify => "Verify",
            Self::Connection => "Connection",
            Self::Interface => "Interface",
            Self::Flow => "Flow",
            Self::Specialization => "Specialization",
            Self::FeatureTyping => "Typing",
            Self::Dependency => "Dependency",
            Self::Import => "Import",
        }
    }

    fn matches(self, kind: RelationshipKind) -> bool {
        match self {
            Self::All => true,
            Self::Allocate => kind == RelationshipKind::Allocate,
            Self::Satisfy => kind == RelationshipKind::Satisfy,
            Self::Verify => kind == RelationshipKind::Verify,
            Self::Connection => kind == RelationshipKind::Connection,
            Self::Interface => kind == RelationshipKind::Interface,
            Self::Flow => matches!(
                kind,
                RelationshipKind::Flow | RelationshipKind::SuccessionFlow
            ),
            Self::Specialization => matches!(
                kind,
                RelationshipKind::Specialization | RelationshipKind::Redefinition
            ),
            Self::FeatureTyping => kind == RelationshipKind::FeatureTyping,
            Self::Dependency => kind == RelationshipKind::Dependency,
            Self::Import => kind == RelationshipKind::Import,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum HeatmapOrder {
    #[default]
    Hierarchy,
    MostLinked,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct HeatmapViewState {
    pub(crate) preset: HeatmapPreset,
    pub(crate) row_filter: HeatmapAxisFilter,
    pub(crate) col_filter: HeatmapAxisFilter,
    pub(crate) rel_filter: HeatmapRelFilter,
    pub(crate) order: HeatmapOrder,
    pub(crate) hide_empty: bool,
    pub(crate) expanded_rows: BTreeSet<ElementId>,
    pub(crate) expanded_cols: BTreeSet<ElementId>,
    pub(crate) initialized_scope: Option<String>,
}

impl HeatmapViewState {
    pub(crate) fn apply_preset(&mut self, preset: HeatmapPreset) {
        self.preset = preset;
        match preset {
            HeatmapPreset::All => {
                self.row_filter = HeatmapAxisFilter::All;
                self.col_filter = HeatmapAxisFilter::All;
                self.rel_filter = HeatmapRelFilter::All;
            }
            HeatmapPreset::Allocations => {
                self.row_filter = HeatmapAxisFilter::All;
                self.col_filter = HeatmapAxisFilter::Parts;
                self.rel_filter = HeatmapRelFilter::Allocate;
            }
            HeatmapPreset::SatisfyVerify => {
                self.row_filter = HeatmapAxisFilter::Requirements;
                self.col_filter = HeatmapAxisFilter::All;
                self.rel_filter = HeatmapRelFilter::All;
            }
            HeatmapPreset::ConnectionsFlows => {
                self.row_filter = HeatmapAxisFilter::Parts;
                self.col_filter = HeatmapAxisFilter::Parts;
                self.rel_filter = HeatmapRelFilter::Connection;
            }
            HeatmapPreset::StructureTyping => {
                self.row_filter = HeatmapAxisFilter::Parts;
                self.col_filter = HeatmapAxisFilter::Parts;
                self.rel_filter = HeatmapRelFilter::FeatureTyping;
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct HeatmapAction {
    pub(crate) selected: Option<ElementId>,
    pub(crate) status_msg: Option<String>,
}

#[derive(Clone, Debug)]
struct ElemEntry {
    id: ElementId,
    label: String,
    axis_kind: HeatmapAxisFilter,
    is_container: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct HeatmapNode {
    pub(crate) id: ElementId,
    pub(crate) label: String,
    pub(crate) depth: usize,
    pub(crate) has_children: bool,
    pub(crate) is_expanded: bool,
    pub(crate) child_count: usize,
    pub(crate) subtree_ids: BTreeSet<ElementId>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct HeatmapCell {
    pub(crate) count: usize,
    pub(crate) samples: Vec<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct HeatmapModel {
    pub(crate) rows: Vec<HeatmapNode>,
    pub(crate) cols: Vec<HeatmapNode>,
    pub(crate) cells: Vec<Vec<HeatmapCell>>,
    pub(crate) row_totals: Vec<usize>,
    pub(crate) col_totals: Vec<usize>,
    pub(crate) max_count: usize,
    pub(crate) total_links: usize,
    pub(crate) all_containers: BTreeSet<ElementId>,
}

#[derive(Clone, Debug)]
struct DirectedLink {
    src: ElementId,
    dst: ElementId,
    kind: RelationshipKind,
}

fn scope_key(scope: &ViewScope) -> String {
    match scope {
        ViewScope::Workspace => "workspace".to_string(),
        ViewScope::AdHocRoot(id) => format!("root:{}", id.as_str()),
        ViewScope::SysmlView(id) => format!("view:{}", id.as_str()),
    }
}

fn is_stdlib(stdlib_pkgs: &BTreeSet<&str>, id: &ElementId) -> bool {
    let s = id.as_str();
    stdlib_pkgs
        .iter()
        .any(|p| s == *p || s.starts_with(&format!("{p}::")))
}

fn in_scope(id: &ElementId, scope: &ViewScope, stdlib_pkgs: &BTreeSet<&str>) -> bool {
    if is_stdlib(stdlib_pkgs, id) {
        return false;
    }
    match scope {
        ViewScope::Workspace | ViewScope::SysmlView(_) => true,
        ViewScope::AdHocRoot(root) => {
            let rs = root.as_str();
            id.as_str() == rs || id.as_str().starts_with(&format!("{rs}::"))
        }
    }
}

fn resolve_elem_by_path(
    path: &str,
    entries: &BTreeMap<ElementId, ElemEntry>,
    short_index: &BTreeMap<String, ElementId>,
) -> Option<ElementId> {
    let exact = ElementId::new(path);
    if entries.contains_key(&exact) {
        return Some(exact);
    }
    let owner_part = path.split('.').next().unwrap_or(path);
    let owner_id = ElementId::new(owner_part);
    if entries.contains_key(&owner_id) {
        return Some(owner_id);
    }
    let leaf = owner_part.rsplit("::").next().unwrap_or(owner_part);
    short_index.get(leaf).cloned()
}

fn collect_entries(
    graph: &DefinitionGraph,
    scope: &ViewScope,
) -> (BTreeMap<ElementId, ElemEntry>, BTreeMap<String, ElementId>) {
    let stdlib_pkgs: BTreeSet<&str> = graph
        .packages
        .values()
        .filter(|p| p.is_library && p.is_standard)
        .map(|p| p.id.as_str())
        .collect();

    let mut entries: BTreeMap<ElementId, ElemEntry> = BTreeMap::new();
    let mut insert = |id: ElementId, label: String, axis: HeatmapAxisFilter, cont: bool| {
        if in_scope(&id, scope, &stdlib_pkgs) {
            entries.entry(id.clone()).or_insert(ElemEntry {
                id,
                label,
                axis_kind: axis,
                is_container: cont,
            });
        }
    };

    for pkg in graph.packages.values() {
        insert(
            pkg.id.clone(),
            pkg.name.clone(),
            HeatmapAxisFilter::All,
            true,
        );
    }
    for pd in graph.part_defs.values() {
        insert(
            pd.id.clone(),
            pd.name.clone(),
            HeatmapAxisFilter::Parts,
            !pd.parts.is_empty(),
        );
        for p in &pd.parts {
            insert(
                p.id.clone(),
                p.name.clone(),
                HeatmapAxisFilter::Parts,
                !p.nested_parts.is_empty(),
            );
        }
    }
    for pu in graph.top_level_parts.values() {
        insert(
            pu.id.clone(),
            pu.name.clone(),
            HeatmapAxisFilter::Parts,
            !pu.nested_parts.is_empty(),
        );
        for np in &pu.nested_parts {
            insert(
                np.id.clone(),
                np.name.clone(),
                HeatmapAxisFilter::Parts,
                !np.nested_parts.is_empty(),
            );
        }
    }
    for req in graph.requirements.values() {
        insert(
            req.id.clone(),
            req.name.clone(),
            HeatmapAxisFilter::Requirements,
            !req.children.is_empty(),
        );
    }
    for act in graph.actions.values() {
        insert(
            act.id.clone(),
            act.name.clone(),
            HeatmapAxisFilter::Actions,
            !act.children.is_empty(),
        );
    }
    for st in graph.states.values() {
        insert(
            st.id.clone(),
            st.name.clone(),
            HeatmapAxisFilter::States,
            !st.children.is_empty(),
        );
    }
    for elem in graph.generic_elements.values() {
        let axis = match elem.kind {
            SysmlElementKind::UseCase
            | SysmlElementKind::IncludeUseCase
            | SysmlElementKind::Case
            | SysmlElementKind::Actor => HeatmapAxisFilter::UseCases,
            _ => HeatmapAxisFilter::All,
        };
        insert(elem.id.clone(), elem.name.clone(), axis, false);
    }

    let mut short_index: BTreeMap<String, ElementId> = BTreeMap::new();
    for entry in entries.values() {
        short_index
            .entry(entry.label.clone())
            .or_insert_with(|| entry.id.clone());
    }
    (entries, short_index)
}

fn collect_links(
    graph: &DefinitionGraph,
    entries: &BTreeMap<ElementId, ElemEntry>,
    short_index: &BTreeMap<String, ElementId>,
    preset: HeatmapPreset,
    rel_filter: HeatmapRelFilter,
) -> Vec<DirectedLink> {
    let allow_kind = |k: RelationshipKind| -> bool {
        if preset == HeatmapPreset::SatisfyVerify {
            matches!(k, RelationshipKind::Satisfy | RelationshipKind::Verify)
        } else if preset == HeatmapPreset::ConnectionsFlows {
            matches!(
                k,
                RelationshipKind::Connection
                    | RelationshipKind::Interface
                    | RelationshipKind::Flow
                    | RelationshipKind::SuccessionFlow
            )
        } else {
            rel_filter.matches(k)
        }
    };

    let mut links = Vec::new();
    for conn in &graph.connections {
        if allow_kind(conn.kind) {
            if let (Some(src), Some(dst)) = (
                resolve_elem_by_path(&conn.source_path, entries, short_index),
                resolve_elem_by_path(&conn.target_path, entries, short_index),
            ) {
                links.push(DirectedLink {
                    src,
                    dst,
                    kind: conn.kind,
                });
            }
        }
    }
    for tl in &graph.trace_links {
        if allow_kind(tl.kind) {
            if let (Some(src), Some(dst)) = (
                resolve_elem_by_path(tl.requirement.as_str(), entries, short_index),
                resolve_elem_by_path(&tl.target, entries, short_index),
            ) {
                links.push(DirectedLink {
                    src,
                    dst,
                    kind: tl.kind,
                });
            }
        }
    }
    for pd in graph.part_defs.values() {
        if allow_kind(RelationshipKind::Specialization) {
            for sp in &pd.specializes {
                if let Some(dst) = resolve_elem_by_path(sp.as_str(), entries, short_index) {
                    if entries.contains_key(&pd.id) {
                        links.push(DirectedLink {
                            src: pd.id.clone(),
                            dst,
                            kind: RelationshipKind::Specialization,
                        });
                    }
                }
            }
        }
        if allow_kind(RelationshipKind::FeatureTyping) {
            for p in &pd.parts {
                if let Some(ref td) = p.type_def {
                    if let Some(dst) = resolve_elem_by_path(td.as_str(), entries, short_index) {
                        if entries.contains_key(&p.id) {
                            links.push(DirectedLink {
                                src: p.id.clone(),
                                dst,
                                kind: RelationshipKind::FeatureTyping,
                            });
                        }
                    }
                }
            }
        }
    }
    for pu in graph.top_level_parts.values() {
        if allow_kind(RelationshipKind::FeatureTyping) {
            if let Some(ref td) = pu.type_def {
                if let Some(dst) = resolve_elem_by_path(td.as_str(), entries, short_index) {
                    if entries.contains_key(&pu.id) {
                        links.push(DirectedLink {
                            src: pu.id.clone(),
                            dst,
                            kind: RelationshipKind::FeatureTyping,
                        });
                    }
                }
            }
        }
    }
    if allow_kind(RelationshipKind::Import) {
        for pkg in graph.packages.values() {
            for imp in &pkg.import_entries {
                let target = imp.target.trim_end_matches("::**").trim_end_matches("::*");
                if let Some(dst) = resolve_elem_by_path(target, entries, short_index) {
                    if entries.contains_key(&pkg.id) && dst != pkg.id {
                        links.push(DirectedLink {
                            src: pkg.id.clone(),
                            dst,
                            kind: RelationshipKind::Import,
                        });
                    }
                }
            }
        }
    }
    links
}

fn build_axis_tree(
    entries: &BTreeMap<ElementId, ElemEntry>,
    filter: HeatmapAxisFilter,
    expanded: &BTreeSet<ElementId>,
) -> (Vec<HeatmapNode>, BTreeSet<ElementId>) {
    let keep: BTreeSet<ElementId> = entries
        .values()
        .filter(|e| {
            filter == HeatmapAxisFilter::All
                || e.axis_kind == filter
                || (e.is_container
                    && entries.values().any(|c| {
                        c.axis_kind == filter
                            && c.id.as_str().starts_with(&format!("{}::", e.id.as_str()))
                    }))
        })
        .map(|e| e.id.clone())
        .collect();

    let mut children_map: BTreeMap<Option<ElementId>, Vec<ElementId>> = BTreeMap::new();
    let mut subtree_map: BTreeMap<ElementId, BTreeSet<ElementId>> = BTreeMap::new();

    for id in &keep {
        let mut parent = None;
        let mut parts = id.as_str();
        while let Some((prefix, _)) = parts.rsplit_once("::") {
            let pid = ElementId::new(prefix);
            if keep.contains(&pid) {
                parent = Some(pid);
                break;
            }
            parts = prefix;
        }
        children_map.entry(parent).or_default().push(id.clone());
        subtree_map
            .entry(id.clone())
            .or_default()
            .insert(id.clone());
    }

    let all_containers: BTreeSet<ElementId> = children_map
        .iter()
        .filter_map(|(k, v)| k.as_ref().filter(|_| !v.is_empty()).cloned())
        .collect();

    let mut ids_by_depth: Vec<ElementId> = keep.iter().cloned().collect();
    ids_by_depth.sort_by_key(|a| std::cmp::Reverse(a.as_str().len()));
    for id in ids_by_depth {
        if let Some(subs) = subtree_map.get(&id).cloned() {
            let mut parts = id.as_str();
            while let Some((prefix, _)) = parts.rsplit_once("::") {
                let pid = ElementId::new(prefix);
                if keep.contains(&pid) {
                    subtree_map.entry(pid).or_default().extend(subs.clone());
                }
                parts = prefix;
            }
        }
    }

    fn walk(
        parent: &Option<ElementId>,
        depth: usize,
        entries: &BTreeMap<ElementId, ElemEntry>,
        children_map: &BTreeMap<Option<ElementId>, Vec<ElementId>>,
        subtree_map: &BTreeMap<ElementId, BTreeSet<ElementId>>,
        expanded: &BTreeSet<ElementId>,
        out: &mut Vec<HeatmapNode>,
    ) {
        let Some(children) = children_map.get(parent) else {
            return;
        };
        for id in children {
            let entry = &entries[id];
            let child_list = children_map.get(&Some(id.clone()));
            let has_children = child_list.is_some_and(|c| !c.is_empty());
            let is_expanded = has_children && expanded.contains(id);
            let subtree_ids = subtree_map.get(id).cloned().unwrap_or_default();
            out.push(HeatmapNode {
                id: id.clone(),
                label: entry.label.clone(),
                depth,
                has_children,
                is_expanded,
                child_count: subtree_ids.len().saturating_sub(1),
                subtree_ids,
            });
            if is_expanded {
                walk(
                    &Some(id.clone()),
                    depth + 1,
                    entries,
                    children_map,
                    subtree_map,
                    expanded,
                    out,
                );
            }
        }
    }

    let mut nodes = Vec::new();
    walk(
        &None,
        0,
        entries,
        &children_map,
        &subtree_map,
        expanded,
        &mut nodes,
    );
    (nodes, all_containers)
}

fn aggregate_cells(
    rows: &[HeatmapNode],
    cols: &[HeatmapNode],
    links: &[DirectedLink],
) -> (Vec<Vec<HeatmapCell>>, Vec<usize>, Vec<usize>) {
    let mut cells = vec![vec![HeatmapCell::default(); cols.len()]; rows.len()];
    for link in links {
        for (ri, r) in rows.iter().enumerate() {
            if !r.subtree_ids.contains(&link.src) && !r.subtree_ids.contains(&link.dst) {
                continue;
            }
            for (ci, c) in cols.iter().enumerate() {
                let forward =
                    r.subtree_ids.contains(&link.src) && c.subtree_ids.contains(&link.dst);
                let reverse = r.subtree_ids.contains(&link.dst)
                    && c.subtree_ids.contains(&link.src)
                    && matches!(
                        link.kind,
                        RelationshipKind::Connection | RelationshipKind::Interface
                    );
                if forward || reverse {
                    let cell = &mut cells[ri][ci];
                    cell.count += 1;
                    if cell.samples.len() < 6 {
                        cell.samples.push(format!(
                            "{} -> {} ({:?})",
                            link.src.short_name(),
                            link.dst.short_name(),
                            link.kind
                        ));
                    }
                }
            }
        }
    }
    let row_totals: Vec<usize> = cells
        .iter()
        .map(|r| r.iter().map(|c| c.count).sum())
        .collect();
    let col_totals: Vec<usize> = (0..cols.len())
        .map(|ci| cells.iter().map(|r| r[ci].count).sum())
        .collect();
    (cells, row_totals, col_totals)
}

pub(crate) fn build_heatmap_model(
    graph: &DefinitionGraph,
    scope: &ViewScope,
    state: &mut HeatmapViewState,
) -> HeatmapModel {
    let sk = scope_key(scope);
    let (entries, short_index) = collect_entries(graph, scope);
    let links = collect_links(
        graph,
        &entries,
        &short_index,
        state.preset,
        state.rel_filter,
    );

    if state.initialized_scope.as_deref() != Some(sk.as_str()) {
        state.expanded_rows.clear();
        state.expanded_cols.clear();
        for pkg in graph.packages.values() {
            if !pkg.is_standard && !pkg.id.as_str().contains("::") {
                state.expanded_rows.insert(pkg.id.clone());
                state.expanded_cols.insert(pkg.id.clone());
            }
        }
        state.initialized_scope = Some(sk);
    }

    let (mut rows, row_containers) =
        build_axis_tree(&entries, state.row_filter, &state.expanded_rows);
    let (mut cols, col_containers) =
        build_axis_tree(&entries, state.col_filter, &state.expanded_cols);
    let mut all_containers = row_containers;
    all_containers.extend(col_containers);

    let (mut cells, mut row_totals, mut col_totals) = aggregate_cells(&rows, &cols, &links);

    if state.hide_empty {
        let keep_r: Vec<bool> = row_totals.iter().map(|&t| t > 0).collect();
        let keep_c: Vec<bool> = col_totals.iter().map(|&t| t > 0).collect();
        rows = rows
            .into_iter()
            .zip(keep_r)
            .filter_map(|(n, k)| k.then_some(n))
            .collect();
        cols = cols
            .into_iter()
            .zip(keep_c)
            .filter_map(|(n, k)| k.then_some(n))
            .collect();
        (cells, row_totals, col_totals) = aggregate_cells(&rows, &cols, &links);
    }

    if state.order == HeatmapOrder::MostLinked {
        let mut r_ord: Vec<usize> = (0..rows.len()).collect();
        r_ord.sort_by(|&a, &b| row_totals[b].cmp(&row_totals[a]));
        rows = r_ord.iter().map(|&i| rows[i].clone()).collect();
        row_totals = r_ord.iter().map(|&i| row_totals[i]).collect();
        let mut c_ord: Vec<usize> = (0..cols.len()).collect();
        c_ord.sort_by(|&a, &b| col_totals[b].cmp(&col_totals[a]));
        cols = c_ord.iter().map(|&i| cols[i].clone()).collect();
        col_totals = c_ord.iter().map(|&i| col_totals[i]).collect();
        cells = r_ord
            .iter()
            .map(|&ri| c_ord.iter().map(|&ci| cells[ri][ci].clone()).collect())
            .collect();
    }

    let max_count = cells
        .iter()
        .flat_map(|r| r.iter().map(|c| c.count))
        .max()
        .unwrap_or(0);

    HeatmapModel {
        rows,
        cols,
        cells,
        row_totals,
        col_totals,
        max_count,
        total_links: links.len(),
        all_containers,
    }
}

pub(crate) fn format_heatmap_csv(model: &HeatmapModel) -> String {
    let mut out = String::from("Row/Col");
    for c in &model.cols {
        out.push(',');
        out.push_str(&c.id.as_str().replace(',', "_"));
    }
    out.push('\n');
    for (ri, r) in model.rows.iter().enumerate() {
        out.push_str(&r.id.as_str().replace(',', "_"));
        for cell in model.cells[ri].iter().take(model.cols.len()) {
            out.push(',');
            out.push_str(&cell.count.to_string());
        }
        out.push('\n');
    }
    out
}

pub(crate) fn format_heatmap_markdown(model: &HeatmapModel) -> String {
    if model.cols.is_empty() {
        return "_No matching elements for heatmap._\n".to_string();
    }
    let mut out = String::from("| Row \\ Col |");
    for c in model.cols.iter().take(24) {
        out.push_str(&format!(" {} |", c.label));
    }
    out.push_str("\n|---|");
    for _ in model.cols.iter().take(24) {
        out.push_str("---|");
    }
    out.push('\n');
    for (ri, r) in model.rows.iter().enumerate().take(60) {
        out.push_str(&format!("| {} |", r.label));
        for cell in model.cells[ri].iter().take(model.cols.len().min(24)) {
            let cnt = cell.count;
            if cnt > 0 {
                out.push_str(&format!(" {cnt} |"));
            } else {
                out.push_str(" · |");
            }
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use syssur_model::{PackageNode, PartDef, PartUsage, Span, TraceLink};

    #[test]
    fn rolls_up_collapsed_counts_and_supports_allocation_preset() {
        let mut graph = DefinitionGraph::default();
        let pkg = ElementId::new("Sys");
        graph.packages.insert(
            pkg.clone(),
            PackageNode {
                id: pkg.clone(),
                name: "Sys".into(),
                imports: vec![],
                import_entries: vec![],
                is_library: false,
                is_standard: false,
                filter_exprs: vec![],
                filtered_members: vec![],
                span: Span::default(),
            },
        );
        let pd = ElementId::new("Sys::Controller");
        let p_sub = ElementId::new("Sys::Controller::cpu");
        graph.part_defs.insert(
            pd.clone(),
            PartDef {
                id: pd.clone(),
                name: "Controller".into(),
                specializes: vec![],
                ports: vec![],
                parts: vec![PartUsage {
                    id: p_sub.clone(),
                    name: "cpu".into(),
                    type_def: None,
                    multiplicity: None,
                    origin: syssur_model::FeatureOrigin::Owned,
                    ports: vec![],
                    nested_parts: vec![],
                    attributes: vec![],
                    owned_features: vec![],
                    doc: None,
                    span: Span::default(),
                }],
                attributes: vec![],
                attribute_usages: vec![],
                owned_features: vec![],
                doc: None,
                span: Span::default(),
            },
        );
        graph.trace_links.push(TraceLink {
            kind: RelationshipKind::Allocate,
            requirement: ElementId::new("Sys::Controller"),
            target: "Sys::Controller::cpu".into(),
            is_asserted: false,
            is_negated: false,
            span: Span::default(),
        });

        let mut state = HeatmapViewState::default();
        state.apply_preset(HeatmapPreset::Allocations);
        state.initialized_scope = Some("workspace".into());
        let collapsed = build_heatmap_model(&graph, &ViewScope::Workspace, &mut state);
        assert_eq!(collapsed.rows.len(), 1);
        assert_eq!(collapsed.total_links, 1);
        assert_eq!(collapsed.cells[0][0].count, 1);
        assert!(format_heatmap_csv(&collapsed).contains("Sys"));
        assert!(format_heatmap_markdown(&collapsed).contains("| Sys |"));

        state.expanded_rows.insert(pkg.clone());
        state.expanded_cols.insert(pkg);
        let expanded = build_heatmap_model(&graph, &ViewScope::Workspace, &mut state);
        assert!(expanded.rows.len() > 1);
    }
}
