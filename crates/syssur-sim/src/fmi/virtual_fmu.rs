//! Pure-Rust virtual FMI 3.0 FMU supporting BOTH Co-Simulation (CS) and Model Exchange (ME)
//! plus FMI-LS-BUS CAN frames, running identically on Native and `wasm32-unknown-unknown`.

use crate::expr::{eval_f64, SimValue};
use crate::fmi::archive::FmiMode;
use crate::fmi::bus::{decode_ls_bus_operations, encode_ls_bus_operations, BusFrame, BusProtocol};
use crate::fmi::ode::{integrate_step, OdeMethod};
use crate::fmi::FmuInstance;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Built-in declarative definition for a pure-Rust virtual FMU (CS or ME).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VirtualFmuSpec {
    pub name: String,
    pub mode: FmiMode,
    pub ode_method: OdeMethod,
    pub initial_vars: BTreeMap<String, f64>,
    /// For Model Exchange: state variable name -> derivative expression `dx/dt = expr(vars, t)`
    pub state_derivatives: BTreeMap<String, String>,
    /// Algebraic / output update equations evaluated after each step: `var -> expr(vars, t)`
    pub output_equations: BTreeMap<String, String>,
    /// Optional event indicator expressions (sign change triggers discrete event log)
    pub event_indicators: Vec<String>,
    /// Optional CAN arbitration ID to emit a periodic FMI-LS-BUS telemetry frame
    pub bus_tx_arb_id: Option<u32>,
}

impl VirtualFmuSpec {
    /// Ready-to-run EV Battery Thermal + Longitudinal Cruise virtual FMI 3.0 Model-Exchange plant.
    pub fn ev_thermal_cruise_plant() -> Self {
        let mut initial_vars = BTreeMap::new();
        initial_vars.insert("throttleCmd".to_string(), 0.45);
        initial_vars.insert("coolingPumpCmd".to_string(), 0.60);
        initial_vars.insert("ambientTempC".to_string(), 25.0);
        initial_vars.insert("vehicleSpeedKph".to_string(), 0.0);
        initial_vars.insert("batteryTempC".to_string(), 28.0);
        initial_vars.insert("batterySocPct".to_string(), 85.0);
        initial_vars.insert("motorPowerKw".to_string(), 0.0);

        let mut state_derivatives = BTreeMap::new();
        // dv/dt (km/h per s): traction minus aero drag
        state_derivatives.insert(
            "vehicleSpeedKph".to_string(),
            "throttleCmd * 18.0 - 0.0012 * vehicleSpeedKph * vehicleSpeedKph - 0.04 * vehicleSpeedKph".to_string(),
        );
        // dT/dt (degC/s): ohmic heating minus active liquid cooling
        state_derivatives.insert(
            "batteryTempC".to_string(),
            "0.015 * throttleCmd * throttleCmd * 40.0 - (0.04 + 0.12 * coolingPumpCmd) * (batteryTempC - ambientTempC)".to_string(),
        );
        // dSoC/dt (%/s)
        state_derivatives.insert(
            "batterySocPct".to_string(),
            "-0.02 - 0.18 * throttleCmd".to_string(),
        );

        let mut output_equations = BTreeMap::new();
        output_equations.insert(
            "motorPowerKw".to_string(),
            "max(0.0, throttleCmd * 150.0 * (0.4 + 0.006 * vehicleSpeedKph))".to_string(),
        );

        Self {
            name: "EvThermalCruisePlant".to_string(),
            mode: FmiMode::ModelExchange,
            ode_method: OdeMethod::Rk4,
            initial_vars,
            state_derivatives,
            output_equations,
            event_indicators: vec!["45.0 - batteryTempC".to_string()],
            bus_tx_arb_id: Some(0x210),
        }
    }
}

pub struct VirtualFmu {
    spec: VirtualFmuSpec,
    vars: BTreeMap<String, f64>,
    state_names: Vec<String>,
    time_s: f64,
    tx_bus_buf: Vec<u8>,
    rx_frames: Vec<BusFrame>,
    event_count: usize,
}

impl VirtualFmu {
    pub fn new(spec: VirtualFmuSpec) -> Self {
        let state_names: Vec<String> = spec.state_derivatives.keys().cloned().collect();
        let vars = spec.initial_vars.clone();
        Self {
            spec,
            vars,
            state_names,
            time_s: 0.0,
            tx_bus_buf: Vec::new(),
            rx_frames: Vec::new(),
            event_count: 0,
        }
    }

    pub fn event_count(&self) -> usize {
        self.event_count
    }

    fn eval_vars_map(&self, t: f64, y_override: Option<&[f64]>) -> BTreeMap<String, SimValue> {
        let mut map = BTreeMap::new();
        for (k, &v) in &self.vars {
            map.insert(k.clone(), SimValue::Real(v));
        }
        if let Some(y) = y_override {
            for (name, &val) in self.state_names.iter().zip(y.iter()) {
                map.insert(name.clone(), SimValue::Real(val));
            }
        }
        map.insert("time".to_string(), SimValue::Real(t));
        map
    }

