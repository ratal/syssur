//! Dedicated Trade Studies, Monte-Carlo & Multiphysics Solvers panel (`CenterTab::TradeStudies`):
//! 1. Trade Study & What-If (ranked table, 2D Pareto scatter plot, Tornado sensitivity bars)
//! 2. Monte-Carlo (Uniform/Normal/Triangular/LogNormal, Random/LHS, Histogram + P5/P50/P95, Req Pass Rate)
//! 3. Multiphysics Solvers (OpenModelica, MATLAB/Simulink, Mathematica, HTTP) & CSV / Excel `.xlsx` / Sensors

use crate::i18n::{tr, Locale, TextKey};
use crate::ui::simulation::paint_time_series_plot;
use crate::ui::theme::ThemePalette;
use egui::{
    Color32, CornerRadius, FontId, Pos2, Rect, RichText, ScrollArea, Stroke, StrokeKind, TextEdit,
    Ui, Vec2,
};
use std::collections::BTreeMap;
use syssur_model::DefinitionGraph;
use syssur_sim::fmi::TimeSeriesTable;
use syssur_sim::solvers::tabular::parse_csv;
#[cfg(not(target_arch = "wasm32"))]
use syssur_sim::solvers::tabular::parse_xlsx;
use syssur_sim::solvers::{
    evaluate_external_solver, probe_solver_capabilities, SolverBackend, SolverCapability,
    SolverRequest, SolverResponse,
};
use syssur_sim::study::{
    default_monte_carlo_from_graph, run_monte_carlo, run_trade_study, MonteCarloConfig,
    MonteCarloReport, TradeStudyReport,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum TradeStudiesSubView {
    #[default]
    TradeAndWhatIf,
    MonteCarlo,
    SolversAndSensors,
}

pub(crate) struct TradeStudiesViewState {
    pub sub_view: TradeStudiesSubView,
    pub selected_study: Option<String>,
    pub what_if_overrides: BTreeMap<String, f64>,
    pub trade_report: Option<TradeStudyReport>,
    // Monte-Carlo
    pub mc_samples: usize,
    pub mc_seed: u64,
    pub mc_lhs: bool,
    pub mc_report: Option<MonteCarloReport>,
    // External Solvers & CSV/XLSX Sensors
    pub capabilities: Vec<SolverCapability>,
    pub solver_backend: SolverBackend,
    pub solver_script: String,
    pub solver_endpoint: String,
    pub solver_response: Option<SolverResponse>,
    pub csv_paste: String,
    pub sensor_series: Option<TimeSeriesTable>,
    pub status_msg: Option<String>,
}

impl Default for TradeStudiesViewState {
    fn default() -> Self {
        Self {
            sub_view: TradeStudiesSubView::TradeAndWhatIf,
            selected_study: None,
            what_if_overrides: BTreeMap::new(),
            trade_report: None,
            mc_samples: 500,
            mc_seed: 42,
            mc_lhs: true,
            mc_report: None,
            capabilities: Vec::new(),
            solver_backend: SolverBackend::OpenModelica,
            solver_script: "loadModel(Modelica);\ngetErrorString();".to_string(),
            solver_endpoint: "http://127.0.0.1:8090/api/v1/sim/solver/eval".to_string(),
            solver_response: None,
            csv_paste: "time_s,batteryTempC,vehicleSpeedKph\n0.0,28.0,0.0\n1.0,29.4,32.5\n2.0,31.2,64.0\n3.0,33.5,88.2\n4.0,35.1,90.0\n".to_string(),
            sensor_series: None,
            status_msg: None,
        }
    }
}

pub(crate) enum TradeStudiesAction {
    ExportText {
        filename: String,
        ext: String,
        content: String,
    },
}

pub(crate) fn show_trade_studies_view(
    ui: &mut Ui,
    graph: &DefinitionGraph,
    state: &mut TradeStudiesViewState,
    locale: Locale,
) -> Option<TradeStudiesAction> {
    let palette = ThemePalette::from_visuals(ui.visuals());
    let mut action: Option<TradeStudiesAction> = None;

    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(
            &mut state.sub_view,
            TradeStudiesSubView::TradeAndWhatIf,
            tr(locale, TextKey::TradeSubWhatIf),
        );
        ui.selectable_value(
            &mut state.sub_view,
            TradeStudiesSubView::MonteCarlo,
            tr(locale, TextKey::TradeSubMonteCarlo),
        );
        ui.selectable_value(
            &mut state.sub_view,
            TradeStudiesSubView::SolversAndSensors,
            tr(locale, TextKey::TradeSubSolvers),
        );
        if let Some(ref msg) = state.status_msg {
            ui.separator();
            ui.label(RichText::new(msg).small().color(palette.accent));
        }
    });
    ui.separator();

    match state.sub_view {
        TradeStudiesSubView::TradeAndWhatIf => {
            action = show_trade_what_if(ui, graph, state, &palette);
        }
        TradeStudiesSubView::MonteCarlo => {
            action = show_monte_carlo(ui, graph, state, &palette);
        }
        TradeStudiesSubView::SolversAndSensors => {
            show_solvers_and_sensors(ui, state, &palette);
        }
    }

    action
}

