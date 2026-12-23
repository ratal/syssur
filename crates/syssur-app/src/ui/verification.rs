use std::sync::mpsc;
use syssur_analysis::eval::{EvalResult, SmtVerifyResponse};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum VerificationFilter {
    #[default]
    All,
    Violated,
    Satisfied,
    Undecided,
    Unlinked,
}

pub(crate) struct VerificationPanelState {
    pub(crate) filter: VerificationFilter,
    pub(crate) expr_input: String,
    pub(crate) expr_scope: String,
    pub(crate) eval_history: Vec<EvalResult>,
    pub(crate) unit_val_input: String,
    pub(crate) unit_from: String,
    pub(crate) unit_to: String,
    pub(crate) unit_result: Option<Result<String, String>>,
    pub(crate) solver_report: Option<SmtVerifyResponse>,
    pub(crate) solver_error: Option<String>,
    pub(crate) server_verify_in_flight: bool,
    pub(crate) server_verify_rx: Option<mpsc::Receiver<Result<SmtVerifyResponse, String>>>,
    pub(crate) use_z3: bool,
}

impl Default for VerificationPanelState {
    fn default() -> Self {
        Self {
            filter: VerificationFilter::All,
            expr_input: "10 [mm] + 2 [cm]".to_string(),
            expr_scope: String::new(),
            eval_history: Vec::new(),
            unit_val_input: "100".to_string(),
            unit_from: "mm".to_string(),
            unit_to: "m".to_string(),
            unit_result: None,
            solver_report: None,
            solver_error: None,
            server_verify_in_flight: false,
            server_verify_rx: None,
            use_z3: true,
        }
    }
}

pub(crate) fn derive_verify_http_url(ws_url: &str) -> Result<String, String> {
    let trimmed = ws_url.trim();
    if trimmed.is_empty() {
        return Err("Server WebSocket URL is empty (configure in Sync & Git)".to_string());
    }
    let http_url = if let Some(rest) = trimmed.strip_prefix("wss://") {
        format!("https://{rest}")
    } else if let Some(rest) = trimmed.strip_prefix("ws://") {
        format!("http://{rest}")
    } else if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        return Err(format!("Unsupported server URL scheme: {trimmed}"));
    };

    let base = if let Some(idx) = http_url.find("/ws/") {
        &http_url[..idx]
    } else if let Some(idx) = http_url.find("/ws") {
        &http_url[..idx]
    } else {
        http_url.trim_end_matches('/')
    };
    Ok(format!("{base}/api/v1/verify"))
}

mod panel;
mod server;

pub(crate) use panel::show_verification_panel;

#[cfg(test)]
mod tests {
    use super::derive_verify_http_url;

    #[test]
    fn derives_http_verify_url_from_websocket_urls() {
        assert_eq!(
            derive_verify_http_url("ws://127.0.0.1:8090/ws/projects/rover-system").unwrap(),
            "http://127.0.0.1:8090/api/v1/verify"
        );
        assert_eq!(
            derive_verify_http_url("wss://model.example.com/ws/projects/demo").unwrap(),
            "https://model.example.com/api/v1/verify"
        );
        assert!(derive_verify_http_url("   ").is_err());
    }
}
