//! Native binary `.fmu` loader & runner wrapping `fmi-tools/rust-fmi` (`fmi 0.7`)
//! supporting BOTH FMI 2.0 and FMI 3.0 in Co-Simulation (CS) and Model Exchange (ME)
//! modes (using our pure-Rust ODE integrator for ME) plus FMI 3.0 binary variables (`FMI-LS-BUS`).

use crate::fmi::archive::{inspect_fmu_bytes, FmiMode, FmiStandardVersion};
use crate::fmi::ode::{integrate_step, OdeMethod};
use crate::fmi::FmuInstance;
use fmi::fmi2::import::Fmi2Import;
use fmi::fmi2::instance::{
    CoSimulation as Fmi2Cs, Common as Fmi2Common, Instance as Fmi2Inst, ModelExchange as Fmi2Me,
};
use fmi::fmi3::import::Fmi3Import;
use fmi::fmi3::instance::{InstanceCS as Fmi3CsInst, InstanceME as Fmi3MeInst};
use fmi::fmi3::{
    CoSimulation as Fmi3Cs, Common as Fmi3Common, Fmi3Model, GetSet as Fmi3GetSet,
    ModelExchange as Fmi3Me,
};
use fmi::traits::FmiImport;
use fmi::{EventFlags, CS, ME};
use std::collections::BTreeMap;
use std::io::Cursor;

type EventEvalFn = fn(f64, &[f64]) -> Result<Vec<f64>, String>;

enum NativeFmuInner {
    Fmi2Cs {
        _import: Fmi2Import,
        inst: Fmi2Inst<CS>,
    },
    Fmi2Me {
        _import: Fmi2Import,
        inst: Fmi2Inst<ME>,
        nx: usize,
        ni: usize,
    },
    Fmi3Cs {
        _import: Fmi3Import,
        inst: Fmi3CsInst,
    },
    Fmi3Me {
        _import: Fmi3Import,
        inst: Fmi3MeInst,
        nx: usize,
        ni: usize,
    },
}

/// Real OS dynamic-library FMU instance backed by `fmi-tools/rust-fmi`.
pub struct NativeFmu {
    name: String,
    mode: FmiMode,
    ode_method: OdeMethod,
    time_s: f64,
    vrs: BTreeMap<String, u32>,
    real_vrs: BTreeMap<String, u32>,
    inner: NativeFmuInner,
}

