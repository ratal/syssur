use crate::oslc;
use crate::rbac;
use crate::routes::with_identity;
use crate::services::{PeerSender, PeerSession, RoomState};
use crate::state::{AppState, AuthenticatedUser};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures_util::{SinkExt, StreamExt};
use std::collections::BTreeMap;
use std::sync::Arc;
use syssur_auth::{AccessPolicy, Role, UserIdentity, WriteScope};
use syssur_collab::{color_for_user_id, FileDoc, SyncMessage, UserPresence};
use syssur_lang::visibility::{
    is_verification_only_diff, package_for_element_id, packages_in_file, project_file_for_policy,
    FileProjection,
};
use syssur_lang::SysmlEngine;
use syssur_store::{project_repo_dir, ClusterEvent, ProjectStore, StoredFileSnapshot};
use tracing::{info, warn};

pub(crate) async fn ws_handler(
    AuthenticatedUser(user): AuthenticatedUser,
    Path(project_id): Path<String>,
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
) -> Response {
    match get_or_load_room(&state, &project_id).await {
        Ok(room) => ws
            .on_upgrade(move |socket| handle_socket(project_id, socket, state, user, room))
            .into_response(),
        Err(err) => {
            warn!(project_id, error = %err, "failed to load WebSocket room");
            with_identity(
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(serde_json::json!({
                        "error": "room_load_failed",
                        "message": err,
                    })),
                )
                    .into_response(),
                &user,
            )
        }
    }
}

pub(crate) async fn get_or_load_room(
    state: &AppState,
    project_id: &str,
) -> Result<Arc<RoomState>, String> {
    state.rooms.get_or_load(&state.store, project_id).await
}

/// Longest time one outbound message may take before the peer is considered stalled.
const PEER_SEND_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);

fn encode_sync(msg: &SyncMessage) -> Option<String> {
    serde_json::to_string(msg)
        .inspect_err(|err| warn!(error = %err, "failed to serialize sync message"))
        .ok()
}

pub(crate) fn send_sync(tx: &PeerSender, msg: &SyncMessage) {
    if let Some(json) = encode_sync(msg) {
        tx.send(json);
    }
}

/// Like [`send_sync`], but waits for queue space instead of disconnecting the peer.
async fn send_sync_waiting(tx: &PeerSender, msg: &SyncMessage) {
    if let Some(json) = encode_sync(msg) {
        tx.send_waiting(json).await;
    }
}

pub(crate) fn send_policy_info(tx: &PeerSender, policy: &syssur_auth::LocalPolicy) {
    send_sync(
        tx,
        &SyncMessage::PolicyInfo {
            role: policy.role.as_str().to_string(),
            default_visibility: policy.default_visibility.as_str().to_string(),
            packages: policy.wire_package_map(),
        },
    );
}

/// Pushes a live `PolicyInfo` + updated `ReadOnlySnapshot` refresh to all active WebSocket peers
/// in `project_id` whenever an Admin updates the project's policy or Forge permissions sync.
pub(crate) async fn broadcast_policy_refresh(state: &AppState, project_id: &str) {
    let room_opt = state.rooms.get(project_id).await;
    let Some(room) = room_opt else {
        return;
    };
    let snapshot = room.snapshot().await;
    let (all_texts, graph) = (&snapshot.texts, &snapshot.graph);
    let peers: Vec<PeerSession> = {
        let guard = room.sessions.lock().await;
        guard.values().cloned().collect()
    };
    for peer in peers {
        let policy = rbac::resolve_user_policy(state, project_id, &peer.user).await;
        send_policy_info(&peer.direct_tx, &policy);
        for file in all_texts.keys() {
            if let FileProjection::BlackBox(summary) = project_file_for_policy(graph, file, &policy)
            {
                send_sync(
                    &peer.direct_tx,
                    &SyncMessage::ReadOnlySnapshot {
                        file: file.to_string(),
                        content: summary,
                    },
                );
            }
        }
    }
}

