//! Cross-disciplinary MBPLE Configuration Matrix and Inter-Variation Constraint / Z3 Solver tab.

use crate::i18n::{tr, Locale, TextKey};
use crate::ui::theme::ThemePalette;
use egui::{Button, Color32, RichText, ScrollArea, Stroke, TextEdit, Ui};
use std::collections::BTreeMap;
use syssur_analysis::variability::{
    autocomplete_configuration, evaluate_configuration, extract_variability_model,
    format_variability_csv, format_variability_markdown, ConstraintEvalStatus,
    VariabilityConstraintKind, VariabilityModel, VariationDiscipline, VariationPoint,
    Z3VariabilityCheckResult,
};
use syssur_model::{DefinitionGraph, ElementId};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum VariabilitySubView {
    #[default]
    Matrix,
    Constraints,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum VariabilityAction {
    SelectElement(ElementId),
    MaterializeConfig {
        name: String,
        base_def: String,
        selections: BTreeMap<String, String>,
    },
    VerifyZ3,
}

#[derive(Clone, Debug)]
pub(crate) struct VariabilityViewState {
    pub(crate) sub_view: VariabilitySubView,
    pub(crate) search: String,
    pub(crate) discipline_filter: Option<VariationDiscipline>,
    pub(crate) active_selections: BTreeMap<String, String>,
    pub(crate) config_name_draft: String,
    pub(crate) z3_result: Option<Z3VariabilityCheckResult>,
    pub(crate) status_msg: Option<String>,
}

impl Default for VariabilityViewState {
    fn default() -> Self {
        Self {
            sub_view: VariabilitySubView::Matrix,
            search: String::new(),
            discipline_filter: None,
            active_selections: BTreeMap::new(),
            config_name_draft: "customVariantConfig".to_string(),
            z3_result: None,
            status_msg: None,
        }
    }
}

/// Renders the dedicated MBPLE Variability workspace panel (`CenterTab::Variability`).
pub(crate) fn show_variability_view(
    ui: &mut Ui,
    graph: &DefinitionGraph,
    state: &mut VariabilityViewState,
    locale: Locale,
) -> Option<VariabilityAction> {
    let palette = ThemePalette::from_visuals(ui.visuals());
    let model = extract_variability_model(graph);
    let eval = evaluate_configuration(&model, &state.active_selections);

    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(tr(locale, TextKey::TabVariability)).strong());
        ui.separator();
        ui.selectable_value(
            &mut state.sub_view,
            VariabilitySubView::Matrix,
            "Configuration Matrix",
        );
        ui.selectable_value(
            &mut state.sub_view,
            VariabilitySubView::Constraints,
            "Constraints & Z3 Solver",
        );
        ui.separator();

        let (verdict_txt, verdict_col) = if !eval.is_consistent {
            ("UNSAT Conflict", palette.danger)
        } else if eval.is_complete {
            ("Valid Complete", palette.success)
        } else if state.active_selections.is_empty() {
            ("Select Variants", palette.text_muted)
        } else {
            ("Consistent (Partial)", palette.accent)
        };
        ui.label(RichText::new(verdict_txt).strong().color(verdict_col));

        if let Some(ref msg) = state.status_msg {
            ui.separator();
            ui.label(RichText::new(msg).small().color(palette.text_muted));
        }
    });
    ui.separator();

    match state.sub_view {
        VariabilitySubView::Matrix => show_matrix_subview(ui, &model, &eval, state, &palette),
        VariabilitySubView::Constraints => {
            show_constraints_subview(ui, &model, &eval, state, &palette)
        }
    }
}

