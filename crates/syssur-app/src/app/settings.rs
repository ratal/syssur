use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum SettingsTab {
    #[default]
    General,
    Editor,
    AiAssistant,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(crate) struct EditorSettings {
    pub(crate) syntax_highlighting: bool,
    pub(crate) linter_enabled: bool,
    pub(crate) show_line_numbers: bool,
    pub(crate) sticky_scroll: bool,
    pub(crate) auto_indent: bool,
    pub(crate) autocomplete_enabled: bool,
    pub(crate) autocomplete_auto_trigger: bool,
    pub(crate) autocomplete_include_stdlib: bool,
}

impl Default for EditorSettings {
    fn default() -> Self {
        Self {
            syntax_highlighting: true,
            linter_enabled: true,
            show_line_numbers: true,
            sticky_scroll: true,
            auto_indent: true,
            autocomplete_enabled: true,
            autocomplete_auto_trigger: true,
            autocomplete_include_stdlib: true,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct AppSettings {
    pub(crate) ui_scale: f32,
    pub(crate) base_font_size: f32,
    pub(crate) auto_hidpi: bool,
    pub(crate) theme: ThemeMode,
    pub(crate) last_applied_theme: Option<ThemeMode>,
    pub(crate) fonts_initialized: bool,
    pub(crate) locale_pref: LocalePreference,
    pub(crate) locale: Locale,
    pub(crate) editor: EditorSettings,
    pub(crate) settings_open: bool,
    pub(crate) settings_tab: SettingsTab,
    pub(crate) initialized_dpi: bool,
    pub(crate) last_applied_scale: f32,
    pub(crate) last_applied_font: f32,
    pub(crate) recent_workspaces: Vec<RecentWorkspaceEntry>,
    pub(crate) persistence_error: Option<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            ui_scale: 1.15,
            base_font_size: 14.5,
            auto_hidpi: true,
            theme: ThemeMode::Dark,
            last_applied_theme: None,
            fonts_initialized: false,
            locale_pref: LocalePreference::Auto,
            locale: Locale::En,
            editor: EditorSettings::default(),
            settings_open: false,
            settings_tab: SettingsTab::General,
            initialized_dpi: false,
            last_applied_scale: 0.0,
            last_applied_font: 0.0,
            recent_workspaces: Vec::new(),
            persistence_error: None,
        }
    }
}

impl AppSettings {
    pub(crate) fn load_initial() -> Self {
        let (p, load_error) = load_app_settings();
        Self {
            ui_scale: p.ui_scale,
            base_font_size: p.base_font_size,
            auto_hidpi: p.auto_hidpi,
            theme: p.theme,
            locale: p.locale_pref.resolve(),
            locale_pref: p.locale_pref,
            editor: p.editor,
            recent_workspaces: p.recent_workspaces,
            persistence_error: load_error.map(|e| e.to_string()),
            ..Self::default()
        }
    }

    pub(crate) fn to_persisted(&self) -> PersistedAppSettings {
        PersistedAppSettings {
            schema_version: 1,
            ui_scale: self.ui_scale,
            base_font_size: self.base_font_size,
            auto_hidpi: self.auto_hidpi,
            theme: self.theme,
            locale_pref: self.locale_pref,
            editor: self.editor.clone(),
            recent_workspaces: self.recent_workspaces.clone(),
        }
    }

    pub(crate) fn save(&mut self) {
        self.persistence_error = save_app_settings(&self.to_persisted())
            .err()
            .map(|e| e.to_string());
    }

    pub(crate) fn record_recent_workspace(&mut self, entry: RecentWorkspaceEntry) {
        record_recent_entry(&mut self.recent_workspaces, entry);
        self.save();
    }

    pub(crate) fn effective_zoom(&self, native_ppp: f32) -> f32 {
        let hidpi_boost = if self.auto_hidpi && native_ppp >= 1.5 {
            1.1
        } else {
            1.0
        };
        (self.ui_scale * hidpi_boost).clamp(0.75, 2.75)
    }
}
