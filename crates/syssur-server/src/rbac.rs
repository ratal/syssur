//! Server-side multi-layer RBAC policy resolver, Admin Policy REST API,
//! Forge-to-DB policy persistence, and persistent Audit Log (`audit_logs`).

use crate::{broadcast_policy_refresh, with_identity, AppState, AuthenticatedUser};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};
use syssur_auth::{
    resolve_policy_for_identity, AuthMode, LocalPolicy, OidcClaimMapping, OriginPolicy,
    PackageVisibility, ProjectPolicyDocument, Role, SubjectPolicyRule, UserIdentity,
};
use syssur_store::forge::{ForgePermissionSyncResult, ForgeRole, ForgeVisibility};
use syssur_store::{AuditLogEntry, ClusterEvent, ProjectStore, StoredProjectPolicy};
use tracing::{info, warn};

/// Operator opt-in for running native FMU libraries and external solver scripts.
pub(crate) const NATIVE_EXECUTION_ENV: &str = "SYSSUR_ENABLE_NATIVE_EXECUTION";

/// Server-wide RBAC configuration loaded from environment variables.
#[derive(Clone, Debug)]
pub(crate) struct ServerPolicyConfig {
    pub(crate) static_policy: Option<ProjectPolicyDocument>,
    pub(crate) claim_mapping: OidcClaimMapping,
    pub(crate) default_role: Role,
    pub(crate) default_visibility: PackageVisibility,
    pub(crate) pg_sync_enabled: bool,
    pub(crate) origins: OriginPolicy,
    pub(crate) native_execution: bool,
}

impl ServerPolicyConfig {
    pub(crate) fn for_auth_mode(mode: AuthMode) -> Self {
        let default_role = match mode {
            // Fail-closed when authentication is enforced; permissive in local dev mode.
            AuthMode::Required => Role::Viewer,
            AuthMode::Optional => Role::Viewer,
            AuthMode::Disabled => Role::Admin,
        };
        Self {
            static_policy: None,
            claim_mapping: OidcClaimMapping::default(),
            default_role,
            default_visibility: PackageVisibility::WhiteBox,
            pg_sync_enabled: true,
            origins: OriginPolicy::default(),
            native_execution: false,
        }
    }

    pub(crate) fn from_env(mode: AuthMode) -> Result<Self, String> {
        let mut cfg = Self::for_auth_mode(mode);
        cfg.origins = OriginPolicy::from_env()?;
        if let Ok(raw) = std::env::var(NATIVE_EXECUTION_ENV) {
            let value = raw.trim().to_ascii_lowercase();
            cfg.native_execution = matches!(value.as_str(), "1" | "true" | "on" | "yes");
        }

        if let Ok(raw_role) = std::env::var("SYSSUR_DEFAULT_ROLE") {
            let trimmed = raw_role.trim();
            if !trimmed.is_empty() {
                cfg.default_role = Role::from_str(trimmed)?;
            }
        }
        if let Ok(raw_vis) = std::env::var("SYSSUR_DEFAULT_VISIBILITY") {
            let trimmed = raw_vis.trim();
            if !trimmed.is_empty() {
                cfg.default_visibility = PackageVisibility::from_str(trimmed)?;
            }
        }
        if let Ok(path) = std::env::var("SYSSUR_POLICY_FILE") {
            let trimmed = path.trim();
            if !trimmed.is_empty() {
                let raw = std::fs::read_to_string(trimmed)
                    .map_err(|e| format!("Failed to read SYSSUR_POLICY_FILE '{trimmed}': {e}"))?;
                cfg.static_policy = Some(ProjectPolicyDocument::from_json_or_legacy(&raw)?);
            }
        }
        if let Ok(raw_sync) = std::env::var("SYSSUR_PG_SYNC") {
            let v = raw_sync.trim().to_ascii_lowercase();
            cfg.pg_sync_enabled = !matches!(v.as_str(), "0" | "false" | "off" | "no");
        }
        Ok(cfg)
    }
}

