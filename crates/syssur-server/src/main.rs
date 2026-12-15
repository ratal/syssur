//! `syssur-server`: Axum HTTP + WebSocket hub multiplexing per-file Loro CRDT
//! deltas with bidirectional `VersionVector` handshake, SQLite persistence,
//! and pure `.sysml` Git snapshot commits.

mod alm_automation;
mod alm_proxy;
mod oslc;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{FromRequestParts, Path, State};
use axum::http::request::Parts;
use axum::http::{header, HeaderName, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use syssur_auth::{AuthConfig, TokenValidator, UserIdentity};
use syssur_collab::{color_for_user_id, ProjectCollab, SyncMessage};
use syssur_lang::eval::{evaluate_expression, verify_workspace_with_solver};
use syssur_lang::SysmlEngine;
use syssur_store::forge::{sync_forge_permissions, ForgePermissionSyncResult, ForgeSyncConfig};
use syssur_store::git_deps::{
    discover_dependencies, resolve_dependencies, GitDependencySpec, DEFAULT_MAX_DEPTH,
};
use syssur_store::{ProjectStore, SqliteStore, StoredFileSnapshot};
use tokio::sync::{broadcast, mpsc, Mutex};
use tracing::{info, warn};

struct RoomState {
    collab: Mutex<ProjectCollab>,
    tx: broadcast::Sender<String>,
    sessions: Mutex<HashMap<u64, UserIdentity>>,
    next_session_id: AtomicU64,
}

pub(crate) type AlmSyncLockMap = HashMap<(String, String), Arc<Mutex<()>>>;

#[derive(Clone)]
pub(crate) struct AppState {
    pub(crate) store: SqliteStore,
    pub(crate) git_root: PathBuf,
    pub(crate) deps_cache: PathBuf,
    pub(crate) auth: TokenValidator,
    pub(crate) synced_permissions: Arc<Mutex<HashMap<String, ForgePermissionSyncResult>>>,
    pub(crate) rooms: Arc<Mutex<HashMap<String, Arc<RoomState>>>>,
    pub(crate) trs_log: Arc<Mutex<HashMap<String, oslc::TrsState>>>,
    pub(crate) alm_registry:
        Arc<Mutex<HashMap<(String, String), alm_automation::AlmRegisteredConnection>>>,
    pub(crate) alm_runs: Arc<Mutex<Vec<alm_automation::AlmSyncRunRecord>>>,
    pub(crate) alm_sync_locks: Arc<Mutex<AlmSyncLockMap>>,
}

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    service: &'static str,
    auth_mode: &'static str,
    version: &'static str,
    git_sha: &'static str,
    build_date: &'static str,
}

/// Extractor authenticating HTTP and WebSocket upgrade requests via `TokenValidator`.
pub(crate) struct AuthenticatedUser(pub(crate) UserIdentity);

impl FromRequestParts<AppState> for AuthenticatedUser {
    type Rejection = Response;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let auth_header = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok());
        let query_token = parts.uri.query().and_then(|q| {
            extract_query_param(q, "access_token").or_else(|| extract_query_param(q, "token"))
        });

        match state
            .auth
            .authenticate_request(auth_header, query_token.as_deref())
            .await
        {
            Ok(identity) => Ok(AuthenticatedUser(identity)),
            Err(err) => {
                let mut resp = (
                    StatusCode::UNAUTHORIZED,
                    Json(serde_json::json!({
                        "error": "unauthorized",
                        "message": err.to_string(),
                    })),
                )
                    .into_response();
                resp.headers_mut().insert(
                    header::WWW_AUTHENTICATE,
                    HeaderValue::from_static("Bearer realm=\"syssur\""),
                );
                Err(with_cors(resp))
            }
        }
    }
}

fn extract_query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=')?;
        if k == key {
            return Some(percent_decode(v));
        }
    }
    None
}

fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = &raw[i + 1..i + 3];
            if let Ok(b) = u8::from_str_radix(hex, 16) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        if bytes[i] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[i]);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

#[tokio::main]
async fn main() {
    if let Some(arg) = std::env::args().nth(1) {
        if arg == "--version" {
            println!("syssur-server {}", syssur_model::version::LONG_VERSION);
            return;
        }
        if arg == "-V" {
            println!("syssur-server {}", syssur_model::version::APP_VERSION);
            return;
        }
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "syssur_server=info".into()),
        )
        .init();

    let db_url = std::env::var("SYSSUR_DB").unwrap_or_else(|_| "sqlite::memory:".to_string());
    let git_root = PathBuf::from(
        std::env::var("SYSSUR_GIT_DIR").unwrap_or_else(|_| ".syssur-repos".to_string()),
    );
    let deps_cache = PathBuf::from(
        std::env::var("SYSSUR_DEPS_CACHE").unwrap_or_else(|_| ".syssur-deps-cache".to_string()),
    );
    let auth_config = AuthConfig::from_env().expect("load OIDC/JWT auth config");
    let auth = TokenValidator::new(auth_config).expect("initialize TokenValidator");
    info!(
        auth_mode = auth.mode().as_str(),
        issuer = ?auth.config().issuer,
        "initialized syssur-server auth"
    );

    let store = SqliteStore::connect(&db_url)
        .await
        .expect("connect sqlite store");

    let app = build_router_with_auth(store, git_root, deps_cache, auth);

    let addr = std::env::var("SYSSUR_ADDR").unwrap_or_else(|_| "127.0.0.1:8090".to_string());
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .expect("bind tcp listener");
    info!(
        version = syssur_model::version::APP_VERSION,
        git_sha = syssur_model::version::GIT_SHA,
        "syssur-server listening on http://{addr}"
    );
    axum::serve(listener, app).await.expect("serve axum");
}

#[cfg(test)]
fn build_router(store: SqliteStore, git_root: PathBuf) -> Router {
    let deps_cache = git_root.join(".deps-cache");
    build_router_with_cache(store, git_root, deps_cache)
}

#[cfg(test)]
fn build_router_with_cache(store: SqliteStore, git_root: PathBuf, deps_cache: PathBuf) -> Router {
    build_router_with_auth(store, git_root, deps_cache, TokenValidator::disabled())
}