fn show_matrix_subview(
    ui: &mut Ui,
    model: &VariabilityModel,
    eval: &syssur_analysis::variability::ConfigurationEvalResult,
    state: &mut VariabilityViewState,
    palette: &ThemePalette,
) -> Option<VariabilityAction> {
    let mut action: Option<VariabilityAction> = None;

    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut state.discipline_filter, None, "All");
        for &disc in VariationDiscipline::all() {
            ui.selectable_value(&mut state.discipline_filter, Some(disc), disc.label());
        }
        ui.separator();
        ui.label("Filter:");
        ui.add(TextEdit::singleline(&mut state.search).desired_width(140.0));
    });

    ui.horizontal_wrapped(|ui| {
        if ui.button("Auto-complete (CSP)").clicked() {
            if let Some(done) = autocomplete_configuration(model, &state.active_selections) {
                state.active_selections = done;
                state.z3_result = None;
                state.status_msg = Some("Auto-completed consistent configuration".to_string());
            } else {
                state.status_msg =
                    Some("UNSAT: no consistent completion for current choices".to_string());
            }
        }
        if ui.button("Clear").clicked() {
            state.active_selections.clear();
            state.z3_result = None;
            state.status_msg = Some("Cleared active configuration".to_string());
        }
        if ui.button("Verify Z3").clicked() {
            action = Some(VariabilityAction::VerifyZ3);
        }
        ui.separator();
        ui.label("Config name:");
        ui.add(TextEdit::singleline(&mut state.config_name_draft).desired_width(140.0));
        let can_materialize = eval.is_consistent
            && !state.active_selections.is_empty()
            && !state.config_name_draft.trim().is_empty();
        if ui
            .add_enabled(can_materialize, Button::new("Materialize .sysml"))
            .on_hover_text("Append concrete SysML v2 configuration into workspace with Undo/Redo")
            .clicked()
        {
            let base_def = infer_primary_base_def(model);
            action = Some(VariabilityAction::MaterializeConfig {
                name: state.config_name_draft.trim().to_string(),
                base_def,
                selections: state.active_selections.clone(),
            });
        }
        ui.separator();
        if ui.button("Copy CSV").clicked() {
            let csv = format_variability_csv(model, eval, &state.active_selections);
            ui.ctx().copy_text(csv);
            state.status_msg = Some("Copied MBPLE matrix CSV to clipboard".to_string());
        }
        if ui.button("Copy Markdown").clicked() {
            let md = format_variability_markdown(model, eval, &state.active_selections);
            ui.ctx().copy_text(md);
            state.status_msg = Some("Copied MBPLE matrix Markdown to clipboard".to_string());
        }
    });
    ui.separator();

    if model.points.is_empty() {
        ui.label(
            RichText::new("No `variation` / `variant` points detected in the current workspace.")
                .color(palette.text_muted),
        );
        return action;
    }

    let query = state.search.trim().to_ascii_lowercase();
    ScrollArea::both()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if !model.configurations.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Named Configurations:").strong());
                    for cfg in &model.configurations {
                        if ui
                            .button(format!("Load {}", cfg.name))
                            .on_hover_text(format!(
                                "Apply `{}` selections into active configurator",
                                cfg.name
                            ))
                            .clicked()
                        {
                            state.active_selections = cfg.selections.clone();
                            state.z3_result = None;
                            state.status_msg = Some(format!("Loaded preset `{}`", cfg.name));
                        }
                    }
                });
                ui.add_space(6.0);
            }

            egui::Grid::new("mbple_config_matrix_grid")
                .striped(true)
                .spacing([12.0, 6.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("Discipline").strong());
                    ui.label(RichText::new("Variation Point").strong());
                    ui.label(
                        RichText::new("Active Configurator (Real-time CSP Blocking)").strong(),
                    );
                    for cfg in &model.configurations {
                        ui.label(RichText::new(&cfg.name).strong().color(palette.accent));
                    }
                    ui.end_row();

                    for point in &model.points {
                        if let Some(disc_f) = state.discipline_filter {
                            if point.discipline != disc_f {
                                continue;
                            }
                        }
                        if !query.is_empty() && !point_matches_query(point, &query) {
                            continue;
                        }

                        ui.label(
                            RichText::new(point.discipline.label())
                                .small()
                                .color(palette.text_muted),
                        );
                        if ui
                            .link(RichText::new(&point.name).strong())
                            .on_hover_text(format!(
                                "{} ({})",
                                point.qualified_name, point.owner_context
                            ))
                            .clicked()
                        {
                            action = Some(VariabilityAction::SelectElement(point.id.clone()));
                        }

                        ui.horizontal_wrapped(|ui| {
                            for variant in &point.variants {
                                let is_selected =
                                    state.active_selections.get(&point.name) == Some(&variant.name);
                                let blocked = eval.blocked_choices.iter().find(|b| {
                                    b.point_name == point.name && b.variant_name == variant.name
                                });
                                let label_text = match (&variant.safety_level, blocked) {
                                    (Some(s), Some(_)) => format!("{} [{}] [X]", variant.name, s),
                                    (Some(s), None) => format!("{} [{}]", variant.name, s),
                                    (None, Some(_)) => format!("{} [X]", variant.name),
                                    (None, None) => variant.name.clone(),
                                };

                                let mut btn = Button::new(if blocked.is_some() {
                                    RichText::new(label_text)
                                        .color(palette.danger)
                                        .strikethrough()
                                } else if is_selected {
                                    RichText::new(label_text).strong().color(Color32::WHITE)
                                } else {
                                    RichText::new(label_text)
                                });
                                if is_selected {
                                    btn = btn.fill(palette.accent);
                                } else if blocked.is_some() {
                                    btn = btn.stroke(Stroke::new(1.0, palette.danger));
                                }

                                let resp = ui.add_enabled(blocked.is_none(), btn);
                                if let Some(b) = blocked {
                                    resp.on_disabled_hover_text(format!(
                                        "Blocked by constraint:\n- {}",
                                        b.reasons.join("\n- ")
                                    ));
                                } else {
                                    let hover = build_variant_tooltip(variant);
                                    let resp = if hover.is_empty() {
                                        resp
                                    } else {
                                        resp.on_hover_text(hover)
                                    };
                                    if resp.clicked() {
                                        if is_selected {
                                            state.active_selections.remove(&point.name);
                                        } else {
                                            state
                                                .active_selections
                                                .insert(point.name.clone(), variant.name.clone());
                                        }
                                        state.z3_result = None;
                                    }
                                }
                            }
                        });

                        for cfg in &model.configurations {
                            let txt = cfg.selections.get(&point.name).map_or("—", String::as_str);
                            ui.label(txt);
                        }
                        ui.end_row();
                    }
                });
        });

    action
}

