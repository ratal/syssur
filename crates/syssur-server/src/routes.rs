use crate::limits::WorkKind;
use crate::rbac;
use crate::state::{AppState, AuthenticatedUser, HealthResponse};
use axum::extract::{Path, Request, State};
use axum::http::{header, HeaderName, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use std::collections::BTreeMap;
use syssur_analysis::eval::{evaluate_expression, verify_workspace_with_solver};
use syssur_auth::{AuthMode, LocalPolicy, Role, UserIdentity};
use syssur_lang::visibility::{project_file_for_policy, FileProjection};
use syssur_lang::SysmlEngine;
use syssur_store::forge::{sync_forge_permissions_blocking, ForgeSyncConfig};
use syssur_store::git_deps::{
    discover_dependencies, resolve_dependencies, GitDependencySpec, DEFAULT_MAX_DEPTH,
};
use tracing::{info, warn};

/// Rejects requests from untrusted browser origins and adds CORS headers for trusted ones.
///
/// This runs before routing, so it also covers WebSocket upgrades, which browsers do not
/// subject to CORS.
pub(crate) async fn enforce_origin_policy(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    let policy = &state.policy_cfg.origins;
    let origin = req.headers().get(header::ORIGIN).cloned();
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .or_else(|| req.uri().authority().map(|a| a.as_str()));
    // A header that is not valid text can never match an allowed origin.
    let origin_text = origin.as_ref().map(|v| v.to_str().unwrap_or(""));
    if let Err(message) = policy.check(origin_text, host) {
        warn!(path = req.uri().path(), %message, "rejected untrusted browser request");
        let message = message.to_string();
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "untrusted_origin", "message": message })),
        )
            .into_response();
    }

    let mut resp = next.run(req).await;
    let headers = resp.headers_mut();
    headers.append(header::VARY, HeaderValue::from_static("Origin"));
    if let Some(origin) = origin {
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin);
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static("GET, POST, PUT, DELETE, OPTIONS"),
        );
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static("content-type, authorization"),
        );
    }
    resp
}

pub(crate) fn with_identity(mut resp: Response, user: &UserIdentity) -> Response {
    if let Ok(val) = HeaderValue::from_str(&user.subject) {
        resp.headers_mut()
            .insert(HeaderName::from_static("x-syssur-subject"), val);
    }
    resp
}

/// Answers `OPTIONS`; [`enforce_origin_policy`] adds the CORS headers.
pub(crate) async fn cors_preflight() -> StatusCode {
    StatusCode::NO_CONTENT
}

fn native_execution_disabled(user: &UserIdentity, operation: &'static str) -> Response {
    crate::diagnostics::api_error(
        StatusCode::FORBIDDEN,
        "native_execution_disabled",
        format!(
            "This server does not run native FMUs or external solver scripts. The operator can enable it with {}=true.",
            rbac::NATIVE_EXECUTION_ENV
        ),
        operation,
        "native execution is disabled",
        user,
    )
}

pub(crate) fn default_true() -> bool {
    true
}

#[derive(Deserialize)]
pub(crate) struct VerifyHttpRequest {
    #[serde(default)]
    pub(crate) project_id: Option<String>,
    pub(crate) files: BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) external_libraries: BTreeMap<String, String>,
    #[serde(default = "default_true")]
    pub(crate) use_z3: bool,
}

#[derive(Deserialize)]
pub(crate) struct EvalHttpRequest {
    #[serde(default)]
    pub(crate) project_id: Option<String>,
    pub(crate) files: BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) external_libraries: BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) scope: Option<String>,
    pub(crate) expression: String,
}

pub(crate) async fn api_auth_me(AuthenticatedUser(user): AuthenticatedUser) -> Response {
    with_identity(Json(&user).into_response(), &user)
}

pub(crate) async fn api_project_sessions(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Path(project_id): Path<String>,
) -> Response {
    let sessions: Vec<UserIdentity> = match state.rooms.get(&project_id).await {
        Some(room) => {
            let guard = room.sessions.lock().await;
            let mut entries: Vec<(u64, UserIdentity)> = guard
                .iter()
                .map(|(id, sess)| (*id, sess.user.clone()))
                .collect();
            entries.sort_by_key(|(id, _)| *id);
            entries.into_iter().map(|(_, u)| u).collect()
        }
        None => Vec::new(),
    };
    with_identity(Json(sessions).into_response(), &user)
}

