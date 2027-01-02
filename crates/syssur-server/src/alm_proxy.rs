use crate::{rbac, with_identity, AppState, AuthenticatedUser, WorkKind};
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
use syssur_alm::{
    build_connector, compute_sync_plan, execute_sync, extract_local_alm_records,
    AlmConnectionProfile, AlmCredentials, AlmFieldInfo, AlmTrackerInfo, SyncDirection, SyncPlan,
};
use syssur_auth::{Role, UserIdentity};
use syssur_lang::visibility::policy_filtered_graph;
use syssur_lang::SysmlEngine;

#[derive(Deserialize)]
pub(crate) struct AlmTestHttpRequest {
    pub(crate) profile: AlmConnectionProfile,
    #[serde(default)]
    pub(crate) credentials: AlmCredentials,
}

#[derive(Serialize)]
pub(crate) struct AlmTestHttpResponse {
    pub(crate) status_message: String,
    pub(crate) trackers: Vec<AlmTrackerInfo>,
}

#[derive(Deserialize)]
pub(crate) struct AlmFieldsHttpRequest {
    pub(crate) profile: AlmConnectionProfile,
    #[serde(default)]
    pub(crate) credentials: AlmCredentials,
    pub(crate) tracker_id: String,
}

#[derive(Serialize)]
pub(crate) struct AlmFieldsHttpResponse {
    pub(crate) fields: Vec<AlmFieldInfo>,
}

#[derive(Deserialize)]
pub(crate) struct AlmDiffHttpRequest {
    #[serde(default)]
    pub(crate) project_id: Option<String>,
    pub(crate) profile: AlmConnectionProfile,
    #[serde(default)]
    pub(crate) credentials: AlmCredentials,
    #[serde(default)]
    pub(crate) tracker_index: usize,
    #[serde(default)]
    pub(crate) direction: SyncDirection,
    pub(crate) files: BTreeMap<String, String>,
}

#[derive(Deserialize)]
pub(crate) struct AlmSyncHttpRequest {
    #[serde(default)]
    pub(crate) project_id: Option<String>,
    pub(crate) profile: AlmConnectionProfile,
    #[serde(default)]
    pub(crate) credentials: AlmCredentials,
    #[serde(default)]
    pub(crate) tracker_index: usize,
    pub(crate) files: BTreeMap<String, String>,
    pub(crate) plan: SyncPlan,
}

fn err_response(status: StatusCode, msg: String, user: &UserIdentity) -> Response {
    with_identity(
        (status, Json(json!({ "error": msg }))).into_response(),
        user,
    )
}

pub(crate) async fn api_alm_test(
    State(state): State<AppState>,
    AuthenticatedUser(user): AuthenticatedUser,
    Json(req): Json<AlmTestHttpRequest>,
) -> Response {
    let res = state
        .limits
        .run_blocking(WorkKind::Network, move || {
            let conn =
                build_connector(&req.profile, &req.credentials).map_err(|e| e.to_string())?;
            let status_message = conn.test_connection().map_err(|e| e.to_string())?;
            let trackers = conn.list_trackers().map_err(|e| e.to_string())?;
            Ok::<_, String>(AlmTestHttpResponse {
                status_message,
                trackers,
            })
        })
        .await;

    match res {
        Ok(Ok(payload)) => with_identity(Json(payload).into_response(), &user),
        Ok(Err(err)) => err_response(StatusCode::BAD_GATEWAY, err, &user),
        Err(err) => crate::diagnostics::api_work_error("alm_test", err, &user),
    }
}

pub(crate) async fn api_alm_fields(
    State(state): State<AppState>,
    AuthenticatedUser(user): AuthenticatedUser,
    Json(req): Json<AlmFieldsHttpRequest>,
) -> Response {
    let tid = req.tracker_id;
    let res = state
        .limits
        .run_blocking(WorkKind::Network, move || {
            let conn =
                build_connector(&req.profile, &req.credentials).map_err(|e| e.to_string())?;
            let fields = conn.list_tracker_fields(&tid).map_err(|e| e.to_string())?;
            Ok::<_, String>(AlmFieldsHttpResponse { fields })
        })
        .await;

    match res {
        Ok(Ok(payload)) => with_identity(Json(payload).into_response(), &user),
        Ok(Err(err)) => err_response(StatusCode::BAD_GATEWAY, err, &user),
        Err(err) => crate::diagnostics::api_work_error("alm_fields", err, &user),
    }
}

