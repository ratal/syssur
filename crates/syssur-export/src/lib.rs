//! Renders SysML v2 views to SVG, PNG, PlantUML and Mermaid.
//!
//! [`diagram`] builds a laid-out scene from a model graph and a view; the [`svg`] and
//! [`png`] renderers draw it. User-provided names are XML-escaped, and the same input
//! produces the same SVG on native and WebAssembly targets.

pub mod diagram;
pub mod mermaid;
pub mod plantuml;
pub mod png;
pub mod svg;
pub mod tabular;

pub use diagram::{
    build_layout_input_for_view, default_direction_for_view, production_for_metaclass,
    standard_view_allows_metaclass, standard_view_allows_relationship, NodeMeta, ViewScope,
};
pub use mermaid::export_mermaid;
pub use plantuml::export_plantuml;
pub use png::{export_png, parse_svg_tree, rasterize_svg_to_png_with_size, PngOptions};
pub use resvg::usvg;
pub use svg::{export_svg, SvgOptions};
pub use syssur_layout::{LayoutDirection, LayoutOverrides};
pub use tabular::{
    export_browser_markdown, export_browser_svg, export_grid_markdown, export_grid_svg,
};

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use syssur_layout::{compute_layout_with_full_overrides, LayoutInput, LayoutOutput};
use syssur_model::{DefinitionGraph, ElementId, ViewKind};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ExportTheme {
    #[default]
    Light,
    Dark,
}

#[derive(Clone, Debug)]
pub struct DiagramScene {
    pub title: String,
    pub view_kind: ViewKind,
    pub direction: LayoutDirection,
    pub input: LayoutInput,
    pub layout: LayoutOutput,
    pub meta: BTreeMap<String, NodeMeta>,
    pub notation: diagram::GraphicalScene,
}

pub fn saved_layout_for_scope(
    graph: &DefinitionGraph,
    scope: &ViewScope,
) -> Option<LayoutOverrides> {
    match scope {
        ViewScope::SysmlView(vid) => graph
            .views
            .get(vid)
            .and_then(|v| v.layout_data.as_deref())
            .and_then(|raw| LayoutOverrides::parse_dsl(raw).ok()),
        ViewScope::AdHocRoot(_) | ViewScope::Workspace => None,
    }
}

pub fn build_scene_for_scope(
    graph: &DefinitionGraph,
    scope: &ViewScope,
    view_kind: ViewKind,
    direction: LayoutDirection,
    title: impl Into<String>,
) -> DiagramScene {
    let overrides = saved_layout_for_scope(graph, scope).unwrap_or_default();
    let (input, meta) = build_layout_input_for_view(graph, scope, view_kind, direction);
    let layout = compute_layout_with_full_overrides(&input, &overrides);
    let notation = diagram::build_graphical_scene(graph, &input, &meta);
    DiagramScene {
        title: title.into(),
        view_kind,
        direction,
        input,
        layout,
        meta,
        notation,
    }
}

pub fn build_scene_for_scope_with_direction(
    graph: &DefinitionGraph,
    scope: &ViewScope,
    view_kind: ViewKind,
    direction_override: Option<LayoutDirection>,
    title: impl Into<String>,
) -> DiagramScene {
    let overrides = saved_layout_for_scope(graph, scope).unwrap_or_default();
    let direction = direction_override
        .or(overrides.direction)
        .unwrap_or_else(|| default_direction_for_view(view_kind));
    let (input, meta) = build_layout_input_for_view(graph, scope, view_kind, direction);
    let layout = compute_layout_with_full_overrides(&input, &overrides);
    let notation = diagram::build_graphical_scene(graph, &input, &meta);
    DiagramScene {
        title: title.into(),
        view_kind,
        direction,
        input,
        layout,
        meta,
        notation,
    }
}

pub fn list_exportable_views(graph: &DefinitionGraph) -> Vec<(String, ViewScope, ViewKind)> {
    let mut out: Vec<(String, ViewScope, ViewKind)> = graph
        .views
        .values()
        .filter(|v| v.is_usage)
        .map(|v| (v.name.clone(), ViewScope::SysmlView(v.id.clone()), v.kind))
        .collect();
    if out.is_empty() {
        out = graph
            .views
            .values()
            .map(|v| (v.name.clone(), ViewScope::SysmlView(v.id.clone()), v.kind))
            .collect();
    }
    if out.is_empty() {
        if let Some(pkg) = graph.packages.values().find(|p| !p.is_library) {
            out.push((
                pkg.name.clone(),
                ViewScope::AdHocRoot(pkg.id.clone()),
                ViewKind::General,
            ));
        }
    }
    out
}

pub fn resolve_view_scope(
    graph: &DefinitionGraph,
    view_query: Option<&str>,
) -> Result<(ViewScope, ViewKind, String), String> {
    if let Some(q_raw) = view_query.map(str::trim).filter(|s| !s.is_empty()) {
        if q_raw.eq_ignore_ascii_case("workspace") || q_raw == "*" {
            return Ok((
                ViewScope::Workspace,
                ViewKind::General,
                "Workspace".to_string(),
            ));
        }
        let qid = ElementId::new(q_raw);
        if let Some(v) = graph.views.get(&qid).or_else(|| {
            graph
                .views
                .values()
                .find(|v| v.name == q_raw || v.id.short_name() == q_raw)
        }) {
            return Ok((ViewScope::SysmlView(v.id.clone()), v.kind, v.name.clone()));
        }
        if let Some(p) = graph.packages.get(&qid).or_else(|| {
            graph
                .packages
                .values()
                .find(|p| p.name == q_raw || p.id.short_name() == q_raw)
        }) {
            return Ok((
                ViewScope::AdHocRoot(p.id.clone()),
                ViewKind::General,
                p.name.clone(),
            ));
        }
        if let Some(pd) = graph.part_defs.get(&qid).or_else(|| {
            graph
                .part_defs
                .values()
                .find(|p| p.name == q_raw || p.id.short_name() == q_raw)
        }) {
            return Ok((
                ViewScope::AdHocRoot(pd.id.clone()),
                ViewKind::Interconnection,
                pd.name.clone(),
            ));
        }
        if let Some(st) = graph.states.get(&qid).or_else(|| {
            graph
                .states
                .values()
                .find(|s| s.name == q_raw || s.id.short_name() == q_raw)
        }) {
            return Ok((
                ViewScope::AdHocRoot(st.id.clone()),
                ViewKind::StateTransition,
                st.name.clone(),
            ));
        }
        if let Some(act) = graph.actions.get(&qid).or_else(|| {
            graph
                .actions
                .values()
                .find(|a| a.name == q_raw || a.id.short_name() == q_raw)
        }) {
            return Ok((
                ViewScope::AdHocRoot(act.id.clone()),
                ViewKind::ActionFlow,
                act.name.clone(),
            ));
        }
        if let Some(seq) = graph.sequences.get(&qid).or_else(|| {
            graph
                .sequences
                .values()
                .find(|s| s.name == q_raw || s.id.short_name() == q_raw)
        }) {
            return Ok((
                ViewScope::AdHocRoot(seq.id.clone()),
                ViewKind::Sequence,
                seq.name.clone(),
            ));
        }
        return Err(format!("View or root element '{q_raw}' not found"));
    }

    if let Some((name, scope, kind)) = list_exportable_views(graph).into_iter().next() {
        return Ok((scope, kind, name));
    }
    Ok((
        ViewScope::AdHocRoot(ElementId::new("Model")),
        ViewKind::General,
        "Model".to_string(),
    ))
}
