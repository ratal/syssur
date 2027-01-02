use crate::limits::ServerRuntimeLimits;
use crate::rbac;
use crate::services::{AlmService, BackgroundTasks, PolicyService, RoomService, TrsService};
use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Serialize;
use std::path::PathBuf;
use syssur_auth::{TokenValidator, UserIdentity};
use syssur_store::StoreBackend;

#[derive(Clone)]
pub(crate) struct AppState {
    pub(crate) store: StoreBackend,
    pub(crate) git_root: PathBuf,
    pub(crate) deps_cache: PathBuf,
    pub(crate) auth: TokenValidator,
    pub(crate) policy_cfg: rbac::ServerPolicyConfig,
    pub(crate) node_id: String,
    pub(crate) rooms: RoomService,
    pub(crate) policies: PolicyService,
    pub(crate) trs: TrsService,
    pub(crate) alm: AlmService,
    pub(crate) tasks: BackgroundTasks,
    pub(crate) limits: ServerRuntimeLimits,
}

#[derive(Serialize)]
pub(crate) struct HealthResponse {
    pub(crate) status: &'static str,
    pub(crate) service: &'static str,
    pub(crate) auth_mode: &'static str,
    pub(crate) db_backend: &'static str,
    pub(crate) rbac_enforced: bool,
    pub(crate) version: &'static str,
    pub(crate) git_sha: &'static str,
    pub(crate) build_date: &'static str,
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
        let query_token = parts
            .uri
            .query()
            .filter(|_| accepts_query_token(parts))
            .and_then(|q| {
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
                Err(resp)
            }
        }
    }
}

/// URL tokens leak through logs, history and `Referer`, so they are accepted only where a
/// browser cannot set `Authorization`: WebSocket upgrades and embedded OSLC dialogs.
fn accepts_query_token(parts: &Parts) -> bool {
    let is_websocket = parts
        .headers
        .get(header::UPGRADE)
        .is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"websocket"));
    let path = parts.uri.path();
    let is_dialog = parts.method == Method::GET
        && path.starts_with("/oslc/projects/")
        && path.contains("/dialogs/");
    is_websocket || is_dialog
}

pub(crate) fn extract_query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        if k == key {
            return Some(percent_decode(v));
        }
    }
    None
}

pub(crate) fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let byte = raw
                .get(i + 1..i + 3)
                .and_then(|hex| u8::from_str_radix(hex, 16).ok());
            if let Some(b) = byte {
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
