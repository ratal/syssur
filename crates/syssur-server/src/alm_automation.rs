use crate::{
    apply_file_updates_to_room, rbac, with_identity, AppState, AuthenticatedUser, WorkKind,
};
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use syssur_alm::{
    build_connector, compute_sync_plan, execute_sync, extract_local_alm_records, now_unix_secs,
    AlmAutomationConfig, AlmConnectionProfile, AlmCredentials, AlmSecretStore, ConflictResolution,
    SyncActionKind,
};
use syssur_auth::Role;
use syssur_cmd::apply_workspace_edits;
use syssur_lang::SysmlEngine;
use tracing::{info, warn};

const MAX_AUTOMATION_RUNS: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum AlmTriggerKind {
    Webhook,
    Schedule,
    Manual,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct AlmRegisteredConnection {
    pub(crate) project_id: String,
    pub(crate) profile: AlmConnectionProfile,
    #[serde(default)]
    pub(crate) credentials: AlmCredentials,
    #[serde(default)]
    pub(crate) last_run_unix: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct AlmSyncRunRecord {
    pub(crate) timestamp_unix: u64,
    pub(crate) trigger: AlmTriggerKind,
    pub(crate) project_id: String,
    pub(crate) connection: String,
    pub(crate) tracker_count: usize,
    pub(crate) pulled: usize,
    pub(crate) pushed: usize,
    pub(crate) conflicts: usize,
    pub(crate) errors: Vec<String>,
    pub(crate) summary: String,
}

#[derive(Deserialize)]
pub(crate) struct AlmRegisterAutomationRequest {
    pub(crate) project_id: String,
    pub(crate) profile: AlmConnectionProfile,
    #[serde(default)]
    pub(crate) credentials: AlmCredentials,
}

pub(crate) fn hex_decode(raw: &str) -> Option<Vec<u8>> {
    let s = raw.trim();
    if s.is_empty() || !s.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    for i in (0..s.len()).step_by(2) {
        let byte = u8::from_str_radix(&s[i..i + 2], 16).ok()?;
        out.push(byte);
    }
    Some(out)
}

pub(crate) fn verify_hmac_sha256(secret: &str, body: &[u8], signature_header: &str) -> bool {
    let stripped = signature_header
        .trim()
        .strip_prefix("sha256=")
        .or_else(|| signature_header.trim().strip_prefix("SHA256="))
        .unwrap_or(signature_header.trim());
    let Some(sig_bytes) = hex_decode(stripped) else {
        return false;
    };
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, secret.as_bytes());
    ring::hmac::verify(&key, body, &sig_bytes).is_ok()
}

fn resolve_automation_config(profile: &AlmConnectionProfile) -> AlmAutomationConfig {
    profile.automation.clone().unwrap_or_default()
}

pub(crate) async fn run_project_alm_sync(
    state: &AppState,
    project_id: &str,
    profile: AlmConnectionProfile,
    credentials: AlmCredentials,
    tracker_filter: Option<String>,
    trigger: AlmTriggerKind,
) -> Result<AlmSyncRunRecord, String> {
    let state = state.clone();
    let project_id = project_id.to_string();
    let connection = profile.name.clone();
    tokio::spawn(async move {
        state
            .alm
            .with_sync_lock(&project_id, &connection, || {
                run_project_alm_sync_locked(
                    &state,
                    &project_id,
                    profile,
                    credentials,
                    tracker_filter,
                    trigger,
                )
            })
            .await
    })
    .await
    .map_err(|error| format!("ALM sync task failed: {error}"))?
}

async fn run_project_alm_sync_locked(
    state: &AppState,
    project_id: &str,
    profile: AlmConnectionProfile,
    credentials: AlmCredentials,
    tracker_filter: Option<String>,
    trigger: AlmTriggerKind,
) -> Result<AlmSyncRunRecord, String> {
    let _dist_lock = state
        .store
        .acquire_project_lock(project_id, &format!("alm:{}", profile.name))
        .await
        .map_err(|e| format!("Failed to acquire ALM lock: {e}"))?;

    let room = crate::get_or_load_room(state, project_id).await?;
    let initial = room.snapshot().await;
    let mut working_files = initial.texts.clone();

    let auto_cfg = resolve_automation_config(&profile);
    let resolved_creds = AlmSecretStore::load_default().resolve_credentials(&profile, &credentials);

    let mappings: Vec<_> = profile
        .trackers
        .iter()
        .filter(|m| {
            tracker_filter
                .as_deref()
                .is_none_or(|tf| m.tracker_id == tf || m.tracker_name.eq_ignore_ascii_case(tf))
        })
        .cloned()
        .collect();

    if mappings.is_empty() {
        return Err(format!(
            "No matching tracker mapping for connection '{}'",
            profile.name
        ));
    }

    let profile_c = profile.clone();
    let creds_c = resolved_creds.clone();
    let direction = auto_cfg.direction;
    let conflict_strategy = auto_cfg.conflict_strategy;
    let tracker_count = mappings.len();

    let (changed_files, pulled, pushed, conflicts, errors) = state
        .limits
        .run_blocking_durable(WorkKind::Network, move || -> Result<_, String> {
            let conn = build_connector(&profile_c, &creds_c).map_err(|e| e.to_string())?;
            let mut changed_files = BTreeMap::new();
            let mut total_pulled = 0usize;
            let mut total_pushed = 0usize;
            let mut total_conflicts = 0usize;
            let mut total_errors = Vec::new();

            for mapping in &mappings {
                let parsed = SysmlEngine::parse_workspace(&working_files);
                let local = extract_local_alm_records(&parsed.graph, mapping);
                let remote = conn.fetch_items(mapping).map_err(|e| e.to_string())?;
                let mut plan = compute_sync_plan(
                    &local,
                    &remote,
                    direction,
                    mapping,
                    profile_c.provider,
                    &profile_c.name,
                );
                for item in &mut plan.items {
                    if item.action == SyncActionKind::Conflict
                        && item.resolution == ConflictResolution::Skip
                    {
                        item.resolution = conflict_strategy;
                    }
                }
                let plan_conflicts = plan
                    .items
                    .iter()
                    .filter(|i| i.action == SyncActionKind::Conflict)
                    .count();
                let report =
                    execute_sync(conn.as_ref(), &working_files, &parsed.graph, mapping, &plan)
                        .map_err(|e| e.to_string())?;

                total_pulled += report.pulled_created + report.pulled_updated;
                total_pushed += report.pushed_created + report.pushed_updated;
                total_conflicts += plan_conflicts;
                total_errors.extend(report.warnings.clone());

                let changed = apply_workspace_edits(&working_files, &report.text_edits)
                    .map_err(|e| e.to_string())?;
                working_files.extend(changed.clone());
                changed_files.extend(changed);
            }
            Ok((
                changed_files,
                total_pulled,
                total_pushed,
                total_conflicts,
                total_errors,
            ))
        })
        .await
        .map_err(|e| format!("ALM sync admission/deadline failure: {e}"))??;

    let current = room.snapshot().await;
    if let Some(file) = changed_files
        .keys()
        .find(|file| current.texts.get(*file) != initial.texts.get(*file))
    {
        return Err(format!(
            "'{file}' was edited while ALM items were being fetched; no local changes were applied, retry the sync"
        ));
    }
    let updates: Vec<(String, String)> = changed_files.into_iter().collect();
    if !updates.is_empty() {
        let base_iri = format!("http://localhost:8090/oslc/projects/{project_id}/resources");
        let commit_msg = format!(
            "ALM automated sync ({:?}) for '{}': {} pulled, {} pushed",
            trigger, profile.name, pulled, pushed
        );
        apply_file_updates_to_room(
            state,
            project_id,
            &updates,
            &base_iri,
            auto_cfg.auto_commit_git,
            &format!("alm-{}", profile.name),
            &commit_msg,
        )
        .await?;
    }

    let now = now_unix_secs();
    state.alm.mark_run(project_id, &profile.name, now).await;

    let summary = format!(
        "{:?} sync '{}' on project '{}': {} pulled, {} pushed, {} conflicts ({} tracker(s))",
        trigger, profile.name, project_id, pulled, pushed, conflicts, tracker_count
    );
    let rec = AlmSyncRunRecord {
        timestamp_unix: now,
        trigger,
        project_id: project_id.to_string(),
        connection: profile.name.clone(),
        tracker_count,
        pulled,
        pushed,
        conflicts,
        errors,
        summary,
    };

    state.alm.record_run(rec.clone(), MAX_AUTOMATION_RUNS).await;

    info!("{}", rec.summary);
    Ok(rec)
}

/// Webhook senders cannot obtain a user token, so the HMAC signature is their only credential
/// and is mandatory.
pub(crate) async fn api_alm_webhook(
    Path((project_id, connection)): Path<(String, String)>,
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let reg_opt = state.alm.registration(&project_id, &connection).await;
    let Some(entry) = reg_opt else {
        return webhook_error(
            StatusCode::NOT_FOUND,
            format!("No ALM automation registered for ({project_id}, {connection})"),
        );
    };

    let auto_cfg = resolve_automation_config(&entry.profile);
    let secret = auto_cfg
        .webhook_secret_env
        .as_deref()
        .and_then(|env| std::env::var(env).ok())
        .or_else(|| std::env::var("SYSSUR_ALM_WEBHOOK_SECRET").ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let Some(secret) = secret else {
        warn!(
            project_id,
            connection, "rejected ALM webhook: no webhook secret is configured"
        );
        return webhook_error(
            StatusCode::FORBIDDEN,
            "ALM webhooks are disabled until SYSSUR_ALM_WEBHOOK_SECRET or the profile's webhook_secret_env is set",
        );
    };
    let signature = headers
        .get("x-codebeamer-signature")
        .or_else(|| headers.get("x-hub-signature-256"))
        .or_else(|| headers.get("x-syssur-signature"))
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !verify_hmac_sha256(&secret, &body, signature) {
        return webhook_error(
            StatusCode::UNAUTHORIZED,
            "Invalid or missing ALM webhook HMAC-SHA256 signature",
        );
    }

    let tracker_filter = serde_json::from_slice::<Value>(&body).ok().and_then(|v| {
        v.get("trackerId")
            .or_else(|| v.get("tracker_id"))
            .and_then(|t| {
                t.as_str()
                    .map(str::to_string)
                    .or_else(|| t.as_u64().map(|n| n.to_string()))
            })
    });

    match run_project_alm_sync(
        &state,
        &project_id,
        entry.profile,
        entry.credentials,
        tracker_filter,
        AlmTriggerKind::Webhook,
    )
    .await
    {
        Ok(rec) => Json(rec).into_response(),
        Err(err) => webhook_error(StatusCode::BAD_GATEWAY, err),
    }
}

fn webhook_error(status: StatusCode, message: impl Into<String>) -> Response {
    (status, Json(json!({ "error": message.into() }))).into_response()
}

pub(crate) async fn api_alm_automation_list(
    State(state): State<AppState>,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    let entries: Vec<Value> = state
        .alm
        .registrations()
        .await
        .iter()
        .map(|e| {
            json!({
                "project_id": e.project_id,
                "connection": e.profile.name,
                "provider": e.profile.provider,
                "base_url": e.profile.base_url,
                "automation": e.profile.automation,
                "last_run_unix": e.last_run_unix,
                "tracker_count": e.profile.trackers.len(),
            })
        })
        .collect();
    let runs = state.alm.runs().await;
    with_identity(
        Json(json!({ "registrations": entries, "runs": runs })).into_response(),
        &user,
    )
}

pub(crate) async fn api_alm_automation_register(
    State(state): State<AppState>,
    AuthenticatedUser(user): AuthenticatedUser,
    Json(req): Json<AlmRegisterAutomationRequest>,
) -> Response {
    let pid = req.project_id.trim().to_string();
    let cname = req.profile.name.trim().to_string();
    if pid.is_empty() || cname.is_empty() {
        return with_identity(
            (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "project_id and profile.name must be non-empty" })),
            )
                .into_response(),
            &user,
        );
    }
    if let Err(resp) = rbac::require_min_role(
        &state,
        &pid,
        &user,
        Role::Admin,
        "alm.automation.register",
        &cname,
    )
    .await
    {
        return *resp;
    }
    let key = (pid.clone(), cname.clone());
    let entry = AlmRegisteredConnection {
        project_id: pid.clone(),
        profile: req.profile,
        credentials: req.credentials,
        last_run_unix: None,
    };
    state.alm.register(&key.0, &key.1, entry).await;
    rbac::record_audit(
        &state,
        rbac::AuditEvent {
            project_id: &pid,
            user: &user,
            role: Role::Admin,
            action: "alm.automation.register",
            target: &cname,
            outcome: "allowed",
            detail: "registered ALM automation profile",
        },
    )
    .await;
    with_identity(
        Json(json!({ "registered": true, "project_id": pid, "connection": cname })).into_response(),
        &user,
    )
}

