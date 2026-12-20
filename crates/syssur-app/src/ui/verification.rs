use crate::app::SyssurApp;
use crate::i18n::{tr, tr_args, FluentValue, Locale, TextKey};
use crate::ui::inspector::{InspectorTab, SelectedTarget};
use egui::{Color32, RichText, ScrollArea, TextEdit, Ui};
use std::collections::BTreeSet;
use std::sync::mpsc;
use syssur_analysis::eval::{evaluate_expression, EvalResult, SmtVerifyResponse};
use syssur_lang::units::{
    convert_unit_quantity, parse_quantity_to_si_hint, supported_units_by_dimension,
};
use syssur_model::{DiagnosticSeverity, ElementId, RelationshipKind, VerificationStatus};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum VerificationFilter {
    #[default]
    All,
    Violated,
    Satisfied,
    Undecided,
    Unlinked,
}

pub(crate) struct VerificationPanelState {
    pub(crate) filter: VerificationFilter,
    pub(crate) expr_input: String,
    pub(crate) expr_scope: String,
    pub(crate) eval_history: Vec<EvalResult>,
    pub(crate) unit_val_input: String,
    pub(crate) unit_from: String,
    pub(crate) unit_to: String,
    pub(crate) unit_result: Option<Result<String, String>>,
    pub(crate) solver_report: Option<SmtVerifyResponse>,
    pub(crate) solver_error: Option<String>,
    pub(crate) server_verify_in_flight: bool,
    pub(crate) server_verify_rx: Option<mpsc::Receiver<Result<SmtVerifyResponse, String>>>,
    pub(crate) use_z3: bool,
}

impl Default for VerificationPanelState {
    fn default() -> Self {
        Self {
            filter: VerificationFilter::All,
            expr_input: "10 [mm] + 2 [cm]".to_string(),
            expr_scope: String::new(),
            eval_history: Vec::new(),
            unit_val_input: "100".to_string(),
            unit_from: "mm".to_string(),
            unit_to: "m".to_string(),
            unit_result: None,
            solver_report: None,
            solver_error: None,
            server_verify_in_flight: false,
            server_verify_rx: None,
            use_z3: true,
        }
    }
}

pub(crate) fn derive_verify_http_url(ws_url: &str) -> Result<String, String> {
    let trimmed = ws_url.trim();
    if trimmed.is_empty() {
        return Err("Server WebSocket URL is empty (configure in Sync & Git)".to_string());
    }
    let http_url = if let Some(rest) = trimmed.strip_prefix("wss://") {
        format!("https://{rest}")
    } else if let Some(rest) = trimmed.strip_prefix("ws://") {
        format!("http://{rest}")
    } else if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        return Err(format!("Unsupported server URL scheme: {trimmed}"));
    };

    let base = if let Some(idx) = http_url.find("/ws/") {
        &http_url[..idx]
    } else if let Some(idx) = http_url.find("/ws") {
        &http_url[..idx]
    } else {
        http_url.trim_end_matches('/')
    };
    Ok(format!("{base}/api/v1/verify"))
}

impl SyssurApp {
    pub(crate) fn poll_server_verify(&mut self) {
        let mut finished = None;
        if let Some(ref rx) = self.panels.verification.server_verify_rx {
            if let Ok(res) = rx.try_recv() {
                finished = Some(res);
            }
        }
        if let Some(res) = finished {
            self.panels.verification.server_verify_in_flight = false;
            self.panels.verification.server_verify_rx = None;
            let locale = self.settings.locale;
            match res {
                Ok(report) => {
                    self.panels.verification.solver_error = None;
                    self.panels.verification.solver_report = Some(report);
                    self.status_line = tr(locale, TextKey::VerifyServerCompleted).to_string();
                }
                Err(err) => {
                    self.panels.verification.solver_error = Some(err.clone());
                    self.status_line = tr_args(
                        locale,
                        "verify-server-failed",
                        &[("error", FluentValue::from(err.as_str()))],
                    );
                }
            }
        }
    }

