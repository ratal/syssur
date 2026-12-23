#[cfg(not(target_arch = "wasm32"))]
use crate::config::{AlmAuthConfig, AlmCredentials};
use crate::model::AlmError;
use serde::Deserialize;

#[cfg(not(target_arch = "wasm32"))]
use crate::config::AlmConnectionProfile;
#[cfg(not(target_arch = "wasm32"))]
use base64::Engine as _;
#[cfg(not(target_arch = "wasm32"))]
use std::io::{Read, Write};
#[cfg(not(target_arch = "wasm32"))]
use std::net::TcpListener;
#[cfg(not(target_arch = "wasm32"))]
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Deserialize)]
pub struct OAuth2TokenResponse {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub expires_in: Option<u64>,
    #[serde(default)]
    pub token_type: Option<String>,
}

pub fn now_unix_secs() -> u64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }
    #[cfg(target_arch = "wasm32")]
    {
        0
    }
}

pub fn url_encode(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for b in raw.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                out.push('%');
                out.push_str(&format!("{b:02X}"));
            }
        }
    }
    out
}

pub fn url_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = &raw[i + 1..i + 3];
            if let Ok(b) = u8::from_str_radix(hex, 16) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        if bytes[i] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[i]);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn build_authorize_url(
    auth_url: &str,
    client_id: &str,
    redirect_uri: &str,
    scopes: &[String],
    state: &str,
    code_challenge: Option<&str>,
) -> String {
    let sep = if auth_url.contains('?') { '&' } else { '?' };
    let mut params = vec![
        ("response_type".to_string(), "code".to_string()),
        ("client_id".to_string(), client_id.trim().to_string()),
        ("redirect_uri".to_string(), redirect_uri.to_string()),
        ("state".to_string(), state.to_string()),
    ];
    let scope_str = scopes
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if !scope_str.is_empty() {
        params.push(("scope".to_string(), scope_str));
    }
    if let Some(challenge) = code_challenge {
        params.push(("code_challenge".to_string(), challenge.to_string()));
        params.push(("code_challenge_method".to_string(), "S256".to_string()));
    }
    let query = params
        .into_iter()
        .map(|(k, v)| format!("{}={}", url_encode(&k), url_encode(&v)))
        .collect::<Vec<_>>()
        .join("&");
    format!("{auth_url}{sep}{query}")
}

pub fn parse_callback_query(request_line: &str) -> Result<(String, String), AlmError> {
    let target = request_line
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| AlmError::Parse("Malformed HTTP callback request line".into()))?;
    let query = target.split_once('?').map(|(_, q)| q).unwrap_or("");
    let mut code = None;
    let mut state = None;
    let mut err = None;
    let mut err_desc = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let dk = url_decode(k);
        let dv = url_decode(v);
        match dk.as_str() {
            "code" => code = Some(dv),
            "state" => state = Some(dv),
            "error" => err = Some(dv),
            "error_description" => err_desc = Some(dv),
            _ => {}
        }
    }
    if let Some(e) = err {
        let detail = err_desc.unwrap_or_default();
        return Err(AlmError::Config(if detail.is_empty() {
            format!("OAuth2 SSO error: {e}")
        } else {
            format!("OAuth2 SSO error: {e} ({detail})")
        }));
    }
    let code = code
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AlmError::Parse("OAuth2 callback missing authorization code".into()))?;
    let state = state.unwrap_or_default();
    Ok((code, state))
}

#[cfg(not(target_arch = "wasm32"))]
pub struct PendingPkceSession {
    pub auth_url: String,
    pub redirect_uri: String,
    pub state: String,
    pub code_verifier: Option<String>,
    listener: TcpListener,
}