pub(crate) fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Loads (with in-memory cache invalidated on updates / `LISTEN/NOTIFY`) the persisted
/// [`ProjectPolicyDocument`] for `project_id`.
pub(crate) async fn load_project_policy_doc(
    state: &AppState,
    project_id: &str,
) -> Option<ProjectPolicyDocument> {
    {
        if let Some(entry) = state.policies.get_policy(project_id).await {
            return entry;
        }
    }

    let loaded = match state.store.load_project_policy(project_id).await {
        Ok(Some(stored)) => match ProjectPolicyDocument::from_json_or_legacy(&stored.policy_json) {
            Ok(mut doc) => {
                if doc.project_id.is_empty() {
                    doc.project_id = project_id.to_string();
                }
                doc.updated_by = Some(stored.updated_by);
                doc.updated_at_unix = stored.updated_at_unix;
                Some(doc)
            }
            Err(err) => {
                warn!(project_id, error = %err, "failed to deserialize stored project policy");
                None
            }
        },
        Ok(None) => None,
        Err(err) => {
            warn!(project_id, error = %err, "failed to load project policy from store");
            None
        }
    };

    state.policies.put_policy(project_id, loaded.clone()).await;
    loaded
}

/// Invalidates the cached policy for `project_id` so the next lookup reads from DB.
pub(crate) async fn invalidate_policy_cache(state: &AppState, project_id: &str) {
    state.policies.invalidate_policy(project_id).await;
}

/// Resolves the effective [`LocalPolicy`] for `user` on `project_id`.
pub(crate) async fn resolve_user_policy(
    state: &AppState,
    project_id: &str,
    user: &UserIdentity,
) -> LocalPolicy {
    let db_doc = load_project_policy_doc(state, project_id).await;
    // In `Optional` mode, unauthenticated dev requests fall back to Editor when no explicit
    // DB or static policy restricts them; authenticated requests stay fail-closed (`Viewer`).
    let fallback_role = if state.auth.mode() == AuthMode::Optional && !user.authenticated {
        Role::Editor
    } else {
        state.policy_cfg.default_role
    };
    let mut resolved = resolve_policy_for_identity(
        user,
        db_doc.as_ref(),
        state.policy_cfg.static_policy.as_ref(),
        &state.policy_cfg.claim_mapping,
        fallback_role,
        state.policy_cfg.default_visibility,
    );
    // In local dev mode (`SYSSUR_AUTH_MODE=disabled`) without a static policy override,
    // an unauthenticated local developer is never locked out of Admin operations by a
    // project policy whose `default_role` targets authenticated users (unless an explicit
    // rule targets `anonymous`).
    if state.auth.mode() == AuthMode::Disabled
        && !user.authenticated
        && state.policy_cfg.static_policy.is_none()
        && !db_doc.as_ref().is_some_and(|d| {
            d.rules
                .iter()
                .any(|r| r.subject.as_deref() == Some("anonymous"))
        })
    {
        resolved.role = state.policy_cfg.default_role;
    }
    resolved
}

/// Structured audit event payload.
pub(crate) struct AuditEvent<'a> {
    pub(crate) project_id: &'a str,
    pub(crate) user: &'a UserIdentity,
    pub(crate) role: Role,
    pub(crate) action: &'a str,
    pub(crate) target: &'a str,
    pub(crate) outcome: &'a str,
    pub(crate) detail: &'a str,
}

pub(crate) async fn record_audit(state: &AppState, ev: AuditEvent<'_>) {
    let entry = AuditLogEntry {
        id: 0,
        project_id: ev.project_id.to_string(),
        actor_subject: ev.user.subject.clone(),
        actor_name: ev.user.display_name.clone(),
        role: ev.role.as_str().to_string(),
        action: ev.action.to_string(),
        target: ev.target.to_string(),
        outcome: ev.outcome.to_string(),
        detail: ev.detail.to_string(),
        created_at_unix: now_unix_secs(),
    };
    info!(
        project_id = ev.project_id,
        subject = %ev.user.subject,
        role = ev.role.as_str(),
        action = ev.action,
        target = ev.target,
        outcome = ev.outcome,
        detail = ev.detail,
        "audit"
    );
    if let Err(err) = state.store.append_audit_log(&entry).await {
        warn!(project_id = ev.project_id, error = %err, "failed to persist audit log entry");
    }
}

/// Builds a CORS-wrapped `403 Forbidden` JSON response and records the denial in `audit_logs`.
pub(crate) async fn forbidden_response(
    state: &AppState,
    project_id: &str,
    user: &UserIdentity,
    role: Role,
    action: &str,
    target: &str,
    message: &str,
) -> Response {
    record_audit(
        state,
        AuditEvent {
            project_id,
            user,
            role,
            action,
            target,
            outcome: "denied",
            detail: message,
        },
    )
    .await;
    with_identity(
        (
            StatusCode::FORBIDDEN,
            Json(json!({
                "error": "forbidden",
                "role": role.as_str(),
                "message": message,
            })),
        )
            .into_response(),
        user,
    )
}

