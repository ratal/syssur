use crate::*;

#[derive(Clone)]
pub(crate) struct PeerSession {
    pub(crate) user: UserIdentity,
    pub(crate) direct_tx: mpsc::UnboundedSender<String>,
}

pub(crate) struct RoomState {
    pub(crate) collab: Mutex<ProjectCollab>,
    pub(crate) sessions: Mutex<HashMap<u64, PeerSession>>,
    pub(crate) next_session_id: AtomicU64,
}

pub(crate) type AlmSyncLockMap = HashMap<(String, String), Arc<Mutex<()>>>;

#[derive(Clone)]
pub(crate) struct AppState {
    pub(crate) store: StoreBackend,
    pub(crate) git_root: PathBuf,
    pub(crate) deps_cache: PathBuf,
    pub(crate) auth: TokenValidator,
    pub(crate) policy_cfg: rbac::ServerPolicyConfig,
    pub(crate) policy_cache: Arc<Mutex<HashMap<String, Option<ProjectPolicyDocument>>>>,
    pub(crate) node_id: String,
    pub(crate) synced_permissions: Arc<Mutex<HashMap<String, ForgePermissionSyncResult>>>,
    pub(crate) rooms: Arc<Mutex<HashMap<String, Arc<RoomState>>>>,
    pub(crate) trs_log: Arc<Mutex<HashMap<String, oslc::TrsState>>>,
    pub(crate) alm_registry:
        Arc<Mutex<HashMap<(String, String), alm_automation::AlmRegisteredConnection>>>,
    pub(crate) alm_runs: Arc<Mutex<Vec<alm_automation::AlmSyncRunRecord>>>,
    pub(crate) alm_sync_locks: Arc<Mutex<AlmSyncLockMap>>,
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

pub(crate) fn extract_query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=')?;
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