/// Fans out a canonical file update to each connected peer according to that peer's effective
/// package visibility:
/// - `WhiteBox` -> raw Loro CRDT `SyncMessage::Delta`
/// - `BlackBox` -> sanitized read-only `SyncMessage::ReadOnlySnapshot`
/// - `Deny` -> omitted completely
pub(crate) async fn fanout_file_update(
    state: &AppState,
    room: &RoomState,
    project_id: &str,
    file: &str,
    delta_bytes: &[u8],
    graph: &syssur_model::DefinitionGraph,
) {
    let peers: Vec<PeerSession> = {
        let guard = room.sessions.lock().await;
        guard.values().cloned().collect()
    };
    let raw_delta_json = match serde_json::to_string(&SyncMessage::Delta {
        file: file.to_string(),
        bytes: delta_bytes.to_vec(),
    }) {
        Ok(json) => json,
        Err(err) => {
            warn!(file, error = %err, "failed to serialize CRDT delta");
            return;
        }
    };

    for peer in peers {
        let policy = rbac::resolve_user_policy(state, project_id, &peer.user).await;
        match project_file_for_policy(graph, file, &policy) {
            FileProjection::WhiteBox => {
                peer.direct_tx.send(raw_delta_json.clone());
            }
            FileProjection::BlackBox(summary) => {
                send_sync(
                    &peer.direct_tx,
                    &SyncMessage::ReadOnlySnapshot {
                        file: file.to_string(),
                        content: summary,
                    },
                );
            }
            FileProjection::Deny => {}
        }
    }
}

/// Fans out a `Presence` update, masking `active_file` and `selected_instance` for any recipient
/// whose policy denies access to that file or package.
pub(crate) async fn fanout_presence(
    state: &AppState,
    room: &RoomState,
    project_id: &str,
    presence: &UserPresence,
    graph: &syssur_model::DefinitionGraph,
) {
    let peers: Vec<PeerSession> = {
        let guard = room.sessions.lock().await;
        guard.values().cloned().collect()
    };
    for peer in peers {
        let policy = rbac::resolve_user_policy(state, project_id, &peer.user).await;
        let mut p = presence.clone();
        if let Some(ref af) = p.active_file {
            if matches!(
                project_file_for_policy(graph, af, &policy),
                FileProjection::Deny
            ) {
                p.active_file = None;
                p.selected_instance = None;
                p.active_view = None;
                p.cursor_world = None;
            }
        }
        if let Some(ref sel) = p.selected_instance {
            if let Some(pkg) = package_for_element_id(graph, sel) {
                if !policy.can_read_package(&pkg) {
                    p.selected_instance = None;
                }
            }
        }
        send_sync(&peer.direct_tx, &SyncMessage::Presence(p));
    }
}

pub(crate) async fn fanout_all_peers(room: &RoomState, msg: &SyncMessage) {
    let Ok(json) = serde_json::to_string(msg) else {
        return;
    };
    let peers: Vec<PeerSession> = {
        let guard = room.sessions.lock().await;
        guard.values().cloned().collect()
    };
    for peer in peers {
        peer.direct_tx.send(json.clone());
    }
}

