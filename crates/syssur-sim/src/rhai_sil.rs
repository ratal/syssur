//! Unified sandboxed Rhai SIL (Software-in-the-Loop) simulation engine shared between
//! `syssur-app` (Native & WASM) and `syssur-cli::code_mode`, exposing FMI 2.0/3.0 CS+ME,
//! FMI-LS-BUS, native SysML v2 behavioral stepping, Monte-Carlo, Trade Studies, and solvers.

use crate::behavior::{list_executable_behaviors, SysmlBehaviorEngine};
use crate::expr::SimValue;
use crate::fmi::archive::FmiMode;
use crate::fmi::bus::{decode_ls_bus_operations, encode_ls_bus_operations, BusFrame, BusProtocol};
use crate::fmi::ode::OdeMethod;
use crate::fmi::virtual_fmu::{VirtualFmu, VirtualFmuSpec};
use crate::fmi::{FmuInstance, TimeSeriesTable};
use crate::solvers::tabular::parse_csv;
use crate::solvers::{evaluate_external_solver, SolverBackend, SolverRequest};
use crate::study::{
    default_monte_carlo_from_graph, run_monte_carlo, run_trade_study, Distribution,
    MonteCarloConfig, MonteCarloInput, MonteCarloOutputExpr,
};
use rhai::module_resolvers::DummyModuleResolver;
use rhai::serde::to_dynamic;
use rhai::{Array, Dynamic, Engine, EvalAltResult, Map};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use syssur_model::DefinitionGraph;

/// Default ready-to-run Rhai SIL controller script coupled to the EV Thermal & Cruise virtual FMU.
pub const DEFAULT_EV_SIL_RHAI_SCRIPT: &str = r#"// Syssur Rhai SIL Co-Simulation (FMI 3.0 Model Exchange + FMI-LS-BUS CAN-FD)
fmu_register_ev_plant("plant", "me", "rk4");

let target_speed = 90.0;
let dt = 0.25;
let t = 0.0;

for i in 0..80 {
    let v = fmu_get("plant", "vehicleSpeedKph");
    let temp = fmu_get("plant", "batteryTempC");
    let soc = fmu_get("plant", "batterySocPct");

    // Simple PI cruise controller + thermal cooling loop
    let err = target_speed - v;
    let throttle = (err * 0.035 + 0.22);
    if throttle < 0.0 { throttle = 0.0; }
    if throttle > 1.0 { throttle = 1.0; }

    let pump = 0.35;
    if temp > 34.0 { pump = 0.75; }
    if temp > 40.0 { pump = 1.0; }

    fmu_set("plant", "throttleCmd", throttle);
    fmu_set("plant", "coolingPumpCmd", pump);
    fmu_step("plant", dt);
    t += dt;

    let pwr = fmu_get("plant", "motorPowerKw");
    record(t, "vehicleSpeedKph", v);
    record(t, "batteryTempC", temp);
    record(t, "batterySocPct", soc);
    record(t, "throttleCmd", throttle * 100.0);
    record(t, "coolingPumpCmd", pump * 100.0);
    record(t, "motorPowerKw", pwr);

    if i % 10 == 0 {
        fmu_bus_send("plant", 0x120, [i, (throttle * 100.0).to_int(), (pump * 100.0).to_int()]);
        let _rx = fmu_bus_recv("plant");
    }
}

log("SIL complete: final speed = " + fmu_get("plant", "vehicleSpeedKph") + " km/h, Tbat = " + fmu_get("plant", "batteryTempC") + " C");
#{
    final_speed_kph: fmu_get("plant", "vehicleSpeedKph"),
    final_battery_temp_c: fmu_get("plant", "batteryTempC"),
    final_soc_pct: fmu_get("plant", "batterySocPct"),
}
"#;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SilRunResult {
    pub success: bool,
    pub series: TimeSeriesTable,
    pub bus_frames: Vec<BusFrame>,
    pub logs: Vec<String>,
    pub value: serde_json::Value,
    pub error: Option<String>,
}

