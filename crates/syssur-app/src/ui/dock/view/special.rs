use super::*;

pub(super) fn show(viewer: &mut CenterTabViewer<'_>, ui: &mut Ui, tab_id: usize) -> bool {
    let non_canvas_mode = viewer
        .app
        .view_tabs
        .get(&tab_id)
        .map(|t| t.view_mode)
        .filter(|m| !m.is_diagram_canvas());
    if let Some(special_mode) = non_canvas_mode {
        let graph = &viewer.app.graph;
        let locale = viewer.app.settings.locale;
        let mut picked_id = None;
        let mut status_msg = None;
        if let Some(vtab) = viewer.app.view_tabs.get_mut(&tab_id) {
            match special_mode {
                TabViewMode::Browser => {
                    picked_id =
                        show_browser_view(ui, graph, &vtab.scope, &mut vtab.browser_state, locale);
                }
                TabViewMode::Grid => {
                    let act = show_grid_view(ui, graph, &vtab.scope, &mut vtab.grid_state);
                    picked_id = act.selected;
                    status_msg = act.status_msg;
                }
                TabViewMode::Geometry => {
                    picked_id =
                        show_geometry_view(ui, graph, &vtab.scope, &mut vtab.geometry_state);
                }
                TabViewMode::Heatmap => {
                    let act = show_heatmap_view(ui, graph, &vtab.scope, &mut vtab.heatmap_state);
                    picked_id = act.selected;
                    status_msg = act.status_msg;
                }
                TabViewMode::Flow => {
                    let act = show_flow_view(ui, graph, &vtab.scope, &mut vtab.flow_state);
                    picked_id = act.selected;
                    status_msg = act.status_msg;
                }
                TabViewMode::Analytics => {
                    let act =
                        show_analytics_view(ui, graph, &vtab.scope, &mut vtab.analytics_state);
                    picked_id = act.selected;
                    status_msg = act.status_msg;
                }
                _ => {}
            }
        }
        if let Some(msg) = status_msg {
            viewer.app.status_line = msg;
        }
        if let Some(elem_id) = picked_id {
            viewer.app.inspector.selected_target = SelectedTarget::Element(elem_id);
            viewer.app.inspector.tab = InspectorTab::Details;
        }
        return true;
    }

    false
}