    fn refresh_outputs_and_bus(&mut self) -> Result<(), String> {
        let env = self.eval_vars_map(self.time_s, None);
        for (name, expr) in &self.spec.output_equations {
            let val = eval_f64(expr, &env)?;
            self.vars.insert(name.clone(), val);
        }
        if let Some(arb_id) = self.spec.bus_tx_arb_id {
            let spd = (self
                .vars
                .get("vehicleSpeedKph")
                .copied()
                .unwrap_or(0.0)
                .clamp(0.0, 255.0)) as u16;
            let temp = (self
                .vars
                .get("batteryTempC")
                .copied()
                .unwrap_or(25.0)
                .clamp(-40.0, 150.0)
                + 40.0) as u8;
            let soc = self
                .vars
                .get("batterySocPct")
                .copied()
                .unwrap_or(100.0)
                .clamp(0.0, 100.0) as u8;
            let pwr = (self
                .vars
                .get("motorPowerKw")
                .copied()
                .unwrap_or(0.0)
                .clamp(0.0, 650.0)
                * 10.0) as u16;
            let frame = BusFrame {
                sim_time_ms: (self.time_s * 1000.0).round() as u64,
                sender: self.spec.name.clone(),
                protocol: BusProtocol::CanFd,
                arb_id,
                extended_id: false,
                data: vec![
                    (spd >> 8) as u8,
                    (spd & 0xFF) as u8,
                    temp,
                    soc,
                    (pwr >> 8) as u8,
                    (pwr & 0xFF) as u8,
                ],
            };
            self.tx_bus_buf = encode_ls_bus_operations(&[frame]);
        }
        Ok(())
    }
}

impl FmuInstance for VirtualFmu {
    fn name(&self) -> &str {
        &self.spec.name
    }

    fn mode(&self) -> FmiMode {
        self.spec.mode
    }

    fn variable_names(&self) -> Vec<String> {
        self.vars.keys().cloned().collect()
    }

    fn set_f64(&mut self, name: &str, value: f64) -> Result<(), String> {
        self.vars.insert(name.to_string(), value);
        Ok(())
    }

    fn get_f64(&mut self, name: &str) -> Result<f64, String> {
        self.vars.get(name).copied().ok_or_else(|| {
            format!(
                "Virtual FMU '{}': unknown variable '{name}'",
                self.spec.name
            )
        })
    }

    fn set_binary(&mut self, _name: &str, data: &[u8]) -> Result<(), String> {
        let frames =
            decode_ls_bus_operations(data, (self.time_s * 1000.0).round() as u64, "bus_rx");
        self.rx_frames.extend(frames);
        Ok(())
    }

    fn get_binary(&mut self, _name: &str) -> Result<Vec<u8>, String> {
        Ok(self.tx_bus_buf.clone())
    }

    fn step(&mut self, dt: f64) -> Result<(), String> {
        if !self.state_names.is_empty() {
            let y0: Vec<f64> = self
                .state_names
                .iter()
                .map(|n| self.vars.get(n).copied().unwrap_or(0.0))
                .collect();
            let method = match self.spec.mode {
                FmiMode::ModelExchange => self.spec.ode_method,
                FmiMode::CoSimulation => OdeMethod::Rk4,
            };
            let state_names = self.state_names.clone();
            let deriv_exprs = self.spec.state_derivatives.clone();
            let base_vars = self.vars.clone();
            let ev_exprs = self.spec.event_indicators.clone();

            let make_env = |t: f64, y: &[f64]| {
                let mut m = BTreeMap::new();
                for (k, &v) in &base_vars {
                    m.insert(k.clone(), SimValue::Real(v));
                }
                for (n, &val) in state_names.iter().zip(y.iter()) {
                    m.insert(n.clone(), SimValue::Real(val));
                }
                m.insert("time".to_string(), SimValue::Real(t));
                m
            };

            let ev_closure = if ev_exprs.is_empty() {
                None
            } else {
                Some(|t: f64, y: &[f64]| -> Result<Vec<f64>, String> {
                    let env = make_env(t, y);
                    ev_exprs.iter().map(|e| eval_f64(e, &env)).collect()
                })
            };

            let outcome = integrate_step(
                method,
                self.time_s,
                &y0,
                dt,
                1e-5,
                |t, y, dy| {
                    let env = make_env(t, y);
                    for (idx, sname) in state_names.iter().enumerate() {
                        if let Some(expr) = deriv_exprs.get(sname) {
                            dy[idx] = eval_f64(expr, &env)?;
                        }
                    }
                    Ok(())
                },
                ev_closure,
            )?;

            for (name, val) in self.state_names.iter().zip(outcome.y_end) {
                self.vars.insert(name.clone(), val);
            }
            if outcome.event_detected {
                self.event_count += 1;
            }
        }
        self.time_s += dt;
        self.refresh_outputs_and_bus()?;
        Ok(())
    }

    fn current_time(&self) -> f64 {
        self.time_s
    }
}