fn show_trade_what_if(
    ui: &mut Ui,
    graph: &DefinitionGraph,
    state: &mut TradeStudiesViewState,
    palette: &ThemePalette,
) -> Option<TradeStudiesAction> {
    let mut action: Option<TradeStudiesAction> = None;

    let report = run_trade_study(
        graph,
        state.selected_study.as_deref(),
        &[],
        &state.what_if_overrides,
    );
    state.trade_report = Some(report.clone());

    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(format!("Study: {}", report.study_name)).strong());
        if let Some(ref rec) = report.recommended {
            ui.separator();
            ui.label(
                RichText::new(format!("★ Recommended: {rec}"))
                    .strong()
                    .color(Color32::from_rgb(56, 200, 120)),
            );
        }
        if ui.button("Reset What-If").clicked() {
            state.what_if_overrides.clear();
        }
        if ui.button("Export Markdown").clicked() {
            action = Some(TradeStudiesAction::ExportText {
                filename: format!("{}.md", report.study_name),
                ext: "md".to_string(),
                content: report.to_markdown(),
            });
        }
        if ui.button("Export CSV").clicked() {
            action = Some(TradeStudiesAction::ExportText {
                filename: format!("{}.csv", report.study_name),
                ext: "csv".to_string(),
                content: report.to_csv(),
            });
        }
    });
    ui.separator();

    ScrollArea::vertical()
        .id_salt("trade_whatif_scroll")
        .show(ui, |ui| {
            // Ranked Alternatives Table
            egui::Grid::new("trade_alt_grid")
                .striped(true)
                .spacing([12.0, 4.0])
                .show(ui, |ui| {
                    ui.strong("Rank");
                    ui.strong("Alternative");
                    ui.strong("Score");
                    ui.strong("Pareto");
                    ui.strong("Constraints");
                    for c in &report.criteria {
                        ui.strong(format!(
                            "{} ({})",
                            c.name,
                            if c.maximize { "↑" } else { "↓" }
                        ));
                    }
                    ui.end_row();

                    for alt in &report.alternatives {
                        ui.label(format!("#{}", alt.rank));
                        ui.label(RichText::new(&alt.name).strong());
                        ui.label(format!("{:.3}", alt.weighted_score));
                        ui.label(
                            RichText::new(if alt.pareto_optimal { "PARETO" } else { "—" }).color(
                                if alt.pareto_optimal {
                                    Color32::from_rgb(76, 175, 255)
                                } else {
                                    palette.text_muted
                                },
                            ),
                        );
                        ui.label(
                            RichText::new(if alt.constraints_satisfied {
                                "PASS"
                            } else {
                                "FAIL"
                            })
                            .color(if alt.constraints_satisfied {
                                Color32::from_rgb(56, 200, 120)
                            } else {
                                Color32::from_rgb(235, 96, 118)
                            }),
                        );
                        for c in &report.criteria {
                            let v = alt.values.get(&c.attribute).copied().unwrap_or(0.0);
                            ui.label(format!("{v:.2}"));
                        }
                        ui.end_row();
                    }
                });

            ui.add_space(10.0);
            ui.columns(2, |cols| {
                // Left: 2D Pareto Frontier Scatter Plot
                paint_pareto_scatter(&mut cols[0], &report, palette);

                // Right: Tornado Sensitivity Analysis
                cols[1].label(RichText::new("Tornado Sensitivity (±20% Swing)").strong());
                for bar in &report.tornado {
                    let frac = (bar.swing * 2.5).clamp(0.05, 1.0) as f32;
                    cols[1].add(
                        egui::ProgressBar::new(frac)
                            .text(format!("{} (Δscore = {:.3})", bar.parameter, bar.swing)),
                    );
                }
            });
        });

    action
}