impl NativeFmu {
    /// Instantiates a native FMI 2.0 or FMI 3.0 `.fmu` archive from raw bytes in CS or ME mode.
    pub fn from_bytes(
        archive_bytes: &[u8],
        requested_mode: FmiMode,
        ode_method: OdeMethod,
        stop_time: Option<f64>,
    ) -> Result<Self, String> {
        let manifest = inspect_fmu_bytes(archive_bytes)?;
        let vrs: BTreeMap<String, u32> = manifest
            .variables
            .iter()
            .map(|v| (v.name.clone(), v.value_reference))
            .collect();
        let real_vrs: BTreeMap<String, u32> = manifest
            .variables
            .iter()
            .filter(|v| v.data_type.contains("Float") || v.data_type.contains("Real"))
            .map(|v| (v.name.clone(), v.value_reference))
            .collect();

        let effective_mode = match requested_mode {
            FmiMode::CoSimulation if manifest.supports_co_simulation => FmiMode::CoSimulation,
            FmiMode::ModelExchange if manifest.supports_model_exchange => FmiMode::ModelExchange,
            _ if manifest.supports_co_simulation => FmiMode::CoSimulation,
            _ if manifest.supports_model_exchange => FmiMode::ModelExchange,
            _ => {
                return Err(format!(
                    "FMU '{}' supports neither CS nor ME",
                    manifest.model_name
                ))
            }
        };

        let inner = match (manifest.fmi_version, effective_mode) {
            (FmiStandardVersion::Fmi2, FmiMode::CoSimulation) => {
                let imp: Fmi2Import = fmi::import::new(Cursor::new(archive_bytes.to_vec()))
                    .map_err(|e| format!("FMI 2.0 import failed: {e}"))?;
                let mut inst = imp
                    .instantiate_cs("syssur_cs", false, false)
                    .map_err(|e| format!("FMI 2.0 CS instantiate failed: {e}"))?;
                inst.setup_experiment(Some(1e-5), 0.0, stop_time)
                    .map_err(|e| format!("FMI 2.0 setup_experiment failed: {e}"))?;
                inst.enter_initialization_mode()
                    .map_err(|e| format!("FMI 2.0 enter_initialization_mode failed: {e}"))?;
                inst.exit_initialization_mode()
                    .map_err(|e| format!("FMI 2.0 exit_initialization_mode failed: {e}"))?;
                NativeFmuInner::Fmi2Cs { _import: imp, inst }
            }
            (FmiStandardVersion::Fmi2, FmiMode::ModelExchange) => {
                let imp: Fmi2Import = fmi::import::new(Cursor::new(archive_bytes.to_vec()))
                    .map_err(|e| format!("FMI 2.0 import failed: {e}"))?;
                let nx = imp
                    .model_description()
                    .model_structure
                    .derivatives
                    .unknowns
                    .len();
                let ni = imp
                    .model_description()
                    .number_of_event_indicators
                    .unwrap_or(0) as usize;
                let mut inst = imp
                    .instantiate_me("syssur_me", false, false)
                    .map_err(|e| format!("FMI 2.0 ME instantiate failed: {e}"))?;
                inst.setup_experiment(Some(1e-5), 0.0, stop_time)
                    .map_err(|e| format!("FMI 2.0 setup_experiment failed: {e}"))?;
                inst.enter_initialization_mode()
                    .map_err(|e| format!("FMI 2.0 enter_initialization_mode failed: {e}"))?;
                inst.exit_initialization_mode()
                    .map_err(|e| format!("FMI 2.0 exit_initialization_mode failed: {e}"))?;
                let mut flags = EventFlags::default();
                inst.new_discrete_states(&mut flags)
                    .map_err(|e| format!("FMI 2.0 initial discrete-state update failed: {e}"))?;
                inst.enter_continuous_time_mode()
                    .map_err(|e| format!("FMI 2.0 enter_continuous_time_mode failed: {e}"))?;
                NativeFmuInner::Fmi2Me {
                    _import: imp,
                    inst,
                    nx,
                    ni,
                }
            }
            (FmiStandardVersion::Fmi3, FmiMode::CoSimulation) => {
                let imp: Fmi3Import = fmi::import::new(Cursor::new(archive_bytes.to_vec()))
                    .map_err(|e| format!("FMI 3.0 import failed: {e}"))?;
                let mut inst = imp
                    .instantiate_cs("syssur_cs", false, false, false, false, &[])
                    .map_err(|e| format!("FMI 3.0 CS instantiate failed: {e}"))?;
                inst.enter_initialization_mode(Some(1e-5), 0.0, stop_time)
                    .map_err(|e| format!("FMI 3.0 enter_initialization_mode failed: {e}"))?;
                inst.exit_initialization_mode()
                    .map_err(|e| format!("FMI 3.0 exit_initialization_mode failed: {e}"))?;
                NativeFmuInner::Fmi3Cs { _import: imp, inst }
            }
            (FmiStandardVersion::Fmi3, FmiMode::ModelExchange) => {
                let imp: Fmi3Import = fmi::import::new(Cursor::new(archive_bytes.to_vec()))
                    .map_err(|e| format!("FMI 3.0 import failed: {e}"))?;
                let mut inst = imp
                    .instantiate_me("syssur_me", false, false)
                    .map_err(|e| format!("FMI 3.0 ME instantiate failed: {e}"))?;
                inst.enter_initialization_mode(Some(1e-5), 0.0, stop_time)
                    .map_err(|e| format!("FMI 3.0 enter_initialization_mode failed: {e}"))?;
                inst.exit_initialization_mode()
                    .map_err(|e| format!("FMI 3.0 exit_initialization_mode failed: {e}"))?;
                let mut flags = EventFlags::default();
                inst.update_discrete_states(&mut flags)
                    .map_err(|e| format!("FMI 3.0 initial discrete-state update failed: {e}"))?;
                inst.enter_continuous_time_mode()
                    .map_err(|e| format!("FMI 3.0 enter_continuous_time_mode failed: {e}"))?;
                let nx = inst
                    .get_number_of_continuous_states()
                    .map_err(|e| format!("FMI3 get_number_of_continuous_states: {e}"))?;
                let ni = inst
                    .get_number_of_event_indicators()
                    .map_err(|e| format!("FMI3 get_number_of_event_indicators: {e}"))?;
                NativeFmuInner::Fmi3Me {
                    _import: imp,
                    inst,
                    nx,
                    ni,
                }
            }
        };

        Ok(Self {
            name: manifest.model_name,
            mode: effective_mode,
            ode_method,
            time_s: 0.0,
            vrs,
            real_vrs,
            inner,
        })
    }