fn build_router_with_auth(
    store: SqliteStore,
    git_root: PathBuf,
    deps_cache: PathBuf,
    auth: TokenValidator,
) -> Router {
    let mut init_alm_registry = HashMap::new();
    if let Ok(cfg_path) = std::env::var("SYSSUR_ALM_CONFIG") {
        let p = PathBuf::from(cfg_path.trim());
        if let Ok(raw) = std::fs::read_to_string(&p) {
            if let Ok(cfg) = syssur_alm::AlmWorkspaceConfig::from_json_str(&raw) {
                for profile in cfg.connections {
                    if let Some(ref auto) = profile.automation {
                        if auto.enabled {
                            let pid = auto
                                .project_id
                                .clone()
                                .or_else(|| profile.project_id.clone())
                                .unwrap_or_else(|| "default".to_string());
                            init_alm_registry.insert(
                                (pid.clone(), profile.name.clone()),
                                alm_automation::AlmRegisteredConnection {
                                    project_id: pid,
                                    profile,
                                    credentials: syssur_alm::AlmCredentials::default(),
                                    last_run_unix: None,
                                },
                            );
                        }
                    }
                }
            }
        }
    }

    let state = AppState {
        store,
        git_root,
        deps_cache,
        auth,
        synced_permissions: Arc::new(Mutex::new(HashMap::new())),
        rooms: Arc::new(Mutex::new(HashMap::new())),
        trs_log: Arc::new(Mutex::new(HashMap::new())),
        alm_registry: Arc::new(Mutex::new(init_alm_registry)),
        alm_runs: Arc::new(Mutex::new(Vec::new())),
        alm_sync_locks: Arc::new(Mutex::new(HashMap::new())),
    };
    alm_automation::spawn_alm_scheduler(state.clone());

    Router::new()
        .route("/health", get(health))
        .route("/ws/projects/{project_id}", get(ws_handler))
        .route("/api/v1/auth/me", get(api_auth_me).options(cors_preflight))
        .route(
            "/api/v1/projects/{project_id}/sessions",
            get(api_project_sessions).options(cors_preflight),
        )
        .route("/api/v1/verify", post(api_verify).options(cors_preflight))
        .route("/api/v1/eval", post(api_eval).options(cors_preflight))
        .route(
            "/api/v1/sim/capabilities",
            get(api_sim_capabilities).options(cors_preflight),
        )
        .route(
            "/api/v1/sim/fmu/inspect",
            post(api_sim_fmu_inspect).options(cors_preflight),
        )
        .route(
            "/api/v1/sim/fmu/run",
            post(api_sim_fmu_run).options(cors_preflight),
        )
        .route(
            "/api/v1/sim/solver/eval",
            post(api_sim_solver_eval).options(cors_preflight),
        )
        .route(
            "/api/v1/deps/resolve",
            post(api_deps_resolve).options(cors_preflight),
        )
        .route(
            "/api/v1/forge/sync-permissions",
            post(api_forge_sync_permissions).options(cors_preflight),
        )
        .route(
            "/api/v1/forge/permissions/{project_id}",
            get(api_forge_get_permissions).options(cors_preflight),
        )
        .route(
            "/api/v1/alm/test",
            post(alm_proxy::api_alm_test).options(cors_preflight),
        )
        .route(
            "/api/v1/alm/fields",
            post(alm_proxy::api_alm_fields).options(cors_preflight),
        )
        .route(
            "/api/v1/alm/diff",
            post(alm_proxy::api_alm_diff).options(cors_preflight),
        )
        .route(
            "/api/v1/alm/sync",
            post(alm_proxy::api_alm_sync).options(cors_preflight),
        )
        .route(
            "/api/v1/alm/webhooks/{project_id}/{connection}",
            post(alm_automation::api_alm_webhook).options(cors_preflight),
        )
        .route(
            "/api/v1/alm/automation",
            get(alm_automation::api_alm_automation_list).options(cors_preflight),
        )
        .route(
            "/api/v1/alm/automation/register",
            post(alm_automation::api_alm_automation_register).options(cors_preflight),
        )
        .route(
            "/api/v1/alm/automation/{project_id}/{connection}",
            delete(alm_automation::api_alm_automation_delete).options(cors_preflight),
        )
        .route(
            "/oslc/catalog",
            get(oslc::get_oslc_catalog).options(cors_preflight),
        )
        .route(
            "/oslc/projects/{project_id}/sp",
            get(oslc::get_oslc_service_provider).options(cors_preflight),
        )
        .route(
            "/oslc/projects/{project_id}/query",
            get(oslc::get_oslc_query).options(cors_preflight),
        )
        .route(
            "/oslc/projects/{project_id}/resources/{uuid}",
            get(oslc::get_oslc_resource).options(cors_preflight),
        )
        .route(
            "/oslc/projects/{project_id}/dialogs/select",
            get(oslc::get_oslc_selection_dialog).options(cors_preflight),
        )
        .route(
            "/oslc/projects/{project_id}/dialogs/create",
            get(oslc::get_oslc_creation_dialog)
                .post(oslc::post_oslc_creation_dialog)
                .options(cors_preflight),
        )
        .route(
            "/oslc/projects/{project_id}/trs",
            get(oslc::get_oslc_trs).options(cors_preflight),
        )
        .route(
            "/oslc/projects/{project_id}/trs/base",
            get(oslc::get_oslc_trs_base).options(cors_preflight),
        )
        .route(
            "/oslc/projects/{project_id}/trs/changelog",
            get(oslc::get_oslc_trs_changelog).options(cors_preflight),
        )
        .with_state(state)
}

pub(crate) fn with_cors(mut resp: Response) -> Response {
    let headers = resp.headers_mut();
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, POST, DELETE, OPTIONS"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static(
            "content-type, authorization, x-codebeamer-signature, x-hub-signature-256, x-syssur-signature",
        ),
    );
    resp
}

pub(crate) fn with_cors_and_identity(mut resp: Response, user: &UserIdentity) -> Response {
    if let Ok(val) = HeaderValue::from_str(&user.subject) {
        resp.headers_mut()
            .insert(HeaderName::from_static("x-syssur-subject"), val);
    }
    with_cors(resp)
}

async fn cors_preflight() -> Response {
    with_cors(StatusCode::NO_CONTENT.into_response())
}

fn default_true() -> bool {
    true
}

#[derive(Deserialize)]
struct VerifyHttpRequest {
    files: BTreeMap<String, String>,
    #[serde(default)]
    external_libraries: BTreeMap<String, String>,
    #[serde(default = "default_true")]
    use_z3: bool,
}

#[derive(Deserialize)]
struct EvalHttpRequest {
    files: BTreeMap<String, String>,
    #[serde(default)]
    external_libraries: BTreeMap<String, String>,
    #[serde(default)]
    scope: Option<String>,
    expression: String,
}

async fn api_auth_me(AuthenticatedUser(user): AuthenticatedUser) -> Response {
    with_cors_and_identity(Json(&user).into_response(), &user)
}

async fn api_project_sessions(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Path(project_id): Path<String>,
) -> Response {
    let rooms = state.rooms.lock().await;
    let sessions: Vec<UserIdentity> = match rooms.get(&project_id).cloned() {
        Some(room) => {
            drop(rooms);
            let guard = room.sessions.lock().await;
            let mut entries: Vec<(u64, UserIdentity)> =
                guard.iter().map(|(id, u)| (*id, u.clone())).collect();
            entries.sort_by_key(|(id, _)| *id);
            entries.into_iter().map(|(_, u)| u).collect()
        }
        None => Vec::new(),
    };
    with_cors_and_identity(Json(sessions).into_response(), &user)
}

