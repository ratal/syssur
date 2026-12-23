use super::super::models::{
    parse_cli_models_output, parse_copilot_help_models, parse_ollama_tags_json,
    parse_openai_models_json, parse_vscode_copilot_models,
};
use super::types::{DetectedBackend, DetectedSourceKind, DetectionDiagnostic, DetectionReport};
use crate::llm::config::LlmProviderPreset;
use std::io::{Read, Seek, SeekFrom};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant, SystemTime};

const CLI_TIMEOUT: Duration = Duration::from_secs(4);
const LOCAL_PROBE_TIMEOUT: Duration = Duration::from_millis(750);
const MAX_COMMAND_OUTPUT: u64 = 1024 * 1024;
const MAX_VSCODE_LOG_BYTES: u64 = 1024 * 1024;
const MAX_VSCODE_LOGS: usize = 12;

pub(super) fn detect_backends_blocking() -> DetectionReport {
    let cli_candidates = [
        LlmProviderPreset::AntigravityCli,
        LlmProviderPreset::ClaudeCli,
        LlmProviderPreset::GeminiCli,
        LlmProviderPreset::CodexCli,
        LlmProviderPreset::CopilotCli,
        LlmProviderPreset::OpenCodeCli,
    ]
    .into_iter()
    .filter_map(|preset| {
        let name = preset.cli_binary_name()?;
        find_executable_in_system(name).map(|path| (preset, path))
    })
    .collect::<Vec<_>>();

    let mut report = DetectionReport::default();
    let (cli_results, local_results) = std::thread::scope(|scope| {
        let cli_jobs = cli_candidates
            .iter()
            .map(|(preset, path)| {
                (
                    *preset,
                    path,
                    scope.spawn(move || probe_cli_models(*preset, path, CLI_TIMEOUT)),
                )
            })
            .collect::<Vec<_>>();
        let local_jobs = [
            (LlmProviderPreset::Ollama, 11434_u16, "/api/tags"),
            (LlmProviderPreset::LmStudio, 1234_u16, "/v1/models"),
        ]
        .map(|(preset, port, path)| {
            (
                preset,
                scope.spawn(move || probe_localhost_http(port, path, LOCAL_PROBE_TIMEOUT)),
            )
        });

        let cli_results = cli_jobs
            .into_iter()
            .map(|(preset, path, job)| {
                let models = job
                    .join()
                    .unwrap_or_else(|_| Err("probe worker panicked".to_string()));
                (preset, path, models)
            })
            .collect::<Vec<_>>();
        let local_results = local_jobs
            .into_iter()
            .map(|(preset, job)| {
                let body = job
                    .join()
                    .unwrap_or_else(|_| Err("probe worker panicked".to_string()));
                (preset, body)
            })
            .collect::<Vec<_>>();
        (cli_results, local_results)
    });

    for (preset, path, models) in cli_results {
        let models = match models {
            Ok(models) => models,
            Err(message) => {
                report.diagnostics.push(DetectionDiagnostic {
                    probe: preset.display_name().to_string(),
                    message,
                });
                Vec::new()
            }
        };
        let detail = if models.is_empty() {
            path.display().to_string()
        } else {
            format!("{} ({} models)", path.display(), models.len())
        };
        report.backends.push(DetectedBackend {
            preset,
            kind: DetectedSourceKind::CliAgent,
            label: preset.display_name().to_string(),
            detail,
            binary_path: Some(path.clone()),
            models,
        });
    }

    for (preset, body) in local_results {
        let models = match body {
            Ok(Some(body)) => match preset {
                LlmProviderPreset::Ollama => parse_ollama_tags_json(&body),
                LlmProviderPreset::LmStudio => parse_openai_models_json(&body),
                _ => Vec::new(),
            },
            Ok(None) => continue,
            Err(message) => {
                report.diagnostics.push(DetectionDiagnostic {
                    probe: preset.display_name().to_string(),
                    message,
                });
                continue;
            }
        };
        let (endpoint, path) = match preset {
            LlmProviderPreset::Ollama => ("localhost:11434", "/api/tags"),
            LlmProviderPreset::LmStudio => ("localhost:1234", "/v1/models"),
            _ => unreachable!(),
        };
        let detail = match models.len() {
            0 => format!("{endpoint} ({path}, running)"),
            1 => format!("{endpoint} ({})", models[0]),
            count => format!("{endpoint} ({count} models)"),
        };
        report.backends.push(DetectedBackend {
            preset,
            kind: DetectedSourceKind::LocalServer,
            label: preset.display_name().to_string(),
            detail,
            binary_path: None,
            models,
        });
    }

    for preset in [
        LlmProviderPreset::Anthropic,
        LlmProviderPreset::OpenAi,
        LlmProviderPreset::Gemini,
        LlmProviderPreset::OpenRouter,
        LlmProviderPreset::Mistral,
    ] {
        for &variable in preset.env_var_names() {
            if std::env::var(variable).is_ok_and(|value| !value.trim().is_empty()) {
                report.backends.push(DetectedBackend {
                    preset,
                    kind: DetectedSourceKind::EnvVar,
                    label: preset.display_name().to_string(),
                    detail: format!("${variable}"),
                    binary_path: None,
                    models: Vec::new(),
                });
                break;
            }
        }
    }

    report
}