    fn vr_of(&self, name: &str) -> Result<u32, String> {
        self.vrs
            .get(name)
            .copied()
            .ok_or_else(|| format!("FMU '{}': unknown variable '{name}'", self.name))
    }
}

impl FmuInstance for NativeFmu {
    fn name(&self) -> &str {
        &self.name
    }

    fn mode(&self) -> FmiMode {
        self.mode
    }

    fn variable_names(&self) -> Vec<String> {
        self.vrs.keys().cloned().collect()
    }

    fn real_variable_names(&self) -> Vec<String> {
        self.real_vrs.keys().cloned().collect()
    }

    fn set_f64(&mut self, name: &str, value: f64) -> Result<(), String> {
        let vr = self.real_vrs.get(name).copied().ok_or_else(|| {
            format!(
                "FMU '{}': variable '{name}' is not a Real/Float variable",
                self.name
            )
        })?;
        match &mut self.inner {
            NativeFmuInner::Fmi2Cs { inst, .. } => inst
                .set_real(&[vr], &[value])
                .map(|_| ())
                .map_err(|e| format!("FMI2 set_real '{name}': {e}")),
            NativeFmuInner::Fmi2Me { inst, .. } => inst
                .set_real(&[vr], &[value])
                .map(|_| ())
                .map_err(|e| format!("FMI2 ME set_real '{name}': {e}")),
            NativeFmuInner::Fmi3Cs { inst, .. } => inst
                .set_float64(&[vr], &[value])
                .map(|_| ())
                .map_err(|e| format!("FMI3 set_float64 '{name}': {e}")),
            NativeFmuInner::Fmi3Me { inst, .. } => inst
                .set_float64(&[vr], &[value])
                .map(|_| ())
                .map_err(|e| format!("FMI3 ME set_float64 '{name}': {e}")),
        }
    }

    fn get_f64(&mut self, name: &str) -> Result<f64, String> {
        let vr = self.real_vrs.get(name).copied().ok_or_else(|| {
            format!(
                "FMU '{}': variable '{name}' is not a Real/Float variable",
                self.name
            )
        })?;
        let mut out = [0.0f64];
        match &mut self.inner {
            NativeFmuInner::Fmi2Cs { inst, .. } => inst
                .get_real(&[vr], &mut out)
                .map(|_| out[0])
                .map_err(|e| format!("FMI2 get_real '{name}': {e}")),
            NativeFmuInner::Fmi2Me { inst, .. } => inst
                .get_real(&[vr], &mut out)
                .map(|_| out[0])
                .map_err(|e| format!("FMI2 ME get_real '{name}': {e}")),
            NativeFmuInner::Fmi3Cs { inst, .. } => inst
                .get_float64(&[vr], &mut out)
                .map(|_| out[0])
                .map_err(|e| format!("FMI3 get_float64 '{name}': {e}")),
            NativeFmuInner::Fmi3Me { inst, .. } => inst
                .get_float64(&[vr], &mut out)
                .map(|_| out[0])
                .map_err(|e| format!("FMI3 ME get_float64 '{name}': {e}")),
        }
    }

