use crate::{with_cors_and_identity, AuthenticatedUser};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
use syssur_alm::{
    build_connector, compute_sync_plan, execute_sync, extract_local_alm_records,
    AlmConnectionProfile, AlmCredentials, AlmFieldInfo, AlmTrackerInfo, SyncDirection,
    SyncExecutionReport, SyncPlan,
};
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
    pub(crate) profile: AlmConnectionProfile,
    #[serde(default)]
    pub(crate) credentials: AlmCredentials,
    #[serde(default)]
    pub(crate) tracker_index: usize,
    pub(crate) files: BTreeMap<String, String>,
    pub(crate) plan: SyncPlan,
}

fn err_response(status: StatusCode, msg: String, user: &crate::UserIdentity) -> Response {
    with_cors_and_identity(
        (status, Json(json!({ "error": msg }))).into_response(),
        user,
    )
}

pub(crate) async fn api_alm_test(
    AuthenticatedUser(user): AuthenticatedUser,
    Json(req): Json<AlmTestHttpRequest>,
) -> Response {
    let res = tokio::task::spawn_blocking(move || -> Result<AlmTestHttpResponse, String> {
        let conn = build_connector(&req.profile, &req.credentials).map_err(|e| e.to_string())?;
        let status_message = conn.test_connection().map_err(|e| e.to_string())?;
        let trackers = conn.list_trackers().unwrap_or_default();
        Ok(AlmTestHttpResponse {
            status_message,
            trackers,
        })
    })
    .await;

    match res {
        Ok(Ok(payload)) => with_cors_and_identity(Json(payload).into_response(), &user),
        Ok(Err(err)) => err_response(StatusCode::BAD_GATEWAY, err, &user),
        Err(err) => err_response(StatusCode::INTERNAL_SERVER_ERROR, err.to_string(), &user),
    }
}

pub(crate) async fn api_alm_fields(
    AuthenticatedUser(user): AuthenticatedUser,
    Json(req): Json<AlmFieldsHttpRequest>,
) -> Response {
    let tid = req.tracker_id;
    let res = tokio::task::spawn_blocking(move || -> Result<AlmFieldsHttpResponse, String> {
        let conn = build_connector(&req.profile, &req.credentials).map_err(|e| e.to_string())?;
        let fields = conn.list_tracker_fields(&tid).map_err(|e| e.to_string())?;
        Ok(AlmFieldsHttpResponse { fields })
    })
    .await;

    match res {
        Ok(Ok(payload)) => with_cors_and_identity(Json(payload).into_response(), &user),
        Ok(Err(err)) => err_response(StatusCode::BAD_GATEWAY, err, &user),
        Err(err) => err_response(StatusCode::INTERNAL_SERVER_ERROR, err.to_string(), &user),
    }
}

pub(crate) async fn api_alm_diff(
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

    let parsed = SysmlEngine::parse_workspace(&req.files);
    let local = extract_local_alm_records(&parsed.graph, &mapping);
    let profile = req.profile;
    let creds = req.credentials;
    let direction = req.direction;

    let res = tokio::task::spawn_blocking(move || -> Result<SyncPlan, String> {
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
    })
    .await;

    match res {
        Ok(Ok(plan)) => with_cors_and_identity(Json(plan).into_response(), &user),
        Ok(Err(err)) => err_response(StatusCode::BAD_GATEWAY, err, &user),
        Err(err) => err_response(StatusCode::INTERNAL_SERVER_ERROR, err.to_string(), &user),
    }
}

pub(crate) async fn api_alm_sync(
    AuthenticatedUser(user): AuthenticatedUser,
    Json(req): Json<AlmSyncHttpRequest>,
) -> Response {
    let Some(mapping) = req.profile.trackers.get(req.tracker_index).cloned() else {
        return err_response(
            StatusCode::BAD_REQUEST,
            format!("Invalid tracker_index {}", req.tracker_index),
            &user,
        );
    };

    let parsed = SysmlEngine::parse_workspace(&req.files);
    let profile = req.profile;
    let creds = req.credentials;
    let files = req.files;
    let plan = req.plan;

    let res = tokio::task::spawn_blocking(move || -> Result<SyncExecutionReport, String> {
        let conn = build_connector(&profile, &creds).map_err(|e| e.to_string())?;
        execute_sync(conn.as_ref(), &files, &parsed.graph, &mapping, &plan)
            .map_err(|e| e.to_string())
    })
    .await;

    match res {
        Ok(Ok(report)) => with_cors_and_identity(Json(report).into_response(), &user),
        Ok(Err(err)) => err_response(StatusCode::BAD_GATEWAY, err, &user),
        Err(err) => err_response(StatusCode::INTERNAL_SERVER_ERROR, err.to_string(), &user),
    }
}
