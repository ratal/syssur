use crate::i18n::{tr, Locale, TextKey};
use crate::ui::theme::{paint_modal_backdrop, ThemeMode, ThemePalette};
#[cfg(target_arch = "wasm32")]
use crate::ui::verification::derive_verify_http_url;
use egui::{Align2, CornerRadius, Order, RichText, ScrollArea, Stroke, TextEdit, Ui};
#[cfg(target_arch = "wasm32")]
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::mpsc;
use syssur_alm::{
    compute_sync_plan, export_reqif_bytes, extract_local_alm_records, parse_reqif_bytes,
    plan_sysml_edits, AlmAuthConfig, AlmConnectionProfile, AlmCredentials, AlmItemKind,
    AlmProviderKind, AlmSecretStore, AlmTrackerInfo, AlmWorkspaceConfig, AppliedItemUpdate,
    ConflictResolution, SyncActionKind, SyncDirection, SyncExecutionReport, SyncPlan,
    TrackerMapping,
};
#[cfg(not(target_arch = "wasm32"))]
use syssur_alm::{build_connector, execute_sync};
use syssur_cmd::TextEdit as CmdTextEdit;
use syssur_model::DefinitionGraph;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum AlmModalTab {
    #[default]
    Connection,
    Preview,
}

#[derive(Debug)]
pub(crate) enum AlmAsyncResult {
    Tested {
        status: String,
        trackers: Vec<AlmTrackerInfo>,
    },
    DiffReady(SyncPlan),
    SyncDone(SyncExecutionReport),
    Error(String),
}

pub(crate) enum AlmUiAction {
    ApplyTextEdits {
        edits: Vec<CmdTextEdit>,
        summary: String,
    },
    Status(String),
}

#[cfg(target_arch = "wasm32")]
#[derive(Deserialize)]
struct AlmTestProxyResp {
    status_message: String,
    #[serde(default)]
    trackers: Vec<AlmTrackerInfo>,
}

pub(crate) struct AlmModalState {
    pub(crate) open: bool,
    pub(crate) tab: AlmModalTab,
    pub(crate) config: AlmWorkspaceConfig,
    pub(crate) selected_conn: usize,
    pub(crate) selected_tracker: usize,
    pub(crate) credentials: AlmCredentials,
    pub(crate) remember_credentials: bool,
    pub(crate) show_secret: bool,
    pub(crate) direction: SyncDirection,
    pub(crate) fetched_trackers: Vec<AlmTrackerInfo>,
    pub(crate) plan: Option<SyncPlan>,
    pub(crate) status_msg: Option<String>,
    pub(crate) error_msg: Option<String>,
    pub(crate) busy: bool,
    #[cfg(target_arch = "wasm32")]
    pub(crate) reqif_paste_buf: String,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) config_loaded_from_root: Option<String>,
    rx: Option<mpsc::Receiver<AlmAsyncResult>>,
}

impl Default for AlmModalState {
    fn default() -> Self {
        let profile = AlmConnectionProfile::default();
        let secrets = load_alm_secrets_initial();
        let creds = secrets
            .entries
            .get(&profile.name)
            .cloned()
            .unwrap_or_default();
        let remember = creds.password.is_some() || creds.token.is_some();
        Self {
            open: false,
            tab: AlmModalTab::Connection,
            config: AlmWorkspaceConfig {
                connections: vec![profile],
            },
            selected_conn: 0,
            selected_tracker: 0,
            credentials: creds,
            remember_credentials: remember,
            show_secret: false,
            direction: SyncDirection::Bidirectional,
            fetched_trackers: Vec::new(),
            plan: None,
            status_msg: None,
            error_msg: None,
            busy: false,
            #[cfg(target_arch = "wasm32")]
            reqif_paste_buf: String::new(),
            #[cfg(not(target_arch = "wasm32"))]
            config_loaded_from_root: None,
            rx: None,
        }
    }
}

fn load_alm_secrets_initial() -> AlmSecretStore {
    #[cfg(not(target_arch = "wasm32"))]
    {
        AlmSecretStore::load_default()
    }
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(storage) = web_sys::window().and_then(|w| w.session_storage().ok().flatten()) {
            if let Ok(Some(raw)) = storage.get_item("syssur_alm_secrets_v1") {
                if let Ok(parsed) = serde_json::from_str(&raw) {
                    return parsed;
                }
            }
        }
        AlmSecretStore::default()
    }
}

