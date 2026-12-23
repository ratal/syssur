//! Syssur Simulation, FMI 2.0/3.0 Co-Simulation & Model Exchange (`fmi-tools/rust-fmi` +
//! `FMI-LS-BUS` + `FMI-LS-WASM`), Native SysML v2 / KerML Step-by-Step Behavioral Execution,
//! Auto-Generated UI Mock-ups, Multiphysics Solver Bridges, and Monte-Carlo / Trade Studies.

pub mod behavior;
pub mod domain_libs;
pub mod error;
pub mod expr;
pub mod fmi;
pub mod mockup;
pub mod rhai_sil;
pub mod solvers;
pub mod study;

pub use error::SimulationError;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::behavior::{list_executable_behaviors, BehaviorTarget, SysmlBehaviorEngine};
    use crate::fmi::archive::{
        build_fmi3_virtual_archive, inspect_fmu_bytes, FmiMode, FmiStandardVersion,
    };
    use crate::fmi::bus::{
        decode_ls_bus_operations, encode_ls_bus_operations, BusFrame, BusProtocol,
    };
    use crate::fmi::ode::{integrate_step, OdeMethod};
    use crate::fmi::virtual_fmu::{VirtualFmu, VirtualFmuSpec};
    use crate::fmi::zip_util::write_zip_entries;
    use crate::fmi::{run_fmu_bytes, CoSimMaster, FmuConnection, FmuInstance, FmuRunConfig};
    use crate::mockup::derive_auto_mockup;
    use crate::rhai_sil::{run_rhai_sil_script, DEFAULT_EV_SIL_RHAI_SCRIPT};
    use crate::solvers::tabular::{parse_csv, parse_xlsx};
    use crate::study::{
        default_monte_carlo_from_graph, run_monte_carlo, run_trade_study, Distribution,
        MonteCarloConfig, MonteCarloInput, MonteCarloOutputExpr,
    };
    use std::collections::BTreeMap;
    use syssur_lang::SysmlEngine;

    fn sample_sil_workspace() -> syssur_model::DefinitionGraph {
        let mut files = BTreeMap::new();
        files.insert(
            "ev_sil.sysml".to_string(),
            r#"
package EvThermalCruise {
    private import ScalarValues::*;
    private import TradeStudies::*;

    enum def CoolingMode {
        enum Eco;
        enum Balanced;
        enum Performance;
    }

    part def EvController {
        attribute targetSpeedKph : Real = 90.0;
        attribute batteryTempC : Real = 28.0;
        attribute coolingActive : Boolean = false;
        attribute mode : CoolingMode = CoolingMode::Balanced;
    }

    state def CruiseThermalStateMachine {
        state Standby;
        state Cruising {
            do action updateCruise;
        }
        state ThermalDerate;

        transition tEngage first Standby accept engageCruise then Cruising;
        transition tOverheat first Cruising if batteryTempC > 45.0 then ThermalDerate;
        transition tReset first ThermalDerate accept resetFault then Standby;
    }

    action def ThermalControlAction {
        action readSensors;
        action computePump;
        action applyPump;
        first readSensors then computePump;
        first computePump then applyPump;
    }

    requirement def BatteryTempReq {
        doc /* Battery pack temperature shall remain below 50 degC */
        require constraint { batteryTempC <= 50.0 }
    }

    part def AirCooledPack {
        attribute massKg : Real = 380.0;
        attribute costUsd : Real = 4200.0;
        attribute coolingPowerKw : Real = 4.5;
    }

    part def LiquidCooledPack {
        attribute massKg : Real = 415.0;
        attribute costUsd : Real = 5400.0;
        attribute coolingPowerKw : Real = 12.0;
    }

    part def ImmersionCooledPack {
        attribute massKg : Real = 440.0;
        attribute costUsd : Real = 7100.0;
        attribute coolingPowerKw : Real = 22.0;
    }

    analysis thermalTradeStudy : TradeStudy {
        subject : EvController;
        part air : AirCooledPack;
        part liquid : LiquidCooledPack;
        part immersion : ImmersionCooledPack;
    }
}
"#
            .to_string(),
        );
        SysmlEngine::parse_workspace(&files).graph
    }

    #[test]
    fn ode_rk4_and_rk45_match_analytical_decay_and_detect_zero_crossing() {
        // dy/dt = -0.5 * y, y(0) = 10.0 => y(2.0) = 10 * e^(-1)
        let exact = 10.0 * (-1.0f64).exp();
        for method in [OdeMethod::Rk4, OdeMethod::Rk45Adaptive] {
            let mut y = vec![10.0];
            let mut t = 0.0;
            for _ in 0..10 {
                type NoEvent = fn(f64, &[f64]) -> Result<Vec<f64>, String>;
                let no_ev: Option<NoEvent> = None;
                let res = integrate_step(
                    method,
                    t,
                    &y,
                    0.2,
                    1e-7,
                    |_t, st, dy| {
                        dy[0] = -0.5 * st[0];
                        Ok(())
                    },
                    no_ev,
                )
                .unwrap();
                t = res.t_end;
                y = res.y_end;
            }
            assert!(
                (y[0] - exact).abs() < 1e-4,
                "{method:?} error too large: got {} vs exact {exact}",
                y[0]
            );
        }

        // Zero crossing: y(t) = 1.0 - t crosses 0 at t = 1.0
        let ev = integrate_step(
            OdeMethod::Rk4,
            0.0,
            &[1.0],
            2.0,
            1e-6,
            |_t, _y, dy| {
                dy[0] = -1.0;
                Ok(())
            },
            Some(|_t: f64, y: &[f64]| Ok(vec![y[0]])),
        )
        .unwrap();
        assert!(ev.event_detected);
        assert!((ev.event_time.unwrap() - 1.0).abs() < 1e-3);
    }

    #[test]
    fn fmi3_archive_schema_ls_bus_and_virtual_me_cosim_work() {
        let fmu_bytes = build_fmi3_virtual_archive(
            "EvThermalCruisePlant",
            &[
                ("throttleCmd", "input", 0.5),
                ("vehicleSpeedKph", "output", 0.0),
                ("batteryTempC", "output", 28.0),
            ],
            true,
        )
        .expect("build FMI 3.0 archive");

        let manifest = inspect_fmu_bytes(&fmu_bytes).expect("inspect FMI 3.0 archive");
        assert_eq!(manifest.fmi_version, FmiStandardVersion::Fmi3);
        assert!(manifest.supports_co_simulation);
        assert!(manifest.supports_model_exchange);
        assert!(manifest.has_ls_bus);

        let run = run_fmu_bytes(
            &fmu_bytes,
            &FmuRunConfig {
                mode: FmiMode::ModelExchange,
                ode_method: OdeMethod::Rk45Adaptive,
                duration_s: 4.0,
                step_size_s: 0.2,
                parameters: BTreeMap::from([("throttleCmd".to_string(), 0.7)]),
            },
        )
        .expect("run FMI 3.0 ME");
        assert_eq!(run.steps, 20);
        assert!(!run.bus_frames.is_empty());
        let speeds = run.series.signals.get("vehicleSpeedKph").unwrap();
        assert!(speeds.last().copied().unwrap_or(0.0) > 10.0);

        // FMI-LS-BUS binary roundtrip
        let frame = BusFrame {
            sim_time_ms: 250,
            sender: "ecu".to_string(),
            protocol: BusProtocol::CanFd,
            arb_id: 0x3A1,
            extended_id: false,
            data: vec![0xDE, 0xAD, 0xBE, 0xEF],
        };
        let encoded = encode_ls_bus_operations(std::slice::from_ref(&frame));
        let decoded = decode_ls_bus_operations(&encoded, 250, "ecu");
        assert_eq!(decoded, vec![frame]);

        // Multi-FMU CoSimMaster wiring test
        let mut master = CoSimMaster::new();
        master.add_instance(
            "p1",
            Box::new(VirtualFmu::new(VirtualFmuSpec::ev_thermal_cruise_plant())),
        );
        master.add_instance(
            "p2",
            Box::new(VirtualFmu::new(VirtualFmuSpec::ev_thermal_cruise_plant())),
        );
        master.connect(FmuConnection {
            from_fmu: "p1".to_string(),
            from_var: "throttleCmd".to_string(),
            to_fmu: "p2".to_string(),
            to_var: "throttleCmd".to_string(),
        });
        assert_eq!(master.run(1.0, 0.25).unwrap(), 4);
    }

    #[test]
    fn fmu_real_start_values_ignore_boolean_and_reject_invalid_real_values() {
        use crate::fmi::archive::FmuVariableInfo;
        use crate::fmi::real_start_values;

        let variables = vec![
            FmuVariableInfo {
                name: "enabled".into(),
                value_reference: 1,
                data_type: "Boolean".into(),
                causality: "input".into(),
                variability: "discrete".into(),
                start: Some("true".into()),
                description: None,
            },
            FmuVariableInfo {
                name: "speed".into(),
                value_reference: 2,
                data_type: "Float64".into(),
                causality: "input".into(),
                variability: "continuous".into(),
                start: Some("42.5".into()),
                description: None,
            },
        ];
        assert_eq!(
            real_start_values(&variables).expect("numeric starts"),
            BTreeMap::from([("speed".to_string(), 42.5)])
        );

        let invalid = vec![FmuVariableInfo {
            start: Some("fast".into()),
            ..variables[1].clone()
        }];
        assert!(real_start_values(&invalid).is_err());
    }

    #[test]
    fn cosimulation_records_only_real_variables() {
        struct MixedVariables;

        impl FmuInstance for MixedVariables {
            fn name(&self) -> &str {
                "mixed"
            }
            fn mode(&self) -> FmiMode {
                FmiMode::CoSimulation
            }
            fn variable_names(&self) -> Vec<String> {
                vec!["enabled".into(), "speed".into()]
            }
            fn real_variable_names(&self) -> Vec<String> {
                vec!["speed".into()]
            }
            fn set_f64(&mut self, _name: &str, _value: f64) -> Result<(), String> {
                Ok(())
            }
            fn get_f64(&mut self, name: &str) -> Result<f64, String> {
                if name == "speed" {
                    Ok(12.0)
                } else {
                    Err("not a Real variable".into())
                }
            }
            fn set_binary(&mut self, _name: &str, _data: &[u8]) -> Result<(), String> {
                Ok(())
            }
            fn get_binary(&mut self, _name: &str) -> Result<Vec<u8>, String> {
                Ok(Vec::new())
            }
            fn step(&mut self, _dt: f64) -> Result<(), String> {
                Ok(())
            }
            fn current_time(&self) -> f64 {
                0.0
            }
        }

        let mut master = CoSimMaster::new();
        master.add_instance("mixed", Box::new(MixedVariables));
        master.step_all(0.1).expect("record mixed FMU");
        assert_eq!(master.series.signals.get("mixed.speed"), Some(&vec![12.0]));
        assert!(!master.series.signals.contains_key("mixed.enabled"));
    }

    #[test]
    fn native_sysml_behavior_stepping_breakpoints_step_back_and_auto_mockup() {
        let graph = sample_sil_workspace();
        let targets = list_executable_behaviors(&graph);
        assert!(targets.len() >= 2);

        let sm_target = targets
            .iter()
            .find(|t| matches!(t, BehaviorTarget::StateMachine(_)))
            .cloned()
            .expect("expected StateMachine target");
        let mut eng = SysmlBehaviorEngine::new(&graph, sm_target);
        assert!(eng
            .active_nodes
            .iter()
            .any(|id| id.short_name() == "Standby"));

        // Inject engageCruise -> transitions to Cruising
        eng.inject_signal("engageCruise");
        eng.step_forward(&graph, 0.5);
        assert!(eng
            .active_nodes
            .iter()
            .any(|id| id.short_name() == "Cruising"));

        // Set breakpoint on ThermalDerate & trigger overheat guard
        let derate_id = eng.target.element_id().child("ThermalDerate");
        eng.toggle_breakpoint(&derate_id);
        eng.set_variable("batteryTempC", expr::SimValue::Real(48.0));
        eng.step_forward(&graph, 0.5);
        assert!(eng
            .active_nodes
            .iter()
            .any(|id| id.short_name() == "ThermalDerate"));
        assert_eq!(
            eng.hit_breakpoint.as_ref().map(|i| i.short_name()),
            Some("ThermalDerate")
        );

        // Step back reverts cleanly to Cruising!
        assert!(eng.step_back());
        assert!(eng
            .active_nodes
            .iter()
            .any(|id| id.short_name() == "Cruising"));

        // Native SysML v2 snapshot export (no SCXML!)
        let snap_sysml = eng.export_sysml_snapshots();
        assert!(snap_sysml.contains("occurrence simExecution"));
        assert!(snap_sysml.contains("snapshot step_0"));

        // Auto-generated UI Mock-up without any `@UiWidget` metadata
        let mockup = derive_auto_mockup(&graph);
        assert!(mockup
            .controls
            .iter()
            .any(|w| w.variable_key == "targetSpeedKph"));
        assert!(mockup
            .controls
            .iter()
            .any(|w| w.variable_key == "coolingActive"));
        assert!(mockup
            .triggers
            .iter()
            .any(|w| w.variable_key == "engageCruise"));
    }

    #[test]
    fn rhai_sil_monte_carlo_trade_study_and_csv_xlsx_work() {
        let graph = sample_sil_workspace();

        // 1. Rhai SIL Co-Simulation script
        let sil = run_rhai_sil_script(&graph, DEFAULT_EV_SIL_RHAI_SCRIPT);
        assert!(sil.success, "Rhai SIL failed: {:?}", sil.error);
        assert!(!sil.series.times_s.is_empty());
        assert!(!sil.bus_frames.is_empty());

        // 2. Trade Study + Pareto + Tornado
        let ts = run_trade_study(&graph, None, &[], &BTreeMap::new());
        assert!(ts.alternatives.len() >= 3);
        assert!(ts.recommended.is_some());
        assert!(!ts.tornado.is_empty());
        assert!(ts.to_markdown().contains("Trade Study"));

        // 3. Monte-Carlo LHS + Quantiles + Requirement pass rate
        let mut mc_cfg = default_monte_carlo_from_graph(&graph);
        mc_cfg.samples = 200;
        mc_cfg.latin_hypercube = true;
        let mc_graph_rep = run_monte_carlo(&mc_cfg).unwrap();
        assert_eq!(mc_graph_rep.samples, 200);

        let mc_custom = run_monte_carlo(&MonteCarloConfig {
            samples: 300,
            seed: 7,
            latin_hypercube: true,
            inputs: vec![MonteCarloInput {
                name: "temp".to_string(),
                distribution: Distribution::Normal {
                    mean: 40.0,
                    std_dev: 4.0,
                },
            }],
            outputs: vec![MonteCarloOutputExpr {
                name: "margin".to_string(),
                expression: "50.0 - temp".to_string(),
            }],
            constraints: vec![("TempLimit".to_string(), "temp <= 50.0".to_string())],
        })
        .unwrap();
        assert!(mc_custom.outputs[0].p5 < mc_custom.outputs[0].p50);
        assert!(mc_custom.outputs[0].p50 < mc_custom.outputs[0].p95);
        assert!(mc_custom.overall_pass_rate_pct > 90.0);

        // 4. CSV + minimal pure-Rust XLSX import
        let csv_ds = parse_csv(
            "sensor.csv",
            "time,speed,temp\n0.0,10.0,25.0\n0.5,20.0,26.5\n",
        );
        let csv_ts = csv_ds.to_time_series(0.1);
        assert_eq!(csv_ts.times_s.len(), 2);

        let ss_xml = br#"<?xml version="1.0"?><sst><si><t>time</t></si><si><t>temp</t></si></sst>"#;
        let sh_xml = br#"<?xml version="1.0"?><worksheet><sheetData><row><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c></row><row><c r="A2"><v>0.5</v></c><c r="B2"><v>31.2</v></c></row></sheetData></worksheet>"#;
        let xlsx = write_zip_entries(&[
            ("xl/sharedStrings.xml", ss_xml),
            ("xl/worksheets/sheet1.xml", sh_xml),
        ])
        .unwrap();
        let xds = parse_xlsx("sensor.xlsx", &xlsx).unwrap();
        assert_eq!(xds.headers, vec!["time", "temp"]);
        assert_eq!(xds.rows.len(), 1);
    }

    #[test]
    fn sampled_function_interpolation_and_state_space_simulation_work() {
        use crate::domain_libs::{
            extract_sampled_functions, SampledFunctionTable, StateSpaceMode, StateSpaceModel,
        };

        // Strictly increasing table
        let inc =
            SampledFunctionTable::new("dragCoeff", vec![(0.0, 0.25), (10.0, 0.35), (20.0, 0.55)]);
        assert!((inc.evaluate_linear(5.0).unwrap() - 0.30).abs() < 1e-9);
        assert!((inc.evaluate_linear(15.0).unwrap() - 0.45).abs() < 1e-9);
        assert!(inc.evaluate_linear(-1.0).is_none());
        assert!(inc.evaluate_linear(21.0).is_none());

        // Strictly decreasing table (per SampledFunctions.sysml constraint)
        let dec =
            SampledFunctionTable::new("tempDerate", vec![(60.0, 0.5), (40.0, 1.0), (20.0, 1.0)]);
        assert!((dec.evaluate_linear(50.0).unwrap() - 0.75).abs() < 1e-9);
        assert!(dec.evaluate_linear(70.0).is_none());

        // Graph extraction + Rhai SIL `eval_sampled`
        let mut files = BTreeMap::new();
        files.insert(
            "sampled.sysml".to_string(),
            r#"
package SampledDemo {
    private import SampledFunctions::*;
    attribute torqueCurve : SampledFunction {
        attribute samples = ((0.0, 100.0), (1000.0, 200.0), (2000.0, 180.0));
    }

"#
            .to_string(),
        );
        let g = SysmlEngine::parse_workspace(&files).graph;
        let tables = extract_sampled_functions(&g);
        if let Some(tbl) = tables.get("torqueCurve") {
            assert!((tbl.evaluate_linear(500.0).unwrap() - 150.0).abs() < 1e-9);
            let res = run_rhai_sil_script(&g, "eval_sampled(\"torqueCurve\", 500.0)");
            assert!(res.success, "rhai eval_sampled failed: {:?}", res.error);
            assert!((res.value.as_f64().unwrap() - 150.0).abs() < 1e-9);
        }

        // Continuous RK4: x' = -x + u, x(0) = 0, u = 1 => x(t) = 1 - e^(-t)
        let cont = StateSpaceModel {
            name: "firstOrderLag".into(),
            mode: StateSpaceMode::Continuous,
            a_matrix: vec![vec![-1.0]],
            b_matrix: vec![vec![1.0]],
        };
        let inputs = vec![vec![1.0]; 10];
        let traj = cont.simulate(&[0.0], &inputs, 0.1);
        assert_eq!(traj.len(), 11);
        let expected = 1.0 - (-1.0f64).exp();
        assert!(
            (traj[10][0] - expected).abs() < 1e-4,
            "got {} vs exact {expected}",
            traj[10][0]
        );

        // Discrete: x(k+1) = x(k) + (-0.5*x(k) + u(k))
        let disc = StateSpaceModel {
            name: "discreteLag".into(),
            mode: StateSpaceMode::Discrete,
            a_matrix: vec![vec![-0.5]],
            b_matrix: vec![vec![1.0]],
        };
        let d_traj = disc.simulate(&[0.0], &[vec![1.0], vec![1.0]], 1.0);
        assert!((d_traj[1][0] - 1.0).abs() < 1e-9);
        assert!((d_traj[2][0] - 1.5).abs() < 1e-9);
    }

    #[test]
    fn xlsx_rejects_invalid_shared_string_references() {
        let ss_xml = br#"<?xml version="1.0"?><sst><si><t>time</t></si></sst>"#;
        let sh_xml = br#"<?xml version="1.0"?><worksheet><sheetData><row><c r="A1" t="s"><v>9</v></c></row></sheetData></worksheet>"#;
        let xlsx = write_zip_entries(&[
            ("xl/sharedStrings.xml", ss_xml),
            ("xl/worksheets/sheet1.xml", sh_xml),
        ])
        .expect("build xlsx");

        let err = parse_xlsx("broken.xlsx", &xlsx).expect_err("out-of-range index must fail");
        assert!(err.to_string().contains("out of range"));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn http_solver_surfaces_non_success_status() {
        use crate::solvers::{evaluate_external_solver, SolverBackend, SolverRequest};
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind test server");
        let addr = listener.local_addr().expect("local address");
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept request");
            let mut request = [0u8; 2048];
            let _read = stream.read(&mut request).expect("read request");
            let body = "solver unavailable";
            write!(
                stream,
                "HTTP/1.1 503 Service Unavailable\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .expect("write response");
        });

        let response = evaluate_external_solver(&SolverRequest {
            backend: SolverBackend::HttpJson,
            script_or_expression: "x".to_string(),
            inputs: BTreeMap::new(),
            endpoint_url: Some(format!("http://{addr}/solve")),
            timeout_ms: 1_000,
        });
        server.join().expect("server thread");

        assert!(!response.success);
        assert!(response
            .error
            .as_deref()
            .is_some_and(|error| error.contains("503") && error.contains("unavailable")));
    }
}
