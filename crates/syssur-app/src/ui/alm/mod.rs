use crate::i18n::{tr, Locale, TextKey};
use crate::ui::theme::{paint_modal_backdrop, ThemeMode, ThemePalette};
#[cfg(target_arch = "wasm32")]
use crate::ui::verification::derive_verify_http_url;
use egui::{Align2, CornerRadius, Order, RichText, ScrollArea, Stroke, TextEdit, Ui};
#[cfg(target_arch = "wasm32")]
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::mpsc;
#[cfg(not(target_arch = "wasm32"))]
use syssur_alm::{
    begin_pkce_loopback_session, build_connector, execute_sync, finish_pkce_loopback_session,
};
use syssur_alm::{
    compute_sync_plan, export_reqif_bytes, extract_local_alm_records, parse_reqif_bytes,
    plan_sysml_edits, AlmAuthConfig, AlmConnectionProfile, AlmCredentials, AlmFieldInfo,
    AlmItemKind, AlmProviderKind, AlmSecretStore, AlmTrackerInfo, AlmWorkspaceConfig,
    AppliedItemUpdate, ConflictResolution, SyncActionKind, SyncDirection, SyncExecutionReport,
    SyncPlan, TrackerMapping,
};
use syssur_cmd::TextEdit as CmdTextEdit;
use syssur_model::DefinitionGraph;

mod connection_tab;
mod preview_tab;
mod reqif;
mod state;
#[cfg(target_arch = "wasm32")]
mod wasm_bridge;

use self::connection_tab::render_connection_tab;
use self::preview_tab::render_preview_tab;
#[cfg(target_arch = "wasm32")]
pub(crate) use self::reqif::import_reqif_bytes_to_action;
use self::reqif::run_reqif_export_ui;
#[cfg(not(target_arch = "wasm32"))]
use self::reqif::run_reqif_import_native;
#[cfg(target_arch = "wasm32")]
use self::state::AlmAsyncResult;
pub(crate) use self::state::{AlmModalState, AlmModalTab, AlmUiAction};
#[cfg(target_arch = "wasm32")]
use self::wasm_bridge::wasm_vscode_alm;

pub(crate) struct AlmModalContext<'a> {
    pub files: &'a BTreeMap<String, String>,
    pub graph: &'a DefinitionGraph,
    pub ws_url: &'a str,
    pub workspace_dir: Option<&'a std::path::Path>,
    pub locale: Locale,
    pub theme: ThemeMode,
}

pub(crate) fn show_alm_modal(
    ctx: &egui::Context,
    state: &mut AlmModalState,
    modal_ctx: &AlmModalContext<'_>,
) -> Option<AlmUiAction> {
    let AlmModalContext { locale, theme, .. } = *modal_ctx;
    if !state.open {
        return None;
    }
    state.ensure_active_slots();
    paint_modal_backdrop(ctx, theme);
    let palette = ThemePalette::for_mode(theme);

    let mut action: Option<AlmUiAction> = None;
    let mut open_flag = state.open;

    egui::Window::new(tr(locale, TextKey::AlmSync))
        .open(&mut open_flag)
        .collapsible(false)
        .resizable(true)
        .default_size([720.0, 520.0])
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .order(Order::Foreground)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(
                    &mut state.tab,
                    AlmModalTab::Connection,
                    tr(locale, TextKey::AlmTabConnection),
                );
                ui.selectable_value(
                    &mut state.tab,
                    AlmModalTab::Preview,
                    tr(locale, TextKey::AlmTabPreview),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if state.busy {
                        ui.spinner();
                    }
                });
            });
            ui.separator();

            if let Some(ref err) = state.error_msg {
                ui.label(RichText::new(err).small().color(palette.danger));
            } else if let Some(ref msg) = state.status_msg {
                ui.label(RichText::new(msg).small().color(palette.success));
            }

            match state.tab {
                AlmModalTab::Connection => {
                    action = render_connection_tab(ctx, ui, state, modal_ctx, &palette);
                }
                AlmModalTab::Preview => {
                    render_preview_tab(ctx, ui, state, modal_ctx, &palette);
                }
            }
        });

    state.open = open_flag;
    #[cfg(target_arch = "wasm32")]
    if action.is_none() {
        if let Some((filename, bytes)) = state.pending_reqif_upload.take() {
            let mapping = state.config.connections[state.selected_conn].trackers
                [state.selected_tracker]
                .clone();
            match import_reqif_bytes_to_action(
                &bytes,
                &filename,
                modal_ctx.files,
                modal_ctx.graph,
                &mapping,
            ) {
                Ok(act) => action = Some(act),
                Err(e) => state.error_msg = Some(e),
            }
        }
    }
    action
}