fn probe_cli_models(
    preset: LlmProviderPreset,
    program: &Path,
    timeout: Duration,
) -> Result<Vec<String>, String> {
    let models = match preset {
        LlmProviderPreset::AntigravityCli => {
            query_cli_models_with_timeout(program, &["models"], timeout)?
        }
        LlmProviderPreset::GeminiCli => {
            query_cli_models_with_timeout(program, &["models", "-o", "json"], timeout)?
        }
        LlmProviderPreset::CopilotCli => {
            let mut models = query_copilot_help_models_with_timeout(program, timeout)?;
            if models.is_empty() {
                models = query_recent_vscode_copilot_models();
            }
            models
        }
        _ => Vec::new(),
    };
    Ok(models)
}

struct CommandOutput {
    status: Option<ExitStatus>,
    stdout: String,
    stderr: String,
    timed_out: bool,
}

fn run_cli_stdout_with_timeout(
    program: &Path,
    args: &[&str],
    timeout: Duration,
) -> Result<String, String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command
        .spawn()
        .map_err(|error| format!("could not start {}: {error}", program.display()))?;

    let stdout = child
        .stdout
        .take()
        .map(|pipe| std::thread::spawn(move || read_pipe_capped(pipe, MAX_COMMAND_OUTPUT)));
    let stderr = child
        .stderr
        .take()
        .map(|pipe| std::thread::spawn(move || read_pipe_capped(pipe, MAX_COMMAND_OUTPUT)));
    let deadline = Instant::now() + timeout;
    let (status, timed_out) = loop {
        match child.try_wait() {
            Ok(Some(status)) => break (Some(status), false),
            Ok(None) if Instant::now() >= deadline => {
                terminate_process_tree(&mut child);
                let status = child.wait().ok();
                break (status, true);
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(error) => {
                terminate_process_tree(&mut child);
                let _ = child.wait();
                let _ = join_pipe_reader(stdout);
                let _ = join_pipe_reader(stderr);
                return Err(format!("could not wait for {}: {error}", program.display()));
            }
        }
    };
    let output = CommandOutput {
        status,
        stdout: join_pipe_reader(stdout)?,
        stderr: join_pipe_reader(stderr)?,
        timed_out,
    };
    if output.timed_out {
        return Err(format!(
            "model query timed out after {} ms",
            timeout.as_millis()
        ));
    }
    if output.status.as_ref().is_some_and(ExitStatus::success) || !output.stdout.trim().is_empty() {
        return Ok(output.stdout);
    }
    let status = output
        .status
        .map(|status| status.to_string())
        .unwrap_or_else(|| "unknown status".to_string());
    let detail = output.stderr.trim();
    if detail.is_empty() {
        Err(format!("model query exited with {status}"))
    } else {
        Err(format!("model query exited with {status}: {detail}"))
    }
}

