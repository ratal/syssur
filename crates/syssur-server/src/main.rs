//! `syssur-server`: Axum HTTP + WebSocket hub multiplexing per-file Loro CRDT
//! deltas with bidirectional `VersionVector` handshake, SQLite persistence,
//! and pure `.sysml` Git snapshot commits.

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use syssur_collab::{ProjectCollab, SyncMessage};
use syssur_lang::eval::{evaluate_expression, verify_workspace_with_solver};
use syssur_lang::SysmlEngine;
use syssur_store::{ProjectStore, SqliteStore, StoredFileSnapshot};
use tokio::sync::{broadcast, mpsc, Mutex};
use tracing::{info, warn};

struct RoomState {
    collab: Mutex<ProjectCollab>,
    tx: broadcast::Sender<String>,
}

#[derive(Clone)]
struct AppState {
    store: SqliteStore,
    git_root: PathBuf,
    rooms: Arc<Mutex<HashMap<String, Arc<RoomState>>>>,
}

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    service: &'static str,
}

#[tokio::main]
async fn main() {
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
    let store = SqliteStore::connect(&db_url)
        .await
        .expect("connect sqlite store");

    let app = build_router(store, git_root);

    let addr = std::env::var("SYSSUR_ADDR").unwrap_or_else(|_| "127.0.0.1:8090".to_string());
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .expect("bind tcp listener");
    info!("syssur-server listening on http://{addr}");
    axum::serve(listener, app).await.expect("serve axum");
}

fn build_router(store: SqliteStore, git_root: PathBuf) -> Router {
    let state = AppState {
        store,
        git_root,
        rooms: Arc::new(Mutex::new(HashMap::new())),
    };

    Router::new()
        .route("/health", get(health))
        .route("/ws/projects/{project_id}", get(ws_handler))
        .route("/api/v1/verify", post(api_verify).options(cors_preflight))
        .route("/api/v1/eval", post(api_eval).options(cors_preflight))
        .with_state(state)
}

fn with_cors(mut resp: Response) -> Response {
    let headers = resp.headers_mut();
    headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("POST, OPTIONS"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("content-type"),
    );
    resp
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

async fn api_verify(Json(req): Json<VerifyHttpRequest>) -> Response {
    match tokio::task::spawn_blocking(move || {
        verify_workspace_with_solver(&req.files, &req.external_libraries, req.use_z3)
    })
    .await
    {
        Ok(res) => with_cors(Json(res).into_response()),
        Err(err) => with_cors((StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response()),
    }
}

async fn api_eval(Json(req): Json<EvalHttpRequest>) -> Response {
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
        Ok(res) => with_cors(Json(res).into_response()),
        Err(err) => with_cors((StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response()),
    }
}

async fn health() -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok",
        service: "syssur-server",
    })
}

async fn ws_handler(
    Path(project_id): Path<String>,
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(project_id, socket, state))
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
    });
    rooms.insert(project_id.to_string(), room.clone());
    room
}

async fn handle_socket(project_id: String, socket: WebSocket, state: AppState) {
    let room = get_or_load_room(&state, &project_id).await;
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
            SyncMessage::Delta { ref file, ref bytes } => {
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
                let _ = room.tx.send(text.to_string());
            }
            SyncMessage::CommitSnapshot { message } => {
                let repo_dir = state.git_root.join(&project_id);
                match state
                    .store
                    .commit_git_snapshot(&project_id, &repo_dir, &message)
                    .await
                {
                    Ok((commit_id, files)) => {
                        if let Ok(json) = serde_json::to_string(&SyncMessage::CommitResult {
                            commit_id,
                            files,
                        }) {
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
                        if let Ok(json) =
                            serde_json::to_string(&SyncMessage::Delta { file, bytes })
                        {
                            let _ = direct_tx.send(json);
                        }
                    }
                }
            }
            SyncMessage::Presence(_) | SyncMessage::CommitResult { .. } => {
                let _ = room.tx.send(text.to_string());
            }
        }
    }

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
        assert!(matches!(read_sync_msg(&mut rx_a).await, SyncMessage::Hello { .. }));
        assert!(matches!(read_sync_msg(&mut rx_b).await, SyncMessage::Hello { .. }));

        // Client A creates/edits vehicle.sysml and pushes Delta.
        let mut collab_a = ProjectCollab::default();
        collab_a
            .open_file("vehicle.sysml", "package RoverSystem {\n    part def Rover {}\n}\n")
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

    async fn http_post_json(addr: std::net::SocketAddr, path: &str, body: &str) -> (u16, String, String) {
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
}
