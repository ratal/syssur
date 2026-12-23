//! Single-row clickable Scope Pill and categorized View Selector popover
//! for the diagram tab toolbar.

mod options;
mod scope;
mod scope_pill;
mod view_popover;
mod widgets;

use std::collections::{BTreeMap, BTreeSet};

pub(crate) use scope::{scope_ancestor_chain, scope_direct_children};
pub(crate) use scope_pill::show_scope_pill;
pub(crate) use view_popover::show_view_selector_popover;

pub(crate) fn view_mode_meta(
    mode: crate::views::TabViewMode,
) -> (crate::ui::icons::UiIcon, crate::i18n::TextKey) {
    options::view_mode_meta(mode)
}

#[derive(Clone, Debug)]
pub(crate) struct ViewSelectorUiState {
    pub(crate) structural_open: bool,
    pub(crate) behavioural_open: bool,
    pub(crate) insight_open: bool,
    pub(crate) scope_expanded: BTreeSet<String>,
    pub(crate) scope_popup_open: BTreeMap<usize, bool>,
}

impl Default for ViewSelectorUiState {
    fn default() -> Self {
        Self {
            structural_open: true,
            behavioural_open: true,
            insight_open: true,
            scope_expanded: BTreeSet::new(),
            scope_popup_open: BTreeMap::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Locale;
    use crate::ui::theme::ThemePalette;
    use crate::views::{TabViewMode, ViewScope};
    use egui::{vec2, Pos2, Rect};
    use syssur_model::{
        ActionNode, ActionNodeKind, DefinitionGraph, ElementId, PackageNode, Span, ViewDef,
        ViewKind,
    };

    #[test]
    fn builds_scope_ancestor_chain_and_view_mode_round_trips() {
        let mut graph = DefinitionGraph::default();
        let pkg = ElementId::new("Pkg");
        graph.packages.insert(
            pkg.clone(),
            PackageNode {
                id: pkg.clone(),
                name: "Pkg".into(),
                imports: vec![],
                import_entries: vec![],
                is_library: false,
                is_standard: false,
                filter_exprs: vec![],
                filtered_members: vec![],
                span: Span::default(),
            },
        );
        let vid = ElementId::new("Pkg::overview");
        graph.views.insert(
            vid.clone(),
            ViewDef {
                id: vid.clone(),
                name: "overview".into(),
                kind: ViewKind::Interconnection,
                base_views: vec![],
                is_usage: true,
                doc: None,
                viewpoints: vec![],
                expose_patterns: vec![],
                element_filters: vec![],
                filter_expressions_raw: vec![],
                filter_exprs: vec![],
                rendering: None,
                layout_data: None,
                child_views: vec![],
                include_relationships: vec![],
                span: Span::default(),
            },
        );

        let chain = scope_ancestor_chain(&graph, &ViewScope::SysmlView(vid.clone()));
        assert_eq!(chain.len(), 3);
        assert_eq!(chain[0].2, ViewScope::Workspace);
        assert_eq!(chain[1].2, ViewScope::AdHocRoot(pkg));
        assert_eq!(chain[2].2, ViewScope::SysmlView(vid));
        assert_eq!(chain[2].1, "view");

        assert!(TabViewMode::UseCase.is_diagram_canvas());
        assert!(!TabViewMode::Heatmap.is_diagram_canvas());
        assert!(!TabViewMode::Flow.is_diagram_canvas());
        assert!(!TabViewMode::Analytics.is_diagram_canvas());
        assert_eq!(
            TabViewMode::from_view_kind(ViewKind::Interconnection).to_view_kind(),
            ViewKind::Interconnection
        );
    }

    #[test]
    fn scope_direct_children_navigates_hierarchy_and_excludes_stdlib_and_control_nodes() {
        use syssur_model::{FeatureOrigin, PartDef, PartUsage, StateNode};

        let mut graph = DefinitionGraph::default();
        let std_pkg = ElementId::new("ScalarValues");
        graph.packages.insert(
            std_pkg.clone(),
            PackageNode {
                id: std_pkg,
                name: "ScalarValues".into(),
                imports: vec![],
                import_entries: vec![],
                is_library: true,
                is_standard: true,
                filter_exprs: vec![],
                filtered_members: vec![],
                span: Span::default(),
            },
        );
        let root_pkg = ElementId::new("System");
        graph.packages.insert(
            root_pkg.clone(),
            PackageNode {
                id: root_pkg.clone(),
                name: "System".into(),
                imports: vec![],
                import_entries: vec![],
                is_library: false,
                is_standard: false,
                filter_exprs: vec![],
                filtered_members: vec![],
                span: Span::default(),
            },
        );
        let sub_pkg = ElementId::new("System::Sub");
        graph.packages.insert(
            sub_pkg.clone(),
            PackageNode {
                id: sub_pkg.clone(),
                name: "Sub".into(),
                imports: vec![],
                import_entries: vec![],
                is_library: false,
                is_standard: false,
                filter_exprs: vec![],
                filtered_members: vec![],
                span: Span::default(),
            },
        );
        let vehicle_id = ElementId::new("System::Sub::Vehicle");
        graph.part_defs.insert(
            vehicle_id.clone(),
            PartDef {
                id: vehicle_id.clone(),
                name: "Vehicle".into(),
                specializes: vec![],
                ports: vec![],
                parts: vec![PartUsage {
                    id: ElementId::new("System::Sub::Vehicle::wheel"),
                    name: "wheel".into(),
                    type_def: None,
                    multiplicity: None,
                    origin: FeatureOrigin::Owned,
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
        let act_id = ElementId::new("System::Run");
        graph.actions.insert(
            act_id.clone(),
            ActionNode {
                id: act_id.clone(),
                name: "Run".into(),
                kind: ActionNodeKind::Action,
                is_def: true,
                type_def: None,
                specializes: vec![],
                params: vec![],
                detail: None,
                return_param: None,
                doc: None,
                children: vec![
                    ActionNode {
                        id: ElementId::new("System::Run::step"),
                        name: "step".into(),
                        kind: ActionNodeKind::Action,
                        is_def: false,
                        type_def: None,
                        specializes: vec![],
                        params: vec![],
                        detail: None,
                        return_param: None,
                        doc: None,
                        children: vec![],
                        span: Span::default(),
                    },
                    ActionNode {
                        id: ElementId::new("System::Run::start"),
                        name: "start".into(),
                        kind: ActionNodeKind::Start,
                        is_def: false,
                        type_def: None,
                        specializes: vec![],
                        params: vec![],
                        detail: None,
                        return_param: None,
                        doc: None,
                        children: vec![],
                        span: Span::default(),
                    },
                ],
                span: Span::default(),
            },
        );
        let st_id = ElementId::new("System::Mode");
        graph.states.insert(
            st_id.clone(),
            StateNode {
                id: st_id.clone(),
                name: "Mode".into(),
                is_def: true,
                type_def: None,
                specializes: vec![],
                is_parallel: false,
                entry_action: None,
                do_action: None,
                exit_action: None,
                owned_features: vec![],
                doc: None,
                children: vec![StateNode {
                    id: ElementId::new("System::Mode::Idle"),
                    name: "Idle".into(),
                    is_def: false,
                    type_def: None,
                    specializes: vec![],
                    is_parallel: false,
                    entry_action: None,
                    do_action: None,
                    exit_action: None,
                    owned_features: vec![],
                    doc: None,
                    children: vec![],
                    span: Span::default(),
                }],
                span: Span::default(),
            },
        );
        let parent_view = ElementId::new("System::overview");
        let child_view = ElementId::new("System::overview::detail");
        graph.views.insert(
            child_view.clone(),
            ViewDef {
                id: child_view.clone(),
                name: "detail".into(),
                kind: ViewKind::Interconnection,
                base_views: vec![],
                is_usage: true,
                doc: None,
                viewpoints: vec![],
                expose_patterns: vec![],
                element_filters: vec![],
                filter_expressions_raw: vec![],
                filter_exprs: vec![],
                rendering: None,
                layout_data: None,
                child_views: vec![],
                include_relationships: vec![],
                span: Span::default(),
            },
        );
        graph.views.insert(
            parent_view.clone(),
            ViewDef {
                id: parent_view.clone(),
                name: "overview".into(),
                kind: ViewKind::General,
                base_views: vec![],
                is_usage: true,
                doc: None,
                viewpoints: vec![],
                expose_patterns: vec![],
                element_filters: vec![],
                filter_expressions_raw: vec![],
                filter_exprs: vec![],
                rendering: None,
                layout_data: None,
                child_views: vec![child_view.clone()],
                include_relationships: vec![],
                span: Span::default(),
            },
        );

        let ws_children = scope_direct_children(&graph, &ViewScope::Workspace);
        assert_eq!(ws_children.len(), 1);
        assert_eq!(ws_children[0].label, "System");
        assert!(ws_children[0].has_children);

        let sys_children = scope_direct_children(&graph, &ViewScope::AdHocRoot(root_pkg));
        let sys_labels: Vec<_> = sys_children
            .iter()
            .map(|c| (c.label.as_str(), c.tag.as_str(), c.has_children))
            .collect();
        assert_eq!(
            sys_labels,
            vec![
                ("Sub", "pkg", true),
                ("overview", "view", true),
                ("Run", "action", true),
                ("Mode", "state", true),
            ]
        );

        let veh_children = scope_direct_children(&graph, &ViewScope::AdHocRoot(vehicle_id));
        assert_eq!(veh_children.len(), 1);
        assert_eq!(veh_children[0].label, "wheel");
        assert_eq!(veh_children[0].tag, "part");
        assert!(!veh_children[0].has_children);

        let run_children = scope_direct_children(&graph, &ViewScope::AdHocRoot(act_id));
        assert_eq!(run_children.len(), 1);
        assert_eq!(run_children[0].label, "step");

        let mode_children = scope_direct_children(&graph, &ViewScope::AdHocRoot(st_id));
        assert_eq!(mode_children.len(), 1);
        assert_eq!(mode_children[0].label, "Idle");

        let view_children = scope_direct_children(&graph, &ViewScope::SysmlView(parent_view));
        assert_eq!(view_children.len(), 1);
        assert_eq!(view_children[0].scope, ViewScope::SysmlView(child_view));
        assert_eq!(
            view_children[0].preferred_mode,
            Some(TabViewMode::Interconnection)
        );
    }

    #[test]
    fn scope_pill_popup_height_grows_dynamically_when_expanded() {
        let mut graph = DefinitionGraph::default();
        for i in 0..12 {
            let name = format!("Pkg{i:02}");
            let id = ElementId::new(&name);
            graph.packages.insert(
                id.clone(),
                PackageNode {
                    id,
                    name,
                    imports: vec![],
                    import_entries: vec![],
                    is_library: false,
                    is_standard: false,
                    filter_exprs: vec![],
                    filtered_members: vec![],
                    span: Span::default(),
                },
            );
        }

        let ctx = egui::Context::default();
        let palette = ThemePalette::from_visuals(&ctx.style_of(egui::Theme::Dark).visuals);
        let mut selector_state = ViewSelectorUiState::default();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900.0, 700.0))),
            ..Default::default()
        };

        let mut popup_id = egui::Id::NULL;
        let run_frame = |selector_state: &mut ViewSelectorUiState,
                         popup_id_out: &mut egui::Id,
                         open_popup: bool| {
            let mut out = ctx.run_ui(raw.clone(), |ui| {
                egui::Panel::top("test_toolbar").show(ui, |ui| {
                    let pid = ui.scope_id().with(("scope_pill_popup", 0usize));
                    *popup_id_out = pid;
                    if open_popup {
                        egui::Popup::open_id(ui.ctx(), pid);
                    }
                    let _ = show_scope_pill(
                        ui,
                        0,
                        &graph,
                        &ViewScope::Workspace,
                        selector_state,
                        Locale::En,
                        &palette,
                    );
                });
            });
            out.textures_delta.clear();
        };

        // Initial open with collapsed Workspace row.
        run_frame(&mut selector_state, &mut popup_id, true);
        run_frame(&mut selector_state, &mut popup_id, false);
        let collapsed_h = ctx
            .read_response(popup_id)
            .expect("collapsed popup response")
            .rect
            .height();

        // Expand Workspace to reveal 12 packages.
        selector_state
            .scope_expanded
            .insert("__workspace__".to_string());
        run_frame(&mut selector_state, &mut popup_id, false);
        run_frame(&mut selector_state, &mut popup_id, false);
        let expanded_h = ctx
            .read_response(popup_id)
            .expect("expanded popup response")
            .rect
            .height();

        assert!(
            expanded_h > collapsed_h + 150.0,
            "expected popup to grow dynamically on expand (collapsed={collapsed_h}, expanded={expanded_h})"
        );
        assert!(
            expanded_h <= 660.0,
            "expected expanded popup height to stay capped within viewport (expanded={expanded_h})"
        );
    }
}
