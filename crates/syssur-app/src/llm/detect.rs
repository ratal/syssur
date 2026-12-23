mod types;

#[cfg(not(target_arch = "wasm32"))]
mod native;

#[cfg(test)]
pub use super::models::{
    parse_cli_models_output, parse_copilot_help_models, parse_gemini_api_models_json,
    parse_ollama_tags_json, parse_openai_models_json,
};
pub use types::{
    apply_detected_backend, pick_preferred_backend, DetectedBackend, DetectedSourceKind,
    DetectionDiagnostic, DetectionReport,
};

use std::sync::mpsc;

#[cfg(not(target_arch = "wasm32"))]
pub fn detect_backends_blocking() -> DetectionReport {
    native::detect_backends_blocking()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn spawn_detection(ctx: egui::Context) -> mpsc::Receiver<DetectionReport> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let report = detect_backends_blocking();
        if tx.send(report).is_err() {
            return;
        }
        ctx.request_repaint();
    });
    rx
}

#[cfg(target_arch = "wasm32")]
pub fn spawn_detection(_ctx: egui::Context) -> mpsc::Receiver<DetectionReport> {
    let (tx, rx) = mpsc::channel();
    let mut report = DetectionReport::default();
    if crate::vscode::is_vscode_host() {
        report.backends.push(DetectedBackend {
            preset: super::config::LlmProviderPreset::VsCodeCopilot,
            kind: DetectedSourceKind::HostBridge,
            label: "VS Code Copilot (LM API)".to_string(),
            detail: "Company GitHub Copilot via vscode.lm".to_string(),
            binary_path: None,
            models: Vec::new(),
        });
        let req_id = crate::vscode::next_request_id();
        if let Err(error) =
            crate::vscode::post_to_host(&crate::vscode::AppToHostMessage::LmListModels {
                request_id: req_id,
            })
        {
            report.diagnostics.push(DetectionDiagnostic {
                probe: "VS Code Copilot".to_string(),
                message: error,
            });
        }
    }
    let _ = tx.send(report);
    rx
}
