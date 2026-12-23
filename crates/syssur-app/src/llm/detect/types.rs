use super::super::config::{LlmConfig, LlmProviderPreset};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DetectedSourceKind {
    HostBridge,
    CliAgent,
    #[cfg_attr(
        target_arch = "wasm32",
        expect(dead_code, reason = "desktop-only detected backends share this enum")
    )]
    LocalServer,
    #[cfg_attr(
        target_arch = "wasm32",
        expect(dead_code, reason = "desktop-only detected backends share this enum")
    )]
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

    fn priority(self) -> u8 {
        match self {
            Self::HostBridge => 0,
            Self::CliAgent => 1,
            Self::LocalServer => 2,
            Self::EnvVar => 3,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetectedBackend {
    pub preset: LlmProviderPreset,
    pub kind: DetectedSourceKind,
    pub label: String,
    pub detail: String,
    pub binary_path: Option<PathBuf>,
    pub models: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetectionDiagnostic {
    pub probe: String,
    pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DetectionReport {
    pub backends: Vec<DetectedBackend>,
    pub diagnostics: Vec<DetectionDiagnostic>,
}

pub fn pick_preferred_backend(detected: &[DetectedBackend]) -> Option<&DetectedBackend> {
    detected
        .iter()
        .min_by_key(|backend| backend.kind.priority())
}

pub fn apply_detected_backend(cfg: &mut LlmConfig, backend: &DetectedBackend) {
    cfg.apply_preset(backend.preset);
    if backend.kind == DetectedSourceKind::CliAgent {
        cfg.cli_command = backend
            .binary_path
            .as_ref()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default();
    }
    if let Some(model) = backend.models.first() {
        cfg.model = model.clone();
    }
}