struct SendFmu(Box<dyn FmuInstance>);
// SAFETY: `SendFmu` is only ever accessed through `Arc<Mutex<SilRuntime>>`, guaranteeing exclusive serialized access.
unsafe impl Send for SendFmu {}

struct SilRuntime {
    graph: DefinitionGraph,
    fmus: BTreeMap<String, SendFmu>,
    behavior: Option<SysmlBehaviorEngine>,
    bus_frames: Vec<BusFrame>,
    logs: Vec<String>,
}

fn rhai_err(msg: impl Into<String>) -> Box<EvalAltResult> {
    Box::new(EvalAltResult::ErrorRuntime(
        Dynamic::from(msg.into()),
        rhai::Position::NONE,
    ))
}

/// Registers all Syssur SIL primitives (`fmu_*`, `sim_*`, `run_monte_carlo`, `run_trade_study`,
/// `solver_eval`, `load_csv`, `record`, `log`) onto any `rhai::Engine`.
pub fn register_sil_functions(
    engine: &mut Engine,
    graph: DefinitionGraph,
) -> Arc<Mutex<SilCapture>> {
    let rt = Arc::new(Mutex::new(SilRuntime {
        graph,
        fmus: BTreeMap::new(),
        behavior: None,
        bus_frames: Vec::new(),
        logs: Vec::new(),
    }));
    let capture = Arc::new(Mutex::new(SilCapture::default()));

    // Keep handle to flush runtime output after script execution
    {
        let rt_c = rt.clone();
        let cap_c = capture.clone();
        engine.register_fn("log", move |msg: &str| {
            if let Ok(mut st) = rt_c.lock() {
                st.logs.push(msg.to_string());
            }
            if let Ok(mut c) = cap_c.lock() {
                c.logs.push(msg.to_string());
            }
        });
    }

    {
        let cap_c = capture.clone();
        engine.register_fn("record", move |t: f64, signal: &str, value: f64| {
            let key_ms = (t * 1000.0).round() as i64;
            if let Ok(mut c) = cap_c.lock() {
                c.series_rows
                    .entry(key_ms)
                    .or_default()
                    .insert(signal.to_string(), value);
            }
        });
    }

    {
        let rt_c = rt.clone();
        engine.register_fn(
            "fmu_register_ev_plant",
            move |name: &str, mode_str: &str, ode_str: &str| -> Result<(), Box<EvalAltResult>> {
                let mut spec = VirtualFmuSpec::ev_thermal_cruise_plant();
                spec.name = name.to_string();
                spec.mode = FmiMode::parse_str(mode_str).unwrap_or(FmiMode::ModelExchange);
                spec.ode_method = OdeMethod::parse_str(ode_str).unwrap_or(OdeMethod::Rk4);
                let mut st = rt_c
                    .lock()
                    .map_err(|_| rhai_err("SIL state lock poisoned"))?;
                st.fmus
                    .insert(name.to_string(), SendFmu(Box::new(VirtualFmu::new(spec))));
                Ok(())
            },
        );
    }

    {
        let rt_c = rt.clone();
        engine.register_fn(
            "fmu_register_virtual",
            move |name: &str,
                  init_vars: Map,
                  derivs: Map,
                  outputs: Map|
                  -> Result<(), Box<EvalAltResult>> {
                let mut initial_vars = BTreeMap::new();
                for (k, v) in init_vars {
                    if let Ok(f) = v.as_float() {
                        initial_vars.insert(k.to_string(), f);
                    } else if let Ok(i) = v.as_int() {
                        initial_vars.insert(k.to_string(), i as f64);
                    }
                }
                let mut state_derivatives = BTreeMap::new();
                for (k, v) in derivs {
                    state_derivatives.insert(k.to_string(), v.to_string());
                }
                let mut output_equations = BTreeMap::new();
                for (k, v) in outputs {
                    output_equations.insert(k.to_string(), v.to_string());
                }
                let spec = VirtualFmuSpec {
                    name: name.to_string(),
                    mode: if state_derivatives.is_empty() {
                        FmiMode::CoSimulation
                    } else {
                        FmiMode::ModelExchange
                    },
                    ode_method: OdeMethod::Rk4,
                    initial_vars,
                    state_derivatives,
                    output_equations,
                    event_indicators: Vec::new(),
                    bus_tx_arb_id: None,
                };
                let mut st = rt_c
                    .lock()
                    .map_err(|_| rhai_err("SIL state lock poisoned"))?;
                st.fmus
                    .insert(name.to_string(), SendFmu(Box::new(VirtualFmu::new(spec))));
                Ok(())
            },
        );
    }

    #[cfg(all(not(target_arch = "wasm32"), feature = "native-fmi"))]
    {
        let rt_c = rt.clone();
        engine.register_fn(
            "fmu_load",
            move |name: &str, path: &str, mode_str: &str| -> Result<(), Box<EvalAltResult>> {
                let bytes = std::fs::read(path)
                    .map_err(|e| rhai_err(format!("Failed to read FMU '{path}': {e}")))?;
                let mode = FmiMode::parse_str(mode_str).unwrap_or(FmiMode::CoSimulation);
                let inst =
                    crate::fmi::native::NativeFmu::from_bytes(&bytes, mode, OdeMethod::Rk4, None)
                        .map_err(rhai_err)?;
                let mut st = rt_c
                    .lock()
                    .map_err(|_| rhai_err("SIL state lock poisoned"))?;
                st.fmus.insert(name.to_string(), SendFmu(Box::new(inst)));
                Ok(())
            },
        );
    }

    {
        let rt_c = rt.clone();
        engine.register_fn(
            "fmu_set",
            move |name: &str, var: &str, val: f64| -> Result<(), Box<EvalAltResult>> {
                let mut st = rt_c
                    .lock()
                    .map_err(|_| rhai_err("SIL state lock poisoned"))?;
                let fmu = st
                    .fmus
                    .get_mut(name)
                    .ok_or_else(|| rhai_err(format!("Unknown FMU '{name}'")))?;
                fmu.0.set_f64(var, val).map_err(rhai_err)
            },
        );
    }

    {
        let rt_c = rt.clone();
        engine.register_fn(
            "fmu_get",
            move |name: &str, var: &str| -> Result<f64, Box<EvalAltResult>> {
                let mut st = rt_c
                    .lock()
                    .map_err(|_| rhai_err("SIL state lock poisoned"))?;
                let fmu = st
                    .fmus
                    .get_mut(name)
                    .ok_or_else(|| rhai_err(format!("Unknown FMU '{name}'")))?;
                fmu.0.get_f64(var).map_err(rhai_err)
            },
        );
    }

    {
        let rt_c = rt.clone();
        engine.register_fn(
            "fmu_step",
            move |name: &str, dt: f64| -> Result<(), Box<EvalAltResult>> {
                let mut st = rt_c
                    .lock()
                    .map_err(|_| rhai_err("SIL state lock poisoned"))?;
                let fmu = st
                    .fmus
                    .get_mut(name)
                    .ok_or_else(|| rhai_err(format!("Unknown FMU '{name}'")))?;
                fmu.0.step(dt).map_err(rhai_err)
            },
        );
    }

    {
        let rt_c = rt.clone();
        let cap_c = capture.clone();
        engine.register_fn(
            "fmu_bus_send",
            move |name: &str, arb_id: i64, bytes: Array| -> Result<(), Box<EvalAltResult>> {
                let data: Vec<u8> = bytes
                    .into_iter()
                    .map(|d| d.as_int().unwrap_or(0).clamp(0, 255) as u8)
                    .collect();
                let mut st = rt_c
                    .lock()
                    .map_err(|_| rhai_err("SIL state lock poisoned"))?;
                let fmu = st
                    .fmus
                    .get_mut(name)
                    .ok_or_else(|| rhai_err(format!("Unknown FMU '{name}'")))?;
                let sim_ms = (fmu.0.current_time() * 1000.0).round() as u64;
                let frame = BusFrame {
                    sim_time_ms: sim_ms,
                    sender: "rhai_ctrl".to_string(),
                    protocol: BusProtocol::CanFd,
                    arb_id: arb_id.max(0) as u32,
                    extended_id: arb_id > 0x7FF,
                    data,
                };
                let encoded = encode_ls_bus_operations(std::slice::from_ref(&frame));
                fmu.0.set_binary("can_rx", &encoded).map_err(rhai_err)?;
                st.bus_frames.push(frame.clone());
                if let Ok(mut c) = cap_c.lock() {
                    c.bus_frames.push(frame);
                }
                Ok(())
            },
        );
    }

    {
        let rt_c = rt.clone();
        let cap_c = capture.clone();
        engine.register_fn(
            "fmu_bus_recv",
            move |name: &str| -> Result<Dynamic, Box<EvalAltResult>> {
                let mut st = rt_c
                    .lock()
                    .map_err(|_| rhai_err("SIL state lock poisoned"))?;
                let fmu = st
                    .fmus
                    .get_mut(name)
                    .ok_or_else(|| rhai_err(format!("Unknown FMU '{name}'")))?;
                let sim_ms = (fmu.0.current_time() * 1000.0).round() as u64;
                let raw = fmu.0.get_binary("can_tx").map_err(rhai_err)?;
                let frames = decode_ls_bus_operations(&raw, sim_ms, name);
                if let Ok(mut c) = cap_c.lock() {
                    c.bus_frames.extend(frames.clone());
                }
                to_dynamic(&frames).map_err(|e| rhai_err(e.to_string()))
            },
        );
    }

    // Native SysML v2 Behavioral Execution hooks
    {
        let rt_c = rt.clone();
        engine.register_fn(
            "sim_start",
            move |target_name: &str| -> Result<String, Box<EvalAltResult>> {
                let mut st = rt_c
                    .lock()
                    .map_err(|_| rhai_err("SIL state lock poisoned"))?;
                let targets = list_executable_behaviors(&st.graph);
                let chosen = targets
                    .into_iter()
                    .find(|t| {
                        t.element_id()
                            .short_name()
                            .eq_ignore_ascii_case(target_name)
                            || t.element_id().as_str().eq_ignore_ascii_case(target_name)
                    })
                    .ok_or_else(|| {
                        rhai_err(format!("Executable behavior '{target_name}' not found"))
                    })?;
                let lbl = chosen.display_label();
                let beh = SysmlBehaviorEngine::new(&st.graph, chosen);
                st.behavior = Some(beh);
                Ok(lbl)
            },
        );
    }

    {
        let rt_c = rt.clone();
        engine.register_fn(
            "sim_step",
            move |dt: f64| -> Result<bool, Box<EvalAltResult>> {
                let mut st = rt_c
                    .lock()
                    .map_err(|_| rhai_err("SIL state lock poisoned"))?;
                let graph = st.graph.clone();
                let beh = st
                    .behavior
                    .as_mut()
                    .ok_or_else(|| rhai_err("No behavior started; call sim_start(name) first"))?;
                Ok(beh.step_forward(&graph, dt))
            },
        );
    }

    {
        let rt_c = rt.clone();
        engine.register_fn(
            "sim_trigger",
            move |sig: &str| -> Result<(), Box<EvalAltResult>> {
                let mut st = rt_c
                    .lock()
                    .map_err(|_| rhai_err("SIL state lock poisoned"))?;
                let beh = st
                    .behavior
                    .as_mut()
                    .ok_or_else(|| rhai_err("No behavior started; call sim_start(name) first"))?;
                beh.inject_signal(sig);
                Ok(())
            },
        );
    }

    {
        let rt_c = rt.clone();
        engine.register_fn(
            "sim_set",
            move |var: &str, val: f64| -> Result<(), Box<EvalAltResult>> {
                let mut st = rt_c
                    .lock()
                    .map_err(|_| rhai_err("SIL state lock poisoned"))?;
                let beh = st
                    .behavior
                    .as_mut()
                    .ok_or_else(|| rhai_err("No behavior started; call sim_start(name) first"))?;
                beh.set_variable(var, SimValue::Real(val));
                Ok(())
            },
        );
    }

    {
        let rt_c = rt.clone();
        engine.register_fn(
            "sim_get",
            move |var: &str| -> Result<f64, Box<EvalAltResult>> {
                let st = rt_c
                    .lock()
                    .map_err(|_| rhai_err("SIL state lock poisoned"))?;
                let beh = st
                    .behavior
                    .as_ref()
                    .ok_or_else(|| rhai_err("No behavior started; call sim_start(name) first"))?;
                Ok(beh
                    .variables
                    .get(var)
                    .and_then(SimValue::as_f64)
                    .unwrap_or(0.0))
            },
        );
    }

    {
        let rt_c = rt.clone();
        engine.register_fn(
            "sim_active_nodes",
            move || -> Result<Array, Box<EvalAltResult>> {
                let st = rt_c
                    .lock()
                    .map_err(|_| rhai_err("SIL state lock poisoned"))?;
                let beh = st
                    .behavior
                    .as_ref()
                    .ok_or_else(|| rhai_err("No behavior started; call sim_start(name) first"))?;
                Ok(beh
                    .active_nodes
                    .iter()
                    .map(|id| Dynamic::from(id.short_name().to_string()))
                    .collect())
            },
        );
    }

    // Trade Study & Monte-Carlo Rhai functions
    {
        let rt_c = rt.clone();
        engine.register_fn(
            "run_trade_study",
            move |study_name: &str| -> Result<Dynamic, Box<EvalAltResult>> {
                let st = rt_c
                    .lock()
                    .map_err(|_| rhai_err("SIL state lock poisoned"))?;
                let filter = if study_name.trim().is_empty() {
                    None
                } else {
                    Some(study_name)
                };
                let rep = run_trade_study(&st.graph, filter, &[], &BTreeMap::new());
                to_dynamic(&rep).map_err(|e| rhai_err(e.to_string()))
            },
        );
    }

    {
        let rt_c = rt.clone();
        engine.register_fn(
            "run_monte_carlo",
            move |samples: i64, seed: i64| -> Result<Dynamic, Box<EvalAltResult>> {
                let st = rt_c
                    .lock()
                    .map_err(|_| rhai_err("SIL state lock poisoned"))?;
                let mut cfg: MonteCarloConfig = default_monte_carlo_from_graph(&st.graph);
                cfg.samples = samples.max(10) as usize;
                cfg.seed = seed.max(1) as u64;
                if cfg.inputs.is_empty() {
                    cfg.inputs.push(MonteCarloInput {
                        name: "x".to_string(),
                        distribution: Distribution::Normal {
                            mean: 10.0,
                            std_dev: 1.0,
                        },
                    });
                    cfg.outputs.push(MonteCarloOutputExpr {
                        name: "x".to_string(),
                        expression: "x".to_string(),
                    });
                }
                let rep = run_monte_carlo(&cfg).map_err(rhai_err)?;
                to_dynamic(&rep).map_err(|e| rhai_err(e.to_string()))
            },
        );
    }

    {
        engine.register_fn(
            "solver_eval",
            move |backend: &str, expr: &str, inputs: Map| -> Result<Dynamic, Box<EvalAltResult>> {
                let bk = SolverBackend::parse_str(backend)
                    .ok_or_else(|| rhai_err(format!("Unknown solver backend '{backend}'")))?;
                let mut in_map = BTreeMap::new();
                for (k, v) in inputs {
                    if let Ok(f) = v.as_float() {
                        in_map.insert(k.to_string(), f);
                    } else if let Ok(i) = v.as_int() {
                        in_map.insert(k.to_string(), i as f64);
                    }
                }
                let resp = evaluate_external_solver(&SolverRequest {
                    backend: bk,
                    script_or_expression: expr.to_string(),
                    inputs: in_map,
                    endpoint_url: None,
                    timeout_ms: 15_000,
                });
                to_dynamic(&resp).map_err(|e| rhai_err(e.to_string()))
            },
        );
    }

    {
        engine.register_fn(
            "load_csv",
            |csv_text: &str| -> Result<Dynamic, Box<EvalAltResult>> {
                let ds = parse_csv("inline.csv", csv_text);
                to_dynamic(ds.to_time_series(0.1)).map_err(|e| rhai_err(e.to_string()))
            },
        );
    }

    {
        let rt_c = rt.clone();
        engine.register_fn(
            "eval_sampled",
            move |name: &str, x: f64| -> Result<f64, Box<EvalAltResult>> {
                let st = rt_c
                    .lock()
                    .map_err(|_| rhai_err("SIL state lock poisoned"))?;
                let tables = crate::domain_libs::extract_sampled_functions(&st.graph);
                let tbl = tables
                    .get(name)
                    .ok_or_else(|| rhai_err(format!("Unknown SampledFunction '{name}'")))?;
                tbl.evaluate_linear(x)
                    .ok_or_else(|| rhai_err(format!("x={x} out of domain bounds for '{name}'")))
            },
        );
    }

    capture
}

