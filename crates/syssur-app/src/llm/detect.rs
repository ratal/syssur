#[cfg(any(not(target_arch = "wasm32"), test))]
use super::cli_agent::strip_ansi;
use super::config::{LlmConfig, LlmProviderPreset};
use serde_json::Value;
use std::sync::mpsc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DetectedSourceKind {
    HostBridge,
    CliAgent,
    LocalServer,
    EnvVar,
}

impl DetectedSourceKind {
    pub fn badge(self) -> &'static str {
        match self {
            Self::HostBridge => "VS Code",
            Self::CliAgent => "CLI",
            Self::LocalServer => "Local",
            Self::EnvVar => "Env",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetectedBackend {
    pub preset: LlmProviderPreset,
    pub kind: DetectedSourceKind,
    pub label: String,
    pub detail: String,
    pub binary_path: Option<String>,
    pub models: Vec<String>,
}

fn push_unique_model(out: &mut Vec<String>, raw: &str) {
    let clean = raw.trim().trim_start_matches("models/").trim();
    if !clean.is_empty() && !out.iter().any(|existing| existing == clean) {
        out.push(clean.to_string());
    }
}

/// Extracts `models[].name` from an Ollama `/api/tags` JSON payload.
pub fn parse_ollama_tags_json(body: &str) -> Vec<String> {
    let Ok(val) = serde_json::from_str::<Value>(body) else {
        return Vec::new();
    };
    let Some(arr) = val.get("models").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for m in arr {
        if let Some(name) = m.get("name").and_then(Value::as_str) {
            push_unique_model(&mut out, name);
        }
    }
    out
}

/// Extracts `data[].id` from OpenAI / Anthropic / LM Studio `/models` JSON payloads.
pub fn parse_openai_models_json(body: &str) -> Vec<String> {
    let Ok(val) = serde_json::from_str::<Value>(body) else {
        return Vec::new();
    };
    let Some(arr) = val.get("data").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for m in arr {
        if let Some(id) = m.get("id").and_then(Value::as_str) {
            push_unique_model(&mut out, id);
        }
    }
    out
}

/// Extracts model IDs from Gemini REST API `/v1beta/models` JSON payloads.
pub fn parse_gemini_api_models_json(body: &str) -> Vec<String> {
    let Ok(val) = serde_json::from_str::<Value>(body) else {
        return Vec::new();
    };
    let Some(arr) = val.get("models").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for m in arr {
        let supports_gen = m
            .get("supportedGenerationMethods")
            .and_then(Value::as_array)
            .is_none_or(|methods| {
                methods.is_empty()
                    || methods
                        .iter()
                        .any(|meth| meth.as_str() == Some("generateContent"))
            });
        if !supports_gen {
            continue;
        }
        if let Some(id) = m
            .get("name")
            .or_else(|| m.get("id"))
            .and_then(Value::as_str)
        {
            push_unique_model(&mut out, id);
        }
    }
    out
}

/// Parses model choices from `copilot --help` output (e.g.
/// `--model <model> ... (choices: "claude-sonnet-4.5", "gpt-5", "auto")`).
#[cfg(any(not(target_arch = "wasm32"), test))]
pub fn parse_copilot_help_models(raw: &str) -> Vec<String> {
    let clean = strip_ansi(raw);
    let mut block = String::new();
    let mut in_model_opt = false;

    for line in clean.lines() {
        let trimmed = line.trim();
        if !in_model_opt {
            if trimmed.starts_with("--model")
                || trimmed.contains("--model ")
                || trimmed.contains("--model=")
                || trimmed.contains("--model<")
            {
                in_model_opt = true;
                block.push_str(trimmed);
                block.push(' ');
            }
        } else {
            if trimmed.is_empty() || trimmed.starts_with('-') {
                break;
            }
            block.push_str(trimmed);
            block.push(' ');
        }
    }

    if block.is_empty() {
        return Vec::new();
    }

    let Some(choices_start) = block.char_indices().find_map(|(i, _)| {
        block[i..]
            .get(.."(choices:".len())
            .filter(|s| s.eq_ignore_ascii_case("(choices:"))
            .map(|_| i + "(choices:".len())
    }) else {
        return Vec::new();
    };
    let rest = &block[choices_start..];
    let Some(close_idx) = rest.find(')') else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for item in rest[..close_idx].split([',', '|']) {
        let tok = item
            .trim()
            .trim_matches(|c: char| matches!(c, '"' | '\'' | '`'))
            .trim();
        if !tok.is_empty() {
            push_unique_model(&mut out, tok);
        }
    }
    out
}

/// Extracts model IDs from CLI output (`agy models`, `gemini models -o json`, etc.),
/// supporting JSON payloads or plain-text/bullet lists while filtering log noise.
#[cfg(any(not(target_arch = "wasm32"), test))]
pub fn parse_cli_models_output(raw: &str) -> Vec<String> {
    let clean = strip_ansi(raw);
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }

    // 1. Try JSON first (array, {models:[...]}, or {data:[...]})
    if let Some(start) = trimmed.find(['[', '{']) {
        if let Ok(val) = serde_json::from_str::<Value>(&trimmed[start..]) {
            let mut out = Vec::new();
            let items = val
                .as_array()
                .or_else(|| val.get("models").and_then(Value::as_array))
                .or_else(|| val.get("data").and_then(Value::as_array));
            if let Some(arr) = items {
                for item in arr {
                    if let Some(s) = item.as_str() {
                        push_unique_model(&mut out, s);
                    } else if let Some(s) = item
                        .get("id")
                        .or_else(|| item.get("name"))
                        .or_else(|| item.get("model"))
                        .and_then(Value::as_str)
                    {
                        push_unique_model(&mut out, s);
                    }
                }
            }
            if !out.is_empty() {
                return out;
            }
        }
    }

    // 2. Fallback: structured line/table/bullet parser
    let mut out = Vec::new();
    for line in trimmed.lines() {
        let l = line.trim();
        if l.is_empty()
            || l.starts_with("Usage:")
            || l.starts_with("Available ")
            || l.starts_with("ERROR:")
            || l.starts_with("Failed")
            || l.starts_with("Error:")
            || l.starts_with("Wraps:")
            || l.starts_with("at ")
            || l.starts_with('|')
            || l.starts_with("---")
            || l.starts_with("===")
            || l.starts_with("NAME")
            || l.starts_with("MODEL")
            || l.starts_with("ID ")
        {
            continue;
        }
        // Skip glog/node-style lines like `I1203 ...` or `E1203 ...`
        let b = l.as_bytes();
        if b.len() >= 5
            && matches!(b[0], b'I' | b'W' | b'E' | b'F')
            && b[1..5].iter().all(u8::is_ascii_digit)
        {
            continue;
        }
        let stripped = l
            .trim_start_matches(['-', '*', '•', '●', '✓', '>', ' '])
            .trim();
        let Some(tok) = stripped.split_whitespace().next() else {
            continue;
        };
        let tok = tok.trim_matches(|c: char| matches!(c, ',' | ';' | '"' | '\'' | '`'));
        let lower = tok.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "name" | "model" | "models" | "id" | "alias" | "tier" | "status" | "description"
        ) {
            continue;
        }
        let looks_like_model = tok.len() >= 3
            && tok.len() <= 80
            && tok.bytes().all(|c| {
                c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.' | b'_' | b':' | b'/')
            })
            && tok.bytes().any(|c| c.is_ascii_alphabetic())
            && tok
                .bytes()
                .any(|c| matches!(c, b'-' | b'.' | b':') || c.is_ascii_digit())
            && !tok.starts_with('/')
            && !tok.contains("://")
            && !lower.ends_with(".js")
            && !lower.ends_with(".go")
            && !lower.ends_with(".json")
            && !lower.ends_with(".tmp");
        if looks_like_model {
            push_unique_model(&mut out, tok);
        }
    }
    out
}