#[cfg(not(target_arch = "wasm32"))]
fn random_base64url(len: usize) -> Result<String, AlmError> {
    let rng = ring::rand::SystemRandom::new();
    let mut buf = vec![0u8; len];
    ring::rand::SecureRandom::fill(&rng, &mut buf).map_err(|_| {
        AlmError::Config("Failed to generate cryptographically random bytes".into())
    })?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&buf))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn generate_pkce_pair() -> Result<(String, String), AlmError> {
    let verifier = random_base64url(32)?;
    let digest = ring::digest::digest(&ring::digest::SHA256, verifier.as_bytes());
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest.as_ref());
    Ok((verifier, challenge))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn generate_random_state() -> Result<String, AlmError> {
    random_base64url(16)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn begin_pkce_loopback_session(auth: &AlmAuthConfig) -> Result<PendingPkceSession, AlmError> {
    let AlmAuthConfig::OAuth2 {
        auth_url,
        client_id,
        scopes,
        use_pkce,
        redirect_port,
        ..
    } = auth
    else {
        return Err(AlmError::Config("Profile auth mode is not OAuth2".into()));
    };
    if auth_url.trim().is_empty() || client_id.trim().is_empty() {
        return Err(AlmError::Config(
            "OAuth2 auth_url and client_id are required for browser SSO".into(),
        ));
    }

    let port = redirect_port.unwrap_or(0);
    let listener = TcpListener::bind(("127.0.0.1", port))
        .map_err(|e| AlmError::Io(format!("Failed to bind OAuth2 loopback listener: {e}")))?;
    let local_port = listener
        .local_addr()
        .map_err(|e| AlmError::Io(format!("Failed to query loopback address: {e}")))?
        .port();
    let redirect_uri = format!("http://127.0.0.1:{local_port}/callback");
    let state = generate_random_state()?;
    let (code_verifier, code_challenge) = if *use_pkce {
        let (v, c) = generate_pkce_pair()?;
        (Some(v), Some(c))
    } else {
        (None, None)
    };
    let full_auth_url = build_authorize_url(
        auth_url.trim(),
        client_id.trim(),
        &redirect_uri,
        scopes,
        &state,
        code_challenge.as_deref(),
    );

    Ok(PendingPkceSession {
        auth_url: full_auth_url,
        redirect_uri,
        state,
        code_verifier,
        listener,
    })
}

#[cfg(not(target_arch = "wasm32"))]
pub fn finish_pkce_loopback_session(
    session: PendingPkceSession,
    auth: &AlmAuthConfig,
    creds: &AlmCredentials,
    timeout_secs: u64,
) -> Result<AlmCredentials, AlmError> {
    session
        .listener
        .set_nonblocking(true)
        .map_err(|e| AlmError::Io(format!("Set loopback listener nonblocking failed: {e}")))?;
    let deadline = Instant::now() + Duration::from_secs(timeout_secs.max(5));

    let (mut stream, _) = loop {
        match session.listener.accept() {
            Ok(conn) => break conn,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    return Err(AlmError::Transport(
                        "Timed out waiting for OAuth2 SSO browser callback".into(),
                    ));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => {
                return Err(AlmError::Io(format!("OAuth2 loopback accept failed: {e}")));
            }
        }
    };

    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| AlmError::Io(format!("Set OAuth2 callback read timeout failed: {e}")))?;
    let mut buf = [0u8; 4096];
    let n = stream
        .read(&mut buf)
        .map_err(|e| AlmError::Io(format!("Read OAuth2 callback failed: {e}")))?;
    let req_str = String::from_utf8_lossy(&buf[..n]);
    let first_line = req_str.lines().next().unwrap_or("");
    let parsed = parse_callback_query(first_line);

    let (status_line, html) = match &parsed {
        Ok((_, recv_state)) if recv_state == &session.state => (
            "HTTP/1.1 200 OK",
            "<!DOCTYPE html><html><body style=\"font-family:sans-serif;padding:24px\"><h2>Syssur ALM SSO Complete</h2><p>Authentication succeeded. You may close this browser tab.</p></body></html>",
        ),
        Ok(_) => (
            "HTTP/1.1 400 Bad Request",
            "<!DOCTYPE html><html><body><h2>OAuth2 State Mismatch</h2></body></html>",
        ),
        Err(_) => (
            "HTTP/1.1 400 Bad Request",
            "<!DOCTYPE html><html><body><h2>OAuth2 Login Failed</h2></body></html>",
        ),
    };
    let http_resp = format!(
        "{status_line}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        html.len(),
        html
    );
    write_callback_response_best_effort(&mut stream, &http_resp);

    let (code, recv_state) = parsed?;
    if recv_state != session.state {
        return Err(AlmError::Config(
            "OAuth2 callback state mismatch (possible CSRF)".into(),
        ));
    }

    exchange_authorization_code(
        auth,
        creds,
        &code,
        &session.redirect_uri,
        session.code_verifier.as_deref(),
    )
}