fn terminate_process_tree(child: &mut std::process::Child) {
    #[cfg(unix)]
    {
        let pid = child.id().try_into().unwrap_or(i32::MAX);
        // SAFETY: A negative pid targets exactly the process group created for this child.
        let killed_group = unsafe { libc::kill(-pid, libc::SIGKILL) } == 0;
        if !killed_group {
            let _ = child.kill();
        }
    }
    #[cfg(windows)]
    {
        let killed_tree = Command::new("taskkill")
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .status()
            .is_ok_and(|status| status.success());
        if !killed_tree {
            let _ = child.kill();
        }
    }
}

fn read_pipe_capped(mut pipe: impl Read, limit: u64) -> std::io::Result<String> {
    let mut bytes = Vec::new();
    let mut buffer = [0_u8; 8192];
    loop {
        let read = pipe.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        let remaining = limit.saturating_sub(bytes.len() as u64) as usize;
        bytes.extend_from_slice(&buffer[..read.min(remaining)]);
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn join_pipe_reader(
    reader: Option<std::thread::JoinHandle<std::io::Result<String>>>,
) -> Result<String, String> {
    reader
        .ok_or_else(|| "output pipe was unavailable".to_string())?
        .join()
        .map_err(|_| "output reader panicked".to_string())
        .and_then(|result| result.map_err(|error| format!("could not read output: {error}")))
}

fn query_cli_models_with_timeout(
    program: &Path,
    args: &[&str],
    timeout: Duration,
) -> Result<Vec<String>, String> {
    run_cli_stdout_with_timeout(program, args, timeout).map(|raw| parse_cli_models_output(&raw))
}

fn query_copilot_help_models_with_timeout(
    program: &Path,
    timeout: Duration,
) -> Result<Vec<String>, String> {
    run_cli_stdout_with_timeout(program, &["--help"], timeout)
        .map(|raw| parse_copilot_help_models(&raw))
}

fn query_recent_vscode_copilot_models() -> Vec<String> {
    let mut roots = Vec::new();
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        roots.extend([
            home.join(".config/Code/logs"),
            home.join(".config/Code - Insiders/logs"),
            home.join(".config/VSCodium/logs"),
            home.join("Library/Application Support/Code/logs"),
            home.join("Library/Application Support/Code - Insiders/logs"),
        ]);
    }
    if let Some(app_data) = std::env::var_os("APPDATA") {
        let app_data = PathBuf::from(app_data);
        roots.extend([
            app_data.join("Code/logs"),
            app_data.join("Code - Insiders/logs"),
            app_data.join("VSCodium/logs"),
        ]);
    }

    let cutoff = SystemTime::now()
        .checked_sub(Duration::from_secs(7 * 24 * 60 * 60))
        .unwrap_or(SystemTime::UNIX_EPOCH);
    let mut logs = Vec::new();
    for root in roots {
        let Ok(dates) = std::fs::read_dir(root) else {
            continue;
        };
        for date in dates.flatten() {
            let Ok(windows) = std::fs::read_dir(date.path()) else {
                continue;
            };
            for window in windows.flatten() {
                let path = window.path().join("renderer.log");
                let Ok(metadata) = std::fs::metadata(&path) else {
                    continue;
                };
                let modified = metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                if modified >= cutoff {
                    logs.push((modified, path));
                }
            }
        }
    }
    logs.sort_by_key(|entry| std::cmp::Reverse(entry.0));

    for (_, path) in logs.into_iter().take(MAX_VSCODE_LOGS) {
        let Ok(raw) = read_tail(&path, MAX_VSCODE_LOG_BYTES) else {
            continue;
        };
        let models = parse_vscode_copilot_models(&raw);
        if !models.is_empty() {
            return models;
        }
    }
    Vec::new()
}

fn read_tail(path: &Path, limit: u64) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let length = file.metadata()?.len();
    let start = length.saturating_sub(limit);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::with_capacity(length.min(limit) as usize);
    file.take(limit).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn find_executable_in_system(name: &str) -> Option<PathBuf> {
    let mut directories = std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).collect::<Vec<_>>())
        .unwrap_or_default();

    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        directories.extend([
            home.join(".local/bin"),
            home.join(".npm-global/bin"),
            home.join(".cargo/bin"),
            home.join(".copilot/bin"),
            home.join("bin"),
        ]);
    }
    #[cfg(unix)]
    directories.extend([
        PathBuf::from("/usr/local/bin"),
        PathBuf::from("/opt/homebrew/bin"),
    ]);

    #[cfg(windows)]
    let candidates = [
        format!("{name}.exe"),
        format!("{name}.cmd"),
        format!("{name}.bat"),
        name.to_string(),
    ];
    #[cfg(not(windows))]
    let candidates = [name.to_string()];

    directories.into_iter().find_map(|directory| {
        candidates
            .iter()
            .map(|candidate| directory.join(candidate))
            .find(|path| is_executable_file(path))
    })
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn probe_localhost_http(
    port: u16,
    path: &str,
    timeout: Duration,
) -> Result<Option<String>, String> {
    let url = format!("http://127.0.0.1:{port}{path}");
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    if TcpStream::connect_timeout(&address, timeout.min(Duration::from_millis(150))).is_err() {
        return Ok(None);
    }
    let mut request = ehttp::Request::get(&url);
    request.timeout = Some(timeout);
    let response = ehttp::fetch_blocking(&request)
        .map_err(|error| format!("request to {url} failed: {error}"))?;
    if !(200..300).contains(&response.status) {
        return Err(format!(
            "request to {url} returned HTTP {}",
            response.status
        ));
    }
    Ok(Some(String::from_utf8_lossy(&response.bytes).into_owned()))
}