/// Picks the preferred ready backend in priority order:
/// 1) Host Bridge (VS Code Copilot) -> 2) Installed CLI Agent -> 3) Running Local Server -> 4) Configured Env Var.
pub fn pick_preferred_backend(detected: &[DetectedBackend]) -> Option<&DetectedBackend> {
    detected
        .iter()
        .find(|b| b.kind == DetectedSourceKind::HostBridge)
        .or_else(|| {
            detected
                .iter()
                .find(|b| b.kind == DetectedSourceKind::CliAgent)
        })
        .or_else(|| {
            detected
                .iter()
                .find(|b| b.kind == DetectedSourceKind::LocalServer)
        })
        .or_else(|| {
            detected
                .iter()
                .find(|b| b.kind == DetectedSourceKind::EnvVar)
        })
}

/// Applies a detected backend to `cfg` cleanly.
pub fn apply_detected_backend(cfg: &mut LlmConfig, backend: &DetectedBackend) {
    cfg.apply_preset(backend.preset);
    if backend.kind == DetectedSourceKind::CliAgent {
        cfg.cli_command = backend.binary_path.clone().unwrap_or_default();
    } else if matches!(
        backend.kind,
        DetectedSourceKind::LocalServer | DetectedSourceKind::HostBridge
    ) && !backend.models.is_empty()
    {
        cfg.model = backend.models[0].clone();
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn spawn_detection(ctx: egui::Context) -> mpsc::Receiver<Vec<DetectedBackend>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let detected = detect_backends_blocking();
        let _ = tx.send(detected);
        ctx.request_repaint();
    });
    rx
}