fn filter_submitted_files(
    policy: Option<&LocalPolicy>,
    files: BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let Some(policy) = policy else {
        return files;
    };
    let graph = SysmlEngine::parse_workspace(&files).graph;
    let mut out = BTreeMap::new();
    for (file, content) in files {
        match project_file_for_policy(&graph, &file, policy) {
            FileProjection::WhiteBox => {
                out.insert(file, content);
            }
            FileProjection::BlackBox(summary) => {
                out.insert(file, summary);
            }
            FileProjection::Deny => {}
        }
    }
    out
}

pub(crate) async fn api_verify(
    State(state): State<AppState>,
    AuthenticatedUser(user): AuthenticatedUser,
    Json(req): Json<VerifyHttpRequest>,
) -> Response {
    info!(subject = %user.subject, authenticated = user.authenticated, "POST /api/v1/verify");
    let policy = match req.project_id.as_deref().filter(|id| !id.trim().is_empty()) {
        Some(project_id) => Some(rbac::resolve_user_policy(&state, project_id, &user).await),
        None => None,
    };
    match state
        .limits
        .run_blocking(WorkKind::Compute, move || {
            let files = filter_submitted_files(policy.as_ref(), req.files);
            verify_workspace_with_solver(&files, &req.external_libraries, req.use_z3)
        })
        .await
    {
        Ok(res) => with_identity(Json(res).into_response(), &user),
        Err(error) => crate::diagnostics::api_work_error("verify_workspace", error, &user),
    }
}

pub(crate) async fn api_eval(
    State(state): State<AppState>,
    AuthenticatedUser(user): AuthenticatedUser,
    Json(req): Json<EvalHttpRequest>,
) -> Response {
    info!(subject = %user.subject, authenticated = user.authenticated, "POST /api/v1/eval");
    let policy = match req.project_id.as_deref().filter(|id| !id.trim().is_empty()) {
        Some(project_id) => Some(rbac::resolve_user_policy(&state, project_id, &user).await),
        None => None,
    };
    match state
        .limits
        .run_blocking(WorkKind::Compute, move || {
            let files = filter_submitted_files(policy.as_ref(), req.files);
            evaluate_expression(
                &files,
                &req.external_libraries,
                req.scope.as_deref(),
                &req.expression,
            )
        })
        .await
    {
        Ok(res) => with_identity(Json(res).into_response(), &user),
        Err(error) => crate::diagnostics::api_work_error("evaluate_expression", error, &user),
    }
}

#[derive(Deserialize)]
pub(crate) struct FmuInspectHttpRequest {
    pub(crate) fmu_base64: String,
}

#[derive(Deserialize)]
pub(crate) struct FmuRunHttpRequest {
    #[serde(default)]
    pub(crate) project_id: Option<String>,
    pub(crate) fmu_base64: String,
    #[serde(default)]
    pub(crate) config: syssur_sim::fmi::FmuRunConfig,
}

pub(crate) async fn api_sim_capabilities(
    State(state): State<AppState>,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    info!(subject = %user.subject, "GET /api/v1/sim/capabilities");
    let native_execution = state.policy_cfg.native_execution;
    match state
        .limits
        .run_blocking(WorkKind::Compute, move || {
            serde_json::json!({
                "native_fmi": native_execution,
                "native_execution": native_execution,
                "solvers": syssur_sim::solvers::probe_solver_capabilities(),
            })
        })
        .await
    {
        Ok(res) => with_identity(Json(res).into_response(), &user),
        Err(error) => {
            crate::diagnostics::api_work_error("probe_simulation_capabilities", error, &user)
        }
    }
}

pub(crate) async fn api_sim_fmu_inspect(
    State(state): State<AppState>,
    AuthenticatedUser(user): AuthenticatedUser,
    Json(req): Json<FmuInspectHttpRequest>,
) -> Response {
    info!(subject = %user.subject, "POST /api/v1/sim/fmu/inspect");
    use base64::Engine as _;
    match state
        .limits
        .run_blocking(WorkKind::Compute, move || {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(req.fmu_base64.trim())
                .map_err(|_| "Invalid base64 FMU payload".to_string())?;
            syssur_sim::fmi::archive::inspect_fmu_bytes(&bytes)
        })
        .await
    {
        Ok(Ok(manifest)) => with_identity(Json(manifest).into_response(), &user),
        Ok(Err(e)) => with_identity((StatusCode::BAD_REQUEST, e).into_response(), &user),
        Err(error) => crate::diagnostics::api_work_error("inspect_fmu", error, &user),
    }
}