fn persist_alm_secrets(conn_name: &str, creds: &AlmCredentials, remember: bool) {
    let mut store = load_alm_secrets_initial();
    if remember {
        store.entries.insert(conn_name.to_string(), creds.clone());
    } else {
        store.entries.remove(conn_name);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = store.save_default();
    }
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(storage) = web_sys::window().and_then(|w| w.session_storage().ok().flatten()) {
            if let Ok(raw) = serde_json::to_string(&store) {
                let _ = storage.set_item("syssur_alm_secrets_v1", &raw);
            }
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn derive_alm_proxy_url(ws_url: &str, endpoint: &str) -> Result<String, String> {
    let verify = derive_verify_http_url(ws_url)?;
    let base = verify
        .strip_suffix("/api/v1/verify")
        .unwrap_or(&verify)
        .trim_end_matches('/');
    Ok(format!("{base}/api/v1/alm/{endpoint}"))
}

impl AlmModalState {
    pub(crate) fn ensure_active_slots(&mut self) {
        if self.config.connections.is_empty() {
            self.config.connections.push(AlmConnectionProfile::default());
        }
        if self.selected_conn >= self.config.connections.len() {
            self.selected_conn = 0;
        }
        if self.config.connections[self.selected_conn]
            .trackers
            .is_empty()
        {
            self.config.connections[self.selected_conn]
                .trackers
                .push(TrackerMapping::default());
        }
        let tlen = self.config.connections[self.selected_conn].trackers.len();
        if self.selected_tracker >= tlen {
            self.selected_tracker = 0;
        }
    }

    pub(crate) fn maybe_load_workspace_config(&mut self, root_dir: Option<&std::path::Path>) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(dir) = root_dir {
            let key = dir.to_string_lossy().into_owned();
            if self.config_loaded_from_root.as_deref() != Some(key.as_str()) {
                self.config_loaded_from_root = Some(key);
                if let Ok(loaded) = AlmWorkspaceConfig::load_from_workspace(dir) {
                    if !loaded.connections.is_empty() {
                        self.config = loaded;
                        self.selected_conn = 0;
                        self.selected_tracker = 0;
                        let cname = self.config.connections[0].name.clone();
                        let secrets = AlmSecretStore::load_default();
                        self.credentials = secrets.resolve_credentials(
                            &self.config.connections[0],
                            &AlmCredentials::default(),
                        );
                        self.remember_credentials = secrets.entries.contains_key(&cname);
                    }
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        let _ = root_dir;
    }

    pub(crate) fn poll(&mut self) -> Option<AlmUiAction> {
        let msg = if let Some(ref rx) = self.rx {
            rx.try_recv().ok()
        } else {
            None
        };
        let Some(res) = msg else {
            return None;
        };
        self.rx = None;
        self.busy = false;
        match res {
            AlmAsyncResult::Tested { status, trackers } => {
                self.error_msg = None;
                self.status_msg = Some(status);
                self.fetched_trackers = trackers;
                None
            }
            AlmAsyncResult::DiffReady(plan) => {
                self.error_msg = None;
                self.status_msg = Some(format!("{} item(s) inspected", plan.items.len()));
                self.plan = Some(plan);
                self.tab = AlmModalTab::Preview;
                None
            }
            AlmAsyncResult::SyncDone(report) => {
                self.error_msg = None;
                let summary = format!(
                    "ALM sync: +{} pulled, {} updated, +{} pushed, {} updated remote",
                    report.pulled_created,
                    report.pulled_updated,
                    report.pushed_created,
                    report.pushed_updated
                );
                self.status_msg = Some(summary.clone());
                self.plan = None;
                if !report.text_edits.is_empty() {
                    Some(AlmUiAction::ApplyTextEdits {
                        edits: report.text_edits,
                        summary,
                    })
                } else {
                    Some(AlmUiAction::Status(summary))
                }
            }
            AlmAsyncResult::Error(err) => {
                self.error_msg = Some(err);
                None
            }
        }
    }

    fn resolved_creds(&self, profile: &AlmConnectionProfile) -> AlmCredentials {
        let store = load_alm_secrets_initial();
        store.resolve_credentials(profile, &self.credentials)
    }

    fn spawn_test_connection(&mut self, ctx: &egui::Context, ws_url: &str) {
        self.ensure_active_slots();
        let profile = self.config.connections[self.selected_conn].clone();
        let creds = self.resolved_creds(&profile);
        persist_alm_secrets(&profile.name, &self.credentials, self.remember_credentials);
        self.busy = true;
        self.error_msg = None;
        self.status_msg = Some("Testing connection...".into());
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let ctx_c = ctx.clone();

        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = ws_url;
            std::thread::spawn(move || {
                let outcome = (|| -> Result<(String, Vec<AlmTrackerInfo>), String> {
                    let conn = build_connector(&profile, &creds).map_err(|e| e.to_string())?;
                    let status = conn.test_connection().map_err(|e| e.to_string())?;
                    let trackers = conn.list_trackers().unwrap_or_default();
                    Ok((status, trackers))
                })();
                let _ = tx.send(match outcome {
                    Ok((status, trackers)) => AlmAsyncResult::Tested { status, trackers },
                    Err(e) => AlmAsyncResult::Error(e),
                });
                ctx_c.request_repaint();
            });
        }

        #[cfg(target_arch = "wasm32")]
        {
            let url = match derive_alm_proxy_url(ws_url, "test") {
                Ok(u) => u,
                Err(e) => {
                    self.busy = false;
                    self.rx = None;
                    self.error_msg = Some(e);
                    return;
                }
            };
            let body = serde_json::json!({ "profile": profile, "credentials": creds });
            let mut req = ehttp::Request::new(
                ehttp::Method::POST,
                url,
                ehttp::Headers::new(&[("Content-Type", "application/json")]),
            );
            req.body = serde_json::to_vec(&body).unwrap_or_default();
            ehttp::fetch(req, move |res| {
                let msg = match res {
                    Ok(r) if (200..300).contains(&r.status) => {
                        match serde_json::from_slice::<AlmTestProxyResp>(&r.bytes) {
                            Ok(parsed) => AlmAsyncResult::Tested {
                                status: parsed.status_message,
                                trackers: parsed.trackers,
                            },
                            Err(e) => AlmAsyncResult::Error(format!("Invalid proxy JSON: {e}")),
                        }
                    }
                    Ok(r) => AlmAsyncResult::Error(format!(
                        "Proxy HTTP {}: {}",
                        r.status,
                        String::from_utf8_lossy(&r.bytes)
                    )),
                    Err(e) => AlmAsyncResult::Error(e),
                };
                let _ = tx.send(msg);
                ctx_c.request_repaint();
            });
        }
    }

    fn spawn_preview_diff(
        &mut self,
        ctx: &egui::Context,
        files: &BTreeMap<String, String>,
        graph: &DefinitionGraph,
        ws_url: &str,
    ) {
        self.ensure_active_slots();
        let profile = self.config.connections[self.selected_conn].clone();
        let mapping = profile.trackers[self.selected_tracker].clone();
        let creds = self.resolved_creds(&profile);
        persist_alm_secrets(&profile.name, &self.credentials, self.remember_credentials);
        let direction = self.direction;
        let local = extract_local_alm_records(graph, &mapping);

        self.busy = true;
        self.error_msg = None;
        self.status_msg = Some("Computing ALM diff...".into());
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let ctx_c = ctx.clone();

        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = (files, ws_url);
            std::thread::spawn(move || {
                let outcome = (|| -> Result<SyncPlan, String> {
                    let conn = build_connector(&profile, &creds).map_err(|e| e.to_string())?;
                    let remote = conn.fetch_items(&mapping).map_err(|e| e.to_string())?;
                    Ok(compute_sync_plan(
                        &local,
                        &remote,
                        direction,
                        &mapping,
                        profile.provider,
                        &profile.name,
                    ))
                })();
                let _ = tx.send(match outcome {
                    Ok(p) => AlmAsyncResult::DiffReady(p),
                    Err(e) => AlmAsyncResult::Error(e),
                });
                ctx_c.request_repaint();
            });
        }

        #[cfg(target_arch = "wasm32")]
        {
            let _ = local;
            let url = match derive_alm_proxy_url(ws_url, "diff") {
                Ok(u) => u,
                Err(e) => {
                    self.busy = false;
                    self.rx = None;
                    self.error_msg = Some(e);
                    return;
                }
            };
            let body = serde_json::json!({
                "profile": profile,
                "credentials": creds,
                "tracker_index": self.selected_tracker,
                "direction": direction,
                "files": files,
            });
            let mut req = ehttp::Request::new(
                ehttp::Method::POST,
                url,
                ehttp::Headers::new(&[("Content-Type", "application/json")]),
            );
            req.body = serde_json::to_vec(&body).unwrap_or_default();
            ehttp::fetch(req, move |res| {
                let msg = match res {
                    Ok(r) if (200..300).contains(&r.status) => {
                        match serde_json::from_slice::<SyncPlan>(&r.bytes) {
                            Ok(p) => AlmAsyncResult::DiffReady(p),
                            Err(e) => AlmAsyncResult::Error(format!("Invalid diff JSON: {e}")),
                        }
                    }
                    Ok(r) => AlmAsyncResult::Error(format!(
                        "Proxy HTTP {}: {}",
                        r.status,
                        String::from_utf8_lossy(&r.bytes)
                    )),
                    Err(e) => AlmAsyncResult::Error(e),
                };
                let _ = tx.send(msg);
                ctx_c.request_repaint();
            });
        }
    }

    fn spawn_execute_sync(
        &mut self,
        ctx: &egui::Context,
        files: &BTreeMap<String, String>,
        graph: &DefinitionGraph,
        ws_url: &str,
    ) {
        let Some(plan) = self.plan.clone() else {
            return;
        };
        self.ensure_active_slots();
        let profile = self.config.connections[self.selected_conn].clone();
        let mapping = profile.trackers[self.selected_tracker].clone();
        let creds = self.resolved_creds(&profile);

        self.busy = true;
        self.error_msg = None;
        self.status_msg = Some("Executing ALM synchronization...".into());
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let ctx_c = ctx.clone();

        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = ws_url;
            let files_c = files.clone();
            let graph_c = graph.clone();
            std::thread::spawn(move || {
                let outcome = (|| -> Result<SyncExecutionReport, String> {
                    let conn = build_connector(&profile, &creds).map_err(|e| e.to_string())?;
                    execute_sync(conn.as_ref(), &files_c, &graph_c, &mapping, &plan)
                        .map_err(|e| e.to_string())
                })();
                let _ = tx.send(match outcome {
                    Ok(rep) => AlmAsyncResult::SyncDone(rep),
                    Err(e) => AlmAsyncResult::Error(e),
                });
                ctx_c.request_repaint();
            });
        }

        #[cfg(target_arch = "wasm32")]
        {
            let _ = (mapping, graph);
            let url = match derive_alm_proxy_url(ws_url, "sync") {
                Ok(u) => u,
                Err(e) => {
                    self.busy = false;
                    self.rx = None;
                    self.error_msg = Some(e);
                    return;
                }
            };
            let body = serde_json::json!({
                "profile": profile,
                "credentials": creds,
                "tracker_index": self.selected_tracker,
                "files": files,
                "plan": plan,
            });
            let mut req = ehttp::Request::new(
                ehttp::Method::POST,
                url,
                ehttp::Headers::new(&[("Content-Type", "application/json")]),
            );
            req.body = serde_json::to_vec(&body).unwrap_or_default();
            ehttp::fetch(req, move |res| {
                let msg = match res {
                    Ok(r) if (200..300).contains(&r.status) => {
                        match serde_json::from_slice::<SyncExecutionReport>(&r.bytes) {
                            Ok(rep) => AlmAsyncResult::SyncDone(rep),
                            Err(e) => AlmAsyncResult::Error(format!("Invalid sync JSON: {e}")),
                        }
                    }
                    Ok(r) => AlmAsyncResult::Error(format!(
                        "Proxy HTTP {}: {}",
                        r.status,
                        String::from_utf8_lossy(&r.bytes)
                    )),
                    Err(e) => AlmAsyncResult::Error(e),
                };
                let _ = tx.send(msg);
                ctx_c.request_repaint();
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn show_alm_modal(
    ctx: &egui::Context,
    state: &mut AlmModalState,
    files: &BTreeMap<String, String>,
    graph: &DefinitionGraph,
    ws_url: &str,
    workspace_dir: Option<&std::path::Path>,
    locale: Locale,
    theme: ThemeMode,
) -> Option<AlmUiAction> {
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
                    action = render_connection_tab(
                        ctx,
                        ui,
                        state,
                        files,
                        graph,
                        ws_url,
                        workspace_dir,
                        &palette,
                        locale,
                    );
                }
                AlmModalTab::Preview => {
                    render_preview_tab(ctx, ui, state, files, graph, ws_url, &palette, locale);
                }
            }
        });

    state.open = open_flag;
    action
}

#[allow(clippy::too_many_arguments)]
fn render_connection_tab(
    ctx: &egui::Context,
    ui: &mut Ui,
    state: &mut AlmModalState,
    files: &BTreeMap<String, String>,
    graph: &DefinitionGraph,
    ws_url: &str,
    workspace_dir: Option<&std::path::Path>,
    palette: &ThemePalette,
    locale: Locale,
) -> Option<AlmUiAction> {
    let mut action = None;
    let mut trigger_test = false;
    let mut trigger_diff = false;
    let c_idx = state.selected_conn;

    ScrollArea::vertical().show(ui, |ui| {
        egui::Grid::new("alm_conn_grid")
            .num_columns(2)
            .spacing([10.0, 6.0])
            .show(ui, |ui| {
                let conn = &mut state.config.connections[c_idx];
                ui.label(tr(locale, TextKey::AlmProvider));
                egui::ComboBox::from_id_salt("alm_provider_combo")
                    .selected_text(conn.provider.display_name())
                    .show_ui(ui, |ui| {
                        for &p in AlmProviderKind::ALL {
                            ui.selectable_value(&mut conn.provider, p, p.display_name());
                        }
                    });
                ui.end_row();

                if conn.provider == AlmProviderKind::ReqIf {
                    let path_buf = conn.reqif_path.get_or_insert_with(String::new);
                    ui.label("ReqIF (.reqif / .reqifz):");
                    ui.horizontal(|ui| {
                        ui.add(TextEdit::singleline(path_buf).desired_width(300.0));
                        #[cfg(not(target_arch = "wasm32"))]
                        if ui.button("...").clicked() {
                            if let Some(p) = rfd::FileDialog::new()
                                .add_filter("ReqIF", &["reqif", "reqifz", "xml"])
                                .pick_file()
                            {
                                *path_buf = p.display().to_string();
                            }
                        }
                    });
                    ui.end_row();
                } else {
                    ui.label(tr(locale, TextKey::AlmBaseUrl));
                    ui.add(
                        TextEdit::singleline(&mut conn.base_url)
                            .desired_width(360.0)
                            .hint_text("https://codebeamer.example.com"),
                    );
                    ui.end_row();

                    if conn.provider == AlmProviderKind::Codebeamer {
                        let pid = conn.project_id.get_or_insert_with(String::new);
                        ui.label(tr(locale, TextKey::AlmProjectId));
                        ui.add(
                            TextEdit::singleline(pid)
                                .desired_width(140.0)
                                .hint_text("e.g. 12"),
                        );
                        ui.end_row();
                    }

                    ui.label(tr(locale, TextKey::AlmAuthMode));
                    let auth_tag = match &conn.auth {
                        AlmAuthConfig::None => "None",
                        AlmAuthConfig::Basic { .. } => "Basic (User / Password)",
                        AlmAuthConfig::Bearer { .. } => "Bearer / OIDC Token",
                    };
                    egui::ComboBox::from_id_salt("alm_auth_combo")
                        .selected_text(auth_tag)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(matches!(conn.auth, AlmAuthConfig::None), "None")
                                .clicked()
                            {
                                conn.auth = AlmAuthConfig::None;
                            }
                            if ui
                                .selectable_label(
                                    matches!(conn.auth, AlmAuthConfig::Basic { .. }),
                                    "Basic (User / Password)",
                                )
                                .clicked()
                            {
                                conn.auth = AlmAuthConfig::Basic {
                                    username: String::new(),
                                    password_env: Some("CODEBEAMER_PASSWORD".into()),
                                };
                            }
                            if ui
                                .selectable_label(
                                    matches!(conn.auth, AlmAuthConfig::Bearer { .. }),
                                    "Bearer / OIDC Token",
                                )
                                .clicked()
                            {
                                conn.auth = AlmAuthConfig::Bearer {
                                    token_env: Some("CODEBEAMER_TOKEN".into()),
                                };
                            }
                        });
                    ui.end_row();

                    match &mut conn.auth {
                        AlmAuthConfig::Basic { username, .. } => {
                            ui.label(tr(locale, TextKey::AlmUsername));
                            if ui.add(TextEdit::singleline(username).desired_width(220.0)).changed() {
                                state.credentials.username = Some(username.clone());
                            }
                            ui.end_row();

                            ui.label(tr(locale, TextKey::AlmPassword));
                            let pass = state.credentials.password.get_or_insert_with(String::new);
                            ui.horizontal(|ui| {
                                ui.add(
                                    TextEdit::singleline(pass)
                                        .password(!state.show_secret)
                                        .desired_width(220.0),
                                );
                                let lbl = if state.show_secret {
                                    tr(locale, TextKey::AiHide)
                                } else {
                                    tr(locale, TextKey::AiShow)
                                };
                                if ui.small_button(lbl).clicked() {
                                    state.show_secret = !state.show_secret;
                                }
                            });
                            ui.end_row();
                        }
                        AlmAuthConfig::Bearer { .. } => {
                            ui.label(tr(locale, TextKey::AlmToken));
                            let tok = state.credentials.token.get_or_insert_with(String::new);
                            ui.horizontal(|ui| {
                                ui.add(
                                    TextEdit::singleline(tok)
                                        .password(!state.show_secret)
                                        .desired_width(260.0),
                                );
                                let lbl = if state.show_secret {
                                    tr(locale, TextKey::AiHide)
                                } else {
                                    tr(locale, TextKey::AiShow)
                                };
                                if ui.small_button(lbl).clicked() {
                                    state.show_secret = !state.show_secret;
                                }
                            });
                            ui.end_row();
                        }
                        AlmAuthConfig::None => {}
                    }
                }
            });

        ui.horizontal(|ui| {
            ui.checkbox(
                &mut state.remember_credentials,
                tr(locale, TextKey::AlmRememberCreds),
            );
            if ui
                .add_enabled(!state.busy, egui::Button::new(tr(locale, TextKey::AlmTestConnection)))
                .clicked()
            {
                trigger_test = true;
            }
            if ui
                .add_enabled(!state.busy, egui::Button::new(tr(locale, TextKey::AlmPreviewDiff)))
                .clicked()
            {
                trigger_diff = true;
            }
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(dir) = workspace_dir {
                if ui.button(tr(locale, TextKey::Save)).clicked() {
                    match state.config.save_to_workspace(dir) {
                        Ok(p) => {
                            state.status_msg = Some(format!("Saved {}", p.display()));
                            state.error_msg = None;
                        }
                        Err(e) => state.error_msg = Some(e.to_string()),
                    }
                }
            }
            #[cfg(target_arch = "wasm32")]
            let _ = workspace_dir;
        });

        if !state.fetched_trackers.is_empty() {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Discovered trackers:").small().weak());
                let trackers = state.fetched_trackers.clone();
                let t_idx = state.selected_tracker;
                for trk in trackers {
                    if ui
                        .small_button(format!("{} (#{})", trk.name, trk.id))
                        .clicked()
                    {
                        let m = &mut state.config.connections[c_idx].trackers[t_idx];
                        m.tracker_id = trk.id.clone();
                        m.tracker_name = trk.name.clone();
                        m.item_kind = trk.item_kind_hint;
                    }
                }
            });
        }

        ui.separator();
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr(locale, TextKey::AlmTrackersHeading)).strong());
            if ui.small_button(tr(locale, TextKey::AlmAddTracker)).clicked() {
                state.config.connections[c_idx]
                    .trackers
                    .push(TrackerMapping::default());
                state.selected_tracker = state.config.connections[c_idx].trackers.len() - 1;
            }
        });

        let trackers_len = state.config.connections[c_idx].trackers.len();
        ui.horizontal_wrapped(|ui| {
            for idx in 0..trackers_len {
                let lbl = {
                    let m = &state.config.connections[c_idx].trackers[idx];
                    format!(
                        "{}: {} ({})",
                        idx + 1,
                        if m.tracker_name.is_empty() {
                            "Tracker"
                        } else {
                            &m.tracker_name
                        },
                        m.item_kind.display_name()
                    )
                };
                ui.selectable_value(&mut state.selected_tracker, idx, lbl);
            }
        });

        let mapping = &mut state.config.connections[c_idx].trackers[state.selected_tracker];
        egui::Frame::group(ui.style())
            .fill(palette.elevated_bg)
            .stroke(Stroke::new(1.0, palette.border_hairline))
            .corner_radius(CornerRadius::same(4))
            .show(ui, |ui| {
                egui::Grid::new("alm_tracker_mapping_grid")
                    .num_columns(4)
                    .spacing([8.0, 5.0])
                    .show(ui, |ui| {
                        ui.label("Tracker ID:");
                        ui.add(TextEdit::singleline(&mut mapping.tracker_id).desired_width(110.0));
                        ui.label("Item Kind:");
                        egui::ComboBox::from_id_salt("alm_item_kind_combo")
                            .selected_text(mapping.item_kind.display_name())
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut mapping.item_kind,
                                    AlmItemKind::Requirement,
                                    AlmItemKind::Requirement.display_name(),
                                );
                                ui.selectable_value(
                                    &mut mapping.item_kind,
                                    AlmItemKind::Constraint,
                                    AlmItemKind::Constraint.display_name(),
                                );
                            });
                        ui.end_row();

                        ui.label("Target .sysml:");
                        ui.add(TextEdit::singleline(&mut mapping.target_file).desired_width(150.0));
                        ui.label("Target Package:");
                        ui.add(TextEdit::singleline(&mut mapping.target_package).desired_width(150.0));
                        ui.end_row();

                        let req_cf = mapping
                            .require_constraint_field
                            .get_or_insert_with(String::new);
                        ui.label("Require Field:");
                        ui.add(
                            TextEdit::singleline(req_cf)
                                .desired_width(140.0)
                                .hint_text("optional custom field"),
                        );
                        let asm_cf = mapping
                            .assume_constraint_field
                            .get_or_insert_with(String::new);
                        ui.label("Assume Field:");
                        ui.add(
                            TextEdit::singleline(asm_cf)
                                .desired_width(140.0)
                                .hint_text("optional custom field"),
                        );
                        ui.end_row();

                        let expr_cf = mapping
                            .constraint_expr_field
                            .get_or_insert_with(String::new);
                        ui.label("Expr Field:");
                        ui.add(
                            TextEdit::singleline(expr_cf)
                                .desired_width(140.0)
                                .hint_text("Constraint expr field"),
                        );
                        let cbql = mapping.cbql_filter.get_or_insert_with(String::new);
                        ui.label("CBQL Filter:");
                        ui.add(
                            TextEdit::singleline(cbql)
                                .desired_width(160.0)
                                .hint_text("status = 'Approved'"),
                        );
                        ui.end_row();
                    });
                // Clean empty optional field strings
                for opt in [
                    &mut mapping.require_constraint_field,
                    &mut mapping.assume_constraint_field,
                    &mut mapping.constraint_expr_field,
                    &mut mapping.cbql_filter,
                ] {
                    if opt.as_deref().is_some_and(|s| s.trim().is_empty()) {
                        *opt = None;
                    }
                }
            });

        ui.separator();
        ui.horizontal(|ui| {
            if ui.button(tr(locale, TextKey::AlmReqifExport)).clicked() {
                if let Some(msg) = run_reqif_export_ui(graph, state) {
                    action = Some(AlmUiAction::Status(msg));
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            if ui.button(tr(locale, TextKey::AlmReqifImport)).clicked() {
                if let Some(act) = run_reqif_import_native(files, graph, state) {
                    action = Some(act);
                }
            }
        });

        #[cfg(target_arch = "wasm32")]
        {
            ui.collapsing(tr(locale, TextKey::AlmReqifImport), |ui| {
                ui.add(
                    TextEdit::multiline(&mut state.reqif_paste_buf)
                        .desired_rows(4)
                        .desired_width(ui.available_width())
                        .hint_text("Paste .reqif XML here to import into target package..."),
                );
                if ui
                    .add_enabled(
                        !state.reqif_paste_buf.trim().is_empty(),
                        egui::Button::new(tr(locale, TextKey::Apply)),
                    )
                    .clicked()
                {
                    let mapping = state.config.connections[c_idx].trackers[state.selected_tracker].clone();
                    match import_reqif_bytes_to_action(
                        state.reqif_paste_buf.as_bytes(),
                        "pasted.reqif",
                        files,
                        graph,
                        &mapping,
                    ) {
                        Ok(act) => {
                            state.reqif_paste_buf.clear();
                            action = Some(act);
                        }
                        Err(e) => state.error_msg = Some(e),
                    }
                }
            });
        }
    });

    if trigger_test {
        state.spawn_test_connection(ctx, ws_url);
    }
    if trigger_diff {
        state.spawn_preview_diff(ctx, files, graph, ws_url);
    }
    action
}

