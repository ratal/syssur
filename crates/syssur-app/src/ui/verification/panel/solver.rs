use crate::app::SyssurApp;
use crate::i18n::{tr, tr_args, FluentValue, Locale, TextKey};
use egui::{Color32, RichText, Ui};

pub(super) fn show(ui: &mut Ui, app: &mut SyssurApp, locale: Locale, ctx: &egui::Context) {
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(
            &mut app.panels.verification.use_z3,
            tr(locale, TextKey::VerifyUseZ3),
        );
        #[cfg(not(target_arch = "wasm32"))]
        if ui
            .button(tr(locale, TextKey::VerifyRunLocal))
            .on_hover_text(tr(locale, TextKey::VerifyRunLocalTip))
            .clicked()
        {
            let texts = app.collab.snapshot_texts();
            let res = syssur_analysis::eval::verify_workspace_with_solver(
                &texts,
                &app.external_libraries,
                app.panels.verification.use_z3,
            );
            app.panels.verification.solver_error = None;
            app.panels.verification.solver_report = Some(res);
            app.status_line = tr(locale, TextKey::VerifyLocalCompleted).to_string();
        }

        let srv_label = if app.panels.verification.server_verify_in_flight {
            tr(locale, TextKey::VerifyRunningServer)
        } else {
            #[cfg(target_arch = "wasm32")]
            {
                tr(locale, TextKey::VerifyRunServerWasm)
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                tr(locale, TextKey::VerifyRunServer)
            }
        };
        if ui
            .add_enabled(
                !app.panels.verification.server_verify_in_flight,
                egui::Button::new(srv_label),
            )
            .on_hover_text(tr(locale, TextKey::VerifyRunServerTip))
            .clicked()
        {
            app.trigger_server_verify(ctx);
        }
    });

    if let Some(ref err) = app.panels.verification.solver_error {
        let err_msg = tr_args(
            locale,
            "verify-solver-error",
            &[("error", FluentValue::from(err.as_str()))],
        );
        ui.label(RichText::new(err_msg).color(Color32::from_rgb(245, 100, 100)));
    }

    if let Some(ref report) = app.panels.verification.solver_report {
        ui.add_space(4.0);
        egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let report_title = tr_args(
                        locale,
                        "verify-solver-report",
                        &[("engine", FluentValue::from(report.engine.as_str()))],
                    );
                    ui.strong(report_title);
                    if let Some(ref ver) = report.z3_version {
                        ui.label(RichText::new(format!("({ver})")).small().weak());
                    }
                    let summary_txt = tr_args(
                        locale,
                        "verify-solver-summary",
                        &[
                            ("satisfied", FluentValue::from(report.satisfied)),
                            ("violated", FluentValue::from(report.violated)),
                            ("undecided", FluentValue::from(report.undecided)),
                        ],
                    );
                    ui.label(summary_txt);
                });

                if !report.constraints.is_empty() {
                    egui::Grid::new("smt_constraints_grid")
                        .striped(true)
                        .show(ui, |ui| {
                            ui.strong(tr(locale, TextKey::VerifyColConstraint));
                            ui.strong(tr(locale, TextKey::VerifyColFile));
                            ui.strong(tr(locale, TextKey::VerifyColEval));
                            ui.strong(tr(locale, TextKey::VerifyColInterval));
                            ui.strong(tr(locale, TextKey::VerifyColSmt));
                            ui.end_row();

                            for c in &report.constraints {
                                ui.label(&c.name);
                                ui.label(&c.file);
                                ui.label(&c.eval_status);
                                ui.label(c.propagate_status.as_deref().unwrap_or("-"));
                                let mut smt_txt = c
                                    .smt_status
                                    .clone()
                                    .unwrap_or_else(|| "-".to_string());
                                if !c.witnesses.is_empty() {
                                    let w: Vec<String> = c
                                        .witnesses
                                        .iter()
                                        .map(|(k, v)| format!("{k}={v}"))
                                        .collect();
                                    smt_txt.push_str(&format!(" [{}]", w.join(", ")));
                                } else if !c.bindings.is_empty() {
                                    let b: Vec<String> = c
                                        .bindings
                                        .iter()
                                        .map(|(k, v)| format!("{k}={v}"))
                                        .collect();
                                    smt_txt.push_str(&format!(" ({})", b.join(", ")));
                                }
                                ui.label(smt_txt);
                                ui.end_row();
                            }
                        });
                }

                if !report.narrowed_ranges.is_empty() {
                    ui.add_space(4.0);
                    ui.label(RichText::new(tr(locale, TextKey::VerifyNarrowedDomains)).strong());
                    egui::Grid::new("smt_ranges_grid").striped(true).show(ui, |ui| {
                        ui.strong(tr(locale, TextKey::VerifyColFeature));
                        ui.strong(tr(locale, TextKey::VerifyColNarrowedDomain));
                        ui.end_row();
                        for r in &report.narrowed_ranges {
                            ui.label(&r.feature);
                            ui.label(RichText::new(&r.range).monospace());
                            ui.end_row();
                        }
                    });
                }

                if !report.asil_decompositions.is_empty() {
                    let asil_pass = report
                        .asil_decompositions
                        .iter()
                        .filter(|d| d.overall_valid)
                        .count();
                    let asil_total = report.asil_decompositions.len();
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!(
                            "ISO 26262-9 ASIL Decomposition Proofs (SMT + FFI): {asil_pass}/{asil_total} valid"
                        ))
                        .strong(),
                    );
                    egui::Grid::new("smt_asil_decomp_grid")
                        .striped(true)
                        .spacing([12.0, 4.0])
                        .show(ui, |ui| {
                            ui.strong("Source");
                            ui.strong("Kind");
                            ui.strong("Formula");
                            ui.strong("Algebraic SMT / Witnesses");
                            ui.strong("Structural FFI");
                            ui.strong("Verdict");
                            ui.end_row();
                            for d in &report.asil_decompositions {
                                ui.label(RichText::new(&d.source_element).strong());
                                ui.label(&d.kind);
                                ui.label(RichText::new(&d.formula).monospace());

                                let mut alg = d.algebraic_status.clone();
                                if let Some(ref st) = d.smt_status {
                                    alg.push_str(&format!(" ({st})"));
                                }
                                if !d.witnesses.is_empty() {
                                    let w: Vec<String> = d
                                        .witnesses
                                        .iter()
                                        .map(|(k, v)| format!("{k}={v}"))
                                        .collect();
                                    alg.push_str(&format!(" [witness: {}]", w.join(", ")));
                                }
                                let alg_col = if d.algebraic_valid {
                                    Color32::from_rgb(90, 210, 120)
                                } else {
                                    Color32::from_rgb(245, 100, 100)
                                };
                                ui.label(RichText::new(alg).color(alg_col));

                                let mut ffi_parts = Vec::new();
                                if !d.independence.elements_resolved.is_empty() {
                                    ffi_parts.push(d.independence.elements_resolved.join(" | "));
                                }
                                ffi_parts.extend(d.independence.findings.iter().cloned());
                                ffi_parts.extend(d.independence.ffi_justifications.iter().cloned());
                                let ffi_txt = if ffi_parts.is_empty() {
                                    if d.independence.verified {
                                        "Independent".to_string()
                                    } else {
                                        "Violated".to_string()
                                    }
                                } else {
                                    ffi_parts.join(" ; ")
                                };
                                let ffi_col = if d.independence.verified {
                                    Color32::from_rgb(90, 210, 120)
                                } else {
                                    Color32::from_rgb(245, 100, 100)
                                };
                                ui.label(RichText::new(ffi_txt).color(ffi_col));

                                let (verdict_txt, verdict_col) = if d.overall_valid {
                                    ("PASS", Color32::from_rgb(90, 210, 120))
                                } else {
                                    ("FAIL", Color32::from_rgb(245, 100, 100))
                                };
                                ui.label(RichText::new(verdict_txt).strong().color(verdict_col));
                                ui.end_row();
                            }
                        });
                }
            });
    }
}
