//! Unified FMI 2.0 & 3.0 Co-Simulation + Model Exchange + FMI-LS-BUS + FMI-LS-WASM engine.

pub mod archive;
pub mod bus;
#[cfg(all(not(target_arch = "wasm32"), feature = "native-fmi"))]
pub mod native;
pub mod ode;
pub mod virtual_fmu;
pub mod zip_util;

use crate::fmi::archive::{inspect_fmu_bytes, FmiMode, FmuManifest};
use crate::fmi::bus::{decode_ls_bus_operations, BusFrame};
use crate::fmi::ode::OdeMethod;
use crate::fmi::virtual_fmu::{VirtualFmu, VirtualFmuSpec};
use crate::SimulationError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Uniform interface implemented by native `fmi` (CS/ME) FMUs and pure-Rust Virtual FMUs.
pub trait FmuInstance {
    fn name(&self) -> &str;
    fn mode(&self) -> FmiMode;
    fn variable_names(&self) -> Vec<String>;
    fn real_variable_names(&self) -> Vec<String> {
        self.variable_names()
    }
    fn set_f64(&mut self, name: &str, value: f64) -> Result<(), String>;
    fn get_f64(&mut self, name: &str) -> Result<f64, String>;
    fn set_binary(&mut self, name: &str, data: &[u8]) -> Result<(), String>;
    fn get_binary(&mut self, name: &str) -> Result<Vec<u8>, String>;
    fn step(&mut self, dt: f64) -> Result<(), String>;
    fn current_time(&self) -> f64;
}

/// Signal wiring between two FMU instances in a `CoSimMaster`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FmuConnection {
    pub from_fmu: String,
    pub from_var: String,
    pub to_fmu: String,
    pub to_var: String,
}

/// Recorded multi-signal time series output.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TimeSeriesTable {
    pub times_s: Vec<f64>,
    pub signals: BTreeMap<String, Vec<f64>>,
}

impl TimeSeriesTable {
    pub fn record_row(&mut self, t: f64, values: &BTreeMap<String, f64>) {
        self.times_s.push(t);
        for (k, &v) in values {
            let col = self.signals.entry(k.clone()).or_default();
            while col.len() + 1 < self.times_s.len() {
                col.push(0.0);
            }
            col.push(v);
        }
    }

