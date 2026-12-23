mod actions;
mod commands;
mod frame;
mod host;
pub(crate) mod live_sync;
mod project;
mod reparse;
mod selection;
mod settings;
pub(crate) mod settings_store;
mod shell;
mod state;
pub(crate) mod sync;
#[cfg(test)]
mod tests;
mod view_tabs;

pub(crate) use settings::{AppSettings, EditorSettings, SettingsTab};
pub use state::SyssurApp;
pub(crate) use state::{
    ExplorerClipboard, ExplorerClipboardMode, RenameDialog, SplitPackageDialog,
};
pub(crate) use view_tabs::{TabPreviewBanner, ViewTabState};

use self::settings_store::{
    load_app_settings, record_recent_entry, save_app_settings, PersistedAppSettings,
};
pub(crate) use self::settings_store::{RecentWorkspaceEntry, RecentWorkspaceKind};
use self::sync::{ConnStatus, WsClient};
use crate::canvas::{DiagramCanvas, NodeMeta};
use crate::catalog::SysmlCatalogItem;
use crate::i18n::{tr_args, Locale, LocalePreference};
use crate::io::{show_io_modal, IoAction, IoModalState, ProjectPreset, SaveTarget};
use crate::ui::alm::{show_alm_modal, AlmModalState, AlmUiAction};
use crate::ui::command_palette::{
    show_command_palette, CommandPaletteState, PaletteCommand, PaletteOutcome,
};
use crate::ui::docgen::{show_docgen_modal, DocGenModalContext, DocGenModalState};
use crate::ui::dock::{CenterTab, CenterTabViewer};
use crate::ui::explorer::ExplorerTab;
use crate::ui::governance::{show_governance_modal, GovernanceModalState};
use crate::ui::inspector::{InspectorDraft, InspectorTab, SelectedTarget};
use crate::ui::migrate::{show_migrate_modal, MigrateModalState, MigrateUiAction};
use crate::ui::theme::{dock_style, paint_modal_backdrop, save_theme_mode, ThemeMode};
use crate::views::{
    analytics::AnalyticsViewState, browser::BrowserViewState, default_direction_for_view,
    flow::FlowViewState, geometry::GeometryViewState, grid::GridViewState,
    heatmap::HeatmapViewState, TabViewMode, ViewScope,
};
use egui::Ui;
use egui_dock::{DockArea, DockState};
use std::collections::BTreeMap;
use std::sync::Arc;
use syssur_cmd::{CommandHistory, FileTextDelta, HistoryEntry};
use syssur_collab::ProjectCollab;
use syssur_lang::LibrarySymbol;
use syssur_layout::{
    compute_layout_with_full_overrides, LayoutDirection, LayoutInput, LayoutOutput,
    LayoutOverrides, Point2, PortPlacement,
};
use syssur_model::{DefinitionGraph, ElementId, ViewKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WireMode {
    Connect,
    Interface,
}