pub(crate) async fn api_alm_automation_delete(
    Path((project_id, connection)): Path<(String, String)>,
    State(state): State<AppState>,
    AuthenticatedUser(user): AuthenticatedUser,
) -> Response {
    if let Err(resp) = rbac::require_min_role(
        &state,
        &project_id,
        &user,
        Role::Admin,
        "alm.automation.delete",
        &connection,
    )
    .await
    {
        return *resp;
    }
    let removed = state
        .alm
        .remove_registration(&project_id, &connection)
        .await;
    if removed {
        rbac::record_audit(
            &state,
            rbac::AuditEvent {
                project_id: &project_id,
                user: &user,
                role: Role::Admin,
                action: "alm.automation.delete",
                target: &connection,
                outcome: "allowed",
                detail: "deleted ALM automation profile",
            },
        )
        .await;
        with_identity(
            Json(json!({ "deleted": true, "project_id": project_id, "connection": connection }))
                .into_response(),
            &user,
        )
    } else {
        with_identity(
            (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": "ALM automation registration not found" })),
            )
                .into_response(),
            &user,
        )
    }
}

pub(crate) fn spawn_alm_scheduler(state: AppState) {
    state
        .tasks
        .clone()
        .spawn("alm-automation-scheduler", async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(10));
            loop {
                interval.tick().await;
                let now = now_unix_secs();
                let due: Vec<AlmRegisteredConnection> = state
                    .alm
                    .registrations()
                    .await
                    .into_iter()
                    .filter(|entry| {
                        let Some(ref auto) = entry.profile.automation else {
                            return false;
                        };
                        if !auto.enabled {
                            return false;
                        }
                        let Some(secs) = auto.schedule_interval_secs else {
                            return false;
                        };
                        let effective_secs = secs.max(30);
                        entry
                            .last_run_unix
                            .is_none_or(|prev| now.saturating_sub(prev) >= effective_secs)
                    })
                    .collect();

                for entry in due {
                    let st = state.clone();
                    if let Err(err) = run_project_alm_sync(
                        &st,
                        &entry.project_id,
                        entry.profile,
                        entry.credentials,
                        None,
                        AlmTriggerKind::Schedule,
                    )
                    .await
                    {
                        warn!(
                            "Scheduled ALM sync failed for '{}': {err}",
                            entry.project_id
                        );
                    }
                }
            }
        });
}
