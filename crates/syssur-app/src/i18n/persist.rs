//! OS/browser locale auto-detection and cross-platform locale preference persistence.

use serde::{Deserialize, Serialize};

use super::Locale;
use crate::app::settings_store::SettingsPersistenceError;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LocalePreference {
    #[default]
    Auto,
    Explicit(Locale),
}

impl LocalePreference {
    /// Resolves `Auto` to the OS/browser locale (or `Locale::En` under tests) and `Explicit(l)` to `l`.
    pub fn resolve(self) -> Locale {
        match self {
            Self::Auto => detect_system_locale(),
            Self::Explicit(loc) => loc,
        }
    }
}

/// Detects the active OS or Browser locale, falling back to `Locale::En`.
pub fn detect_system_locale() -> Locale {
    if cfg!(test) {
        return Locale::En;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        sys_locale::get_locale()
            .as_deref()
            .and_then(Locale::from_bcp47)
            .unwrap_or(Locale::En)
    }
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .map(|w| w.navigator())
            .and_then(|n| n.language())
            .as_deref()
            .and_then(Locale::from_bcp47)
            .unwrap_or(Locale::En)
    }
}

#[derive(Serialize, Deserialize)]
struct PersistedLocale {
    mode: String,
}

impl LocalePreference {
    fn from_tag(tag: &str) -> Self {
        let trimmed = tag.trim();
        if trimmed.eq_ignore_ascii_case("auto") || trimmed.is_empty() {
            Self::Auto
        } else {
            Locale::from_bcp47(trimmed).map_or(Self::Auto, Self::Explicit)
        }
    }

    fn to_tag(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Explicit(loc) => loc.bcp47(),
        }
    }
}

pub fn load_locale_preference() -> LocalePreference {
    if cfg!(test) {
        return LocalePreference::Auto;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let Some(path) = locale_config_path() else {
            return LocalePreference::Auto;
        };
        let Ok(raw) = std::fs::read_to_string(&path) else {
            return LocalePreference::Auto;
        };
        serde_json::from_str::<PersistedLocale>(&raw)
            .map(|p| LocalePreference::from_tag(&p.mode))
            .unwrap_or(LocalePreference::Auto)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) else {
            return LocalePreference::Auto;
        };
        let Ok(Some(raw)) = storage.get_item(WASM_LOCALE_KEY) else {
            return LocalePreference::Auto;
        };
        serde_json::from_str::<PersistedLocale>(&raw)
            .map(|p| LocalePreference::from_tag(&p.mode))
            .unwrap_or_else(|_| LocalePreference::from_tag(&raw))
    }
}

pub fn save_locale_preference(pref: LocalePreference) -> Result<(), SettingsPersistenceError> {
    if cfg!(test) {
        return Ok(());
    }
    let payload = PersistedLocale {
        mode: pref.to_tag().to_string(),
    };
    let json = serde_json::to_string_pretty(&payload)?;
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Some(path) = locale_config_path() {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| SettingsPersistenceError::Write {
                    path: parent.to_path_buf(),
                    message: format!("create locale config directory: {e}"),
                })?;
            }
            std::fs::write(&path, json).map_err(|e| SettingsPersistenceError::Write {
                path,
                message: e.to_string(),
            })?;
            return Ok(());
        }
        Err(SettingsPersistenceError::Unavailable(
            "could not determine locale config directory".to_string(),
        ))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let storage = web_sys::window()
            .and_then(|w| w.local_storage().ok().flatten())
            .ok_or_else(|| {
                SettingsPersistenceError::Unavailable("browser localStorage".to_string())
            })?;
        storage.set_item(WASM_LOCALE_KEY, &json).map_err(|_| {
            SettingsPersistenceError::Unavailable("writing locale browser localStorage".to_string())
        })
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn locale_config_path() -> Option<std::path::PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        let trimmed = xdg.trim();
        if !trimmed.is_empty() {
            return Some(
                std::path::PathBuf::from(trimmed)
                    .join("syssur")
                    .join("locale.json"),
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
            .join("locale.json"),
    )
}

#[cfg(target_arch = "wasm32")]
const WASM_LOCALE_KEY: &str = "syssur_locale_v1";
