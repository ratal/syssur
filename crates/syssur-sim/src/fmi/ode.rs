//! Pure-Rust ODE numerical integrators for FMI 2.0 & 3.0 Model Exchange (ME):
//! Explicit Euler, Classical RK4, and Adaptive Dormand-Prince RK45 with zero-crossing
//! event indicator bisection.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum OdeMethod {
    Euler,
    #[default]
    Rk4,
    Rk45Adaptive,
}

impl OdeMethod {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Euler => "Euler (1st)",
            Self::Rk4 => "RK4 (4th)",
            Self::Rk45Adaptive => "RK45 Dormand-Prince",
        }
    }

    pub fn parse_str(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "euler" => Some(Self::Euler),
            "rk4" => Some(Self::Rk4),
            "rk45" | "rk45_adaptive" | "dopri5" => Some(Self::Rk45Adaptive),
            _ => None,
        }
    }
}

/// Result of advancing continuous states `y(t) -> y(t + dt)`.
#[derive(Clone, Debug)]
pub struct OdeStepOutcome {
    pub t_end: f64,
    pub y_end: Vec<f64>,
    pub event_detected: bool,
    pub event_time: Option<f64>,
    pub substeps: usize,
}

/// Integrates `dy/dt = rhs(t, y)` from `t0` to `t0 + dt`, checking optional `event_fn(t, y)`
/// for sign changes (`z_prev * z_curr <= 0.0`) and locating the zero crossing by bisection.
pub fn integrate_step<F, E>(
    method: OdeMethod,
    t0: f64,
    y0: &[f64],
    dt: f64,
    rel_tol: f64,
    mut rhs: F,
    mut event_fn: Option<E>,
) -> Result<OdeStepOutcome, String>
where
    F: FnMut(f64, &[f64], &mut [f64]) -> Result<(), String>,
    E: FnMut(f64, &[f64]) -> Result<Vec<f64>, String>,
{
    if y0.is_empty() || dt <= 0.0 {
        return Ok(OdeStepOutcome {
            t_end: t0 + dt.max(0.0),
            y_end: y0.to_vec(),
            event_detected: false,
            event_time: None,
            substeps: 0,
        });
    }

    let z0 = if let Some(ref mut ef) = event_fn {
        Some(ef(t0, y0)?)
    } else {
        None
    };

    let (y_end, substeps) = match method {
        OdeMethod::Euler => (step_euler(t0, y0, dt, &mut rhs)?, 1),
        OdeMethod::Rk4 => (step_rk4(t0, y0, dt, &mut rhs)?, 1),
        OdeMethod::Rk45Adaptive => integrate_rk45(t0, y0, dt, rel_tol.max(1e-9), &mut rhs)?,
    };

    let t_end = t0 + dt;
    if let (Some(z_start), Some(ref mut ef)) = (z0, event_fn) {
        let z_end = ef(t_end, &y_end)?;
        if has_zero_crossing(&z_start, &z_end) {
            // Bisect event time over [t0, t_end]
            let mut lo = t0;
            let mut hi = t_end;
            let mut y_lo = y0.to_vec();
            let mut z_lo = z_start;
            for _ in 0..16 {
                let mid = 0.5 * (lo + hi);
                let y_mid = step_rk4(lo, &y_lo, mid - lo, &mut rhs)?;
                let z_mid = ef(mid, &y_mid)?;
                if has_zero_crossing(&z_lo, &z_mid) {
                    hi = mid;
                } else {
                    lo = mid;
                    y_lo = y_mid;
                    z_lo = z_mid;
                }
            }
            let y_ev = step_rk4(lo, &y_lo, hi - lo, &mut rhs)?;
            return Ok(OdeStepOutcome {
                t_end: hi,
                y_end: y_ev,
                event_detected: true,
                event_time: Some(hi),
                substeps,
            });
        }
    }

    Ok(OdeStepOutcome {
        t_end,
        y_end,
        event_detected: false,
        event_time: None,
        substeps,
    })
}

fn has_zero_crossing(a: &[f64], b: &[f64]) -> bool {
    a.iter()
        .zip(b.iter())
        .any(|(&za, &zb)| (za > 0.0 && zb <= 0.0) || (za < 0.0 && zb >= 0.0))
}

fn step_euler<F>(t: f64, y: &[f64], h: f64, rhs: &mut F) -> Result<Vec<f64>, String>
where
    F: FnMut(f64, &[f64], &mut [f64]) -> Result<(), String>,
{
    let n = y.len();
    let mut k1 = vec![0.0; n];
    rhs(t, y, &mut k1)?;
    Ok((0..n).map(|i| y[i] + h * k1[i]).collect())
}

