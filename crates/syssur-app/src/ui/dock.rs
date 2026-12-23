use crate::app::{SyssurApp, WireMode};
use crate::i18n::{tr, TextKey};
use crate::ui::inspector::{InspectorTab, SelectedTarget};
use crate::ui::theme::ThemePalette;
use crate::ui::view_selector::{show_scope_pill, show_view_selector_popover};
use crate::views::{
    analytics::show_analytics_view, browser::show_browser_view, flow::show_flow_view,
    geometry::show_geometry_view, grid::show_grid_view, heatmap::show_heatmap_view, TabViewMode,
    ViewScope,
};
use egui::{Id, Ui, WidgetText};
use egui_dock::tab_viewer::OnCloseResponse;
use egui_dock::TabViewer;
use syssur_layout::LayoutDirection;
use syssur_model::ViewKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum CenterTab {
    View(usize),
    Traceability,
    Verification,
    Hara,
    Tara,
    Variability,
    Simulation,
    TradeStudies,
}

pub(crate) struct CenterTabViewer<'a> {
    pub(crate) app: &'a mut SyssurApp,
}

enum ToolbarExport {
    SaveSvg,
    SavePng,
    SavePlantUml,
    SaveMermaid,
    CopySvg,
    CopyPlantUml,
    CopyMermaid,
}

