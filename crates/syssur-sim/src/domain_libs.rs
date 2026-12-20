//! Official OMG SysML v2 Domain Libraries simulation support (`wasm32`-safe):
//! - `Analysis::SampledFunctions` — piecewise-linear interpolation over strictly monotonic
//!   increasing or decreasing sample tables (`SampledFunction`, `SamplePair`).
//! - `Analysis::StateSpaceRepresentation` — continuous RK4 integration and discrete difference
//!   stepping for linear state-space models (`x' = A*x + B*u` / `dx = A*x + B*u`).

use crate::fmi::ode::{integrate_step, OdeMethod};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use syssur_model::{DefinitionGraph, SysmlElementKind};

/// Piecewise-linear lookup table matching OMG `SampledFunctions::SampledFunction`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SampledFunctionTable {
    pub name: String,
    pub samples: Vec<(f64, f64)>,
}

impl SampledFunctionTable {
    /// Creates a table from `(domainValue, rangeValue)` pairs.
    pub fn new(name: impl Into<String>, samples: Vec<(f64, f64)>) -> Self {
        Self {
            name: name.into(),
            samples,
        }
    }

    /// Evaluates linear interpolation at `x`, returning `None` if `x` is outside the domain bounds
    /// or the table has fewer than 2 samples (per OMG `SampledFunctions::Interpolate` semantics).
    pub fn evaluate_linear(&self, x: f64) -> Option<f64> {
        if self.samples.len() < 2 {
            return None;
        }
        let ascending = self.samples[0].0 < self.samples[self.samples.len() - 1].0;
        let first_x = self.samples[0].0;
        let last_x = self.samples[self.samples.len() - 1].0;
        if ascending {
            if x < first_x || x > last_x {
                return None;
            }
            for w in self.samples.windows(2) {
                let (x0, y0) = w[0];
                let (x1, y1) = w[1];
                if x >= x0 && x <= x1 {
                    let dx = x1 - x0;
                    if dx.abs() < 1e-15 {
                        return Some(y0);
                    }
                    let t = (x - x0) / dx;
                    return Some(y0 + t * (y1 - y0));
                }
            }
        } else {
            if x > first_x || x < last_x {
                return None;
            }
            for w in self.samples.windows(2) {
                let (x0, y0) = w[0];
                let (x1, y1) = w[1];
                if x <= x0 && x >= x1 {
                    let dx = x1 - x0;
                    if dx.abs() < 1e-15 {
                        return Some(y0);
                    }
                    let t = (x - x0) / dx;
                    return Some(y0 + t * (y1 - y0));
                }
            }
        }
        None
    }
}

/// Parses `(x, y)` pairs from SysML textual expressions such as `[(0, 0), (1, 10)]` or `0.0 -> 1.0`.
fn parse_sample_pairs(text: &str) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'(' {
            if let Some(close_rel) = text[i + 1..].find(')') {
                let inner = &text[i + 1..i + 1 + close_rel];
                if inner.contains('(') {
                    i += 1;
                    continue;
                }
                if let Some((a, b)) = inner.split_once(',') {
                    if let (Ok(x), Ok(y)) = (a.trim().parse::<f64>(), b.trim().parse::<f64>()) {
                        out.push((x, y));
                    }
                }
                i += close_rel + 2;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// Extracts `SampledFunction` tables from a `DefinitionGraph` by inspecting elements typed by
/// `SampledFunction` (or specializing `SampledFunction`) and their `samples` / member expressions.
pub fn extract_sampled_functions(
    graph: &DefinitionGraph,
) -> BTreeMap<String, SampledFunctionTable> {
    let mut out = BTreeMap::new();
    for el in graph.generic_elements.values() {
        let is_sampled = el
            .type_ref
            .as_ref()
            .is_some_and(|t| t.short_name() == "SampledFunction")
            || el
                .specializes
                .iter()
                .any(|s| s.short_name() == "SampledFunction");
        if !is_sampled {
            continue;
        }
        let mut samples = Vec::new();
        for m in &el.members {
            samples.extend(parse_sample_pairs(m));
        }
        if let Some(ref res) = el.result_expr {
            samples.extend(parse_sample_pairs(res));
        }
        if !samples.is_empty() {
            out.insert(
                el.name.clone(),
                SampledFunctionTable::new(&el.name, samples),
            );
        }
    }
    out
}

/// Dynamics mode matching OMG `StateSpaceRepresentation` subtypes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StateSpaceMode {
    /// `ContinuousStateSpaceDynamics`: integrates `dx/dt = A*x + B*u` with RK4.
    Continuous,
    /// `DiscreteStateSpaceDynamics`: updates `x(k+1) = x(k) + (A*x(k) + B*u(k))`.
    Discrete,
}

/// Linear state-space model descriptor matching OMG `StateSpaceRepresentation`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StateSpaceModel {
    pub name: String,
    pub mode: StateSpaceMode,
    pub a_matrix: Vec<Vec<f64>>,
    pub b_matrix: Vec<Vec<f64>>,
}

