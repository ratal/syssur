use super::*;

pub(super) struct CanvasViewRequests {
    pub(super) auto_layout_clicked: bool,
    pub(super) relayout_needed: bool,
    pub(super) save_layout_clicked: bool,
    pub(super) fit_needed: bool,
}

pub(super) fn show(
    viewer: &mut CenterTabViewer<'_>,
    ui: &mut Ui,
    tab_id: usize,
    requests: CanvasViewRequests,
) {
    let CanvasViewRequests {
        auto_layout_clicked,
        relayout_needed,
        save_layout_clicked,
        fit_needed,
    } = requests;
    let locale = viewer.app.settings.locale;
    let avail_for_layout = ui.available_size();
    if auto_layout_clicked {
        if let Some(vtab) = viewer.app.view_tabs.get_mut(&tab_id) {
            vtab.node_positions.clear();
            vtab.node_size_overrides.clear();
            vtab.port_overrides.clear();
            vtab.edge_overrides.clear();
            vtab.edge_anchor_overrides.clear();
            vtab.saved_aspect_ratio = None;
            if avail_for_layout.x > 64.0 && avail_for_layout.y > 64.0 {
                vtab.last_fit_viewport = avail_for_layout;
            }
            vtab.recompute_layout_only();
            vtab.needs_fit = true;
        }
    } else if relayout_needed {
        viewer.app.reparse_and_relayout();
    }
    if save_layout_clicked {
        viewer.app.save_tab_layout(tab_id);
    }
    if fit_needed {
        if let Some(vtab) = viewer.app.view_tabs.get_mut(&tab_id) {
            vtab.needs_fit = true;
        }
    }

    let active_file = viewer.app.active_file.clone();
    let remote_presences: Vec<syssur_collab::UserPresence> =
        viewer.app.collab.presences.values().cloned().collect();
    let package_names: Vec<String> = viewer
        .app
        .graph
        .packages
        .values()
        .map(|p| p.name.clone())
        .collect();
    let ctx = ui.ctx().clone();
    let maybe_action = if let Some(vtab) = viewer.app.view_tabs.get_mut(&tab_id) {
        let avail = ui.available_size();
        if avail.x > 64.0 && avail.y > 64.0 {
            if vtab.startup_autolayout_pending {
                let has_overrides = vtab.saved_layout_snapshot.is_some()
                    || !vtab.node_positions.is_empty()
                    || !vtab.node_size_overrides.is_empty()
                    || !vtab.port_overrides.is_empty()
                    || !vtab.edge_overrides.is_empty()
                    || !vtab.edge_anchor_overrides.is_empty();
                if has_overrides {
                    vtab.startup_autolayout_pending = false;
                } else if (avail - vtab.last_fit_viewport).length() > 4.0 {
                    vtab.node_positions.clear();
                    vtab.node_size_overrides.clear();
                    vtab.port_overrides.clear();
                    vtab.edge_overrides.clear();
                    vtab.edge_anchor_overrides.clear();
                    vtab.last_fit_viewport = avail;
                    vtab.recompute_layout_only();
                    vtab.canvas.fit_to_bounds(&vtab.layout, avail);
                    vtab.needs_fit = false;
                    vtab.startup_stable_frames = 0;
                } else {
                    vtab.startup_stable_frames = vtab.startup_stable_frames.saturating_add(1);
                    if vtab.startup_stable_frames >= 3 {
                        vtab.startup_autolayout_pending = false;
                    }
                }
            } else if vtab.needs_fit {
                vtab.canvas.fit_to_bounds(&vtab.layout, avail);
                vtab.last_fit_viewport = avail;
                vtab.needs_fit = false;
            }
        }
        let sim_anim = viewer.app.panels.simulation.canvas_animation();
        let preview_banner = vtab.preview_banner.map(|kind| match kind {
            crate::app::TabPreviewBanner::DraftPreview => tr(locale, TextKey::CanvasPreviewDraft),
            crate::app::TabPreviewBanner::PartialPreview => {
                tr(locale, TextKey::CanvasPreviewPartial)
            }
            crate::app::TabPreviewBanner::FrozenLastValid => {
                tr(locale, TextKey::CanvasPreviewFrozen)
            }
        });
        vtab.canvas.show(
            ui,
            &crate::canvas::CanvasViewInput {
                layout: &vtab.layout,
                meta_by_key: &vtab.node_meta,
                package_names: &package_names,
                view_kind: vtab.view_kind,
                direction: vtab.direction,
                active_file: &active_file,
                remote_presences: &remote_presences,
                view_title: &vtab.title,
                locale,
                sim_animation: sim_anim.as_ref(),
                preview_banner,
            },
            vtab.palette_open,
            &mut vtab.palette_search,
            &mut vtab.active_tool,
        )
    } else {
        None
    };

    if let Some(act) = maybe_action {
        viewer.app.handle_canvas_action(tab_id, act, &ctx);
    }
}
