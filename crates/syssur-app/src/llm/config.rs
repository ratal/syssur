use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum LlmConfigError {
    #[error("Failed to serialize LLM config: {0}")]
    Serialize(#[source] serde_json::Error),
    #[error("Failed to parse LLM config: {0}")]
    Parse(#[source] serde_json::Error),
    #[error("LLM config storage is unavailable: {0}")]
    Unavailable(String),
    #[error("LLM config I/O failed: {0}")]
    Io(#[from] std::io::Error),
    #[cfg(not(target_arch = "wasm32"))]
    #[error("OS credential storage failed: {0}")]
    Credential(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
pub enum LlmProviderPreset {
    VsCodeCopilot,
    AntigravityCli,
    ClaudeCli,
    GeminiCli,
    CodexCli,
    CopilotCli,
    OpenCodeCli,
    Ollama,
    LmStudio,
    #[default]
    OpenAi,
    Anthropic,
    Gemini,
    OpenRouter,
    Mistral,
    CustomOpenAi,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WireProtocol {
    VsCodeLm,
    CliAgent,
    Ollama,
    OpenAiCompatible,
    Anthropic,
    Gemini,
}

impl LlmProviderPreset {
    pub const ALL: &'static [Self] = &[
        Self::VsCodeCopilot,
        Self::AntigravityCli,
        Self::ClaudeCli,
        Self::GeminiCli,
        Self::CodexCli,
        Self::CopilotCli,
        Self::OpenCodeCli,
        Self::Ollama,
        Self::LmStudio,
        Self::OpenAi,
        Self::Anthropic,
        Self::Gemini,
        Self::OpenRouter,
        Self::Mistral,
        Self::CustomOpenAi,
    ];

    pub fn display_name(self) -> &'static str {
        match self {
            Self::VsCodeCopilot => "VS Code Copilot (LM API)",
            Self::AntigravityCli => "Antigravity (agy)",
            Self::ClaudeCli => "Claude Code (CLI)",
            Self::GeminiCli => "Gemini CLI",
            Self::CodexCli => "Codex CLI",
            Self::CopilotCli => "GitHub Copilot (CLI)",
            Self::OpenCodeCli => "OpenCode (CLI)",
            Self::Ollama => "Ollama (Local)",
            Self::LmStudio => "LM Studio (Local)",
            Self::OpenAi => "OpenAI",
            Self::Anthropic => "Anthropic Claude",
            Self::Gemini => "Google Gemini",
            Self::OpenRouter => "OpenRouter",
            Self::Mistral => "Mistral AI",
            Self::CustomOpenAi => "Custom OpenAI-Compatible",
        }
    }

    /// Stable credential-store account identifier for the provider preset.
    #[cfg(not(target_arch = "wasm32"))]
    pub const fn credential_name(self) -> &'static str {
        match self {
            Self::VsCodeCopilot => "vscode-copilot",
            Self::AntigravityCli => "antigravity-cli",
            Self::ClaudeCli => "claude-cli",
            Self::GeminiCli => "gemini-cli",
            Self::CodexCli => "codex-cli",
            Self::CopilotCli => "copilot-cli",
            Self::OpenCodeCli => "opencode-cli",
            Self::Ollama => "ollama",
            Self::LmStudio => "lm-studio",
            Self::OpenAi => "openai",
            Self::Anthropic => "anthropic",
            Self::Gemini => "gemini",
            Self::OpenRouter => "openrouter",
            Self::Mistral => "mistral",
            Self::CustomOpenAi => "custom-openai",
        }
    }

    pub fn is_cli_agent(self) -> bool {
        matches!(
            self,
            Self::AntigravityCli
                | Self::ClaudeCli
                | Self::GeminiCli
                | Self::CodexCli
                | Self::CopilotCli
                | Self::OpenCodeCli
        )
    }

    pub fn cli_binary_name(self) -> Option<&'static str> {
        match self {
            Self::AntigravityCli => Some("agy"),
            Self::ClaudeCli => Some("claude"),
            Self::GeminiCli => Some("gemini"),
            Self::CodexCli => Some("codex"),
            Self::CopilotCli => Some("copilot"),
            Self::OpenCodeCli => Some("opencode"),
            _ => None,
        }
    }

    pub fn protocol(self) -> WireProtocol {
        match self {
            Self::VsCodeCopilot => WireProtocol::VsCodeLm,
            Self::AntigravityCli
            | Self::ClaudeCli
            | Self::GeminiCli
            | Self::CodexCli
            | Self::CopilotCli
            | Self::OpenCodeCli => WireProtocol::CliAgent,
            Self::Anthropic => WireProtocol::Anthropic,
            Self::Gemini => WireProtocol::Gemini,
            Self::Ollama => WireProtocol::Ollama,
            Self::OpenAi
            | Self::LmStudio
            | Self::OpenRouter
            | Self::Mistral
            | Self::CustomOpenAi => WireProtocol::OpenAiCompatible,
        }
    }

    pub fn default_base_url(self) -> &'static str {
        match self {
            Self::VsCodeCopilot
            | Self::AntigravityCli
            | Self::ClaudeCli
            | Self::GeminiCli
            | Self::CodexCli
            | Self::CopilotCli
            | Self::OpenCodeCli => "",
            Self::OpenAi => "https://api.openai.com/v1",
            Self::Anthropic => "https://api.anthropic.com",
            Self::Gemini => "https://generativelanguage.googleapis.com",
            Self::Ollama => "http://localhost:11434",
            Self::LmStudio => "http://localhost:1234/v1",
            Self::OpenRouter => "https://openrouter.ai/api/v1",
            Self::Mistral => "https://api.mistral.ai/v1",
            Self::CustomOpenAi => "http://localhost:8000/v1",
        }
    }

    pub fn default_model(self) -> &'static str {
        match self {
            Self::VsCodeCopilot
            | Self::AntigravityCli
            | Self::ClaudeCli
            | Self::GeminiCli
            | Self::CodexCli
            | Self::CopilotCli
            | Self::OpenCodeCli => "",
            Self::OpenAi => "gpt-4o",
            Self::Anthropic => "claude-sonnet-4-20250514",
            Self::Gemini => "gemini-3-flash-preview",
            Self::Ollama => "qwen2.5-coder:14b",
            Self::LmStudio => "local-model",
            Self::OpenRouter => "anthropic/claude-sonnet-4",
            Self::Mistral => "mistral-large-latest",
            Self::CustomOpenAi => "model",
        }
    }

    pub fn env_var_names(self) -> &'static [&'static str] {
        match self {
            Self::OpenAi => &["OPENAI_API_KEY"],
            Self::Anthropic => &["ANTHROPIC_API_KEY"],
            Self::Gemini => &["GEMINI_API_KEY", "GOOGLE_API_KEY"],
            Self::OpenRouter => &["OPENROUTER_API_KEY"],
            Self::Mistral => &["MISTRAL_API_KEY"],
            Self::VsCodeCopilot
            | Self::AntigravityCli
            | Self::ClaudeCli
            | Self::GeminiCli
            | Self::CodexCli
            | Self::CopilotCli
            | Self::OpenCodeCli
            | Self::Ollama
            | Self::LmStudio
            | Self::CustomOpenAi => &[],
        }
    }

    pub fn env_var_name(self) -> Option<&'static str> {
        self.env_var_names().first().copied()
    }

    pub fn requires_api_key(self) -> bool {
        matches!(
            self,
            Self::OpenAi | Self::Anthropic | Self::Gemini | Self::OpenRouter | Self::Mistral
        )
    }

    pub fn is_supported_in_runtime(self, runtime: LlmRuntime) -> bool {
        match self {
            Self::VsCodeCopilot => runtime == LlmRuntime::VsCodeWebview,
            p if p.is_cli_agent() => runtime == LlmRuntime::Desktop,
            _ => true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LlmRuntime {
    Desktop,
    VsCodeWebview,
    BrowserWasm,
}

impl LlmRuntime {
    pub fn current() -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        {
            Self::Desktop
        }
        #[cfg(target_arch = "wasm32")]
        {
            if crate::vscode::is_vscode_host() {
                Self::VsCodeWebview
            } else {
                Self::BrowserWasm
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LlmConfig {
    pub preset: LlmProviderPreset,
    pub base_url: String,
    pub model: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default)]
    pub remember_api_key: bool,
    #[serde(default = "default_max_tool_steps")]
    pub max_tool_steps: usize,
    #[serde(default)]
    pub cli_command: String,
    #[serde(default)]
    pub cli_extra_args: String,
    /// Lets CLI agents run every tool, including shell commands, without confirmation.
    #[serde(default)]
    pub cli_allow_all_tools: bool,
    #[serde(default)]
    pub ollama_num_ctx: u32,
}

fn default_max_tool_steps() -> usize {
    8
}

impl Default for LlmConfig {
    fn default() -> Self {
        let preset = LlmProviderPreset::OpenAi;
        Self {
            preset,
            base_url: preset.default_base_url().to_string(),
            model: preset.default_model().to_string(),
            api_key: String::new(),
            remember_api_key: false,
            max_tool_steps: default_max_tool_steps(),
            cli_command: String::new(),
            cli_extra_args: String::new(),
            cli_allow_all_tools: false,
            ollama_num_ctx: 0,
        }
    }
}

impl LlmConfig {
    /// Whether the preset distinguishes editing files from running arbitrary tools.
    pub fn supports_allow_all_tools(&self) -> bool {
        matches!(
            self.preset,
            LlmProviderPreset::AntigravityCli
                | LlmProviderPreset::GeminiCli
                | LlmProviderPreset::CopilotCli
        )
    }

    pub fn apply_preset(&mut self, preset: LlmProviderPreset) {
        self.preset = preset;
        self.base_url = preset.default_base_url().to_string();
        self.model = preset.default_model().to_string();
        self.cli_command.clear();
        self.cli_extra_args.clear();
        self.cli_allow_all_tools = false;
    }

    /// Falls back to a runtime-compatible preset if the currently selected preset
    /// (for example loaded from another host's `localStorage`) cannot run in `runtime`.
    pub fn sanitize_for_runtime(&mut self, runtime: LlmRuntime) -> bool {
        if self.preset.is_supported_in_runtime(runtime) {
            return false;
        }
        let fallback = match runtime {
            LlmRuntime::VsCodeWebview => LlmProviderPreset::VsCodeCopilot,
            LlmRuntime::Desktop | LlmRuntime::BrowserWasm => LlmProviderPreset::OpenAi,
        };
        self.apply_preset(fallback);
        true
    }

    /// Returns `(api_key, env_var_source_if_from_env)`.
    pub fn effective_api_key(&self) -> (String, Option<&'static str>) {
        let trimmed = self.api_key.trim();
        if !trimmed.is_empty() {
            return (trimmed.to_string(), None);
        }
        #[cfg(not(target_arch = "wasm32"))]
        for &var in self.preset.env_var_names() {
            if let Ok(val) = std::env::var(var) {
                let v = val.trim().to_string();
                if !v.is_empty() {
                    return (v, Some(var));
                }
            }
        }
        (String::new(), None)
    }

    pub fn to_persisted_json(&self) -> Result<String, LlmConfigError> {
        let mut copy = self.clone();
        copy.max_tool_steps = copy.max_tool_steps.clamp(1, 20);
        if copy.ollama_num_ctx > 0 {
            copy.ollama_num_ctx = copy.ollama_num_ctx.clamp(2048, 1_048_576);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            // Native desktop secrets are stored by the OS, never in llm.json.
            copy.api_key.clear();
        }
        #[cfg(target_arch = "wasm32")]
        if !copy.remember_api_key {
            copy.api_key.clear();
        }
        serde_json::to_string_pretty(&copy).map_err(LlmConfigError::Serialize)
    }

    pub fn from_persisted_json(raw: &str) -> Result<Self, LlmConfigError> {
        let mut cfg: Self = serde_json::from_str(raw).map_err(LlmConfigError::Parse)?;
        cfg.max_tool_steps = cfg.max_tool_steps.clamp(1, 20);
        if cfg.ollama_num_ctx > 0 {
            cfg.ollama_num_ctx = cfg.ollama_num_ctx.clamp(2048, 1_048_576);
        }
        if !cfg.preset.is_cli_agent() {
            if cfg.base_url.trim().is_empty() {
                cfg.base_url = cfg.preset.default_base_url().to_string();
            }
            if cfg.model.trim().is_empty() {
                cfg.model = cfg.preset.default_model().to_string();
            }
        }
        Ok(cfg)
    }

    /// Loads saved config if present, returning `(config, had_saved_config)`.
    pub fn load_with_source() -> (Self, bool, Option<LlmConfigError>) {
        let runtime = LlmRuntime::current();
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = runtime;
            if let Some(path) = config_file_path() {
                match std::fs::read_to_string(&path) {
                    Ok(raw) => match Self::from_persisted_json(&raw) {
                        Ok(mut cfg) => {
                            cfg.sanitize_for_runtime(LlmRuntime::Desktop);
                            if cfg.remember_api_key && cfg.api_key.trim().is_empty() {
                                match Self::load_credential(cfg.preset) {
                                    Ok(Some(secret)) => cfg.api_key = secret,
                                    Ok(None) => {}
                                    Err(error) => return (cfg, true, Some(error)),
                                }
                            }
                            return (cfg, true, None);
                        }
                        Err(e) => return (Self::default(), false, Some(e)),
                    },
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => {
                        return (Self::default(), false, Some(LlmConfigError::Io(e)));
                    }
                }
            }
            (Self::default(), false, None)
        }
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(storage) = web_local_storage() {
                if let Ok(Some(raw)) = storage.get_item(WASM_STORAGE_KEY) {
                    match Self::from_persisted_json(&raw) {
                        Ok(mut cfg) => {
                            cfg.sanitize_for_runtime(runtime);
                            return (cfg, true, None);
                        }
                        Err(e) => return (Self::default(), false, Some(e)),
                    }
                }
            }
            let mut def = Self::default();
            if runtime == LlmRuntime::VsCodeWebview {
                def.apply_preset(LlmProviderPreset::VsCodeCopilot);
            }
            (def, false, None)
        }
    }

    pub fn save(&self) -> Result<String, LlmConfigError> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let credential_warning = Self::sync_credential(self)?;
            let json = self.to_persisted_json()?;
            let path = config_file_path().ok_or_else(|| {
                LlmConfigError::Unavailable("Could not determine user config directory".to_string())
            })?;
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&path, &json)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
            }
            let mut message = format!("Saved LLM config to {}", path.display());
            if let Some(warning) = credential_warning {
                message.push_str(&format!("; warning: {warning}"));
            }
            Ok(message)
        }
        #[cfg(target_arch = "wasm32")]
        {
            let json = self.to_persisted_json()?;
            let storage = web_local_storage()
                .ok_or_else(|| LlmConfigError::Unavailable("browser localStorage".to_string()))?;
            storage.set_item(WASM_STORAGE_KEY, &json).map_err(|_| {
                LlmConfigError::Unavailable("writing browser localStorage".to_string())
            })?;
            Ok("Saved LLM config to browser localStorage".to_string())
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    const CREDENTIAL_SERVICE: &str = "syssur-llm";

    #[cfg(not(target_arch = "wasm32"))]
    fn load_credential(preset: LlmProviderPreset) -> Result<Option<String>, LlmConfigError> {
        use keyring::Error as KeyringError;

        let entry = keyring::Entry::new(Self::CREDENTIAL_SERVICE, preset.credential_name())
            .map_err(|error| LlmConfigError::Credential(error.to_string()))?;
        match entry.get_password() {
            Ok(secret) => Ok((!secret.trim().is_empty()).then_some(secret)),
            Err(KeyringError::NoEntry) => Ok(None),
            Err(error) => Err(LlmConfigError::Credential(error.to_string())),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn sync_credential(config: &LlmConfig) -> Result<Option<String>, LlmConfigError> {
        use keyring::Error as KeyringError;

        let remembers_secret = config.remember_api_key && !config.api_key.trim().is_empty();
        let entry =
            match keyring::Entry::new(Self::CREDENTIAL_SERVICE, config.preset.credential_name()) {
                Ok(entry) => entry,
                Err(error) if remembers_secret => {
                    return Err(LlmConfigError::Credential(error.to_string()));
                }
                Err(error) => {
                    return Ok(Some(format!(
                        "could not clear the previous OS credential: {error}"
                    )));
                }
            };
        if remembers_secret {
            entry
                .set_password(config.api_key.trim())
                .map_err(|error| LlmConfigError::Credential(error.to_string()))?;
            Ok(None)
        } else {
            match entry.delete_credential() {
                Ok(()) | Err(KeyringError::NoEntry) => Ok(None),
                Err(error) => Ok(Some(format!(
                    "could not clear the previous OS credential: {error}"
                ))),
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn config_file_path() -> Option<std::path::PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        let trimmed = xdg.trim();
        if !trimmed.is_empty() {
            return Some(
                std::path::PathBuf::from(trimmed)
                    .join("syssur")
                    .join("llm.json"),
            );
        }
    }
    let home = std::env::var("HOME").ok()?;
    let trimmed = home.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(
        std::path::PathBuf::from(trimmed)
            .join(".config")
            .join("syssur")
            .join("llm.json"),
    )
}

#[cfg(target_arch = "wasm32")]
const WASM_STORAGE_KEY: &str = "syssur_llm_config_v1";

#[cfg(target_arch = "wasm32")]
fn web_local_storage() -> Option<web_sys::Storage> {
    web_sys::window().and_then(|w| w.local_storage().ok().flatten())
}
