use crate::app::SyssurApp;
use crate::i18n::{tr, Locale, TextKey};
use egui::{Color32, RichText, TextEdit, Ui};
use syssur_analysis::eval::evaluate_expression;
use syssur_lang::units::{
    convert_unit_quantity, parse_quantity_to_si_hint, supported_units_by_dimension,
};

pub(super) fn show(ui: &mut Ui, app: &mut SyssurApp, locale: Locale) {
    ui.separator();
    ui.label(RichText::new(tr(locale, TextKey::VerifyWorkbenchHeading)).strong());
    egui::Frame::group(ui.style()).show(ui, |ui| {
        let mut scope_options: Vec<String> = Vec::new();
        scope_options.extend(
            app.graph
                .packages
                .values()
                .filter(|p| !p.is_standard && !p.is_library)
                .map(|p| p.id.as_str().to_string()),
        );
        scope_options.extend(app.graph.part_defs.keys().map(|id| id.as_str().to_string()));

        let mut run_eval = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(tr(locale, TextKey::VerifyScopeLabel));
            let scope_lbl = if app.panels.verification.expr_scope.is_empty() {
                tr(locale, TextKey::VerifyWorkspaceRoot).to_string()
            } else {
                app.panels.verification.expr_scope.clone()
            };
            egui::ComboBox::from_id_salt("eval_scope_combo")
                .selected_text(scope_lbl)
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut app.panels.verification.expr_scope,
                        String::new(),
                        tr(locale, TextKey::VerifyWorkspaceRoot),
                    );
                    for opt in &scope_options {
                        ui.selectable_value(
                            &mut app.panels.verification.expr_scope,
                            opt.clone(),
                            opt,
                        );
                    }
                });

            let resp = ui.add(
                TextEdit::singleline(&mut app.panels.verification.expr_input)
                    .desired_width(300.0)
                    .hint_text(tr(locale, TextKey::VerifyExprHint)),
            );
            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                run_eval = true;
            }
            if ui.button(tr(locale, TextKey::VerifyEvaluate)).clicked() {
                run_eval = true;
            }
        });

        if run_eval {
            let texts = app.collab.snapshot_texts();
            let res = evaluate_expression(
                &texts,
                &app.external_libraries,
                (!app.panels.verification.expr_scope.trim().is_empty())
                    .then_some(app.panels.verification.expr_scope.as_str()),
                &app.panels.verification.expr_input,
            );
            app.panels.verification.eval_history.insert(0, res);
            app.panels.verification.eval_history.truncate(20);
        }

        if !app.panels.verification.eval_history.is_empty() {
            ui.add_space(4.0);
            egui::Grid::new("eval_history_grid")
                .striped(true)
                .show(ui, |ui| {
                    ui.strong(tr(locale, TextKey::VerifyColExpression));
                    ui.strong(tr(locale, TextKey::VerifyColScope));
                    ui.strong(tr(locale, TextKey::VerifyColResultSi));
                    ui.end_row();

                    for item in &app.panels.verification.eval_history {
                        ui.label(RichText::new(&item.expression).monospace());
                        ui.label(item.scope.as_deref().unwrap_or("<root>"));
                        if let Some(ref err) = item.error {
                            ui.label(RichText::new(err).color(Color32::from_rgb(245, 100, 100)));
                        } else {
                            let mut txt = item.value.clone();
                            if let Some(ref approx) = item.approx {
                                txt.push_str(&format!(" (~{approx})"));
                            }
                            if let Some(ref si) = item.si_hint {
                                txt.push_str(&format!(" [SI: {si}]"));
                            }
                            ui.label(
                                RichText::new(txt)
                                    .monospace()
                                    .color(Color32::from_rgb(130, 225, 160)),
                            );
                        }
                        ui.end_row();
                    }
                });
        }

        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.strong(tr(locale, TextKey::VerifyUnitConverter));
            ui.add(
                TextEdit::singleline(&mut app.panels.verification.unit_val_input)
                    .desired_width(80.0),
            );

            egui::ComboBox::from_id_salt("unit_from_combo")
                .selected_text(&app.panels.verification.unit_from)
                .width(90.0)
                .show_ui(ui, |ui| {
                    for (dim, units) in supported_units_by_dimension() {
                        ui.label(RichText::new(*dim).small().strong());
                        for u in *units {
                            ui.selectable_value(
                                &mut app.panels.verification.unit_from,
                                (*u).to_string(),
                                *u,
                            );
                        }
                    }
                });
            ui.label("->");
            egui::ComboBox::from_id_salt("unit_to_combo")
                .selected_text(&app.panels.verification.unit_to)
                .width(90.0)
                .show_ui(ui, |ui| {
                    for (dim, units) in supported_units_by_dimension() {
                        ui.label(RichText::new(*dim).small().strong());
                        for u in *units {
                            ui.selectable_value(
                                &mut app.panels.verification.unit_to,
                                (*u).to_string(),
                                *u,
                            );
                        }
                    }
                });

            if ui.button(tr(locale, TextKey::VerifyConvert)).clicked() {
                let parsed = app
                    .panels
                    .verification
                    .unit_val_input
                    .trim()
                    .replace('_', "")
                    .parse::<f64>();
                let outcome = match parsed {
                    Ok(val) => convert_unit_quantity(
                        val,
                        &app.panels.verification.unit_from,
                        &app.panels.verification.unit_to,
                    )
                    .map(|converted| {
                        let hint = parse_quantity_to_si_hint(&format!(
                            "{converted} [{}]",
                            app.panels.verification.unit_to
                        ));
                        match hint {
                            Some(si) => format!(
                                "{val} {} = {converted:.6} {} (SI: {si})",
                                app.panels.verification.unit_from, app.panels.verification.unit_to
                            ),
                            None => format!(
                                "{val} {} = {converted:.6} {}",
                                app.panels.verification.unit_from, app.panels.verification.unit_to
                            ),
                        }
                    }),
                    Err(_) => Err(tr(locale, TextKey::VerifyInvalidNumber).to_string()),
                };
                app.panels.verification.unit_result = Some(outcome);
            }

            if let Some(ref res) = app.panels.verification.unit_result {
                match res {
                    Ok(msg) => {
                        ui.label(
                            RichText::new(msg)
                                .monospace()
                                .color(Color32::from_rgb(130, 195, 255)),
                        );
                    }
                    Err(err) => {
                        ui.label(RichText::new(err).color(Color32::from_rgb(245, 100, 100)));
                    }
                }
            }
        });
    });

    ui.add_space(4.0);
    egui::CollapsingHeader::new(tr(locale, TextKey::VerifyAttrUnitsHeading))
        .default_open(false)
        .show(ui, |ui| {
            egui::Grid::new("model_attr_units_grid")
                .striped(true)
                .show(ui, |ui| {
                    ui.strong(tr(locale, TextKey::VerifyColOwner));
                    ui.strong(tr(locale, TextKey::VerifyColAttribute));
                    ui.strong(tr(locale, TextKey::VerifyColValue));
                    ui.strong(tr(locale, TextKey::VerifyColSiHint));
                    ui.end_row();

                    for pd in app.graph.part_defs.values() {
                        for attr in &pd.attribute_usages {
                            if let Some(ref val) = attr.value_expr {
                                ui.label(pd.id.as_str());
                                ui.label(&attr.name);
                                ui.label(RichText::new(val).monospace());
                                ui.label(
                                    parse_quantity_to_si_hint(val)
                                        .unwrap_or_else(|| "-".to_string()),
                                );
                                ui.end_row();
                            }
                        }
                    }
                    for part in app.graph.top_level_parts.values() {
                        for attr in &part.attributes {
                            if let Some(ref val) = attr.value_expr {
                                ui.label(part.id.as_str());
                                ui.label(&attr.name);
                                ui.label(RichText::new(val).monospace());
                                ui.label(
                                    parse_quantity_to_si_hint(val)
                                        .unwrap_or_else(|| "-".to_string()),
                                );
                                ui.end_row();
                            }
                        }
                    }
                });
        });
}
