use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LlmProviderPreset {
    #[default]
    OpenAi,
    Anthropic,
    Gemini,
    Ollama,
    LmStudio,
    OpenRouter,
    Mistral,
    CustomOpenAi,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WireProtocol {
    OpenAiCompatible,
    Anthropic,
    Gemini,
}

impl LlmProviderPreset {
    pub const ALL: &'static [Self] = &[
        Self::OpenAi,
        Self::Anthropic,
        Self::Gemini,
        Self::Ollama,
        Self::LmStudio,
        Self::OpenRouter,
        Self::Mistral,
        Self::CustomOpenAi,
    ];

    pub fn display_name(self) -> &'static str {
        match self {
            Self::OpenAi => "OpenAI",
            Self::Anthropic => "Anthropic Claude",
            Self::Gemini => "Google Gemini",
            Self::Ollama => "Ollama (Local)",
            Self::LmStudio => "LM Studio (Local)",
            Self::OpenRouter => "OpenRouter",
            Self::Mistral => "Mistral AI",
            Self::CustomOpenAi => "Custom OpenAI-Compatible",
        }
    }

    pub fn protocol(self) -> WireProtocol {
        match self {
            Self::Anthropic => WireProtocol::Anthropic,
            Self::Gemini => WireProtocol::Gemini,
            Self::OpenAi
            | Self::Ollama
            | Self::LmStudio
            | Self::OpenRouter
            | Self::Mistral
            | Self::CustomOpenAi => WireProtocol::OpenAiCompatible,
        }
    }

    pub fn default_base_url(self) -> &'static str {
        match self {
            Self::OpenAi => "https://api.openai.com/v1",
            Self::Anthropic => "https://api.anthropic.com",
            Self::Gemini => "https://generativelanguage.googleapis.com",
            Self::Ollama => "http://localhost:11434/v1",
            Self::LmStudio => "http://localhost:1234/v1",
            Self::OpenRouter => "https://openrouter.ai/api/v1",
            Self::Mistral => "https://api.mistral.ai/v1",
            Self::CustomOpenAi => "http://localhost:8000/v1",
        }
    }

    pub fn default_model(self) -> &'static str {
        match self {
            Self::OpenAi => "gpt-4o",
            Self::Anthropic => "claude-sonnet-4-20250514",
            Self::Gemini => "gemini-2.5-flash",
            Self::Ollama => "qwen2.5-coder:14b",
            Self::LmStudio => "local-model",
            Self::OpenRouter => "anthropic/claude-sonnet-4",
            Self::Mistral => "mistral-large-latest",
            Self::CustomOpenAi => "model",
        }
    }

    pub fn env_var_name(self) -> Option<&'static str> {
        match self {
            Self::OpenAi => Some("OPENAI_API_KEY"),
            Self::Anthropic => Some("ANTHROPIC_API_KEY"),
            Self::Gemini => Some("GEMINI_API_KEY"),
            Self::OpenRouter => Some("OPENROUTER_API_KEY"),
            Self::Mistral => Some("MISTRAL_API_KEY"),
            Self::Ollama | Self::LmStudio | Self::CustomOpenAi => None,
        }
    }

    pub fn requires_api_key(self) -> bool {
        matches!(
            self,
            Self::OpenAi | Self::Anthropic | Self::Gemini | Self::OpenRouter | Self::Mistral
        )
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
        }
    }
}

impl LlmConfig {
    pub fn apply_preset(&mut self, preset: LlmProviderPreset) {
        self.preset = preset;
        self.base_url = preset.default_base_url().to_string();
        self.model = preset.default_model().to_string();
    }

    /// Returns `(api_key, env_var_source_if_from_env)`.
    pub fn effective_api_key(&self) -> (String, Option<&'static str>) {
        let trimmed = self.api_key.trim();
        if !trimmed.is_empty() {
            return (trimmed.to_string(), None);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(var) = self.preset.env_var_name() {
            if let Ok(val) = std::env::var(var) {
                let v = val.trim().to_string();
                if !v.is_empty() {
                    return (v, Some(var));
                }
            }
        }
        (String::new(), None)
    }

    pub fn to_persisted_json(&self) -> Result<String, String> {
        let mut copy = self.clone();
        copy.max_tool_steps = copy.max_tool_steps.clamp(1, 20);
        if !copy.remember_api_key {
            copy.api_key.clear();
        }
        serde_json::to_string_pretty(&copy).map_err(|e| format!("Serialize LLM config failed: {e}"))
    }

    pub fn from_persisted_json(raw: &str) -> Result<Self, String> {
        let mut cfg: Self = serde_json::from_str(raw)
            .map_err(|e| format!("Parse LLM config failed: {e}"))?;
        cfg.max_tool_steps = cfg.max_tool_steps.clamp(1, 20);
        if cfg.base_url.trim().is_empty() {
            cfg.base_url = cfg.preset.default_base_url().to_string();
        }
        if cfg.model.trim().is_empty() {
            cfg.model = cfg.preset.default_model().to_string();
        }
        Ok(cfg)
    }

    pub fn load() -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(path) = config_file_path() {
                if let Ok(raw) = std::fs::read_to_string(&path) {
                    if let Ok(cfg) = Self::from_persisted_json(&raw) {
                        return cfg;
                    }
                }
            }
            Self::default()
        }
        #[cfg(target_arch = "wasm32")]
        {
            if let Some(storage) = web_local_storage() {
                if let Ok(Some(raw)) = storage.get_item(WASM_STORAGE_KEY) {
                    if let Ok(cfg) = Self::from_persisted_json(&raw) {
                        return cfg;
                    }
                }
            }
            Self::default()
        }
    }

    pub fn save(&self) -> Result<String, String> {
        let json = self.to_persisted_json()?;
        #[cfg(not(target_arch = "wasm32"))]
        {
            let path = config_file_path()
                .ok_or_else(|| "Could not determine user config directory".to_string())?;
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("Create config dir failed: {e}"))?;
            }
            std::fs::write(&path, &json).map_err(|e| format!("Write config failed: {e}"))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
            }
            Ok(format!("Saved LLM config to {}", path.display()))
        }
        #[cfg(target_arch = "wasm32")]
        {
            let storage = web_local_storage()
                .ok_or_else(|| "Browser localStorage is unavailable".to_string())?;
            storage
                .set_item(WASM_STORAGE_KEY, &json)
                .map_err(|_| "Failed to write LLM config to localStorage".to_string())?;
            Ok("Saved LLM config to browser localStorage".to_string())
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn config_file_path() -> Option<std::path::PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        let trimmed = xdg.trim();
        if !trimmed.is_empty() {
            return Some(std::path::PathBuf::from(trimmed).join("syssur").join("llm.json"));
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
