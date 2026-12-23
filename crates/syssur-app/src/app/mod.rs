mod actions;
mod commands;
pub(crate) mod live_sync;
mod project;
mod selection;
pub(crate) mod settings_store;
pub(crate) mod sync;
#[cfg(test)]
mod tests;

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
        }
    }
}

impl AppSettings {
    pub(crate) fn load_initial() -> Self {
        let p = load_app_settings();
        Self {
            ui_scale: p.ui_scale,
            base_font_size: p.base_font_size,
            auto_hidpi: p.auto_hidpi,
            theme: p.theme,
            locale: p.locale_pref.resolve(),
            locale_pref: p.locale_pref,
            editor: p.editor,
            recent_workspaces: p.recent_workspaces,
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

    pub(crate) fn save(&self) {
        save_app_settings(&self.to_persisted());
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExplorerClipboardMode {
    Cut,
    Copy,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ExplorerClipboard {
    pub(crate) element_id: ElementId,
    pub(crate) mode: ExplorerClipboardMode,
}

#[derive(Clone, Debug)]
pub(crate) struct RenameDialog {
    pub(crate) old_name: String,
    pub(crate) file: String,
    pub(crate) new_name: String,
}

#[derive(Clone, Debug)]
pub(crate) struct SplitPackageDialog {
    pub(crate) package_id: ElementId,
    pub(crate) package_name: String,
    pub(crate) source_file: String,
    pub(crate) is_subpackage: bool,
    pub(crate) new_filename: String,
    pub(crate) add_import_in_parent: bool,
    pub(crate) preserve_parent_imports: bool,
    pub(crate) switch_to_new_file: bool,
    pub(crate) save_to_disk_now: bool,
    pub(crate) custom_disk_path: Option<std::path::PathBuf>,
    pub(crate) error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TabPreviewBanner {
    DraftPreview,
    PartialPreview,
    FrozenLastValid,
}

pub(crate) struct ViewTabState {
    pub(crate) title: String,
    pub(crate) scope: ViewScope,
    pub(crate) view_kind: ViewKind,
    pub(crate) view_mode: TabViewMode,
    pub(crate) direction: LayoutDirection,
    pub(crate) palette_open: bool,
    pub(crate) palette_search: String,
    pub(crate) active_tool: Option<&'static SysmlCatalogItem>,
    pub(crate) base_input: LayoutInput,
    pub(crate) node_positions: BTreeMap<String, Point2>,
    pub(crate) node_size_overrides: BTreeMap<String, (f32, f32)>,
    pub(crate) port_overrides: BTreeMap<(String, String), PortPlacement>,
    pub(crate) edge_overrides: BTreeMap<String, Vec<Point2>>,
    pub(crate) edge_anchor_overrides: BTreeMap<String, syssur_layout::EdgeAnchorOverride>,
    pub(crate) saved_aspect_ratio: Option<f32>,
    pub(crate) saved_layout_snapshot: Option<String>,
    pub(crate) source_layout_raw: Option<String>,
    pub(crate) layout: LayoutOutput,
    pub(crate) node_meta: BTreeMap<String, NodeMeta>,
    pub(crate) canvas: DiagramCanvas,
    pub(crate) layout_dirty: bool,
    pub(crate) needs_fit: bool,
    pub(crate) startup_autolayout_pending: bool,
    pub(crate) startup_stable_frames: u8,
    pub(crate) last_fit_viewport: egui::Vec2,
    pub(crate) browser_state: BrowserViewState,
    pub(crate) grid_state: GridViewState,
    pub(crate) geometry_state: GeometryViewState,
    pub(crate) heatmap_state: HeatmapViewState,
    pub(crate) flow_state: FlowViewState,
    pub(crate) analytics_state: AnalyticsViewState,
    pub(crate) render_as_textual: bool,
    pub(crate) preview_banner: Option<TabPreviewBanner>,
    pub(crate) last_valid_anchor: Option<live_sync::ElementIdentity>,
}

impl ViewTabState {
    fn new(title: String, scope: ViewScope, view_kind: ViewKind) -> Self {
        let view_mode = TabViewMode::from_view_kind(view_kind);
        let direction = default_direction_for_view(view_kind);
        Self {
            title,
            scope,
            view_kind,
            view_mode,
            direction,
            palette_open: false,
            palette_search: String::new(),
            active_tool: None,
            base_input: LayoutInput::default(),
            node_positions: BTreeMap::new(),
            node_size_overrides: BTreeMap::new(),
            port_overrides: BTreeMap::new(),
            edge_overrides: BTreeMap::new(),
            edge_anchor_overrides: BTreeMap::new(),
            saved_aspect_ratio: None,
            saved_layout_snapshot: None,
            source_layout_raw: None,
            layout: LayoutOutput::default(),
            node_meta: BTreeMap::new(),
            canvas: DiagramCanvas::default(),
            layout_dirty: false,
            needs_fit: true,
            startup_autolayout_pending: true,
            startup_stable_frames: 0,
            last_fit_viewport: egui::Vec2::ZERO,
            browser_state: BrowserViewState::default(),
            grid_state: GridViewState::default(),
            geometry_state: GeometryViewState::default(),
            heatmap_state: HeatmapViewState::default(),
            flow_state: FlowViewState::default(),
            analytics_state: AnalyticsViewState::default(),
            render_as_textual: false,
            preview_banner: None,
            last_valid_anchor: None,
        }
    }

    pub(crate) fn set_view_mode(&mut self, mode: TabViewMode) {
        self.view_mode = mode;
        self.view_kind = mode.to_view_kind();
        self.direction = mode.default_direction();
        self.render_as_textual = false;
    }

    pub(crate) fn effective_aspect_ratio(&self) -> f32 {
        self.saved_aspect_ratio.unwrap_or_else(|| {
            if self.last_fit_viewport.x > 64.0 && self.last_fit_viewport.y > 64.0 {
                (self.last_fit_viewport.x / self.last_fit_viewport.y).clamp(0.75, 2.5)
            } else {
                1.5
            }
        })
    }

    pub(crate) fn current_layout_overrides(&self) -> LayoutOverrides {
        LayoutOverrides {
            direction: Some(self.direction),
            aspect_ratio: Some(self.effective_aspect_ratio()),
            node_positions: self.node_positions.clone(),
            node_sizes: self.node_size_overrides.clone(),
            port_overrides: self.port_overrides.clone(),
            edge_waypoints: self.edge_overrides.clone(),
            edge_anchors: self.edge_anchor_overrides.clone(),
        }
    }

    pub(crate) fn has_unsaved_layout_changes(&self) -> bool {
        let default_dir = default_direction_for_view(self.view_kind);
        self.current_layout_overrides().to_dsl(default_dir) != self.saved_layout_snapshot
    }

    pub(crate) fn hydrate_from_saved_layout(&mut self, raw_dsl: Option<&str>) {
        self.source_layout_raw = raw_dsl.map(str::to_string);
        self.node_positions.clear();
        self.node_size_overrides.clear();
        self.port_overrides.clear();
        self.edge_overrides.clear();
        self.edge_anchor_overrides.clear();
        self.saved_aspect_ratio = None;
        self.direction = default_direction_for_view(self.view_kind);
        if let Some(raw) = raw_dsl.map(str::trim).filter(|s| !s.is_empty()) {
            if let Ok(ov) = LayoutOverrides::parse_dsl(raw) {
                if let Some(dir) = ov.direction {
                    self.direction = dir;
                }
                self.saved_aspect_ratio = ov.aspect_ratio;
                self.node_positions = ov.node_positions;
                self.node_size_overrides = ov.node_sizes;
                self.port_overrides = ov.port_overrides;
                self.edge_overrides = ov.edge_waypoints;
                self.edge_anchor_overrides = ov.edge_anchors;
                self.startup_autolayout_pending = false;
            }
        }
        let default_dir = default_direction_for_view(self.view_kind);
        self.saved_layout_snapshot = self.current_layout_overrides().to_dsl(default_dir);
    }

    pub(crate) fn recompute_layout_only(&mut self) {
        if self.saved_aspect_ratio.is_none()
            && self.last_fit_viewport.x > 64.0
            && self.last_fit_viewport.y > 64.0
        {
            self.base_input.target_aspect_ratio =
                (self.last_fit_viewport.x / self.last_fit_viewport.y).clamp(0.75, 2.5);
        }
        let overrides = self.current_layout_overrides();
        self.layout = compute_layout_with_full_overrides(&self.base_input, &overrides);
        self.layout_dirty = false;
        self.canvas.rebuild_spatial_index(&self.layout);
    }

    pub(crate) fn apply_fast_node_move(&mut self, deltas: &[(String, f32, f32)]) {
        let mut delta_by_key: BTreeMap<&str, (f32, f32)> = BTreeMap::new();
        for &(ref key, dx, dy) in deltas {
            if let Some(node) = self.layout.nodes.get_mut(key) {
                node.rect.x += dx;
                node.rect.y += dy;
                self.node_positions.insert(
                    key.clone(),
                    Point2 {
                        x: node.rect.x,
                        y: node.rect.y,
                    },
                );
                for port in &mut node.ports {
                    port.anchor.x += dx;
                    port.anchor.y += dy;
                }
            } else {
                let entry = self
                    .node_positions
                    .entry(key.clone())
                    .or_insert(Point2 { x: 0.0, y: 0.0 });
                entry.x += dx;
                entry.y += dy;
            }
            delta_by_key.insert(key.as_str(), (dx, dy));
        }

        let edge_endpoints: BTreeMap<&str, (String, String)> = self
            .base_input
            .edges
            .iter()
            .map(|e| {
                (
                    e.id.as_str(),
                    (e.source_node.canonical_key(), e.target_node.canonical_key()),
                )
            })
            .collect();

        for edge in &mut self.layout.edges {
            if edge.waypoints.len() < 2 {
                continue;
            }
            let Some((src_key, dst_key)) = edge_endpoints.get(edge.id.as_str()) else {
                continue;
            };
            let src_delta = delta_by_key.get(src_key.as_str()).copied();
            let dst_delta = delta_by_key.get(dst_key.as_str()).copied();
            match (src_delta, dst_delta) {
                (None, None) => {}
                (Some((sdx, sdy)), Some((ddx, ddy)))
                    if (sdx - ddx).abs() < 1e-3 && (sdy - ddy).abs() < 1e-3 =>
                {
                    for wp in &mut edge.waypoints {
                        wp.x += sdx;
                        wp.y += sdy;
                    }
                    if let Some(ov_wps) = self.edge_overrides.get_mut(&edge.canonical_key) {
                        for wp in ov_wps {
                            wp.x += sdx;
                            wp.y += sdy;
                        }
                    }
                }
                (Some((dx, dy)), None) => {
                    shift_orthogonal_endpoint(&mut edge.waypoints, true, dx, dy);
                }
                (None, Some((dx, dy))) => {
                    shift_orthogonal_endpoint(&mut edge.waypoints, false, dx, dy);
                }
                (Some((sdx, sdy)), Some((ddx, ddy))) => {
                    shift_orthogonal_endpoint(&mut edge.waypoints, true, sdx, sdy);
                    shift_orthogonal_endpoint(&mut edge.waypoints, false, ddx, ddy);
                }
            }
        }
        self.canvas.rebuild_spatial_index(&self.layout);
    }
}

fn simplify_collinear_waypoints(w: &mut Vec<Point2>) {
    let mut deduped: Vec<Point2> = Vec::with_capacity(w.len());
    for &pt in w.iter() {
        if deduped
            .last()
            .is_some_and(|prev| (prev.x - pt.x).abs() < 1e-2 && (prev.y - pt.y).abs() < 1e-2)
        {
            continue;
        }
        deduped.push(pt);
    }
    if deduped.len() <= 2 {
        *w = deduped;
        return;
    }
    let mut out: Vec<Point2> = Vec::with_capacity(deduped.len());
    for pt in deduped {
        while out.len() >= 2 {
            let a = out[out.len() - 2];
            let b = out[out.len() - 1];
            let collinear_x = (a.x - b.x).abs() < 1e-2 && (b.x - pt.x).abs() < 1e-2;
            let collinear_y = (a.y - b.y).abs() < 1e-2 && (b.y - pt.y).abs() < 1e-2;
            if collinear_x || collinear_y {
                out.pop();
            } else {
                break;
            }
        }
        out.push(pt);
    }
    *w = out;
}

fn shift_orthogonal_endpoint(waypoints: &mut Vec<Point2>, is_start: bool, dx: f32, dy: f32) {
    if !is_start {
        waypoints.reverse();
    }
    simplify_collinear_waypoints(waypoints);
    let n = waypoints.len();
    if n >= 2 {
        let seg0_horiz =
            (waypoints[0].y - waypoints[1].y).abs() <= (waypoints[0].x - waypoints[1].x).abs();
        if n == 2 {
            waypoints[0].x += dx;
            waypoints[0].y += dy;
            if (waypoints[0].x - waypoints[1].x).abs() > 0.5
                && (waypoints[0].y - waypoints[1].y).abs() > 0.5
            {
                let p0 = waypoints[0];
                let p1 = waypoints[1];
                if seg0_horiz {
                    let mid_x = (p0.x + p1.x) * 0.5;
                    *waypoints = vec![
                        p0,
                        Point2 { x: mid_x, y: p0.y },
                        Point2 { x: mid_x, y: p1.y },
                        p1,
                    ];
                } else {
                    let mid_y = (p0.y + p1.y) * 0.5;
                    *waypoints = vec![
                        p0,
                        Point2 { x: p0.x, y: mid_y },
                        Point2 { x: p1.x, y: mid_y },
                        p1,
                    ];
                }
            }
        } else if n == 3 {
            waypoints[0].x += dx;
            waypoints[0].y += dy;
            if seg0_horiz {
                waypoints[1].y += dy;
            } else {
                waypoints[1].x += dx;
            }
        } else {
            waypoints[0].x += dx;
            waypoints[0].y += dy;
            waypoints[1].x += dx;
            waypoints[1].y += dy;
            if seg0_horiz {
                waypoints[2].x += dx;
            } else {
                waypoints[2].y += dy;
            }
        }
    }
    if !is_start {
        waypoints.reverse();
    }
}

pub(crate) struct ExplorerUiState {
    pub(crate) open: bool,
    pub(crate) tab: ExplorerTab,
    pub(crate) filter: String,
    pub(crate) search: String,
    pub(crate) tree_open_override: Option<bool>,
    pub(crate) tree_node_open: Option<(ElementId, bool)>,
    pub(crate) tree_reveal_target: Option<ElementId>,
    pub(crate) tree_scroll_target: Option<ElementId>,
    pub(crate) tree_focused_id: Option<ElementId>,
    pub(crate) tree_pending_focus: Option<ElementId>,
    pub(crate) tree_focus_root: Option<ElementId>,
    pub(crate) clipboard: Option<ExplorerClipboard>,
    pub(crate) lib_browser_search: String,
    pub(crate) cached_lib_symbols: BTreeMap<String, Vec<LibrarySymbol>>,
}

pub(crate) struct InspectorUiState {
    pub(crate) open: bool,
    pub(crate) tab: InspectorTab,
    pub(crate) selected_target: SelectedTarget,
    pub(crate) draft: InspectorDraft,
}

pub(crate) struct CollabClientState {
    pub(crate) ws_url: String,
    pub(crate) ws_client: Option<WsClient>,
    pub(crate) conn_status: ConnStatus,
    pub(crate) auto_reconnect: bool,
    pub(crate) last_reconnect_attempt: f64,
    pub(crate) local_user_id: String,
    pub(crate) local_display_name: String,
    pub(crate) local_user_color: [u8; 3],
    pub(crate) presence_last_seen: BTreeMap<String, f64>,
    pub(crate) last_presence_sent: f64,
    pub(crate) last_sent_presence: Option<syssur_collab::UserPresence>,
}

#[derive(Default)]
pub(crate) struct ModalRegistry {
    pub(crate) io: IoModalState,
    pub(crate) alm: AlmModalState,
    pub(crate) migrate: MigrateModalState,
    pub(crate) docgen: DocGenModalState,
    pub(crate) governance: GovernanceModalState,
    pub(crate) rename_dialog: Option<RenameDialog>,
    pub(crate) split_package_dialog: Option<SplitPackageDialog>,
}

#[derive(Default)]
pub(crate) struct DomainViewStates {
    pub(crate) verification: crate::ui::verification::VerificationPanelState,
    pub(crate) hara: crate::ui::hara::HaraViewState,
    pub(crate) tara: crate::ui::tara::TaraViewState,
    pub(crate) traceability: crate::ui::traceability::TraceabilityViewState,
    pub(crate) variability: crate::ui::variability::VariabilityViewState,
    pub(crate) simulation: crate::ui::simulation::SimulationViewState,
    pub(crate) trade_studies: crate::ui::trade_studies::TradeStudiesViewState,
}

pub struct SyssurApp {
    pub(crate) project_name: String,
    pub(crate) collab: ProjectCollab,
    pub(crate) active_file: String,
    pub(crate) active_root: ElementId,
    pub(crate) wire_mode: WireMode,
    pub(crate) graph: DefinitionGraph,
    pub(crate) external_libraries: BTreeMap<String, String>,
    pub(crate) explorer: ExplorerUiState,
    pub(crate) inspector: InspectorUiState,
    pub(crate) view_tabs: BTreeMap<usize, ViewTabState>,
    pub(crate) next_tab_id: usize,
    pub(crate) active_view_tab: Option<usize>,
    pub(crate) view_selector: crate::ui::view_selector::ViewSelectorUiState,
    pub(crate) center_dock: DockState<CenterTab>,
    pub(crate) history: CommandHistory,
    pub(crate) command_palette: CommandPaletteState,
    pub(crate) responsive_layout_applied: bool,
    pub(crate) net: CollabClientState,
    pub(crate) settings: AppSettings,
    pub(crate) modals: ModalRegistry,
    pub(crate) panels: DomainViewStates,
    pub(crate) save_target: Option<SaveTarget>,
    pub(crate) has_unsaved_changes: bool,
    pub(crate) llm: crate::llm::LlmAssistantState,
    pub(crate) cjk_fonts: crate::i18n::CjkFontManager,
    #[cfg(target_arch = "wasm32")]
    pub(crate) pending_dropped_files: std::rc::Rc<std::cell::RefCell<Vec<(String, String)>>>,
    pub(crate) pending_initial_preset: Option<ProjectPreset>,
    pub(crate) pending_editor_reparse_at: Option<f64>,
    pub(crate) pending_rename_hint: Option<live_sync::ExplicitRenameHint>,
    pub(crate) last_preview_mode: syssur_lang::LivePreviewMode,
    pub(crate) vscode_extension_version: Option<String>,
    pub(crate) status_line: String,
}

fn default_local_identity() -> (String, String, [u8; 3]) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    #[cfg(not(target_arch = "wasm32"))]
    let (user_id, display_name) = {
        let name = std::env::var("USER")
            .or_else(|_| std::env::var("USERNAME"))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Desktop User".to_string());
        (format!("{name}-{}-{seq}", std::process::id()), name)
    };
    #[cfg(target_arch = "wasm32")]
    let (user_id, display_name) = (format!("web-{seq}"), format!("Web User {seq}"));

    let color = syssur_collab::color_for_user_id(&user_id);
    (user_id, display_name, color)
}

impl SyssurApp {
    fn new_shell() -> Self {
        let (local_user_id, local_display_name, local_user_color) = default_local_identity();
        Self {
            project_name: "rover-system".to_string(),
            collab: ProjectCollab::default(),
            active_file: "vehicle.sysml".to_string(),
            active_root: ElementId::new("RoverSystem::Rover"),
            wire_mode: WireMode::Connect,
            graph: DefinitionGraph::default(),
            external_libraries: BTreeMap::new(),
            explorer: ExplorerUiState {
                open: true,
                tab: ExplorerTab::Model,
                filter: String::new(),
                search: String::new(),
                tree_open_override: None,
                tree_node_open: None,
                tree_reveal_target: None,
                tree_scroll_target: None,
                tree_focused_id: None,
                tree_pending_focus: None,
                tree_focus_root: None,
                clipboard: None,
                lib_browser_search: String::new(),
                cached_lib_symbols: BTreeMap::new(),
            },
            inspector: InspectorUiState {
                open: true,
                tab: InspectorTab::Details,
                selected_target: SelectedTarget::None,
                draft: InspectorDraft::default(),
            },
            view_tabs: BTreeMap::new(),
            next_tab_id: 1,
            active_view_tab: None,
            view_selector: crate::ui::view_selector::ViewSelectorUiState::default(),
            center_dock: DockState::new(vec![CenterTab::Traceability]),
            history: CommandHistory::default(),
            command_palette: CommandPaletteState::default(),
            responsive_layout_applied: false,
            net: CollabClientState {
                ws_url: "ws://127.0.0.1:8090/ws/projects/rover-system".to_string(),
                ws_client: None,
                conn_status: ConnStatus::Offline,
                auto_reconnect: false,
                last_reconnect_attempt: 0.0,
                local_user_id,
                local_display_name,
                local_user_color,
                presence_last_seen: BTreeMap::new(),
                last_presence_sent: -100.0,
                last_sent_presence: None,
            },
            settings: AppSettings::load_initial(),
            modals: ModalRegistry::default(),
            panels: DomainViewStates::default(),
            save_target: None,
            has_unsaved_changes: false,
            llm: crate::llm::LlmAssistantState::load(),
            cjk_fonts: crate::i18n::CjkFontManager::default(),
            #[cfg(target_arch = "wasm32")]
            pending_dropped_files: std::rc::Rc::new(std::cell::RefCell::new(Vec::new())),
            pending_initial_preset: None,
            pending_editor_reparse_at: None,
            pending_rename_hint: None,
            last_preview_mode: syssur_lang::LivePreviewMode::Exact,
            vscode_extension_version: None,
            status_line: "Offline mode (local Loro CRDT)".to_string(),
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn new_web() -> Self {
        let mut app = Self::new_shell();
        if !crate::vscode::is_vscode_host() {
            app.pending_initial_preset = Some(ProjectPreset::RoverSystem);
        }
        app.status_line = "Initializing OMG SysML v2 Standard Library…".to_string();
        app
    }
}

impl Default for SyssurApp {
    fn default() -> Self {
        let mut app = Self::new_shell();
        app.load_preset(ProjectPreset::RoverSystem);
        app
    }
}

impl SyssurApp {
    pub(crate) fn scene_for_tab(&self, tab_id: usize) -> Option<syssur_export::DiagramScene> {
        let tab = self.view_tabs.get(&tab_id)?;
        if tab.render_as_textual || !tab.view_mode.is_diagram_canvas() {
            return None;
        }
        Some(syssur_export::DiagramScene {
            title: tab.title.clone(),
            view_kind: tab.view_kind,
            direction: tab.direction,
            input: tab.base_input.clone(),
            layout: tab.layout.clone(),
            meta: tab.node_meta.clone(),
        })
    }

    pub(crate) fn active_diagram_scene(&self) -> Option<syssur_export::DiagramScene> {
        self.active_view_tab.and_then(|id| self.scene_for_tab(id))
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        #[cfg(target_arch = "wasm32")]
        {
            let ready = {
                let mut q = self.pending_dropped_files.borrow_mut();
                std::mem::take(&mut *q)
            };
            if !ready.is_empty() {
                let count = ready.len();
                self.open_imported_files_with_target(ready, false, None);
                self.status_line = tr_args(
                    self.settings.locale,
                    "status-imported-files",
                    &[("count", count.into())],
                );
            }
        }

        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if dropped.is_empty() {
            return;
        }
        #[allow(unused_mut)]
        let mut imported = Vec::new();
        #[cfg(not(target_arch = "wasm32"))]
        let mut path_map = BTreeMap::new();
        for f in dropped {
            let path_ref = f.path();
            let name = path_ref
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("dropped.sysml")
                .to_string();
            let lower = name.to_ascii_lowercase();
            if !lower.ends_with(".sysml") && !lower.ends_with(".kerml") {
                continue;
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                let txt = f
                    .bytes()
                    .ok()
                    .and_then(|b| String::from_utf8(b).ok())
                    .or_else(|| std::fs::read_to_string(path_ref).ok());
                if let Some(txt) = txt {
                    if !path_ref.as_os_str().is_empty() {
                        path_map.insert(name.clone(), path_ref.to_path_buf());
                    }
                    imported.push((name, txt));
                }
            }
            #[cfg(target_arch = "wasm32")]
            {
                let pending = std::rc::Rc::clone(&self.pending_dropped_files);
                let ctx_clone = ctx.clone();
                let name_owned = name;
                wasm_bindgen_futures::spawn_local(async move {
                    if let Ok(bytes) = f.bytes_async().await {
                        if let Ok(txt) = String::from_utf8(bytes) {
                            pending.borrow_mut().push((name_owned, txt));
                            ctx_clone.request_repaint();
                        }
                    }
                });
            }
        }
        if !imported.is_empty() {
            let count = imported.len();
            #[cfg(not(target_arch = "wasm32"))]
            let target = (!path_map.is_empty()).then_some(SaveTarget::FileMap(path_map));
            #[cfg(target_arch = "wasm32")]
            let target = None;
            self.open_imported_files_with_target(imported, false, target);
            self.status_line = tr_args(
                self.settings.locale,
                "status-imported-files",
                &[("count", count.into())],
            );
        }
    }

    fn handle_palette_outcome(&mut self, outcome: PaletteOutcome, ctx: &egui::Context) {
        match outcome {
            PaletteOutcome::SelectElement(id) => {
                self.inspector.selected_target = SelectedTarget::Element(id);
                self.inspector.open = true;
                self.inspector.tab = InspectorTab::Details;
            }
            PaletteOutcome::OpenView(vid) => {
                self.open_or_focus_view(&vid);
            }
            PaletteOutcome::RunQuickCli(raw) => {
                self.run_quick_cli(&raw);
            }
            PaletteOutcome::RunCommand(cmd) => match cmd {
                PaletteCommand::Save => self.save_model(),
                PaletteCommand::AutoLayout => {
                    if let Some(tid) = self.active_view_tab {
                        if let Some(tab) = self.view_tabs.get_mut(&tid) {
                            tab.startup_autolayout_pending = false;
                            tab.node_positions.clear();
                            tab.node_size_overrides.clear();
                            tab.port_overrides.clear();
                            tab.edge_overrides.clear();
                            tab.edge_anchor_overrides.clear();
                            tab.saved_aspect_ratio = None;
                            tab.recompute_layout_only();
                            tab.needs_fit = true;
                        }
                    }
                }
                PaletteCommand::FitView => {
                    if let Some(tid) = self.active_view_tab {
                        if let Some(tab) = self.view_tabs.get_mut(&tid) {
                            tab.needs_fit = true;
                        }
                    }
                }
                PaletteCommand::ToggleTheme => {
                    self.settings.theme = self.settings.theme.toggle();
                    save_theme_mode(self.settings.theme);
                    self.settings.save();
                }
                PaletteCommand::ToggleExplorer => self.explorer.open = !self.explorer.open,
                PaletteCommand::ToggleInspector => self.inspector.open = !self.inspector.open,
                PaletteCommand::OpenVerification => self.focus_center_tab(CenterTab::Verification),
                PaletteCommand::OpenTraceability => self.focus_center_tab(CenterTab::Traceability),
                PaletteCommand::OpenHara => self.focus_center_tab(CenterTab::Hara),
                PaletteCommand::OpenTara => self.focus_center_tab(CenterTab::Tara),
                PaletteCommand::OpenVariability => self.focus_center_tab(CenterTab::Variability),
                PaletteCommand::OpenSimulation => self.focus_center_tab(CenterTab::Simulation),
                PaletteCommand::OpenTradeStudies => self.focus_center_tab(CenterTab::TradeStudies),
                PaletteCommand::OpenAi => {
                    self.inspector.open = true;
                    self.inspector.tab = InspectorTab::Ai;
                }
                PaletteCommand::OpenSettings => {
                    self.settings.settings_open = true;
                    if self.settings.settings_tab == SettingsTab::AiAssistant
                        && !self.llm.detection_started
                    {
                        self.trigger_llm_detection(ctx);
                    }
                }
                PaletteCommand::OpenAlm => {
                    self.modals.alm.open = true;
                }
                PaletteCommand::ImportSysmlV1 => {
                    self.modals.migrate.open = true;
                }
                PaletteCommand::OpenDocGen => {
                    self.modals
                        .docgen
                        .open_for_project(&self.project_name, self.settings.locale);
                }
                PaletteCommand::ToggleFocusMode => {
                    if let Some(tid) = self.active_view_tab {
                        if let Some(tab) = self.view_tabs.get_mut(&tid) {
                            tab.canvas.focus_mode = !tab.canvas.focus_mode;
                        }
                    }
                }
                PaletteCommand::TogglePortLabels => {
                    if let Some(tid) = self.active_view_tab {
                        if let Some(tab) = self.view_tabs.get_mut(&tid) {
                            tab.canvas.show_port_labels = !tab.canvas.show_port_labels;
                        }
                    }
                }
            },
        }
    }

    pub(crate) fn apply_alm_ui_action(&mut self, act: AlmUiAction) {
        match act {
            AlmUiAction::Status(msg) => {
                self.status_line = msg;
            }
            AlmUiAction::ApplyTextEdits { edits, summary } => {
                let mut by_file: BTreeMap<String, Vec<syssur_cmd::TextEdit>> = BTreeMap::new();
                for edit in edits {
                    by_file.entry(edit.file.clone()).or_default().push(edit);
                }
                let mut deltas = Vec::new();
                for (file, mut file_edits) in by_file {
                    let existed = self.collab.files.contains_key(&file);
                    let before = self
                        .collab
                        .files
                        .get(&file)
                        .map(|d| d.text())
                        .unwrap_or_default();
                    let mut after = before.clone();
                    file_edits.sort_by_key(|e| std::cmp::Reverse((e.start, e.end)));
                    for edit in file_edits {
                        let mut end = edit.end.min(after.len());
                        while end > 0 && !after.is_char_boundary(end) {
                            end -= 1;
                        }
                        let mut start = edit.start.min(end);
                        while start > 0 && !after.is_char_boundary(start) {
                            start -= 1;
                        }
                        after.replace_range(start..end, &edit.replacement);
                    }
                    if !existed || after != before {
                        deltas.push(if existed {
                            FileTextDelta::modified(file, before, after)
                        } else {
                            FileTextDelta::created(file, after)
                        });
                    }
                }
                if !deltas.is_empty() {
                    if let Some(entry) = HistoryEntry::from_deltas(summary.clone(), deltas.clone())
                    {
                        self.history.record(entry);
                    }
                    let updates: Vec<(&str, &str)> = deltas
                        .iter()
                        .map(|d| (d.file.as_str(), d.after.as_str()))
                        .collect();
                    self.apply_and_broadcast_texts(&updates);
                }
                self.status_line = summary;
            }
        }
    }

    pub(crate) fn apply_migrate_ui_action(&mut self, act: MigrateUiAction) {
        match act {
            MigrateUiAction::Status(msg) => {
                self.status_line = msg;
            }
            MigrateUiAction::ApplyNewWorkspace {
                files,
                project_name,
                summary,
            } => {
                self.open_imported_files_with_target(files, true, None);
                self.project_name = project_name;
                self.status_line = summary;
            }
            MigrateUiAction::ApplyExtendWorkspace { files, summary } => {
                let mut deltas = Vec::new();
                for (file, after) in files {
                    let existed = self.collab.files.contains_key(&file);
                    let before = self
                        .collab
                        .files
                        .get(&file)
                        .map(|d| d.text())
                        .unwrap_or_default();
                    if !existed {
                        deltas.push(FileTextDelta::created(file, after));
                    } else if after != before {
                        deltas.push(FileTextDelta::modified(file, before, after));
                    }
                }
                if !deltas.is_empty() {
                    if let Some(entry) = HistoryEntry::from_deltas(summary.clone(), deltas.clone())
                    {
                        self.history.record(entry);
                    }
                    let updates: Vec<(&str, &str)> = deltas
                        .iter()
                        .map(|d| (d.file.as_str(), d.after.as_str()))
                        .collect();
                    self.apply_and_broadcast_texts(&updates);
                }
                self.status_line = summary;
            }
        }
    }
}

impl eframe::App for SyssurApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if let Some(preset) = self.pending_initial_preset {
            if ctx.cumulative_frame_nr() >= 1 {
                self.pending_initial_preset = None;
                self.load_preset(preset);
            } else {
                ctx.request_repaint();
            }
        }
        self.apply_display_settings(&ctx);
        if !self.responsive_layout_applied {
            if cfg!(test) {
                self.responsive_layout_applied = true;
            } else if ctx.cumulative_frame_nr() >= 3 {
                self.responsive_layout_applied = true;
                let w = ctx.content_rect().width();
                if w > 100.0 && w < 960.0 {
                    self.inspector.open = false;
                }
            } else {
                ctx.request_repaint();
            }
        }
        self.handle_global_shortcuts(&ctx);
        self.handle_dropped_files(&ctx);

        let now = ui.input(|i| i.time);
        if let Some(due) = self.pending_editor_reparse_at {
            if now >= due {
                self.pending_editor_reparse_at = None;
                self.reparse_and_relayout();
            } else {
                let wait_ms = ((due - now) * 1000.0).clamp(16.0, 200.0) as u64;
                ctx.request_repaint_after(std::time::Duration::from_millis(wait_ms));
            }
        }
        crate::vscode::install_host_bridge(&ctx);
        self.poll_vscode_host(&ctx);
        self.poll_ws(now);
        self.poll_llm(&ctx);
        self.poll_server_verify();
        self.panels.simulation.tick_playback(&self.graph, now);
        if let Some(alm_act) = self.modals.alm.poll() {
            self.apply_alm_ui_action(alm_act);
        }
        self.cjk_fonts
            .poll_and_ensure(&ctx, self.settings.locale, self.settings.settings_open);
        if self.net.conn_status != ConnStatus::Offline
            || self.net.auto_reconnect
            || self.panels.simulation.playing
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        } else if self.llm.is_busy()
            || self.llm.detection_in_progress
            || self.llm.models_fetch_in_progress
            || self.panels.verification.server_verify_in_flight
            || self.modals.alm.busy
            || self.cjk_fonts.is_loading()
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }

        // Order: Top bar -> Status bar -> Activity Rail -> Explorer -> Inspector -> Central DockArea
        self.show_top_bar(ui);
        self.show_status_bar(ui);
        self.show_activity_rail(ui);
        self.show_left_explorer(ui);
        self.show_right_inspector(ui);

        self.show_settings_window(&ctx);
        self.show_rename_window(&ctx);
        self.show_split_package_window(&ctx);
        if self.modals.io.open {
            paint_modal_backdrop(&ctx, self.settings.theme);
            let texts = self.collab.snapshot_texts();
            let active_scene = self.active_diagram_scene();
            if let Some(io_act) = show_io_modal(
                &ctx,
                &mut self.modals.io,
                &crate::io::IoModalContext {
                    project_name: &self.project_name,
                    active_file: &self.active_file,
                    files: &texts,
                    external_libraries: &self.external_libraries,
                    active_scene: active_scene.as_ref(),
                    graph: &self.graph,
                    locale: self.settings.locale,
                },
            ) {
                match io_act {
                    IoAction::ImportFiles {
                        files,
                        replace_workspace,
                        save_target,
                    } => {
                        let count = files.len();
                        self.open_imported_files_with_target(files, replace_workspace, save_target);
                        self.status_line = tr_args(
                            self.settings.locale,
                            "status-imported-files",
                            &[("count", count.into())],
                        );
                    }
                    IoAction::MountLibraries { files } => {
                        let count = files.len();
                        self.mount_external_libraries(files);
                        self.status_line = format!("Mounted {count} external library file(s)");
                    }
                    IoAction::Status(msg) => {
                        self.status_line = msg;
                    }
                }
            }
        }
        if self.modals.alm.open {
            let workspace_dir = match &self.save_target {
                Some(SaveTarget::Folder(dir)) => Some(dir.as_path()),
                Some(SaveTarget::SingleFile { path, .. }) => path.parent(),
                _ => None,
            };
            self.modals.alm.maybe_load_workspace_config(workspace_dir);
            let texts = self.collab.snapshot_texts();
            if let Some(alm_act) = show_alm_modal(
                &ctx,
                &mut self.modals.alm,
                &crate::ui::alm::AlmModalContext {
                    files: &texts,
                    graph: &self.graph,
                    ws_url: &self.net.ws_url,
                    workspace_dir,
                    locale: self.settings.locale,
                    theme: self.settings.theme,
                },
            ) {
                self.apply_alm_ui_action(alm_act);
            }
        }
        if self.modals.migrate.open {
            let texts = self.collab.snapshot_texts();
            if let Some(mig_act) = show_migrate_modal(
                &ctx,
                &mut self.modals.migrate,
                &texts,
                self.settings.locale,
                self.settings.theme,
            ) {
                self.apply_migrate_ui_action(mig_act);
            }
        }
        if self.modals.docgen.open {
            let cjk_script = match self.modals.docgen.spec.locale {
                syssur_docgen::DocLocale::Ko => Some(crate::i18n::fonts::CjkScript::Korean),
                syssur_docgen::DocLocale::Ja => Some(crate::i18n::fonts::CjkScript::Japanese),
                syssur_docgen::DocLocale::ZhCn => {
                    Some(crate::i18n::fonts::CjkScript::SimplifiedChinese)
                }
                _ => None,
            };
            let cjk_font_arc =
                cjk_script.and_then(|s| self.cjk_fonts.cached_font_bytes_for_script(s));
            let dctx = DocGenModalContext {
                graph: &self.graph,
                project_name: &self.project_name,
                cjk_font_bytes: cjk_font_arc.as_deref().map(Vec::as_slice),
                locale: self.settings.locale,
                theme: self.settings.theme,
            };
            if let Some(status) = show_docgen_modal(&ctx, &mut self.modals.docgen, &dctx) {
                self.status_line = status;
            }
        }
        {
            let palette = crate::ui::theme::ThemePalette::for_mode(self.settings.theme);
            show_governance_modal(
                &ctx,
                &mut self.modals.governance,
                &self.net.ws_url,
                self.net.conn_status,
                &self.graph,
                self.settings.locale,
                &palette,
            );
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                let theme = self.settings.theme;
                let mut dock = std::mem::replace(&mut self.center_dock, DockState::new(vec![]));
                let mut viewer = CenterTabViewer { app: self };
                DockArea::new(&mut dock)
                    .style(dock_style(theme, ui.style().as_ref()))
                    .show_inside(ui, &mut viewer);
                self.center_dock = dock;
                if self.panels.hara.open_verification_requested {
                    self.panels.hara.open_verification_requested = false;
                    self.focus_center_tab(CenterTab::Verification);
                }
            });

        if let Some(outcome) = show_command_palette(
            &ctx,
            &mut self.command_palette,
            &self.graph,
            self.settings.locale,
            self.settings.theme,
        ) {
            self.handle_palette_outcome(outcome, &ctx);
        }
    }
}

impl SyssurApp {
    pub(crate) fn poll_vscode_host(&mut self, ctx: &egui::Context) {
        let msgs = crate::vscode::drain_host_messages();
        for msg in msgs {
            self.apply_vscode_host_message(msg, ctx);
        }
    }

    pub(crate) fn apply_vscode_host_message(
        &mut self,
        msg: crate::vscode::HostToAppMessage,
        ctx: &egui::Context,
    ) {
        match msg {
            crate::vscode::HostToAppMessage::Init {
                theme,
                workspace_name,
                files,
                active_file,
                copilot_models,
                extension_version,
            } => {
                self.vscode_extension_version = extension_version
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
                self.apply_vscode_theme(&theme, ctx);
                self.pending_initial_preset = None;
                self.apply_vscode_workspace_files(files, active_file, true, &workspace_name);
                if !copilot_models.is_empty() {
                    self.handle_vscode_lm_models(copilot_models, None);
                }
            }
            crate::vscode::HostToAppMessage::WorkspaceChanged { files, active_file } => {
                self.apply_vscode_workspace_files(files, active_file, false, "");
            }
            crate::vscode::HostToAppMessage::ThemeChanged { theme } => {
                self.apply_vscode_theme(&theme, ctx);
            }
            crate::vscode::HostToAppMessage::LmModels {
                request_id: _,
                models,
                error,
            } => {
                self.handle_vscode_lm_models(models, error);
            }
            crate::vscode::HostToAppMessage::LmTurnResult {
                request_id,
                ok,
                text,
                tool_calls,
                error,
            } => {
                self.handle_vscode_lm_turn_result(request_id, ok, text, tool_calls, error, ctx);
            }
            crate::vscode::HostToAppMessage::SaveAck { saved_files, error } => {
                if let Some(err) = error {
                    self.status_line = format!("VS Code save failed: {err}");
                } else {
                    self.has_unsaved_changes = false;
                    self.status_line = format!("Saved {} file(s) in VS Code", saved_files.len());
                }
            }
            crate::vscode::HostToAppMessage::AlmHttpResult { .. } => {}
        }
    }

    fn apply_vscode_theme(&mut self, theme: &str, ctx: &egui::Context) {
        let mode = if theme.eq_ignore_ascii_case("light") {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        };
        if self.settings.theme != mode || self.settings.last_applied_theme != Some(mode) {
            self.settings.theme = mode;
            crate::ui::theme::apply_theme(ctx, mode);
            self.settings.last_applied_theme = Some(mode);
        }
    }

    fn apply_vscode_workspace_files(
        &mut self,
        files: Vec<crate::vscode::HostFileEntry>,
        active_file: Option<String>,
        is_init: bool,
        workspace_name: &str,
    ) {
        if is_init {
            if !workspace_name.is_empty() {
                self.project_name = workspace_name.to_string();
            }
            if files.is_empty() {
                self.collab = ProjectCollab::default();
                self.history = CommandHistory::default();
                self.inspector.selected_target = SelectedTarget::None;
                self.inspector.draft.invalidate();
                self.active_file.clear();
                self.has_unsaved_changes = false;
                self.reparse_and_relayout();
                self.status_line =
                    "Connected to VS Code (no .sysml files in workspace yet)".to_string();
                return;
            }
            let pairs: Vec<(String, String)> =
                files.into_iter().map(|f| (f.path, f.content)).collect();
            let count = pairs.len();
            self.open_imported_files_with_target(pairs, true, None);
            if !workspace_name.is_empty() {
                self.project_name = workspace_name.to_string();
            }
            if let Some(af) = active_file {
                if self.collab.files.contains_key(&af) {
                    self.active_file = af;
                }
            }
            self.has_unsaved_changes = false;
            self.status_line = format!("VS Code workspace loaded ({count} file(s))");
            return;
        }

        let incoming: std::collections::BTreeMap<String, String> =
            files.into_iter().map(|f| (f.path, f.content)).collect();
        let existing_paths: Vec<String> = self.collab.files.keys().cloned().collect();
        let mut any_changed = false;
        for path in existing_paths {
            if !incoming.contains_key(&path) && self.collab.files.remove(&path).is_some() {
                any_changed = true;
            }
        }
        for (path, content) in &incoming {
            if self.collab.files.contains_key(path) {
                if let Ok(Some(_)) = self.collab.set_file_text(path, content) {
                    any_changed = true;
                }
            } else if self.collab.open_file(path, content).is_ok() {
                any_changed = true;
            }
        }
        if let Some(af) = active_file {
            if self.collab.files.contains_key(&af) {
                self.active_file = af;
            }
        } else if !self.collab.files.contains_key(&self.active_file) {
            self.active_file = self.collab.files.keys().next().cloned().unwrap_or_default();
        }
        if any_changed {
            self.inspector.draft.invalidate();
            self.has_unsaved_changes = false;
            self.reparse_and_relayout();
            self.status_line = "Synced workspace changes from VS Code".to_string();
        }
    }
}