fn paint_pareto_scatter(ui: &mut Ui, report: &TradeStudyReport, palette: &ThemePalette) {
    ui.label(RichText::new("2D Pareto Frontier").strong());
    let desired = Vec2::new(ui.available_width().max(220.0), 170.0);
    let (rect, _) = ui.allocate_exact_size(desired, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(4), palette.elevated_bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, palette.border_hairline),
        StrokeKind::Inside,
    );
    if report.criteria.len() < 2 || report.alternatives.is_empty() {
        return;
    }
    let cx = &report.criteria[0];
    let cy = &report.criteria[1];
    let plot = rect.shrink2(Vec2::new(34.0, 24.0));
    let mut x_lo = f64::INFINITY;
    let mut x_hi = f64::NEG_INFINITY;
    let mut y_lo = f64::INFINITY;
    let mut y_hi = f64::NEG_INFINITY;
    for alt in &report.alternatives {
        let vx = alt.values.get(&cx.attribute).copied().unwrap_or(0.0);
        let vy = alt.values.get(&cy.attribute).copied().unwrap_or(0.0);
        x_lo = x_lo.min(vx);
        x_hi = x_hi.max(vx);
        y_lo = y_lo.min(vy);
        y_hi = y_hi.max(vy);
    }
    let dx = (x_hi - x_lo).max(1e-6);
    let dy = (y_hi - y_lo).max(1e-6);

    let mut pareto_pts = Vec::new();
    for alt in &report.alternatives {
        let vx = alt.values.get(&cx.attribute).copied().unwrap_or(0.0);
        let vy = alt.values.get(&cy.attribute).copied().unwrap_or(0.0);
        let px = plot.left() + (((vx - x_lo) / dx) as f32) * plot.width();
        let py = plot.bottom() - (((vy - y_lo) / dy) as f32) * plot.height();
        let pos = Pos2::new(px, py);
        let col = if alt.pareto_optimal {
            pareto_pts.push(pos);
            Color32::from_rgb(56, 200, 120)
        } else {
            palette.text_muted
        };
        painter.circle_filled(pos, if alt.pareto_optimal { 5.5 } else { 4.0 }, col);
        painter.text(
            pos + Vec2::new(7.0, -5.0),
            egui::Align2::LEFT_CENTER,
            &alt.name,
            FontId::proportional(10.5),
            palette.text_primary,
        );
    }
    pareto_pts.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal));
    for w in pareto_pts.windows(2) {
        painter.line_segment(
            [w[0], w[1]],
            Stroke::new(1.4, Color32::from_rgba_unmultiplied(56, 200, 120, 160)),
        );
    }
    painter.text(
        Pos2::new(plot.center().x, rect.bottom() - 4.0),
        egui::Align2::CENTER_BOTTOM,
        &cx.name,
        FontId::proportional(10.0),
        palette.text_muted,
    );
    painter.text(
        Pos2::new(rect.left() + 4.0, rect.top() + 4.0),
        egui::Align2::LEFT_TOP,
        &cy.name,
        FontId::proportional(10.0),
        palette.text_muted,
    );
}

