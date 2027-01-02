//! Pluggable external multiphysics solver bridges (`OpenModelica`, `MATLAB/Simulink`,
//! `Wolfram/Mathematica`, `HTTP/JSON`) plus CSV/Excel `.xlsx`/sensor stream ingestion.

pub mod tabular;

use crate::fmi::TimeSeriesTable;
#[cfg(not(target_arch = "wasm32"))]
use crate::SimulationError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SolverBackend {
    OpenModelica,
    MatlabSimulink,
    Mathematica,
    HttpJson,
}

impl SolverBackend {
    pub const fn label(self) -> &'static str {
        match self {
            Self::OpenModelica => "OpenModelica (omc)",
            Self::MatlabSimulink => "MATLAB / Simulink",
            Self::Mathematica => "Wolfram / Mathematica",
            Self::HttpJson => "HTTP / JSON Service",
        }
    }

    pub fn parse_str(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "openmodelica" | "omc" | "modelica" => Some(Self::OpenModelica),
            "matlab" | "simulink" | "matlab-simulink" => Some(Self::MatlabSimulink),
            "mathematica" | "wolfram" | "wolframscript" => Some(Self::Mathematica),
            "http" | "http-json" | "rest" => Some(Self::HttpJson),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SolverRequest {
    pub backend: SolverBackend,
    pub script_or_expression: String,
    pub inputs: BTreeMap<String, f64>,
    #[serde(default)]
    pub endpoint_url: Option<String>,
    #[serde(default = "default_timeout")]
    pub timeout_ms: u64,
}

fn default_timeout() -> u64 {
    15_000
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SolverResponse {
    pub backend: SolverBackend,
    pub success: bool,
    pub outputs: BTreeMap<String, f64>,
    pub series: Option<TimeSeriesTable>,
    pub stdout: String,
    pub stderr: String,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SolverCapability {
    pub backend: SolverBackend,
    pub available: bool,
    pub detail: String,
}

/// Probes which local external multiphysics solvers are available on the host.
pub fn probe_solver_capabilities() -> Vec<SolverCapability> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        vec![
            probe_cmd(SolverBackend::OpenModelica, "omc", &["--version"]),
            probe_cmd(SolverBackend::MatlabSimulink, "matlab", &["-help"]),
            probe_cmd(SolverBackend::Mathematica, "wolframscript", &["-version"]),
            SolverCapability {
                backend: SolverBackend::HttpJson,
                available: true,
                detail: "Generic HTTP/JSON bridge ready".to_string(),
            },
        ]
    }
    #[cfg(target_arch = "wasm32")]
    {
        vec![
            SolverCapability {
                backend: SolverBackend::OpenModelica,
                available: false,
                detail: "Requires Desktop or syssur-server bridge".to_string(),
            },
            SolverCapability {
                backend: SolverBackend::MatlabSimulink,
                available: false,
                detail: "Requires Desktop, REST endpoint, or syssur-server bridge".to_string(),
            },
            SolverCapability {
                backend: SolverBackend::Mathematica,
                available: false,
                detail: "Requires Desktop or syssur-server bridge".to_string(),
            },
            SolverCapability {
                backend: SolverBackend::HttpJson,
                available: true,
                detail: "Browser HTTP bridge / syssur-server proxy".to_string(),
            },
        ]
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn probe_cmd(backend: SolverBackend, bin: &str, args: &[&str]) -> SolverCapability {
    match run_process_with_timeout(
        std::process::Command::new(bin).args(args),
        std::time::Duration::from_secs(5),
    ) {
        Ok(out) => {
            let line = String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .unwrap_or("available")
                .trim()
                .to_string();
            SolverCapability {
                backend,
                available: out.status.success(),
                detail: if line.is_empty() {
                    format!("{bin} detected")
                } else {
                    line
                },
            }
        }
        Err(_) => SolverCapability {
            backend,
            available: false,
            detail: format!("'{bin}' not found in PATH"),
        },
    }
}

/// Executes an external multiphysics solver request natively (or returns a clear bridge hint on WASM).
pub fn evaluate_external_solver(req: &SolverRequest) -> SolverResponse {
    #[cfg(target_arch = "wasm32")]
    {
        SolverResponse {
            backend: req.backend,
            success: false,
            outputs: BTreeMap::new(),
            series: None,
            stdout: String::new(),
            stderr: String::new(),
            error: Some(
                "Local multiphysics binaries cannot run inside WASM; configure a syssur-server URL to proxy `/api/v1/sim/solver/eval`."
                    .to_string(),
            ),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        match req.backend {
            SolverBackend::OpenModelica => run_openmodelica(req),
            SolverBackend::MatlabSimulink => run_matlab(req),
            SolverBackend::Mathematica => run_mathematica(req),
            SolverBackend::HttpJson => run_http_json_solver(req),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn run_openmodelica(req: &SolverRequest) -> SolverResponse {
    let tmp = std::env::temp_dir().join(format!("syssur_omc_{}.mos", std::process::id()));
    let mut script = String::new();
    for (k, v) in &req.inputs {
        script.push_str(&format!("{k} := {v};\n"));
    }
    script.push_str(&req.script_or_expression);
    script.push('\n');
    if let Err(e) = std::fs::write(&tmp, &script) {
        return err_resp(req.backend, format!("Failed to write .mos script: {e}"));
    }
    let out = run_process_with_timeout(
        std::process::Command::new("omc").arg(&tmp),
        solver_timeout(req),
    );
    // The script is scratch data; cleanup must not replace the solver's completed outcome.
    let _ = std::fs::remove_file(&tmp);
    process_cli_output(req.backend, out)
}

#[cfg(not(target_arch = "wasm32"))]
fn run_matlab(req: &SolverRequest) -> SolverResponse {
    if req
        .endpoint_url
        .as_deref()
        .is_some_and(|u| !u.trim().is_empty())
    {
        return run_http_json_solver(req);
    }
    let mut preamble = String::new();
    for (k, v) in &req.inputs {
        preamble.push_str(&format!("{k}={v}; "));
    }
    let batch = format!("{preamble}{}", req.script_or_expression.trim());
    let out = run_process_with_timeout(
        std::process::Command::new("matlab").args(["-batch", &batch]),
        solver_timeout(req),
    );
    process_cli_output(req.backend, out)
}

#[cfg(not(target_arch = "wasm32"))]
fn run_mathematica(req: &SolverRequest) -> SolverResponse {
    let mut code = String::new();
    for (k, v) in &req.inputs {
        code.push_str(&format!("{k} = {v}; "));
    }
    code.push_str(req.script_or_expression.trim());
    let out = run_process_with_timeout(
        std::process::Command::new("wolframscript").args(["-code", &code]),
        solver_timeout(req),
    );
    process_cli_output(req.backend, out)
}

#[cfg(not(target_arch = "wasm32"))]
fn solver_timeout(req: &SolverRequest) -> std::time::Duration {
    std::time::Duration::from_millis(req.timeout_ms.clamp(1, 300_000))
}

#[cfg(not(target_arch = "wasm32"))]
fn run_process_with_timeout(
    command: &mut std::process::Command,
    timeout: std::time::Duration,
) -> std::io::Result<std::process::Output> {
    use std::process::Stdio;

    use std::io::Read;

    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let stdout_task = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = stdout {
            pipe.read_to_end(&mut bytes)?;
        }
        Ok::<_, std::io::Error>(bytes)
    });
    let stderr_task = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = stderr {
            pipe.read_to_end(&mut bytes)?;
        }
        Ok::<_, std::io::Error>(bytes)
    });
    let deadline = std::time::Instant::now() + timeout;
    loop {
        if child.try_wait()?.is_some() {
            let status = child.wait()?;
            let stdout = stdout_task
                .join()
                .map_err(|_| std::io::Error::other("stdout reader panicked"))??;
            let stderr = stderr_task
                .join()
                .map_err(|_| std::io::Error::other("stderr reader panicked"))??;
            return Ok(std::process::Output {
                status,
                stdout,
                stderr,
            });
        }
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            let _ = stdout_task.join();
            let _ = stderr_task.join();
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                format!("solver exceeded {} ms deadline", timeout.as_millis()),
            ));
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn run_http_json_solver(req: &SolverRequest) -> SolverResponse {
    let Some(url) = req
        .endpoint_url
        .as_deref()
        .map(str::trim)
        .filter(|u| !u.is_empty())
    else {
        return err_resp(
            req.backend,
            "HTTP solver requires a non-empty 'endpoint_url'".to_string(),
        );
    };
    let payload = serde_json::json!({
        "backend": req.backend,
        "script": req.script_or_expression,
        "inputs": req.inputs,
    });
    match http_post_json_blocking(url, &payload.to_string(), req.timeout_ms) {
        Ok(body) => {
            let mut outputs = parse_key_value_outputs(&body);
            if let Ok(json_val) = serde_json::from_str::<serde_json::Value>(&body) {
                if let Some(obj) = json_val
                    .get("outputs")
                    .and_then(serde_json::Value::as_object)
                    .or_else(|| json_val.as_object())
                {
                    for (k, v) in obj {
                        if let Some(num) = v.as_f64() {
                            outputs.insert(k.clone(), num);
                        }
                    }
                }
            }
            SolverResponse {
                backend: req.backend,
                success: true,
                outputs,
                series: None,
                stdout: body,
                stderr: String::new(),
                error: None,
            }
        }
        Err(e) => err_resp(req.backend, e.to_string()),
    }
}

/// Minimal pure-std HTTP/1.1 POST client (no extra TLS/reqwest dependency needed for localhost/LAN bridges).
#[cfg(not(target_arch = "wasm32"))]
fn http_post_json_blocking(
    url: &str,
    body: &str,
    timeout_ms: u64,
) -> Result<String, SimulationError> {
    use std::io::{Read, Write};
    use std::net::TcpStream;

    let rest = url.strip_prefix("http://").ok_or_else(|| {
        SimulationError::Network(format!(
            "Only http:// endpoints supported directly by native std bridge (got '{url}')"
        ))
    })?;
    let (host_port, path) = match rest.split_once('/') {
        Some((hp, p)) => (hp, format!("/{p}")),
        None => (rest, "/".to_string()),
    };
    let addr = if host_port.contains(':') {
        host_port.to_string()
    } else {
        format!("{host_port}:80")
    };
    let mut stream = TcpStream::connect(&addr).map_err(|e| {
        SimulationError::Network(format!("Solver HTTP connect to {addr} failed: {e}"))
    })?;
    stream
        .set_read_timeout(Some(std::time::Duration::from_millis(timeout_ms.max(1))))
        .map_err(|e| SimulationError::Network(format!("Set solver read timeout failed: {e}")))?;
    stream
        .set_write_timeout(Some(std::time::Duration::from_millis(timeout_ms.max(1))))
        .map_err(|e| SimulationError::Network(format!("Set solver write timeout failed: {e}")))?;
    let req_str = format!(
        "POST {path} HTTP/1.1\r\nHost: {host_port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream
        .write_all(req_str.as_bytes())
        .map_err(|e| SimulationError::Network(format!("Solver HTTP write failed: {e}")))?;
    let mut raw = String::new();
    stream
        .read_to_string(&mut raw)
        .map_err(|e| SimulationError::Network(format!("Solver HTTP read failed: {e}")))?;
    let (head, resp_body) = raw.split_once("\r\n\r\n").ok_or_else(|| {
        SimulationError::Network("Solver HTTP response has no header/body separator".to_string())
    })?;
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|raw| raw.parse::<u16>().ok())
        .ok_or_else(|| SimulationError::Network("Malformed solver HTTP status line".to_string()))?;
    if !(200..300).contains(&status) {
        return Err(SimulationError::HttpStatus {
            status,
            message: resp_body.trim().to_string(),
        });
    }
    Ok(resp_body.trim().to_string())
}

#[cfg(not(target_arch = "wasm32"))]
fn process_cli_output(
    backend: SolverBackend,
    out: Result<std::process::Output, std::io::Error>,
) -> SolverResponse {
    match out {
        Ok(o) => {
            let stdout = String::from_utf8_lossy(&o.stdout).to_string();
            let stderr = String::from_utf8_lossy(&o.stderr).to_string();
            let outputs = parse_key_value_outputs(&stdout);
            SolverResponse {
                backend,
                success: o.status.success(),
                outputs,
                series: None,
                stdout,
                stderr: stderr.clone(),
                error: if o.status.success() {
                    None
                } else {
                    Some(format!("Process exited with {}: {stderr}", o.status))
                },
            }
        }
        Err(e) => err_resp(
            backend,
            format!("Failed to launch {}: {e}", backend.label()),
        ),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn err_resp(backend: SolverBackend, msg: String) -> SolverResponse {
    SolverResponse {
        backend,
        success: false,
        outputs: BTreeMap::new(),
        series: None,
        stdout: String::new(),
        stderr: msg.clone(),
        error: Some(msg),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn parse_key_value_outputs(stdout: &str) -> BTreeMap<String, f64> {
    let mut map = BTreeMap::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if let Some((k, v)) = trimmed.split_once('=').or_else(|| trimmed.split_once(':')) {
            let key = k.trim().trim_matches('"');
            let val_clean = v.trim().trim_end_matches(';').trim_end_matches(',');
            if !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                if let Ok(num) = val_clean.parse::<f64>() {
                    map.insert(key.to_string(), num);
                }
            }
        }
    }
    map
}