/// Checks that `user` holds at least `min_role` on `project_id`, returning `Err(403 Response)`
/// and appending an audit entry if denied.
pub(crate) async fn require_min_role(
    state: &AppState,
    project_id: &str,
    user: &UserIdentity,
    min_role: Role,
    action: &str,
    target: &str,
) -> Result<LocalPolicy, Box<Response>> {
    let policy = resolve_user_policy(state, project_id, user).await;
    if policy.role < min_role {
        let msg = format!(
            "Permission denied: action '{action}' requires role '{}' (effective role: '{}')",
            min_role.as_str(),
            policy.role.as_str()
        );
        return Err(Box::new(
            forbidden_response(state, project_id, user, policy.role, action, target, &msg).await,
        ));
    }
    Ok(policy)
}

fn map_forge_role(r: ForgeRole) -> Role {
    match r {
        ForgeRole::Viewer => Role::Viewer,
        ForgeRole::Verifier => Role::Verifier,
        ForgeRole::Editor => Role::Editor,
        ForgeRole::Admin => Role::Admin,
    }
}

fn map_forge_vis(v: ForgeVisibility) -> PackageVisibility {
    match v {
        ForgeVisibility::WhiteBox => PackageVisibility::WhiteBox,
        ForgeVisibility::BlackBox => PackageVisibility::BlackBox,
        ForgeVisibility::Deny => PackageVisibility::Deny,
    }
}

/// Merges a [`ForgePermissionSyncResult`] into a project's persisted [`ProjectPolicyDocument`],
/// preserving manual (non-forge) rules and refreshing forge-managed user rules.
pub(crate) async fn persist_forge_permissions_to_policy(
    state: &AppState,
    project_id: &str,
    forge_res: &ForgePermissionSyncResult,
    actor: &UserIdentity,
) -> Result<ProjectPolicyDocument, String> {
    let mut doc = load_project_policy_doc(state, project_id)
        .await
        .unwrap_or_else(|| ProjectPolicyDocument {
            project_id: project_id.to_string(),
            default_role: Role::Viewer,
            default_visibility: PackageVisibility::WhiteBox,
            default_packages: BTreeMap::new(),
            rules: Vec::new(),
            updated_by: None,
            updated_at_unix: 0,
        });
    doc.project_id = project_id.to_string();
    doc.rules.retain(|r| r.source.as_deref() != Some("forge"));

    for member in &forge_res.members {
        let packages: BTreeMap<String, PackageVisibility> = member
            .packages
            .iter()
            .map(|(k, v)| (k.clone(), map_forge_vis(*v)))
            .collect();
        doc.rules.push(SubjectPolicyRule {
            subject: None,
            username: Some(member.username.clone()),
            email: None,
            group: None,
            oidc_role: None,
            role: map_forge_role(member.role),
            default_visibility: PackageVisibility::WhiteBox,
            packages,
            source: Some("forge".to_string()),
        });
    }

    save_and_broadcast_policy(state, project_id, doc, actor, "forge.sync_permissions").await
}

/// Persists `doc` into `ProjectStore`, invalidates cache, notifies PostgreSQL cluster replicas,
/// pushes live `SyncMessage::PolicyInfo` / `ReadOnlySnapshot` refreshes to connected WebSockets,
/// and records an audit entry.
pub(crate) async fn save_and_broadcast_policy(
    state: &AppState,
    project_id: &str,
    mut doc: ProjectPolicyDocument,
    actor: &UserIdentity,
    audit_action: &str,
) -> Result<ProjectPolicyDocument, String> {
    let now = now_unix_secs();
    doc.project_id = project_id.to_string();
    doc.updated_by = Some(actor.subject.clone());
    doc.updated_at_unix = now;

    let policy_json =
        serde_json::to_string(&doc).map_err(|e| format!("Failed to serialize policy: {e}"))?;
    state
        .store
        .save_project_policy(&StoredProjectPolicy {
            project_id: project_id.to_string(),
            policy_json,
            updated_by: actor.subject.clone(),
            updated_at_unix: now,
        })
        .await
        .map_err(|e| format!("Failed to save project policy: {e}"))?;

    state
        .policies
        .put_policy(project_id, Some(doc.clone()))
        .await;

    if let Err(err) = state
        .store
        .publish_cluster_event(&ClusterEvent::PolicyUpdated {
            project_id: project_id.to_string(),
            origin_node: state.node_id.clone(),
        })
        .await
    {
        warn!(
            project_id,
            error = %err,
            "failed to publish project policy cluster event"
        );
    }

    broadcast_policy_refresh(state, project_id).await;

    record_audit(
        state,
        AuditEvent {
            project_id,
            user: actor,
            role: Role::Admin,
            action: audit_action,
            target: project_id,
            outcome: "allowed",
            detail: &format!("{} subject rules persisted", doc.rules.len()),
        },
    )
    .await;

    Ok(doc)
}