pub(crate) async fn api_sim_fmu_run(
    State(state): State<AppState>,
    AuthenticatedUser(user): AuthenticatedUser,
    Json(req): Json<FmuRunHttpRequest>,
) -> Response {
    info!(subject = %user.subject, "POST /api/v1/sim/fmu/run");
    let target = req.project_id.as_deref().unwrap_or_default();
    if let Err(resp) =
        rbac::require_min_role(&state, target, &user, Role::Editor, "sim.fmu_run", target).await
    {
        return *resp;
    }
    use base64::Engine as _;
    let native_execution = state.policy_cfg.native_execution;
    match state
        .limits
        .run_blocking_durable(WorkKind::Compute, move || {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(req.fmu_base64.trim())
                .map_err(|_| "Invalid base64 FMU payload".to_string())?;
            // Archives without native binaries run on the built-in virtual plant.
            let has_native_code = syssur_sim::fmi::archive::inspect_fmu_bytes(&bytes)
                .is_ok_and(|manifest| !manifest.native_binaries.is_empty());
            if has_native_code && !native_execution {
                return Ok::<_, String>(None);
            }
            Ok(Some(syssur_sim::fmi::run_fmu_bytes(&bytes, &req.config)))
        })
        .await
    {
        Ok(Ok(None)) => native_execution_disabled(&user, "run_fmu"),
        Ok(Ok(Some(Ok(res)))) => with_identity(Json(res).into_response(), &user),
        Ok(Ok(Some(Err(error)))) => crate::diagnostics::api_typed_error(
            StatusCode::BAD_REQUEST,
            "fmu_run_failed",
            "The FMU could not be run with the supplied configuration.",
            "run_fmu",
            &error,
            &user,
        ),
        Ok(Err(error)) => with_identity((StatusCode::BAD_REQUEST, error).into_response(), &user),
        Err(error) => crate::diagnostics::api_work_error("run_fmu", error, &user),
    }
}

#[derive(Deserialize)]
pub(crate) struct SolverEvalHttpRequest {
    #[serde(default)]
    pub(crate) project_id: Option<String>,
    #[serde(flatten)]
    pub(crate) request: syssur_sim::solvers::SolverRequest,
}

pub(crate) async fn api_sim_solver_eval(
    State(state): State<AppState>,
    AuthenticatedUser(user): AuthenticatedUser,
    Json(SolverEvalHttpRequest {
        project_id,
        request: req,
    }): Json<SolverEvalHttpRequest>,
) -> Response {
    info!(subject = %user.subject, backend = ?req.backend, "POST /api/v1/sim/solver/eval");
    let target = project_id.as_deref().unwrap_or_default();
    if let Err(resp) = rbac::require_min_role(
        &state,
        target,
        &user,
        Role::Editor,
        "sim.solver_eval",
        target,
    )
    .await
    {
        return *resp;
    }
    if !state.policy_cfg.native_execution {
        return native_execution_disabled(&user, "evaluate_external_solver");
    }
    match state
        .limits
        .run_blocking_durable(WorkKind::Compute, move || {
            syssur_sim::solvers::evaluate_external_solver(&req)
        })
        .await
    {
        Ok(res) => with_identity(Json(res).into_response(), &user),
        Err(error) => crate::diagnostics::api_work_error("evaluate_external_solver", error, &user),
    }
}

#[derive(Deserialize)]
pub(crate) struct DepsResolveHttpRequest {
    #[serde(default)]
    pub(crate) project_id: Option<String>,
    #[serde(default)]
    pub(crate) files: BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) dependencies: Vec<GitDependencySpec>,
    #[serde(default)]
    pub(crate) offline: bool,
    #[serde(default = "default_max_depth")]
    pub(crate) max_depth: usize,
}

pub(crate) fn default_max_depth() -> usize {
    DEFAULT_MAX_DEPTH
}