fn show_monte_carlo(
    ui: &mut Ui,
    graph: &DefinitionGraph,
    state: &mut TradeStudiesViewState,
    palette: &ThemePalette,
) -> Option<TradeStudiesAction> {
    let mut action: Option<TradeStudiesAction> = None;

    ui.horizontal_wrapped(|ui| {
        ui.label("Samples:");
        ui.add(
            egui::DragValue::new(&mut state.mc_samples)
                .range(50..=10_000)
                .speed(50),
        );
        ui.checkbox(&mut state.mc_lhs, "Latin Hypercube (LHS)");
        ui.label("Seed:");
        ui.add(egui::DragValue::new(&mut state.mc_seed));

        if ui.button("▶ Run Monte-Carlo").clicked() {
            let mut cfg: MonteCarloConfig = default_monte_carlo_from_graph(graph);
            cfg.samples = state.mc_samples;
            cfg.seed = state.mc_seed;
            cfg.latin_hypercube = state.mc_lhs;
            match run_monte_carlo(&cfg) {
                Ok(rep) => {
                    state.status_msg = Some(format!(
                        "Monte-Carlo complete ({} samples, overall pass {:.1}%)",
                        rep.samples, rep.overall_pass_rate_pct
                    ));
                    state.mc_report = Some(rep);
                }
                Err(e) => state.status_msg = Some(format!("Monte-Carlo error: {e}")),
            }
        }
        if let Some(ref rep) = state.mc_report {
            if ui.button("Export Markdown").clicked() {
                action = Some(TradeStudiesAction::ExportText {
                    filename: "monte_carlo_report.md".to_string(),
                    ext: "md".to_string(),
                    content: rep.to_markdown(),
                });
            }
            if ui.button("Export CSV").clicked() {
                action = Some(TradeStudiesAction::ExportText {
                    filename: "monte_carlo_stats.csv".to_string(),
                    ext: "csv".to_string(),
                    content: rep.to_csv(),
                });
            }
        }
    });
    ui.separator();

    ScrollArea::vertical().id_salt("mc_scroll").show(ui, |ui| {
        if let Some(ref rep) = state.mc_report {
            ui.label(
                RichText::new(format!(
                    "Overall Requirement Satisfaction: {:.1}% ({} samples, LHS={})",
                    rep.overall_pass_rate_pct, rep.samples, rep.latin_hypercube
                ))
                .strong(),
            );
            for r in &rep.requirement_pass_rates {
                ui.add(
                    egui::ProgressBar::new((r.pass_rate_pct / 100.0) as f32).text(format!(
                        "{} [{}]: {:.1}% ({}/{})",
                        r.label, r.expression, r.pass_rate_pct, r.passed, r.total
                    )),
                );
            }

            ui.add_space(8.0);
            egui::Grid::new("mc_stats_grid")
                .striped(true)
                .spacing([12.0, 4.0])
                .show(ui, |ui| {
                    ui.strong("Output");
                    ui.strong("Mean");
                    ui.strong("StdDev");
                    ui.strong("P5");
                    ui.strong("P50");
                    ui.strong("P95");
                    ui.end_row();
                    for o in &rep.outputs {
                        ui.label(&o.name);
                        ui.label(format!("{:.3}", o.mean));
                        ui.label(format!("{:.3}", o.std_dev));
                        ui.label(format!("{:.3}", o.p5));
                        ui.label(format!("{:.3}", o.p50));
                        ui.label(format!("{:.3}", o.p95));
                        ui.end_row();
                    }
                });

            if let Some(first) = rep.outputs.first() {
                ui.add_space(8.0);
                paint_histogram(ui, first, palette);
            }
        } else {
            ui.label("Click '▶ Run Monte-Carlo' to sample workspace attributes (±8% Normal) and evaluate requirement satisfaction probabilities.");
        }
    });

    action
}

fn paint_histogram(ui: &mut Ui, stats: &syssur_sim::study::OutputStats, palette: &ThemePalette) {
    ui.label(RichText::new(format!("Distribution Histogram: {}", stats.name)).strong());
    let desired = Vec2::new(ui.available_width().max(220.0), 150.0);
    let (rect, _) = ui.allocate_exact_size(desired, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(4), palette.elevated_bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, palette.border_hairline),
        StrokeKind::Inside,
    );
    let max_cnt = stats
        .histogram
        .iter()
        .map(|b| b.count)
        .max()
        .unwrap_or(1)
        .max(1) as f32;
    let plot = rect.shrink2(Vec2::new(12.0, 18.0));
    let n_bins = stats.histogram.len().max(1) as f32;
    let bw = plot.width() / n_bins;
    for (i, b) in stats.histogram.iter().enumerate() {
        let h = ((b.count as f32) / max_cnt) * plot.height();
        let bar_rect = Rect::from_min_max(
            Pos2::new(plot.left() + (i as f32) * bw + 1.0, plot.bottom() - h),
            Pos2::new(plot.left() + ((i + 1) as f32) * bw - 1.0, plot.bottom()),
        );
        painter.rect_filled(
            bar_rect,
            CornerRadius::same(1),
            Color32::from_rgb(76, 175, 255),
        );
    }
    painter.text(
        Pos2::new(plot.left(), rect.bottom() - 2.0),
        egui::Align2::LEFT_BOTTOM,
        format!(
            "P5={:.2} | P50={:.2} | P95={:.2}",
            stats.p5, stats.p50, stats.p95
        ),
        FontId::proportional(10.5),
        palette.text_muted,
    );
}

