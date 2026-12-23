use super::*;

mod canvas;
mod export;
mod special;

pub(super) fn show_view_tab(viewer: &mut CenterTabViewer<'_>, ui: &mut Ui, tab_id: usize) {
    let locale = viewer.app.settings.locale;
    viewer.app.active_view_tab = Some(tab_id);
    viewer.app.ensure_tab_layout(tab_id);
    let mut relayout_needed = false;
    let mut auto_layout_clicked = false;
    let mut save_layout_clicked = false;
    let mut fit_needed = false;
    let mut export_req: Option<ToolbarExport> = None;

    let mut scope_change_req: Option<(ViewScope, Option<TabViewMode>, String)> = None;
    let palette = ThemePalette::from_visuals(ui.visuals());

    if let Some(vtab) = viewer.app.view_tabs.get_mut(&tab_id) {
        ui.horizontal_wrapped(|ui| {
            if let Some(req) = show_scope_pill(
                ui,
                tab_id,
                &viewer.app.graph,
                &vtab.scope,
                &mut viewer.app.view_selector,
                locale,
                &palette,
            ) {
                scope_change_req = Some(req);
            }
            if let Some(new_mode) = show_view_selector_popover(
                ui,
                tab_id,
                vtab.view_mode,
                &mut viewer.app.view_selector,
                locale,
                &palette,
            ) {
                vtab.set_view_mode(new_mode);
                relayout_needed = true;
                fit_needed = true;
            }

            let is_diagram_canvas = !vtab.render_as_textual && vtab.view_mode.is_diagram_canvas();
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
                    ViewScope::SysmlView(_) => tr(locale, TextKey::ViewSaveLayoutViewTip),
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
                            &mut viewer.app.modals.io.diagram_theme,
                            syssur_export::ExportTheme::Light,
                            tr(locale, TextKey::ExportThemeLight),
                        );
                        ui.selectable_value(
                            &mut viewer.app.modals.io.diagram_theme,
                            syssur_export::ExportTheme::Dark,
                            tr(locale, TextKey::ExportThemeDark),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label("PNG:");
                        for sc in [1.0f32, 2.0, 3.0] {
                            ui.selectable_value(
                                &mut viewer.app.modals.io.png_scale,
                                sc,
                                format!("{}x", sc as u32),
                            );
                        }
                    });
                });

                if vtab.view_kind == ViewKind::Interconnection {
                    ui.separator();
                    ui.label(tr(locale, TextKey::Wire));
                    ui.selectable_value(&mut viewer.app.wire_mode, WireMode::Connect, "connect");
                    ui.selectable_value(
                        &mut viewer.app.wire_mode,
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
            ViewScope::SysmlView(vid) => viewer
                .app
                .graph
                .views
                .get(vid)
                .and_then(|v| v.layout_data.clone()),
            _ => None,
        };
        if let Some(vtab) = viewer.app.view_tabs.get_mut(&tab_id) {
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
        export::handle(viewer, ui, tab_id, req);
    }

    if viewer
        .app
        .view_tabs
        .get(&tab_id)
        .is_some_and(|t| t.render_as_textual)
    {
        if let Some(vtab) = viewer.app.view_tabs.get(&tab_id) {
            crate::views::textual::render_textual_panel(ui, &viewer.app.graph, &vtab.scope);
        }
        return;
    }

    if special::show(viewer, ui, tab_id) {
        return;
    }

    canvas::show(
        viewer,
        ui,
        tab_id,
        canvas::CanvasViewRequests {
            auto_layout_clicked,
            relayout_needed,
            save_layout_clicked,
            fit_needed,
        },
    );
}