fn step_rk4<F>(t: f64, y: &[f64], h: f64, rhs: &mut F) -> Result<Vec<f64>, String>
where
    F: FnMut(f64, &[f64], &mut [f64]) -> Result<(), String>,
{
    let n = y.len();
    let mut k1 = vec![0.0; n];
    let mut k2 = vec![0.0; n];
    let mut k3 = vec![0.0; n];
    let mut k4 = vec![0.0; n];
    let mut tmp = vec![0.0; n];

    rhs(t, y, &mut k1)?;
    for i in 0..n {
        tmp[i] = y[i] + 0.5 * h * k1[i];
    }
    rhs(t + 0.5 * h, &tmp, &mut k2)?;
    for i in 0..n {
        tmp[i] = y[i] + 0.5 * h * k2[i];
    }
    rhs(t + 0.5 * h, &tmp, &mut k3)?;
    for i in 0..n {
        tmp[i] = y[i] + h * k3[i];
    }
    rhs(t + h, &tmp, &mut k4)?;

    Ok((0..n)
        .map(|i| y[i] + (h / 6.0) * (k1[i] + 2.0 * k2[i] + 2.0 * k3[i] + k4[i]))
        .collect())
}

fn integrate_rk45<F>(
    t0: f64,
    y0: &[f64],
    dt: f64,
    tol: f64,
    rhs: &mut F,
) -> Result<(Vec<f64>, usize), String>
where
    F: FnMut(f64, &[f64], &mut [f64]) -> Result<(), String>,
{
    let n = y0.len();
    let t_target = t0 + dt;
    let mut t = t0;
    let mut y = y0.to_vec();
    let mut h = dt;
    let mut steps = 0usize;
    let h_min = (dt * 1e-6).max(1e-12);

    let mut k1 = vec![0.0; n];
    let mut k2 = vec![0.0; n];
    let mut k3 = vec![0.0; n];
    let mut k4 = vec![0.0; n];
    let mut k5 = vec![0.0; n];
    let mut k6 = vec![0.0; n];
    let mut k7 = vec![0.0; n];
    let mut tmp = vec![0.0; n];
    let mut y5 = vec![0.0; n];

    while t < t_target - 1e-12 && steps < 4096 {
        if t + h > t_target {
            h = t_target - t;
        }
        rhs(t, &y, &mut k1)?;
        for i in 0..n {
            tmp[i] = y[i] + h * (1.0 / 5.0) * k1[i];
        }
        rhs(t + h * (1.0 / 5.0), &tmp, &mut k2)?;
        for i in 0..n {
            tmp[i] = y[i] + h * ((3.0 / 40.0) * k1[i] + (9.0 / 40.0) * k2[i]);
        }
        rhs(t + h * (3.0 / 10.0), &tmp, &mut k3)?;
        for i in 0..n {
            tmp[i] = y[i]
                + h * ((44.0 / 45.0) * k1[i] - (56.0 / 15.0) * k2[i] + (32.0 / 9.0) * k3[i]);
        }
        rhs(t + h * (4.0 / 5.0), &tmp, &mut k4)?;
        for i in 0..n {
            tmp[i] = y[i]
                + h * ((19372.0 / 6561.0) * k1[i] - (25360.0 / 2187.0) * k2[i]
                    + (64448.0 / 6561.0) * k3[i]
                    - (212.0 / 729.0) * k4[i]);
        }
        rhs(t + h * (8.0 / 9.0), &tmp, &mut k5)?;
        for i in 0..n {
            tmp[i] = y[i]
                + h * ((9017.0 / 3168.0) * k1[i] - (355.0 / 33.0) * k2[i]
                    + (46732.0 / 5247.0) * k3[i]
                    + (49.0 / 176.0) * k4[i]
                    - (5103.0 / 18656.0) * k5[i]);
        }
        rhs(t + h, &tmp, &mut k6)?;
        for i in 0..n {
            y5[i] = y[i]
                + h * ((35.0 / 384.0) * k1[i]
                    + (500.0 / 1113.0) * k3[i]
                    + (125.0 / 192.0) * k4[i]
                    - (2187.0 / 6784.0) * k5[i]
                    + (11.0 / 84.0) * k6[i]);
        }
        rhs(t + h, &y5, &mut k7)?;

        let mut err_norm = 0.0f64;
        for i in 0..n {
            let err = h
                * ((71.0 / 57600.0) * k1[i]
                    - (71.0 / 16695.0) * k3[i]
                    + (71.0 / 1920.0) * k4[i]
                    - (17253.0 / 339200.0) * k5[i]
                    + (22.0 / 525.0) * k6[i]
                    - (1.0 / 40.0) * k7[i]);
            let scale = tol * (1.0 + y[i].abs().max(y5[i].abs()));
            err_norm = err_norm.max((err / scale).abs());
        }

        if err_norm <= 1.0 || h <= h_min {
            t += h;
            y.copy_from_slice(&y5);
            steps += 1;
            let factor = if err_norm < 1e-12 {
                2.0
            } else {
                (0.9 * err_norm.powf(-0.2)).clamp(0.5, 2.5)
            };
            h = (h * factor).max(h_min);
        } else {
            let factor = (0.9 * err_norm.powf(-0.25)).clamp(0.1, 0.5);
            h = (h * factor).max(h_min);
        }
    }

    Ok((y, steps))
}