pub(crate) async fn api_alm_diff(
    State(state): State<AppState>,
    AuthenticatedUser(user): AuthenticatedUser,
    Json(req): Json<AlmDiffHttpRequest>,
) -> Response {
    let Some(mapping) = req.profile.trackers.get(req.tracker_index).cloned() else {
        return err_response(
            StatusCode::BAD_REQUEST,
            format!("Invalid tracker_index {}", req.tracker_index),
            &user,
        );
    };

    let pid = req
        .project_id
        .as_deref()
        .or(req.profile.project_id.as_deref())
        .unwrap_or("default");
    let policy = rbac::resolve_user_policy(&state, pid, &user).await;
    let profile = req.profile;
    let creds = req.credentials;
    let direction = req.direction;
    let files = req.files;

    let res = state
        .limits
        .run_blocking(WorkKind::Network, move || {
            let parsed = SysmlEngine::parse_workspace(&files);
            let filtered = policy_filtered_graph(&files, &BTreeMap::new(), &parsed.graph, &policy);
            let local = extract_local_alm_records(filtered.as_ref(), &mapping);
            let conn = build_connector(&profile, &creds).map_err(|e| e.to_string())?;
            let remote = conn.fetch_items(&mapping).map_err(|e| e.to_string())?;
            Ok::<_, String>(compute_sync_plan(
                &local,
                &remote,
                direction,
                &mapping,
                profile.provider,
                &profile.name,
            ))
        })
        .await;

    match res {
        Ok(Ok(plan)) => with_identity(Json(plan).into_response(), &user),
        Ok(Err(err)) => err_response(StatusCode::BAD_GATEWAY, err, &user),
        Err(err) => crate::diagnostics::api_work_error("alm_diff", err, &user),
    }
}

pub(crate) async fn api_alm_sync(
    State(state): State<AppState>,
    AuthenticatedUser(user): AuthenticatedUser,
    Json(req): Json<AlmSyncHttpRequest>,
) -> Response {
    let pid = req
        .project_id
        .clone()
        .or_else(|| req.profile.project_id.clone())
        .unwrap_or_else(|| "default".to_string());
    let policy = match rbac::require_min_role(
        &state,
        &pid,
        &user,
        Role::Editor,
        "alm.sync",
        &req.profile.name,
    )
    .await
    {
        Ok(p) => p,
        Err(resp) => return *resp,
    };

    let Some(mapping) = req.profile.trackers.get(req.tracker_index).cloned() else {
        return err_response(
            StatusCode::BAD_REQUEST,
            format!("Invalid tracker_index {}", req.tracker_index),
            &user,
        );
    };

    let profile = req.profile;
    let profile_name = profile.name.clone();
    let creds = req.credentials;
    let files = req.files;
    let plan = req.plan;
    let work_policy = policy.clone();
    let dist_lock = match state
        .store
        .acquire_project_lock(&pid, &format!("alm:{}", profile.name))
        .await
    {
        Ok(lock) => lock,
        Err(error) => {
            return err_response(
                StatusCode::SERVICE_UNAVAILABLE,
                format!("Failed to acquire ALM lock: {error}"),
                &user,
            );
        }
    };

    let res = state
        .limits
        .run_blocking_durable(WorkKind::Network, move || {
            let _dist_lock = dist_lock;
            let parsed = SysmlEngine::parse_workspace(&files);
            let filtered =
                policy_filtered_graph(&files, &BTreeMap::new(), &parsed.graph, &work_policy)
                    .into_owned();
            let conn = build_connector(&profile, &creds).map_err(|e| e.to_string())?;
            execute_sync(conn.as_ref(), &files, &filtered, &mapping, &plan)
                .map_err(|e| e.to_string())
        })
        .await;

    match res {
        Ok(Ok(report)) => {
            rbac::record_audit(
                &state,
                rbac::AuditEvent {
                    project_id: &pid,
                    user: &user,
                    role: policy.role,
                    action: "alm.sync",
                    target: &profile_name,
                    outcome: "allowed",
                    detail: &format!(
                        "pulled={} pushed={}",
                        report.pulled_created + report.pulled_updated,
                        report.pushed_created + report.pushed_updated
                    ),
                },
            )
            .await;
            with_identity(Json(report).into_response(), &user)
        }
        Ok(Err(err)) => err_response(StatusCode::BAD_GATEWAY, err, &user),
        Err(err) => crate::diagnostics::api_work_error("alm_sync", err, &user),
    }
}