#[derive(Default)]
pub struct SilCapture {
    pub series_rows: BTreeMap<i64, BTreeMap<String, f64>>,
    pub bus_frames: Vec<BusFrame>,
    pub logs: Vec<String>,
}

/// Runs a standalone sandboxed Rhai SIL script against a `DefinitionGraph` (works on Native & WASM).
pub fn run_rhai_sil_script(graph: &DefinitionGraph, script: &str) -> SilRunResult {
    let mut engine = Engine::new();
    engine.set_module_resolver(DummyModuleResolver::new());
    engine.set_max_operations(500_000);
    engine.set_max_call_levels(32);
    engine.set_max_expr_depths(64, 32);
    engine.set_max_string_size(2 * 1024 * 1024);
    engine.set_max_array_size(20_000);
    engine.set_max_map_size(4_000);

    let capture = register_sil_functions(&mut engine, graph.clone());

    let eval_res = engine.eval::<Dynamic>(script);
    let (series, bus_frames, logs) = match capture.lock() {
        Ok(g) => {
            let mut series = TimeSeriesTable::default();
            for (&ms, row) in &g.series_rows {
                series.record_row((ms as f64) / 1000.0, row);
            }
            (series, g.bus_frames.clone(), g.logs.clone())
        }
        Err(e) => {
            return SilRunResult {
                success: false,
                series: TimeSeriesTable::default(),
                bus_frames: Vec::new(),
                logs: Vec::new(),
                value: serde_json::Value::Null,
                error: Some(format!("SIL capture state lock poisoned: {e}")),
            };
        }
    };

    match eval_res {
        Ok(val) => {
            let json_val = rhai::serde::from_dynamic::<serde_json::Value>(&val)
                .unwrap_or(serde_json::Value::Null);
            SilRunResult {
                success: true,
                series,
                bus_frames,
                logs,
                value: json_val,
                error: None,
            }
        }
        Err(e) => SilRunResult {
            success: false,
            series,
            bus_frames,
            logs,
            value: serde_json::Value::Null,
            error: Some(e.to_string()),
        },
    }
}
