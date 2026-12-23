//! Dedicated Simulation workspace panel (`CenterTab::Simulation`):
//! 1. Native SysML v2 / KerML Step-by-Step Execution + Auto-Generated UI Mock-up (zero `@UiWidget` metadata)
//! 2. FMI 2.0/3.0 Co-Simulation & Model Exchange (`fmi-tools/rust-fmi`, ODE RK4/RK45, FMI-LS-BUS, FMI-LS-WASM) + Rhai SIL

use crate::i18n::{tr, Locale, TextKey};
use crate::ui::theme::ThemePalette;
use egui::{
    Color32, CornerRadius, FontId, Pos2, RichText, ScrollArea, Stroke, StrokeKind, TextEdit, Ui,
    Vec2,
};
use std::collections::BTreeMap;
use syssur_model::{DefinitionGraph, ElementId};
use syssur_sim::behavior::{
    list_executable_behaviors, BehaviorTarget, CanvasAnimationState, SysmlBehaviorEngine,
};
use syssur_sim::expr::SimValue;
use syssur_sim::fmi::archive::{
    build_fmi3_virtual_archive, inspect_fmu_bytes, FmiMode, FmuManifest,
};
use syssur_sim::fmi::ode::OdeMethod;
use syssur_sim::fmi::{FmuRunConfig, FmuRunResult};
use syssur_sim::mockup::{derive_auto_mockup, MockupWidgetKind};
use syssur_sim::rhai_sil::{run_rhai_sil_script, SilRunResult, DEFAULT_EV_SIL_RHAI_SCRIPT};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SimulationSubView {
    #[default]
    ExecutionMockup,
    FmiRhaiSil,
}

pub(crate) struct SimulationViewState {
    pub sub_view: SimulationSubView,
    pub selected_target: Option<BehaviorTarget>,
    pub engine: Option<SysmlBehaviorEngine>,
    pub playing: bool,
    pub speed_hz: f32,
    pub dt_s: f64,
    pub last_tick_secs: f64,
    pub custom_signal_draft: String,
    pub status_msg: Option<String>,
    // FMI / Rhai SIL state
    pub rhai_script: String,
    pub fmi_mode: FmiMode,
    pub ode_method: OdeMethod,
    pub duration_s: f64,
    pub step_size_s: f64,
    pub loaded_fmu_bytes: Option<Vec<u8>>,
    pub loaded_fmu_manifest: Option<FmuManifest>,
    pub fmu_result: Option<FmuRunResult>,
    pub sil_result: Option<SilRunResult>,
}

impl Default for SimulationViewState {
    fn default() -> Self {
        Self {
            sub_view: SimulationSubView::ExecutionMockup,
            selected_target: None,
            engine: None,
            playing: false,
            speed_hz: 2.0,
            dt_s: 0.5,
            last_tick_secs: 0.0,
            custom_signal_draft: String::new(),
            status_msg: None,
            rhai_script: DEFAULT_EV_SIL_RHAI_SCRIPT.to_string(),
            fmi_mode: FmiMode::ModelExchange,
            ode_method: OdeMethod::Rk4,
            duration_s: 8.0,
            step_size_s: 0.2,
            loaded_fmu_bytes: None,
            loaded_fmu_manifest: None,
            fmu_result: None,
            sil_result: None,
        }
    }
}

impl SimulationViewState {
    pub fn ensure_engine(&mut self, graph: &DefinitionGraph) {
        let targets = list_executable_behaviors(graph);
        if targets.is_empty() {
            self.engine = None;
            self.selected_target = None;
            return;
        }
        let need_reinit = match (&self.selected_target, &self.engine) {
            (Some(sel), Some(_)) => !targets.contains(sel),
            _ => true,
        };
        if need_reinit {
            let first = targets[0].clone();
            self.selected_target = Some(first.clone());
            self.engine = Some(SysmlBehaviorEngine::new(graph, first));
            self.playing = false;
        }
    }

    pub fn canvas_animation(&self) -> Option<CanvasAnimationState> {
        self.engine.as_ref().map(|e| e.canvas_animation_state())
    }