    pub(crate) fn trigger_server_verify(&mut self, ctx: &egui::Context) {
        let url = match derive_verify_http_url(&self.net.ws_url) {
            Ok(u) => u,
            Err(err) => {
                self.panels.verification.solver_error = Some(err);
                return;
            }
        };
        let payload = serde_json::json!({
            "files": self.collab.snapshot_texts(),
            "external_libraries": self.external_libraries,
            "use_z3": self.panels.verification.use_z3,
        });
        let body = match serde_json::to_vec(&payload) {
            Ok(b) => b,
            Err(err) => {
                self.panels.verification.solver_error =
                    Some(format!("Failed to encode request: {err}"));
                return;
            }
        };

        let mut req = ehttp::Request::new(
            ehttp::Method::POST,
            url,
            ehttp::Headers {
                headers: vec![("Content-Type".to_string(), "application/json".to_string())],
            },
        );
        req.body = body;
        req.timeout = Some(std::time::Duration::from_secs(30));

        let (tx, rx) = mpsc::channel();
        self.panels.verification.server_verify_in_flight = true;
        self.panels.verification.server_verify_rx = Some(rx);
        self.panels.verification.solver_error = None;
        let ctx_clone = ctx.clone();

        ehttp::fetch(req, move |res| {
            let outcome = match res {
                Ok(resp) if resp.ok => serde_json::from_slice::<SmtVerifyResponse>(&resp.bytes)
                    .map_err(|e| format!("Invalid verify JSON: {e}")),
                Ok(resp) => {
                    let body_txt = String::from_utf8_lossy(&resp.bytes);
                    Err(format!("HTTP {}: {body_txt}", resp.status))
                }
                Err(err) => Err(format!("Request error: {err}")),
            };
            let _ = tx.send(outcome);
            ctx_clone.request_repaint();
        });
    }
}

fn kpi_card(ui: &mut Ui, title: &str, value: &str, sub: &str, accent: Color32) {
    egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_min_width(145.0);
            ui.label(RichText::new(title).small().weak());
            ui.label(RichText::new(value).size(18.0).strong().color(accent));
            ui.label(RichText::new(sub).small().weak());
        });
}

fn status_badge(ui: &mut Ui, status: &VerificationStatus, locale: Locale) {
    match status {
        VerificationStatus::Satisfied => {
            ui.label(
                RichText::new(tr(locale, TextKey::VerdictSatisfied))
                    .color(Color32::from_rgb(90, 215, 130)),
            );
        }
        VerificationStatus::Violated => {
            ui.label(
                RichText::new(tr(locale, TextKey::VerdictViolated))
                    .color(Color32::from_rgb(245, 100, 100)),
            );
        }
        VerificationStatus::Undecided(reason) => {
            let msg = tr_args(
                locale,
                "verdict-undecided",
                &[("reason", FluentValue::from(reason.as_str()))],
            );
            ui.label(RichText::new(msg).color(Color32::from_rgb(240, 190, 85)));
        }
    }
}

fn verdict_rank_matches(
    filter: VerificationFilter,
    is_linked: bool,
    status: Option<&VerificationStatus>,
) -> bool {
    match filter {
        VerificationFilter::All => true,
        VerificationFilter::Violated => matches!(status, Some(VerificationStatus::Violated)),
        VerificationFilter::Satisfied => matches!(status, Some(VerificationStatus::Satisfied)),
        VerificationFilter::Undecided => matches!(status, Some(VerificationStatus::Undecided(_))),
        VerificationFilter::Unlinked => !is_linked,
    }
}