#[derive(Serialize)]
struct ProjectPolicyResponse {
    project_id: String,
    effective_policy: LocalPolicy,
    #[serde(skip_serializing_if = "Option::is_none")]
    document: Option<ProjectPolicyDocument>,
}

/// `GET /api/v1/projects/{project_id}/policy` — returns the caller's effective policy,
/// plus the full editable [`ProjectPolicyDocument`] when the caller has `Role::Admin`.
pub(crate) async fn api_get_project_policy(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Path(project_id): Path<String>,
) -> Response {
    let effective_policy = resolve_user_policy(&state, &project_id, &user).await;
    let document = if effective_policy.role >= Role::Admin {
        Some(
            load_project_policy_doc(&state, &project_id)
                .await
                .unwrap_or_else(|| ProjectPolicyDocument {
                    project_id: project_id.clone(),
                    default_role: state.policy_cfg.default_role,
                    default_visibility: state.policy_cfg.default_visibility,
                    default_packages: BTreeMap::new(),
                    rules: Vec::new(),
                    updated_by: None,
                    updated_at_unix: 0,
                }),
        )
    } else {
        None
    };

    with_identity(
        Json(ProjectPolicyResponse {
            project_id,
            effective_policy,
            document,
        })
        .into_response(),
        &user,
    )
}

/// `PUT /api/v1/projects/{project_id}/policy` — replaces the persisted [`ProjectPolicyDocument`]
/// (Admin only), immediately broadcasting live policy updates to connected WebSocket peers.
pub(crate) async fn api_put_project_policy(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Path(project_id): Path<String>,
    Json(doc): Json<ProjectPolicyDocument>,
) -> Response {
    if let Err(resp) = require_min_role(
        &state,
        &project_id,
        &user,
        Role::Admin,
        "policy.update",
        &project_id,
    )
    .await
    {
        return *resp;
    }

    match save_and_broadcast_policy(&state, &project_id, doc, &user, "policy.update").await {
        Ok(saved) => {
            let effective_policy = resolve_user_policy(&state, &project_id, &user).await;
            with_identity(
                Json(ProjectPolicyResponse {
                    project_id,
                    effective_policy,
                    document: Some(saved),
                })
                .into_response(),
                &user,
            )
        }
        Err(err) => with_identity(
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": err })),
            )
                .into_response(),
            &user,
        ),
    }
}

#[derive(Deserialize)]
pub(crate) struct AuditQueryParams {
    #[serde(default = "default_audit_limit")]
    pub(crate) limit: usize,
}

fn default_audit_limit() -> usize {
    100
}

/// `GET /api/v1/projects/{project_id}/audit` — returns recent governance audit entries (Admin only).
pub(crate) async fn api_get_project_audit(
    AuthenticatedUser(user): AuthenticatedUser,
    State(state): State<AppState>,
    Path(project_id): Path<String>,
    Query(query): Query<AuditQueryParams>,
) -> Response {
    if let Err(resp) = require_min_role(
        &state,
        &project_id,
        &user,
        Role::Admin,
        "audit.read",
        &project_id,
    )
    .await
    {
        return *resp;
    }

    match state.store.query_audit_logs(&project_id, query.limit).await {
        Ok(entries) => with_identity(
            Json(json!({
                "project_id": project_id,
                "entries": entries,
            }))
            .into_response(),
            &user,
        ),
        Err(err) => with_identity(
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": err.to_string() })),
            )
                .into_response(),
            &user,
        ),
    }
}