#[cfg(target_arch = "wasm32")]
pub fn spawn_detection(_ctx: egui::Context) -> mpsc::Receiver<Vec<DetectedBackend>> {
    let (tx, rx) = mpsc::channel();
    let mut found = Vec::new();
    if crate::vscode::is_vscode_host() {
        found.push(DetectedBackend {
            preset: LlmProviderPreset::VsCodeCopilot,
            kind: DetectedSourceKind::HostBridge,
            label: "VS Code Copilot (LM API)".to_string(),
            detail: "Company GitHub Copilot via vscode.lm".to_string(),
            binary_path: None,
            models: Vec::new(),
        });
        let req_id = crate::vscode::next_request_id();
        let _ = crate::vscode::post_to_host(&crate::vscode::AppToHostMessage::LmListModels {
            request_id: req_id,
        });
    }
    let _ = tx.send(found);
    rx
}

#[cfg(not(target_arch = "wasm32"))]
pub fn detect_backends_blocking() -> Vec<DetectedBackend> {
    let mut found = Vec::new();

    // 1. Installed CLI agents (subscription / OAuth login, no API key required)
    for preset in [
        LlmProviderPreset::AntigravityCli,
        LlmProviderPreset::ClaudeCli,
        LlmProviderPreset::GeminiCli,
        LlmProviderPreset::CodexCli,
        LlmProviderPreset::CopilotCli,
        LlmProviderPreset::OpenCodeCli,
    ] {
        if let Some(bin) = preset.cli_binary_name() {
            if let Some(resolved) = find_executable_in_system(bin) {
                let models = match preset {
                    LlmProviderPreset::AntigravityCli => {
                        query_cli_models_with_timeout(&resolved, &["models"], 4000)
                    }
                    LlmProviderPreset::GeminiCli => {
                        query_cli_models_with_timeout(&resolved, &["models", "-o", "json"], 4000)
                    }
                    LlmProviderPreset::CopilotCli => {
                        let models = query_copilot_help_models_with_timeout(&resolved, 4000)
                            .unwrap_or_default();
                        if models.is_empty() {
                            query_recent_vscode_copilot_models()
                        } else {
                            models
                        }
                    }
                    _ => Vec::new(),
                };
                let detail = if models.is_empty() {
                    resolved.clone()
                } else {
                    format!("{resolved} ({} models)", models.len())
                };
                found.push(DetectedBackend {
                    preset,
                    kind: DetectedSourceKind::CliAgent,
                    label: preset.display_name().to_string(),
                    detail,
                    binary_path: Some(resolved),
                    models,
                });
            }
        }
    }

    // 2. Local OpenAI-compatible HTTP servers (Ollama & LM Studio)
    if let Some(body) = probe_localhost_http(11434, "/api/tags") {
        let models = parse_ollama_tags_json(&body);
        let detail = match models.len() {
            0 => "localhost:11434 (running, no models pulled)".to_string(),
            1 => format!("localhost:11434 ({})", models[0]),
            n => format!("localhost:11434 ({n} models)"),
        };
        found.push(DetectedBackend {
            preset: LlmProviderPreset::Ollama,
            kind: DetectedSourceKind::LocalServer,
            label: LlmProviderPreset::Ollama.display_name().to_string(),
            detail,
            binary_path: None,
            models,
        });
    }

    if let Some(body) = probe_localhost_http(1234, "/v1/models") {
        let models = parse_openai_models_json(&body);
        let detail = match models.len() {
            0 => "localhost:1234 (running)".to_string(),
            1 => format!("localhost:1234 ({})", models[0]),
            n => format!("localhost:1234 ({n} models)"),
        };
        found.push(DetectedBackend {
            preset: LlmProviderPreset::LmStudio,
            kind: DetectedSourceKind::LocalServer,
            label: LlmProviderPreset::LmStudio.display_name().to_string(),
            detail,
            binary_path: None,
            models,
        });
    }

    // 3. Configured API key environment variables
    for preset in [
        LlmProviderPreset::Anthropic,
        LlmProviderPreset::OpenAi,
        LlmProviderPreset::Gemini,
        LlmProviderPreset::OpenRouter,
        LlmProviderPreset::Mistral,
    ] {
        for &var in preset.env_var_names() {
            if let Ok(val) = std::env::var(var) {
                if !val.trim().is_empty() {
                    found.push(DetectedBackend {
                        preset,
                        kind: DetectedSourceKind::EnvVar,
                        label: preset.display_name().to_string(),
                        detail: format!("${var}"),
                        binary_path: None,
                        models: Vec::new(),
                    });
                    break;
                }
            }
        }
    }

    found
}