pub(crate) fn show_verification_panel(ui: &mut Ui, app: &mut SyssurApp) {
    let ctx = ui.ctx().clone();
    let locale = app.settings.locale;
    let total_reqs = app.graph.requirements.len();
    let satisfied_reqs: BTreeSet<String> = app
        .graph
        .trace_links
        .iter()
        .filter(|l| l.kind == RelationshipKind::Satisfy && !l.is_negated)
        .map(|l| l.requirement.short_name().to_string())
        .collect();
    let verified_reqs: BTreeSet<String> = app
        .graph
        .trace_links
        .iter()
        .filter(|l| l.kind == RelationshipKind::Verify && !l.is_negated)
        .map(|l| l.requirement.short_name().to_string())
        .collect();
    let linked_reqs: BTreeSet<String> = app
        .graph
        .trace_links
        .iter()
        .filter(|l| {
            matches!(
                l.kind,
                RelationshipKind::Satisfy | RelationshipKind::Verify | RelationshipKind::Allocate
            )
        })
        .map(|l| l.requirement.short_name().to_string())
        .collect();

    let sat_cov_cnt = app
        .graph
        .requirements
        .values()
        .filter(|r| satisfied_reqs.contains(r.name.as_str()))
        .count();
    let ver_cov_cnt = app
        .graph
        .requirements
        .values()
        .filter(|r| verified_reqs.contains(r.name.as_str()))
        .count();
    let sat_pct = if total_reqs > 0 {
        (sat_cov_cnt as f64 / total_reqs as f64) * 100.0
    } else {
        100.0
    };
    let ver_pct = if total_reqs > 0 {
        (ver_cov_cnt as f64 / total_reqs as f64) * 100.0
    } else {
        100.0
    };

    let c_sat = app
        .graph
        .verdicts
        .iter()
        .filter(|v| matches!(v.status, VerificationStatus::Satisfied))
        .count();
    let c_viol = app
        .graph
        .verdicts
        .iter()
        .filter(|v| matches!(v.status, VerificationStatus::Violated))
        .count();
    let c_undec = app
        .graph
        .verdicts
        .iter()
        .filter(|v| matches!(v.status, VerificationStatus::Undecided(_)))
        .count();

    let diag_err = app
        .graph
        .diagnostics
        .iter()
        .filter(|d| d.severity == DiagnosticSeverity::Error)
        .count();
    let diag_warn = app
        .graph
        .diagnostics
        .iter()
        .filter(|d| d.severity == DiagnosticSeverity::Warning)
        .count();

    ScrollArea::vertical().show(ui, |ui| {
        let sat_ratio = tr_args(
            locale,
            "verify-reqs-ratio",
            &[
                ("covered", FluentValue::from(sat_cov_cnt)),
                ("total", FluentValue::from(total_reqs)),
            ],
        );
        let ver_ratio = tr_args(
            locale,
            "verify-reqs-ratio",
            &[
                ("covered", FluentValue::from(ver_cov_cnt)),
                ("total", FluentValue::from(total_reqs)),
            ],
        );
        let eval_sub = tr_args(
            locale,
            "verify-total-evaluated",
            &[("count", FluentValue::from(app.graph.verdicts.len()))],
        );
        let msg_sub = tr_args(
            locale,
            "verify-total-messages",
            &[("count", FluentValue::from(app.graph.diagnostics.len()))],
        );
        ui.horizontal_wrapped(|ui| {
            kpi_card(
                ui,
                tr(locale, TextKey::VerifySatisfyCoverage),
                &format!("{sat_pct:.0}%"),
                &sat_ratio,
                if total_reqs > 0 && sat_cov_cnt == total_reqs {
                    Color32::from_rgb(90, 215, 130)
                } else {
                    Color32::from_rgb(130, 195, 255)
                },
            );
            kpi_card(
                ui,
                tr(locale, TextKey::VerifyVerifyCoverage),
                &format!("{ver_pct:.0}%"),
                &ver_ratio,
                if total_reqs > 0 && ver_cov_cnt == total_reqs {
                    Color32::from_rgb(90, 215, 130)
                } else {
                    Color32::from_rgb(240, 190, 85)
                },
            );
            kpi_card(
                ui,
                tr(locale, TextKey::VerifyConstraints),
                &format!("{c_sat}S / {c_viol}V / {c_undec}U"),
                &eval_sub,
                if c_viol > 0 {
                    Color32::from_rgb(245, 100, 100)
                } else if c_undec > 0 {
                    Color32::from_rgb(240, 190, 85)
                } else {
                    Color32::from_rgb(90, 215, 130)
                },
            );
            kpi_card(
                ui,
                tr(locale, TextKey::Diagnostics),
                &format!("{diag_err}E / {diag_warn}W"),
                &msg_sub,
                if diag_err > 0 {
                    Color32::from_rgb(245, 100, 100)
                } else if diag_warn > 0 {
                    Color32::from_rgb(240, 190, 85)
                } else {
                    Color32::from_rgb(90, 215, 130)
                },
            );
        });

        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut app.panels.verification.use_z3, tr(locale, TextKey::VerifyUseZ3));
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
                app.trigger_server_verify(&ctx);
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

        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.strong(tr(locale, TextKey::VerifyReqsHeading));
            ui.selectable_value(
                &mut app.panels.verification.filter,
                VerificationFilter::All,
                tr(locale, TextKey::VerifyFilterAll),
            );
            ui.selectable_value(
                &mut app.panels.verification.filter,
                VerificationFilter::Violated,
                tr(locale, TextKey::VerdictViolated),
            );
            ui.selectable_value(
                &mut app.panels.verification.filter,
                VerificationFilter::Satisfied,
                tr(locale, TextKey::VerdictSatisfied),
            );
            ui.selectable_value(
                &mut app.panels.verification.filter,
                VerificationFilter::Undecided,
                tr(locale, TextKey::VerdictUndecidedShort),
            );
            ui.selectable_value(
                &mut app.panels.verification.filter,
                VerificationFilter::Unlinked,
                tr(locale, TextKey::VerifyFilterUnlinked),
            );
        });

        let mut jump_req: Option<(String, usize, usize)> = None;
        let mut select_req: Option<ElementId> = None;

        egui::Grid::new("verify_req_grid").striped(true).show(ui, |ui| {
            ui.strong(tr(locale, TextKey::VerifyColId));
            ui.strong(tr(locale, TextKey::VerifyColRequirement));
            ui.strong(tr(locale, TextKey::VerifyColCoverage));
            ui.strong(tr(locale, TextKey::VerifyColLinkedElements));
            ui.strong(tr(locale, TextKey::VerifyColVerdict));
            ui.strong(tr(locale, TextKey::VerifyColSource));
            ui.end_row();

            for req in app.graph.requirements.values() {
                let is_linked = linked_reqs.contains(req.name.as_str());
                let req_verdict = app.graph.verdicts.iter().find(|v| {
                    v.context.as_deref().is_some_and(|ctx_name| {
                        let ctx_short = ctx_name.rsplit("::").next().unwrap_or(ctx_name);
                        ctx_short.eq_ignore_ascii_case(&req.name)
                    })
                });
                if !verdict_rank_matches(
                    app.panels.verification.filter,
                    is_linked,
                    req_verdict.map(|v| &v.status),
                ) {
                    continue;
                }

                ui.label(req.short_id.as_deref().unwrap_or("-"));
                if ui.selectable_label(false, &req.name).clicked() {
                    select_req = Some(req.id.clone());
                }
                let cov_lbl = match (
                    satisfied_reqs.contains(req.name.as_str()),
                    verified_reqs.contains(req.name.as_str()),
                ) {
                    (true, true) => tr(locale, TextKey::VerifyCovSatVer),
                    (true, false) => tr(locale, TextKey::VerdictSatisfied),
                    (false, true) => tr(locale, TextKey::VerifyCovVerified),
                    (false, false) => tr(locale, TextKey::VerifyCovOpen),
                };
                ui.label(cov_lbl);

                let targets: Vec<String> = app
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

                if let Some(v) = req_verdict {
                    status_badge(ui, &v.status, locale);
                } else {
                    ui.label("-");
                }

                if ui.small_button(&req.span.file).clicked() {
                    jump_req = Some((req.span.file.clone(), req.span.start, req.span.end));
                    select_req = Some(req.id.clone());
                }
                ui.end_row();
            }
        });

        if let Some(id) = select_req {
            app.inspector.selected_target = SelectedTarget::Element(id);
        }
        if let Some((file, start, end)) = jump_req {
            if app.collab.files.contains_key(&file) {
                app.active_file = file.clone();
                app.inspector.open = true;
                app.inspector.tab = InspectorTab::Code;
                app.inspector.draft.code_editor.pending_jump = Some((file, start, end));
            }
        }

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
                            ui.selectable_value(&mut app.panels.verification.expr_scope, opt.clone(), opt);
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
                egui::Grid::new("eval_history_grid").striped(true).show(ui, |ui| {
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
                            ui.label(RichText::new(txt).monospace().color(Color32::from_rgb(130, 225, 160)));
                        }
                        ui.end_row();
                    }
                });
            }

            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.strong(tr(locale, TextKey::VerifyUnitConverter));
                ui.add(
                    TextEdit::singleline(&mut app.panels.verification.unit_val_input).desired_width(80.0),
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
                                        parse_quantity_to_si_hint(val).unwrap_or_else(|| "-".to_string()),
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
                                        parse_quantity_to_si_hint(val).unwrap_or_else(|| "-".to_string()),
                                    );
                                    ui.end_row();
                                }
                            }
                        }
                    });
            });
    });
}

#[cfg(test)]
mod tests {
    use super::derive_verify_http_url;

    #[test]
    fn derives_http_verify_url_from_websocket_urls() {
        assert_eq!(
            derive_verify_http_url("ws://127.0.0.1:8090/ws/projects/rover-system").unwrap(),
            "http://127.0.0.1:8090/api/v1/verify"
        );
        assert_eq!(
            derive_verify_http_url("wss://model.example.com/ws/projects/demo").unwrap(),
            "https://model.example.com/api/v1/verify"
        );
        assert!(derive_verify_http_url("   ").is_err());
    }
}