fn show_constraints_subview(
    ui: &mut Ui,
    model: &VariabilityModel,
    eval: &syssur_analysis::variability::ConfigurationEvalResult,
    state: &mut VariabilityViewState,
    palette: &ThemePalette,
) -> Option<VariabilityAction> {
    let mut action: Option<VariabilityAction> = None;

    ui.horizontal_wrapped(|ui| {
        if ui.button("Run Z3 / SMT Verification").clicked() {
            action = Some(VariabilityAction::VerifyZ3);
        }
        if let Some(ref z3) = state.z3_result {
            ui.separator();
            let col = if z3.sat_status.starts_with("UNSAT") {
                palette.danger
            } else {
                palette.success
            };
            ui.label(RichText::new(&z3.sat_status).strong().color(col));
            ui.label(
                RichText::new(format!("[{}]", z3.engine))
                    .small()
                    .color(palette.text_muted),
            );
            if let Some(ref ver) = z3.z3_version {
                ui.label(RichText::new(ver).small().color(palette.text_muted));
            }
        }
    });

    if let Some(ref z3) = state.z3_result {
        if !z3.unsat_reasons.is_empty() {
            ui.add_space(4.0);
            for reason in &z3.unsat_reasons {
                ui.label(RichText::new(format!("UNSAT: {reason}")).color(palette.danger));
            }
        }
        if !z3.witness.is_empty() {
            let pairs: Vec<String> = z3.witness.iter().map(|(k, v)| format!("{k}={v}")).collect();
            ui.label(
                RichText::new(format!("Witness: {}", pairs.join(", ")))
                    .small()
                    .color(palette.text_muted),
            );
        }
    }

    ui.separator();
    if eval.outcomes.is_empty() {
        ui.label(
            RichText::new("No `@Requires`, `@Excludes`, or `assert constraint` rules found.")
                .color(palette.text_muted),
        );
        return action;
    }

    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Grid::new("mbple_constraints_grid")
                .striped(true)
                .spacing([12.0, 6.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("Status").strong());
                    ui.label(RichText::new("Kind").strong());
                    ui.label(RichText::new("Name").strong());
                    ui.label(RichText::new("Expression").strong());
                    ui.label(RichText::new("Rationale").strong());
                    ui.end_row();

                    for (c, o) in model.constraints.iter().zip(eval.outcomes.iter()) {
                        let status_col = match o.status {
                            ConstraintEvalStatus::Satisfied => palette.success,
                            ConstraintEvalStatus::Violated => palette.danger,
                            ConstraintEvalStatus::Undecided => palette.warning,
                        };
                        ui.label(RichText::new(o.status.label()).strong().color(status_col));
                        let kind_txt = match o.kind {
                            VariabilityConstraintKind::Requires => "@Requires",
                            VariabilityConstraintKind::Excludes => "@Excludes",
                            VariabilityConstraintKind::AssertExpression => "assert",
                        };
                        ui.label(RichText::new(kind_txt).small());
                        if ui.link(&o.name).clicked() {
                            action =
                                Some(VariabilityAction::SelectElement(c.source_element.clone()));
                        }
                        ui.code(&o.expression);
                        ui.label(o.rationale.as_deref().unwrap_or("—"));
                        ui.end_row();
                    }
                });
        });

    action
}

fn infer_primary_base_def(model: &VariabilityModel) -> String {
    if let Some(cfg) = model.configurations.iter().find(|c| c.base_def.is_some()) {
        return cfg.base_def.clone().unwrap_or_default();
    }
    model
        .points
        .first()
        .map(|p| {
            p.owner_context
                .rsplit("::")
                .next()
                .unwrap_or(&p.owner_context)
                .to_string()
        })
        .unwrap_or_default()
}

fn point_matches_query(point: &VariationPoint, q: &str) -> bool {
    point.name.to_ascii_lowercase().contains(q)
        || point.owner_context.to_ascii_lowercase().contains(q)
        || point
            .variants
            .iter()
            .any(|v| v.name.to_ascii_lowercase().contains(q))
}

fn build_variant_tooltip(variant: &syssur_analysis::variability::VariantOption) -> String {
    let mut lines = Vec::new();
    if let Some(ref td) = variant.type_name {
        lines.push(format!("Type: {td}"));
    }
    for (k, v) in &variant.attributes {
        lines.push(format!("{k} = {v}"));
    }
    if let Some(ref doc) = variant.doc {
        lines.push(doc.clone());
    }
    lines.join("\n")
}