#[cfg(not(target_arch = "wasm32"))]
fn run_cli_stdout_with_timeout(program: &str, args: &[&str], timeout_ms: u64) -> Option<String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    let mut child = Command::new(program)
        .args(args)
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;

    let stdout_handle = child.stdout.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut buf = String::new();
            let _ = pipe.read_to_string(&mut buf);
            buf
        })
    });

    let deadline = Instant::now() + Duration::from_millis(timeout_ms);
    let ok = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st.success(),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break false;
                }
                std::thread::sleep(Duration::from_millis(30));
            }
            Err(_) => break false,
        }
    };

    let raw = stdout_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    (ok || !raw.trim().is_empty()).then_some(raw)
}

#[cfg(not(target_arch = "wasm32"))]
fn query_cli_models_with_timeout(program: &str, args: &[&str], timeout_ms: u64) -> Vec<String> {
    run_cli_stdout_with_timeout(program, args, timeout_ms)
        .map(|raw| parse_cli_models_output(&raw))
        .unwrap_or_default()
}

#[cfg(not(target_arch = "wasm32"))]
fn query_copilot_help_models_with_timeout(program: &str, timeout_ms: u64) -> Option<Vec<String>> {
    run_cli_stdout_with_timeout(program, &["--help"], timeout_ms)
        .map(|raw| parse_copilot_help_models(&raw))
}

pub fn parse_vscode_copilot_models(raw: &str) -> Vec<String> {
    const MARKER: &str = "availableModels=\"";
    for line in raw.lines().rev() {
        let Some(rest) = line.split_once(MARKER).map(|(_, rest)| rest) else {
            continue;
        };
        let Some(models) = rest.split_once('"').map(|(models, _)| models) else {
            continue;
        };
        let mut out = Vec::new();
        for model in models.split(',') {
            let id = model.trim().strip_prefix("copilot/").unwrap_or("").trim();
            if !id.is_empty() {
                push_unique_model(&mut out, id);
            }
        }
        if !out.is_empty() {
            return out;
        }
    }
    Vec::new()
}