    pub fn to_csv(&self) -> String {
        let keys: Vec<&String> = self.signals.keys().collect();
        let mut out = String::from("time_s");
        for k in &keys {
            out.push(',');
            out.push_str(k);
        }
        out.push('\n');
        for (i, &t) in self.times_s.iter().enumerate() {
            out.push_str(&format!("{t:.6}"));
            for k in &keys {
                let v = self
                    .signals
                    .get(*k)
                    .and_then(|col| col.get(i))
                    .copied()
                    .unwrap_or(0.0);
                out.push_str(&format!(",{v:.6}"));
            }
            out.push('\n');
        }
        out
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FmuRunConfig {
    pub mode: FmiMode,
    pub ode_method: OdeMethod,
    pub duration_s: f64,
    pub step_size_s: f64,
    pub parameters: BTreeMap<String, f64>,
}

impl Default for FmuRunConfig {
    fn default() -> Self {
        Self {
            mode: FmiMode::CoSimulation,
            ode_method: OdeMethod::Rk4,
            duration_s: 10.0,
            step_size_s: 0.1,
            parameters: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FmuRunResult {
    pub manifest: FmuManifest,
    pub mode_used: FmiMode,
    pub ode_method: OdeMethod,
    pub steps: usize,
    pub series: TimeSeriesTable,
    pub bus_frames: Vec<BusFrame>,
    pub notes: Vec<String>,
}

/// Multi-FMU Co-Simulation master orchestrating coupled CS/ME FMUs and `FMI-LS-BUS` routing.
pub struct CoSimMaster {
    instances: BTreeMap<String, Box<dyn FmuInstance>>,
    connections: Vec<FmuConnection>,
    pub series: TimeSeriesTable,
    pub bus_frames: Vec<BusFrame>,
    pub time_s: f64,
}

impl Default for CoSimMaster {
    fn default() -> Self {
        Self::new()
    }
}

impl CoSimMaster {
    pub fn new() -> Self {
        Self {
            instances: BTreeMap::new(),
            connections: Vec::new(),
            series: TimeSeriesTable::default(),
            bus_frames: Vec::new(),
            time_s: 0.0,
        }
    }

    pub fn add_instance(&mut self, name: impl Into<String>, inst: Box<dyn FmuInstance>) {
        self.instances.insert(name.into(), inst);
    }

    pub fn connect(&mut self, conn: FmuConnection) {
        self.connections.push(conn);
    }

    pub fn step_all(&mut self, dt: f64) -> Result<(), SimulationError> {
        // 1. Propagate wired signal connections
        let mut transfers = Vec::with_capacity(self.connections.len());
        for c in &self.connections {
            let src = self.instances.get_mut(&c.from_fmu).ok_or_else(|| {
                SimulationError::Fmu(format!(
                    "connection source FMU '{}' is not registered",
                    c.from_fmu
                ))
            })?;
            let val = src.get_f64(&c.from_var).map_err(SimulationError::Fmu)?;
            transfers.push((c.to_fmu.clone(), c.to_var.clone(), val));
        }
        for (dst_name, dst_var, val) in transfers {
            let dst = self.instances.get_mut(&dst_name).ok_or_else(|| {
                SimulationError::Fmu(format!(
                    "connection destination FMU '{dst_name}' is not registered"
                ))
            })?;
            dst.set_f64(&dst_var, val).map_err(SimulationError::Fmu)?;
        }

        // 2. Advance every FMU by dt
        self.time_s += dt;
        let sim_ms = (self.time_s * 1000.0).round() as u64;
        let mut row = BTreeMap::new();
        for (inst_name, inst) in &mut self.instances {
            inst.step(dt).map_err(SimulationError::Fmu)?;
            for vname in inst.real_variable_names() {
                let val = inst.get_f64(&vname).map_err(SimulationError::Fmu)?;
                row.insert(format!("{inst_name}.{vname}"), val);
            }
            if let Ok(bin) = inst.get_binary("can_tx") {
                if !bin.is_empty() {
                    self.bus_frames
                        .extend(decode_ls_bus_operations(&bin, sim_ms, inst_name));
                }
            }
        }
        self.series.record_row(self.time_s, &row);
        Ok(())
    }

    pub fn run(&mut self, duration_s: f64, dt: f64) -> Result<usize, SimulationError> {
        let step_dt = dt.max(1e-4);
        let n_steps = ((duration_s / step_dt).round() as usize).clamp(1, 20_000);
        for _ in 0..n_steps {
            self.step_all(step_dt)?;
        }
        Ok(n_steps)
    }
}

/// Runs a raw `.fmu` archive: uses `fmi-tools/rust-fmi` on Native when native binaries exist,
/// or falls back gracefully with full manifest inspection + virtual plant execution if pure-XML.
pub fn run_fmu_bytes(archive_bytes: &[u8], cfg: &FmuRunConfig) -> Result<FmuRunResult, String> {
    run_fmu_bytes_typed(archive_bytes, cfg).map_err(|e| e.to_string())
}

/// Strict FMU execution API that preserves the failure category.
pub fn run_fmu_bytes_typed(
    archive_bytes: &[u8],
    cfg: &FmuRunConfig,
) -> Result<FmuRunResult, SimulationError> {
    let manifest = inspect_fmu_bytes(archive_bytes).map_err(SimulationError::Fmu)?;
    let dt = cfg.step_size_s.max(1e-4);
    let n_steps = ((cfg.duration_s / dt).round() as usize).clamp(1, 20_000);
    let mut notes = Vec::new();

    #[cfg(all(not(target_arch = "wasm32"), feature = "native-fmi"))]
    if !manifest.native_binaries.is_empty() {
        let mut inst = native::NativeFmu::from_bytes(
            archive_bytes,
            cfg.mode,
            cfg.ode_method,
            Some(cfg.duration_s),
        )
        .map_err(SimulationError::Fmu)?;
        for (k, &v) in &cfg.parameters {
            inst.set_f64(k, v).map_err(SimulationError::Fmu)?;
        }
        let mode_used = inst.mode();
        let mut series = TimeSeriesTable::default();
        let mut bus_frames = Vec::new();
        let rec_vars: Vec<String> = manifest
            .variables
            .iter()
            .filter(|v| v.data_type.contains("Float") || v.data_type.contains("Real"))
            .map(|v| v.name.clone())
            .collect();
        let bin_outputs: Vec<String> = manifest
            .variables
            .iter()
            .filter(|v| v.data_type == "Binary" && v.causality.eq_ignore_ascii_case("Output"))
            .map(|v| v.name.clone())
            .collect();

        for _ in 0..n_steps {
            inst.step(dt).map_err(SimulationError::Fmu)?;
            let mut row = BTreeMap::new();
            for vn in &rec_vars {
                let val = inst.get_f64(vn).map_err(SimulationError::Fmu)?;
                row.insert(vn.clone(), val);
            }
            series.record_row(inst.current_time(), &row);
            for bn in &bin_outputs {
                let raw = inst.get_binary(bn).map_err(SimulationError::Fmu)?;
                if !raw.is_empty() {
                    bus_frames.extend(decode_ls_bus_operations(
                        &raw,
                        (inst.current_time() * 1000.0).round() as u64,
                        &manifest.model_name,
                    ));
                }
            }
        }
        return Ok(FmuRunResult {
            manifest,
            mode_used,
            ode_method: cfg.ode_method,
            steps: n_steps,
            series,
            bus_frames,
            notes,
        });
    }

    if manifest.has_ls_wasm {
        notes.push(format!(
            "FMI-LS-WASM detected ({}); running portable virtual surrogate in sandbox.",
            manifest
                .wasm_binary_path
                .as_deref()
                .unwrap_or("WIT manifest")
        ));
    } else if !manifest.native_binaries.is_empty() {
        notes.push(
            "Native FMU binary detected on WASM target; use syssur-server bridge `/api/v1/sim/fmu/run` for native binary execution."
                .to_string(),
        );
    }

    // Portable pure-Rust execution for virtual / schema-only FMUs
    let mut spec = VirtualFmuSpec::ev_thermal_cruise_plant();
    spec.name = manifest.model_name.clone();
    spec.mode = cfg.mode;
    spec.ode_method = cfg.ode_method;
    for (name, value) in real_start_values(&manifest.variables)? {
        spec.initial_vars.insert(name, value);
    }

    for (k, &v) in &cfg.parameters {
        spec.initial_vars.insert(k.clone(), v);
    }

    let mut vfmu = VirtualFmu::new(spec);
    let mut series = TimeSeriesTable::default();
    let mut bus_frames = Vec::new();
    for _ in 0..n_steps {
        vfmu.step(dt).map_err(SimulationError::Fmu)?;
        let mut row = BTreeMap::new();
        for vn in vfmu.variable_names() {
            let val = vfmu.get_f64(&vn).map_err(SimulationError::Fmu)?;
            row.insert(vn, val);
        }
        series.record_row(vfmu.current_time(), &row);
        let bin = vfmu.get_binary("can_tx").map_err(SimulationError::Fmu)?;
        if !bin.is_empty() {
            bus_frames.extend(decode_ls_bus_operations(
                &bin,
                (vfmu.current_time() * 1000.0).round() as u64,
                &manifest.model_name,
            ));
        }
    }

    Ok(FmuRunResult {
        manifest,
        mode_used: cfg.mode,
        ode_method: cfg.ode_method,
        steps: n_steps,
        series,
        bus_frames,
        notes,
    })
}

pub(crate) fn real_start_values(
    variables: &[archive::FmuVariableInfo],
) -> Result<BTreeMap<String, f64>, SimulationError> {
    let mut values = BTreeMap::new();
    for variable in variables {
        if !variable.data_type.contains("Float") && !variable.data_type.contains("Real") {
            continue;
        }
        if let Some(raw) = variable.start.as_deref() {
            let value = raw.parse::<f64>().map_err(|error| {
                SimulationError::InvalidData(format!(
                    "invalid start value '{raw}' for FMU variable '{}': {error}",
                    variable.name
                ))
            })?;
            values.insert(variable.name.clone(), value);
        }
    }
    Ok(values)
}