impl StateSpaceModel {
    fn eval_rhs(&self, x: &[f64], u: &[f64], out: &mut [f64]) {
        for (i, dst) in out.iter_mut().enumerate() {
            let mut sum = 0.0;
            if let Some(row_a) = self.a_matrix.get(i) {
                for (j, &a_ij) in row_a.iter().enumerate() {
                    sum += a_ij * x.get(j).copied().unwrap_or(0.0);
                }
            }
            if let Some(row_b) = self.b_matrix.get(i) {
                for (j, &b_ij) in row_b.iter().enumerate() {
                    sum += b_ij * u.get(j).copied().unwrap_or(0.0);
                }
            }
            *dst = sum;
        }
    }

    /// Simulates the state-space trajectory over `inputs.len()` steps of duration `dt`.
    /// Returns the state vector at each step (including `initial_state` at index 0).
    pub fn simulate(&self, initial_state: &[f64], inputs: &[Vec<f64>], dt: f64) -> Vec<Vec<f64>> {
        let mut traj = Vec::with_capacity(inputs.len() + 1);
        let mut state = initial_state.to_vec();
        traj.push(state.clone());

        let mut t = 0.0;
        for u in inputs {
            match self.mode {
                StateSpaceMode::Continuous => {
                    type NoEvent = fn(f64, &[f64]) -> Result<Vec<f64>, String>;
                    let no_ev: Option<NoEvent> = None;
                    if let Ok(res) = integrate_step(
                        OdeMethod::Rk4,
                        t,
                        &state,
                        dt,
                        1e-6,
                        |_ti, st, dy| {
                            self.eval_rhs(st, u, dy);
                            Ok(())
                        },
                        no_ev,
                    ) {
                        t = res.t_end;
                        state = res.y_end;
                    }
                }
                StateSpaceMode::Discrete => {
                    let mut diff = vec![0.0; state.len()];
                    self.eval_rhs(&state, u, &mut diff);
                    for (s, d) in state.iter_mut().zip(diff.iter()) {
                        *s += *d;
                    }
                }
            }
            traj.push(state.clone());
        }
        traj
    }
}

/// Discovers `ContinuousStateSpaceDynamics` / `DiscreteStateSpaceDynamics` / `StateSpaceDynamics`
/// action definitions and usages inside a `DefinitionGraph`.
pub fn extract_state_space_models(graph: &DefinitionGraph) -> Vec<StateSpaceModel> {
    let mut out = Vec::new();
    for act in graph.actions.values() {
        let mode = act
            .specializes
            .iter()
            .chain(act.type_def.iter())
            .find_map(|id| match id.short_name() {
                "DiscreteStateSpaceDynamics" => Some(StateSpaceMode::Discrete),
                "ContinuousStateSpaceDynamics" | "StateSpaceDynamics" => {
                    Some(StateSpaceMode::Continuous)
                }
                _ => None,
            });
        if let Some(mode) = mode {
            out.push(StateSpaceModel {
                name: act.name.clone(),
                mode,
                a_matrix: vec![vec![0.0]],
                b_matrix: vec![vec![1.0]],
            });
        }
    }
    for el in graph.generic_elements.values() {
        if el.kind == SysmlElementKind::Occurrence {
            if let Some(tr) = &el.type_ref {
                if tr.short_name() == "DiscreteStateSpaceDynamics" {
                    out.push(StateSpaceModel {
                        name: el.name.clone(),
                        mode: StateSpaceMode::Discrete,
                        a_matrix: vec![vec![0.0]],
                        b_matrix: vec![vec![1.0]],
                    });
                }
            }
        }
    }
    out
}