#[allow(clippy::too_many_arguments)]
fn render_preview_tab(
    ctx: &egui::Context,
    ui: &mut Ui,
    state: &mut AlmModalState,
    files: &BTreeMap<String, String>,
    graph: &DefinitionGraph,
    ws_url: &str,
    palette: &ThemePalette,
    locale: Locale,
) {
    let mut trigger_diff = false;
    let mut trigger_sync = false;

    ui.horizontal(|ui| {
        ui.label(tr(locale, TextKey::AlmDirection));
        egui::ComboBox::from_id_salt("alm_direction_combo")
            .selected_text(state.direction.display_name())
            .show_ui(ui, |ui| {
                for dir in [
                    SyncDirection::Bidirectional,
                    SyncDirection::Pull,
                    SyncDirection::Push,
                ] {
                    ui.selectable_value(&mut state.direction, dir, dir.display_name());
                }
            });
        if ui
            .add_enabled(!state.busy, egui::Button::new(tr(locale, TextKey::AlmPreviewDiff)))
            .clicked()
        {
            trigger_diff = true;
        }
        let has_selected = state
            .plan
            .as_ref()
            .is_some_and(|p| p.items.iter().any(|i| i.selected && i.action != SyncActionKind::Unchanged));
        if ui
            .add_enabled(
                !state.busy && has_selected,
                egui::Button::new(tr(locale, TextKey::AlmApplySync)),
            )
            .clicked()
        {
            trigger_sync = true;
        }
    });
    ui.separator();

    if let Some(ref mut plan) = state.plan {
        ScrollArea::vertical()
            .id_salt("alm_diff_items_scroll")
            .show(ui, |ui| {
                for (idx, item) in plan.items.iter_mut().enumerate() {
                    let badge_color = match item.action {
                        SyncActionKind::PullCreate | SyncActionKind::PushCreate => palette.success,
                        SyncActionKind::PullUpdate | SyncActionKind::PushUpdate => palette.info,
                        SyncActionKind::Conflict => palette.danger,
                        SyncActionKind::Unchanged => palette.text_muted,
                    };
                    ui.horizontal(|ui| {
                        let enabled = item.action != SyncActionKind::Unchanged;
                        ui.add_enabled(enabled, egui::Checkbox::without_text(&mut item.selected));
                        ui.label(
                            RichText::new(format!("[{}]", item.action.display_name()))
                                .small()
                                .strong()
                                .color(badge_color),
                        );
                        ui.label(&item.summary);
                        if item.action == SyncActionKind::Conflict {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                egui::ComboBox::from_id_salt(("alm_conflict_res", idx))
                                    .selected_text(item.resolution.display_name())
                                    .width(170.0)
                                    .show_ui(ui, |ui| {
                                        for r in [
                                            ConflictResolution::Skip,
                                            ConflictResolution::KeepLocal,
                                            ConflictResolution::TakeRemote,
                                        ] {
                                            ui.selectable_value(
                                                &mut item.resolution,
                                                r,
                                                r.display_name(),
                                            );
                                        }
                                    });
                            });
                        }
                    });
                }
            });
    } else {
        ui.label(
            RichText::new("Run Preview Diff to inspect local vs remote requirements and constraints.")
                .weak(),
        );
    }

    if trigger_diff {
        state.spawn_preview_diff(ctx, files, graph, ws_url);
    }
    if trigger_sync {
        state.spawn_execute_sync(ctx, files, graph, ws_url);
    }
}