#[cfg(all(test, unix))]
mod tests {
    use super::{
        probe_localhost_http, query_copilot_help_models_with_timeout, run_cli_stdout_with_timeout,
    };
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::os::unix::fs::PermissionsExt;
    use std::time::Duration;

    fn executable_script(contents: &str) -> std::path::PathBuf {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system time before Unix epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!("syssur-copilot-probe-{unique}.sh"));
        std::fs::write(&path, contents).expect("write probe script");
        let mut permissions = std::fs::metadata(&path)
            .expect("probe metadata")
            .permissions();
        permissions.set_mode(0o700);
        std::fs::set_permissions(&path, permissions).expect("make probe executable");
        path
    }

    #[test]
    fn copilot_probe_accepts_a_working_cli_even_without_model_choices() {
        let path = executable_script("#!/bin/sh\necho 'Usage: copilot [options]'\n");

        assert_eq!(
            query_copilot_help_models_with_timeout(&path, Duration::from_secs(1)),
            Ok(Vec::new())
        );

        std::fs::remove_file(path).expect("remove probe script");
    }

    #[test]
    fn subprocess_failures_are_reported_with_stderr() {
        let path = executable_script("#!/bin/sh\necho 'not configured' >&2\nexit 7\n");
        let error = run_cli_stdout_with_timeout(&path, &[], Duration::from_secs(1))
            .expect_err("non-zero command should fail");

        assert!(error.contains("not configured"), "{error}");
        std::fs::remove_file(path).expect("remove probe script");
    }

    #[test]
    fn subprocess_timeouts_are_reported() {
        let path = executable_script("#!/bin/sh\nsleep 5\n");
        let started = std::time::Instant::now();
        let error = run_cli_stdout_with_timeout(&path, &[], Duration::from_millis(20))
            .expect_err("hung command should time out");

        assert!(error.contains("timed out"));
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "process tree was not terminated promptly"
        );
        std::fs::remove_file(path).expect("remove probe script");
    }

    #[test]
    fn localhost_probe_decodes_chunked_responses() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind test server");
        let port = listener.local_addr().expect("test address").port();
        let server = std::thread::spawn(move || {
            let (probe_stream, _) = listener.accept().expect("accept reachability probe");
            drop(probe_stream);
            let (mut stream, _) = listener.accept().expect("accept probe");
            let mut request = [0_u8; 4096];
            let _ = stream.read(&mut request);
            stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n1c\r\n{\"models\":[{\"name\":\"test\"}]}\r\n0\r\n\r\n",
                )
                .expect("write response");
        });

        let body = probe_localhost_http(port, "/api/tags", Duration::from_secs(1))
            .expect("probe result")
            .expect("running server");
        server.join().expect("server thread");

        assert_eq!(body, "{\"models\":[{\"name\":\"test\"}]}");
    }
}