#[cfg(not(target_arch = "wasm32"))]
fn query_recent_vscode_copilot_models() -> Vec<String> {
    use std::path::PathBuf;
    use std::time::{Duration, SystemTime};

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
                if metadata.len() <= 16 * 1024 * 1024 && modified >= cutoff {
                    logs.push((modified, path));
                }
            }
        }
    }
    logs.sort_by_key(|entry| std::cmp::Reverse(entry.0));

    for (_, path) in logs.into_iter().take(12) {
        let Ok(raw) = std::fs::read_to_string(path) else {
            continue;
        };
        let models = parse_vscode_copilot_models(&raw);
        if !models.is_empty() {
            return models;
        }
    }
    Vec::new()
}

#[cfg(not(target_arch = "wasm32"))]
fn find_executable_in_system(name: &str) -> Option<String> {
    let mut dirs: Vec<std::path::PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();

    if let Some(home) = std::env::var_os("HOME") {
        let h = std::path::PathBuf::from(home);
        dirs.push(h.join(".local/bin"));
        dirs.push(h.join(".npm-global/bin"));
        dirs.push(h.join(".cargo/bin"));
        dirs.push(h.join(".copilot/bin"));
        dirs.push(h.join("bin"));
    }
    #[cfg(unix)]
    {
        dirs.push(std::path::PathBuf::from("/usr/local/bin"));
        dirs.push(std::path::PathBuf::from("/opt/homebrew/bin"));
    }

    #[cfg(windows)]
    let candidates = [
        format!("{name}.exe"),
        format!("{name}.cmd"),
        format!("{name}.bat"),
        name.to_string(),
    ];
    #[cfg(not(windows))]
    let candidates = [name.to_string()];

    for dir in dirs {
        for cand in &candidates {
            let full = dir.join(cand);
            if is_executable_file(&full) {
                return Some(full.to_string_lossy().into_owned());
            }
        }
    }
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn is_executable_file(path: &std::path::Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn probe_localhost_http(port: u16, path: &str) -> Option<String> {
    use std::io::{Read, Write};
    use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream};
    use std::time::Duration;

    let addr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(250)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(250)));

    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).ok()?;

    let mut buf = Vec::with_capacity(4096);
    // Cap probe response at 1 MB to stay defensive against non-JSON services on that port.
    let _ = stream.take(1024 * 1024).read_to_end(&mut buf);
    let raw = String::from_utf8_lossy(&buf);
    let (head, body) = raw
        .split_once("\r\n\r\n")
        .or_else(|| raw.split_once("\n\n"))?;
    let status_line = head.lines().next()?;
    let code: u16 = status_line.split_whitespace().nth(1)?.parse().ok()?;
    if (200..300).contains(&code) {
        Some(body.to_string())
    } else {
        None
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::{parse_vscode_copilot_models, query_copilot_help_models_with_timeout};
    use std::os::unix::fs::PermissionsExt;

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
            query_copilot_help_models_with_timeout(path.to_str().unwrap(), 1000),
            Some(Vec::new())
        );

        std::fs::remove_file(path).expect("remove probe script");
    }

    #[test]
    fn parses_live_vscode_copilot_model_ids_only() {
        let raw = concat!(
            "2026-12-23 [ChatModelSelection] availableModels=\"copilot/auto,copilot/mai-code-2,copilot/gpt-6.3-astra,other/not-copilot\" selection=\"apply\"\n",
            "2026-12-23 [ChatModelSelection] availableModels=\"\" selection=\"pending\"\n",
        );

        assert_eq!(
            parse_vscode_copilot_models(raw),
            ["auto", "mai-code-2", "gpt-6.3-astra"]
        );
    }
}
