use crate::{
    compute_sync_hash, compute_sync_plan, execute_sync, export_reqif_bytes,
    extract_local_alm_records, parse_reqif_bytes, AlmAuthConfig, AlmAutomationConfig,
    AlmConnectionProfile, AlmCredentials, AlmItemKind, AlmProviderKind, AlmRecord, AlmTraceKind,
    AlmTraceRef, AlmWorkspaceConfig, ConflictResolution, ReqIfConnector, SyncActionKind,
    SyncDirection, TrackerMapping,
};
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use syssur_cmd::TextEdit;
use syssur_lang::SysmlEngine;
use syssur_model::DiagnosticSeverity;

fn apply_text_edits_to_map(files: &mut BTreeMap<String, String>, edits: &[TextEdit]) {
    let mut sorted = edits.to_vec();
    sorted.sort_by(|a, b| {
        a.file
            .cmp(&b.file)
            .then_with(|| b.start.cmp(&a.start))
            .then_with(|| b.end.cmp(&a.end))
    });
    for ed in sorted {
        let entry = files.entry(ed.file.clone()).or_default();
        if ed.start <= ed.end && ed.end <= entry.len() {
            entry.replace_range(ed.start..ed.end, &ed.replacement);
        }
    }
}

#[test]
fn malformed_codebeamer_items_are_not_partial_successes() {
    let tracker_err = crate::codebeamer::parse_trackers_json(r#"[{"name":"Requirements"}]"#)
        .expect_err("tracker without id must fail");
    assert!(tracker_err.to_string().contains("missing an id"));

    let field_err = crate::parse_tracker_fields_json(r#"[{"name":"Summary"}]"#)
        .expect_err("field without id must fail");
    assert!(field_err.to_string().contains("missing an id"));
}

#[test]
fn reqif_and_reqifz_roundtrip_preserves_requirements_constraints_and_traces() {
    let records = vec![
        AlmRecord {
            external_id: "REQ-1".into(),
            tracker_id: "reqif-requirements".into(),
            key: Some("SYS-001".into()),
            kind: AlmItemKind::Requirement,
            title: "StoppingDistance".into(),
            description: "The vehicle shall stop within 35 meters.".into(),
            require_constraints: vec!["stoppingDistance <= 35.0".into()],
            assume_constraints: vec!["dryRoad == true".into()],
            constraint_expr: None,
            status: Some("Approved".into()),
            priority: None,
            parent_external_id: None,
            version: Some("2026-01-01T00:00:00Z".into()),
            modified_at: Some("2026-01-01T00:00:00Z".into()),
            url: None,
            traces: vec![AlmTraceRef {
                kind: AlmTraceKind::Satisfy,
                target_external_id: Some("CON-1".into()),
                target_name: "CON-1".into(),
            }],
            extra_fields: BTreeMap::new(),
        },
        AlmRecord {
            external_id: "CON-1".into(),
            tracker_id: "reqif-constraints".into(),
            key: Some("CST-001".into()),
            kind: AlmItemKind::Constraint,
            title: "MaxMassConstraint".into(),
            description: "Curb mass budget.".into(),
            require_constraints: vec![],
            assume_constraints: vec![],
            constraint_expr: Some("mass <= 1850.0".into()),
            status: Some("Approved".into()),
            priority: None,
            parent_external_id: None,
            version: Some("2026-01-01T00:00:00Z".into()),
            modified_at: Some("2026-01-01T00:00:00Z".into()),
            url: None,
            traces: vec![],
            extra_fields: BTreeMap::new(),
        },
    ];

    let reqif_bytes = export_reqif_bytes(&records, "Syssur ReqIF", false).unwrap();
    let parsed_xml = parse_reqif_bytes(&reqif_bytes, "model.reqif").unwrap();
    assert_eq!(parsed_xml.len(), 2);
    assert_eq!(parsed_xml[0].key.as_deref(), Some("SYS-001"));
    assert_eq!(
        parsed_xml[0].require_constraints,
        vec!["stoppingDistance <= 35.0".to_string()]
    );
    assert_eq!(
        parsed_xml[0].assume_constraints,
        vec!["dryRoad == true".to_string()]
    );
    assert_eq!(parsed_xml[0].traces.len(), 1);
    assert_eq!(parsed_xml[1].kind, AlmItemKind::Constraint);
    assert_eq!(
        parsed_xml[1].constraint_expr.as_deref(),
        Some("mass <= 1850.0")
    );

    let reqifz_bytes = export_reqif_bytes(&records, "Syssur ReqIFZ", true).unwrap();
    let parsed_zip = parse_reqif_bytes(&reqifz_bytes, "bundle.reqifz").unwrap();
    assert_eq!(parsed_zip.len(), 2);
    let conn = ReqIfConnector::from_bytes(&reqifz_bytes, "bundle.reqifz").unwrap();
    assert_eq!(conn.records.len(), 2);
}

#[test]
fn three_way_sync_engine_pulls_pushes_resolves_conflicts_and_keeps_valid_sysml() {
    let mut files = BTreeMap::new();
    let base_rec_unchanged = AlmRecord {
        external_id: "4001".into(),
        tracker_id: "100".into(),
        key: Some("CB-4001".into()),
        kind: AlmItemKind::Requirement,
        title: "BatteryVoltage".into(),
        description: "Nominal voltage 400 V.".into(),
        require_constraints: vec![],
        assume_constraints: vec![],
        constraint_expr: None,
        status: Some("Approved".into()),
        ..Default::default()
    };
    let h_4001 = compute_sync_hash(&base_rec_unchanged);

    let base_rec_conflict = AlmRecord {
        external_id: "4002".into(),
        tracker_id: "100".into(),
        key: Some("CB-4002".into()),
        kind: AlmItemKind::Requirement,
        title: "ThermalLimit".into(),
        description: "Old thermal spec.".into(),
        require_constraints: vec![],
        assume_constraints: vec![],
        constraint_expr: None,
        status: Some("Draft".into()),
        version: Some("1".into()),
        ..Default::default()
    };
    let h_4002 = compute_sync_hash(&base_rec_conflict);

    files.insert(
        "reqs.sysml".into(),
        format!(
            r#"package ReqPkg {{
    public import ScalarValues::*;
    requirement <'CB-4001'> BatteryVoltage {{
        doc /* Nominal voltage 400 V. */
        attribute customTag : String;
        @AlmItem {{
            provider = "codebeamer";
            tracker = "100";
            id = "4001";
            version = "1";
            url = "https://cb.test/issue/4001";
            status = "Approved";
            syncHash = "{h_4001}";
        }}
    }}
    requirement <'CB-4002'> ThermalLimit {{
        doc /* Local thermal spec edit. */
        @AlmItem {{
            provider = "codebeamer";
            tracker = "100";
            id = "4002";
            version = "1";
            url = "https://cb.test/issue/4002";
            status = "Draft";
            syncHash = "{h_4002}";
        }}
    }}
    requirement <'LOCAL-1'> LocalOnlyReq {{
        doc /* Created locally in SysML. */
    }}
}}
"#
        ),
    );

    let mapping = TrackerMapping {
        tracker_id: "100".into(),
        tracker_name: "System Requirements".into(),
        item_kind: AlmItemKind::Requirement,
        target_file: "reqs.sysml".into(),
        target_package: "ReqPkg".into(),
        short_id_prefix: Some("CB".into()),
        is_usage: true,
        ..Default::default()
    };

    let parsed = SysmlEngine::parse_workspace(&files);
    let local = extract_local_alm_records(&parsed.graph, &mapping);
    assert_eq!(local.len(), 3);

    let remote = vec![
        AlmRecord {
            external_id: "4001".into(),
            tracker_id: "100".into(),
            key: Some("CB-4001".into()),
            kind: AlmItemKind::Requirement,
            title: "BatteryVoltage".into(),
            description: "Nominal voltage 450 V (updated in CB).".into(),
            status: Some("Approved".into()),
            version: Some("2".into()),
            url: Some("https://cb.test/issue/4001".into()),
            ..Default::default()
        },
        AlmRecord {
            external_id: "4002".into(),
            tracker_id: "100".into(),
            key: Some("CB-4002".into()),
            kind: AlmItemKind::Requirement,
            title: "ThermalLimit".into(),
            description: "Remote thermal spec edit.".into(),
            status: Some("Draft".into()),
            version: Some("2".into()),
            url: Some("https://cb.test/issue/4002".into()),
            ..Default::default()
        },
        AlmRecord {
            external_id: "4003".into(),
            tracker_id: "100".into(),
            key: Some("CB-4003".into()),
            kind: AlmItemKind::Requirement,
            title: "Emergency Stop".into(),
            description: "Must halt within 500 ms.".into(),
            status: Some("Approved".into()),
            version: Some("1".into()),
            url: Some("https://cb.test/issue/4003".into()),
            ..Default::default()
        },
    ];

    let mut plan = compute_sync_plan(
        &local,
        &remote,
        SyncDirection::Bidirectional,
        &mapping,
        AlmProviderKind::Codebeamer,
        "cb",
    );

    let act_for = |key: &str| {
        plan.items
            .iter()
            .find(|i| i.id_key == key)
            .map(|i| i.action)
    };
    assert_eq!(act_for("ext:4001"), Some(SyncActionKind::PullUpdate));
    assert_eq!(act_for("ext:4002"), Some(SyncActionKind::Conflict));
    assert_eq!(
        act_for("local:ReqPkg::LocalOnlyReq"),
        Some(SyncActionKind::PushCreate)
    );
    assert_eq!(act_for("ext:4003"), Some(SyncActionKind::PullCreate));

    // Resolve conflict in favor of Remote and apply pull edits
    for item in &mut plan.items {
        if item.id_key == "ext:4002" {
            item.resolution = ConflictResolution::TakeRemote;
        }
    }

    let reqif_bytes = export_reqif_bytes(&remote, "mock", false).unwrap();
    let connector = ReqIfConnector::from_bytes(&reqif_bytes, "mock.reqif").unwrap();
    let report = execute_sync(&connector, &files, &parsed.graph, &mapping, &plan).unwrap();
    assert_eq!(report.pulled_created, 1);
    assert_eq!(report.pulled_updated, 2);
    assert_eq!(report.pushed_created, 1);

    apply_text_edits_to_map(&mut files, &report.text_edits);
    let updated_src = &files["reqs.sysml"];
    assert!(updated_src.contains("Nominal voltage 450 V (updated in CB)."));
    assert!(updated_src.contains("Remote thermal spec edit."));
    assert!(updated_src.contains("attribute customTag : String;"));
    assert!(updated_src.contains("requirement <'CB-4003'> EmergencyStop"));
    assert!(
        updated_src.contains("id = \"ReqPkg::LocalOnlyReq\"")
            || updated_src.contains("id = \"LOCAL-1\"")
    );

    let reparsed = SysmlEngine::parse_workspace(&files);
    let errs: Vec<_> = reparsed
        .graph
        .diagnostics
        .iter()
        .filter(|d| {
            matches!(
                d.severity,
                DiagnosticSeverity::Error | DiagnosticSeverity::Warning
            )
        })
        .collect();
    assert!(
        errs.is_empty(),
        "edited .sysml should parse cleanly: {errs:?}\nSRC:\n{updated_src}"
    );
}