    pub fn tick_playback(&mut self, graph: &DefinitionGraph, now_secs: f64) -> bool {
        if !self.playing {
            return false;
        }
        let interval = (1.0 / self.speed_hz.clamp(0.25, 10.0)) as f64;
        if now_secs - self.last_tick_secs >= interval {
            self.last_tick_secs = now_secs;
            if let Some(ref mut eng) = self.engine {
                let cont = eng.step_forward(graph, self.dt_s);
                if !cont || eng.hit_breakpoint.is_some() {
                    self.playing = false;
                    if let Some(ref bp) = eng.hit_breakpoint {
                        self.status_msg = Some(format!("Breakpoint hit at {}", bp.short_name()));
                    }
                }
            }
            return true;
        }
        false
    }
}

pub(crate) enum SimulationAction {
    SelectElement(ElementId),
    ExportText {
        filename: String,
        ext: String,
        content: String,
    },
}

pub(crate) fn show_simulation_view(
    ui: &mut Ui,
    graph: &DefinitionGraph,
    state: &mut SimulationViewState,
    locale: Locale,
) -> Option<SimulationAction> {
    let palette = ThemePalette::from_visuals(ui.visuals());

    state.ensure_engine(graph);

    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(
            &mut state.sub_view,
            SimulationSubView::ExecutionMockup,
            tr(locale, TextKey::SimSubExecutionMockup),
        );
        ui.selectable_value(
            &mut state.sub_view,
            SimulationSubView::FmiRhaiSil,
            tr(locale, TextKey::SimSubFmiRhai),
        );
        if let Some(ref msg) = state.status_msg {
            ui.separator();
            ui.label(RichText::new(msg).small().color(palette.accent));
        }
    });
    ui.separator();

    match state.sub_view {
        SimulationSubView::ExecutionMockup => show_execution_and_mockup(ui, graph, state, &palette),
        SimulationSubView::FmiRhaiSil => show_fmi_and_rhai_sil(ui, graph, state, &palette),
    }
}

