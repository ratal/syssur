use super::*;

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
    pub(crate) graph: Arc<DefinitionGraph>,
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
    pub(crate) reparse: reparse::ReparseState,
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
            graph: Arc::new(DefinitionGraph::default()),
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
            reparse: reparse::ReparseState::default(),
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
