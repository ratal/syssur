use super::derive_verify_http_url;
use crate::app::SyssurApp;
use crate::i18n::{tr, tr_args, FluentValue, TextKey};
use std::sync::mpsc;
use syssur_analysis::eval::SmtVerifyResponse;

impl SyssurApp {
    pub(crate) fn poll_server_verify(&mut self) {
        let mut finished = None;
        if let Some(ref rx) = self.panels.verification.server_verify_rx {
            if let Ok(res) = rx.try_recv() {
                finished = Some(res);
            }
        }
        if let Some(res) = finished {
            self.panels.verification.server_verify_in_flight = false;
            self.panels.verification.server_verify_rx = None;
            let locale = self.settings.locale;
            match res {
                Ok(report) => {
                    self.panels.verification.solver_error = None;
                    self.panels.verification.solver_report = Some(report);
                    self.status_line = tr(locale, TextKey::VerifyServerCompleted).to_string();
                }
                Err(err) => {
                    self.panels.verification.solver_error = Some(err.clone());
                    self.status_line = tr_args(
                        locale,
                        "verify-server-failed",
                        &[("error", FluentValue::from(err.as_str()))],
                    );
                }
            }
        }
    }

    pub(crate) fn trigger_server_verify(&mut self, ctx: &egui::Context) {
        let url = match derive_verify_http_url(&self.net.ws_url) {
            Ok(u) => u,
            Err(err) => {
                self.panels.verification.solver_error = Some(err);
                return;
            }
        };
        let payload = serde_json::json!({
            "files": self.collab.snapshot_texts(),
            "external_libraries": self.external_libraries,
            "use_z3": self.panels.verification.use_z3,
        });
        let body = match serde_json::to_vec(&payload) {
            Ok(b) => b,
            Err(err) => {
                self.panels.verification.solver_error =
                    Some(format!("Failed to encode request: {err}"));
                return;
            }
        };

        let mut req = ehttp::Request::new(
            ehttp::Method::POST,
            url,
            ehttp::Headers {
                headers: vec![("Content-Type".to_string(), "application/json".to_string())],
            },
        );
        req.body = body;
        req.timeout = Some(std::time::Duration::from_secs(30));

        let (tx, rx) = mpsc::channel();
        self.panels.verification.server_verify_in_flight = true;
        self.panels.verification.server_verify_rx = Some(rx);
        self.panels.verification.solver_error = None;
        let ctx_clone = ctx.clone();

        ehttp::fetch(req, move |res| {
            let outcome = match res {
                Ok(resp) if resp.ok => serde_json::from_slice::<SmtVerifyResponse>(&resp.bytes)
                    .map_err(|e| format!("Invalid verify JSON: {e}")),
                Ok(resp) => {
                    let body_txt = String::from_utf8_lossy(&resp.bytes);
                    Err(format!("HTTP {}: {body_txt}", resp.status))
                }
                Err(err) => Err(format!("Request error: {err}")),
            };
            let _ = tx.send(outcome);
            ctx_clone.request_repaint();
        });
    }
}
