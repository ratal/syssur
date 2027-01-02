use super::*;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use futures_util::{SinkExt, StreamExt};
use std::collections::BTreeMap;
use syssur_auth::{ProjectPolicyDocument, Role, UserIdentity};
use syssur_collab::{ProjectCollab, SyncMessage};
use syssur_lang::SysmlEngine;
use syssur_store::forge::ForgePermissionSyncResult;
use syssur_store::{ProjectStore, SqliteStore, StoredFileSnapshot};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message as WsMsg;

#[tokio::test]
async fn websocket_disconnect_evicts_an_empty_room() {
    let store = SqliteStore::connect("sqlite::memory:").await.unwrap();
    let auth = TokenValidator::disabled();
    let policy_cfg = rbac::ServerPolicyConfig::for_auth_mode(auth.mode());
    let root = PathBuf::from("target/syssur-server-tests/disconnect");
    let (app, state) = build_router_with_policy_and_state(
        store.into(),
        root.clone(),
        root.join("deps"),
        auth,
        policy_cfg,
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server_task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let (mut socket, _) = connect_async(format!("ws://{addr}/ws/projects/disconnect-test"))
        .await
        .unwrap();
    assert!(matches!(
        socket.next().await.unwrap().unwrap(),
        WsMsg::Text(_)
    ));
    socket.close(None).await.unwrap();

    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        loop {
            if state.rooms.get("disconnect-test").await.is_none() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("room should be evicted after the final WebSocket disconnect");

    state.tasks.shutdown().await;
    server_task.abort();
}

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
async fn api_v1_verify_and_eval_endpoints_return_json() {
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
    assert!(!headers
        .to_ascii_lowercase()
        .contains("access-control-allow-origin"));
    let verified: syssur_analysis::eval::SmtVerifyResponse =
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
    let eval_res: syssur_analysis::eval::EvalResult =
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

#[tokio::test]
async fn request_body_limit_rejects_oversized_json() {
    let store = SqliteStore::connect("sqlite::memory:").await.unwrap();
    let auth = TokenValidator::disabled();
    let policy_cfg = rbac::ServerPolicyConfig::for_auth_mode(auth.mode());
    let root = std::env::temp_dir().join(format!("syssur_body_limit_{}", std::process::id()));
    let limits = ServerRuntimeLimits::new(128, 1, 1, 2, 2);
    let app = build_router_with_policy_state_and_limits(
        store.into(),
        root.clone(),
        root.join("deps"),
        auth,
        policy_cfg,
        limits,
    )
    .0;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let body = serde_json::json!({
        "files": {
            "model.sysml": "x".repeat(512)
        },
        "use_z3": false
    })
    .to_string();
    let (status, _, _) = http_post_json(addr, "/api/v1/verify", &body).await;
    assert_eq!(status, 413);
    server.abort();
}

/// Sends a raw request head and returns the status with the lower-cased response head.
async fn send_request_head(
    addr: std::net::SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
) -> (u16, String) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut req = format!("{method} {path} HTTP/1.1\r\nConnection: close\r\n");
    for (name, value) in headers {
        req.push_str(&format!("{name}: {value}\r\n"));
    }
    req.push_str("\r\n");
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.unwrap();
    let raw = String::from_utf8_lossy(&raw).to_ascii_lowercase();
    let head = raw.split("\r\n\r\n").next().unwrap_or("").to_string();
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    (status, head)
}

async fn serve_with_policy(
    auth: TokenValidator,
    configure: impl FnOnce(&mut rbac::ServerPolicyConfig),
) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
    let store = SqliteStore::connect("sqlite::memory:").await.unwrap();
    let mut policy_cfg = rbac::ServerPolicyConfig::for_auth_mode(auth.mode());
    configure(&mut policy_cfg);
    let root = std::env::temp_dir().join(format!("syssur_srv_policy_{}", std::process::id()));
    let app = build_router_with_policy(store.into(), root.clone(), root, auth, policy_cfg);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (addr, server)
}

#[tokio::test]
async fn untrusted_browser_origins_are_rejected_on_http_and_websocket() {
    let (addr, server) = serve_with_policy(TokenValidator::disabled(), |cfg| {
        cfg.origins = syssur_auth::OriginPolicy::from_list("https://app.example")
            .unwrap()
            .requiring_known_host(true);
    })
    .await;
    let host = addr.to_string();
    let upgrade = [
        ("Host", host.as_str()),
        ("Upgrade", "websocket"),
        ("Sec-WebSocket-Version", "13"),
        ("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ=="),
    ];

    for (method, path) in [
        ("OPTIONS", "/api/v1/sim/fmu/run"),
        ("GET", "/api/v1/auth/me"),
        ("GET", "/ws/projects/demo"),
    ] {
        let mut headers = upgrade.to_vec();
        headers.push(("Origin", "https://evil.example"));
        let (status, head) = send_request_head(addr, method, path, &headers).await;
        assert_eq!(status, 403, "{method} {path}: {head}");
        assert!(!head.contains("access-control-allow-origin"), "{head}");
    }

    let trusted = [("Host", host.as_str()), ("Origin", "https://app.example")];
    let (status, head) = send_request_head(addr, "OPTIONS", "/api/v1/sim/fmu/run", &trusted).await;
    assert_eq!(status, 204);
    assert!(head.contains("access-control-allow-origin: https://app.example"));
    assert!(head.contains("vary: origin"));

    // DNS rebinding: same-origin GETs carry no Origin, only the attacker's Host.
    let (status, _) = send_request_head(
        addr,
        "GET",
        "/api/v1/auth/me",
        &[("Host", "evil.example:8090")],
    )
    .await;
    assert_eq!(status, 403);
    let (status, _) =
        send_request_head(addr, "GET", "/api/v1/auth/me", &[("Host", host.as_str())]).await;
    assert_eq!(status, 200);
    server.abort();
}

fn fmu_with_native_binary() -> String {
    use base64::Engine as _;
    use syssur_sim::fmi::{archive, zip_util};
    let archive =
        archive::build_fmi3_virtual_archive("NativePlant", &[("y", "output", 0.0)], true).unwrap();
    let mut entries = zip_util::read_zip_entries(&archive).unwrap();
    entries.insert(
        "binaries/x86_64-linux/NativePlant.so".into(),
        b"not loaded".to_vec(),
    );
    let entries: Vec<(&str, &[u8])> = entries
        .iter()
        .map(|(name, data)| (name.as_str(), data.as_slice()))
        .collect();
    base64::engine::general_purpose::STANDARD.encode(zip_util::write_zip_entries(&entries).unwrap())
}

#[tokio::test]
async fn native_execution_needs_operator_opt_in_and_editor_role() {
    let fmu_run = serde_json::json!({ "fmu_base64": fmu_with_native_binary() }).to_string();
    let solver_run = serde_json::json!({
        "backend": "HttpJson",
        "script_or_expression": "x",
        "inputs": {}
    })
    .to_string();
    let requests = [
        ("/api/v1/sim/fmu/run", &fmu_run),
        ("/api/v1/sim/solver/eval", &solver_run),
    ];

    let (addr, server) = serve_with_policy(TokenValidator::disabled(), |_| {}).await;
    for (path, body) in requests {
        let (status, _, payload) = http_post_json(addr, path, body).await;
        assert_eq!(status, 403, "{path}: {payload}");
        assert!(payload.contains("native_execution_disabled"), "{payload}");
    }
    server.abort();

    let (addr, server) = serve_with_policy(TokenValidator::disabled(), |cfg| {
        cfg.native_execution = true;
        cfg.default_role = Role::Viewer;
    })
    .await;
    for (path, body) in requests {
        let (status, _, payload) = http_post_json(addr, path, body).await;
        assert_eq!(status, 403, "{path}: {payload}");
        assert!(payload.contains("requires role 'editor'"), "{payload}");
    }
    server.abort();

    let (addr, server) = serve_with_policy(TokenValidator::disabled(), |cfg| {
        cfg.native_execution = true;
    })
    .await;
    let (status, _, _) = http_post_json(addr, "/api/v1/sim/solver/eval", &solver_run).await;
    assert_eq!(status, 200);
    server.abort();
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
    let root = std::env::temp_dir().join(format!("syssur_srv_deps_forge_{}", std::process::id()));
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

async fn http_delete_with_auth(
    addr: std::net::SocketAddr,
    path: &str,
    bearer: Option<&str>,
) -> (u16, String, String) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    let auth_line = bearer
        .map(|token| format!("Authorization: Bearer {token}\r\n"))
        .unwrap_or_default();
    let request =
        format!("DELETE {path} HTTP/1.1\r\nHost: {addr}\r\n{auth_line}Connection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut raw = String::new();
    stream.read_to_string(&mut raw).await.unwrap();
    let (head, payload) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse::<u16>().ok())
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
    let kp =
        EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng).unwrap();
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
    let (bad_me, _, _) = http_get_with_auth(addr, "/api/v1/auth/me", Some("bad.jwt.token")).await;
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

    // URL tokens are for WebSocket upgrades only
    let (query_token_status, _, _) =
        http_get(addr, &format!("/api/v1/auth/me?access_token={jwt}")).await;
    assert_eq!(query_token_status, 401);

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
private import ScalarValues::*;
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
private import ScalarValues::*;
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

    // Register automation whose webhook secret env var is only set after the first delivery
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

        let wh_url = format!("{base_http_c}/api/v1/alm/webhooks/rover/cb");
        let wh_payload = serde_json::to_vec(&serde_json::json!({ "trackerId": 77 })).unwrap();

        // Unsigned deliveries are refused while no secret is configured
        let mut unsigned_req = ehttp::Request::new(
            ehttp::Method::POST,
            wh_url.clone(),
            ehttp::Headers::new(&[("Content-Type", "application/json")]),
        );
        unsigned_req.body = wh_payload.clone();
        assert_eq!(ehttp::fetch_blocking(&unsigned_req).unwrap().status, 403);
        std::env::set_var("SYSSUR_TEST_CB_WH_SECRET", "top-secret-hmac");

        // Invalid signature rejected with 401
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

async fn http_put_with_auth(
    addr: std::net::SocketAddr,
    path: &str,
    token: Option<&str>,
    body: &str,
) -> (u16, String, String) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    let auth_hdr = token
        .map(|t| format!("Authorization: Bearer {t}\r\n"))
        .unwrap_or_default();
    let req = format!(
        "PUT {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\n{auth_hdr}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut resp = Vec::new();
    stream.read_to_end(&mut resp).await.unwrap();
    let text = String::from_utf8_lossy(&resp).to_string();
    let (head, body_out) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status: u16 = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    (status, head.to_string(), body_out.to_string())
}

#[tokio::test]
async fn server_rbac_enforces_ws_blackbox_deny_verifier_oslc_policy_api_and_audit() {
    use syssur_auth::{sign_hs_jwt, JwtAlgorithm, PackageVisibility, SubjectPolicyRule};
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;

    let secret = b"phase6-rbac-test-signing-key-32b!";
    let now = rbac::now_unix_secs() as i64;
    let mk_jwt = |sub: &str, uname: &str, roles: &[&str], groups: &[&str]| {
        let claims = serde_json::json!({
            "sub": sub,
            "iss": "https://idp.phase6.local",
            "aud": "syssur-server",
            "exp": now + 600,
            "name": uname,
            "preferred_username": uname,
            "email": format!("{uname}@example.com"),
            "roles": roles,
            "groups": groups,
        });
        sign_hs_jwt(JwtAlgorithm::Hs256, secret, None, &claims).unwrap()
    };

    let jwt_admin = mk_jwt("u-admin", "alice-admin", &["syssur:admin"], &[]);
    let jwt_supplier = mk_jwt("u-supplier", "tier1-bob", &[], &["tier1-suppliers"]);
    let jwt_viewer = mk_jwt("u-viewer", "eve-viewer", &[], &[]);
    let jwt_verifier = mk_jwt("u-verifier", "val-verifier", &["syssur:verifier"], &[]);

    let root = std::env::temp_dir().join(format!("syssur_srv_p6_rbac_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let store = StoreBackend::connect(&format!("sqlite://{}", root.join("p6.db").display()), 4)
        .await
        .unwrap();
    let auth = TokenValidator::new(AuthConfig {
        mode: AuthMode::Required,
        issuer: Some("https://idp.phase6.local".to_string()),
        audience: Some("syssur-server".to_string()),
        hs_secret: Some(secret.to_vec()),
        ..Default::default()
    })
    .unwrap();
    let app = build_router_with_auth(store, root.clone(), root.join("deps"), auth);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let srv = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    // 1. /health reports db_backend=sqlite and rbac_enforced=true
    let (h_st, _, h_body) = http_get_with_auth(addr, "/health", None).await;
    assert_eq!(h_st, 200);
    let hj: serde_json::Value = serde_json::from_str(&h_body).unwrap();
    assert_eq!(hj["db_backend"], "sqlite");
    assert_eq!(hj["rbac_enforced"], true);

    // 2. Viewer cannot PUT project policy (403); Admin persists BlackBox + Deny rules (200)
    let mut supplier_pkgs = BTreeMap::new();
    supplier_pkgs.insert("OemCore".to_string(), PackageVisibility::BlackBox);
    supplier_pkgs.insert("TopSecret".to_string(), PackageVisibility::Deny);
    let policy_doc = ProjectPolicyDocument {
        project_id: "p6".to_string(),
        default_role: Role::Viewer,
        default_visibility: PackageVisibility::WhiteBox,
        default_packages: BTreeMap::new(),
        rules: vec![SubjectPolicyRule {
            group: Some("tier1-suppliers".to_string()),
            role: Role::Editor,
            default_visibility: PackageVisibility::WhiteBox,
            packages: supplier_pkgs,
            source: Some("manual".to_string()),
            ..Default::default()
        }],
        updated_by: None,
        updated_at_unix: 0,
    };
    let policy_body = serde_json::to_string(&policy_doc).unwrap();
    let (st_deny_put, _, _) = http_put_with_auth(
        addr,
        "/api/v1/projects/p6/policy",
        Some(&jwt_viewer),
        &policy_body,
    )
    .await;
    assert_eq!(st_deny_put, 403);

    let (st_ok_put, _, _) = http_put_with_auth(
        addr,
        "/api/v1/projects/p6/policy",
        Some(&jwt_admin),
        &policy_body,
    )
    .await;
    assert_eq!(st_ok_put, 200);

    // 3. Admin pushes oem.sysml (OemCore) and secret.sysml (TopSecret) over WS
    let ws_connect = |jwt: &str| {
        let mut req = format!("ws://{addr}/ws/projects/p6")
            .into_client_request()
            .unwrap();
        req.headers_mut()
            .insert("Authorization", format!("Bearer {jwt}").parse().unwrap());
        req
    };
    let (ws_admin, _) = connect_async(ws_connect(&jwt_admin)).await.unwrap();
    let (mut tx_admin, mut rx_admin) = ws_admin.split();
    assert!(matches!(
        read_sync_msg(&mut rx_admin).await,
        SyncMessage::Hello { .. }
    ));

    let mut admin_collab = ProjectCollab::default();
    admin_collab
        .open_file(
            "oem.sysml",
            "package OemCore {\n    port def CanPort;\n    part def BmsController {\n        in port canIn : CanPort;\n        part proprietaryKalman;\n    }\n}\n",
        )
        .unwrap();
    admin_collab
        .open_file(
            "secret.sysml",
            "package TopSecret {\n    part def ClassifiedAlgo;\n}\n",
        )
        .unwrap();
    for fname in ["oem.sysml", "secret.sysml"] {
        let bytes = admin_collab.files[fname].export_snapshot().unwrap();
        let msg = serde_json::to_string(&SyncMessage::Delta {
            file: fname.to_string(),
            bytes,
        })
        .unwrap();
        tx_admin.send(WsMsg::Text(msg.into())).await.unwrap();
        assert!(matches!(
            read_sync_msg(&mut rx_admin).await,
            SyncMessage::Delta { .. }
        ));
    }

    // 4. Supplier connects & sends Hello -> receives PolicyInfo + BlackBox ReadOnlySnapshot for oem.sysml, ZERO secret.sysml
    let (ws_sup, _) = connect_async(ws_connect(&jwt_supplier)).await.unwrap();
    let (mut tx_sup, mut rx_sup) = ws_sup.split();
    match read_sync_msg(&mut rx_sup).await {
        SyncMessage::Hello { versions } => {
            assert!(!versions.contains_key("oem.sysml"));
            assert!(!versions.contains_key("secret.sysml"));
        }
        other => panic!("expected filtered Hello, got {other:?}"),
    }
    let client_hello = serde_json::to_string(&SyncMessage::Hello {
        versions: BTreeMap::new(),
    })
    .unwrap();
    tx_sup.send(WsMsg::Text(client_hello.into())).await.unwrap();

    match read_sync_msg(&mut rx_sup).await {
        SyncMessage::PolicyInfo { role, .. } => assert_eq!(role, "editor"),
        other => panic!("expected PolicyInfo, got {other:?}"),
    }
    match read_sync_msg(&mut rx_sup).await {
        SyncMessage::ReadOnlySnapshot { file, content } => {
            assert_eq!(file, "oem.sysml");
            assert!(content.contains("part def BmsController"));
            assert!(content.contains("in port canIn : CanPort"));
            assert!(!content.contains("proprietaryKalman"));
        }
        other => panic!("expected BlackBox ReadOnlySnapshot, got {other:?}"),
    }

    // Supplier attempting to edit BlackBox oem.sysml is rejected with SyncMessage::Error
    let mut rogue = ProjectCollab::default();
    rogue
        .open_file("oem.sysml", "package OemCore { part def Hijacked; }\n")
        .unwrap();
    let rogue_delta = serde_json::to_string(&SyncMessage::Delta {
        file: "oem.sysml".to_string(),
        bytes: rogue.files["oem.sysml"].export_snapshot().unwrap(),
    })
    .unwrap();
    tx_sup.send(WsMsg::Text(rogue_delta.into())).await.unwrap();
    match read_sync_msg(&mut rx_sup).await {
        SyncMessage::Error { code, .. } => assert_eq!(code, "forbidden"),
        other => panic!("expected forbidden Error for BlackBox write, got {other:?}"),
    }

    // 5. Viewer attempting Delta or CommitSnapshot is rejected with SyncMessage::Error
    let (ws_view, _) = connect_async(ws_connect(&jwt_viewer)).await.unwrap();
    let (mut tx_view, mut rx_view) = ws_view.split();
    let _ = read_sync_msg(&mut rx_view).await;
    let view_commit = serde_json::to_string(&SyncMessage::CommitSnapshot {
        message: "Viewer should fail".into(),
    })
    .unwrap();
    tx_view.send(WsMsg::Text(view_commit.into())).await.unwrap();
    match read_sync_msg(&mut rx_view).await {
        SyncMessage::Error { code, .. } => assert_eq!(code, "forbidden"),
        other => panic!("expected forbidden Error for Viewer commit, got {other:?}"),
    }

    // 6. Verifier cannot modify architecture (part def) but CAN add a requirement
    let (ws_ver, _) = connect_async(ws_connect(&jwt_verifier)).await.unwrap();
    let (mut tx_ver, mut rx_ver) = ws_ver.split();
    let _ = read_sync_msg(&mut rx_ver).await;

    let mut bad_arch = ProjectCollab::default();
    bad_arch
        .open_file(
            "oem.sysml",
            "package OemCore { part def BmsController; part def UnauthorizedPart; }\n",
        )
        .unwrap();
    let bad_msg = serde_json::to_string(&SyncMessage::Delta {
        file: "oem.sysml".to_string(),
        bytes: bad_arch.files["oem.sysml"].export_snapshot().unwrap(),
    })
    .unwrap();
    tx_ver.send(WsMsg::Text(bad_msg.into())).await.unwrap();
    match read_sync_msg(&mut rx_ver).await {
        SyncMessage::Error { code, .. } => assert_eq!(code, "forbidden"),
        other => panic!("expected forbidden Error for Verifier arch edit, got {other:?}"),
    }

    let mut ok_req = ProjectCollab::default();
    ok_req
        .open_file("reqs.sysml", "package Reqs { requirement def SafeReq; }\n")
        .unwrap();
    let ok_msg = serde_json::to_string(&SyncMessage::Delta {
        file: "reqs.sysml".to_string(),
        bytes: ok_req.files["reqs.sysml"].export_snapshot().unwrap(),
    })
    .unwrap();
    tx_ver.send(WsMsg::Text(ok_msg.into())).await.unwrap();
    match read_sync_msg(&mut rx_ver).await {
        SyncMessage::Delta { file, .. } => assert_eq!(file, "reqs.sysml"),
        other => panic!("expected accepted Delta for Verifier req, got {other:?}"),
    }

    // 7. OSLC query filters Deny & redacts BlackBox for Supplier; OSLC create fails 403 for Viewer
    let (oslc_st, _, oslc_body) =
        http_get_with_auth(addr, "/oslc/projects/p6/query", Some(&jwt_supplier)).await;
    assert_eq!(oslc_st, 200);
    assert!(oslc_body.contains("BmsController"));
    assert!(!oslc_body.contains("ClassifiedAlgo"));
    assert!(!oslc_body.contains("proprietaryKalman"));

    let create_body = serde_json::json!({
        "kind": "requirement",
        "package": "Reqs",
        "name": "UnauthorizedReq"
    })
    .to_string();
    let (cr_st, _, _) = http_post_with_auth(
        addr,
        "/oslc/projects/p6/dialogs/create",
        Some(&jwt_viewer),
        &create_body,
    )
    .await;
    assert_eq!(cr_st, 403);

    // 8. Persistent Audit Log: Viewer gets 403, Admin retrieves policy + denied entries
    let (aud_deny, _, _) =
        http_get_with_auth(addr, "/api/v1/projects/p6/audit", Some(&jwt_viewer)).await;
    assert_eq!(aud_deny, 403);

    let (aud_ok, _, aud_body) =
        http_get_with_auth(addr, "/api/v1/projects/p6/audit?limit=50", Some(&jwt_admin)).await;
    assert_eq!(aud_ok, 200);
    assert!(aud_body.contains("policy.update"));
    assert!(aud_body.contains("ws.delta"));
    assert!(aud_body.contains("git.commit"));
    assert!(aud_body.contains("oslc.create"));

    srv.abort();
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn omg_systems_modeling_api_v2_rest_psm_and_rbac_work_end_to_end() {
    use syssur_auth::{
        sign_hs_jwt, JwtAlgorithm, PackageVisibility, ProjectPolicyDocument, SubjectPolicyRule,
    };

    let secret = b"omg-v2-api-hs256-secret-key-bytes!!";
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let mk_jwt = |sub: &str, uname: &str, roles: &[&str], groups: &[&str]| {
        let claims = serde_json::json!({
            "iss": "https://idp.omgv2.local",
            "aud": "syssur-server",
            "sub": sub,
            "iat": now.saturating_sub(10),
            "exp": now + 3600,
            "name": uname,
            "preferred_username": uname,
            "roles": roles,
            "groups": groups,
        });
        sign_hs_jwt(JwtAlgorithm::Hs256, secret, None, &claims).unwrap()
    };

    let jwt_admin = mk_jwt("u-admin", "admin", &["syssur:admin"], &[]);
    let jwt_editor = mk_jwt("u-editor", "editor", &["syssur:editor"], &[]);
    let jwt_viewer = mk_jwt("u-viewer", "viewer", &[], &[]);
    let jwt_supplier = mk_jwt("u-sup", "supplier", &[], &["tier1"]);

    let root = std::env::temp_dir().join(format!("syssur_omg_v2_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let store = StoreBackend::connect(&format!("sqlite://{}", root.join("omg.db").display()), 4)
        .await
        .unwrap();
    let auth = TokenValidator::new(AuthConfig {
        mode: AuthMode::Required,
        issuer: Some("https://idp.omgv2.local".to_string()),
        audience: Some("syssur-server".to_string()),
        hs_secret: Some(secret.to_vec()),
        ..Default::default()
    })
    .unwrap();
    let app = build_router_with_auth(store, root.clone(), root.join("deps"), auth);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let srv = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    // 1. POST /projects: Viewer gets 403, Editor gets 201
    // PART3-E2E: project.create
    let create_proj = serde_json::json!({ "name": "RoverV2", "id": "rover-v2" }).to_string();
    let (st_v, _, _) = http_post_with_auth(
        addr,
        "/api/omg/v2/projects",
        Some(&jwt_viewer),
        &create_proj,
    )
    .await;
    assert_eq!(st_v, 403);

    let (st_e, _, proj_body) = http_post_with_auth(
        addr,
        "/api/omg/v2/projects",
        Some(&jwt_editor),
        &create_proj,
    )
    .await;
    assert_eq!(st_e, 201);
    let proj: serde_json::Value = serde_json::from_str(&proj_body).unwrap();
    assert_eq!(proj["@type"], "Project");
    assert_eq!(proj["projectId"], "rover-v2");

    // 2. GET /projects, /projects/{id}, /branches, /tags, /commits
    // PART3-E2E: project.list
    let (st, _, body) = http_get_with_auth(addr, "/api/omg/v2/projects", Some(&jwt_viewer)).await;
    assert_eq!(st, 200);
    assert!(body.contains("rover-v2"));
    let (st, _, _) =
        http_get_with_auth(addr, "/api/omg/v2/projects/rover-v2", Some(&jwt_viewer)).await;
    assert_eq!(st, 200);
    // PART3-E2E: project.get
    let (st, _, body) = http_get_with_auth(
        addr,
        "/api/omg/v2/projects/rover-v2/branches",
        Some(&jwt_viewer),
    )
    .await;
    assert_eq!(st, 200);
    assert!(body.contains("\"main\""));
    // PART3-E2E: versioning.branches.list
    let (st, _, body) = http_get_with_auth(
        addr,
        "/api/omg/v2/projects/rover-v2/tags",
        Some(&jwt_viewer),
    )
    .await;
    assert_eq!(st, 200);
    assert_eq!(body.trim(), "[]");
    // PART3-E2E: versioning.tags.list
    let (st, _, _) = http_get_with_auth(
        addr,
        "/api/omg/v2/projects/rover-v2/commits",
        Some(&jwt_viewer),
    )
    .await;
    assert_eq!(st, 200);
    // PART3-E2E: versioning.commits.list

    // 3. Set RBAC policy: Deny SecretPkg for tier1 suppliers, BlackBox PublicPkg
    let mut sup_pkgs = BTreeMap::new();
    sup_pkgs.insert("SecretPkg".to_string(), PackageVisibility::Deny);
    sup_pkgs.insert("PublicPkg".to_string(), PackageVisibility::BlackBox);
    let policy_doc = ProjectPolicyDocument {
        project_id: "rover-v2".to_string(),
        default_role: Role::Viewer,
        default_visibility: PackageVisibility::WhiteBox,
        default_packages: BTreeMap::new(),
        rules: vec![SubjectPolicyRule {
            group: Some("tier1".to_string()),
            role: Role::Editor,
            default_visibility: PackageVisibility::WhiteBox,
            packages: sup_pkgs,
            source: Some("manual".to_string()),
            ..Default::default()
        }],
        updated_by: None,
        updated_at_unix: 0,
    };
    let (pst, _, _) = http_put_with_auth(
        addr,
        "/api/v1/projects/rover-v2/policy",
        Some(&jwt_admin),
        &serde_json::to_string(&policy_doc).unwrap(),
    )
    .await;
    assert_eq!(pst, 200);

    // 4. POST /commits: Viewer gets 403, Editor gets 201
    // PART3-E2E: versioning.commit.create-plural
    let commit_payload = serde_json::json!({
        "description": "Add PublicPkg and SecretPkg",
        "files": {
            "public.sysml": "package PublicPkg { part def Chassis; requirement <'R-1'> MassReq; }\n",
            "secret.sysml": "package SecretPkg { part def ClassifiedCore; }\n"
        }
    })
    .to_string();
    let (cst_v, _, _) = http_post_with_auth(
        addr,
        "/api/omg/v2/projects/rover-v2/commits",
        Some(&jwt_viewer),
        &commit_payload,
    )
    .await;
    assert_eq!(cst_v, 403);

    let (cst_e, _, cbody) = http_post_with_auth(
        addr,
        "/api/omg/v2/projects/rover-v2/commits",
        Some(&jwt_admin),
        &commit_payload,
    )
    .await;
    assert_eq!(cst_e, 201);
    let commit_val: serde_json::Value = serde_json::from_str(&cbody).unwrap();
    let cid = commit_val["@id"].as_str().unwrap();
    let (commit_get_status, _, commit_get_body) = http_get_with_auth(
        addr,
        &format!("/api/omg/v2/projects/rover-v2/commits/{cid}"),
        Some(&jwt_viewer),
    )
    .await;
    assert_eq!(commit_get_status, 200);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&commit_get_body).unwrap()["@id"],
        cid
    );
    // PART3-E2E: versioning.commit.get
    let (restricted_delete_status, _, restricted_delete_body) = http_post_with_auth(
        addr,
        "/api/omg/v2/projects/rover-v2/commits",
        Some(&jwt_supplier),
        &serde_json::json!({"files":{"public.sysml":null}}).to_string(),
    )
    .await;
    assert_eq!(restricted_delete_status, 403, "{restricted_delete_body}");
    let (public_file_status, _, public_file_body) = http_get_with_auth(
        addr,
        &format!("/api/omg/v2/projects/rover-v2/commits/{cid}"),
        Some(&jwt_supplier),
    )
    .await;
    assert_eq!(public_file_status, 200);
    assert!(public_file_body.contains("public.sysml"));

    // 5. GET /commits/{cid}/elements with pagination + RBAC filtering
    // PART3-E2E: navigation.elements
    let (est, p1_headers, p1_body) = http_get_with_auth(
        addr,
        &format!("/api/omg/v2/projects/rover-v2/commits/{cid}/elements?page[size]=2"),
        Some(&jwt_admin),
    )
    .await;
    assert_eq!(est, 200);
    let p1: Vec<serde_json::Value> = serde_json::from_str(&p1_body).unwrap();
    assert_eq!(p1.len(), 2);
    assert!(p1_headers.to_ascii_lowercase().contains("link:"));
    assert!(p1_headers.contains("rel=\"next\""));
    let cursor = p1.last().unwrap()["@id"].as_str().unwrap();
    let (page2_status, page2_headers, page2_body) = http_get_with_auth(
        addr,
        &format!(
            "/api/omg/v2/projects/rover-v2/commits/{cid}/elements?page[size]=2&page[after]={cursor}"
        ),
        Some(&jwt_admin),
    )
    .await;
    assert_eq!(page2_status, 200);
    assert_ne!(page2_body, p1_body);
    assert!(page2_headers.contains("rel=\"prev\""));
    let page2_values: Vec<serde_json::Value> = serde_json::from_str(&page2_body).unwrap();
    let before_cursor = page2_values[0]["@id"].as_str().unwrap();
    let (before_status, before_headers, before_body) = http_get_with_auth(
        addr,
        &format!(
            "/api/omg/v2/projects/rover-v2/commits/{cid}/elements?page[size]=2&page[before]={before_cursor}"
        ),
        Some(&jwt_admin),
    )
    .await;
    assert_eq!(before_status, 200);
    assert_eq!(before_body, p1_body);
    assert!(before_headers.contains("rel=\"next\""));

    let (est_sup, _, sup_body) = http_get_with_auth(
        addr,
        &format!("/api/omg/v2/projects/rover-v2/commits/{cid}/elements"),
        Some(&jwt_supplier),
    )
    .await;
    assert_eq!(est_sup, 200);
    assert!(sup_body.contains("Chassis"));
    assert!(!sup_body.contains("ClassifiedCore"));

    // GET single element: 200 for allowed, 404 for denied
    let (el_ok, _, _) = http_get_with_auth(
        addr,
        &format!("/api/omg/v2/projects/rover-v2/commits/{cid}/elements/PublicPkg::Chassis"),
        Some(&jwt_supplier),
    )
    .await;
    assert_eq!(el_ok, 200);
    // PART3-E2E: navigation.element
    let (el_hide, _, _) = http_get_with_auth(
        addr,
        &format!("/api/omg/v2/projects/rover-v2/commits/{cid}/elements/SecretPkg::ClassifiedCore"),
        Some(&jwt_supplier),
    )
    .await;
    assert_eq!(el_hide, 404);

    // 6. GET /roots and POST /query-results
    let (rst, _, rbody) = http_get_with_auth(
        addr,
        &format!("/api/omg/v2/projects/rover-v2/commits/{cid}/roots"),
        Some(&jwt_admin),
    )
    .await;
    assert_eq!(rst, 200);
    assert!(rbody.contains("PublicPkg") && rbody.contains("SecretPkg"));
    // PART3-E2E: navigation.roots

    let qbody = serde_json::json!({
        "where": { "property": "@type", "operator": "=", "value": "PartDefinition" },
        "select": ["name", "qualifiedName"]
    })
    .to_string();
    let (qst, _, qres) = http_post_with_auth(
        addr,
        &format!("/api/omg/v2/projects/rover-v2/commits/{cid}/query-results"),
        Some(&jwt_supplier),
        &qbody,
    )
    .await;
    assert_eq!(qst, 200);
    let qvals: Vec<serde_json::Value> = serde_json::from_str(&qres).unwrap();
    assert!(qvals.iter().any(|v| v["name"] == "Chassis"));
    assert!(!qvals.iter().any(|v| v["name"] == "ClassifiedCore"));
    // PART3-E2E: query.inline

    // 7. Project update, branch/tag persistence, immutable changes, diff and merge
    let (update_deny, _, _) = http_put_with_auth(
        addr,
        "/api/omg/v2/projects/rover-v2",
        Some(&jwt_viewer),
        r#"{"name":"Denied"}"#,
    )
    .await;
    assert_eq!(update_deny, 403);
    let (update_ok, _, updated_body) = http_put_with_auth(
        addr,
        "/api/omg/v2/projects/rover-v2",
        Some(&jwt_editor),
        r#"{"name":"Rover v2","description":"Part 3 lifecycle project"}"#,
    )
    .await;
    assert_eq!(update_ok, 200);
    assert!(updated_body.contains("Part 3 lifecycle project"));
    // PART3-E2E: project.update

    let branch_body = serde_json::json!({
        "name": "feature-api",
        "head": cid
    })
    .to_string();
    let (branch_deny, _, _) = http_post_with_auth(
        addr,
        "/api/omg/v2/projects/rover-v2/branches",
        Some(&jwt_viewer),
        &branch_body,
    )
    .await;
    assert_eq!(branch_deny, 403);
    let (branch_status, _, branch_response) = http_post_with_auth(
        addr,
        "/api/omg/v2/projects/rover-v2/branches",
        Some(&jwt_editor),
        &branch_body,
    )
    .await;
    assert_eq!(branch_status, 201);
    let branch: serde_json::Value = serde_json::from_str(&branch_response).unwrap();
    let branch_id = branch["@id"].as_str().unwrap();
    assert_eq!(branch["head"]["@id"], cid);
    // PART3-E2E: versioning.branch.create
    let race_branch_status = http_post_with_auth(
        addr,
        "/api/omg/v2/projects/rover-v2/branches",
        Some(&jwt_editor),
        &serde_json::json!({"name":"race-api","head":cid}).to_string(),
    )
    .await;
    assert_eq!(race_branch_status.0, 201);
    let race_branch: serde_json::Value = serde_json::from_str(&race_branch_status.2).unwrap();
    let race_branch_id = race_branch["@id"].as_str().unwrap();
    let race_a = serde_json::json!({
        "description":"Concurrent A",
        "branch":race_branch_id,
        "files":{"race-a.sysml":"package RaceA;"}
    })
    .to_string();
    let race_b = serde_json::json!({
        "description":"Concurrent B",
        "branch":race_branch_id,
        "files":{"race-b.sysml":"package RaceB;"}
    })
    .to_string();
    let (race_a_result, race_b_result) = tokio::join!(
        http_post_with_auth(
            addr,
            "/api/omg/v2/projects/rover-v2/commits",
            Some(&jwt_editor),
            &race_a,
        ),
        http_post_with_auth(
            addr,
            "/api/omg/v2/projects/rover-v2/commits",
            Some(&jwt_editor),
            &race_b,
        )
    );
    assert_eq!(race_a_result.0, 201, "{}", race_a_result.2);
    assert_eq!(race_b_result.0, 201, "{}", race_b_result.2);
    let race_a_commit: serde_json::Value = serde_json::from_str(&race_a_result.2).unwrap();
    let race_b_commit: serde_json::Value = serde_json::from_str(&race_b_result.2).unwrap();
    assert_ne!(race_a_commit["@id"], race_b_commit["@id"]);

    let singular_commit_body = serde_json::json!({
        "description": "Singular commit route",
        "previousCommit": cid,
        "branch": branch_id,
        "change": [{
            "identity": "singular-file",
            "payload": {
                "name": "singular.sysml",
                "content": "package SingularPkg { part usage singularPart; }\n"
            }
        }]
    })
    .to_string();
    let (singular_status, _, singular_body) = http_post_with_auth(
        addr,
        "/api/omg/v2/projects/rover-v2/commit",
        Some(&jwt_editor),
        &singular_commit_body,
    )
    .await;
    assert_eq!(singular_status, 201, "{singular_body}");
    let singular: serde_json::Value = serde_json::from_str(&singular_body).unwrap();
    let singular_commit_id = singular["@id"].as_str().unwrap();
    // PART3-E2E: versioning.commit.create-singular

    let feature_commit = serde_json::json!({
        "description": "Add Part 3 semantic records",
        "previousCommit": singular_commit_id,
        "branch": branch_id,
        "change": [
            {
                "identity": "feature-file",
                "payload": {
                    "name": "feature.sysml",
                    "content": "package FeaturePkg { part usage featurePart : PublicPkg::Chassis; }\n"
                }
            },
            {
                "identity": "relationship-1",
                "payload": {
                    "@id": "relationship-1",
                    "@type": "ExternalRelationship",
                    "name": "External chassis evidence",
                    "elementEnd": [{ "@id": "PublicPkg::Chassis" }],
                    "externalDataEnd": [{ "@id": "https://evidence.example/chassis" }],
                    "specification": "public evidence",
                    "language": "en"
                }
            },
            {
                "identity": "secret-relationship-1",
                "payload": {
                    "@id": "secret-relationship-1",
                    "@type": "ExternalRelationship",
                    "name": "Classified evidence",
                    "elementEnd": [{ "@id": "SecretPkg::ClassifiedCore" }],
                    "externalDataEnd": [{ "@id": "https://evidence.example/classified" }],
                    "specification": "restricted",
                    "language": "en"
                }
            },
            {
                "identity": "usage-1",
                "payload": {
                    "@id": "usage-1",
                    "@type": "ProjectUsage",
                    "name": "Rover reuse",
                    "usedProject": { "@id": "project:shared-library" },
                    "usedProjectCommit": { "@id": "commit:shared-v1" }
                }
            }
        ]
    })
    .to_string();
    let (feature_status, _, feature_body) = http_post_with_auth(
        addr,
        "/api/omg/v2/projects/rover-v2/commits",
        Some(&jwt_editor),
        &feature_commit,
    )
    .await;
    assert_eq!(feature_status, 201, "{feature_body}");
    let feature: serde_json::Value = serde_json::from_str(&feature_body).unwrap();
    let feature_commit_id = feature["@id"].as_str().unwrap();
    assert_eq!(feature["previousCommit"][0]["@id"], singular_commit_id);
    assert_eq!(feature["change"].as_array().unwrap().len(), 4);
    // PART3-E2E: external-relationship.upsert
    // PART3-E2E: project-usage.upsert

    let (changes_status, _, changes_body) = http_get_with_auth(
        addr,
        &format!("/api/omg/v2/projects/rover-v2/commits/{feature_commit_id}/changes?page[size]=2"),
        Some(&jwt_viewer),
    )
    .await;
    assert_eq!(changes_status, 200);
    let changes: Vec<serde_json::Value> = serde_json::from_str(&changes_body).unwrap();
    assert_eq!(changes.len(), 2);
    // PART3-E2E: versioning.changes.list
    let (change_status, _, _) = http_get_with_auth(
        addr,
        &format!(
            "/api/omg/v2/projects/rover-v2/commits/{feature_commit_id}/changes/{}",
            changes[0]["@id"].as_str().unwrap()
        ),
        Some(&jwt_viewer),
    )
    .await;
    assert_eq!(change_status, 200);
    // PART3-E2E: versioning.change.get
    let (supplier_commit_status, _, supplier_commit_body) = http_get_with_auth(
        addr,
        &format!("/api/omg/v2/projects/rover-v2/commits/{feature_commit_id}"),
        Some(&jwt_supplier),
    )
    .await;
    assert_eq!(supplier_commit_status, 200);
    assert!(supplier_commit_body.contains("relationship-1"));
    assert!(!supplier_commit_body.contains("secret-relationship-1"));

    let (diff_status, _, diff_body) = http_get_with_auth(
        addr,
        &format!("/api/omg/v2/projects/rover-v2/commits/{feature_commit_id}/diff/{cid}"),
        Some(&jwt_viewer),
    )
    .await;
    assert_eq!(diff_status, 200);
    let diff: Vec<serde_json::Value> = serde_json::from_str(&diff_body).unwrap();
    assert!(diff.iter().any(|change| change["name"] == "feature.sysml"));
    // PART3-E2E: versioning.commit.diff
    let (supplier_diff_status, _, supplier_diff_body) = http_get_with_auth(
        addr,
        &format!("/api/omg/v2/projects/rover-v2/commits/{feature_commit_id}/diff/{cid}"),
        Some(&jwt_supplier),
    )
    .await;
    assert_eq!(supplier_diff_status, 200);
    assert!(supplier_diff_body.contains("relationship-1"));
    assert!(!supplier_diff_body.contains("secret-relationship-1"));

    let (relationship_status, _, relationship_body) = http_get_with_auth(
        addr,
        &format!(
            "/api/omg/v2/projects/rover-v2/commits/{feature_commit_id}/elements/PublicPkg::Chassis/relationships?direction=both"
        ),
        Some(&jwt_supplier),
    )
    .await;
    assert_eq!(relationship_status, 200);
    assert!(relationship_body.contains("ExternalRelationship"));
    assert!(relationship_body.contains("relationship-1"));
    // PART3-E2E: navigation.relationships

    let (tag_status, _, tag_body) = http_post_with_auth(
        addr,
        "/api/omg/v2/projects/rover-v2/tags",
        Some(&jwt_editor),
        &serde_json::json!({
            "name": "v1",
            "taggedCommit": feature_commit_id
        })
        .to_string(),
    )
    .await;
    assert_eq!(tag_status, 201);
    let tag: serde_json::Value = serde_json::from_str(&tag_body).unwrap();
    assert_eq!(tag["taggedCommit"]["@id"], feature_commit_id);
    // PART3-E2E: versioning.tag.create
    let (tag_get, _, _) = http_get_with_auth(
        addr,
        &format!(
            "/api/omg/v2/projects/rover-v2/tags/{}",
            tag["@id"].as_str().unwrap()
        ),
        Some(&jwt_viewer),
    )
    .await;
    assert_eq!(tag_get, 200);
    // PART3-E2E: versioning.tag.get

    for name in ["conflict-left", "conflict-right"] {
        let (status, _, body) = http_post_with_auth(
            addr,
            "/api/omg/v2/projects/rover-v2/branches",
            Some(&jwt_editor),
            &serde_json::json!({"name":name,"head":cid}).to_string(),
        )
        .await;
        assert_eq!(status, 201, "{body}");
    }
    for (branch, content) in [
        ("conflict-left", "package Conflict { part def Left; }"),
        ("conflict-right", "package Conflict { part def Right; }"),
    ] {
        let (status, _, body) = http_post_with_auth(
            addr,
            "/api/omg/v2/projects/rover-v2/commits",
            Some(&jwt_editor),
            &serde_json::json!({
                "description":format!("conflict {branch}"),
                "previousCommit":cid,
                "branch":branch,
                "files":{"conflict.sysml":content}
            })
            .to_string(),
        )
        .await;
        assert_eq!(status, 201, "{body}");
    }
    let (conflict_status, _, conflict_body) = http_post_with_auth(
        addr,
        "/api/omg/v2/projects/rover-v2/branches/conflict-left/merge",
        Some(&jwt_editor),
        &serde_json::json!({"sourceBranch":"conflict-right"}).to_string(),
    )
    .await;
    assert_eq!(conflict_status, 409, "{conflict_body}");
    assert!(conflict_body.contains("conflict.sysml"));

    let merge_body = serde_json::json!({
        "sourceBranch": branch_id,
        "description": "Merge feature-api"
    })
    .to_string();
    let (merge_status, _, merge_body) = http_post_with_auth(
        addr,
        "/api/omg/v2/projects/rover-v2/branches/main/merge",
        Some(&jwt_editor),
        &merge_body,
    )
    .await;
    assert_eq!(merge_status, 201, "{merge_body}");
    let merged: serde_json::Value = serde_json::from_str(&merge_body).unwrap();
    assert_eq!(merged["previousCommit"][0]["@id"], cid);
    // PART3-E2E: versioning.branch.merge
    let (main_status, _, main_body) = http_get_with_auth(
        addr,
        "/api/omg/v2/projects/rover-v2/branches/main",
        Some(&jwt_viewer),
    )
    .await;
    assert_eq!(main_status, 200);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&main_body).unwrap()["head"]["@id"],
        merged["@id"]
    );
    // PART3-E2E: versioning.branch.get

    // 8. Saved and inline query lifecycle returns ExternalRelationship and ProjectUsage.
    let query_body = serde_json::json!({
        "name": "external relationships",
        "select": ["name", "elementEnd", "externalDataEnd"],
        "scope": ["ExternalRelationship"],
        "where": {
            "property": "@type",
            "operator": "=",
            "value": "ExternalRelationship"
        },
        "orderBy": "name"
    })
    .to_string();
    let (query_deny, _, _) = http_post_with_auth(
        addr,
        "/api/omg/v2/projects/rover-v2/queries",
        Some(&jwt_viewer),
        &query_body,
    )
    .await;
    assert_eq!(query_deny, 403);
    let (query_status, _, query_created_body) = http_post_with_auth(
        addr,
        "/api/omg/v2/projects/rover-v2/queries",
        Some(&jwt_editor),
        &query_body,
    )
    .await;
    assert_eq!(query_status, 201);
    let query: serde_json::Value = serde_json::from_str(&query_created_body).unwrap();
    let query_id = query["@id"].as_str().unwrap();
    // PART3-E2E: query.create
    let (queries_status, _, queries_body) = http_get_with_auth(
        addr,
        "/api/omg/v2/projects/rover-v2/queries?page[size]=1",
        Some(&jwt_viewer),
    )
    .await;
    assert_eq!(queries_status, 200);
    assert!(queries_body.contains("external relationships"));
    // PART3-E2E: query.list
    let (query_get_status, _, query_get_body) = http_get_with_auth(
        addr,
        &format!("/api/omg/v2/projects/rover-v2/queries/{query_id}"),
        Some(&jwt_viewer),
    )
    .await;
    assert_eq!(query_get_status, 200);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&query_get_body).unwrap()["@id"],
        query_id
    );
    // PART3-E2E: query.get

    let (saved_results_status, _, saved_results_body) = http_get_with_auth(
        addr,
        &format!("/api/omg/v2/projects/rover-v2/queries/{query_id}/results"),
        Some(&jwt_supplier),
    )
    .await;
    assert_eq!(saved_results_status, 200);
    assert!(saved_results_body.contains("ExternalRelationship"));
    assert!(saved_results_body.contains("relationship-1"));
    assert!(!saved_results_body.contains("secret-relationship-1"));
    // PART3-E2E: query.results

    let (query_put, _, query_put_body) = http_put_with_auth(
        addr,
        &format!("/api/omg/v2/projects/rover-v2/queries/{query_id}"),
        Some(&jwt_editor),
        r#"{"description":"updated query"}"#,
    )
    .await;
    assert_eq!(query_put, 200);
    assert!(query_put_body.contains("updated query"));
    // PART3-E2E: query.update

    let inline_usage = serde_json::json!({
        "where": {
            "property": "@type",
            "operator": "=",
            "value": "ProjectUsage"
        }
    })
    .to_string();
    let (inline_status, _, inline_body) = http_post_with_auth(
        addr,
        "/api/omg/v2/projects/rover-v2/query-results",
        Some(&jwt_viewer),
        &inline_usage,
    )
    .await;
    assert_eq!(inline_status, 200);
    assert!(inline_body.contains("ProjectUsage"));
    assert!(inline_body.contains("usage-1"));
    let (inline_get_status, _, inline_get_body) = http_get_with_auth(
        addr,
        "/api/omg/v2/projects/rover-v2/query-results?where=%7B%22%40id%22%3A%22relationship-1%22%7D",
        Some(&jwt_viewer),
    )
    .await;
    assert_eq!(inline_get_status, 200);
    assert!(inline_get_body.contains("relationship-1"));

    // Delete both semantic records using null-payload DataVersion entries on the
    // retained plural commit endpoint, then prove query execution no longer returns them.
    let delete_records_body = serde_json::json!({
        "description": "Delete Part 3 semantic records",
        "previousCommit": merged["@id"],
        "change": [
            {
                "identity": "relationship-1",
                "payload": null
            },
            {
                "identity": "usage-1",
                "payload": null
            }
        ]
    })
    .to_string();
    let (delete_records_status, _, delete_records_body) = http_post_with_auth(
        addr,
        "/api/omg/v2/projects/rover-v2/commits",
        Some(&jwt_editor),
        &delete_records_body,
    )
    .await;
    assert_eq!(delete_records_status, 201, "{delete_records_body}");
    let deleted_records_commit: serde_json::Value =
        serde_json::from_str(&delete_records_body).unwrap();
    let deleted_records_commit_id = deleted_records_commit["@id"].as_str().unwrap();
    assert_eq!(
        deleted_records_commit["change"].as_array().unwrap().len(),
        2
    );
    let deleted_relationship_query = serde_json::json!({
        "where": {
            "property": "@type",
            "operator": "=",
            "value": "ExternalRelationship"
        }
    })
    .to_string();
    let (deleted_commit_relationships_status, _, deleted_commit_relationships_body) =
        http_post_with_auth(
            addr,
            &format!(
                "/api/omg/v2/projects/rover-v2/commits/{deleted_records_commit_id}/query-results"
            ),
            Some(&jwt_viewer),
            &deleted_relationship_query,
        )
        .await;
    assert_eq!(deleted_commit_relationships_status, 200);
    let deleted_commit_relationships: Vec<serde_json::Value> =
        serde_json::from_str(&deleted_commit_relationships_body).unwrap();
    assert!(
        !deleted_commit_relationships
            .iter()
            .any(|record| record["@id"] == "relationship-1"),
        "deleted commit snapshot still contained relationship: {deleted_commit_relationships_body}"
    );
    let (deleted_relationships_status, _, deleted_relationships_body) = http_post_with_auth(
        addr,
        "/api/omg/v2/projects/rover-v2/query-results",
        Some(&jwt_viewer),
        &deleted_relationship_query,
    )
    .await;
    assert_eq!(deleted_relationships_status, 200);
    let deleted_relationships: Vec<serde_json::Value> =
        serde_json::from_str(&deleted_relationships_body).unwrap();
    assert!(
        !deleted_relationships
            .iter()
            .any(|record| record["@id"] == "relationship-1"),
        "head query still returned deleted relationship after {deleted_records_commit_id}: {deleted_relationships_body}"
    );
    let (deleted_usages_status, _, deleted_usages_body) = http_post_with_auth(
        addr,
        "/api/omg/v2/projects/rover-v2/query-results",
        Some(&jwt_viewer),
        &inline_usage,
    )
    .await;
    assert_eq!(deleted_usages_status, 200);
    let deleted_usages: Vec<serde_json::Value> =
        serde_json::from_str(&deleted_usages_body).unwrap();
    assert!(
        !deleted_usages
            .iter()
            .any(|record| record["@id"] == "usage-1"),
        "head query still returned deleted project usage: {deleted_usages_body}"
    );
    // PART3-E2E: external-relationship.delete
    // PART3-E2E: project-usage.delete

    let (delete_query, _, _) = http_delete_with_auth(
        addr,
        &format!("/api/omg/v2/projects/rover-v2/queries/{query_id}"),
        Some(&jwt_editor),
    )
    .await;
    assert_eq!(delete_query, 204);
    // PART3-E2E: query.delete
    let (tag_delete, _, _) = http_delete_with_auth(
        addr,
        &format!(
            "/api/omg/v2/projects/rover-v2/tags/{}",
            tag["@id"].as_str().unwrap()
        ),
        Some(&jwt_editor),
    )
    .await;
    assert_eq!(tag_delete, 204);
    // PART3-E2E: versioning.tag.delete
    let (branch_delete, _, _) = http_delete_with_auth(
        addr,
        &format!("/api/omg/v2/projects/rover-v2/branches/{branch_id}"),
        Some(&jwt_editor),
    )
    .await;
    assert_eq!(branch_delete, 204);
    // PART3-E2E: versioning.branch.delete

    // 9. Project deletion requires Editor and removes the persisted project.
    let (delete_project_deny, _, _) =
        http_delete_with_auth(addr, "/api/omg/v2/projects/rover-v2", Some(&jwt_viewer)).await;
    assert_eq!(delete_project_deny, 403);
    let (delete_project, _, _) =
        http_delete_with_auth(addr, "/api/omg/v2/projects/rover-v2", Some(&jwt_editor)).await;
    assert_eq!(delete_project, 204);
    // PART3-E2E: project.delete
    let (deleted_get, _, _) =
        http_get_with_auth(addr, "/api/omg/v2/projects/rover-v2", Some(&jwt_viewer)).await;
    assert_eq!(deleted_get, 404);

    srv.abort();
    let _ = std::fs::remove_dir_all(&root);
}
