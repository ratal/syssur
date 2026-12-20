use crate::app::{sync::ConnStatus, AppSettings, SettingsTab, SyssurApp};
use crate::i18n::{
    detect_system_locale, save_locale_preference, tr, tr_args, FluentValue, Locale,
    LocalePreference, TextKey,
};
use crate::io::{IoModalKind, ProjectPreset};
use crate::ui::dock::CenterTab;
use crate::ui::icons::{icon_button, paint_icon, rail_button, UiIcon};
use crate::ui::inspector::{show_inspector_panel, InspectorAction, InspectorContext, InspectorTab};
use crate::ui::theme::{paint_modal_backdrop, save_theme_mode, ThemeMode, ThemePalette};
use egui::{Color32, RichText, TextEdit, Ui};
use syssur_cmd::{SplitPackageOptions, SyssurCommand};
use syssur_collab::SyncMessage;
use syssur_lang::SysmlEngine;
use syssur_model::DiagnosticSeverity;

mod activity_bar;
mod dialogs;
mod settings;
mod status_bar;
mod top_bar;