fn show_execution_and_mockup(
    ui: &mut Ui,
    graph: &DefinitionGraph,
    state: &mut SimulationViewState,
    palette: &ThemePalette,
) -> Option<SimulationAction> {
    let mut action: Option<SimulationAction> = None;
    let targets = list_executable_behaviors(graph);

    if targets.is_empty() {
        ui.label(
            "No executable SysML v2 Action, State, or Sequence found in the current workspace.",
        );
        return None;
    }

    // 1. Transport Bar
    ui.horizontal_wrapped(|ui| {
        let current_lbl = state
            .selected_target
            .as_ref()
            .map(BehaviorTarget::display_label)
            .unwrap_or_else(|| "Select Behavior".to_string());
        egui::ComboBox::from_id_salt("sim_behavior_target")
            .selected_text(current_lbl)
            .show_ui(ui, |ui| {
                for t in &targets {
                    if ui
                        .selectable_label(
                            state.selected_target.as_ref() == Some(t),
                            t.display_label(),
                        )
                        .clicked()
                    {
                        state.selected_target = Some(t.clone());
                        state.engine = Some(SysmlBehaviorEngine::new(graph, t.clone()));
                        state.playing = false;
                    }
                }
            });

        if ui
            .button(if state.playing { "Pause" } else { "Play" })
            .clicked()
        {
            state.playing = !state.playing;
        }
        if ui.button("Step >").clicked() {
            state.playing = false;
            if let Some(ref mut eng) = state.engine {
                eng.step_forward(graph, state.dt_s);
            }
        }
        if ui.button("< Step Back").clicked() {
            state.playing = false;
            if let Some(ref mut eng) = state.engine {
                eng.step_back();
            }
        }
        if ui.button("Reset").clicked() {
            state.playing = false;
            if let Some(ref mut eng) = state.engine {
                eng.reset(graph);
                state.status_msg = Some("Simulation reset".to_string());
            }
        }

        ui.separator();
        ui.label("dt (s):");
        ui.add(
            egui::DragValue::new(&mut state.dt_s)
                .range(0.05..=10.0)
                .speed(0.05),
        );
        ui.label("Hz:");
        ui.add(
            egui::DragValue::new(&mut state.speed_hz)
                .range(0.25..=10.0)
                .speed(0.25),
        );

        if let Some(ref eng) = state.engine {
            ui.separator();
            ui.label(
                RichText::new(format!(
                    "Step #{} | t = {:.2}s{}",
                    eng.step,
                    eng.sim_time_s,
                    if eng.completed { " [DONE]" } else { "" }
                ))
                .strong(),
            );
            if ui.button("Export SysML Snapshots").clicked() {
                action = Some(SimulationAction::ExportText {
                    filename: format!("{}_snapshots.sysml", eng.target.element_id().short_name()),
                    ext: "sysml".to_string(),
                    content: eng.export_sysml_snapshots(),
                });
            }
            if ui.button("Export CSV").clicked() {
                action = Some(SimulationAction::ExportText {
                    filename: format!("{}_trace.csv", eng.target.element_id().short_name()),
                    ext: "csv".to_string(),
                    content: eng.export_csv(),
                });
            }
        }
    });
    ui.separator();

    let mockup = derive_auto_mockup(graph);

    ScrollArea::vertical().id_salt("sim_exec_scroll").show(ui, |ui| {
        ui.columns(2, |cols| {
            // Left Column: Auto-Generated UI Mock-up (derived purely from native SysML v2)
            cols[0].heading("Auto-Generated UI Mock-up");
            cols[0].label(
                RichText::new("Derived directly from SysML v2 attributes, enums, and accept/transition triggers.")
                    .small()
                    .color(palette.text_muted),
            );

            // Signal Trigger Push-Buttons
            if !mockup.triggers.is_empty() {
                cols[0].add_space(4.0);
                cols[0].label(RichText::new("Signal Triggers").strong());
                cols[0].horizontal_wrapped(|ui| {
                    for w in &mockup.triggers {
                        if let MockupWidgetKind::SignalButton { ref signal_name } = w.kind {
                            if ui.button(format!("⚡ {}", w.label)).clicked() {
                                if let Some(ref mut eng) = state.engine {
                                    eng.inject_signal(signal_name.clone());
                                    eng.step_forward(graph, state.dt_s);
                                    state.status_msg =
                                        Some(format!("Injected trigger '{signal_name}'"));
                                }
                            }
                        }
                    }
                });
            }

            // Custom signal injector
            cols[0].horizontal(|ui| {
                ui.add(
                    TextEdit::singleline(&mut state.custom_signal_draft)
                        .hint_text("Inject custom signal...")
                        .desired_width(160.0),
                );
                if ui.button("Send").clicked() && !state.custom_signal_draft.trim().is_empty() {
                    let sig = state.custom_signal_draft.trim().to_string();
                    if let Some(ref mut eng) = state.engine {
                        eng.inject_signal(sig.clone());
                        eng.step_forward(graph, state.dt_s);
                        state.status_msg = Some(format!("Injected signal '{sig}'"));
                    }
                    state.custom_signal_draft.clear();
                }
            });

            // Interactive Controls (Sliders, Toggles, Enum Pickers)
            if !mockup.controls.is_empty() {
                cols[0].add_space(6.0);
                cols[0].label(RichText::new("Live Input Controls").strong());
                if let Some(ref mut eng) = state.engine {
                    for w in &mockup.controls {
                        match &w.kind {
                            MockupWidgetKind::Slider { min, max, .. } => {
                                let mut cur = eng
                                    .variables
                                    .get(&w.variable_key)
                                    .and_then(SimValue::as_f64)
                                    .unwrap_or(*min);
                                cols[0].horizontal(|ui| {
                                    ui.label(format!("{}:", w.label));
                                    if ui.add(egui::Slider::new(&mut cur, *min..=*max)).changed() {
                                        eng.set_variable(w.variable_key.clone(), SimValue::Real(cur));
                                    }
                                });
                            }
                            MockupWidgetKind::Toggle => {
                                let mut cur = eng
                                    .variables
                                    .get(&w.variable_key)
                                    .and_then(SimValue::as_bool)
                                    .unwrap_or(false);
                                if cols[0].checkbox(&mut cur, &w.label).changed() {
                                    eng.set_variable(w.variable_key.clone(), SimValue::Bool(cur));
                                }
                            }
                            MockupWidgetKind::EnumSelector { options } => {
                                let cur = eng
                                    .variables
                                    .get(&w.variable_key)
                                    .map(SimValue::display_compact)
                                    .unwrap_or_default();
                                cols[0].horizontal_wrapped(|ui| {
                                    ui.label(format!("{}:", w.label));
                                    for opt in options {
                                        let active = cur.ends_with(opt);
                                        if ui.selectable_label(active, opt).clicked() {
                                            eng.set_variable(
                                                w.variable_key.clone(),
                                                SimValue::Enum(opt.clone()),
                                            );
                                        }
                                    }
                                });
                            }
                            _ => {}
                        }
                    }
                }
            }

            // Indicators (LEDs & Gauges)
            if !mockup.indicators.is_empty() {
                cols[0].add_space(6.0);
                cols[0].label(RichText::new("Live Indicators & Gauges").strong());
                if let Some(ref eng) = state.engine {
                    for w in &mockup.indicators {
                        let cur_val = eng.variables.get(&w.variable_key);
                        match &w.kind {
                            MockupWidgetKind::Led => {
                                let on = cur_val.and_then(SimValue::as_bool).unwrap_or(false);
                                let col = if on {
                                    Color32::from_rgb(56, 200, 120)
                                } else {
                                    palette.text_muted
                                };
                                cols[0].horizontal(|ui| {
                                    ui.label(RichText::new("●").color(col));
                                    ui.label(format!("{}: {}", w.label, if on { "ON" } else { "OFF" }));
                                });
                            }
                            MockupWidgetKind::Gauge { min, max, unit } => {
                                let v = cur_val.and_then(SimValue::as_f64).unwrap_or(*min);
                                let frac = ((v - *min) / (*max - *min).max(1e-6)).clamp(0.0, 1.0) as f32;
                                cols[0].add(
                                    egui::ProgressBar::new(frac)
                                        .text(format!("{}: {:.2} {unit}", w.label, v)),
                                );
                            }
                            MockupWidgetKind::Readout { unit } => {
                                let s = cur_val
                                    .map(SimValue::display_compact)
                                    .unwrap_or_else(|| "—".to_string());
                                cols[0].label(format!("{}: {s} {unit}", w.label));
                            }
                            _ => {}
                        }
                    }
                }
            }

            // Right Column: Debugger (Active Performances, Breakpoints, Occurrences)
            cols[1].heading("SysML v2 Debugger & Occurrences");
            if let Some(ref mut eng) = state.engine {
                cols[1].label(RichText::new("Active Performances").strong());
                cols[1].horizontal_wrapped(|ui| {
                    for id in &eng.active_nodes {
                        if ui
                            .button(
                                RichText::new(format!("▶ {}", id.short_name()))
                                    .color(Color32::from_rgb(48, 204, 132)),
                            )
                            .clicked()
                        {
                            action = Some(SimulationAction::SelectElement(id.clone()));
                        }
                    }
                });

                // Breakpoints quick toggle on visited/active nodes
                cols[1].add_space(4.0);
                cols[1].label(RichText::new("Breakpoints (click to toggle)").strong());
                let bp_candidates: Vec<ElementId> =
                    eng.visited_nodes.iter().chain(eng.active_nodes.iter()).cloned().collect();
                cols[1].horizontal_wrapped(|ui| {
                    for id in bp_candidates {
                        let has_bp = eng.breakpoints.contains(&id);
                        let lbl = if has_bp {
                            format!("🔴 {}", id.short_name())
                        } else {
                            format!("○ {}", id.short_name())
                        };
                        if ui.selectable_label(has_bp, lbl).clicked() {
                            eng.toggle_breakpoint(&id);
                        }
                    }
                });

                // Live Signal History Plot
                if !eng.signal_history.is_empty() {
                    cols[1].add_space(6.0);
                    let mut series_map = BTreeMap::new();
                    let mut times = Vec::new();
                    for (k, pts) in eng.signal_history.iter().take(4) {
                        if times.len() < pts.len() {
                            times = pts.iter().map(|(t, _)| *t).collect();
                        }
                        series_map.insert(k.clone(), pts.iter().map(|(_, v)| *v).collect::<Vec<_>>());
                    }
                    paint_time_series_plot(&mut cols[1], "Signal History", &times, &series_map, palette, 130.0);
                }

                // Chronological Occurrence Log
                cols[1].add_space(6.0);
                cols[1].label(
                    RichText::new(format!(
                        "Occurrences & Snapshots ({} events, {} snapshots)",
                        eng.occurrences.len(),
                        eng.snapshots.len()
                    ))
                    .strong(),
                );
                for occ in eng.occurrences.iter().rev().take(25) {
                    cols[1].horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("#{} [{:.2}s]", occ.step, occ.sim_time_s))
                                .small()
                                .color(palette.text_muted),
                        );
                        ui.label(RichText::new(&occ.kind).small().strong());
                        ui.label(RichText::new(&occ.label).small());
                        if !occ.details.is_empty() {
                            ui.label(
                                RichText::new(&occ.details)
                                    .small()
                                    .color(palette.text_muted),
                            );
                        }
                    });
                }
            }
        });
    });

    action
}

