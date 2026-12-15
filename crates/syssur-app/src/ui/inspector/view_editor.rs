use super::widgets::{property_row, removable_chip, section_card, singleline_commit_field};
use super::{wrapped_label, InspectorAction, InspectorDraft};
use crate::i18n::{tr, tr_args, Locale, TextKey};
use crate::ui::icons::{mini_icon_button, UiIcon};
use crate::ui::theme::ThemePalette;
use egui::{Key, RichText, TextEdit, Ui};
use syssur_cmd::SyssurCommand;
use syssur_model::DefinitionGraph;

pub(super) fn render_view_editor(
    ui: &mut Ui,
    view: &syssur_model::ViewDef,
    draft: &mut InspectorDraft,
    graph: &DefinitionGraph,
    locale: Locale,
    palette: &ThemePalette,
) -> Option<InspectorAction> {
    let mut action = None;
    let file = view.span.file.clone();
    let vname = view.name.clone();
    let committed_base = view
        .base_views
        .first()
        .map(|b| b.as_str().to_string())
        .unwrap_or_default();
    let committed_render = view.rendering.clone().unwrap_or_default();

    let open_view_clicked = section_card(
        ui,
        palette,
        tr(locale, TextKey::InspViewSpec),
        None,
        |ui| {
            ui.small_button(tr(locale, TextKey::InspViewOpenDiagram))
                .clicked()
        },
        |ui| {
            // Base view (: / :>)
            let rel_label = if view.is_usage {
                tr(locale, TextKey::InspViewBase)
            } else {
                tr(locale, TextKey::InspViewSuper)
            };
            property_row(ui, 82.0, rel_label, palette, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    let right_reserve = if !committed_base.is_empty() {
                        48.0
                    } else {
                        26.0
                    };
                    let field_w = (ui.available_width() - right_reserve).max(60.0);
                    ui.allocate_ui(egui::vec2(field_w, 22.0), |ui| {
                        if let Some(val) = singleline_commit_field(
                            ui,
                            &mut draft.view_base,
                            &committed_base,
                            "GeneralView",
                            palette,
                        ) {
                            action =
                                Some(InspectorAction::ApplyCommand(SyssurCommand::SetViewType {
                                    file: file.clone(),
                                    view_name: vname.clone(),
                                    is_def: !view.is_usage,
                                    base_view: (!val.is_empty()).then_some(val),
                                }));
                        }
                    });
                    egui::ComboBox::from_id_salt("view_base_preset")
                        .selected_text("▾")
                        .width(24.0)
                        .show_ui(ui, |ui| {
                            for std_v in [
                                "GeneralView",
                                "InterconnectionView",
                                "ActionFlowView",
                                "StateTransitionView",
                                "SequenceView",
                                "BrowserView",
                                "GridView",
                                "GeometryView",
                            ] {
                                if ui
                                    .selectable_label(draft.view_base == std_v, std_v)
                                    .clicked()
                                {
                                    draft.view_base = std_v.to_string();
                                    action = Some(InspectorAction::ApplyCommand(
                                        SyssurCommand::SetViewType {
                                            file: file.clone(),
                                            view_name: vname.clone(),
                                            is_def: !view.is_usage,
                                            base_view: Some(std_v.to_string()),
                                        },
                                    ));
                                }
                            }
                            for cand in graph.views.values() {
                                if !cand.is_usage && cand.id != view.id {
                                    let cstr = cand.name.as_str();
                                    if ui.selectable_label(draft.view_base == cstr, cstr).clicked()
                                    {
                                        draft.view_base = cstr.to_string();
                                        action = Some(InspectorAction::ApplyCommand(
                                            SyssurCommand::SetViewType {
                                                file: file.clone(),
                                                view_name: vname.clone(),
                                                is_def: !view.is_usage,
                                                base_view: Some(cstr.to_string()),
                                            },
                                        ));
                                    }
                                }
                            }
                        });
                    if !committed_base.is_empty()
                        && mini_icon_button(
                            ui,
                            UiIcon::Trash,
                            Some(palette.danger),
                            tr(locale, TextKey::InspViewClear),
                            palette,
                        )
                        .clicked()
                    {
                        draft.view_base.clear();
                        action = Some(InspectorAction::ApplyCommand(SyssurCommand::SetViewType {
                            file: file.clone(),
                            view_name: vname.clone(),
                            is_def: !view.is_usage,
                            base_view: None,
                        }));
                    }
                });
            });

            // Rendering (render <target>;)
            property_row(
                ui,
                82.0,
                tr(locale, TextKey::InspViewRendering),
                palette,
                |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 3.0;
                        let right_reserve = if view.rendering.is_some() { 48.0 } else { 26.0 };
                        let field_w = (ui.available_width() - right_reserve).max(60.0);
                        ui.allocate_ui(egui::vec2(field_w, 22.0), |ui| {
                            if let Some(val) = singleline_commit_field(
                                ui,
                                &mut draft.view_rendering,
                                &committed_render,
                                "asElementDiagram",
                                palette,
                            ) {
                                action = Some(InspectorAction::ApplyCommand(
                                    SyssurCommand::SetViewRendering {
                                        file: file.clone(),
                                        view_name: vname.clone(),
                                        rendering: (!val.is_empty()).then_some(val),
                                    },
                                ));
                            }
                        });
                        egui::ComboBox::from_id_salt("view_render_preset")
                            .selected_text("▾")
                            .width(24.0)
                            .show_ui(ui, |ui| {
                                for std_r in [
                                    "asElementDiagram",
                                    "asTreeDiagram",
                                    "asInterconnectionDiagram",
                                    "asTextualNotation",
                                    "asTableDiagram",
                                ] {
                                    if ui
                                        .selectable_label(draft.view_rendering == std_r, std_r)
                                        .clicked()
                                    {
                                        draft.view_rendering = std_r.to_string();
                                        action = Some(InspectorAction::ApplyCommand(
                                            SyssurCommand::SetViewRendering {
                                                file: file.clone(),
                                                view_name: vname.clone(),
                                                rendering: Some(std_r.to_string()),
                                            },
                                        ));
                                    }
                                }
                                for g in graph.generic_elements.values() {
                                    if g.kind == syssur_model::SysmlElementKind::Rendering
                                        && !g.is_def
                                        && ui
                                            .selectable_label(
                                                draft.view_rendering == g.name,
                                                &g.name,
                                            )
                                            .clicked()
                                    {
                                        draft.view_rendering = g.name.clone();
                                        action = Some(InspectorAction::ApplyCommand(
                                            SyssurCommand::SetViewRendering {
                                                file: file.clone(),
                                                view_name: vname.clone(),
                                                rendering: Some(g.name.clone()),
                                            },
                                        ));
                                    }
                                }
                            });
                        if view.rendering.is_some()
                            && mini_icon_button(
                                ui,
                                UiIcon::Trash,
                                Some(palette.danger),
                                tr(locale, TextKey::InspViewClear),
                                palette,
                            )
                            .clicked()
                        {
                            draft.view_rendering.clear();
                            action = Some(InspectorAction::ApplyCommand(
                                SyssurCommand::SetViewRendering {
                                    file: file.clone(),
                                    view_name: vname.clone(),
                                    rendering: None,
                                },
                            ));
                        }
                    });
                },
            );

            ui.separator();

            // Exposes (chip cloud + Enter-to-add + instant picker)
            ui.label(
                RichText::new(tr(locale, TextKey::InspViewExposes))
                    .small()
                    .color(palette.text_muted),
            );
            if !view.expose_patterns.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    for pat in &view.expose_patterns {
                        if removable_chip(
                            ui,
                            pat,
                            tr(locale, TextKey::InspViewRemoveExpose),
                            palette,
                        ) {
                            action = Some(InspectorAction::ApplyCommand(
                                SyssurCommand::RemoveExposeInView {
                                    file: file.clone(),
                                    view_name: vname.clone(),
                                    target_pattern: pat.clone(),
                                },
                            ));
                        }
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                let w = (ui.available_width() - 52.0).max(80.0);
                let resp = ui.add(
                    TextEdit::singleline(&mut draft.new_expose)
                        .desired_width(w)
                        .hint_text("Pkg::* or Pkg::Part (Enter)"),
                );
                let enter_add = resp.has_focus()
                    && ui.input(|i| i.key_pressed(Key::Enter))
                    && !draft.new_expose.trim().is_empty();
                egui::ComboBox::from_id_salt("view_expose_pick")
                    .selected_text("▾")
                    .width(24.0)
                    .show_ui(ui, |ui| {
                        for pkg_id in graph.packages.keys() {
                            let pat = format!("{}::*", pkg_id.as_str());
                            if ui.selectable_label(false, &pat).clicked() {
                                action = Some(InspectorAction::ApplyCommand(
                                    SyssurCommand::ExposeInView {
                                        file: file.clone(),
                                        view_name: vname.clone(),
                                        target_pattern: pat,
                                    },
                                ));
                            }
                        }
                        for pd_id in graph.part_defs.keys() {
                            let pat = pd_id.as_str().to_string();
                            if ui.selectable_label(false, &pat).clicked() {
                                action = Some(InspectorAction::ApplyCommand(
                                    SyssurCommand::ExposeInView {
                                        file: file.clone(),
                                        view_name: vname.clone(),
                                        target_pattern: pat,
                                    },
                                ));
                            }
                        }
                    });
                let icon_add = mini_icon_button(
                    ui,
                    UiIcon::Plus,
                    Some(palette.accent),
                    tr(locale, TextKey::InspViewAddExpose),
                    palette,
                )
                .clicked()
                    && !draft.new_expose.trim().is_empty();
                if enter_add || icon_add {
                    let pat = draft.new_expose.trim().to_string();
                    draft.new_expose.clear();
                    action = Some(InspectorAction::ApplyCommand(SyssurCommand::ExposeInView {
                        file: file.clone(),
                        view_name: vname.clone(),
                        target_pattern: pat,
                    }));
                }
            });

            ui.add_space(4.0);

            // Filters (chip cloud + Enter-to-add + instant preset)
            ui.label(
                RichText::new(tr(locale, TextKey::InspViewFilters))
                    .small()
                    .color(palette.text_muted),
            );
            let shown_filters = if !view.filter_expressions_raw.is_empty() {
                &view.filter_expressions_raw
            } else {
                &view.element_filters
            };
            if !shown_filters.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    for flt in shown_filters {
                        if removable_chip(
                            ui,
                            flt,
                            tr(locale, TextKey::InspViewRemoveFilter),
                            palette,
                        ) {
                            action = Some(InspectorAction::ApplyCommand(
                                SyssurCommand::RemoveViewFilter {
                                    file: file.clone(),
                                    view_name: vname.clone(),
                                    filter_expr: flt.clone(),
                                },
                            ));
                        }
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                let w = (ui.available_width() - 52.0).max(80.0);
                let resp = ui.add(
                    TextEdit::singleline(&mut draft.new_filter)
                        .desired_width(w)
                        .hint_text("@SysML::PartUsage (Enter)"),
                );
                let enter_add = resp.has_focus()
                    && ui.input(|i| i.key_pressed(Key::Enter))
                    && !draft.new_filter.trim().is_empty();
                egui::ComboBox::from_id_salt("view_filter_pick")
                    .selected_text("▾")
                    .width(24.0)
                    .show_ui(ui, |ui| {
                        for preset in [
                            "@SysML::PartUsage",
                            "@SysML::PartDefinition",
                            "@SysML::PortUsage",
                            "@SysML::ActionUsage",
                            "@SysML::StateUsage",
                            "@SysML::RequirementUsage",
                            "@SysML::ViewpointUsage",
                            "@SysML::ViewUsage",
                        ] {
                            if ui.selectable_label(false, preset).clicked() {
                                action = Some(InspectorAction::ApplyCommand(
                                    SyssurCommand::AddViewFilter {
                                        file: file.clone(),
                                        view_name: vname.clone(),
                                        filter_expr: preset.to_string(),
                                    },
                                ));
                            }
                        }
                    });
                let icon_add = mini_icon_button(
                    ui,
                    UiIcon::Plus,
                    Some(palette.accent),
                    tr(locale, TextKey::InspViewAddFilter),
                    palette,
                )
                .clicked()
                    && !draft.new_filter.trim().is_empty();
                if enter_add || icon_add {
                    let flt = draft.new_filter.trim().to_string();
                    draft.new_filter.clear();
                    action = Some(InspectorAction::ApplyCommand(
                        SyssurCommand::AddViewFilter {
                            file: file.clone(),
                            view_name: vname.clone(),
                            filter_expr: flt,
                        },
                    ));
                }
            });

            ui.add_space(4.0);

            // Viewpoints (chip cloud + Enter-to-add + instant picker)
            ui.label(
                RichText::new(tr(locale, TextKey::InspViewViewpoints))
                    .small()
                    .color(palette.text_muted),
            );
            if !view.viewpoints.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    for vp in &view.viewpoints {
                        if removable_chip(
                            ui,
                            vp,
                            tr(locale, TextKey::InspViewRemoveViewpoint),
                            palette,
                        ) {
                            action = Some(InspectorAction::ApplyCommand(
                                SyssurCommand::RemoveViewSatisfyViewpoint {
                                    file: file.clone(),
                                    view_name: vname.clone(),
                                    viewpoint: vp.clone(),
                                },
                            ));
                        }
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                let w = (ui.available_width() - 52.0).max(80.0);
                let resp = ui.add(
                    TextEdit::singleline(&mut draft.new_viewpoint)
                        .desired_width(w)
                        .hint_text("Viewpoint name (Enter)"),
                );
                let enter_add = resp.has_focus()
                    && ui.input(|i| i.key_pressed(Key::Enter))
                    && !draft.new_viewpoint.trim().is_empty();
                egui::ComboBox::from_id_salt("view_vp_pick")
                    .selected_text("▾")
                    .width(24.0)
                    .show_ui(ui, |ui| {
                        for g in graph.generic_elements.values() {
                            if g.kind == syssur_model::SysmlElementKind::Viewpoint
                                && !g.is_def
                                && ui.selectable_label(false, &g.name).clicked()
                            {
                                action = Some(InspectorAction::ApplyCommand(
                                    SyssurCommand::AddViewSatisfyViewpoint {
                                        file: file.clone(),
                                        view_name: vname.clone(),
                                        viewpoint: g.name.clone(),
                                    },
                                ));
                            }
                        }
                    });
                let icon_add = mini_icon_button(
                    ui,
                    UiIcon::Plus,
                    Some(palette.accent),
                    tr(locale, TextKey::InspViewAddSatisfy),
                    palette,
                )
                .clicked()
                    && !draft.new_viewpoint.trim().is_empty();
                if enter_add || icon_add {
                    let vp = draft.new_viewpoint.trim().to_string();
                    draft.new_viewpoint.clear();
                    action = Some(InspectorAction::ApplyCommand(
                        SyssurCommand::AddViewSatisfyViewpoint {
                            file: file.clone(),
                            view_name: vname.clone(),
                            viewpoint: vp,
                        },
                    ));
                }
            });

            if !view.child_views.is_empty() {
                ui.add_space(4.0);
                let joined = view
                    .child_views
                    .iter()
                    .map(|v| v.short_name())
                    .collect::<Vec<_>>()
                    .join(", ");
                wrapped_label(
                    ui,
                    RichText::new(tr_args(
                        locale,
                        "insp-view-child-views",
                        &[("views", joined.as_str().into())],
                    ))
                    .small()
                    .weak(),
                );
            }
        },
    );

    if open_view_clicked {
        action = Some(InspectorAction::OpenView(view.id.clone()));
    }
    action
}
