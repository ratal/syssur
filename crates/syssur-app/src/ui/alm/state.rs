use super::*;
use syssur_alm::AlmError;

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
pub(super) struct AlmTestProxyResp {
    status_message: String,
    #[serde(default)]
    trackers: Vec<AlmTrackerInfo>,
}

#[cfg(target_arch = "wasm32")]
#[derive(Deserialize)]
pub(super) struct AlmFieldsProxyResp {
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
    pub(super) rx: Option<mpsc::Receiver<AlmAsyncResult>>,
}

impl Default for AlmModalState {
    fn default() -> Self {
        let profile = AlmConnectionProfile::default();
        let (secrets, secrets_error) = match load_alm_secrets_initial() {
            Ok(secrets) => (secrets, None),
            Err(e) => (AlmSecretStore::default(), Some(e.to_string())),
        };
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
            error_msg: secrets_error,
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

pub(super) fn load_alm_secrets_initial() -> Result<AlmSecretStore, AlmError> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        AlmSecretStore::load_default_result()
    }
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(storage) = web_sys::window().and_then(|w| w.session_storage().ok().flatten()) {
            let raw = storage
                .get_item("syssur_alm_secrets_v1")
                .map_err(|_| AlmError::Io("Read ALM sessionStorage failed".to_string()))?;
            if let Some(raw) = raw {
                return serde_json::from_str(&raw)
                    .map_err(|e| AlmError::Parse(format!("Parse ALM session secrets: {e}")));
            }
        }
        Ok(AlmSecretStore::default())
    }
}

pub(super) fn persist_alm_secrets(
    conn_name: &str,
    creds: &AlmCredentials,
    remember: bool,
) -> Result<(), AlmError> {
    let mut store = load_alm_secrets_initial()?;
    if remember {
        store.entries.insert(conn_name.to_string(), creds.clone());
    } else {
        store.entries.remove(conn_name);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        store.save_default()
    }
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(storage) = web_sys::window().and_then(|w| w.session_storage().ok().flatten()) {
            let raw = serde_json::to_string(&store)
                .map_err(|e| AlmError::Parse(format!("Serialize ALM session secrets: {e}")))?;
            storage
                .set_item("syssur_alm_secrets_v1", &raw)
                .map_err(|_| AlmError::Io("Write ALM sessionStorage failed".to_string()))?;
        }
        Ok(())
    }
}

#[cfg(target_arch = "wasm32")]
pub(super) fn derive_alm_proxy_url(ws_url: &str, endpoint: &str) -> Result<String, String> {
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
                match AlmWorkspaceConfig::load_from_workspace(dir) {
                    Ok(loaded) if !loaded.connections.is_empty() => {
                        self.config = loaded;
                        self.selected_conn = 0;
                        self.selected_tracker = 0;
                        let cname = self.config.connections[0].name.clone();
                        match AlmSecretStore::load_default_result() {
                            Ok(secrets) => {
                                self.credentials = secrets.resolve_credentials(
                                    &self.config.connections[0],
                                    &AlmCredentials::default(),
                                );
                                self.remember_credentials = secrets.entries.contains_key(&cname);
                            }
                            Err(e) => self.error_msg = Some(e.to_string()),
                        }
                    }
                    Ok(_) => {}
                    Err(e) => self.error_msg = Some(e.to_string()),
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
                    if let Err(e) =
                        persist_alm_secrets(&cname, &self.credentials, self.remember_credentials)
                    {
                        self.error_msg = Some(e.to_string());
                    }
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

    pub(super) fn resolved_creds(&mut self, profile: &AlmConnectionProfile) -> AlmCredentials {
        match load_alm_secrets_initial() {
            Ok(store) => store.resolve_credentials(profile, &self.credentials),
            Err(e) => {
                self.error_msg = Some(e.to_string());
                self.credentials.clone()
            }
        }
    }

    pub(super) fn spawn_test_connection(&mut self, ctx: &egui::Context, ws_url: &str) {
        self.ensure_active_slots();
        self.error_msg = None;
        let profile = self.config.connections[self.selected_conn].clone();
        let creds = self.resolved_creds(&profile);
        if let Err(e) =
            persist_alm_secrets(&profile.name, &self.credentials, self.remember_credentials)
        {
            self.error_msg = Some(e.to_string());
            self.busy = false;
            return;
        }
        self.busy = true;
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
                    let trackers = conn.list_trackers().map_err(|e| e.to_string())?;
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
            req.body = match serde_json::to_vec(&body) {
                Ok(body) => body,
                Err(e) => {
                    self.busy = false;
                    self.rx = None;
                    self.error_msg = Some(format!("Serialize ALM proxy request failed: {e}"));
                    return;
                }
            };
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

    pub(super) fn spawn_preview_diff(
        &mut self,
        ctx: &egui::Context,
        files: &BTreeMap<String, String>,
        graph: &DefinitionGraph,
        ws_url: &str,
    ) {
        self.ensure_active_slots();
        self.error_msg = None;
        let profile = self.config.connections[self.selected_conn].clone();
        let mapping = profile.trackers[self.selected_tracker].clone();
        let creds = self.resolved_creds(&profile);
        if let Err(e) =
            persist_alm_secrets(&profile.name, &self.credentials, self.remember_credentials)
        {
            self.error_msg = Some(e.to_string());
            self.busy = false;
            return;
        }
        let direction = self.direction;
        let local = extract_local_alm_records(graph, &mapping);

        self.busy = true;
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
            req.body = match serde_json::to_vec(&body) {
                Ok(body) => body,
                Err(e) => {
                    self.busy = false;
                    self.rx = None;
                    self.error_msg = Some(format!("Serialize ALM proxy request failed: {e}"));
                    return;
                }
            };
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

    pub(super) fn spawn_execute_sync(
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
            req.body = match serde_json::to_vec(&body) {
                Ok(body) => body,
                Err(e) => {
                    self.busy = false;
                    self.rx = None;
                    self.error_msg = Some(format!("Serialize ALM proxy request failed: {e}"));
                    return;
                }
            };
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

    pub(super) fn spawn_discover_fields(
        &mut self,
        ctx: &egui::Context,
        ws_url: &str,
        tracker_id: String,
    ) {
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
            req.body = match serde_json::to_vec(&body) {
                Ok(body) => body,
                Err(e) => {
                    self.busy = false;
                    self.rx = None;
                    self.error_msg = Some(format!("Serialize ALM proxy request failed: {e}"));
                    return;
                }
            };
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
    pub(super) fn spawn_oauth_pkce_signin(&mut self, ctx: &egui::Context) {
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