fn show_fmi_and_rhai_sil(
    ui: &mut Ui,
    graph: &DefinitionGraph,
    state: &mut SimulationViewState,
    palette: &ThemePalette,
) -> Option<SimulationAction> {
    let mut action: Option<SimulationAction> = None;

    ui.horizontal_wrapped(|ui| {
        ui.label("FMI Mode:");
        ui.selectable_value(
            &mut state.fmi_mode,
            FmiMode::CoSimulation,
            "Co-Simulation (CS)",
        );
        ui.selectable_value(
            &mut state.fmi_mode,
            FmiMode::ModelExchange,
            "Model Exchange (ME)",
        );
        ui.separator();
        ui.label("ODE:");
        for m in [OdeMethod::Euler, OdeMethod::Rk4, OdeMethod::Rk45Adaptive] {
            ui.selectable_value(&mut state.ode_method, m, m.label());
        }
        ui.separator();
        ui.label("Duration (s):");
        ui.add(
            egui::DragValue::new(&mut state.duration_s)
                .range(0.5..=300.0)
                .speed(0.5),
        );
        ui.label("dt (s):");
        ui.add(
            egui::DragValue::new(&mut state.step_size_s)
                .range(0.01..=5.0)
                .speed(0.02),
        );
    });

    ui.horizontal_wrapped(|ui| {
        #[cfg(not(target_arch = "wasm32"))]
        if ui.button("Load .fmu Archive...").clicked() {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("FMI Functional Mock-up Unit", &["fmu"])
                .pick_file()
            {
                match std::fs::read(&path).and_then(|bytes| {
                    inspect_fmu_bytes(&bytes)
                        .map(|m| (bytes, m))
                        .map_err(std::io::Error::other)
                }) {
                    Ok((bytes, manifest)) => {
                        state.status_msg = Some(format!(
                            "Loaded {} ({}, {} vars)",
                            manifest.model_name,
                            manifest.fmi_version.label(),
                            manifest.variables.len()
                        ));
                        state.loaded_fmu_bytes = Some(bytes);
                        state.loaded_fmu_manifest = Some(manifest);
                    }
                    Err(e) => {
                        state.status_msg = Some(format!("FMU load failed: {e}"));
                    }
                }
            }
        }

        if ui.button("Load Built-in FMI 3.0 EV Plant").clicked() {
            match build_fmi3_virtual_archive(
                "EvThermalCruisePlant",
                &[
                    ("throttleCmd", "input", 0.55),
                    ("coolingPumpCmd", "input", 0.65),
                    ("vehicleSpeedKph", "output", 0.0),
                    ("batteryTempC", "output", 28.0),
                    ("batterySocPct", "output", 85.0),
                    ("motorPowerKw", "output", 0.0),
                ],
                true,
            ) {
                Ok(bytes) => {
                    if let Ok(manifest) = inspect_fmu_bytes(&bytes) {
                        state.loaded_fmu_manifest = Some(manifest);
                        state.loaded_fmu_bytes = Some(bytes);
                        state.status_msg =
                            Some("Built-in FMI 3.0 CS+ME+LS-BUS EV Plant loaded".to_string());
                    }
                }
                Err(e) => state.status_msg = Some(e),
            }
        }

        if ui.button("Run FMU").clicked() {
            if let Some(ref bytes) = state.loaded_fmu_bytes {
                let cfg = FmuRunConfig {
                    mode: state.fmi_mode,
                    ode_method: state.ode_method,
                    duration_s: state.duration_s,
                    step_size_s: state.step_size_s,
                    parameters: BTreeMap::new(),
                };
                match syssur_sim::fmi::run_fmu_bytes_typed(bytes, &cfg) {
                    Ok(res) => {
                        state.status_msg = Some(format!(
                            "FMU {} finished ({} steps, {} CAN frames)",
                            res.manifest.model_name,
                            res.steps,
                            res.bus_frames.len()
                        ));
                        state.fmu_result = Some(res);
                    }
                    Err(e) => state.status_msg = Some(format!("FMU run failed: {e}")),
                }
            } else {
                state.status_msg =
                    Some("Load an .fmu archive or the Built-in FMI 3.0 EV Plant first".to_string());
            }
        }

        if ui.button("▶ Run Rhai SIL Script").clicked() {
            let res = run_rhai_sil_script(graph, &state.rhai_script);
            state.status_msg = Some(if res.success {
                format!(
                    "Rhai SIL OK ({} samples, {} FMI-LS-BUS frames)",
                    res.series.times_s.len(),
                    res.bus_frames.len()
                )
            } else {
                format!(
                    "Rhai SIL error: {}",
                    res.error.as_deref().unwrap_or("unknown")
                )
            });
            state.sil_result = Some(res);
        }

        if let Some(ref res) = state.sil_result {
            if ui.button("Export SIL CSV").clicked() {
                action = Some(SimulationAction::ExportText {
                    filename: "sil_cosim.csv".to_string(),
                    ext: "csv".to_string(),
                    content: res.series.to_csv(),
                });
            }
        }
    });
    ui.separator();

    ScrollArea::vertical()
        .id_salt("sim_fmi_scroll")
        .show(ui, |ui| {
            if let Some(ref m) = state.loaded_fmu_manifest {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("FMU: {}", m.model_name)).strong());
                    ui.label(format!("[{}]", m.fmi_version.label()));
                    if m.supports_co_simulation {
                        ui.label(RichText::new("CS").color(Color32::from_rgb(72, 196, 132)));
                    }
                    if m.supports_model_exchange {
                        ui.label(RichText::new("ME").color(Color32::from_rgb(96, 175, 255)));
                    }
                    if m.has_ls_bus {
                        ui.label(
                            RichText::new("FMI-LS-BUS").color(Color32::from_rgb(245, 180, 65)),
                        );
                    }
                    if m.has_ls_wasm {
                        ui.label(
                            RichText::new("FMI-LS-WASM").color(Color32::from_rgb(196, 128, 255)),
                        );
                    }
                    ui.label(format!("({} variables)", m.variables.len()));
                });
                ui.add_space(4.0);
            }

            ui.label(RichText::new("Rhai SIL Co-Simulation Script").strong());
            ui.add(
                TextEdit::multiline(&mut state.rhai_script)
                    .code_editor()
                    .desired_rows(10)
                    .desired_width(f32::INFINITY),
            );

            // Plot latest result (Rhai SIL or direct FMU run)
            if let Some(ref res) = state.sil_result {
                if !res.series.times_s.is_empty() {
                    ui.add_space(6.0);
                    paint_time_series_plot(
                        ui,
                        "Rhai SIL Co-Simulation Signals",
                        &res.series.times_s,
                        &res.series.signals,
                        palette,
                        180.0,
                    );
                }
                if !res.bus_frames.is_empty() {
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!(
                            "FMI-LS-BUS Monitor ({} CAN/CAN-FD frames)",
                            res.bus_frames.len()
                        ))
                        .strong(),
                    );
                    for fr in res.bus_frames.iter().rev().take(12) {
                        ui.label(
                            RichText::new(format!(
                                "[{:>6} ms] {:<8} {:<10} ID=0x{:03X}  {}",
                                fr.sim_time_ms,
                                fr.protocol.label(),
                                fr.sender,
                                fr.arb_id,
                                fr.hex_payload()
                            ))
                            .monospace()
                            .small(),
                        );
                    }
                }
                if !res.logs.is_empty() {
                    ui.add_space(4.0);
                    for l in &res.logs {
                        ui.label(RichText::new(l).small().color(palette.text_muted));
                    }
                }
            } else if let Some(ref res) = state.fmu_result {
                if !res.series.times_s.is_empty() {
                    ui.add_space(6.0);
                    paint_time_series_plot(
                        ui,
                        &format!("FMU Signals ({})", res.manifest.model_name),
                        &res.series.times_s,
                        &res.series.signals,
                        palette,
                        180.0,
                    );
                }
            }
        });

    action
}