fn collect_all_local_records(graph: &DefinitionGraph) -> Vec<syssur_alm::AlmRecord> {
    let req_map = TrackerMapping {
        tracker_id: "reqif-requirements".into(),
        item_kind: AlmItemKind::Requirement,
        target_package: String::new(),
        ..Default::default()
    };
    let cst_map = TrackerMapping {
        tracker_id: "reqif-constraints".into(),
        item_kind: AlmItemKind::Constraint,
        target_package: String::new(),
        ..Default::default()
    };
    let mut records: Vec<_> = extract_local_alm_records(graph, &req_map)
        .into_iter()
        .map(|l| l.record)
        .collect();
    records.extend(
        extract_local_alm_records(graph, &cst_map)
            .into_iter()
            .map(|l| l.record),
    );
    records
}

fn run_reqif_export_ui(graph: &DefinitionGraph, state: &mut AlmModalState) -> Option<String> {
    let records = collect_all_local_records(graph);
    #[cfg(not(target_arch = "wasm32"))]
    {
        let Some(path) = rfd::FileDialog::new()
            .set_file_name("syssur-requirements.reqifz")
            .add_filter("ReqIF Archive", &["reqifz", "reqif"])
            .save_file()
        else {
            return None;
        };
        let as_reqifz = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("reqifz"));
        match export_reqif_bytes(&records, "Syssur SysML v2 Export", as_reqifz)
            .and_then(|b| std::fs::write(&path, b).map_err(|e| syssur_alm::AlmError::Io(e.to_string())))
        {
            Ok(()) => {
                let msg = format!("Exported {} items to {}", records.len(), path.display());
                state.status_msg = Some(msg.clone());
                state.error_msg = None;
                Some(msg)
            }
            Err(e) => {
                state.error_msg = Some(e.to_string());
                None
            }
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        match export_reqif_bytes(&records, "Syssur SysML v2 Export", true) {
            Ok(bytes) => {
                if let Err(e) = crate::io::trigger_browser_download_bytes(
                    "syssur-requirements.reqifz",
                    &bytes,
                ) {
                    state.error_msg = Some(e);
                    None
                } else {
                    let msg = format!("Exported {} items to syssur-requirements.reqifz", records.len());
                    state.status_msg = Some(msg.clone());
                    Some(msg)
                }
            }
            Err(e) => {
                state.error_msg = Some(e.to_string());
                None
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn run_reqif_import_native(
    files: &BTreeMap<String, String>,
    graph: &DefinitionGraph,
    state: &mut AlmModalState,
) -> Option<AlmUiAction> {
    let path = rfd::FileDialog::new()
        .add_filter("ReqIF", &["reqif", "reqifz", "xml"])
        .pick_file()?;
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) => {
            state.error_msg = Some(format!("Read error: {e}"));
            return None;
        }
    };
    let fname = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("import.reqif");
    let mapping = state.config.connections[state.selected_conn].trackers[state.selected_tracker].clone();
    match import_reqif_bytes_to_action(&bytes, fname, files, graph, &mapping) {
        Ok(act) => {
            state.status_msg = Some(format!("Imported ReqIF from {}", path.display()));
            state.error_msg = None;
            Some(act)
        }
        Err(e) => {
            state.error_msg = Some(e);
            None
        }
    }
}

pub(crate) fn import_reqif_bytes_to_action(
    bytes: &[u8],
    filename: &str,
    files: &BTreeMap<String, String>,
    graph: &DefinitionGraph,
    mapping: &TrackerMapping,
) -> Result<AlmUiAction, String> {
    let remote: Vec<_> = parse_reqif_bytes(bytes, filename)
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|r| r.kind == mapping.item_kind)
        .collect();
    let local = extract_local_alm_records(graph, mapping);
    let plan = compute_sync_plan(
        &local,
        &remote,
        SyncDirection::Pull,
        mapping,
        AlmProviderKind::ReqIf,
        "reqif",
    );
    let updates: Vec<AppliedItemUpdate> = plan
        .items
        .iter()
        .filter_map(|i| match i.action {
            SyncActionKind::PullCreate => i.remote.as_ref().map(|rem| AppliedItemUpdate {
                element_id: None,
                element_span: None,
                alm_meta_span: None,
                is_usage: mapping.is_usage,
                record: rem.clone(),
                overwrite_content: true,
            }),
            SyncActionKind::PullUpdate | SyncActionKind::Conflict => match (&i.local, &i.remote) {
                (Some(loc), Some(rem)) => Some(AppliedItemUpdate {
                    element_id: Some(loc.element_id.clone()),
                    element_span: Some(loc.span.clone()),
                    alm_meta_span: loc.alm_meta_span.clone(),
                    is_usage: loc.is_usage,
                    record: rem.clone(),
                    overwrite_content: true,
                }),
                _ => None,
            },
            _ => None,
        })
        .collect();
    let edits = plan_sysml_edits(files, graph, mapping, AlmProviderKind::ReqIf, &updates)
        .map_err(|e| e.to_string())?;
    Ok(AlmUiAction::ApplyTextEdits {
        edits,
        summary: format!("Import {} ReqIF items from {filename}", updates.len()),
    })
}