/// Listens to PostgreSQL `LISTEN/NOTIFY` cluster events so multiple `syssur-server` replicas
/// stay synchronized on file snapshots and policy changes without Redis or Kafka.
pub(crate) fn spawn_cluster_event_relay(state: AppState) {
    let Some(mut rx) = state.store.subscribe_cluster_events() else {
        warn!("PostgreSQL cluster synchronization requested without an event subscription");
        return;
    };
    let task_state = state.clone();
    state.tasks.spawn("cluster-event-relay", async move {
        loop {
            match rx.recv().await {
                Ok(ClusterEvent::FileUpdated {
                    project_id,
                    file_path,
                    origin_node,
                }) => {
                    if origin_node == task_state.node_id {
                        continue;
                    }
                    let room_opt = task_state.rooms.get(&project_id).await;
                    let Some(room) = room_opt else {
                        continue;
                    };
                    let snapshot = task_state
                        .store
                        .load_file_snapshot(&project_id, &file_path)
                        .await;
                    match snapshot {
                        Ok(Some(snap)) => {
                            let delta_bytes = {
                                let mut collab = room.collab.lock().await;
                                if !snap.crdt_snapshot.is_empty() {
                                    if let Err(err) =
                                        collab.import_file_delta(&file_path, &snap.crdt_snapshot)
                                    {
                                        warn!(
                                            project_id = %project_id,
                                            file_path = %file_path,
                                            error = %err,
                                            "failed to apply cluster CRDT snapshot"
                                        );
                                        continue;
                                    }
                                    snap.crdt_snapshot
                                } else {
                                    if let Err(err) = collab.open_file(&file_path, &snap.content) {
                                        warn!(
                                            project_id = %project_id,
                                            file_path = %file_path,
                                            error = %err,
                                            "failed to open cluster file snapshot"
                                        );
                                        continue;
                                    }
                                    match collab.files.get(&file_path).map(FileDoc::export_snapshot)
                                    {
                                        Some(Ok(bytes)) => bytes,
                                        Some(Err(err)) => {
                                            warn!(
                                                project_id = %project_id,
                                                file_path = %file_path,
                                                error = %err,
                                                "failed to export cluster file snapshot"
                                            );
                                            continue;
                                        }
                                        None => {
                                            warn!(
                                                project_id = %project_id,
                                                file_path = %file_path,
                                                "cluster snapshot created no CRDT document"
                                            );
                                            continue;
                                        }
                                    }
                                }
                            };
                            let snapshot = room.snapshot().await;
                            fanout_file_update(
                                &task_state,
                                &room,
                                &project_id,
                                &file_path,
                                &delta_bytes,
                                &snapshot.graph,
                            )
                            .await;
                        }
                        Ok(None) => warn!(
                            project_id = %project_id,
                            file_path = %file_path,
                            "cluster file update referenced a missing snapshot"
                        ),
                        Err(err) => warn!(
                            project_id = %project_id,
                            file_path = %file_path,
                            error = %err,
                            "failed to load cluster file snapshot"
                        ),
                    }
                }
                Ok(ClusterEvent::PolicyUpdated {
                    project_id,
                    origin_node,
                }) => {
                    if origin_node == task_state.node_id {
                        continue;
                    }
                    rbac::invalidate_policy_cache(&task_state, &project_id).await;
                    broadcast_policy_refresh(&task_state, &project_id).await;
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                    warn!(
                        lagged = n,
                        "cluster event relay lagged; clearing policy cache"
                    );
                    task_state.policies.clear_policies().await;
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                    warn!("cluster event relay closed");
                    break;
                }
            }
        }
    });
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
    let room = get_or_load_room(state, project_id).await?;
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
                let snapshot = doc
                    .export_snapshot()
                    .map_err(|err| format!("Failed to export CRDT snapshot for {file}: {err}"))?;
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
        collab.snapshot_texts()
    };

    for snap in &snapshots {
        state
            .store
            .save_file_snapshot(snap)
            .await
            .map_err(|e| format!("Failed to persist {}: {e}", snap.file_path))?;
        if let Err(err) = state
            .store
            .publish_cluster_event(&ClusterEvent::FileUpdated {
                project_id: project_id.to_string(),
                file_path: snap.file_path.clone(),
                origin_node: state.node_id.clone(),
            })
            .await
        {
            warn!(
                project_id,
                file_path = %snap.file_path,
                error = %err,
                "failed to publish file cluster event"
            );
        }
    }
    let parsed = syssur_analysis::parse_and_analyze(&all_texts);
    state
        .store
        .replace_trace_links(project_id, &parsed.graph.trace_links)
        .await
        .map_err(|err| format!("Failed to persist trace links for {project_id}: {err}"))?;
    oslc::record_trs_snapshot(state, project_id, &parsed.graph, origin_base_iri).await;
    for (file, bytes) in &wire_deltas {
        fanout_file_update(state, &room, project_id, file, bytes, &parsed.graph).await;
    }
    if commit_git {
        let repo_dir = project_repo_dir(&state.git_root, project_id)
            .map_err(|e| format!("Git auto-commit failed: {e}"))?;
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

pub(crate) async fn handle_socket(
    project_id: String,
    socket: WebSocket,
    state: AppState,
    user: UserIdentity,
    loaded_room: Arc<RoomState>,
) {
    let (mut ws_tx, mut ws_rx) = socket.split();
    let (direct_tx, mut direct_rx) = PeerSender::channel();
    let (room, session_id) = state
        .rooms
        .join_loaded(&project_id, loaded_room, user.clone(), direct_tx.clone())
        .await;
    info!(
        project_id = %project_id,
        session_id,
        subject = %user.subject,
        display_name = %user.display_name,
        authenticated = user.authenticated,
        "websocket peer connected"
    );

    // Send server's filtered Hello VersionVector map immediately on connect (WhiteBox files only).
    {
        let policy = rbac::resolve_user_policy(&state, &project_id, &user).await;
        let snapshot = room.snapshot().await;
        let mut allowed_versions = BTreeMap::new();
        for (file, vv) in &snapshot.versions {
            if matches!(
                project_file_for_policy(&snapshot.graph, file, &policy),
                FileProjection::WhiteBox
            ) {
                allowed_versions.insert(file.clone(), vv.clone());
            }
        }
        send_sync(
            &direct_tx,
            &SyncMessage::Hello {
                versions: allowed_versions,
            },
        );
    }

    let sender_handle = direct_tx.clone();
    let send_task = state.tasks.spawn("websocket-sender", async move {
        while let Some(msg) = direct_rx.recv().await {
            let sent =
                tokio::time::timeout(PEER_SEND_TIMEOUT, ws_tx.send(Message::Text(msg.into())));
            if !matches!(sent.await, Ok(Ok(()))) {
                break;
            }
        }
        sender_handle.disconnect();
    });

    loop {
        let received = tokio::select! {
            received = ws_rx.next() => received,
            () = direct_tx.disconnected() => {
                info!(project_id = %project_id, session_id, "closing websocket: outbound delivery stopped");
                break;
            }
        };
        let text = match received {
            Some(Ok(Message::Text(text))) => text,
            Some(Ok(Message::Close(frame))) => {
                tracing::debug!(?frame, "websocket close frame received");
                break;
            }
            Some(Ok(_)) => continue,
            Some(Err(err)) => {
                warn!(
                    project_id = %project_id,
                    session_id,
                    error = %err,
                    "websocket receive failed"
                );
                break;
            }
            None => break,
        };
        let Ok(msg) = serde_json::from_str::<SyncMessage>(&text) else {
            warn!(
                project_id = %project_id,
                session_id,
                "ignoring malformed sync message"
            );
            continue;
        };

        match msg {
            SyncMessage::Hello { versions } => {
                let policy = rbac::resolve_user_policy(&state, &project_id, &user).await;
                send_policy_info(&direct_tx, &policy);
                let snapshot = room.snapshot().await;
                let missing = {
                    let collab = room.collab.lock().await;
                    match collab.compute_missing_deltas(&versions) {
                        Ok(deltas) => deltas,
                        Err(err) => {
                            warn!(
                                project_id = %project_id,
                                session_id,
                                error = %err,
                                "failed to compute missing CRDT deltas"
                            );
                            Vec::new()
                        }
                    }
                };
                for (file, bytes) in missing {
                    if matches!(
                        project_file_for_policy(&snapshot.graph, &file, &policy),
                        FileProjection::WhiteBox
                    ) {
                        send_sync_waiting(&direct_tx, &SyncMessage::Delta { file, bytes }).await;
                    }
                }
                for file in snapshot.texts.keys() {
                    if let FileProjection::BlackBox(summary) =
                        project_file_for_policy(&snapshot.graph, file, &policy)
                    {
                        send_sync_waiting(
                            &direct_tx,
                            &SyncMessage::ReadOnlySnapshot {
                                file: file.to_string(),
                                content: summary,
                            },
                        )
                        .await;
                    }
                }
            }
            SyncMessage::Delta {
                ref file,
                ref bytes,
            } => {
                let policy = rbac::resolve_user_policy(&state, &project_id, &user).await;
                if policy.role == Role::Viewer {
                    let detail = "Permission denied: 'viewer' role cannot modify the model";
                    rbac::record_audit(
                        &state,
                        rbac::AuditEvent {
                            project_id: &project_id,
                            user: &user,
                            role: policy.role,
                            action: "ws.delta",
                            target: file,
                            outcome: "denied",
                            detail,
                        },
                    )
                    .await;
                    send_sync(
                        &direct_tx,
                        &SyncMessage::Error {
                            code: "forbidden".to_string(),
                            message: detail.to_string(),
                        },
                    );
                    continue;
                }

                // Pre-validate package visibility and Verifier scope before mutating room CRDT.
                let pre_snapshot = room.snapshot().await;
                let (old_file_text, old_file_snap) = {
                    let collab = room.collab.lock().await;
                    let old_text = collab
                        .files
                        .get(file)
                        .map(FileDoc::text)
                        .unwrap_or_default();
                    let old_snap = collab.files.get(file).map(|doc| doc.export_snapshot());
                    (old_text, old_snap)
                };
                let old_file_snap = match old_file_snap {
                    Some(Ok(snapshot)) => Some(snapshot),
                    Some(Err(err)) => {
                        warn!(
                            project_id = %project_id,
                            file = %file,
                            error = %err,
                            "failed to export existing CRDT state for validation"
                        );
                        send_sync(
                            &direct_tx,
                            &SyncMessage::Error {
                                code: "snapshot_failed".to_string(),
                                message: format!("Failed to read CRDT state for '{file}': {err}"),
                            },
                        );
                        continue;
                    }
                    None => None,
                };
                let scope = if policy.role == Role::Verifier {
                    WriteScope::VerificationOnly
                } else {
                    WriteScope::General
                };

                // Check existing packages in the target file.
                let mut deny_reason: Option<String> = None;
                let existing_pkgs = packages_in_file(&pre_snapshot.graph, file);
                if existing_pkgs.is_empty() {
                    if let Err(err) = policy.can_write(None, scope) {
                        deny_reason = Some(err);
                    }
                } else {
                    for pkg in &existing_pkgs {
                        if let Err(err) = policy.can_write(Some(pkg.as_str()), scope) {
                            deny_reason = Some(err);
                            break;
                        }
                    }
                }

                // Trial-apply delta onto an isolated clone to inspect introduced packages & Verifier diffs.
                if deny_reason.is_none() {
                    let trial_doc = match old_file_snap {
                        Some(ref snap) => FileDoc::from_snapshot(snap)
                            .and_then(|d| d.import_delta(bytes).map(|()| d)),
                        None => FileDoc::from_snapshot(bytes),
                    };
                    match trial_doc {
                        Ok(doc) => {
                            let new_text = doc.text();
                            let mut trial_map = BTreeMap::new();
                            trial_map.insert(file.clone(), new_text.clone());
                            let trial_graph = SysmlEngine::parse_workspace(&trial_map).graph;
                            for pkg in packages_in_file(&trial_graph, file) {
                                if let Err(err) = policy.can_write(Some(pkg.as_str()), scope) {
                                    deny_reason = Some(err);
                                    break;
                                }
                            }
                            if deny_reason.is_none()
                                && policy.role == Role::Verifier
                                && !is_verification_only_diff(file, &old_file_text, &new_text)
                            {
                                deny_reason = Some(
                                    "Permission denied: 'verifier' role can only modify requirement/satisfy/verify elements"
                                        .to_string(),
                                );
                            }
                        }
                        Err(err) => {
                            warn!("failed to decode CRDT delta for {file}: {err}");
                            continue;
                        }
                    }
                }

                if let Some(detail) = deny_reason {
                    rbac::record_audit(
                        &state,
                        rbac::AuditEvent {
                            project_id: &project_id,
                            user: &user,
                            role: policy.role,
                            action: "ws.delta",
                            target: file,
                            outcome: "denied",
                            detail: &detail,
                        },
                    )
                    .await;
                    send_sync(
                        &direct_tx,
                        &SyncMessage::Error {
                            code: "forbidden".to_string(),
                            message: detail,
                        },
                    );
                    continue;
                }

                info!(
                    project_id = %project_id,
                    subject = %user.subject,
                    file = %file,
                    bytes = bytes.len(),
                    "applying CRDT delta"
                );
                let (saved_snap, all_texts) = {
                    let mut collab = room.collab.lock().await;
                    if let Err(err) = collab.import_file_delta(file, bytes) {
                        warn!("failed to apply CRDT delta for {file}: {err}");
                        send_sync(
                            &direct_tx,
                            &SyncMessage::Error {
                                code: "invalid_delta".to_string(),
                                message: err.to_string(),
                            },
                        );
                        continue;
                    }
                    let snap = match collab.files.get(file) {
                        Some(doc) => match doc.export_snapshot() {
                            Ok(snapshot) => Some(StoredFileSnapshot {
                                project_id: project_id.clone(),
                                file_path: file.clone(),
                                content: doc.text(),
                                crdt_snapshot: snapshot,
                            }),
                            Err(err) => {
                                warn!(
                                    project_id = %project_id,
                                    file = %file,
                                    error = %err,
                                    "failed to export CRDT document after delta"
                                );
                                None
                            }
                        },
                        None => {
                            warn!(
                                project_id = %project_id,
                                file = %file,
                                "applied delta produced no CRDT document"
                            );
                            None
                        }
                    };
                    (snap, collab.snapshot_texts())
                };
                let Some(snap) = saved_snap else {
                    send_sync(
                        &direct_tx,
                        &SyncMessage::Error {
                            code: "snapshot_failed".to_string(),
                            message: format!("Failed to export CRDT snapshot for '{file}'"),
                        },
                    );
                    continue;
                };
                if let Err(err) = state.store.save_file_snapshot(&snap).await {
                    warn!(
                        project_id = %project_id,
                        file = %file,
                        error = %err,
                        "failed to persist CRDT file snapshot"
                    );
                    send_sync(
                        &direct_tx,
                        &SyncMessage::Error {
                            code: "persistence_failed".to_string(),
                            message: format!("Failed to persist '{file}': {err}"),
                        },
                    );
                    continue;
                }
                if let Err(err) = state
                    .store
                    .publish_cluster_event(&ClusterEvent::FileUpdated {
                        project_id: project_id.clone(),
                        file_path: file.clone(),
                        origin_node: state.node_id.clone(),
                    })
                    .await
                {
                    warn!(
                        project_id = %project_id,
                        file = %file,
                        error = %err,
                        "failed to publish CRDT cluster event"
                    );
                }
                let parsed = syssur_analysis::parse_and_analyze(&all_texts);
                if let Err(err) = state
                    .store
                    .replace_trace_links(&project_id, &parsed.graph.trace_links)
                    .await
                {
                    warn!(
                        project_id = %project_id,
                        error = %err,
                        "failed to persist trace links after CRDT update"
                    );
                }
                let base_iri =
                    format!("http://localhost:8090/oslc/projects/{project_id}/resources");
                oslc::record_trs_snapshot(&state, &project_id, &parsed.graph, &base_iri).await;
                fanout_file_update(&state, &room, &project_id, file, bytes, &parsed.graph).await;
            }
            SyncMessage::CommitSnapshot { message } => {
                let policy = rbac::resolve_user_policy(&state, &project_id, &user).await;
                if policy.role < Role::Editor {
                    let detail = format!(
                        "Permission denied: role '{}' cannot commit Git snapshots",
                        policy.role.as_str()
                    );
                    rbac::record_audit(
                        &state,
                        rbac::AuditEvent {
                            project_id: &project_id,
                            user: &user,
                            role: policy.role,
                            action: "git.commit",
                            target: &project_id,
                            outcome: "denied",
                            detail: &detail,
                        },
                    )
                    .await;
                    send_sync(
                        &direct_tx,
                        &SyncMessage::Error {
                            code: "forbidden".to_string(),
                            message: detail,
                        },
                    );
                    continue;
                }
                let repo_dir = match project_repo_dir(&state.git_root, &project_id) {
                    Ok(dir) => dir,
                    Err(err) => {
                        send_sync(
                            &direct_tx,
                            &SyncMessage::Error {
                                code: "commit_failed".to_string(),
                                message: err.to_string(),
                            },
                        );
                        continue;
                    }
                };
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
                        rbac::record_audit(
                            &state,
                            rbac::AuditEvent {
                                project_id: &project_id,
                                user: &user,
                                role: policy.role,
                                action: "git.commit",
                                target: &commit_id,
                                outcome: "allowed",
                                detail: &message,
                            },
                        )
                        .await;
                        fanout_all_peers(&room, &SyncMessage::CommitResult { commit_id, files })
                            .await;
                    }
                    Err(err) => {
                        warn!("git snapshot commit failed for {project_id}: {err}");
                        send_sync(
                            &direct_tx,
                            &SyncMessage::Error {
                                code: "commit_failed".to_string(),
                                message: err.to_string(),
                            },
                        );
                    }
                }
            }
            SyncMessage::SnapshotRequest { file } => {
                let policy = rbac::resolve_user_policy(&state, &project_id, &user).await;
                let snapshot = room.snapshot().await;
                let snap_bytes = {
                    let collab = room.collab.lock().await;
                    collab.files.get(&file).map(FileDoc::export_snapshot)
                };
                match project_file_for_policy(&snapshot.graph, &file, &policy) {
                    FileProjection::WhiteBox => match snap_bytes {
                        Some(Ok(bytes)) => {
                            send_sync(&direct_tx, &SyncMessage::Delta { file, bytes });
                        }
                        Some(Err(err)) => {
                            warn!(
                                project_id = %project_id,
                                file = %file,
                                error = %err,
                                "failed to export requested CRDT snapshot"
                            );
                            send_sync(
                                &direct_tx,
                                &SyncMessage::Error {
                                    code: "snapshot_failed".to_string(),
                                    message: format!(
                                        "Failed to export CRDT snapshot for '{file}': {err}"
                                    ),
                                },
                            );
                        }
                        None => {
                            send_sync(
                                &direct_tx,
                                &SyncMessage::Error {
                                    code: "not_found".to_string(),
                                    message: format!("File '{file}' was not found"),
                                },
                            );
                        }
                    },
                    FileProjection::BlackBox(summary) => {
                        send_sync(
                            &direct_tx,
                            &SyncMessage::ReadOnlySnapshot {
                                file,
                                content: summary,
                            },
                        );
                    }
                    FileProjection::Deny => {
                        send_sync(
                            &direct_tx,
                            &SyncMessage::Error {
                                code: "forbidden".to_string(),
                                message: format!("Permission denied for file '{file}'"),
                            },
                        );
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
                }
                let snapshot = room.snapshot().await;
                fanout_presence(&state, &room, &project_id, &presence, &snapshot.graph).await;
            }
            SyncMessage::CommitResult { .. }
            | SyncMessage::PolicyInfo { .. }
            | SyncMessage::ReadOnlySnapshot { .. }
            | SyncMessage::Error { .. } => {}
        }
    }

    let room_evicted = state.rooms.leave(&project_id, &room, session_id).await;
    info!(
        project_id = %project_id,
        session_id,
        subject = %user.subject,
        room_evicted,
        "websocket peer disconnected"
    );
    send_task.abort();
}