fn show_solvers_and_sensors(
    ui: &mut Ui,
    state: &mut TradeStudiesViewState,
    palette: &ThemePalette,
) {
    if state.capabilities.is_empty() {
        state.capabilities = probe_solver_capabilities();
    }

    ScrollArea::vertical()
        .id_salt("solvers_scroll")
        .show(ui, |ui| {
            ui.heading("Multiphysics External Solver Bridges");
            ui.horizontal_wrapped(|ui| {
                for cap in &state.capabilities {
                    let col = if cap.available {
                        Color32::from_rgb(56, 200, 120)
                    } else {
                        palette.text_muted
                    };
                    let dot = if cap.available { "●" } else { "○" };
                    ui.label(
                        RichText::new(format!("{dot} {} ({})", cap.backend.label(), cap.detail))
                            .small()
                            .color(col),
                    );
                }
            });
            ui.add_space(6.0);

            ui.horizontal_wrapped(|ui| {
                ui.label("Backend:");
                for bk in [
                    SolverBackend::OpenModelica,
                    SolverBackend::MatlabSimulink,
                    SolverBackend::Mathematica,
                    SolverBackend::HttpJson,
                ] {
                    ui.selectable_value(&mut state.solver_backend, bk, bk.label());
                }
            });
            if matches!(
                state.solver_backend,
                SolverBackend::HttpJson | SolverBackend::MatlabSimulink
            ) {
                ui.horizontal(|ui| {
                    ui.label("HTTP Endpoint:");
                    ui.add(TextEdit::singleline(&mut state.solver_endpoint).desired_width(360.0));
                });
            }
            ui.add(
                TextEdit::multiline(&mut state.solver_script)
                    .code_editor()
                    .desired_rows(4)
                    .desired_width(f32::INFINITY),
            );
            if ui.button("▶ Evaluate External Solver").clicked() {
                let resp: SolverResponse = evaluate_external_solver(&SolverRequest {
                    backend: state.solver_backend,
                    script_or_expression: state.solver_script.clone(),
                    inputs: BTreeMap::new(),
                    endpoint_url: if state.solver_endpoint.trim().is_empty() {
                        None
                    } else {
                        Some(state.solver_endpoint.clone())
                    },
                    timeout_ms: 15_000,
                });
                state.status_msg = Some(if resp.success {
                    format!(
                        "{} OK ({} outputs)",
                        resp.backend.label(),
                        resp.outputs.len()
                    )
                } else {
                    resp.error
                        .clone()
                        .unwrap_or_else(|| "Solver failed".to_string())
                });
                state.solver_response = Some(resp);
            }
            if let Some(ref resp) = state.solver_response {
                if !resp.stdout.is_empty() {
                    ui.label(RichText::new(&resp.stdout).monospace().small());
                }
                if let Some(ref err) = resp.error {
                    ui.label(
                        RichText::new(err)
                            .small()
                            .color(Color32::from_rgb(235, 96, 118)),
                    );
                }
            }

            ui.separator();
            ui.heading("Excel (.xlsx) / CSV / Sensor Telemetry Ingestion");
            ui.horizontal_wrapped(|ui| {
                #[cfg(not(target_arch = "wasm32"))]
                if ui.button("Import .xlsx / .csv File...").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Spreadsheet / Sensor CSV", &["xlsx", "csv"])
                        .pick_file()
                    {
                        let name = path
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("sensor")
                            .to_string();
                        let parsed = if name.to_ascii_lowercase().ends_with(".xlsx") {
                            std::fs::read(&path)
                                .map_err(|e| e.to_string())
                                .and_then(|b| parse_xlsx(&name, &b).map_err(|e| e.to_string()))
                        } else {
                            std::fs::read_to_string(&path)
                                .map_err(|e| e.to_string())
                                .map(|txt| parse_csv(&name, &txt))
                        };
                        match parsed {
                            Ok(ds) => {
                                let ts = ds.to_time_series(0.1);
                                state.status_msg = Some(format!(
                                    "Loaded '{}' ({} rows, {} signals)",
                                    ds.source_name,
                                    ds.rows.len(),
                                    ts.signals.len()
                                ));
                                state.sensor_series = Some(ts);
                            }
                            Err(e) => state.status_msg = Some(format!("Import error: {e}")),
                        }
                    }
                }
                if ui.button("Parse Pasted CSV").clicked() {
                    let ds = parse_csv("pasted.csv", &state.csv_paste);
                    let ts = ds.to_time_series(0.1);
                    state.status_msg = Some(format!(
                        "Parsed {} rows, {} signals",
                        ds.rows.len(),
                        ts.signals.len()
                    ));
                    state.sensor_series = Some(ts);
                }
            });
            ui.add(
                TextEdit::multiline(&mut state.csv_paste)
                    .code_editor()
                    .desired_rows(4)
                    .desired_width(f32::INFINITY),
            );
            if let Some(ref ts) = state.sensor_series {
                paint_time_series_plot(
                    ui,
                    "Imported Sensor / Excel Signals",
                    &ts.times_s,
                    &ts.signals,
                    palette,
                    150.0,
                );
            }
        });
}