async fn api_verify(
    AuthenticatedUser(user): AuthenticatedUser,
    Json(req): Json<VerifyHttpRequest>,
) -> Response {
    info!(subject = %user.subject, authenticated = user.authenticated, "POST /api/v1/verify");
    match tokio::task::spawn_blocking(move || {
        verify_workspace_with_solver(&req.files, &req.external_libraries, req.use_z3)
    })
    .await
    {
        Ok(res) => with_cors_and_identity(Json(res).into_response(), &user),
        Err(err) => with_cors_and_identity(
            (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
            &user,
        ),
    }
}

async fn api_eval(
    AuthenticatedUser(user): AuthenticatedUser,
    Json(req): Json<EvalHttpRequest>,
) -> Response {
    info!(subject = %user.subject, authenticated = user.authenticated, "POST /api/v1/eval");
    match tokio::task::spawn_blocking(move || {
        evaluate_expression(
            &req.files,
            &req.external_libraries,
            req.scope.as_deref(),
            &req.expression,
        )
    })
    .await
    {
        Ok(res) => with_cors_and_identity(Json(res).into_response(), &user),
        Err(err) => with_cors_and_identity(
            (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
            &user,
        ),
    }
}

#[derive(Deserialize)]
struct FmuInspectHttpRequest {
    fmu_base64: String,
}

#[derive(Deserialize)]
struct FmuRunHttpRequest {
    fmu_base64: String,
    #[serde(default)]
    config: syssur_sim::fmi::FmuRunConfig,
}

async fn api_sim_capabilities(AuthenticatedUser(user): AuthenticatedUser) -> Response {
    info!(subject = %user.subject, "GET /api/v1/sim/capabilities");
    match tokio::task::spawn_blocking(|| {
        serde_json::json!({
            "native_fmi": true,
            "solvers": syssur_sim::solvers::probe_solver_capabilities(),
        })
    })
    .await
    {
        Ok(res) => with_cors_and_identity(Json(res).into_response(), &user),
        Err(err) => with_cors_and_identity(
            (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
            &user,
        ),
    }
}

async fn api_sim_fmu_inspect(
    AuthenticatedUser(user): AuthenticatedUser,
    Json(req): Json<FmuInspectHttpRequest>,
) -> Response {
    info!(subject = %user.subject, "POST /api/v1/sim/fmu/inspect");
    use base64::Engine as _;
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(req.fmu_base64.trim()) else {
        return with_cors_and_identity(
            (StatusCode::BAD_REQUEST, "Invalid base64 FMU payload").into_response(),
            &user,
        );
    };
    match tokio::task::spawn_blocking(move || syssur_sim::fmi::archive::inspect_fmu_bytes(&bytes))
        .await
    {
        Ok(Ok(manifest)) => with_cors_and_identity(Json(manifest).into_response(), &user),
        Ok(Err(e)) => with_cors_and_identity((StatusCode::BAD_REQUEST, e).into_response(), &user),
        Err(err) => with_cors_and_identity(
            (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
            &user,
        ),
    }
}

async fn api_sim_fmu_run(
    AuthenticatedUser(user): AuthenticatedUser,
    Json(req): Json<FmuRunHttpRequest>,
) -> Response {
    info!(subject = %user.subject, "POST /api/v1/sim/fmu/run");
    use base64::Engine as _;
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(req.fmu_base64.trim()) else {
        return with_cors_and_identity(
            (StatusCode::BAD_REQUEST, "Invalid base64 FMU payload").into_response(),
            &user,
        );
    };
    match tokio::task::spawn_blocking(move || syssur_sim::fmi::run_fmu_bytes(&bytes, &req.config))
        .await
    {
        Ok(Ok(res)) => with_cors_and_identity(Json(res).into_response(), &user),
        Ok(Err(e)) => with_cors_and_identity((StatusCode::BAD_REQUEST, e).into_response(), &user),
        Err(err) => with_cors_and_identity(
            (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
            &user,
        ),
    }
}

async fn api_sim_solver_eval(
    AuthenticatedUser(user): AuthenticatedUser,
    Json(req): Json<syssur_sim::solvers::SolverRequest>,
) -> Response {
    info!(subject = %user.subject, backend = ?req.backend, "POST /api/v1/sim/solver/eval");
    match tokio::task::spawn_blocking(move || syssur_sim::solvers::evaluate_external_solver(&req))
        .await
    {
        Ok(res) => with_cors_and_identity(Json(res).into_response(), &user),
        Err(err) => with_cors_and_identity(
            (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
            &user,
        ),
    }
}

#[derive(Deserialize)]
struct DepsResolveHttpRequest {
    #[serde(default)]
    files: BTreeMap<String, String>,
    #[serde(default)]
    dependencies: Vec<GitDependencySpec>,
    #[serde(default)]
    offline: bool,
    #[serde(default = "default_max_depth")]
    max_depth: usize,
}

fn default_max_depth() -> usize {
    DEFAULT_MAX_DEPTH
}

async fn api_deps_resolve(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Json(req): Json<DepsResolveHttpRequest>,
) -> Response {
    info!(subject = %user.subject, authenticated = user.authenticated, "POST /api/v1/deps/resolve");
    let mut specs = match discover_dependencies(None, &req.files) {
        Ok(s) => s,
        Err(err) => {
            return with_cors_and_identity(
                (StatusCode::BAD_REQUEST, err.to_string()).into_response(),
                &user,
            );
        }
    };
    for dep in req.dependencies {
        if !specs
            .iter()
            .any(|s| s.repo == dep.repo && s.rev == dep.rev && s.subdir == dep.subdir)
        {
            specs.push(dep);
        }
    }
    match resolve_dependencies(&specs, &state.deps_cache, req.offline, req.max_depth).await {
        Ok(report) => with_cors_and_identity(Json(report).into_response(), &user),
        Err(err) => with_cors_and_identity(
            (StatusCode::BAD_GATEWAY, err.to_string()).into_response(),
            &user,
        ),
    }
}

#[derive(Deserialize)]
struct ForgeSyncHttpRequest {
    #[serde(default)]
    project_id: Option<String>,
    config: ForgeSyncConfig,
}

async fn api_forge_sync_permissions(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Json(req): Json<ForgeSyncHttpRequest>,
) -> Response {
    info!(subject = %user.subject, authenticated = user.authenticated, "POST /api/v1/forge/sync-permissions");
    match sync_forge_permissions(&req.config).await {
        Ok(result) => {
            if let Some(pid) = req.project_id.filter(|s| !s.trim().is_empty()) {
                state
                    .synced_permissions
                    .lock()
                    .await
                    .insert(pid, result.clone());
            }
            with_cors_and_identity(Json(result).into_response(), &user)
        }
        Err(err) => with_cors_and_identity(
            (StatusCode::BAD_GATEWAY, err.to_string()).into_response(),
            &user,
        ),
    }
}

async fn api_forge_get_permissions(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Path(project_id): Path<String>,
) -> Response {
    let guard = state.synced_permissions.lock().await;
    match guard.get(&project_id) {
        Some(res) => with_cors_and_identity(Json(res).into_response(), &user),
        None => with_cors_and_identity(
            (StatusCode::NOT_FOUND, "No synced permissions for project").into_response(),
            &user,
        ),
    }
}

async fn health(State(state): State<AppState>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        service: "syssur-server",
        auth_mode: state.auth.mode().as_str(),
        version: syssur_model::version::APP_VERSION,
        git_sha: syssur_model::version::GIT_SHA,
        build_date: syssur_model::version::BUILD_DATE,
    })
}

async fn ws_handler(
    AuthenticatedUser(user): AuthenticatedUser,
    Path(project_id): Path<String>,
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(project_id, socket, state, user))
}

async fn get_or_load_room(state: &AppState, project_id: &str) -> Arc<RoomState> {
    let mut rooms = state.rooms.lock().await;
    if let Some(existing) = rooms.get(project_id) {
        return existing.clone();
    }

    let mut collab = ProjectCollab::default();
    if let Ok(files) = state.store.list_files(project_id).await {
        for snap in files {
            if !snap.crdt_snapshot.is_empty() {
                let _ = collab.import_file_delta(&snap.file_path, &snap.crdt_snapshot);
            } else {
                let _ = collab.open_file(snap.file_path, &snap.content);
            }
        }
    }

    let (tx, _) = broadcast::channel(256);
    let room = Arc::new(RoomState {
        collab: Mutex::new(collab),
        tx,
        sessions: Mutex::new(HashMap::new()),
        next_session_id: AtomicU64::new(1),
    });
    rooms.insert(project_id.to_string(), room.clone());
    room
}

pub(crate) async fn apply_file_updates_to_room(
    state: &AppState,
    project_id: &str,
    updates: &[(String, String)],
    origin_base_iri: &str,
    commit_git: bool,
    author_name: &str,
    commit_msg: &str,
) -> Result<(), String> {
    if updates.is_empty() {
        return Ok(());
    }
    let room = get_or_load_room(state, project_id).await;
    let mut snapshots = Vec::new();
    let mut wire_deltas = Vec::new();
    let all_texts = {
        let mut collab = room.collab.lock().await;
        for (file, new_text) in updates {
            if collab.files.contains_key(file) {
                match collab.set_file_text(file, new_text) {
                    Ok(Some(bytes)) => {
                        wire_deltas.push((file.clone(), bytes));
                    }
                    Ok(None) => {}
                    Err(err) => return Err(format!("Failed to update CRDT for {file}: {err}")),
                }
            } else if let Err(err) = collab.open_file(file, new_text) {
                return Err(format!("Failed to open CRDT file {file}: {err}"));
            }
            if let Some(doc) = collab.files.get(file) {
                if let Ok(snapshot) = doc.export_snapshot() {
                    if wire_deltas.iter().all(|(f, _)| f != file) {
                        wire_deltas.push((file.clone(), snapshot.clone()));
                    }
                    snapshots.push(StoredFileSnapshot {
                        project_id: project_id.to_string(),
                        file_path: file.clone(),
                        content: doc.text(),
                        crdt_snapshot: snapshot,
                    });
                }
            }
        }
        collab.snapshot_texts()
    };

    for snap in snapshots {
        state
            .store
            .save_file_snapshot(&snap)
            .await
            .map_err(|e| format!("Failed to persist {}: {e}", snap.file_path))?;
    }
    let parsed = SysmlEngine::parse_workspace(&all_texts);
    let _ = state
        .store
        .replace_trace_links(project_id, &parsed.graph.trace_links)
        .await;
    oslc::record_trs_snapshot(state, project_id, &parsed.graph, origin_base_iri).await;
    for (file, bytes) in wire_deltas {
        if let Ok(json) = serde_json::to_string(&SyncMessage::Delta { file, bytes }) {
            let _ = room.tx.send(json);
        }
    }
    if commit_git {
        let repo_dir = state.git_root.join(project_id);
        let email = format!("{author_name}@syssur.local");
        state
            .store
            .commit_git_snapshot_as(
                project_id,
                &repo_dir,
                commit_msg,
                Some(author_name),
                Some(&email),
            )
            .await
            .map_err(|e| format!("Git auto-commit failed: {e}"))?;
    }
    Ok(())
}

async fn handle_socket(project_id: String, socket: WebSocket, state: AppState, user: UserIdentity) {
    let room = get_or_load_room(&state, &project_id).await;
    let session_id = room.next_session_id.fetch_add(1, Ordering::Relaxed);
    room.sessions.lock().await.insert(session_id, user.clone());
    info!(
        project_id = %project_id,
        session_id,
        subject = %user.subject,
        display_name = %user.display_name,
        authenticated = user.authenticated,
        "websocket peer connected"
    );

    let mut room_rx = room.tx.subscribe();
    let (mut ws_tx, mut ws_rx) = socket.split();
    let (direct_tx, mut direct_rx) = mpsc::unbounded_channel::<String>();

    // Send server's Hello VersionVector map immediately on connect.
    {
        let collab = room.collab.lock().await;
        let hello = SyncMessage::Hello {
            versions: collab.encode_versions(),
        };
        if let Ok(json) = serde_json::to_string(&hello) {
            let _ = direct_tx.send(json);
        }
    }

    let send_task = tokio::spawn(async move {
        loop {
            tokio::select! {
                Some(msg) = direct_rx.recv() => {
                    if ws_tx.send(Message::Text(msg.into())).await.is_err() {
                        break;
                    }
                }
                Ok(msg) = room_rx.recv() => {
                    if ws_tx.send(Message::Text(msg.into())).await.is_err() {
                        break;
                    }
                }
                else => break,
            }
        }
    });

    while let Some(Ok(Message::Text(text))) = ws_rx.next().await {
        let Ok(msg) = serde_json::from_str::<SyncMessage>(&text) else {
            warn!("ignoring malformed sync message");
            continue;
        };

        match msg {
            SyncMessage::Hello { versions } => {
                let collab = room.collab.lock().await;
                if let Ok(deltas) = collab.compute_missing_deltas(&versions) {
                    for (file, bytes) in deltas {
                        if let Ok(json) = serde_json::to_string(&SyncMessage::Delta { file, bytes })
                        {
                            let _ = direct_tx.send(json);
                        }
                    }
                }
            }
            SyncMessage::Delta {
                ref file,
                ref bytes,
            } => {
                info!(
                    project_id = %project_id,
                    subject = %user.subject,
                    file = %file,
                    bytes = bytes.len(),
                    "applying CRDT delta"
                );
                let mut collab = room.collab.lock().await;
                if let Err(err) = collab.import_file_delta(file, bytes) {
                    warn!("failed to apply CRDT delta for {file}: {err}");
                    continue;
                }
                if let Some(doc) = collab.files.get(file) {
                    if let Ok(snapshot) = doc.export_snapshot() {
                        let _ = state
                            .store
                            .save_file_snapshot(&StoredFileSnapshot {
                                project_id: project_id.clone(),
                                file_path: file.clone(),
                                content: doc.text(),
                                crdt_snapshot: snapshot,
                            })
                            .await;
                    }
                }
                let parsed = SysmlEngine::parse_workspace(&collab.snapshot_texts());
                let _ = state
                    .store
                    .replace_trace_links(&project_id, &parsed.graph.trace_links)
                    .await;
                let base_iri =
                    format!("http://localhost:8090/oslc/projects/{project_id}/resources");
                oslc::record_trs_snapshot(&state, &project_id, &parsed.graph, &base_iri).await;
                let _ = room.tx.send(text.to_string());
            }
            SyncMessage::CommitSnapshot { message } => {
                let repo_dir = state.git_root.join(&project_id);
                let commit_result = if user.authenticated {
                    let (author_name, author_email) = user.git_author();
                    info!(
                        project_id = %project_id,
                        subject = %user.subject,
                        author = %format!("{author_name} <{author_email}>"),
                        "committing Git snapshot"
                    );
                    state
                        .store
                        .commit_git_snapshot_as(
                            &project_id,
                            &repo_dir,
                            &message,
                            Some(&author_name),
                            Some(&author_email),
                        )
                        .await
                } else {
                    state
                        .store
                        .commit_git_snapshot(&project_id, &repo_dir, &message)
                        .await
                };
                match commit_result {
                    Ok((commit_id, files)) => {
                        if let Ok(json) =
                            serde_json::to_string(&SyncMessage::CommitResult { commit_id, files })
                        {
                            let _ = room.tx.send(json);
                        }
                    }
                    Err(err) => {
                        warn!("git snapshot commit failed for {project_id}: {err}");
                    }
                }
            }
            SyncMessage::SnapshotRequest { file } => {
                let collab = room.collab.lock().await;
                if let Some(doc) = collab.files.get(&file) {
                    if let Ok(bytes) = doc.export_snapshot() {
                        if let Ok(json) = serde_json::to_string(&SyncMessage::Delta { file, bytes })
                        {
                            let _ = direct_tx.send(json);
                        }
                    }
                }
            }
            SyncMessage::Presence(mut presence) => {
                if user.authenticated {
                    presence.user_id = user.subject.clone();
                    presence.display_name = user.display_name.clone();
                    if presence.color_rgb == [0, 0, 0] {
                        presence.color_rgb = color_for_user_id(&user.subject);
                    }
                    if let Ok(sanitized) = serde_json::to_string(&SyncMessage::Presence(presence)) {
                        let _ = room.tx.send(sanitized);
                    }
                } else {
                    let _ = room.tx.send(text.to_string());
                }
            }
            SyncMessage::CommitResult { .. } => {
                let _ = room.tx.send(text.to_string());
            }
        }
    }

    room.sessions.lock().await.remove(&session_id);
    info!(
        project_id = %project_id,
        session_id,
        subject = %user.subject,
        "websocket peer disconnected"
    );
    send_task.abort();
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio_tungstenite::connect_async;
    use tokio_tungstenite::tungstenite::Message as WsMsg;

    async fn read_sync_msg(
        rx: &mut futures_util::stream::SplitStream<
            tokio_tungstenite::WebSocketStream<
                tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
            >,
        >,
    ) -> SyncMessage {
        while let Some(Ok(WsMsg::Text(txt))) = rx.next().await {
            if let Ok(msg) = serde_json::from_str::<SyncMessage>(&txt) {
                return msg;
            }
        }
        panic!("websocket closed unexpectedly");
    }

    #[tokio::test]
    async fn multi_client_websocket_sync_and_git_snapshot_commit() {
        let store = SqliteStore::connect("sqlite::memory:").await.unwrap();
        let git_root = std::env::temp_dir().join(format!("syssur_ws_git_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&git_root);

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let app = build_router(store, git_root.clone());
        let server_task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let url = format!("ws://{addr}/ws/projects/rover-test");
        let (ws_a, _) = connect_async(&url).await.unwrap();
        let (ws_b, _) = connect_async(&url).await.unwrap();
        let (mut tx_a, mut rx_a) = ws_a.split();
        let (_tx_b, mut rx_b) = ws_b.split();

        // Both clients receive server's initial Hello.
        assert!(matches!(
            read_sync_msg(&mut rx_a).await,
            SyncMessage::Hello { .. }
        ));
        assert!(matches!(
            read_sync_msg(&mut rx_b).await,
            SyncMessage::Hello { .. }
        ));

        // Client A creates/edits vehicle.sysml and pushes Delta.
        let mut collab_a = ProjectCollab::default();
        collab_a
            .open_file(
                "vehicle.sysml",
                "package RoverSystem {\n    part def Rover {}\n}\n",
            )
            .unwrap();
        let snap_bytes = collab_a.files["vehicle.sysml"].export_snapshot().unwrap();
        let delta_msg = serde_json::to_string(&SyncMessage::Delta {
            file: "vehicle.sysml".into(),
            bytes: snap_bytes,
        })
        .unwrap();
        tx_a.send(WsMsg::Text(delta_msg.into())).await.unwrap();

        // Client B receives the Delta and converges to identical .sysml text.
        let mut collab_b = ProjectCollab::default();
        let got_b = read_sync_msg(&mut rx_b).await;
        match got_b {
            SyncMessage::Delta { file, bytes } => {
                collab_b.import_file_delta(&file, &bytes).unwrap();
            }
            other => panic!("expected Delta on client B, got {other:?}"),
        }
        assert_eq!(collab_a.snapshot_texts(), collab_b.snapshot_texts());

        // Drain broadcast echo on A, then trigger CommitSnapshot.
        let _ = read_sync_msg(&mut rx_a).await;
        let commit_req = serde_json::to_string(&SyncMessage::CommitSnapshot {
            message: "Multi-client test snapshot".into(),
        })
        .unwrap();
        tx_a.send(WsMsg::Text(commit_req.into())).await.unwrap();

        let commit_res = read_sync_msg(&mut rx_b).await;
        match commit_res {
            SyncMessage::CommitResult { commit_id, files } => {
                assert!(!commit_id.is_empty());
                assert_eq!(files, vec!["vehicle.sysml".to_string()]);
            }
            other => panic!("expected CommitResult, got {other:?}"),
        }

        let committed_file = git_root.join("rover-test").join("vehicle.sysml");
        assert!(committed_file.exists());
        assert_eq!(
            std::fs::read_to_string(&committed_file).unwrap(),
            collab_a.files["vehicle.sysml"].text()
        );
        assert!(git_root.join("rover-test").join(".git").exists());

        server_task.abort();
        let _ = std::fs::remove_dir_all(&git_root);
    }

    async fn http_post_json(
        addr: std::net::SocketAddr,
        path: &str,
        body: &str,
    ) -> (u16, String, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        let req = format!(
            "POST {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(req.as_bytes()).await.unwrap();
        let mut raw = String::new();
        stream.read_to_string(&mut raw).await.unwrap();
        let (head, payload) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
        let status = head
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(0);
        (status, head.to_string(), payload.to_string())
    }

    #[tokio::test]
    async fn api_v1_verify_and_eval_endpoints_return_cors_json() {
        let store = SqliteStore::connect("sqlite::memory:").await.unwrap();
        let git_root = std::env::temp_dir().join(format!("syssur_api_git_{}", std::process::id()));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let app = build_router(store, git_root.clone());
        let server_task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let verify_body = serde_json::json!({
            "files": {
                "model.sysml": "package P { attribute x : ScalarValues::Real = 15.0; requirement R { require constraint { x >= 10.0 } } }"
            },
            "use_z3": true
        })
        .to_string();
        let (status, headers, payload) = http_post_json(addr, "/api/v1/verify", &verify_body).await;
        assert_eq!(status, 200);
        assert!(headers
            .to_ascii_lowercase()
            .contains("access-control-allow-origin: *"));
        let verified: syssur_lang::eval::SmtVerifyResponse =
            serde_json::from_str(&payload).expect("valid SmtVerifyResponse JSON");
        assert_eq!(verified.satisfied, 1);
        assert_eq!(verified.violated, 0);

        let eval_body = serde_json::json!({
            "files": {
                "model.sysml": "package P { attribute massKg : ScalarValues::Real = 42.5; }"
            },
            "scope": "P",
            "expression": "massKg * 2.0"
        })
        .to_string();
        let (e_status, _, e_payload) = http_post_json(addr, "/api/v1/eval", &eval_body).await;
        assert_eq!(e_status, 200);
        let eval_res: syssur_lang::eval::EvalResult =
            serde_json::from_str(&e_payload).expect("valid EvalResult JSON");
        assert!(eval_res.error.is_none(), "eval error: {:?}", eval_res.error);
        assert!(
            eval_res.value.contains("85"),
            "expected 85 in eval result, got {:?}",
            eval_res
        );

        server_task.abort();
        let _ = std::fs::remove_dir_all(&git_root);
    }

    async fn http_get(addr: std::net::SocketAddr, path: &str) -> (u16, String, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        let req = format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
        stream.write_all(req.as_bytes()).await.unwrap();
        let mut raw = String::new();
        stream.read_to_string(&mut raw).await.unwrap();
        let (head, payload) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
        let status = head
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(0);
        (status, head.to_string(), payload.to_string())
    }

    #[tokio::test]
    async fn api_v1_deps_resolve_and_forge_sync_endpoints_work() {
        let store = SqliteStore::connect("sqlite::memory:").await.unwrap();
        let root =
            std::env::temp_dir().join(format!("syssur_srv_deps_forge_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let lib_repo = root.join("lib-repo");
        std::fs::create_dir_all(&lib_repo).unwrap();
        for args in [
            vec!["init"],
            vec!["config", "user.name", "Test"],
            vec!["config", "user.email", "test@syssur.local"],
        ] {
            let ok = tokio::process::Command::new("git")
                .args(&args)
                .current_dir(&lib_repo)
                .status()
                .await
                .unwrap()
                .success();
            assert!(ok);
        }
        std::fs::write(
            lib_repo.join("sensors.sysml"),
            "package RemoteSensors {\n    part def Radar;\n}\n",
        )
        .unwrap();
        for args in [
            vec!["add", "-A"],
            vec!["commit", "-m", "v1"],
            vec!["tag", "v1.0.0"],
        ] {
            let ok = tokio::process::Command::new("git")
                .args(&args)
                .current_dir(&lib_repo)
                .status()
                .await
                .unwrap()
                .success();
            assert!(ok);
        }

        // Mock GitHub endpoint on its own port
        async fn mock_gh_perm() -> impl IntoResponse {
            Json(serde_json::json!({ "permission": "write" }))
        }
        let mock_gh = Router::new().route(
            "/repos/{owner}/{repo}/collaborators/{user}/permission",
            get(mock_gh_perm),
        );
        let gh_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let gh_addr = gh_listener.local_addr().unwrap();
        let gh_task = tokio::spawn(async move {
            let _ = axum::serve(gh_listener, mock_gh).await;
        });

        let git_root = root.join("git");
        let deps_cache = root.join("deps-cache");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let app = build_router_with_cache(store, git_root, deps_cache);
        let server_task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let resolve_body = serde_json::json!({
            "files": {
                "top.sysml": format!(
                    "@GitDependency {{ name = \"sensors\"; repo = \"file://{}\"; rev = \"v1.0.0\"; }}\n",
                    lib_repo.display()
                )
            }
        })
        .to_string();
        let (d_status, _, d_payload) =
            http_post_json(addr, "/api/v1/deps/resolve", &resolve_body).await;
        assert_eq!(d_status, 200, "deps resolve payload: {d_payload}");
        let dep_rep: syssur_store::git_deps::DependencyResolutionReport =
            serde_json::from_str(&d_payload).unwrap();
        assert_eq!(dep_rep.dependencies.len(), 1);
        assert!(dep_rep
            .library_files
            .contains_key("deps/sensors/sensors.sysml"));

        let sync_body = serde_json::json!({
            "project_id": "rover-proj",
            "config": {
                "kind": "github",
                "api_base_url": format!("http://{gh_addr}"),
                "repo": "acme/rover",
                "username": "bob",
                "repo_packages": ["RoverSystem"]
            }
        })
        .to_string();
        let (f_status, _, f_payload) =
            http_post_json(addr, "/api/v1/forge/sync-permissions", &sync_body).await;
        assert_eq!(f_status, 200, "forge sync payload: {f_payload}");
        let synced: ForgePermissionSyncResult = serde_json::from_str(&f_payload).unwrap();
        assert_eq!(
            synced.policy_for_user.unwrap().role,
            syssur_store::forge::ForgeRole::Editor
        );

        let (g_status, _, g_payload) = http_get(addr, "/api/v1/forge/permissions/rover-proj").await;
        assert_eq!(g_status, 200);
        let cached: ForgePermissionSyncResult = serde_json::from_str(&g_payload).unwrap();
        assert_eq!(cached.repo, "acme/rover");

        gh_task.abort();
        server_task.abort();
        let _ = std::fs::remove_dir_all(&root);
    }

    async fn http_get_with_auth(
        addr: std::net::SocketAddr,
        path: &str,
        bearer: Option<&str>,
    ) -> (u16, String, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        let auth_line = bearer
            .map(|tok| format!("Authorization: Bearer {tok}\r\n"))
            .unwrap_or_default();
        let req =
            format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\n{auth_line}Connection: close\r\n\r\n");
        stream.write_all(req.as_bytes()).await.unwrap();
        let mut raw = String::new();
        stream.read_to_string(&mut raw).await.unwrap();
        let (head, payload) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
        let status = head
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(0);
        (status, head.to_string(), payload.to_string())
    }

    async fn http_post_with_auth(
        addr: std::net::SocketAddr,
        path: &str,
        bearer: Option<&str>,
        body: &str,
    ) -> (u16, String, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        let auth_line = bearer
            .map(|tok| format!("Authorization: Bearer {tok}\r\n"))
            .unwrap_or_default();
        let req = format!(
            "POST {path} HTTP/1.1\r\nHost: {addr}\r\n{auth_line}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(req.as_bytes()).await.unwrap();
        let mut raw = String::new();
        stream.read_to_string(&mut raw).await.unwrap();
        let (head, payload) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
        let status = head
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(0);
        (status, head.to_string(), payload.to_string())
    }

    #[tokio::test]
    async fn oidc_jwt_auth_enforces_http_and_ws_and_propagates_identity() {
        use base64::engine::general_purpose::URL_SAFE_NO_PAD;
        use base64::Engine;
        use ring::rand::SystemRandom;
        use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
        use std::time::{SystemTime, UNIX_EPOCH};
        use syssur_auth::{AuthMode, Jwk, JwkSet};
        use syssur_collab::UserPresence;
        use tokio_tungstenite::tungstenite::client::IntoClientRequest;

        let rng = SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let kp = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng)
            .unwrap();
        let pub_bytes = kp.public_key().as_ref();
        let jwk = Jwk {
            kty: "EC".to_string(),
            kid: Some("oidc-es256-1".to_string()),
            alg: Some("ES256".to_string()),
            r#use: Some("sig".to_string()),
            crv: Some("P-256".to_string()),
            x: Some(URL_SAFE_NO_PAD.encode(&pub_bytes[1..33])),
            y: Some(URL_SAFE_NO_PAD.encode(&pub_bytes[33..65])),
            ..Default::default()
        };
        let jwks = JwkSet { keys: vec![jwk] };

        let oidc_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let oidc_addr = oidc_listener.local_addr().unwrap();
        let issuer = format!("http://{oidc_addr}");
        let issuer_for_route = issuer.clone();
        let jwks_for_route = jwks.clone();
        let oidc_app = Router::new()
            .route(
                "/.well-known/openid-configuration",
                get(move || {
                    let iss = issuer_for_route.clone();
                    async move {
                        Json(serde_json::json!({
                            "issuer": iss,
                            "jwks_uri": format!("{iss}/jwks.json"),
                        }))
                    }
                }),
            )
            .route(
                "/jwks.json",
                get(move || {
                    let set = jwks_for_route.clone();
                    async move { Json(set) }
                }),
            );
        let oidc_task = tokio::spawn(async move {
            let _ = axum::serve(oidc_listener, oidc_app).await;
        });

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        let claims = serde_json::json!({
            "sub": "usr-alice-99",
            "iss": issuer,
            "aud": "syssur-server",
            "exp": now + 600,
            "name": "Alice OIDC",
            "preferred_username": "alice",
            "email": "alice.oidc@syssur.example",
            "email_verified": true,
            "roles": ["Editor"],
            "groups": ["systems-team"],
            "scope": "openid profile email"
        });
        let hdr = serde_json::json!({ "alg": "ES256", "typ": "JWT", "kid": "oidc-es256-1" });
        let signing_input = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(&hdr).unwrap()),
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(&claims).unwrap())
        );
        let sig = kp.sign(&rng, signing_input.as_bytes()).unwrap();
        let jwt = format!("{signing_input}.{}", URL_SAFE_NO_PAD.encode(sig.as_ref()));

        let root = std::env::temp_dir().join(format!("syssur_srv_oidc_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = SqliteStore::connect("sqlite::memory:").await.unwrap();
        let auth = TokenValidator::new(AuthConfig {
            mode: AuthMode::Required,
            issuer: Some(issuer.clone()),
            audience: Some("syssur-server".to_string()),
            ..Default::default()
        })
        .unwrap();
        let app = build_router_with_auth(store, root.clone(), root.join("deps-cache"), auth);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        // 1. /health remains public and reports auth_mode = "required"
        let (h_status, _, h_payload) = http_get_with_auth(addr, "/health", None).await;
        assert_eq!(h_status, 200);
        let health_json: serde_json::Value = serde_json::from_str(&h_payload).unwrap();
        assert_eq!(health_json["auth_mode"], "required");
        assert_eq!(health_json["version"], syssur_model::version::APP_VERSION);
        assert_eq!(health_json["git_sha"], syssur_model::version::GIT_SHA);

        // 2. Unauthenticated & bad-token HTTP/WS requests fail with 401
        let (unauth_me, _, _) = http_get_with_auth(addr, "/api/v1/auth/me", None).await;
        assert_eq!(unauth_me, 401);
        let (bad_me, _, _) =
            http_get_with_auth(addr, "/api/v1/auth/me", Some("bad.jwt.token")).await;
        assert_eq!(bad_me, 401);
        let unauth_ws_err = connect_async(&format!("ws://{addr}/ws/projects/auth-proj"))
            .await
            .expect_err("unauthenticated websocket should be rejected");
        match unauth_ws_err {
            tokio_tungstenite::tungstenite::Error::Http(resp) => {
                assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
            }
            other => panic!("expected HTTP 401 WS rejection, got {other:?}"),
        }

        // 3. Valid JWT works on /api/v1/auth/me and /api/v1/verify with x-syssur-subject header
        let (me_status, me_headers, me_payload) =
            http_get_with_auth(addr, "/api/v1/auth/me", Some(&jwt)).await;
        assert_eq!(me_status, 200);
        assert!(me_headers
            .to_ascii_lowercase()
            .contains("x-syssur-subject: usr-alice-99"));
        let me: UserIdentity = serde_json::from_str(&me_payload).unwrap();
        assert_eq!(me.subject, "usr-alice-99");
        assert_eq!(me.display_name, "Alice OIDC");
        assert!(me.authenticated);

        let verify_body = serde_json::json!({
            "files": {
                "m.sysml": "package P { attribute a : ScalarValues::Real = 5.0; }"
            },
            "use_z3": false
        })
        .to_string();
        let (v_status, v_headers, _) =
            http_post_with_auth(addr, "/api/v1/verify", Some(&jwt), &verify_body).await;
        assert_eq!(v_status, 200);
        assert!(v_headers
            .to_ascii_lowercase()
            .contains("x-syssur-subject: usr-alice-99"));

        // 4. WebSocket connection via ?access_token= AND Authorization: Bearer header
        let ws_url_query = format!("ws://{addr}/ws/projects/auth-proj?access_token={jwt}");
        let (ws_q, _) = connect_async(&ws_url_query).await.unwrap();
        let (mut tx_q, mut rx_q) = ws_q.split();
        assert!(matches!(
            read_sync_msg(&mut rx_q).await,
            SyncMessage::Hello { .. }
        ));

        let mut req_hdr = format!("ws://{addr}/ws/projects/auth-proj")
            .into_client_request()
            .unwrap();
        req_hdr
            .headers_mut()
            .insert("Authorization", format!("Bearer {jwt}").parse().unwrap());
        let (ws_h, _) = connect_async(req_hdr).await.unwrap();
        let (_tx_h, mut rx_h) = ws_h.split();
        assert!(matches!(
            read_sync_msg(&mut rx_h).await,
            SyncMessage::Hello { .. }
        ));

        // 5. /api/v1/projects/{id}/sessions reports the authenticated sessions
        let (s_status, _, s_payload) =
            http_get_with_auth(addr, "/api/v1/projects/auth-proj/sessions", Some(&jwt)).await;
        assert_eq!(s_status, 200);
        let sessions: Vec<UserIdentity> = serde_json::from_str(&s_payload).unwrap();
        assert_eq!(sessions.len(), 2);
        assert!(sessions.iter().all(|s| s.subject == "usr-alice-99"));

        // 6. Spoofed Presence is overwritten with the authenticated JWT identity
        let spoofed = serde_json::to_string(&SyncMessage::Presence(UserPresence {
            user_id: "spoofed-admin".to_string(),
            display_name: "Mallory".to_string(),
            active_file: Some("vehicle.sysml".to_string()),
            selected_instance: None,
            color_rgb: [0, 0, 0],
            active_view: None,
            cursor_world: None,
        }))
        .unwrap();
        tx_q.send(WsMsg::Text(spoofed.into())).await.unwrap();
        match read_sync_msg(&mut rx_h).await {
            SyncMessage::Presence(p) => {
                assert_eq!(p.user_id, "usr-alice-99");
                assert_eq!(p.display_name, "Alice OIDC");
            }
            other => panic!("expected Presence, got {other:?}"),
        }

        // 7. CommitSnapshot attributes the Git commit to the authenticated JWT user
        let mut collab = ProjectCollab::default();
        collab
            .open_file("vehicle.sysml", "package Vehicle { part def Rover; }\n")
            .unwrap();
        let snap = collab.files["vehicle.sysml"].export_snapshot().unwrap();
        let delta_msg = serde_json::to_string(&SyncMessage::Delta {
            file: "vehicle.sysml".into(),
            bytes: snap,
        })
        .unwrap();
        tx_q.send(WsMsg::Text(delta_msg.into())).await.unwrap();
        let _ = read_sync_msg(&mut rx_h).await;

        let commit_msg = serde_json::to_string(&SyncMessage::CommitSnapshot {
            message: "Authenticated commit".into(),
        })
        .unwrap();
        tx_q.send(WsMsg::Text(commit_msg.into())).await.unwrap();
        match read_sync_msg(&mut rx_h).await {
            SyncMessage::CommitResult { commit_id, .. } => assert!(!commit_id.is_empty()),
            other => panic!("expected CommitResult, got {other:?}"),
        }

        let log_out = tokio::process::Command::new("git")
            .args(["log", "-1", "--format=%an <%ae>"])
            .current_dir(root.join("auth-proj"))
            .output()
            .await
            .unwrap();
        assert!(log_out.status.success());
        assert_eq!(
            String::from_utf8_lossy(&log_out.stdout).trim(),
            "Alice OIDC <alice.oidc@syssur.example>"
        );

        oidc_task.abort();
        server_task.abort();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn oslc_provider_trs_and_alm_proxy_work_end_to_end() {
        let store = SqliteStore::connect("sqlite::memory:").await.unwrap();
        store
            .save_file_snapshot(&StoredFileSnapshot {
                project_id: "rover".into(),
                file_path: "reqs.sysml".into(),
                content: r#"package ReqPkg {
    import ScalarValues::*;
    requirement <'R-10'> MaxRange {
        doc /* Minimum range 50 km. */
        attribute rangeKm : Real;
        require constraint { rangeKm >= 50.0 }
        @AlmItem {
            provider = "codebeamer";
            tracker = "77";
            id = "901";
            version = "2";
            url = "https://cb.example/issue/901";
            status = "Approved";
            syncHash = "1234";
        }
    }
    constraint def SpeedCap {
        attribute speed : Real;
        speed <= 25.0
    }
}
"#
                .into(),
                crdt_snapshot: vec![],
            })
            .await
            .unwrap();

        let root = std::env::temp_dir().join("syssur_srv_oslc_test");
        let _ = std::fs::remove_dir_all(&root);
        let app = build_router(store, root.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let srv = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let base_http = format!("http://{addr}");
        let (st_cat, _, cat_ttl) = http_get_with_auth(addr, "/oslc/catalog", None).await;
        assert_eq!(st_cat, 200);
        assert!(cat_ttl.contains("oslc:ServiceProviderCatalog"));

        let (st_sp, _, sp_ttl) = http_get_with_auth(addr, "/oslc/projects/rover/sp", None).await;
        assert_eq!(st_sp, 200);
        assert!(sp_ttl.contains("/oslc/projects/rover/query"));
        assert!(sp_ttl.contains("/oslc/projects/rover/trs"));

        let (st_q, _, q_ttl) = http_get_with_auth(
            addr,
            "/oslc/projects/rover/query?oslc.where=rdf:type%3D%3Chttp://open-services.net/ns/rm%23Requirement%3E",
            None,
        )
        .await;
        assert_eq!(st_q, 200, "query body: {q_ttl}");
        assert!(q_ttl.contains("MaxRange"));
        assert!(!q_ttl.contains("SpeedCap"));

        // Verify Compact Preview + RDF/XML + TRS feed
        let parsed = SysmlEngine::parse_workspace(&BTreeMap::from([(
            "reqs.sysml".to_string(),
            r#"package ReqPkg {
    import ScalarValues::*;
    requirement <'R-10'> MaxRange {
        attribute rangeKm : Real;
        require constraint { rangeKm >= 50.0 }
    }
}"#
            .to_string(),
        )]));
        let uuid =
            parsed.graph.element_uuids[&syssur_model::ElementId::new("ReqPkg::MaxRange")].clone();

        // Use tokio::task::spawn_blocking with ehttp for custom Accept headers
        let res_url = format!("{base_http}/oslc/projects/rover/resources/{uuid}");
        let compact_body = tokio::task::spawn_blocking(move || {
            let req = ehttp::Request {
                method: ehttp::Method::GET,
                url: res_url,
                body: vec![],
                headers: ehttp::Headers::new(&[("Accept", "application/x-oslc-compact+xml")]),
                timeout: None,
            };
            let r = ehttp::fetch_blocking(&req).unwrap();
            assert_eq!(r.status, 200);
            assert_eq!(r.headers.get("oslc-core-version"), Some("2.0"));
            String::from_utf8(r.bytes).unwrap()
        })
        .await
        .unwrap();
        assert!(compact_body.contains("<oslc:Compact"));
        assert!(compact_body.contains("MaxRange"));

        let (st_trs, _, trs_ttl) = http_get_with_auth(addr, "/oslc/projects/rover/trs", None).await;
        assert_eq!(st_trs, 200);
        assert!(trs_ttl.contains("/trs/base"));
        let (st_base, _, trs_base) =
            http_get_with_auth(addr, "/oslc/projects/rover/trs/base", None).await;
        assert_eq!(st_base, 200);
        assert!(trs_base.contains("trs:Base"));

        // Mock Codebeamer server for ALM proxy test
        let cb_app = Router::new()
            .route(
                "/v3/projects/5",
                get(|| async { Json(serde_json::json!({ "id": 5, "name": "CBProj" })) }),
            )
            .route(
                "/v3/projects/5/trackers",
                get(|| async {
                    Json(serde_json::json!([
                        { "id": 77, "name": "System Requirements", "keyName": "REQ" }
                    ]))
                }),
            )
            .route(
                "/v3/items/query",
                post(|| async {
                    Json(serde_json::json!({
                        "total": 1,
                        "items": [{
                            "id": 902,
                            "name": "NewRemoteReq",
                            "description": "Pulled through proxy.",
                            "version": 1,
                            "tracker": { "id": 77 }
                        }]
                    }))
                }),
            );
        let cb_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let cb_addr = cb_listener.local_addr().unwrap();
        let cb_srv = tokio::spawn(async move {
            let _ = axum::serve(cb_listener, cb_app).await;
        });

        let proxy_diff_url = format!("{base_http}/api/v1/alm/diff");
        let diff_json = tokio::task::spawn_blocking(move || {
            let payload = serde_json::json!({
                "profile": {
                    "name": "cb",
                    "provider": "codebeamer",
                    "base_url": format!("http://{cb_addr}"),
                    "project_id": "5",
                    "auth": { "kind": "none" },
                    "trackers": [{
                        "tracker_id": "77",
                        "tracker_name": "System Requirements",
                        "item_kind": "requirement",
                        "target_file": "reqs.sysml",
                        "target_package": "ReqPkg"
                    }]
                },
                "credentials": {},
                "tracker_index": 0,
                "direction": "bidirectional",
                "files": { "reqs.sysml": "package ReqPkg {}\n" }
            });
            let mut req = ehttp::Request::new(
                ehttp::Method::POST,
                proxy_diff_url,
                ehttp::Headers::new(&[("Content-Type", "application/json")]),
            );
            req.body = serde_json::to_vec(&payload).unwrap();
            let r = ehttp::fetch_blocking(&req).unwrap();
            assert_eq!(
                r.status,
                200,
                "alm diff failed: {}",
                String::from_utf8_lossy(&r.bytes)
            );
            serde_json::from_slice::<syssur_alm::SyncPlan>(&r.bytes).unwrap()
        })
        .await
        .unwrap();
        assert_eq!(diff_json.items.len(), 1);
        assert_eq!(
            diff_json.items[0].action,
            syssur_alm::SyncActionKind::PullCreate
        );

        cb_srv.abort();
        srv.abort();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn oslc_delegated_dialogs_field_proxy_and_alm_webhook_automation_work_end_to_end() {
        let root = std::env::temp_dir().join(format!("syssur_srv_alm_ext_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = SqliteStore::connect("sqlite::memory:").await.unwrap();
        let initial_sysml = "package RoverReqs {\n    requirement <'R-1'> InitialReq;\n}\n";
        store
            .save_file_snapshot(&StoredFileSnapshot {
                project_id: "rover".into(),
                file_path: "reqs.sysml".into(),
                content: initial_sysml.into(),
                crdt_snapshot: Vec::new(),
            })
            .await
            .unwrap();

        let app = build_router(store, root.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let srv = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        let base_http = format!("http://{addr}");

        // 1. Service Provider advertises selection & creation delegated UI dialogs
        let (st_sp, _, sp_body) =
            http_get_with_auth(addr, "/oslc/projects/rover/sp", Some("application/ld+json")).await;
        assert_eq!(st_sp, 200);
        assert!(sp_body.contains("oslc:selectionDialog"));
        assert!(sp_body.contains("oslc:creationDialog"));

        // 2. Selection dialog HTML includes InitialReq and oslc-response postMessage logic
        let (st_sel, _, sel_html) = http_get_with_auth(
            addr,
            "/oslc/projects/rover/dialogs/select",
            Some("text/html"),
        )
        .await;
        assert_eq!(st_sel, 200);
        assert!(sel_html.contains("InitialReq"));
        assert!(sel_html.contains("oslc-response:"));

        // 3. Creation dialog GET HTML & POST creates a new requirement in CRDT + TRS
        let (st_cre_get, _, cre_html) = http_get_with_auth(
            addr,
            "/oslc/projects/rover/dialogs/create",
            Some("text/html"),
        )
        .await;
        assert_eq!(st_cre_get, 200);
        assert!(cre_html.contains("createForm"));

        let create_url = format!("{base_http}/oslc/projects/rover/dialogs/create");
        let created_json = tokio::task::spawn_blocking(move || {
            let mut req = ehttp::Request::new(
                ehttp::Method::POST,
                create_url,
                ehttp::Headers::new(&[("Content-Type", "application/json")]),
            );
            req.body = serde_json::to_vec(&serde_json::json!({
                "kind": "requirement",
                "file": "reqs.sysml",
                "package": "RoverReqs",
                "short_id": "R-2",
                "name": "DialogCreatedReq",
                "doc": "Created via OSLC Dialog",
                "require_constraint": "voltageV >= 24.0"
            }))
            .unwrap();
            let r = ehttp::fetch_blocking(&req).unwrap();
            assert_eq!(
                r.status,
                201,
                "create dialog failed: {}",
                String::from_utf8_lossy(&r.bytes)
            );
            serde_json::from_slice::<serde_json::Value>(&r.bytes).unwrap()
        })
        .await
        .unwrap();
        assert_eq!(
            created_json["oslc:results"][0]["oslc:label"].as_str(),
            Some("DialogCreatedReq")
        );

        let (st_sel2, _, sel_html2) =
            http_get_with_auth(addr, "/oslc/projects/rover/dialogs/select", None).await;
        assert_eq!(st_sel2, 200);
        assert!(sel_html2.contains("DialogCreatedReq"));

        // 4. Mock Codebeamer for /api/v1/alm/fields & HMAC-verified webhook pull
        let cb_app = Router::new()
            .route(
                "/v3/projects/5",
                get(|| async { Json(serde_json::json!({ "id": 5, "name": "CBProj" })) }),
            )
            .route(
                "/v3/trackers/77/fields",
                get(|| async {
                    Json(serde_json::json!([
                        { "id": 3, "name": "Summary", "legacyRestName": "name", "type": "TextField" },
                        { "id": 10050, "name": "SysML Require", "legacyRestName": "customField[0]", "type": "WikiTextField" }
                    ]))
                }),
            )
            .route(
                "/v3/items/query",
                post(|| async {
                    Json(serde_json::json!({
                        "total": 1,
                        "items": [{
                            "id": 903,
                            "name": "WebhookPulledReq",
                            "description": "Synced automatically from webhook.",
                            "version": 1,
                            "tracker": { "id": 77 }
                        }]
                    }))
                }),
            );
        let cb_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let cb_addr = cb_listener.local_addr().unwrap();
        let cb_srv = tokio::spawn(async move {
            let _ = axum::serve(cb_listener, cb_app).await;
        });

        let fields_url = format!("{base_http}/api/v1/alm/fields");
        let fields_resp = tokio::task::spawn_blocking(move || {
            let mut req = ehttp::Request::new(
                ehttp::Method::POST,
                fields_url,
                ehttp::Headers::new(&[("Content-Type", "application/json")]),
            );
            req.body = serde_json::to_vec(&serde_json::json!({
                "profile": {
                    "name": "cb",
                    "provider": "codebeamer",
                    "base_url": format!("http://{cb_addr}"),
                    "project_id": "5",
                    "auth": { "kind": "none" },
                    "trackers": []
                },
                "credentials": {},
                "tracker_id": "77"
            }))
            .unwrap();
            let r = ehttp::fetch_blocking(&req).unwrap();
            assert_eq!(r.status, 200);
            serde_json::from_slice::<serde_json::Value>(&r.bytes).unwrap()
        })
        .await
        .unwrap();
        let fields_arr = fields_resp["fields"].as_array().unwrap();
        assert_eq!(fields_arr.len(), 2);
        assert_eq!(fields_arr[1]["custom"].as_bool(), Some(true));

        // Register automation with webhook secret env var
        std::env::set_var("SYSSUR_TEST_CB_WH_SECRET", "top-secret-hmac");
        let reg_url = format!("{base_http}/api/v1/alm/automation/register");
        let base_http_c = base_http.clone();
        tokio::task::spawn_blocking(move || {
            let mut req = ehttp::Request::new(
                ehttp::Method::POST,
                reg_url,
                ehttp::Headers::new(&[("Content-Type", "application/json")]),
            );
            req.body = serde_json::to_vec(&serde_json::json!({
                "project_id": "rover",
                "profile": {
                    "name": "cb",
                    "provider": "codebeamer",
                    "base_url": format!("http://{cb_addr}"),
                    "project_id": "5",
                    "auth": { "kind": "none" },
                    "trackers": [{
                        "tracker_id": "77",
                        "tracker_name": "System Requirements",
                        "item_kind": "requirement",
                        "target_file": "reqs.sysml",
                        "target_package": "RoverReqs"
                    }],
                    "automation": {
                        "enabled": true,
                        "direction": "pull",
                        "conflict_strategy": "skip",
                        "webhook_secret_env": "SYSSUR_TEST_CB_WH_SECRET"
                    }
                },
                "credentials": {}
            }))
            .unwrap();
            let r = ehttp::fetch_blocking(&req).unwrap();
            assert_eq!(r.status, 200);

            // Invalid signature rejected with 401
            let wh_url = format!("{base_http_c}/api/v1/alm/webhooks/rover/cb");
            let wh_payload = serde_json::to_vec(&serde_json::json!({ "trackerId": 77 })).unwrap();
            let mut bad_req = ehttp::Request::new(
                ehttp::Method::POST,
                wh_url.clone(),
                ehttp::Headers::new(&[
                    ("Content-Type", "application/json"),
                    ("X-Codebeamer-Signature", "sha256=deadbeef"),
                ]),
            );
            bad_req.body = wh_payload.clone();
            let bad_resp = ehttp::fetch_blocking(&bad_req).unwrap();
            assert_eq!(bad_resp.status, 401);

            // Valid HMAC-SHA256 signature accepted and pulls WebhookPulledReq
            let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, b"top-secret-hmac");
            let tag = ring::hmac::sign(&key, &wh_payload);
            let mut hex_sig = String::from("sha256=");
            for b in tag.as_ref() {
                hex_sig.push_str(&format!("{b:02x}"));
            }
            let mut ok_req = ehttp::Request::new(
                ehttp::Method::POST,
                wh_url,
                ehttp::Headers::new(&[
                    ("Content-Type", "application/json"),
                    ("X-Codebeamer-Signature", &hex_sig),
                ]),
            );
            ok_req.body = wh_payload;
            let ok_resp = ehttp::fetch_blocking(&ok_req).unwrap();
            assert_eq!(
                ok_resp.status,
                200,
                "webhook failed: {}",
                String::from_utf8_lossy(&ok_resp.bytes)
            );
            let run_json: serde_json::Value = serde_json::from_slice(&ok_resp.bytes).unwrap();
            assert_eq!(run_json["pulled"].as_u64(), Some(1));
        })
        .await
        .unwrap();

        // Confirm pulled item now appears in OSLC selection dialog & automation run log
        let (st_sel3, _, sel_html3) =
            http_get_with_auth(addr, "/oslc/projects/rover/dialogs/select", None).await;
        assert_eq!(st_sel3, 200);
        assert!(sel_html3.contains("WebhookPulledReq"));

        let (st_auto, _, auto_json_str) =
            http_get_with_auth(addr, "/api/v1/alm/automation", None).await;
        assert_eq!(st_auto, 200);
        let auto_json: serde_json::Value = serde_json::from_str(&auto_json_str).unwrap();
        assert_eq!(auto_json["registrations"].as_array().unwrap().len(), 1);
        assert_eq!(auto_json["runs"].as_array().unwrap().len(), 1);

        // Delete registration
        let del_url = format!("{base_http}/api/v1/alm/automation/rover/cb");
        tokio::task::spawn_blocking(move || {
            let req = ehttp::Request::new(ehttp::Method::DELETE, del_url, ehttp::Headers::new(&[]));
            let r = ehttp::fetch_blocking(&req).unwrap();
            assert_eq!(r.status, 200);
        })
        .await
        .unwrap();

        std::env::remove_var("SYSSUR_TEST_CB_WH_SECRET");
        cb_srv.abort();
        srv.abort();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn api_v1_sim_capabilities_fmu_inspect_and_run_work() {
        let root = std::env::temp_dir().join(format!("syssur_srv_sim_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let store = SqliteStore::connect(&format!("sqlite://{}", root.join("sim.db").display()))
            .await
            .unwrap();
        let app = build_router(store, root.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let srv = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let (st_cap, _, cap_body) = http_get(addr, "/api/v1/sim/capabilities").await;
        assert_eq!(st_cap, 200);
        assert!(cap_body.contains("OpenModelica"));

        let fmu = syssur_sim::fmi::archive::build_fmi3_virtual_archive(
            "SrvTestPlant",
            &[
                ("throttleCmd", "input", 0.5),
                ("vehicleSpeedKph", "output", 0.0),
            ],
            true,
        )
        .unwrap();
        use base64::Engine as _;
        let b64 = base64::engine::general_purpose::STANDARD.encode(&fmu);
        let insp_req = serde_json::json!({ "fmu_base64": b64 }).to_string();
        let (st_i, _, insp_body) = http_post_json(addr, "/api/v1/sim/fmu/inspect", &insp_req).await;
        assert_eq!(st_i, 200);
        assert!(insp_body.contains("SrvTestPlant"));

        let run_req = serde_json::json!({
            "fmu_base64": b64,
            "config": { "mode": "ModelExchange", "ode_method": "Rk4", "duration_s": 1.0, "step_size_s": 0.25, "parameters": {} }
        })
        .to_string();
        let (st_r, _, run_body) = http_post_json(addr, "/api/v1/sim/fmu/run", &run_req).await;
        assert_eq!(st_r, 200);
        assert!(run_body.contains("vehicleSpeedKph"));

        srv.abort();
        let _ = std::fs::remove_dir_all(&root);
    }
}