impl TabViewer for CenterTabViewer<'_> {
    type Tab = CenterTab;

    fn id(&mut self, tab: &mut Self::Tab) -> Id {
        Id::unique(tab)
    }

    fn title(&mut self, tab: &mut Self::Tab) -> WidgetText {
        let locale = self.app.settings.locale;
        match tab {
            CenterTab::View(id) => self
                .app
                .view_tabs
                .get(id)
                .map(|t| t.title.clone())
                .unwrap_or_else(|| tr(locale, TextKey::TabDiagram).to_string())
                .into(),
            CenterTab::Traceability => tr(locale, TextKey::TabTraceability).into(),
            CenterTab::Verification => tr(locale, TextKey::TabVerification).into(),
            CenterTab::Hara => tr(locale, TextKey::TabHara).into(),
            CenterTab::Tara => tr(locale, TextKey::TabTara).into(),
            CenterTab::Variability => tr(locale, TextKey::TabVariability).into(),
            CenterTab::Simulation => tr(locale, TextKey::TabSimulation).into(),
            CenterTab::TradeStudies => tr(locale, TextKey::TabTradeStudies).into(),
        }
    }

    fn on_close(&mut self, tab: &mut Self::Tab) -> OnCloseResponse {
        if let CenterTab::View(tab_id) = *tab {
            self.app.view_tabs.remove(&tab_id);
            if self.app.active_view_tab == Some(tab_id) {
                self.app.active_view_tab = None;
            }
        }
        OnCloseResponse::Close
    }

    fn ui(&mut self, ui: &mut Ui, tab: &mut Self::Tab) {
        let locale = self.app.settings.locale;
        match *tab {
            CenterTab::View(tab_id) => {
                self.app.active_view_tab = Some(tab_id);
                self.app.ensure_tab_layout(tab_id);
                let mut relayout_needed = false;
                let mut auto_layout_clicked = false;
                let mut save_layout_clicked = false;
                let mut fit_needed = false;
                let mut export_req: Option<ToolbarExport> = None;

                let mut scope_change_req: Option<(ViewScope, Option<TabViewMode>, String)> = None;
                let palette = ThemePalette::from_visuals(ui.visuals());

                if let Some(vtab) = self.app.view_tabs.get_mut(&tab_id) {
                    ui.horizontal_wrapped(|ui| {
                        if let Some(req) = show_scope_pill(
                            ui,
                            tab_id,
                            &self.app.graph,
                            &vtab.scope,
                            &mut self.app.view_selector,
                            locale,
                            &palette,
                        ) {
                            scope_change_req = Some(req);
                        }
                        if let Some(new_mode) = show_view_selector_popover(
                            ui,
                            tab_id,
                            vtab.view_mode,
                            &mut self.app.view_selector,
                            locale,
                            &palette,
                        ) {
                            vtab.set_view_mode(new_mode);
                            relayout_needed = true;
                            fit_needed = true;
                        }

                        let is_diagram_canvas =
                            !vtab.render_as_textual && vtab.view_mode.is_diagram_canvas();
                        if is_diagram_canvas {
                            ui.separator();
                            let dir_lbl = match vtab.direction {
                                LayoutDirection::TopToBottom => tr(locale, TextKey::OrientationTB),
                                LayoutDirection::LeftToRight => tr(locale, TextKey::OrientationLR),
                            };
                            if ui
                                .button(dir_lbl)
                                .on_hover_text(tr(locale, TextKey::ViewFlipOrientationTip))
                                .clicked()
                            {
                                vtab.direction = match vtab.direction {
                                    LayoutDirection::TopToBottom => LayoutDirection::LeftToRight,
                                    LayoutDirection::LeftToRight => LayoutDirection::TopToBottom,
                                };
                                relayout_needed = true;
                                fit_needed = true;
                            }

                            if ui.button(tr(locale, TextKey::AutoLayout)).clicked() {
                                auto_layout_clicked = true;
                            }
                            let dirty_layout = vtab.has_unsaved_layout_changes();
                            let save_lbl = if dirty_layout {
                                format!("{} *", tr(locale, TextKey::SaveLayout))
                            } else {
                                tr(locale, TextKey::SaveLayout).to_string()
                            };
                            let save_hint = match &vtab.scope {
                                ViewScope::SysmlView(_) => {
                                    tr(locale, TextKey::ViewSaveLayoutViewTip)
                                }
                                ViewScope::AdHocRoot(_) | ViewScope::Workspace => {
                                    tr(locale, TextKey::ViewSaveLayoutRootTip)
                                }
                            };
                            if ui.button(save_lbl).on_hover_text(save_hint).clicked() {
                                save_layout_clicked = true;
                            }
                            if ui.button(tr(locale, TextKey::Fit)).clicked() {
                                vtab.needs_fit = true;
                            }

                            ui.toggle_value(&mut vtab.palette_open, tr(locale, TextKey::Palette));

                            ui.separator();
                            ui.menu_button(tr(locale, TextKey::ExportMenu), |ui| {
                                if ui.button(tr(locale, TextKey::ExportSaveSvg)).clicked() {
                                    export_req = Some(ToolbarExport::SaveSvg);
                                    ui.close();
                                }
                                if ui.button(tr(locale, TextKey::ExportSavePng)).clicked() {
                                    export_req = Some(ToolbarExport::SavePng);
                                    ui.close();
                                }
                                if ui.button(tr(locale, TextKey::ExportSavePuml)).clicked() {
                                    export_req = Some(ToolbarExport::SavePlantUml);
                                    ui.close();
                                }
                                if ui.button(tr(locale, TextKey::ExportSaveMermaid)).clicked() {
                                    export_req = Some(ToolbarExport::SaveMermaid);
                                    ui.close();
                                }
                                ui.separator();
                                if ui.button(tr(locale, TextKey::ExportCopySvg)).clicked() {
                                    export_req = Some(ToolbarExport::CopySvg);
                                    ui.close();
                                }
                                if ui.button(tr(locale, TextKey::ExportCopyPuml)).clicked() {
                                    export_req = Some(ToolbarExport::CopyPlantUml);
                                    ui.close();
                                }
                                if ui.button(tr(locale, TextKey::ExportCopyMermaid)).clicked() {
                                    export_req = Some(ToolbarExport::CopyMermaid);
                                    ui.close();
                                }
                                ui.separator();
                                ui.horizontal(|ui| {
                                    ui.label(tr(locale, TextKey::ExportThemeLabel));
                                    ui.selectable_value(
                                        &mut self.app.modals.io.diagram_theme,
                                        syssur_export::ExportTheme::Light,
                                        tr(locale, TextKey::ExportThemeLight),
                                    );
                                    ui.selectable_value(
                                        &mut self.app.modals.io.diagram_theme,
                                        syssur_export::ExportTheme::Dark,
                                        tr(locale, TextKey::ExportThemeDark),
                                    );
                                });
                                ui.horizontal(|ui| {
                                    ui.label("PNG:");
                                    for sc in [1.0f32, 2.0, 3.0] {
                                        ui.selectable_value(
                                            &mut self.app.modals.io.png_scale,
                                            sc,
                                            format!("{}x", sc as u32),
                                        );
                                    }
                                });
                            });

                            if vtab.view_kind == ViewKind::Interconnection {
                                ui.separator();
                                ui.label(tr(locale, TextKey::Wire));
                                ui.selectable_value(
                                    &mut self.app.wire_mode,
                                    WireMode::Connect,
                                    "connect",
                                );
                                ui.selectable_value(
                                    &mut self.app.wire_mode,
                                    WireMode::Interface,
                                    "interface",
                                );
                            }
                        }
                    });
                    ui.separator();
                }

                if let Some((new_scope, maybe_mode, new_title)) = scope_change_req {
                    let saved_layout = match &new_scope {
                        ViewScope::SysmlView(vid) => self
                            .app
                            .graph
                            .views
                            .get(vid)
                            .and_then(|v| v.layout_data.clone()),
                        _ => None,
                    };
                    if let Some(vtab) = self.app.view_tabs.get_mut(&tab_id) {
                        vtab.scope = new_scope;
                        vtab.title = new_title;
                        if let Some(m) = maybe_mode {
                            vtab.set_view_mode(m);
                        }
                        vtab.hydrate_from_saved_layout(saved_layout.as_deref());
                        vtab.layout_dirty = true;
                        vtab.needs_fit = true;
                    }
                    relayout_needed = true;
                    fit_needed = true;
                }

                if let Some(req) = export_req {
                    if let Some(scene) = self.app.scene_for_tab(tab_id) {
                        let stem = crate::io::safe_diagram_stem(&scene.title);
                        let theme = self.app.modals.io.diagram_theme;
                        let scale = self.app.modals.io.png_scale;
                        self.app.status_line = match req {
                            ToolbarExport::SaveSvg => {
                                let s = syssur_export::export_svg(
                                    &scene,
                                    &syssur_export::SvgOptions {
                                        theme,
                                        ..Default::default()
                                    },
                                );
                                crate::io::export_text_ext(&format!("{stem}.svg"), "svg", &s)
                            }
                            ToolbarExport::SavePng => {
                                match syssur_export::export_png(
                                    &scene,
                                    &syssur_export::PngOptions {
                                        theme,
                                        scale,
                                        ..Default::default()
                                    },
                                ) {
                                    Ok(bytes) => crate::io::export_binary_file(
                                        &format!("{stem}.png"),
                                        "png",
                                        &bytes,
                                    ),
                                    Err(err) => format!("Export PNG failed: {err}"),
                                }
                            }
                            ToolbarExport::SavePlantUml => {
                                let p = syssur_export::export_plantuml(&scene);
                                crate::io::export_text_ext(&format!("{stem}.puml"), "puml", &p)
                            }
                            ToolbarExport::SaveMermaid => {
                                let m = syssur_export::export_mermaid(&scene);
                                crate::io::export_text_ext(&format!("{stem}.mmd"), "mmd", &m)
                            }
                            ToolbarExport::CopySvg => {
                                let s = syssur_export::export_svg(
                                    &scene,
                                    &syssur_export::SvgOptions {
                                        theme,
                                        ..Default::default()
                                    },
                                );
                                ui.ctx().copy_text(s);
                                "Copied diagram SVG to clipboard".to_string()
                            }
                            ToolbarExport::CopyPlantUml => {
                                ui.ctx().copy_text(syssur_export::export_plantuml(&scene));
                                "Copied PlantUML diagram to clipboard".to_string()
                            }
                            ToolbarExport::CopyMermaid => {
                                ui.ctx().copy_text(syssur_export::export_mermaid(&scene));
                                "Copied Mermaid diagram to clipboard".to_string()
                            }
                        };
                    }
                }

                if self
                    .app
                    .view_tabs
                    .get(&tab_id)
                    .is_some_and(|t| t.render_as_textual)
                {
                    if let Some(vtab) = self.app.view_tabs.get(&tab_id) {
                        crate::views::textual::render_textual_panel(
                            ui,
                            &self.app.graph,
                            &vtab.scope,
                        );
                    }
                    return;
                }

                let non_canvas_mode = self
                    .app
                    .view_tabs
                    .get(&tab_id)
                    .map(|t| t.view_mode)
                    .filter(|m| !m.is_diagram_canvas());
                if let Some(special_mode) = non_canvas_mode {
                    let graph = &self.app.graph;
                    let mut picked_id = None;
                    let mut status_msg = None;
                    if let Some(vtab) = self.app.view_tabs.get_mut(&tab_id) {
                        match special_mode {
                            TabViewMode::Browser => {
                                picked_id = show_browser_view(
                                    ui,
                                    graph,
                                    &vtab.scope,
                                    &mut vtab.browser_state,
                                );
                            }
                            TabViewMode::Grid => {
                                let act =
                                    show_grid_view(ui, graph, &vtab.scope, &mut vtab.grid_state);
                                picked_id = act.selected;
                                status_msg = act.status_msg;
                            }
                            TabViewMode::Geometry => {
                                picked_id = show_geometry_view(
                                    ui,
                                    graph,
                                    &vtab.scope,
                                    &mut vtab.geometry_state,
                                );
                            }
                            TabViewMode::Heatmap => {
                                let act = show_heatmap_view(
                                    ui,
                                    graph,
                                    &vtab.scope,
                                    &mut vtab.heatmap_state,
                                );
                                picked_id = act.selected;
                                status_msg = act.status_msg;
                            }
                            TabViewMode::Flow => {
                                let act =
                                    show_flow_view(ui, graph, &vtab.scope, &mut vtab.flow_state);
                                picked_id = act.selected;
                                status_msg = act.status_msg;
                            }
                            TabViewMode::Analytics => {
                                let act = show_analytics_view(
                                    ui,
                                    graph,
                                    &vtab.scope,
                                    &mut vtab.analytics_state,
                                );
                                picked_id = act.selected;
                                status_msg = act.status_msg;
                            }
                            _ => {}
                        }
                    }
                    if let Some(msg) = status_msg {
                        self.app.status_line = msg;
                    }
                    if let Some(elem_id) = picked_id {
                        self.app.inspector.selected_target = SelectedTarget::Element(elem_id);
                        self.app.inspector.tab = InspectorTab::Details;
                    }
                    return;
                }

                let avail_for_layout = ui.available_size();
                if auto_layout_clicked {
                    if let Some(vtab) = self.app.view_tabs.get_mut(&tab_id) {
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
                    self.app.reparse_and_relayout();
                }
                if save_layout_clicked {
                    self.app.save_tab_layout(tab_id);
                }
                if fit_needed {
                    if let Some(vtab) = self.app.view_tabs.get_mut(&tab_id) {
                        vtab.needs_fit = true;
                    }
                }

                let active_file = self.app.active_file.clone();
                let remote_presences: Vec<syssur_collab::UserPresence> =
                    self.app.collab.presences.values().cloned().collect();
                let package_names: Vec<String> = self
                    .app
                    .graph
                    .packages
                    .values()
                    .map(|p| p.name.clone())
                    .collect();
                let ctx = ui.ctx().clone();
                let maybe_action = if let Some(vtab) = self.app.view_tabs.get_mut(&tab_id) {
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
                                vtab.startup_stable_frames =
                                    vtab.startup_stable_frames.saturating_add(1);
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
                    let sim_anim = self.app.panels.simulation.canvas_animation();
                    let preview_banner = vtab.preview_banner.map(|kind| match kind {
                        crate::app::TabPreviewBanner::DraftPreview => {
                            tr(locale, TextKey::CanvasPreviewDraft)
                        }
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
                    self.app.handle_canvas_action(tab_id, act, &ctx);
                }
            }
            CenterTab::Traceability => {
                let default_rev = self.app.net.local_display_name.clone();
                if let Some(action) = crate::ui::traceability::show_traceability_view(
                    ui,
                    &self.app.graph,
                    &mut self.app.panels.traceability,
                    &default_rev,
                    locale,
                ) {
                    match action {
                        crate::ui::traceability::TraceabilityAction::SelectElement(elem_id) => {
                            self.app.inspector.selected_target = SelectedTarget::Element(elem_id);
                            self.app.inspector.draft.invalidate();
                            self.app.inspector.open = true;
                        }
                        crate::ui::traceability::TraceabilityAction::InitializeBaseline => {
                            let texts = self.app.collab.snapshot_texts();
                            let ts = syssur_analysis::suspect::utc_timestamp_now();
                            let updates = syssur_analysis::suspect::plan_baseline_edits(
                                &texts,
                                &self.app.graph,
                                &default_rev,
                                &ts,
                            );
                            apply_suspect_updates(
                                self.app,
                                &texts,
                                updates,
                                "Initialize suspect links baseline",
                            );
                        }
                        crate::ui::traceability::TraceabilityAction::AcknowledgeLinks {
                            link_ids,
                            reviewer,
                            rationale,
                        } => {
                            let texts = self.app.collab.snapshot_texts();
                            let ts = syssur_analysis::suspect::utc_timestamp_now();
                            let updates = syssur_analysis::suspect::plan_acknowledge_edits(
                                &texts,
                                &self.app.graph,
                                &link_ids,
                                &reviewer,
                                &ts,
                                &rationale,
                            );
                            apply_suspect_updates(
                                self.app,
                                &texts,
                                updates,
                                format!("Acknowledge {} suspect link(s)", link_ids.len()),
                            );
                            self.app.panels.traceability.selected_links.clear();
                        }
                        crate::ui::traceability::TraceabilityAction::ReflagLinks { link_ids } => {
                            let texts = self.app.collab.snapshot_texts();
                            let updates = syssur_analysis::suspect::plan_reflag_edits(
                                &texts,
                                &self.app.graph,
                                &link_ids,
                            );
                            apply_suspect_updates(
                                self.app,
                                &texts,
                                updates,
                                format!("Re-flag {} traceability link(s)", link_ids.len()),
                            );
                        }
                        crate::ui::traceability::TraceabilityAction::AssignMissingIds => {
                            let texts = self.app.collab.snapshot_texts();
                            let updates = syssur_analysis::req_engineering::plan_assign_missing_ids(
                                &texts,
                                &self.app.graph,
                            );
                            apply_suspect_updates(
                                self.app,
                                &texts,
                                updates,
                                "Assign missing requirement IDs",
                            );
                        }
                        crate::ui::traceability::TraceabilityAction::FixDuplicateIds => {
                            let texts = self.app.collab.snapshot_texts();
                            let updates = syssur_analysis::req_engineering::plan_fix_duplicate_ids(
                                &texts,
                                &self.app.graph,
                            );
                            apply_suspect_updates(
                                self.app,
                                &texts,
                                updates,
                                "Resolve duplicate requirement IDs",
                            );
                        }
                        crate::ui::traceability::TraceabilityAction::AddGlossaryTerm {
                            pkg_id,
                            entry,
                        } => {
                            let texts = self.app.collab.snapshot_texts();
                            let term_lbl = entry.term.clone();
                            let updates = syssur_analysis::req_engineering::plan_add_glossary_term(
                                &texts,
                                &self.app.graph,
                                &pkg_id,
                                &entry,
                            );
                            apply_suspect_updates(
                                self.app,
                                &texts,
                                updates,
                                format!("Add @GlossaryTerm '{term_lbl}'"),
                            );
                        }
                        crate::ui::traceability::TraceabilityAction::InsertFormalizedConstraint {
                            req_id,
                            suggestion,
                        } => {
                            let texts = self.app.collab.snapshot_texts();
                            let req_name = req_id.short_name().to_string();
                            let updates =
                                syssur_analysis::req_engineering::plan_insert_formalized_constraint(
                                    &texts,
                                    &self.app.graph,
                                    &req_id,
                                    &suggestion,
                                );
                            apply_suspect_updates(
                                self.app,
                                &texts,
                                updates,
                                format!("Formalize constraint on '{req_name}'"),
                            );
                        }
                    }
                }
            }
            CenterTab::Verification => {
                crate::ui::verification::show_verification_panel(ui, self.app);
            }
            CenterTab::Hara => {
                if let Some(action) = crate::ui::hara::show_hara_view(
                    ui,
                    &self.app.graph,
                    &mut self.app.panels.hara,
                    self.app.panels.verification.solver_report.as_ref(),
                    locale,
                ) {
                    match action {
                        crate::ui::hara::HaraAction::SelectElement(elem_id) => {
                            self.app.inspector.selected_target = SelectedTarget::Element(elem_id);
                            self.app.inspector.draft.invalidate();
                            self.app.inspector.open = true;
                        }
                        crate::ui::hara::HaraAction::TriggerSmtVerify => {
                            #[cfg(not(target_arch = "wasm32"))]
                            {
                                let texts = self.app.collab.snapshot_texts();
                                let res = syssur_analysis::eval::verify_workspace_with_solver(
                                    &texts,
                                    &self.app.external_libraries,
                                    self.app.panels.verification.use_z3,
                                );
                                let ok_cnt = res
                                    .asil_decompositions
                                    .iter()
                                    .filter(|d| d.overall_valid)
                                    .count();
                                let total = res.asil_decompositions.len();
                                self.app.panels.verification.solver_error = None;
                                self.app.panels.verification.solver_report = Some(res);
                                self.app.panels.hara.status_msg = Some(format!(
                                    "ASIL SMT: {ok_cnt}/{total} decomposition(s) verified"
                                ));
                            }
                            #[cfg(target_arch = "wasm32")]
                            {
                                self.app.trigger_server_verify(ui.ctx());
                            }
                        }
                        crate::ui::hara::HaraAction::OpenVerificationTab => {
                            self.app.panels.hara.open_verification_requested = true;
                        }
                    }
                }
            }
            CenterTab::Tara => {
                if let Some(elem_id) = crate::ui::tara::show_tara_view(
                    ui,
                    &self.app.graph,
                    &mut self.app.panels.tara,
                    locale,
                ) {
                    self.app.inspector.selected_target = SelectedTarget::Element(elem_id);
                    self.app.inspector.draft.invalidate();
                    self.app.inspector.open = true;
                }
            }
            CenterTab::Variability => {
                if let Some(action) = crate::ui::variability::show_variability_view(
                    ui,
                    &self.app.graph,
                    &mut self.app.panels.variability,
                    locale,
                ) {
                    match action {
                        crate::ui::variability::VariabilityAction::SelectElement(elem_id) => {
                            self.app.inspector.selected_target = SelectedTarget::Element(elem_id);
                            self.app.inspector.draft.invalidate();
                            self.app.inspector.open = true;
                        }
                        crate::ui::variability::VariabilityAction::VerifyZ3 => {
                            let model = syssur_analysis::variability::extract_variability_model(
                                &self.app.graph,
                            );
                            #[cfg(not(target_arch = "wasm32"))]
                            {
                                let res =
                                    syssur_analysis::variability::verify_configuration_with_z3(
                                        &model,
                                        &self.app.panels.variability.active_selections,
                                    );
                                self.app.panels.variability.status_msg =
                                    Some(format!("{} [{}]", res.sat_status, res.engine));
                                self.app.panels.variability.z3_result = Some(res);
                            }
                            #[cfg(target_arch = "wasm32")]
                            {
                                let eval = syssur_analysis::variability::evaluate_configuration(
                                    &model,
                                    &self.app.panels.variability.active_selections,
                                );
                                self.app.panels.variability.status_msg =
                                    Some(if eval.is_consistent {
                                        "CSP/SAT Consistent (Browser)".to_string()
                                    } else {
                                        "UNSAT Conflict (Browser)".to_string()
                                    });
                            }
                        }
                        crate::ui::variability::VariabilityAction::MaterializeConfig {
                            name,
                            base_def,
                            selections,
                        } => {
                            let model = syssur_analysis::variability::extract_variability_model(
                                &self.app.graph,
                            );
                            let snippet =
                                syssur_analysis::variability::materialize_configuration_sysml(
                                    &model,
                                    &name,
                                    &base_def,
                                    &selections,
                                );
                            let target_file = model
                                .points
                                .first()
                                .map(|p| p.span.file.clone())
                                .filter(|f| self.app.collab.files.contains_key(f))
                                .unwrap_or_else(|| self.app.active_file.clone());
                            if let Some(doc) = self.app.collab.files.get(&target_file) {
                                let before = doc.text();
                                let after = if let Some(last_brace) = before.rfind('}') {
                                    let (head, tail) = before.split_at(last_brace);
                                    let sep = if head.ends_with('\n') { "" } else { "\n" };
                                    format!("{head}{sep}\n{snippet}\n{tail}")
                                } else {
                                    format!("{before}\n{snippet}\n")
                                };
                                self.app.history.record(syssur_cmd::HistoryEntry::single(
                                    format!("Materialize MBPLE config '{name}'"),
                                    target_file.clone(),
                                    before,
                                    after.clone(),
                                ));
                                self.app.apply_and_broadcast_text(&target_file, &after);
                                self.app.panels.variability.status_msg =
                                    Some(format!("Materialized `{name}` into {target_file}"));
                            }
                        }
                    }
                }
            }
            CenterTab::Simulation => {
                if let Some(action) = crate::ui::simulation::show_simulation_view(
                    ui,
                    &self.app.graph,
                    &mut self.app.panels.simulation,
                    locale,
                ) {
                    match action {
                        crate::ui::simulation::SimulationAction::SelectElement(elem_id) => {
                            self.app.inspector.selected_target = SelectedTarget::Element(elem_id);
                            self.app.inspector.draft.invalidate();
                            self.app.inspector.open = true;
                        }
                        crate::ui::simulation::SimulationAction::ExportText {
                            filename,
                            ext,
                            content,
                        } => {
                            let msg = crate::io::export_text_ext(&filename, &ext, &content);
                            self.app.panels.simulation.status_msg = Some(msg);
                        }
                    }
                }
            }
            CenterTab::TradeStudies => {
                if let Some(action) = crate::ui::trade_studies::show_trade_studies_view(
                    ui,
                    &self.app.graph,
                    &mut self.app.panels.trade_studies,
                    locale,
                ) {
                    match action {
                        crate::ui::trade_studies::TradeStudiesAction::ExportText {
                            filename,
                            ext,
                            content,
                        } => {
                            let msg = crate::io::export_text_ext(&filename, &ext, &content);
                            self.app.panels.trade_studies.status_msg = Some(msg);
                        }
                    }
                }
            }
        }
    }
}

fn apply_suspect_updates(
    app: &mut SyssurApp,
    before_texts: &std::collections::BTreeMap<String, String>,
    updates: std::collections::BTreeMap<String, String>,
    summary: impl Into<String>,
) {
    if updates.is_empty() {
        app.panels.traceability.status_msg = Some("No traceability edits needed".to_string());
        return;
    }
    let deltas: Vec<syssur_cmd::FileTextDelta> = updates
        .iter()
        .filter_map(|(file, after)| {
            let before = before_texts.get(file)?.clone();
            if before == *after {
                None
            } else {
                Some(syssur_cmd::FileTextDelta {
                    file: file.clone(),
                    existed_before: true,
                    exists_after: true,
                    before,
                    after: after.clone(),
                })
            }
        })
        .collect();
    if deltas.is_empty() {
        app.panels.traceability.status_msg = Some("No traceability edits needed".to_string());
        return;
    }
    let summary_str = summary.into();
    if let Some(entry) = syssur_cmd::HistoryEntry::from_deltas(summary_str.clone(), deltas) {
        app.history.record(entry);
    }
    let pairs: Vec<(&str, &str)> = updates
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let count = pairs.len();
    app.apply_and_broadcast_texts(&pairs);
    app.panels.traceability.status_msg = Some(format!("{summary_str} ({count} file(s))"));
}