/// Shared crisp vector multi-signal time-series chart rendered via `egui::Painter`.
pub(crate) fn paint_time_series_plot(
    ui: &mut Ui,
    title: &str,
    times: &[f64],
    signals: &BTreeMap<String, Vec<f64>>,
    palette: &ThemePalette,
    height: f32,
) {
    ui.label(RichText::new(title).strong());
    let desired = Vec2::new(ui.available_width().max(200.0), height);
    let (rect, _resp) = ui.allocate_exact_size(desired, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(4), palette.elevated_bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, palette.border_hairline),
        StrokeKind::Inside,
    );

    if times.len() < 2 || signals.is_empty() {
        return;
    }

    let plot_rect = rect.shrink2(Vec2::new(36.0, 22.0));
    let t_min = times.first().copied().unwrap_or(0.0);
    let t_max = times.last().copied().unwrap_or(1.0).max(t_min + 1e-6);
    let mut y_min = f64::INFINITY;
    let mut y_max = f64::NEG_INFINITY;
    for vals in signals.values() {
        for &v in vals {
            if v.is_finite() {
                y_min = y_min.min(v);
                y_max = y_max.max(v);
            }
        }
    }
    if !y_min.is_finite() || (y_max - y_min).abs() < 1e-9 {
        y_min = 0.0;
        y_max = 100.0;
    }

    let colors = [
        Color32::from_rgb(76, 175, 255),
        Color32::from_rgb(72, 208, 134),
        Color32::from_rgb(245, 172, 64),
        Color32::from_rgb(235, 96, 118),
        Color32::from_rgb(186, 134, 252),
        Color32::from_rgb(80, 212, 212),
    ];

    for (s_idx, (_name, vals)) in signals.iter().take(6).enumerate() {
        let col = colors[s_idx % colors.len()];
        let pts: Vec<Pos2> = times
            .iter()
            .zip(vals.iter())
            .map(|(&t, &y)| {
                let fx = ((t - t_min) / (t_max - t_min)) as f32;
                let fy = 1.0 - ((y - y_min) / (y_max - y_min)) as f32;
                Pos2::new(
                    plot_rect.left() + fx * plot_rect.width(),
                    plot_rect.top() + fy * plot_rect.height(),
                )
            })
            .collect();
        for w in pts.windows(2) {
            painter.line_segment([w[0], w[1]], Stroke::new(1.6, col));
        }
    }

    painter.text(
        Pos2::new(rect.left() + 4.0, plot_rect.top()),
        egui::Align2::LEFT_TOP,
        format!("{y_max:.1}"),
        FontId::proportional(10.0),
        palette.text_muted,
    );
    painter.text(
        Pos2::new(rect.left() + 4.0, plot_rect.bottom()),
        egui::Align2::LEFT_BOTTOM,
        format!("{y_min:.1}"),
        FontId::proportional(10.0),
        palette.text_muted,
    );

    // Legend row
    ui.horizontal_wrapped(|ui| {
        for (s_idx, (name, vals)) in signals.iter().take(6).enumerate() {
            let col = colors[s_idx % colors.len()];
            let last = vals.last().copied().unwrap_or(0.0);
            ui.label(
                RichText::new(format!("■ {name}: {last:.2}"))
                    .small()
                    .color(col),
            );
        }
    });
}
