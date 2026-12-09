//! Cross-platform full `AppSettings` persistence (`settings.json` on Desktop, `localStorage` on WASM),
//! including display preferences, editor settings, and MRU recent workspaces.

use super::EditorSettings;
use crate::i18n::{load_locale_preference, LocalePreference};
use crate::ui::theme::{load_theme_mode, ThemeMode};
use serde::{Deserialize, Serialize};
#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};

pub(crate) const MAX_RECENT_WORKSPACES: usize = 10;
#[cfg(target_arch = "wasm32")]
const WASM_SETTINGS_KEY: &str = "syssur_settings_v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum RecentWorkspaceKind {
    Folder,
    SingleFile,
    Preset,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RecentWorkspaceEntry {
    pub(crate) label: String,
    pub(crate) path: String,
    pub(crate) kind: RecentWorkspaceKind,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct PersistedAppSettings {
    #[serde(default = "default_schema_version")]
    pub(crate) schema_version: u32,
    #[serde(default = "default_ui_scale")]
    pub(crate) ui_scale: f32,
    #[serde(default = "default_base_font_size")]
    pub(crate) base_font_size: f32,
    #[serde(default = "default_true")]
    pub(crate) auto_hidpi: bool,
    #[serde(default)]
    pub(crate) theme: ThemeMode,
    #[serde(default)]
    pub(crate) locale_pref: LocalePreference,
    #[serde(default)]
    pub(crate) editor: EditorSettings,
    #[serde(default)]
    pub(crate) recent_workspaces: Vec<RecentWorkspaceEntry>,
}

fn default_schema_version() -> u32 {
    1
}

fn default_ui_scale() -> f32 {
    1.15
}

fn default_base_font_size() -> f32 {
    14.5
}

fn default_true() -> bool {
    true
}

impl Default for PersistedAppSettings {
    fn default() -> Self {
        Self {
            schema_version: default_schema_version(),
            ui_scale: default_ui_scale(),
            base_font_size: default_base_font_size(),
            auto_hidpi: true,
            theme: ThemeMode::Dark,
            locale_pref: LocalePreference::Auto,
            editor: EditorSettings::default(),
            recent_workspaces: Vec::new(),
        }
    }
}

pub(crate) fn sanitize_persisted_settings(s: &mut PersistedAppSettings) {
    if !s.ui_scale.is_finite() {
        s.ui_scale = default_ui_scale();
    } else {
        s.ui_scale = s.ui_scale.clamp(0.8, 2.5);
    }
    if !s.base_font_size.is_finite() {
        s.base_font_size = default_base_font_size();
    } else {
        s.base_font_size = s.base_font_size.clamp(11.0, 24.0);
    }

    let mut deduped = Vec::with_capacity(s.recent_workspaces.len().min(MAX_RECENT_WORKSPACES));
    for item in s.recent_workspaces.drain(..) {
        if item.path.trim().is_empty() && item.label.trim().is_empty() {
            continue;
        }
        if deduped.iter().any(|existing: &RecentWorkspaceEntry| {
            existing.kind == item.kind && existing.path == item.path
        }) {
            continue;
        }
        deduped.push(item);
        if deduped.len() >= MAX_RECENT_WORKSPACES {
            break;
        }
    }
    s.recent_workspaces = deduped;
}

pub(crate) fn record_recent_entry(
    list: &mut Vec<RecentWorkspaceEntry>,
    entry: RecentWorkspaceEntry,
) {
    if entry.path.trim().is_empty() {
        return;
    }
    list.retain(|e| !(e.kind == entry.kind && e.path == entry.path));
    list.insert(0, entry);
    if list.len() > MAX_RECENT_WORKSPACES {
        list.truncate(MAX_RECENT_WORKSPACES);
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn load_app_settings_from_path(path: &Path) -> Option<PersistedAppSettings> {
    let raw = std::fs::read_to_string(path).ok()?;
    let mut parsed = serde_json::from_str::<PersistedAppSettings>(&raw).ok()?;
    sanitize_persisted_settings(&mut parsed);
    Some(parsed)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn save_app_settings_to_path(
    path: &Path,
    settings: &PersistedAppSettings,
) -> Result<(), String> {
    let mut sanitized = settings.clone();
    sanitize_persisted_settings(&mut sanitized);
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create config dir {}: {e}", parent.display()))?;
    }
    let json = serde_json::to_string_pretty(&sanitized)
        .map_err(|e| format!("Failed to serialize settings: {e}"))?;
    std::fs::write(path, json)
        .map_err(|e| format!("Failed to write {}: {e}", path.display()))
}

#[cfg(not(target_arch = "wasm32"))]
fn default_settings_path() -> Option<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        let t = xdg.trim();
        if !t.is_empty() {
            return Some(PathBuf::from(t).join("syssur").join("settings.json"));
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let t = home.trim();
        if !t.is_empty() {
            return Some(
                PathBuf::from(t)
                    .join(".config")
                    .join("syssur")
                    .join("settings.json"),
            );
        }
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        let t = appdata.trim();
        if !t.is_empty() {
            return Some(PathBuf::from(t).join("syssur").join("settings.json"));
        }
    }
    None
}

fn migrated_legacy_settings() -> PersistedAppSettings {
    PersistedAppSettings {
        theme: load_theme_mode(),
        locale_pref: load_locale_preference(),
        ..PersistedAppSettings::default()
    }
}

pub(crate) fn load_app_settings() -> PersistedAppSettings {
    if cfg!(test) {
        return PersistedAppSettings::default();
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Some(path) = default_settings_path() {
            if let Some(loaded) = load_app_settings_from_path(&path) {
                return loaded;
            }
        }
        migrated_legacy_settings()
    }
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
            if let Ok(Some(raw)) = storage.get_item(WASM_SETTINGS_KEY) {
                if let Ok(mut parsed) = serde_json::from_str::<PersistedAppSettings>(&raw) {
                    sanitize_persisted_settings(&mut parsed);
                    return parsed;
                }
            }
        }
        migrated_legacy_settings()
    }
}

pub(crate) fn save_app_settings(settings: &PersistedAppSettings) {
    if cfg!(test) {
        return;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Some(path) = default_settings_path() {
            let _ = save_app_settings_to_path(&path, settings);
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        let mut sanitized = settings.clone();
        sanitize_persisted_settings(&mut sanitized);
        if let Ok(json) = serde_json::to_string_pretty(&sanitized) {
            if let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten())
            {
                let _ = storage.set_item(WASM_SETTINGS_KEY, &json);
            }
        }
    }
}