#[cfg(not(target_arch = "wasm32"))]
fn write_callback_response_best_effort(stream: &mut impl Write, response: &str) {
    if let Err(error) = stream
        .write_all(response.as_bytes())
        .and_then(|()| stream.flush())
    {
        tracing::warn!(
            error = %error,
            "failed to write OAuth2 browser callback response; continuing authorization exchange"
        );
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn run_pkce_loopback_flow<F: FnOnce(&str)>(
    auth: &AlmAuthConfig,
    creds: &AlmCredentials,
    timeout_secs: u64,
    open_browser: F,
) -> Result<AlmCredentials, AlmError> {
    let session = begin_pkce_loopback_session(auth)?;
    open_browser(&session.auth_url);
    finish_pkce_loopback_session(session, auth, creds, timeout_secs)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::write_callback_response_best_effort;
    use std::io;

    struct DisconnectedBrowser;

    impl io::Write for DisconnectedBrowser {
        fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
            Err(io::Error::from(io::ErrorKind::BrokenPipe))
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn disconnected_browser_response_does_not_mask_callback_processing() {
        write_callback_response_best_effort(&mut DisconnectedBrowser, "HTTP/1.1 200 OK\r\n\r\n");
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn post_token_form(
    token_url: &str,
    form_params: &[(&str, &str)],
    existing: &AlmCredentials,
) -> Result<AlmCredentials, AlmError> {
    let body_str = form_params
        .iter()
        .map(|(k, v)| format!("{}={}", url_encode(k), url_encode(v)))
        .collect::<Vec<_>>()
        .join("&");
    let mut req = ehttp::Request::new(
        ehttp::Method::POST,
        token_url.trim(),
        ehttp::Headers::new(&[
            ("Content-Type", "application/x-www-form-urlencoded"),
            ("Accept", "application/json"),
        ]),
    );
    req.body = body_str.into_bytes();
    req.timeout = Some(std::time::Duration::from_secs(30));

    let (_, resp_body, _) = crate::connector::send_ehttp_blocking(req)?;
    let parsed: OAuth2TokenResponse = serde_json::from_str(&resp_body)
        .map_err(|e| AlmError::Parse(format!("Invalid OAuth2 token JSON: {e}")))?;

    let mut next = existing.clone();
    next.token = Some(parsed.access_token);
    if let Some(rt) = parsed.refresh_token.filter(|s| !s.trim().is_empty()) {
        next.refresh_token = Some(rt);
    }
    if let Some(exp) = parsed.expires_in {
        next.expires_at_unix = Some(now_unix_secs().saturating_add(exp));
    }
    Ok(next)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn exchange_authorization_code(
    auth: &AlmAuthConfig,
    creds: &AlmCredentials,
    code: &str,
    redirect_uri: &str,
    code_verifier: Option<&str>,
) -> Result<AlmCredentials, AlmError> {
    let AlmAuthConfig::OAuth2 {
        token_url,
        client_id,
        ..
    } = auth
    else {
        return Err(AlmError::Config("Profile auth mode is not OAuth2".into()));
    };
    if token_url.trim().is_empty() || client_id.trim().is_empty() {
        return Err(AlmError::Config(
            "OAuth2 token_url and client_id are required".into(),
        ));
    }
    let mut params: Vec<(&str, &str)> = vec![
        ("grant_type", "authorization_code"),
        ("client_id", client_id.trim()),
        ("code", code),
        ("redirect_uri", redirect_uri),
    ];
    if let Some(secret) = creds.client_secret.as_deref().filter(|s| !s.is_empty()) {
        params.push(("client_secret", secret));
    }
    if let Some(verifier) = code_verifier {
        params.push(("code_verifier", verifier));
    }
    post_token_form(token_url, &params, creds)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn exchange_client_credentials(
    auth: &AlmAuthConfig,
    creds: &AlmCredentials,
) -> Result<AlmCredentials, AlmError> {
    let AlmAuthConfig::OAuth2 {
        token_url,
        client_id,
        scopes,
        ..
    } = auth
    else {
        return Err(AlmError::Config("Profile auth mode is not OAuth2".into()));
    };
    let secret = creds
        .client_secret
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            AlmError::Config("OAuth2 client_secret is required for client_credentials".into())
        })?;
    let scope_str = scopes
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let mut params: Vec<(&str, &str)> = vec![
        ("grant_type", "client_credentials"),
        ("client_id", client_id.trim()),
        ("client_secret", secret),
    ];
    if !scope_str.is_empty() {
        params.push(("scope", &scope_str));
    }
    post_token_form(token_url, &params, creds)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn refresh_oauth2_token(
    auth: &AlmAuthConfig,
    creds: &AlmCredentials,
) -> Result<AlmCredentials, AlmError> {
    let AlmAuthConfig::OAuth2 {
        token_url,
        client_id,
        ..
    } = auth
    else {
        return Err(AlmError::Config("Profile auth mode is not OAuth2".into()));
    };
    let refresh = creds
        .refresh_token
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| AlmError::Config("No OAuth2 refresh_token available".into()))?;
    let mut params: Vec<(&str, &str)> = vec![
        ("grant_type", "refresh_token"),
        ("client_id", client_id.trim()),
        ("refresh_token", refresh),
    ];
    if let Some(secret) = creds.client_secret.as_deref().filter(|s| !s.is_empty()) {
        params.push(("client_secret", secret));
    }
    post_token_form(token_url, &params, creds)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn ensure_fresh_credentials(
    profile: &AlmConnectionProfile,
    creds: &AlmCredentials,
) -> Result<AlmCredentials, AlmError> {
    let AlmAuthConfig::OAuth2 { .. } = &profile.auth else {
        return Ok(creds.clone());
    };
    let has_token = creds.token.as_deref().is_some_and(|t| !t.trim().is_empty());
    let expired = creds
        .expires_at_unix
        .is_some_and(|exp| now_unix_secs().saturating_add(60) >= exp);
    if has_token && !expired {
        return Ok(creds.clone());
    }
    if creds
        .refresh_token
        .as_deref()
        .is_some_and(|r| !r.trim().is_empty())
    {
        return refresh_oauth2_token(&profile.auth, creds);
    }
    if creds
        .client_secret
        .as_deref()
        .is_some_and(|s| !s.is_empty())
    {
        return exchange_client_credentials(&profile.auth, creds);
    }
    if has_token {
        Ok(creds.clone())
    } else {
        Err(AlmError::Config(
            "OAuth2 credentials missing active access_token, refresh_token, or client_secret"
                .into(),
        ))
    }
}