    fn set_binary(&mut self, name: &str, data: &[u8]) -> Result<(), String> {
        let vr = self.vr_of(name)?;
        match &mut self.inner {
            NativeFmuInner::Fmi3Cs { inst, .. } => inst
                .set_binary(&[vr], &[data])
                .map_err(|e| format!("FMI3 set_binary '{name}': {e}")),
            NativeFmuInner::Fmi3Me { inst, .. } => inst
                .set_binary(&[vr], &[data])
                .map_err(|e| format!("FMI3 ME set_binary '{name}': {e}")),
            _ => Err("Binary variables (FMI-LS-BUS) require FMI 3.0".to_string()),
        }
    }

    fn get_binary(&mut self, name: &str) -> Result<Vec<u8>, String> {
        let vr = self.vr_of(name)?;
        let mut buf = vec![0u8; 4096];
        let mut slices: [&mut [u8]; 1] = [buf.as_mut_slice()];
        let sizes = match &mut self.inner {
            NativeFmuInner::Fmi3Cs { inst, .. } => inst
                .get_binary(&[vr], &mut slices)
                .map_err(|e| format!("FMI3 get_binary '{name}': {e}"))?,
            NativeFmuInner::Fmi3Me { inst, .. } => inst
                .get_binary(&[vr], &mut slices)
                .map_err(|e| format!("FMI3 ME get_binary '{name}': {e}"))?,
            _ => return Err("Binary variables (FMI-LS-BUS) require FMI 3.0".to_string()),
        };
        let len = sizes
            .first()
            .copied()
            .ok_or_else(|| format!("FMI3 get_binary '{name}' returned no size"))?;
        buf.truncate(len);
        Ok(buf)
    }