#[derive(Default)]
struct MockCbState {
    next_id: u64,
    items: BTreeMap<String, Value>,
    saw_basic_auth: bool,
}

#[tokio::test]
async fn codebeamer_rest_v3_and_oslc_consumer_work_against_mock_servers() {
    let cb_state = Arc::new(Mutex::new(MockCbState {
        next_id: 500,
        items: BTreeMap::from([(
            "101".to_string(),
            json!({
                "id": 101,
                "name": "Braking Latency",
                "description": "<p>Brake actuation under 80 ms.</p>",
                "version": 4,
                "tracker": { "id": 77, "name": "SysReqs" },
                "status": { "name": "Approved" },
                "customFields": [
                    { "name": "SysML Require", "value": "brakeLatencyMs <= 80.0" }
                ]
            }),
        )]),
        saw_basic_auth: false,
    }));

    let cb_app = Router::new()
        .route(
            "/v3/projects/12",
            get(
                |headers: HeaderMap, State(st): State<Arc<Mutex<MockCbState>>>| async move {
                    if headers
                        .get(header::AUTHORIZATION)
                        .and_then(|v| v.to_str().ok())
                        .is_some_and(|v| v.starts_with("Basic "))
                    {
                        st.lock().unwrap().saw_basic_auth = true;
                    }
                    Json(json!({ "id": 12, "name": "RoverProject" }))
                },
            ),
        )
        .route(
            "/v3/projects/12/trackers",
            get(|| async {
                Json(json!([
                    { "id": 77, "name": "System Requirements", "keyName": "SYS" },
                    { "id": 78, "name": "Design Constraints", "keyName": "CST" }
                ]))
            }),
        )
        .route(
            "/v3/items/query",
            post(
                |State(st): State<Arc<Mutex<MockCbState>>>, Json(_q): Json<Value>| async move {
                    let s = st.lock().unwrap();
                    let items: Vec<Value> = s.items.values().cloned().collect();
                    Json(
                        json!({ "page": 1, "pageSize": 100, "total": items.len(), "items": items }),
                    )
                },
            ),
        )
        .route(
            "/v3/trackers/{tid}/items",
            post(
                |Path(tid): Path<String>,
                 State(st): State<Arc<Mutex<MockCbState>>>,
                 Json(mut body): Json<Value>| async move {
                    let mut s = st.lock().unwrap();
                    s.next_id += 1;
                    let id = s.next_id;
                    body["id"] = json!(id);
                    body["version"] = json!(1);
                    body["tracker"] = json!({ "id": tid });
                    body["status"] = json!({ "name": "New" });
                    s.items.insert(id.to_string(), body.clone());
                    Json(body)
                },
            ),
        )
        .route(
            "/v3/items/{iid}",
            put(
                |Path(iid): Path<String>,
                 State(st): State<Arc<Mutex<MockCbState>>>,
                 Json(mut body): Json<Value>| async move {
                    let mut s = st.lock().unwrap();
                    let next_ver = s
                        .items
                        .get(&iid)
                        .and_then(|v| v.get("version"))
                        .and_then(|v| v.as_u64())
                        .unwrap_or(1)
                        + 1;
                    body["id"] = json!(iid.parse::<u64>().unwrap_or(1));
                    body["version"] = json!(next_ver);
                    body["tracker"] = json!({ "id": 77 });
                    s.items.insert(iid, body.clone());
                    Json(body)
                },
            ),
        )
        .with_state(cb_state.clone());

    let cb_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let cb_addr = cb_listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(cb_listener, cb_app).await;
    });

    // OSLC Mock Server
    let oslc_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let oslc_addr = oslc_listener.local_addr().unwrap();
    let oslc_app_fixed = Router::<()>::new()
        .route(
            "/oslc/catalog",
            get(move || async move {
                (
                    StatusCode::OK,
                    [(header::CONTENT_TYPE, "application/ld+json")],
                    Json(json!({
                        "oslc:serviceProvider": [{
                            "oslc:queryBase": { "@id": format!("http://{oslc_addr}/oslc/query") },
                            "oslc:creation": { "@id": format!("http://{oslc_addr}/oslc/create") }
                        }]
                    })),
                )
            }),
        )
        .route(
            "/oslc/query",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "application/ld+json")],
                    Json(json!({
                        "@graph": [{
                            "@id": "https://oslc.example.com/rm/10",
                            "@type": ["oslc_rm:Requirement"],
                            "dcterms:identifier": "OSLC-10",
                            "dcterms:title": "FailSafeBrake",
                            "dcterms:description": "Must engage mechanical brake on power loss.",
                            "sysml:requireConstraint": "engageTimeMs <= 50.0",
                            "dcterms:modified": "2026-06-01T10:00:00Z"
                        }]
                    })),
                )
            }),
        )
        .route(
            "/oslc/create",
            post(|Json(mut body): Json<Value>| async move {
                body["@id"] = json!("https://oslc.example.com/rm/11");
                ([(header::CONTENT_TYPE, "application/ld+json")], Json(body)).into_response()
            }),
        );
    tokio::spawn(async move {
        let _ = axum::serve(oslc_listener, oslc_app_fixed).await;
    });

    // Run blocking ehttp clients on spawn_blocking
    tokio::task::spawn_blocking(move || {
        let profile = AlmConnectionProfile {
            name: "cb".into(),
            provider: AlmProviderKind::Codebeamer,
            base_url: format!("http://{cb_addr}"),
            project_id: Some("12".into()),
            auth: AlmAuthConfig::Basic {
                username: "alice".into(),
                password_env: None,
            },
            trackers: vec![TrackerMapping {
                tracker_id: "77".into(),
                require_constraint_field: Some("SysML Require".into()),
                ..Default::default()
            }],
            reqif_path: None,
            oslc_catalog_url: None,
            automation: None,
        };
        let creds = AlmCredentials {
            username: Some("alice".into()),
            password: Some("secret".into()),
            ..Default::default()
        };
        let conn = crate::build_connector(&profile, &creds).unwrap();
        assert!(conn.test_connection().unwrap().contains("RoverProject"));
        assert!(cb_state.lock().unwrap().saw_basic_auth);

        let trackers = conn.list_trackers().unwrap();
        assert_eq!(trackers.len(), 2);
        assert_eq!(trackers[1].item_kind_hint, AlmItemKind::Constraint);

        let mapping = &profile.trackers[0];
        let items = conn.fetch_items(mapping).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].description, "Brake actuation under 80 ms.");
        assert_eq!(
            items[0].require_constraints,
            vec!["brakeLatencyMs <= 80.0".to_string()]
        );

        let created = conn
            .create_item(
                mapping,
                &AlmRecord {
                    title: "Redundant Power".into(),
                    description: "Dual bus.".into(),
                    require_constraints: vec!["busCount >= 2".into()],
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(created.external_id, "501");
        assert_eq!(created.version.as_deref(), Some("1"));

        let mut to_upd = created.clone();
        to_upd.description = "Dual isolated bus.".into();
        let updated = conn.update_item(mapping, &to_upd).unwrap();
        assert_eq!(updated.version.as_deref(), Some("2"));

        // Test OSLC Consumer
        let oslc_profile = AlmConnectionProfile {
            name: "oslc".into(),
            provider: AlmProviderKind::Oslc,
            base_url: format!("http://{oslc_addr}/oslc/catalog"),
            project_id: None,
            auth: AlmAuthConfig::None,
            trackers: vec![TrackerMapping {
                tracker_id: format!("http://{oslc_addr}/oslc/query"),
                ..Default::default()
            }],
            reqif_path: None,
            oslc_catalog_url: Some(format!("http://{oslc_addr}/oslc/catalog")),
            automation: None,
        };
        let oslc_conn = crate::build_connector(&oslc_profile, &AlmCredentials::default()).unwrap();
        assert!(oslc_conn
            .test_connection()
            .unwrap()
            .contains("1 query capabilities"));
        let oslc_items = oslc_conn.fetch_items(&oslc_profile.trackers[0]).unwrap();
        assert_eq!(oslc_items.len(), 1);
        assert_eq!(oslc_items[0].key.as_deref(), Some("OSLC-10"));
        assert_eq!(
            oslc_items[0].require_constraints,
            vec!["engageTimeMs <= 50.0".to_string()]
        );

        // Check workspace config JSON round-trip
        let ws = AlmWorkspaceConfig {
            connections: vec![profile, oslc_profile],
        };
        let raw_cfg = ws.to_json_pretty().unwrap();
        let parsed_cfg = AlmWorkspaceConfig::from_json_str(&raw_cfg).unwrap();
        assert_eq!(parsed_cfg, ws);
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn oauth2_pkce_loopback_refresh_client_credentials_and_field_discovery_work() {
    use axum::{
        body::Bytes,
        extract::State,
        http::HeaderMap,
        routing::{get, post},
        Json, Router,
    };
    use base64::Engine as _;

    #[derive(Default)]
    struct OAuthMockState {
        last_challenge: Option<String>,
        saw_auth_code: bool,
        saw_refresh: bool,
        saw_client_creds: bool,
        bearer_seen: Option<String>,
    }

    let state = Arc::new(Mutex::new(OAuthMockState::default()));
    let state_app = state.clone();

    let app = Router::new()
        .route(
            "/oauth/token",
            post(
                |State(st): State<Arc<Mutex<OAuthMockState>>>, body: Bytes| async move {
                    let form = String::from_utf8_lossy(&body);
                    let mut params = std::collections::HashMap::new();
                    for pair in form.split('&') {
                        if let Some((k, v)) = pair.split_once('=') {
                            params.insert(
                                crate::oauth::url_decode(k),
                                crate::oauth::url_decode(v),
                            );
                        }
                    }
                    let grant = params.get("grant_type").cloned().unwrap_or_default();
                    let mut g = st.lock().unwrap();
                    match grant.as_str() {
                        "authorization_code" => {
                            let verifier = params.get("code_verifier").cloned().unwrap_or_default();
                            let digest = ring::digest::digest(
                                &ring::digest::SHA256,
                                verifier.as_bytes(),
                            );
                            let computed = base64::engine::general_purpose::URL_SAFE_NO_PAD
                                .encode(digest.as_ref());
                            if let Some(expected) = &g.last_challenge {
                                assert_eq!(&computed, expected, "PKCE S256 mismatch");
                            }
                            g.saw_auth_code = true;
                            Json(json!({
                                "access_token": "tok-pkce-1",
                                "refresh_token": "ref-1",
                                "expires_in": 3600,
                                "token_type": "Bearer"
                            }))
                        }
                        "refresh_token" => {
                            assert_eq!(params.get("refresh_token").map(String::as_str), Some("ref-1"));
                            g.saw_refresh = true;
                            Json(json!({
                                "access_token": "tok-refreshed-2",
                                "refresh_token": "ref-2",
                                "expires_in": 3600,
                                "token_type": "Bearer"
                            }))
                        }
                        "client_credentials" => {
                            assert_eq!(params.get("client_secret").map(String::as_str), Some("sec-123"));
                            g.saw_client_creds = true;
                            Json(json!({
                                "access_token": "tok-cc-3",
                                "expires_in": 1800,
                                "token_type": "Bearer"
                            }))
                        }
                        other => panic!("unexpected grant_type: {other}"),
                    }
                },
            ),
        )
        .route(
            "/v3/trackers/101/fields",
            get(
                |State(st): State<Arc<Mutex<OAuthMockState>>>, headers: HeaderMap| async move {
                    st.lock().unwrap().bearer_seen = headers
                        .get(axum::http::header::AUTHORIZATION)
                        .and_then(|v| v.to_str().ok())
                        .map(str::to_string);
                    Json(json!([
                        { "id": 3, "name": "Summary", "legacyRestName": "name", "type": "TextField", "mandatory": true },
                        { "id": 10001, "name": "SysML Require", "legacyRestName": "customField[0]", "type": "WikiTextField", "mandatory": false, "description": "Constraint expressions" },
                        { "id": 10002, "name": "SysML ID", "legacyRestName": "customField[1]", "type": "TextField", "mandatory": false }
                    ]))
                },
            ),
        )
        .with_state(state_app);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let auth_cfg = AlmAuthConfig::OAuth2 {
        auth_url: format!("http://{addr}/oauth/authorize"),
        token_url: format!("http://{addr}/oauth/token"),
        client_id: "syssur-desktop".into(),
        client_secret_env: None,
        scopes: vec!["openid".into(), "cb:read".into()],
        use_pkce: true,
        redirect_port: None,
    };

    let state_for_browser = state.clone();
    let creds = tokio::task::spawn_blocking(move || {
        let base_creds = AlmCredentials::default();
        let obtained = crate::run_pkce_loopback_flow(&auth_cfg, &base_creds, 10, move |auth_url| {
            // Parse redirect_uri, state, and code_challenge from auth_url and simulate browser callback
            let query = auth_url.split_once('?').unwrap().1;
            let mut redirect_uri = String::new();
            let mut cb_state = String::new();
            for pair in query.split('&') {
                if let Some((k, v)) = pair.split_once('=') {
                    let dk = crate::oauth::url_decode(k);
                    let dv = crate::oauth::url_decode(v);
                    match dk.as_str() {
                        "redirect_uri" => redirect_uri = dv,
                        "state" => cb_state = dv,
                        "code_challenge" => {
                            state_for_browser.lock().unwrap().last_challenge = Some(dv);
                        }
                        _ => {}
                    }
                }
            }
            std::thread::spawn(move || {
                let cb_url = format!("{redirect_uri}?code=auth-code-xyz&state={cb_state}");
                let req = ehttp::Request::get(cb_url);
                let _ = ehttp::fetch_blocking(&req);
            });
        })
        .unwrap();
        assert_eq!(obtained.token.as_deref(), Some("tok-pkce-1"));
        assert_eq!(obtained.refresh_token.as_deref(), Some("ref-1"));
        assert!(obtained.expires_at_unix.is_some());

        // Expired token triggers refresh via ensure_fresh_credentials in build_connector
        let expired = AlmCredentials {
            token: Some("old".into()),
            refresh_token: obtained.refresh_token.clone(),
            expires_at_unix: Some(1),
            ..Default::default()
        };
        let profile = AlmConnectionProfile {
            name: "cb-sso".into(),
            provider: AlmProviderKind::Codebeamer,
            base_url: format!("http://{addr}"),
            project_id: Some("1".into()),
            auth: auth_cfg.clone(),
            trackers: vec![TrackerMapping {
                tracker_id: "101".into(),
                ..Default::default()
            }],
            reqif_path: None,
            oslc_catalog_url: None,
            automation: Some(AlmAutomationConfig {
                enabled: true,
                schedule_interval_secs: Some(300),
                ..Default::default()
            }),
        };
        let conn = crate::build_connector(&profile, &expired).unwrap();
        let fields = conn.list_tracker_fields("101").unwrap();
        assert_eq!(fields.len(), 3);
        assert!(!fields[0].custom);
        assert!(fields[1].custom);
        assert_eq!(fields[1].name, "SysML Require");

        // Test client_credentials flow
        let cc_creds = crate::exchange_client_credentials(
            &auth_cfg,
            &AlmCredentials {
                client_secret: Some("sec-123".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(cc_creds.token.as_deref(), Some("tok-cc-3"));

        // Automation config round-trips cleanly
        let ws = AlmWorkspaceConfig {
            connections: vec![profile],
        };
        let reparsed = AlmWorkspaceConfig::from_json_str(&ws.to_json_pretty().unwrap()).unwrap();
        assert_eq!(reparsed, ws);
    })
    .await;
    creds.unwrap();

    let st = state.lock().unwrap();
    assert!(st.saw_auth_code);
    assert!(st.saw_refresh);
    assert!(st.saw_client_creds);
    assert_eq!(st.bearer_seen.as_deref(), Some("Bearer tok-refreshed-2"));
}
