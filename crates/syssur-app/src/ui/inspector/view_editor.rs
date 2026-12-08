use super::{wrapped_label, InspectorAction, InspectorDraft};
use crate::i18n::{tr, tr_args, Locale, TextKey};
use crate::ui::theme::ThemePalette;
use egui::{RichText, Ui};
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
    ui.separator();
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(tr(locale, TextKey::InspViewSpec))
                .strong()
                .color(palette.accent),
        );
        if ui
            .small_button(tr(locale, TextKey::InspViewOpenDiagram))
            .clicked()
        {
            action = Some(InspectorAction::OpenView(view.id.clone()));
        }
    });

    // Base view (: / :>)
    let rel_label = if view.is_usage {
        tr(locale, TextKey::InspViewBase)
    } else {
        tr(locale, TextKey::InspViewSuper)
    };
    ui.label(RichText::new(rel_label).small().weak());
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut draft.view_base)
                .desired_width(135.0)
                .hint_text("e.g. GeneralView"),
        );
        egui::ComboBox::from_id_salt("view_base_preset")
            .selected_text(tr(locale, TextKey::InspViewPresets))
            .width(72.0)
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
                    if ui.selectable_label(draft.view_base == std_v, std_v).clicked() {
                        draft.view_base = std_v.to_string();
                    }
                }
                for cand in graph.views.values() {
                    if !cand.is_usage && cand.id != view.id {
                        let cstr = cand.name.as_str();
                        if ui
                            .selectable_label(draft.view_base == cstr, cstr)
                            .clicked()
                        {
                            draft.view_base = cstr.to_string();
                        }
                    }
                }
            });
        if ui.small_button(tr(locale, TextKey::InspViewSet)).clicked() {
            let trimmed = draft.view_base.trim().to_string();
            action = Some(InspectorAction::ApplyCommand(SyssurCommand::SetViewType {
                file: file.clone(),
                view_name: vname.clone(),
                is_def: !view.is_usage,
                base_view: (!trimmed.is_empty()).then_some(trimmed),
            }));
        }
        if !view.base_views.is_empty()
            && ui.small_button(tr(locale, TextKey::InspViewClear)).clicked()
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

    // Rendering (render <target>;)
    ui.label(
        RichText::new(tr(locale, TextKey::InspViewRendering))
            .small()
            .weak(),
    );
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut draft.view_rendering)
                .desired_width(135.0)
                .hint_text("e.g. asElementDiagram"),
        );
        egui::ComboBox::from_id_salt("view_render_preset")
            .selected_text(tr(locale, TextKey::InspViewPresets))
            .width(72.0)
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
                    }
                }
                for g in graph.generic_elements.values() {
                    if g.kind == syssur_model::SysmlElementKind::Rendering && !g.is_def {
                        if ui
                            .selectable_label(draft.view_rendering == g.name, &g.name)
                            .clicked()
                        {
                            draft.view_rendering = g.name.clone();
                        }
                    }
                }
            });
        if ui.small_button(tr(locale, TextKey::InspViewSet)).clicked() {
            let trimmed = draft.view_rendering.trim().to_string();
            action = Some(InspectorAction::ApplyCommand(
                SyssurCommand::SetViewRendering {
                    file: file.clone(),
                    view_name: vname.clone(),
                    rendering: (!trimmed.is_empty()).then_some(trimmed),
                },
            ));
        }
        if view.rendering.is_some()
            && ui.small_button(tr(locale, TextKey::InspViewClear)).clicked()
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

    // Exposes compartment
    ui.label(
        RichText::new(tr(locale, TextKey::InspViewExposes))
            .small()
            .weak(),
    );
    for pat in &view.expose_patterns {
        ui.horizontal(|ui| {
            ui.monospace(pat);
            if ui
                .small_button("x")
                .on_hover_text(tr(locale, TextKey::InspViewRemoveExpose))
                .clicked()
            {
                action = Some(InspectorAction::ApplyCommand(
                    SyssurCommand::RemoveExposeInView {
                        file: file.clone(),
                        view_name: vname.clone(),
                        target_pattern: pat.clone(),
                    },
                ));
            }
        });
    }
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut draft.new_expose)
                .desired_width(145.0)
                .hint_text("Pkg::* or Pkg::Part"),
        );
        egui::ComboBox::from_id_salt("view_expose_pick")
            .selected_text(tr(locale, TextKey::InspViewPick))
            .width(56.0)
            .show_ui(ui, |ui| {
                for pkg_id in graph.packages.keys() {
                    let pat = format!("{}::*", pkg_id.as_str());
                    if ui.selectable_label(false, &pat).clicked() {
                        draft.new_expose = pat;
                    }
                }
                for pd_id in graph.part_defs.keys() {
                    let pat = pd_id.as_str().to_string();
                    if ui.selectable_label(false, &pat).clicked() {
                        draft.new_expose = pat;
                    }
                }
            });
        if ui
            .small_button(tr(locale, TextKey::InspViewAddExpose))
            .clicked()
            && !draft.new_expose.trim().is_empty()
        {
            let pat = draft.new_expose.trim().to_string();
            draft.new_expose.clear();
            action = Some(InspectorAction::ApplyCommand(SyssurCommand::ExposeInView {
                file: file.clone(),
                view_name: vname.clone(),
                target_pattern: pat,
            }));
        }
    });

    // Filters compartment
    ui.label(
        RichText::new(tr(locale, TextKey::InspViewFilters))
            .small()
            .weak(),
    );
    let shown_filters = if !view.filter_expressions_raw.is_empty() {
        &view.filter_expressions_raw
    } else {
        &view.element_filters
    };
    for flt in shown_filters {
        ui.horizontal(|ui| {
            ui.monospace(flt);
            if ui
                .small_button("x")
                .on_hover_text(tr(locale, TextKey::InspViewRemoveFilter))
                .clicked()
            {
                action = Some(InspectorAction::ApplyCommand(
                    SyssurCommand::RemoveViewFilter {
                        file: file.clone(),
                        view_name: vname.clone(),
                        filter_expr: flt.clone(),
                    },
                ));
            }
        });
    }
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut draft.new_filter)
                .desired_width(145.0)
                .hint_text("@SysML::PartUsage"),
        );
        egui::ComboBox::from_id_salt("view_filter_pick")
            .selected_text(tr(locale, TextKey::InspViewPresets))
            .width(66.0)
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
                        draft.new_filter = preset.to_string();
                    }
                }
            });
        if ui
            .small_button(tr(locale, TextKey::InspViewAddFilter))
            .clicked()
            && !draft.new_filter.trim().is_empty()
        {
            let flt = draft.new_filter.trim().to_string();
            draft.new_filter.clear();
            action = Some(InspectorAction::ApplyCommand(SyssurCommand::AddViewFilter {
                file: file.clone(),
                view_name: vname.clone(),
                filter_expr: flt,
            }));
        }
    });

    // Viewpoints compartment
    ui.label(
        RichText::new(tr(locale, TextKey::InspViewViewpoints))
            .small()
            .weak(),
    );
    for vp in &view.viewpoints {
        ui.horizontal(|ui| {
            ui.monospace(vp);
            if ui
                .small_button("x")
                .on_hover_text(tr(locale, TextKey::InspViewRemoveViewpoint))
                .clicked()
            {
                action = Some(InspectorAction::ApplyCommand(
                    SyssurCommand::RemoveViewSatisfyViewpoint {
                        file: file.clone(),
                        view_name: vname.clone(),
                        viewpoint: vp.clone(),
                    },
                ));
            }
        });
    }
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut draft.new_viewpoint)
                .desired_width(145.0)
                .hint_text("Viewpoint name"),
        );
        egui::ComboBox::from_id_salt("view_vp_pick")
            .selected_text(tr(locale, TextKey::InspViewPick))
            .width(56.0)
            .show_ui(ui, |ui| {
                for g in graph.generic_elements.values() {
                    if g.kind == syssur_model::SysmlElementKind::Viewpoint && !g.is_def {
                        if ui.selectable_label(false, &g.name).clicked() {
                            draft.new_viewpoint = g.name.clone();
                        }
                    }
                }
            });
        if ui
            .small_button(tr(locale, TextKey::InspViewAddSatisfy))
            .clicked()
            && !draft.new_viewpoint.trim().is_empty()
        {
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
        let joined = view
            .child_views
            .iter()
            .map(|v| v.short_name())
            .collect::<Vec<_>>()
            .join(", ");
        wrapped_label(
            ui,
            tr_args(
                locale,
                "insp-view-child-views",
                &[("views", joined.as_str().into())],
            ),
        );
    }

    action
}