    fn step(&mut self, dt: f64) -> Result<(), String> {
        let t0 = self.time_s;
        let method = self.ode_method;
        match &mut self.inner {
            NativeFmuInner::Fmi2Cs { inst, .. } => {
                inst.do_step(t0, dt, true)
                    .map_err(|e| format!("FMI2 do_step failed: {e}"))?;
                self.time_s += dt;
            }
            NativeFmuInner::Fmi3Cs { inst, .. } => {
                let mut event_needed = false;
                let mut terminate = false;
                let mut early = false;
                let mut last_t = t0;
                inst.do_step(
                    t0,
                    dt,
                    true,
                    &mut event_needed,
                    &mut terminate,
                    &mut early,
                    &mut last_t,
                )
                .map_err(|e| format!("FMI3 do_step failed: {e}"))?;
                self.time_s = if early { last_t } else { t0 + dt };
            }
            NativeFmuInner::Fmi2Me { inst, nx, ni, .. } => {
                let nx_v = *nx;
                let ni_v = *ni;
                let mut y0 = vec![0.0; nx_v];
                if nx_v > 0 {
                    inst.get_continuous_states(&mut y0)
                        .map_err(|e| format!("FMI2 get_continuous_states: {e}"))?;
                }
                let ev_opt: Option<EventEvalFn> = None;
                let outcome = integrate_step(
                    method,
                    t0,
                    &y0,
                    dt,
                    1e-5,
                    |t, y, dy| {
                        inst.set_time(t)
                            .map_err(|e| format!("FMI2 set_time: {e}"))?;
                        inst.set_continuous_states(y)
                            .map_err(|e| format!("FMI2 set_continuous_states: {e}"))?;
                        inst.get_derivatives(dy)
                            .map_err(|e| format!("FMI2 get_derivatives: {e}"))?;
                        Ok(())
                    },
                    ev_opt,
                )?;
                inst.set_time(outcome.t_end)
                    .map_err(|e| format!("FMI2 set_time end: {e}"))?;
                if nx_v > 0 {
                    inst.set_continuous_states(&outcome.y_end)
                        .map_err(|e| format!("FMI2 set_continuous_states end: {e}"))?;
                }
                if ni_v > 0 {
                    let mut z = vec![0.0; ni_v];
                    inst.get_event_indicators(&mut z)
                        .map_err(|e| format!("FMI2 get_event_indicators: {e}"))?;
                }
                let mut enter_ev = false;
                let mut term = false;
                inst.completed_integrator_step(true, &mut enter_ev, &mut term)
                    .map_err(|e| format!("FMI2 completed_integrator_step: {e}"))?;
                if enter_ev {
                    inst.enter_event_mode()
                        .map_err(|e| format!("FMI2 enter_event_mode: {e}"))?;
                    let mut flags = EventFlags::default();
                    inst.new_discrete_states(&mut flags)
                        .map_err(|e| format!("FMI2 update_discrete_states: {e}"))?;
                    inst.enter_continuous_time_mode()
                        .map_err(|e| format!("FMI2 enter_continuous_time_mode: {e}"))?;
                }
                self.time_s = outcome.t_end;
            }
            NativeFmuInner::Fmi3Me { inst, nx, ni, .. } => {
                let nx_v = *nx;
                let ni_v = *ni;
                let mut y0 = vec![0.0; nx_v];
                if nx_v > 0 {
                    inst.get_continuous_states(&mut y0)
                        .map_err(|e| format!("FMI3 get_continuous_states: {e}"))?;
                }
                let ev_opt: Option<EventEvalFn> = None;
                let outcome = integrate_step(
                    method,
                    t0,
                    &y0,
                    dt,
                    1e-5,
                    |t, y, dy| {
                        inst.set_time(t)
                            .map_err(|e| format!("FMI3 set_time: {e}"))?;
                        inst.set_continuous_states(y)
                            .map_err(|e| format!("FMI3 set_continuous_states: {e}"))?;
                        inst.get_continuous_state_derivatives(dy)
                            .map_err(|e| format!("FMI3 get_derivatives: {e}"))?;
                        Ok(())
                    },
                    ev_opt,
                )?;
                inst.set_time(outcome.t_end)
                    .map_err(|e| format!("FMI3 set_time end: {e}"))?;
                if nx_v > 0 {
                    inst.set_continuous_states(&outcome.y_end)
                        .map_err(|e| format!("FMI3 set_continuous_states end: {e}"))?;
                }
                if ni_v > 0 {
                    let mut z = vec![0.0; ni_v];
                    inst.get_event_indicators(&mut z)
                        .map_err(|e| format!("FMI3 get_event_indicators: {e}"))?;
                }
                let mut enter_ev = false;
                let mut term = false;
                inst.completed_integrator_step(true, &mut enter_ev, &mut term)
                    .map_err(|e| format!("FMI3 completed_integrator_step: {e}"))?;
                if enter_ev {
                    inst.enter_event_mode()
                        .map_err(|e| format!("FMI3 enter_event_mode: {e}"))?;
                    let mut flags = EventFlags::default();
                    inst.update_discrete_states(&mut flags)
                        .map_err(|e| format!("FMI3 update_discrete_states: {e}"))?;
                    inst.enter_continuous_time_mode()
                        .map_err(|e| format!("FMI3 enter_continuous_time_mode: {e}"))?;
                }
                self.time_s = outcome.t_end;
            }
        }
        Ok(())
    }

    fn current_time(&self) -> f64 {
        self.time_s
    }
}
