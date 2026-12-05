use crate::app::{SyssurApp, WireMode};
use crate::i18n::{tr, TextKey};
use crate::ui::inspector::{InspectorTab, SelectedTarget};
use crate::views::{
    browser::show_browser_view, default_direction_for_view, geometry::show_geometry_view,
    grid::show_grid_view, ViewScope,
};
use egui::{Color32, Id, RichText, ScrollArea, Ui, WidgetText};
use egui_dock::tab_viewer::OnCloseResponse;
use egui_dock::TabViewer;
use std::collections::BTreeSet;
use syssur_layout::LayoutDirection;
use syssur_model::{RelationshipKind, VerificationStatus, ViewKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum CenterTab {
    View(usize),
    Traceability,
    Verification,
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

                if let Some(vtab) = self.app.view_tabs.get_mut(&tab_id) {
                    ui.horizontal(|ui| {
                        let scope_lbl = match &vtab.scope {
                            ViewScope::SysmlView(id) => format!("view {}", id.short_name()),
                            ViewScope::AdHocRoot(id) => format!("root {}", id.short_name()),
                        };
                        ui.label(RichText::new(scope_lbl).strong());
                        ui.separator();

                        for (kind, key) in [
                            (ViewKind::General, TextKey::General),
                            (ViewKind::Interconnection, TextKey::Interconnection),
                            (ViewKind::ActionFlow, TextKey::ActionFlow),
                            (ViewKind::StateTransition, TextKey::StateTransition),
                            (ViewKind::Sequence, TextKey::Sequence),
                            (ViewKind::Geometry, TextKey::Geometry),
                            (ViewKind::Grid, TextKey::Grid),
                            (ViewKind::Browser, TextKey::Browser),
                        ] {
                            if ui
                                .selectable_label(vtab.view_kind == kind, tr(locale, key))
                                .clicked()
                            {
                                vtab.view_kind = kind;
                                vtab.direction = default_direction_for_view(kind);
                                vtab.render_as_textual = false;
                                relayout_needed = true;
                                fit_needed = true;
                            }
                        }

                        ui.separator();
                        ui.toggle_value(&mut vtab.render_as_textual, "Textual")
                            .on_hover_text("Render view as canonical SysML v2 textual notation (Views::asTextualNotation)");

                        let is_diagram_canvas = !vtab.render_as_textual
                            && !matches!(
                                vtab.view_kind,
                                ViewKind::Geometry | ViewKind::Grid | ViewKind::Browser
                            );
                        if is_diagram_canvas {
                            ui.separator();
                            let dir_lbl = match vtab.direction {
                                LayoutDirection::TopToBottom => tr(locale, TextKey::OrientationTB),
                                LayoutDirection::LeftToRight => tr(locale, TextKey::OrientationLR),
                            };
                            if ui.button(dir_lbl).on_hover_text("Flip TB / LR").clicked() {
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
                                ViewScope::SysmlView(_) => "Save node positions, sizes, ports, and wiring as @DiagramLayout inside this view in .sysml",
                                ViewScope::AdHocRoot(_) => "Create a new SysML view block exposing this root and save @DiagramLayout into .sysml",
                            };
                            if ui.button(save_lbl).on_hover_text(save_hint).clicked() {
                                save_layout_clicked = true;
                            }
                            if ui.button(tr(locale, TextKey::Fit)).clicked() {
                                vtab.needs_fit = true;
                            }

                            ui.toggle_value(&mut vtab.palette_open, tr(locale, TextKey::Palette));

                            ui.separator();
                            ui.menu_button("Export...", |ui| {
                                if ui.button("Save SVG...").clicked() {
                                    export_req = Some(ToolbarExport::SaveSvg);
                                    ui.close();
                                }
                                if ui.button("Save PNG...").clicked() {
                                    export_req = Some(ToolbarExport::SavePng);
                                    ui.close();
                                }
                                if ui.button("Save PlantUML (.puml)...").clicked() {
                                    export_req = Some(ToolbarExport::SavePlantUml);
                                    ui.close();
                                }
                                if ui.button("Save Mermaid (.mmd)...").clicked() {
                                    export_req = Some(ToolbarExport::SaveMermaid);
                                    ui.close();
                                }
                                ui.separator();
                                if ui.button("Copy SVG").clicked() {
                                    export_req = Some(ToolbarExport::CopySvg);
                                    ui.close();
                                }
                                if ui.button("Copy PlantUML").clicked() {
                                    export_req = Some(ToolbarExport::CopyPlantUml);
                                    ui.close();
                                }
                                if ui.button("Copy Mermaid").clicked() {
                                    export_req = Some(ToolbarExport::CopyMermaid);
                                    ui.close();
                                }
                                ui.separator();
                                ui.horizontal(|ui| {
                                    ui.label("Theme:");
                                    ui.selectable_value(
                                        &mut self.app.io_modal.diagram_theme,
                                        syssur_export::ExportTheme::Light,
                                        "Light",
                                    );
                                    ui.selectable_value(
                                        &mut self.app.io_modal.diagram_theme,
                                        syssur_export::ExportTheme::Dark,
                                        "Dark",
                                    );
                                });
                                ui.horizontal(|ui| {
                                    ui.label("PNG:");
                                    for sc in [1.0f32, 2.0, 3.0] {
                                        ui.selectable_value(
                                            &mut self.app.io_modal.png_scale,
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

                if let Some(req) = export_req {
                    if let Some(scene) = self.app.scene_for_tab(tab_id) {
                        let stem = crate::io::safe_diagram_stem(&scene.title);
                        let theme = self.app.io_modal.diagram_theme;
                        let scale = self.app.io_modal.png_scale;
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

                let non_canvas_kind = self
                    .app
                    .view_tabs
                    .get(&tab_id)
                    .map(|t| t.view_kind)
                    .filter(|k| {
                        matches!(k, ViewKind::Geometry | ViewKind::Grid | ViewKind::Browser)
                    });
                if let Some(special_kind) = non_canvas_kind {
                    let graph = &self.app.graph;
                    let mut picked_id = None;
                    if let Some(vtab) = self.app.view_tabs.get_mut(&tab_id) {
                        picked_id = match special_kind {
                            ViewKind::Browser => {
                                show_browser_view(ui, graph, &vtab.scope, &mut vtab.browser_state)
                            }
                            ViewKind::Grid => {
                                show_grid_view(ui, graph, &vtab.scope, &mut vtab.grid_state)
                            }
                            ViewKind::Geometry => show_geometry_view(
                                ui,
                                graph,
                                &vtab.scope,
                                &mut vtab.geometry_state,
                            ),
                            _ => None,
                        };
                    }
                    if let Some(elem_id) = picked_id {
                        self.app.selected_target = SelectedTarget::Element(elem_id);
                        self.app.inspector_tab = InspectorTab::Details;
                    }
                    return;
                }

                let avail_for_layout = ui.available_size();
                if auto_layout_clicked {
                    if let Some(vtab) = self.app.view_tabs.get_mut(&tab_id) {
                        vtab.node_offsets.clear();
                        vtab.node_size_overrides.clear();
                        vtab.port_overrides.clear();
                        vtab.edge_overrides.clear();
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
                                || !vtab.node_offsets.is_empty()
                                || !vtab.node_size_overrides.is_empty()
                                || !vtab.port_overrides.is_empty()
                                || !vtab.edge_overrides.is_empty();
                            if has_overrides {
                                vtab.startup_autolayout_pending = false;
                            } else if (avail - vtab.last_fit_viewport).length() > 4.0 {
                                vtab.node_offsets.clear();
                                vtab.node_size_overrides.clear();
                                vtab.port_overrides.clear();
                                vtab.edge_overrides.clear();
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
                    vtab.canvas.show(
                        ui,
                        &vtab.layout,
                        &vtab.node_meta,
                        &package_names,
                        vtab.view_kind,
                        vtab.direction,
                        vtab.palette_open,
                        &mut vtab.palette_search,
                        &mut vtab.active_tool,
                        &active_file,
                        &remote_presences,
                        &vtab.title,
                        locale,
                    )
                } else {
                    None
                };

                if let Some(act) = maybe_action {
                    self.app.handle_canvas_action(tab_id, act, &ctx);
                }
            }
            CenterTab::Traceability => {
                ScrollArea::vertical().show(ui, |ui| {
                    ui.label(RichText::new("Requirements, Satisfy & Verify Links, and Verdicts").strong());
                    let linked: BTreeSet<&str> = self
                        .app
                        .graph
                        .trace_links
                        .iter()
                        .filter(|l| {
                            l.kind == RelationshipKind::Satisfy
                                || l.kind == RelationshipKind::Verify
                        })
                        .map(|l| l.requirement.short_name())
                        .collect();

                    egui::Grid::new("trace_grid").striped(true).show(ui, |ui| {
                        ui.strong("ID");
                        ui.strong("Requirement");
                        ui.strong("Link");
                        ui.strong("Linked Elements");
                        ui.strong("Constraint Verdict");
                        ui.end_row();

                        for req in self.app.graph.requirements.values() {
                            ui.label(req.short_id.as_deref().unwrap_or("-"));
                            if ui.selectable_label(false, &req.name).clicked() {
                                self.app.selected_target = SelectedTarget::Element(req.id.clone());
                            }
                            let is_linked = linked.contains(req.name.as_str());
                            ui.label(if is_linked { "Linked" } else { "Open" });
                            let targets: Vec<String> = self
                                .app
                                .graph
                                .trace_links
                                .iter()
                                .filter(|l| l.requirement.short_name() == req.name)
                                .map(|l| format!("{:?}: {}", l.kind, l.target))
                                .collect();
                            ui.label(if targets.is_empty() {
                                "-".to_string()
                            } else {
                                targets.join(", ")
                            });

                            let req_verdict = self.app.graph.verdicts.iter().find(|v| {
                                v.context.as_deref().is_some_and(|ctx| {
                                    let ctx_short = ctx.rsplit("::").next().unwrap_or(ctx);
                                    ctx_short.eq_ignore_ascii_case(&req.name)
                                })
                            });
                            match req_verdict.map(|v| &v.status) {
                                Some(VerificationStatus::Satisfied) => {
                                    ui.label(
                                        RichText::new("Satisfied")
                                            .color(Color32::from_rgb(90, 215, 130)),
                                    );
                                }
                                Some(VerificationStatus::Violated) => {
                                    ui.label(
                                        RichText::new("Violated")
                                            .color(Color32::from_rgb(245, 100, 100)),
                                    );
                                }
                                Some(VerificationStatus::Undecided(reason)) => {
                                    ui.label(
                                        RichText::new(format!("Undecided ({reason})"))
                                            .color(Color32::from_rgb(240, 190, 85)),
                                    );
                                }
                                None => {
                                    ui.label("-");
                                }
                            }
                            ui.end_row();
                        }
                    });

                    if !self.app.graph.verdicts.is_empty() {
                        ui.separator();
                        ui.label(RichText::new("Evaluated Constraint Verdicts").strong());
                        egui::Grid::new("verdict_grid").striped(true).show(ui, |ui| {
                            ui.strong("Context");
                            ui.strong("File");
                            ui.strong("Verdict");
                            ui.end_row();

                            for v in &self.app.graph.verdicts {
                                ui.label(v.context.as_deref().unwrap_or(&v.name));
                                ui.label(&v.span.file);
                                match &v.status {
                                    VerificationStatus::Satisfied => {
                                        ui.label(
                                            RichText::new("Satisfied")
                                                .color(Color32::from_rgb(90, 215, 130)),
                                        );
                                    }
                                    VerificationStatus::Violated => {
                                        ui.label(
                                            RichText::new("Violated")
                                                .color(Color32::from_rgb(245, 100, 100)),
                                        );
                                    }
                                    VerificationStatus::Undecided(r) => {
                                        ui.label(
                                            RichText::new(format!("Undecided ({r})"))
                                                .color(Color32::from_rgb(240, 190, 85)),
                                        );
                                    }
                                }
                                ui.end_row();
                            }
                        });
                    }
                });
            }
            CenterTab::Verification => {
                crate::ui::verification::show_verification_panel(ui, self.app);
            }
        }
    }
}