pub(crate) async fn api_deps_resolve(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Json(req): Json<DepsResolveHttpRequest>,
) -> Response {
    info!(subject = %user.subject, authenticated = user.authenticated, "POST /api/v1/deps/resolve");
    // Resolution makes this host fetch repositories chosen by the caller.
    let target = req.project_id.as_deref().unwrap_or_default();
    if let Err(resp) =
        rbac::require_min_role(&state, target, &user, Role::Editor, "deps.resolve", target).await
    {
        return *resp;
    }
    let cache = state.deps_cache.clone();
    match state
        .limits
        .run_async(WorkKind::Network, async move {
            let mut specs =
                discover_dependencies(None, &req.files).map_err(|error| error.to_string())?;
            for dep in req.dependencies {
                if !specs
                    .iter()
                    .any(|s| s.repo == dep.repo && s.rev == dep.rev && s.subdir == dep.subdir)
                {
                    specs.push(dep);
                }
            }
            Ok::<_, String>(resolve_dependencies(&specs, &cache, req.offline, req.max_depth).await)
        })
        .await
    {
        Ok(Ok(Ok(report))) => with_identity(Json(report).into_response(), &user),
        Ok(Ok(Err(error))) => crate::diagnostics::api_typed_error(
            StatusCode::BAD_GATEWAY,
            "dependency_resolution_failed",
            "Dependency resolution failed.",
            "resolve_dependencies",
            &error,
            &user,
        ),
        Ok(Err(error)) => with_identity((StatusCode::BAD_REQUEST, error).into_response(), &user),
        Err(error) => crate::diagnostics::api_work_error("resolve_dependencies", error, &user),
    }
}

#[derive(Deserialize)]
pub(crate) struct ForgeSyncHttpRequest {
    #[serde(default)]
    pub(crate) project_id: Option<String>,
    pub(crate) config: ForgeSyncConfig,
}

pub(crate) async fn api_forge_sync_permissions(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Json(req): Json<ForgeSyncHttpRequest>,
) -> Response {
    info!(subject = %user.subject, authenticated = user.authenticated, "POST /api/v1/forge/sync-permissions");
    let pid_opt = req.project_id.clone().filter(|s| !s.trim().is_empty());
    if let Some(ref pid) = pid_opt {
        if let Err(resp) = rbac::require_min_role(
            &state,
            pid,
            &user,
            Role::Admin,
            "forge.sync_permissions",
            pid,
        )
        .await
        {
            return *resp;
        }
    }
    match state
        .limits
        .run_blocking(WorkKind::Network, move || {
            sync_forge_permissions_blocking(&req.config)
        })
        .await
    {
        Ok(Ok(result)) => {
            if let Some(pid) = pid_opt {
                if let Err(err) =
                    rbac::persist_forge_permissions_to_policy(&state, &pid, &result, &user).await
                {
                    return crate::diagnostics::api_error(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "forge_permissions_persistence_failed",
                        "Failed to persist the synchronized permissions.",
                        "persist_forge_permissions",
                        err,
                        &user,
                    );
                }
                state.policies.put_permissions(&pid, result.clone()).await;
            }
            with_identity(Json(result).into_response(), &user)
        }
        Ok(Err(error)) => crate::diagnostics::api_error(
            StatusCode::BAD_GATEWAY,
            "forge_sync_failed",
            "Forge permission synchronization failed.",
            "sync_forge_permissions",
            error.to_string(),
            &user,
        ),
        Err(error) => crate::diagnostics::api_work_error("sync_forge_permissions", error, &user),
    }
}

pub(crate) async fn api_forge_get_permissions(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Path(project_id): Path<String>,
) -> Response {
    if let Err(resp) = rbac::require_min_role(
        &state,
        &project_id,
        &user,
        Role::Admin,
        "forge.get_permissions",
        &project_id,
    )
    .await
    {
        return *resp;
    }
    match state.policies.get_permissions(&project_id).await {
        Some(res) => with_identity(Json(res).into_response(), &user),
        None => with_identity(
            (StatusCode::NOT_FOUND, "No synced permissions for project").into_response(),
            &user,
        ),
    }
}

pub(crate) async fn health(State(state): State<AppState>) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        service: "syssur-server",
        auth_mode: state.auth.mode().as_str(),
        db_backend: state.store.backend_name(),
        rbac_enforced: state.auth.mode() != AuthMode::Disabled
            || state.policy_cfg.static_policy.is_some(),
        version: syssur_model::version::APP_VERSION,
        git_sha: syssur_model::version::GIT_SHA,
        build_date: syssur_model::version::BUILD_DATE,
    })
}
