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
    FieldsLoaded(Vec<AlmFieldInfo>),
    #[cfg(not(target_arch = "wasm32"))]
    OAuthSuccess(AlmCredentials),
    #[cfg(target_arch = "wasm32")]
    ReqIfUploaded {
        filename: String,
        bytes: Vec<u8>,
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

#[cfg(target_arch = "wasm32")]
#[derive(Deserialize)]
struct AlmFieldsProxyResp {
    #[serde(default)]
    fields: Vec<AlmFieldInfo>,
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
    pub(crate) fetched_fields: Vec<AlmFieldInfo>,
    pub(crate) plan: Option<SyncPlan>,
    pub(crate) status_msg: Option<String>,
    pub(crate) error_msg: Option<String>,
    pub(crate) busy: bool,
    #[cfg(target_arch = "wasm32")]
    pub(crate) reqif_paste_buf: String,
    #[cfg(target_arch = "wasm32")]
    pub(crate) pending_reqif_upload: Option<(String, Vec<u8>)>,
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
            fetched_fields: Vec::new(),
            plan: None,
            status_msg: None,
            error_msg: None,
            busy: false,
            #[cfg(target_arch = "wasm32")]
            reqif_paste_buf: String::new(),
            #[cfg(target_arch = "wasm32")]
            pending_reqif_upload: None,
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
            self.config
                .connections
                .push(AlmConnectionProfile::default());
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
        let res = msg?;
        self.rx = None;
        self.busy = false;
        match res {
            AlmAsyncResult::Tested { status, trackers } => {
                self.error_msg = None;
                self.status_msg = Some(status);
                self.fetched_trackers = trackers;
                None
            }
            AlmAsyncResult::FieldsLoaded(fields) => {
                self.error_msg = None;
                self.status_msg = Some(format!("Loaded {} tracker field(s)", fields.len()));
                self.fetched_fields = fields;
                None
            }
            #[cfg(not(target_arch = "wasm32"))]
            AlmAsyncResult::OAuthSuccess(creds) => {
                self.error_msg = None;
                self.credentials = creds.clone();
                if self.selected_conn < self.config.connections.len() {
                    let cname = self.config.connections[self.selected_conn].name.clone();
                    persist_alm_secrets(&cname, &self.credentials, self.remember_credentials);
                }
                self.status_msg = Some("OAuth2 SSO sign-in succeeded".to_string());
                None
            }
            #[cfg(target_arch = "wasm32")]
            AlmAsyncResult::ReqIfUploaded { filename, bytes } => {
                self.error_msg = None;
                self.pending_reqif_upload = Some((filename, bytes));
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
            if crate::vscode::is_vscode_host() && profile.provider != AlmProviderKind::ReqIf {
                wasm_bindgen_futures::spawn_local(async move {
                    let msg = match wasm_vscode_alm::host_test_connection(&profile, &creds).await {
                        Ok((status, trackers)) => AlmAsyncResult::Tested { status, trackers },
                        Err(e) => AlmAsyncResult::Error(e),
                    };
                    let _ = tx.send(msg);
                    ctx_c.request_repaint();
                });
                return;
            }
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
            if crate::vscode::is_vscode_host() && profile.provider != AlmProviderKind::ReqIf {
                wasm_bindgen_futures::spawn_local(async move {
                    let msg =
                        match wasm_vscode_alm::host_fetch_items(&profile, &creds, &mapping).await {
                            Ok(remote) => AlmAsyncResult::DiffReady(compute_sync_plan(
                                &local,
                                &remote,
                                direction,
                                &mapping,
                                profile.provider,
                                &profile.name,
                            )),
                            Err(e) => AlmAsyncResult::Error(e),
                        };
                    let _ = tx.send(msg);
                    ctx_c.request_repaint();
                });
                return;
            }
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
            if crate::vscode::is_vscode_host() && profile.provider != AlmProviderKind::ReqIf {
                let files_c = files.clone();
                let graph_c = graph.clone();
                wasm_bindgen_futures::spawn_local(async move {
                    let msg = match wasm_vscode_alm::host_execute_sync(
                        &profile, &creds, &files_c, &graph_c, &mapping, &plan,
                    )
                    .await
                    {
                        Ok(rep) => AlmAsyncResult::SyncDone(rep),
                        Err(e) => AlmAsyncResult::Error(e),
                    };
                    let _ = tx.send(msg);
                    ctx_c.request_repaint();
                });
                return;
            }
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

    fn spawn_discover_fields(&mut self, ctx: &egui::Context, ws_url: &str, tracker_id: String) {
        self.ensure_active_slots();
        let profile = self.config.connections[self.selected_conn].clone();
        let creds = self.resolved_creds(&profile);
        self.busy = true;
        self.error_msg = None;
        self.status_msg = Some("Discovering tracker fields...".into());
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let ctx_c = ctx.clone();

        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = ws_url;
            std::thread::spawn(move || {
                let outcome = (|| -> Result<Vec<AlmFieldInfo>, String> {
                    let conn = build_connector(&profile, &creds).map_err(|e| e.to_string())?;
                    conn.list_tracker_fields(&tracker_id)
                        .map_err(|e| e.to_string())
                })();
                let _ = tx.send(match outcome {
                    Ok(fields) => AlmAsyncResult::FieldsLoaded(fields),
                    Err(e) => AlmAsyncResult::Error(e),
                });
                ctx_c.request_repaint();
            });
        }

        #[cfg(target_arch = "wasm32")]
        {
            if crate::vscode::is_vscode_host() && profile.provider != AlmProviderKind::ReqIf {
                wasm_bindgen_futures::spawn_local(async move {
                    let msg = match wasm_vscode_alm::host_list_tracker_fields(
                        &profile,
                        &creds,
                        &tracker_id,
                    )
                    .await
                    {
                        Ok(fields) => AlmAsyncResult::FieldsLoaded(fields),
                        Err(e) => AlmAsyncResult::Error(e),
                    };
                    let _ = tx.send(msg);
                    ctx_c.request_repaint();
                });
                return;
            }
            let url = match derive_alm_proxy_url(ws_url, "fields") {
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
                "tracker_id": tracker_id,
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
                        match serde_json::from_slice::<AlmFieldsProxyResp>(&r.bytes) {
                            Ok(parsed) => AlmAsyncResult::FieldsLoaded(parsed.fields),
                            Err(e) => AlmAsyncResult::Error(format!("Invalid fields JSON: {e}")),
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

    #[cfg(not(target_arch = "wasm32"))]
    fn spawn_oauth_pkce_signin(&mut self, ctx: &egui::Context) {
        self.ensure_active_slots();
        let profile = self.config.connections[self.selected_conn].clone();
        let creds = self.resolved_creds(&profile);
        let session = match begin_pkce_loopback_session(&profile.auth) {
            Ok(s) => s,
            Err(e) => {
                self.error_msg = Some(e.to_string());
                return;
            }
        };
        ctx.open_url(egui::OpenUrl::new_tab(&session.auth_url));
        self.busy = true;
        self.error_msg = None;
        self.status_msg = Some("Waiting for browser OAuth2 SSO sign-in...".into());
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let ctx_c = ctx.clone();

        std::thread::spawn(move || {
            let outcome = finish_pkce_loopback_session(session, &profile.auth, &creds, 180)
                .map_err(|e| e.to_string());
            let _ = tx.send(match outcome {
                Ok(new_creds) => AlmAsyncResult::OAuthSuccess(new_creds),
                Err(e) => AlmAsyncResult::Error(e),
            });
            ctx_c.request_repaint();
        });
    }
}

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

fn field_input_with_picker(
    ui: &mut Ui,
    id_salt: &str,
    field_opt: &mut Option<String>,
    hint: &str,
    fetched: &[AlmFieldInfo],
) {
    let val = field_opt.get_or_insert_with(String::new);
    ui.horizontal(|ui| {
        ui.add(
            TextEdit::singleline(val)
                .desired_width(115.0)
                .hint_text(hint),
        );
        if !fetched.is_empty() {
            egui::ComboBox::from_id_salt(id_salt)
                .width(24.0)
                .selected_text("")
                .show_ui(ui, |ui| {
                    for f in fetched {
                        let tag = if f.custom {
                            format!("{} [custom]", f.name)
                        } else {
                            f.name.clone()
                        };
                        if ui.selectable_label(*val == f.name, tag).clicked() {
                            *val = f.name.clone();
                        }
                    }
                });
        }
    });
}

fn render_connection_tab(
    ctx: &egui::Context,
    ui: &mut Ui,
    state: &mut AlmModalState,
    modal_ctx: &AlmModalContext<'_>,
    palette: &ThemePalette,
) -> Option<AlmUiAction> {
    let AlmModalContext {
        files,
        graph,
        ws_url,
        workspace_dir,
        locale,
        ..
    } = *modal_ctx;
    let mut action = None;
    let mut trigger_test = false;
    let mut trigger_diff = false;
    let mut trigger_fields: Option<String> = None;
    #[cfg(not(target_arch = "wasm32"))]
    let mut trigger_oauth = false;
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
                        AlmAuthConfig::OAuth2 { .. } => "OAuth2 / SSO",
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
                            if ui
                                .selectable_label(
                                    matches!(conn.auth, AlmAuthConfig::OAuth2 { .. }),
                                    "OAuth2 / SSO",
                                )
                                .clicked()
                            {
                                conn.auth = AlmAuthConfig::OAuth2 {
                                    auth_url: format!(
                                        "{}/oauth/authorize",
                                        conn.base_url.trim_end_matches('/')
                                    ),
                                    token_url: format!(
                                        "{}/oauth/token",
                                        conn.base_url.trim_end_matches('/')
                                    ),
                                    client_id: "syssur".to_string(),
                                    client_secret_env: Some("CODEBEAMER_CLIENT_SECRET".into()),
                                    scopes: vec!["openid".to_string(), "profile".to_string()],
                                    use_pkce: true,
                                    redirect_port: None,
                                };
                            }
                        });
                    ui.end_row();

                    match &mut conn.auth {
                        AlmAuthConfig::Basic { username, .. } => {
                            ui.label(tr(locale, TextKey::AlmUsername));
                            if ui
                                .add(TextEdit::singleline(username).desired_width(220.0))
                                .changed()
                            {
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
                        AlmAuthConfig::OAuth2 {
                            auth_url,
                            token_url,
                            client_id,
                            scopes,
                            use_pkce,
                            ..
                        } => {
                            ui.label(tr(locale, TextKey::AlmAuthUrl));
                            ui.add(TextEdit::singleline(auth_url).desired_width(260.0));
                            ui.end_row();

                            ui.label(tr(locale, TextKey::AlmTokenUrl));
                            ui.add(TextEdit::singleline(token_url).desired_width(260.0));
                            ui.end_row();

                            ui.label(tr(locale, TextKey::AlmClientId));
                            ui.horizontal(|ui| {
                                ui.add(TextEdit::singleline(client_id).desired_width(160.0));
                                ui.checkbox(use_pkce, "PKCE (S256)");
                            });
                            ui.end_row();

                            ui.label(tr(locale, TextKey::AlmScopes));
                            let mut scope_str = scopes.join(" ");
                            if ui
                                .add(
                                    TextEdit::singleline(&mut scope_str)
                                        .desired_width(260.0)
                                        .hint_text("openid profile cb:read"),
                                )
                                .changed()
                            {
                                *scopes = scope_str
                                    .split(|c: char| c.is_whitespace() || c == ',')
                                    .filter(|s| !s.is_empty())
                                    .map(str::to_string)
                                    .collect();
                            }
                            ui.end_row();

                            ui.label(tr(locale, TextKey::AlmToken));
                            ui.horizontal(|ui| {
                                #[cfg(not(target_arch = "wasm32"))]
                                if ui
                                    .add_enabled(
                                        !state.busy,
                                        egui::Button::new(tr(locale, TextKey::AlmOAuthSignIn)),
                                    )
                                    .clicked()
                                {
                                    trigger_oauth = true;
                                }
                                let tok = state.credentials.token.get_or_insert_with(String::new);
                                ui.add(
                                    TextEdit::singleline(tok)
                                        .password(!state.show_secret)
                                        .desired_width(160.0)
                                        .hint_text("access token"),
                                );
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
                .add_enabled(
                    !state.busy,
                    egui::Button::new(tr(locale, TextKey::AlmTestConnection)),
                )
                .clicked()
            {
                trigger_test = true;
            }
            if ui
                .add_enabled(
                    !state.busy,
                    egui::Button::new(tr(locale, TextKey::AlmPreviewDiff)),
                )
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
            if ui
                .small_button(tr(locale, TextKey::AlmAddTracker))
                .clicked()
            {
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

        let conn_provider = state.config.connections[c_idx].provider;
        let fetched_fields = state.fetched_fields.clone();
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
                        ui.horizontal(|ui| {
                            ui.add(
                                TextEdit::singleline(&mut mapping.tracker_id).desired_width(90.0),
                            );
                            if conn_provider == AlmProviderKind::Codebeamer
                                && ui
                                    .add_enabled(
                                        !state.busy && !mapping.tracker_id.trim().is_empty(),
                                        egui::Button::new(tr(locale, TextKey::AlmDiscoverFields))
                                            .small(),
                                    )
                                    .clicked()
                            {
                                trigger_fields = Some(mapping.tracker_id.trim().to_string());
                            }
                        });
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
                        ui.add(
                            TextEdit::singleline(&mut mapping.target_package).desired_width(150.0),
                        );
                        ui.end_row();

                        ui.label("SysML ID Field:");
                        field_input_with_picker(
                            ui,
                            "alm_sysml_id_cf_pick",
                            &mut mapping.sysml_id_field,
                            "optional custom field",
                            &fetched_fields,
                        );
                        ui.label("Require Field:");
                        field_input_with_picker(
                            ui,
                            "alm_req_cf_pick",
                            &mut mapping.require_constraint_field,
                            "optional custom field",
                            &fetched_fields,
                        );
                        ui.end_row();

                        ui.label("Assume Field:");
                        field_input_with_picker(
                            ui,
                            "alm_assume_cf_pick",
                            &mut mapping.assume_constraint_field,
                            "optional custom field",
                            &fetched_fields,
                        );
                        ui.label("Expr Field:");
                        field_input_with_picker(
                            ui,
                            "alm_expr_cf_pick",
                            &mut mapping.constraint_expr_field,
                            "Constraint expr field",
                            &fetched_fields,
                        );
                        ui.end_row();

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
                    &mut mapping.sysml_id_field,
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
            #[cfg(target_arch = "wasm32")]
            if ui.button(tr(locale, TextKey::AlmReqifImport)).clicked() {
                let (tx, rx) = mpsc::channel();
                state.rx = Some(rx);
                state.busy = true;
                let ctx_c = ctx.clone();
                if let Err(err) = crate::io::trigger_browser_file_upload_bytes(
                    ".reqif,.reqifz,.xml",
                    move |res| {
                        let msg = match res {
                            Ok((filename, bytes)) => {
                                AlmAsyncResult::ReqIfUploaded { filename, bytes }
                            }
                            Err(e) => AlmAsyncResult::Error(e),
                        };
                        let _ = tx.send(msg);
                        ctx_c.request_repaint();
                    },
                ) {
                    state.busy = false;
                    state.rx = None;
                    state.error_msg = Some(err);
                }
            }
        });

        #[cfg(target_arch = "wasm32")]
        {
            ui.collapsing("Paste ReqIF XML...", |ui| {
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
                    let mapping =
                        state.config.connections[c_idx].trackers[state.selected_tracker].clone();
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
    if let Some(tid) = trigger_fields {
        state.spawn_discover_fields(ctx, ws_url, tid);
    }
    #[cfg(not(target_arch = "wasm32"))]
    if trigger_oauth {
        state.spawn_oauth_pkce_signin(ctx);
    }
    action
}

fn render_preview_tab(
    ctx: &egui::Context,
    ui: &mut Ui,
    state: &mut AlmModalState,
    modal_ctx: &AlmModalContext<'_>,
    palette: &ThemePalette,
) {
    let AlmModalContext {
        files,
        graph,
        ws_url,
        locale,
        ..
    } = *modal_ctx;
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
            .add_enabled(
                !state.busy,
                egui::Button::new(tr(locale, TextKey::AlmPreviewDiff)),
            )
            .clicked()
        {
            trigger_diff = true;
        }
        let has_selected = state.plan.as_ref().is_some_and(|p| {
            p.items
                .iter()
                .any(|i| i.selected && i.action != SyncActionKind::Unchanged)
        });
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
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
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
                                },
                            );
                        }
                    });
                }
            });
    } else {
        ui.label(
            RichText::new(
                "Run Preview Diff to inspect local vs remote requirements and constraints.",
            )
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
        let path = rfd::FileDialog::new()
            .set_file_name("syssur-requirements.reqifz")
            .add_filter("ReqIF Archive", &["reqifz", "reqif"])
            .save_file()?;
        let as_reqifz = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("reqifz"));
        match export_reqif_bytes(&records, "Syssur SysML v2 Export", as_reqifz).and_then(|b| {
            std::fs::write(&path, b).map_err(|e| syssur_alm::AlmError::Io(e.to_string()))
        }) {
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
                if let Err(e) =
                    crate::io::trigger_browser_download_bytes("syssur-requirements.reqifz", &bytes)
                {
                    state.error_msg = Some(e);
                    None
                } else {
                    let msg = format!(
                        "Exported {} items to syssur-requirements.reqifz",
                        records.len()
                    );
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
    let mapping =
        state.config.connections[state.selected_conn].trackers[state.selected_tracker].clone();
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

#[cfg(target_arch = "wasm32")]
mod wasm_vscode_alm {
    use crate::vscode::host_http_fetch;
    use serde_json::{json, Value};
    use std::collections::BTreeMap;
    use syssur_alm::codebeamer::{
        encode_create_item_body, encode_update_item_body, parse_single_item_json,
        parse_tracker_items_json, parse_trackers_json,
    };
    use syssur_alm::oslc::{
        encode_oslc_resource_jsonld, parse_oslc_catalog_and_sp, parse_oslc_resources, OslcDiscovery,
    };
    use syssur_alm::{
        build_auth_header, parse_tracker_fields_json, plan_sysml_edits, AlmConnectionProfile,
        AlmCredentials, AlmFieldInfo, AlmItemKind, AlmProviderKind, AlmRecord, AlmTrackerInfo,
        AppliedItemUpdate, ConflictResolution, SyncActionKind, SyncExecutionReport, SyncPlan,
        TrackerMapping,
    };
    use syssur_model::DefinitionGraph;

    fn cb_base_url(profile: &AlmConnectionProfile) -> Result<String, String> {
        let base = profile.base_url.trim().trim_end_matches('/');
        if base.is_empty() {
            return Err("Codebeamer base URL cannot be empty".to_string());
        }
        Ok(base.to_string())
    }

    async fn cb_send_json(
        profile: &AlmConnectionProfile,
        creds: &AlmCredentials,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Result<String, String> {
        let url = if path.starts_with("http://") || path.starts_with("https://") {
            path.to_string()
        } else {
            format!("{}{}", cb_base_url(profile)?, path)
        };
        let mut headers = vec![("Accept".to_string(), "application/json".to_string())];
        if let Some((k, v)) = build_auth_header(&profile.auth, creds) {
            headers.push((k, v));
        }
        let body_str = match body {
            Some(val) => {
                headers.push(("Content-Type".to_string(), "application/json".to_string()));
                Some(serde_json::to_string(&val).map_err(|e| format!("Encode JSON failed: {e}"))?)
            }
            None => None,
        };
        let (_, resp_body, _) = host_http_fetch(method, &url, headers, body_str).await?;
        Ok(resp_body)
    }

    fn oslc_catalog_url(profile: &AlmConnectionProfile) -> Result<String, String> {
        let cat = profile
            .oslc_catalog_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(profile.base_url.trim());
        if cat.is_empty() {
            return Err("OSLC Catalog / Base URL cannot be empty".to_string());
        }
        Ok(cat.to_string())
    }

    async fn oslc_fetch_rdf(
        profile: &AlmConnectionProfile,
        creds: &AlmCredentials,
        url: &str,
    ) -> Result<(String, Option<String>), String> {
        let mut headers = vec![
            (
                "Accept".to_string(),
                "application/ld+json, application/rdf+xml;q=0.9, text/turtle;q=0.8".to_string(),
            ),
            ("OSLC-Core-Version".to_string(), "2.0".to_string()),
        ];
        if let Some((k, v)) = build_auth_header(&profile.auth, creds) {
            headers.push((k, v));
        }
        let (_, body, ctype) = host_http_fetch("GET", url, headers, None).await?;
        Ok((body, ctype))
    }

    async fn oslc_discover(
        profile: &AlmConnectionProfile,
        creds: &AlmCredentials,
    ) -> Result<OslcDiscovery, String> {
        let cat_url = oslc_catalog_url(profile)?;
        let (body, ctype) = oslc_fetch_rdf(profile, creds, &cat_url).await?;
        let mut disc = parse_oslc_catalog_and_sp(&body, ctype.as_deref());
        if disc.query_bases.is_empty() && !disc.service_provider_urls.is_empty() {
            for sp_url in disc.service_provider_urls.clone() {
                if let Ok((sp_body, sp_ctype)) = oslc_fetch_rdf(profile, creds, &sp_url).await {
                    let sp_disc = parse_oslc_catalog_and_sp(&sp_body, sp_ctype.as_deref());
                    disc.query_bases.extend(sp_disc.query_bases);
                    disc.creation_factories.extend(sp_disc.creation_factories);
                }
            }
        }
        Ok(disc)
    }

    pub async fn host_test_connection(
        profile: &AlmConnectionProfile,
        creds: &AlmCredentials,
    ) -> Result<(String, Vec<AlmTrackerInfo>), String> {
        match profile.provider {
            AlmProviderKind::Codebeamer => {
                let path = match profile.project_id.as_deref().map(str::trim) {
                    Some(pid) if !pid.is_empty() => format!("/v3/projects/{pid}"),
                    _ => "/v3/projects".to_string(),
                };
                let body = cb_send_json(profile, creds, "GET", &path, None).await?;
                let val: Value = serde_json::from_str(&body)
                    .map_err(|e| format!("Invalid Codebeamer project response: {e}"))?;
                let status = if let Some(name) = val.get("name").and_then(Value::as_str) {
                    format!("Connected to Codebeamer project '{name}'")
                } else if let Some(arr) = val.as_array() {
                    format!("Connected to Codebeamer ({} projects visible)", arr.len())
                } else {
                    "Connected to Codebeamer REST API v3".to_string()
                };
                let trackers = if let Some(pid) = profile
                    .project_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    match cb_send_json(
                        profile,
                        creds,
                        "GET",
                        &format!("/v3/projects/{pid}/trackers"),
                        None,
                    )
                    .await
                    {
                        Ok(tbody) => parse_trackers_json(&tbody).unwrap_or_default(),
                        Err(_) => Vec::new(),
                    }
                } else {
                    Vec::new()
                };
                Ok((status, trackers))
            }
            AlmProviderKind::Oslc => {
                let disc = oslc_discover(profile, creds).await?;
                let status = format!(
                    "Connected to OSLC endpoint ({} service providers, {} query capabilities)",
                    disc.service_provider_urls.len(),
                    disc.query_bases.len()
                );
                let trackers = if disc.query_bases.is_empty() {
                    vec![AlmTrackerInfo {
                        id: oslc_catalog_url(profile)?,
                        name: "OSLC Query Base".to_string(),
                        key: Some("OSLC".to_string()),
                        item_kind_hint: AlmItemKind::Requirement,
                    }]
                } else {
                    disc.query_bases
                        .into_iter()
                        .map(|(name, url)| AlmTrackerInfo {
                            id: url,
                            name,
                            key: Some("OSLC".to_string()),
                            item_kind_hint: AlmItemKind::Requirement,
                        })
                        .collect()
                };
                Ok((status, trackers))
            }
            AlmProviderKind::ReqIf => {
                Err("ReqIF uses local .reqif/.reqifz file upload rather than HTTP.".to_string())
            }
        }
    }

    pub async fn host_list_tracker_fields(
        profile: &AlmConnectionProfile,
        creds: &AlmCredentials,
        tracker_id: &str,
    ) -> Result<Vec<AlmFieldInfo>, String> {
        match profile.provider {
            AlmProviderKind::Codebeamer => {
                let tid = tracker_id.trim();
                if tid.is_empty() {
                    return Err("Tracker ID cannot be empty".to_string());
                }
                let body = cb_send_json(
                    profile,
                    creds,
                    "GET",
                    &format!("/v3/trackers/{tid}/fields"),
                    None,
                )
                .await?;
                parse_tracker_fields_json(&body).map_err(|e| e.to_string())
            }
            AlmProviderKind::Oslc | AlmProviderKind::ReqIf => Ok(Vec::new()),
        }
    }

    pub async fn host_fetch_items(
        profile: &AlmConnectionProfile,
        creds: &AlmCredentials,
        mapping: &TrackerMapping,
    ) -> Result<Vec<AlmRecord>, String> {
        match profile.provider {
            AlmProviderKind::Codebeamer => {
                let tid = mapping.tracker_id.trim();
                if tid.is_empty() {
                    return Err("Tracker ID cannot be empty".to_string());
                }
                let base = cb_base_url(profile)?;
                let query_str = match mapping.cbql_filter.as_deref().map(str::trim) {
                    Some(flt) if !flt.is_empty() => format!("tracker.id = {tid} AND ({flt})"),
                    _ => format!("tracker.id = {tid}"),
                };
                let mut all = Vec::new();
                let mut page = 1usize;
                let page_size = 100usize;
                let mut use_rest_fallback = false;

                loop {
                    let body = if !use_rest_fallback {
                        let payload = json!({
                            "page": page,
                            "pageSize": page_size,
                            "queryString": query_str,
                        });
                        match cb_send_json(profile, creds, "POST", "/v3/items/query", Some(payload))
                            .await
                        {
                            Ok(b) => b,
                            Err(err)
                                if err.starts_with("HTTP 404:") || err.starts_with("HTTP 405:") =>
                            {
                                use_rest_fallback = true;
                                cb_send_json(
                                    profile,
                                    creds,
                                    "GET",
                                    &format!(
                                        "/v3/trackers/{tid}/items?page={page}&pageSize={page_size}"
                                    ),
                                    None,
                                )
                                .await?
                            }
                            Err(e) => return Err(e),
                        }
                    } else {
                        cb_send_json(
                            profile,
                            creds,
                            "GET",
                            &format!("/v3/trackers/{tid}/items?page={page}&pageSize={page_size}"),
                            None,
                        )
                        .await?
                    };

                    let (mut batch, total) = parse_tracker_items_json(&body, &base, mapping)
                        .map_err(|e| e.to_string())?;
                    let count = batch.len();
                    all.append(&mut batch);
                    let done_by_total = total.is_some_and(|t| all.len() >= t);
                    if count < page_size || done_by_total {
                        break;
                    }
                    page += 1;
                }
                Ok(all)
            }
            AlmProviderKind::Oslc => {
                let query_url = if mapping.tracker_id.starts_with("http://")
                    || mapping.tracker_id.starts_with("https://")
                {
                    mapping.tracker_id.clone()
                } else {
                    let disc = oslc_discover(profile, creds).await?;
                    match disc.query_bases.first() {
                        Some((_, u)) => u.clone(),
                        None => oslc_catalog_url(profile)?,
                    }
                };
                let (body, ctype) = oslc_fetch_rdf(profile, creds, &query_url).await?;
                parse_oslc_resources(&body, ctype.as_deref(), &mapping.tracker_id)
                    .map_err(|e| e.to_string())
            }
            AlmProviderKind::ReqIf => Err("ReqIF does not support HTTP fetch.".to_string()),
        }
    }

    async fn host_create_item(
        profile: &AlmConnectionProfile,
        creds: &AlmCredentials,
        mapping: &TrackerMapping,
        record: &AlmRecord,
    ) -> Result<AlmRecord, String> {
        match profile.provider {
            AlmProviderKind::Codebeamer => {
                let tid = mapping.tracker_id.trim();
                if tid.is_empty() {
                    return Err("Tracker ID cannot be empty".to_string());
                }
                let base = cb_base_url(profile)?;
                let payload = encode_create_item_body(record, mapping);
                let resp = cb_send_json(
                    profile,
                    creds,
                    "POST",
                    &format!("/v3/trackers/{tid}/items"),
                    Some(payload),
                )
                .await?;
                parse_single_item_json(&resp, &base, mapping).map_err(|e| e.to_string())
            }
            AlmProviderKind::Oslc => {
                let disc = oslc_discover(profile, creds).await?;
                let cf_url = disc
                    .creation_factories
                    .first()
                    .map(|(_, u)| u.clone())
                    .ok_or_else(|| {
                        "OSLC Service Provider exposes no CreationFactory".to_string()
                    })?;
                let mut headers = vec![
                    (
                        "Content-Type".to_string(),
                        "application/ld+json".to_string(),
                    ),
                    ("Accept".to_string(), "application/ld+json".to_string()),
                    ("OSLC-Core-Version".to_string(), "2.0".to_string()),
                ];
                if let Some((k, v)) = build_auth_header(&profile.auth, creds) {
                    headers.push((k, v));
                }
                let body_str = serde_json::to_string(&encode_oslc_resource_jsonld(record))
                    .map_err(|e| format!("Encode OSLC JSON-LD failed: {e}"))?;
                let (_, resp_body, ctype) =
                    host_http_fetch("POST", &cf_url, headers, Some(body_str)).await?;
                parse_oslc_resources(&resp_body, ctype.as_deref(), &mapping.tracker_id)
                    .map_err(|e| e.to_string())?
                    .into_iter()
                    .next()
                    .ok_or_else(|| "OSLC create returned no resource".to_string())
            }
            AlmProviderKind::ReqIf => Err("ReqIF create not supported over HTTP".to_string()),
        }
    }

    async fn host_update_item(
        profile: &AlmConnectionProfile,
        creds: &AlmCredentials,
        mapping: &TrackerMapping,
        record: &AlmRecord,
    ) -> Result<AlmRecord, String> {
        match profile.provider {
            AlmProviderKind::Codebeamer => {
                let iid = record.external_id.trim();
                if iid.is_empty() {
                    return Err("Item external_id cannot be empty for update".to_string());
                }
                let base = cb_base_url(profile)?;
                let payload = encode_update_item_body(record, mapping);
                let resp = cb_send_json(
                    profile,
                    creds,
                    "PUT",
                    &format!("/v3/items/{iid}"),
                    Some(payload),
                )
                .await?;
                parse_single_item_json(&resp, &base, mapping).map_err(|e| e.to_string())
            }
            AlmProviderKind::Oslc => {
                let target_url = record
                    .url
                    .clone()
                    .filter(|s| s.starts_with("http://") || s.starts_with("https://"))
                    .ok_or_else(|| "OSLC update requires resource URL".to_string())?;
                let mut headers = vec![
                    (
                        "Content-Type".to_string(),
                        "application/ld+json".to_string(),
                    ),
                    ("Accept".to_string(), "application/ld+json".to_string()),
                    ("OSLC-Core-Version".to_string(), "2.0".to_string()),
                ];
                if let Some((k, v)) = build_auth_header(&profile.auth, creds) {
                    headers.push((k, v));
                }
                let body_str = serde_json::to_string(&encode_oslc_resource_jsonld(record))
                    .map_err(|e| format!("Encode OSLC JSON-LD failed: {e}"))?;
                let (_, resp_body, ctype) =
                    host_http_fetch("PUT", &target_url, headers, Some(body_str)).await?;
                parse_oslc_resources(&resp_body, ctype.as_deref(), &mapping.tracker_id)
                    .map_err(|e| e.to_string())?
                    .into_iter()
                    .next()
                    .ok_or_else(|| "OSLC update returned no resource".to_string())
            }
            AlmProviderKind::ReqIf => Err("ReqIF update not supported over HTTP".to_string()),
        }
    }

    pub async fn host_execute_sync(
        profile: &AlmConnectionProfile,
        creds: &AlmCredentials,
        files: &BTreeMap<String, String>,
        graph: &DefinitionGraph,
        mapping: &TrackerMapping,
        plan: &SyncPlan,
    ) -> Result<SyncExecutionReport, String> {
        let mut report = SyncExecutionReport::default();
        let mut local_updates = Vec::new();

        for item in &plan.items {
            if !item.selected || item.action == SyncActionKind::Unchanged {
                continue;
            }
            let effective = match item.action {
                SyncActionKind::Conflict => match item.resolution {
                    ConflictResolution::Skip => {
                        report.skipped += 1;
                        continue;
                    }
                    ConflictResolution::KeepLocal => SyncActionKind::PushUpdate,
                    ConflictResolution::TakeRemote => SyncActionKind::PullUpdate,
                },
                other => other,
            };

            match effective {
                SyncActionKind::PullCreate => {
                    if let Some(ref rem) = item.remote {
                        report.pulled_created += 1;
                        local_updates.push(AppliedItemUpdate {
                            element_id: None,
                            element_span: None,
                            alm_meta_span: None,
                            is_usage: mapping.is_usage,
                            record: rem.clone(),
                            overwrite_content: true,
                        });
                    }
                }
                SyncActionKind::PullUpdate => {
                    if let (Some(loc), Some(rem)) = (&item.local, &item.remote) {
                        report.pulled_updated += 1;
                        local_updates.push(AppliedItemUpdate {
                            element_id: Some(loc.element_id.clone()),
                            element_span: Some(loc.span.clone()),
                            alm_meta_span: loc.alm_meta_span.clone(),
                            is_usage: loc.is_usage,
                            record: rem.clone(),
                            overwrite_content: true,
                        });
                    }
                }
                SyncActionKind::PushCreate => {
                    if let Some(loc) = &item.local {
                        let created =
                            host_create_item(profile, creds, mapping, &loc.record).await?;
                        report.pushed_created += 1;
                        local_updates.push(AppliedItemUpdate {
                            element_id: Some(loc.element_id.clone()),
                            element_span: Some(loc.span.clone()),
                            alm_meta_span: loc.alm_meta_span.clone(),
                            is_usage: loc.is_usage,
                            record: created,
                            overwrite_content: false,
                        });
                    }
                }
                SyncActionKind::PushUpdate => {
                    if let (Some(loc), Some(rem)) = (&item.local, &item.remote) {
                        let mut to_push = loc.record.clone();
                        to_push.external_id = rem.external_id.clone();
                        to_push.url = rem.url.clone().or(to_push.url);
                        let updated = host_update_item(profile, creds, mapping, &to_push).await?;
                        report.pushed_updated += 1;
                        local_updates.push(AppliedItemUpdate {
                            element_id: Some(loc.element_id.clone()),
                            element_span: Some(loc.span.clone()),
                            alm_meta_span: loc.alm_meta_span.clone(),
                            is_usage: loc.is_usage,
                            record: updated,
                            overwrite_content: false,
                        });
                    }
                }
                SyncActionKind::Conflict | SyncActionKind::Unchanged => {}
            }
        }

        if !local_updates.is_empty() {
            report.text_edits =
                plan_sysml_edits(files, graph, mapping, profile.provider, &local_updates)
                    .map_err(|e| e.to_string())?;
        }
        Ok(report)
    }
}
