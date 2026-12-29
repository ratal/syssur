use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use syssur_cli::analysis::{
    impact_analysis, lint_report, to_sarif, traceability_report, verify_report,
};
use syssur_cli::code_mode::{execute_script, search_api, CodeModeLimits};
use syssur_cli::mcp::{handle_jsonrpc, mcp_http_router, McpHttpAccess, McpMode, McpServerState};
use syssur_cli::policy::{AccessPolicy, LocalPolicy, PackageVisibility, Role};
use syssur_cli::workspace::{WorkspaceSession, WorkspaceSource};
use tower::util::ServiceExt;

fn rover_files() -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    files.insert(
        "power.sysml".into(),
        include_str!("../../../examples/rover-system/power.sysml").into(),
    );
    files.insert(
        "chassis.sysml".into(),
        include_str!("../../../examples/rover-system/chassis.sysml").into(),
    );
    files.insert(
        "vehicle.sysml".into(),
        include_str!("../../../examples/rover-system/vehicle.sysml").into(),
    );
    files.insert(
        "views.sysml".into(),
        include_str!("../../../examples/rover-system/views.sysml").into(),
    );
    files
}

fn temp_workspace_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("syssur_cli_test_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp workspace dir");
    dir
}

#[tokio::test]
async fn code_mode_rhai_batch_query_and_search_api() {
    let api = search_api(Some("trace"));
    assert!(
        !api["methods"].as_array().unwrap().is_empty(),
        "search_api('trace') should match traceability method"
    );

    let mut session = WorkspaceSession::from_in_memory(rover_files());
    let policy = Arc::new(LocalPolicy::default());
    let limits = CodeModeLimits::default();

    let script = r#"
        let files = syssur.list_files();
        let pkgs = syssur.list_packages().map(|p| p.name);
        let parts = syssur.list_elements("part_def").map(|d| d.name);
        let trace = syssur.query_traceability();
        let ver = syssur.verify_constraints();
        let imp = syssur.impact_analysis("Rover", 3);
        print("inspected " + files.len().to_string() + " files");
        #{
            file_count: files.len(),
            pkg_count: pkgs.len(),
            part_count: parts.len(),
            total_reqs: trace.total_requirements,
            violated: ver.violated,
            downstream_count: imp.downstream.len() + imp.upstream.len()
        }
    "#;

    let outcome = execute_script(&mut session, policy, script, false, false, &limits)
        .await
        .expect("execute batch script");

    assert!(!outcome.committed);
    assert!(!outcome.rolled_back);
    assert_eq!(outcome.logs, vec!["inspected 4 files"]);
    assert_eq!(outcome.value["file_count"], 4);
    assert!(outcome.value["pkg_count"].as_u64().unwrap() >= 3);
    assert!(outcome.value["part_count"].as_u64().unwrap() >= 3);
    assert_eq!(outcome.value["violated"], 0);
}

#[tokio::test]
async fn code_mode_transactional_dry_run_rollback_and_atomic_disk_commit() {
    let dir = temp_workspace_dir("tx_commit");
    let model_path = dir.join("model.sysml");
    let initial = "package Demo {\n    part def Chassis;\n}\n";
    std::fs::write(&model_path, initial).unwrap();

    let mut session =
        WorkspaceSession::load(WorkspaceSource::DiskDir(dir.clone()), BTreeMap::new())
            .await
            .expect("load disk dir");
    let policy = Arc::new(LocalPolicy::default());
    let limits = CodeModeLimits::default();

    // 1. dry_run stages diff without modifying disk (using `pkg` alias in Rhai map)
    let dry_script = r#"
        syssur.apply_command(#{
            kind: "CreatePartDef",
            file: "model.sysml",
            pkg: "Demo",
            name: "Lidar",
            specializes: ()
        })
    "#;
    let dry_res = execute_script(
        &mut session,
        policy.clone(),
        dry_script,
        true,
        false,
        &limits,
    )
    .await
    .expect("dry run succeeds");
    assert!(!dry_res.committed);
    assert!(dry_res.dry_run);
    assert_eq!(dry_res.diffs.len(), 1);
    assert!(dry_res.diffs[0]
        .unified_diff
        .contains("+    part def Lidar {"));
    assert_eq!(std::fs::read_to_string(&model_path).unwrap(), initial);

    // 2. Syntax error causes rollback when allow_errors = false
    let bad_script = r#"
        syssur.propose_edit("model.sysml", "package Demo { part def Broken { !!! }")
    "#;
    let bad_res = execute_script(
        &mut session,
        policy.clone(),
        bad_script,
        false,
        false,
        &limits,
    )
    .await
    .expect("returns rollback outcome");
    assert!(!bad_res.committed);
    assert!(bad_res.rolled_back);
    assert!(bad_res.error.is_some());
    assert!(bad_res.diagnostics.error_count > 0);
    assert_eq!(std::fs::read_to_string(&model_path).unwrap(), initial);

    // 3. Valid multi-step mutation commits atomically to disk and graph
    let good_script = r#"
        syssur.apply_command(#{
            kind: "CreatePartDef",
            file: "model.sysml",
            pkg: "Demo",
            name: "Lidar",
            specializes: ()
        });
        syssur.apply_command(#{
            kind: "CreateAttribute",
            file: "model.sysml",
            owner_name: "Lidar",
            name: "rangeMeters",
            type_name: "Real",
            value_expr: "120.0"
        });
        #{ added: "Lidar" }
    "#;
    let ok_res = execute_script(&mut session, policy, good_script, false, false, &limits)
        .await
        .expect("valid commit succeeds");
    assert!(ok_res.committed);
    assert!(!ok_res.rolled_back);
    assert!(ok_res.diagnostics.passed);
    assert_eq!(ok_res.diffs.len(), 1);
    let saved = std::fs::read_to_string(&model_path).unwrap();
    assert!(saved.contains("part def Lidar"));
    assert!(saved.contains("attribute rangeMeters : Real = 120.0;"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn code_mode_sandbox_stops_infinite_loops_and_disables_eval() {
    let mut session = WorkspaceSession::from_in_memory(rover_files());
    let policy = Arc::new(LocalPolicy::default());
    let limits = CodeModeLimits {
        max_operations: 5_000,
        timeout_ms: 1_000,
        ..CodeModeLimits::default()
    };

    let loop_err = execute_script(
        &mut session,
        policy.clone(),
        "loop { }",
        false,
        false,
        &limits,
    )
    .await
    .expect_err("infinite loop must abort");
    assert!(
        loop_err.to_ascii_lowercase().contains("operations")
            || loop_err.to_ascii_lowercase().contains("timed out"),
        "unexpected sandbox error: {loop_err}"
    );

    let eval_err = execute_script(
        &mut session,
        policy,
        "eval(\"1 + 1\")",
        false,
        false,
        &limits,
    )
    .await
    .expect_err("eval must be disabled");
    assert!(
        eval_err.contains("eval"),
        "unexpected eval error: {eval_err}"
    );
}

#[tokio::test]
async fn rbac_roles_and_package_visibility_enforce_boundaries() {
    let mut files = BTreeMap::new();
    files.insert(
        "public.sysml".into(),
        r#"package PublicPkg {
    port def PowerPort;
    part def PublicHub {
        out port pwr : PowerPort;
    }
    requirement def MaxPowerReq;
    requirement maxPwr : MaxPowerReq;
}
"#
        .into(),
    );
    files.insert(
        "secret.sysml".into(),
        r#"package SecretPkg {
    port def CtrlPort;
    part def HiddenDrive {
        in port ctrl : CtrlPort;
        part internalGearbox;
        attribute secretRatio = 42;
    }
}
"#
        .into(),
    );
    files.insert(
        "restricted.sysml".into(),
        r#"package TopSecretPkg {
    part def ClassifiedModule;
}
"#
        .into(),
    );

    let limits = CodeModeLimits::default();

    // Viewer cannot mutate anything
    let mut viewer_sess = WorkspaceSession::from_in_memory(files.clone());
    let viewer_policy = Arc::new(LocalPolicy::new(Role::Viewer, PackageVisibility::WhiteBox));
    let err = execute_script(
        &mut viewer_sess,
        viewer_policy,
        r#"syssur.apply_command(#{ kind: "CreatePartDef", file: "public.sysml", "package": "PublicPkg", name: "X" })"#,
        false,
        false,
        &limits,
    )
    .await
    .expect_err("viewer write must fail");
    assert!(err.contains("Permission denied"));

    // Verifier can link satisfy, cannot create part def
    let mut ver_sess = WorkspaceSession::from_in_memory(files.clone());
    let ver_policy = Arc::new(LocalPolicy::new(
        Role::Verifier,
        PackageVisibility::WhiteBox,
    ));
    execute_script(
        &mut ver_sess,
        ver_policy.clone(),
        r#"syssur.apply_command(#{ kind: "LinkSatisfy", file: "public.sysml", pkg: "PublicPkg", requirement: "maxPwr", by_target: "PublicHub" })"#,
        false,
        false,
        &limits,
    )
    .await
    .expect("verifier LinkSatisfy allowed");
    let err = execute_script(
        &mut ver_sess,
        ver_policy,
        r#"syssur.apply_command(#{ kind: "CreatePartDef", file: "public.sysml", pkg: "PublicPkg", name: "X" })"#,
        false,
        false,
        &limits,
    )
    .await
    .expect_err("verifier CreatePartDef must fail");
    assert!(err.contains("Permission denied"));

    // BlackBox & Deny visibility enforcement
    let mut bb_sess = WorkspaceSession::from_in_memory(files);
    let bb_policy = Arc::new(
        LocalPolicy::new(Role::Editor, PackageVisibility::WhiteBox)
            .with_package_rule("SecretPkg", PackageVisibility::BlackBox)
            .with_package_rule("TopSecretPkg", PackageVisibility::Deny),
    );
    let out = execute_script(
        &mut bb_sess,
        bb_policy.clone(),
        r#"
        let pkgs = syssur.list_packages().map(|p| p.id);
        let bb_src = syssur.get_source("secret.sysml");
        #{ pkgs: pkgs, bb_src: bb_src }
        "#,
        false,
        false,
        &limits,
    )
    .await
    .expect("black-box read succeeds");

    let pkgs = out.value["pkgs"].as_array().unwrap();
    assert!(!pkgs.iter().any(|v| v == "TopSecretPkg"));
    assert!(pkgs.iter().any(|v| v == "SecretPkg"));

    let bb_src = out.value["bb_src"].as_str().unwrap();
    assert!(bb_src.contains("[BLACK-BOX INTERFACE PROJECTION]"));
    assert!(bb_src.contains("part def HiddenDrive"));
    assert!(bb_src.contains("in port ctrl : CtrlPort;"));
    assert!(!bb_src.contains("secretRatio"));
    assert!(!bb_src.contains("internalGearbox"));

    let deny_err = execute_script(
        &mut bb_sess,
        bb_policy.clone(),
        r#"syssur.get_source("restricted.sysml")"#,
        false,
        false,
        &limits,
    )
    .await
    .expect_err("denied package source must fail");
    assert!(deny_err.contains("Permission denied"));

    // Editor cannot write into BlackBox package
    let bb_write_err = execute_script(
        &mut bb_sess,
        bb_policy,
        r#"syssur.apply_command(#{ kind: "CreatePartDef", file: "secret.sysml", pkg: "SecretPkg", name: "Intruder" })"#,
        false,
        false,
        &limits,
    )
    .await
    .expect_err("black-box write by non-admin must fail");
    assert!(bb_write_err.contains("black-box"));
}

#[tokio::test]
async fn mcp_protocol_code_and_hybrid_modes_resources_and_http() {
    let policy = Arc::new(LocalPolicy::default());

    // 1. Code Mode (2 tools)
    let state_code = Arc::new(McpServerState::new(
        WorkspaceSession::from_in_memory(rover_files()),
        policy.clone(),
        McpMode::Code,
        CodeModeLimits::default(),
    ));

    let init = handle_jsonrpc(
        &state_code,
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }),
    )
    .await
    .expect("init resp");
    assert_eq!(init["result"]["serverInfo"]["name"], "syssur-mcp");

    assert!(handle_jsonrpc(
        &state_code,
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })
    )
    .await
    .is_none());

    let list_code = handle_jsonrpc(
        &state_code,
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
    )
    .await
    .unwrap();
    let code_tools = list_code["result"]["tools"].as_array().unwrap();
    assert_eq!(code_tools.len(), 2);
    assert_eq!(code_tools[0]["name"], "search_api");
    assert_eq!(code_tools[1]["name"], "execute");

    let call_exec = handle_jsonrpc(
        &state_code,
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "execute",
                "arguments": { "code": "syssur.list_files().len()" }
            }
        }),
    )
    .await
    .unwrap();
    assert_eq!(call_exec["result"]["isError"], false);
    let body_txt = call_exec["result"]["content"][0]["text"].as_str().unwrap();
    let parsed_txt: Value = serde_json::from_str(body_txt).unwrap();
    assert_eq!(parsed_txt["value"], 4);

    // 2. Resources + Streamable HTTP endpoint test via tower oneshot
    let res_list = handle_jsonrpc(
        &state_code,
        json!({ "jsonrpc": "2.0", "id": 4, "method": "resources/list" }),
    )
    .await
    .unwrap();
    assert!(res_list["result"]["resources"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["uri"] == "sysml://file/power.sysml"));

    let router = mcp_http_router(state_code.clone(), McpHttpAccess::default());
    let req = Request::builder()
        .method("POST")
        .uri("/mcp")
        .header("content-type", "application/json")
        .body(Body::from(
            json!({
                "jsonrpc": "2.0",
                "id": 9,
                "method": "resources/read",
                "params": { "uri": "sysml://files" }
            })
            .to_string(),
        ))
        .unwrap();
    let http_resp = router.oneshot(req).await.unwrap();
    assert_eq!(http_resp.status(), StatusCode::OK);
    assert!(http_resp.headers().contains_key("mcp-session-id"));

    let secured = mcp_http_router(
        state_code.clone(),
        McpHttpAccess {
            token: Some("s3cret".into()),
            ..McpHttpAccess::default()
        },
    );
    for (header, value, expected) in [
        ("authorization", "Bearer s3cret", StatusCode::OK),
        ("authorization", "Bearer s3creT", StatusCode::UNAUTHORIZED),
        ("x-unrelated", "1", StatusCode::UNAUTHORIZED),
        ("origin", "https://evil.example", StatusCode::FORBIDDEN),
    ] {
        let req = Request::builder()
            .method("POST")
            .uri("/mcp")
            .header("content-type", "application/json")
            .header(header, value)
            .body(Body::from(
                json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }).to_string(),
            ))
            .unwrap();
        let resp = secured.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), expected, "{header}: {value}");
    }

    // 3. Hybrid Mode (2 + 18 = 20 tools)
    let state_hybrid = McpServerState::new(
        WorkspaceSession::from_in_memory(rover_files()),
        policy,
        McpMode::Hybrid,
        CodeModeLimits::default(),
    );
    let list_hyb = handle_jsonrpc(
        &state_hybrid,
        json!({ "jsonrpc": "2.0", "id": 5, "method": "tools/list" }),
    )
    .await
    .unwrap();
    let hyb_tools = list_hyb["result"]["tools"].as_array().unwrap();
    assert_eq!(hyb_tools.len(), 36);
    assert!(hyb_tools.iter().any(|t| t["name"] == "generate_document"));
    assert!(hyb_tools
        .iter()
        .any(|t| t["name"] == "verify_asil_decompositions"));
    assert!(hyb_tools.iter().any(|t| t["name"] == "generate_fmea"));
    assert!(hyb_tools.iter().any(|t| t["name"] == "generate_fta"));
    assert!(hyb_tools.iter().any(|t| t["name"] == "generate_tara"));
    assert!(hyb_tools
        .iter()
        .any(|t| t["name"] == "generate_attack_paths"));
    assert!(hyb_tools.iter().any(|t| t["name"] == "check_iso21434"));
    assert!(hyb_tools.iter().any(|t| t["name"] == "list_variations"));
    assert!(hyb_tools.iter().any(|t| t["name"] == "solve_configuration"));
    assert!(hyb_tools.iter().any(|t| t["name"] == "materialize_variant"));
    assert!(hyb_tools.iter().any(|t| t["name"] == "list_suspect_links"));
    assert!(hyb_tools
        .iter()
        .any(|t| t["name"] == "baseline_suspect_links"));
    assert!(hyb_tools
        .iter()
        .any(|t| t["name"] == "acknowledge_suspect_link"));
    assert!(hyb_tools.iter().any(|t| t["name"] == "check_requirements"));
    assert!(hyb_tools
        .iter()
        .any(|t| t["name"] == "assign_requirement_ids"));
    assert!(hyb_tools
        .iter()
        .any(|t| t["name"] == "formalize_requirement"));
    assert!(hyb_tools.iter().any(|t| t["name"] == "export_arxml"));
    assert!(hyb_tools
        .iter()
        .any(|t| t["name"] == "sim_execute_behavior"));
    assert!(hyb_tools.iter().any(|t| t["name"] == "sim_run_fmu"));
    assert!(hyb_tools.iter().any(|t| t["name"] == "sim_run_trade_study"));
    assert!(hyb_tools.iter().any(|t| t["name"] == "sim_run_monte_carlo"));
    assert!(hyb_tools.iter().any(|t| t["name"] == "sim_eval_solver"));

    for (req_id, tool_name, tool_args) in [
        (6, "generate_fmea", json!({ "format": "csv" })),
        (7, "generate_fta", json!({ "format": "mermaid" })),
        (8, "generate_tara", json!({ "format": "csv" })),
        (9, "generate_attack_paths", json!({ "format": "svg" })),
        (10, "check_iso21434", json!({ "format": "markdown" })),
        (11, "list_variations", json!({ "format": "json" })),
        (12, "solve_configuration", json!({ "selections": {} })),
        (
            13,
            "materialize_variant",
            json!({ "name": "cfgTest", "selections": {} }),
        ),
        (14, "list_suspect_links", json!({ "format": "csv" })),
        (
            15,
            "baseline_suspect_links",
            json!({ "actor": "ci-test", "dry_run": true }),
        ),
        (
            16,
            "acknowledge_suspect_link",
            json!({ "all": true, "dry_run": true }),
        ),
        (17, "check_requirements", json!({ "format": "markdown" })),
        (
            18,
            "assign_requirement_ids",
            json!({ "fix_duplicates": true, "dry_run": true }),
        ),
        (
            19,
            "formalize_requirement",
            json!({ "requirement": "PowerBudgetReq" }),
        ),
        (
            20,
            "export_arxml",
            json!({ "platform": "classic", "version": "R23-11" }),
        ),
        (21, "sim_execute_behavior", json!({ "steps": 3 })),
        (22, "sim_run_fmu", json!({})),
        (23, "sim_run_trade_study", json!({ "format": "markdown" })),
        (
            24,
            "sim_run_monte_carlo",
            json!({ "samples": 50, "lhs": true }),
        ),
        (25, "sim_eval_solver", json!({ "probe_only": true })),
    ] {
        let resp = handle_jsonrpc(
            &state_hybrid,
            json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "method": "tools/call",
                "params": { "name": tool_name, "arguments": tool_args }
            }),
        )
        .await
        .unwrap();
        assert!(
            resp["result"]["isError"] != json!(true),
            "{tool_name} failed: {resp:?}"
        );
    }
}

#[tokio::test]
async fn ci_checks_sarif_and_sqlite_backend_work_end_to_end() {
    let mut files = rover_files();
    // Lower battery power below requirement threshold to trigger a real Violated verdict
    files.insert(
        "power.sysml".into(),
        files["power.sysml"].replace("12.0", "8.0"),
    );

    let session = WorkspaceSession::from_in_memory(files);
    let policy = LocalPolicy::default();

    let lint = lint_report(&session.files, &session.graph, &policy, false);
    assert!(lint.passed);

    let verify = verify_report(&session.files, &session.graph, &policy, false);
    assert!(!verify.passed, "violated requirement must fail verify");
    assert!(verify.violated >= 1);

    let trace = traceability_report(&session.graph, &policy, None, Some(0.0), None);
    let sarif = to_sarif(Some(&lint), Some(&verify), Some(&trace));
    assert_eq!(sarif["version"], "2.1.0");
    assert!(sarif["runs"][0]["results"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["ruleId"] == "SYSSUR-VERIFY"));

    let imp =
        impact_analysis(&session.graph, &policy, "BatteryPack", 3).expect("impact on BatteryPack");
    assert!(!imp.downstream.is_empty());

    // SQLite backend round-trip
    let dir = temp_workspace_dir("sqlite");
    let db_path = dir.join("cli_test.db");
    let db_url = format!("sqlite://{}", db_path.display());

    let mut init_files = BTreeMap::new();
    init_files.insert(
        "main.sysml".into(),
        "package SqlPkg { part def Alpha; }\n".into(),
    );
    let mut mem_sess = WorkspaceSession::load(
        WorkspaceSource::Sqlite {
            db_url: db_url.clone(),
            project_id: "proj1".into(),
        },
        BTreeMap::new(),
    )
    .await
    .unwrap();
    mem_sess
        .commit_files(init_files, &["main.sysml".into()])
        .await
        .expect("seed sqlite project");

    let reloaded = WorkspaceSession::load(
        WorkspaceSource::Sqlite {
            db_url,
            project_id: "proj1".into(),
        },
        BTreeMap::new(),
    )
    .await
    .expect("reload sqlite project");
    assert!(reloaded
        .graph
        .part_defs
        .keys()
        .any(|k| k.short_name() == "Alpha"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn code_mode_export_diagram_supports_all_formats_and_enforces_policy() {
    let api_doc = search_api(Some("export_diagram"));
    assert!(
        api_doc["methods"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["signature"]
                .as_str()
                .is_some_and(|s| s.contains("export_diagram"))),
        "search_api must document syssur.export_diagram: {api_doc}"
    );

    let limits = CodeModeLimits::default();
    let policy = Arc::new(LocalPolicy::default());
    let mut sess = WorkspaceSession::from_in_memory(rover_files());

    let res = execute_script(
        &mut sess,
        policy,
        r#"
        let svg = syssur.export_diagram("svg");
        let mmd = syssur.export_diagram("mermaid", #{ direction: "lr" });
        let puml = syssur.export_diagram("plantuml");
        let png = syssur.export_diagram("png", #{ theme: "dark", scale: 1.5 });
        #{ svg: svg, mmd: mmd, puml: puml, png: png }
        "#,
        false,
        false,
        &limits,
    )
    .await
    .expect("code mode export_diagram script succeeds");

    let svg = res.value["svg"].as_str().unwrap();
    assert!(svg.contains("<svg ") && svg.contains("</svg>"));

    let mmd = res.value["mmd"].as_str().unwrap();
    assert!(mmd.starts_with("flowchart LR\n"), "got:\n{mmd}");

    let puml = res.value["puml"].as_str().unwrap();
    assert!(puml.starts_with("@startuml\n") && puml.trim_end().ends_with("@enduml"));

    let png = &res.value["png"];
    assert_eq!(png["format"], "png");
    assert!(png["byte_len"].as_u64().unwrap() > 100);
    assert!(png["base64"].as_str().unwrap().starts_with("iVBORw0KGgo"));

    // RBAC BlackBox & Deny enforcement on diagram export
    let mut bb_files = BTreeMap::new();
    bb_files.insert(
        "secret.sysml".into(),
        r#"package SecretPkg {
    port def CtrlPort;
    part def HiddenDrive {
        in port ctrl : CtrlPort;
        part internalGearbox;
        attribute secretRatio = 42;
    }
}
"#
        .into(),
    );
    bb_files.insert(
        "restricted.sysml".into(),
        r#"package TopSecretPkg {
    part def ClassifiedModule;
}
"#
        .into(),
    );

    let mut bb_sess = WorkspaceSession::from_in_memory(bb_files);
    let bb_policy = Arc::new(
        LocalPolicy::new(Role::Editor, PackageVisibility::WhiteBox)
            .with_package_rule("SecretPkg", PackageVisibility::BlackBox)
            .with_package_rule("TopSecretPkg", PackageVisibility::Deny),
    );

    let bb_out = execute_script(
        &mut bb_sess,
        bb_policy.clone(),
        r#"syssur.export_diagram("plantuml", #{ view: "SecretPkg" })"#,
        false,
        false,
        &limits,
    )
    .await
    .expect("black-box diagram export succeeds");
    let bb_puml = bb_out.value.as_str().unwrap();
    assert!(bb_puml.contains("HiddenDrive"), "got:\n{bb_puml}");
    assert!(
        !bb_puml.contains("secretRatio"),
        "black-box leaked secretRatio:\n{bb_puml}"
    );
    assert!(
        !bb_puml.contains("internalGearbox"),
        "black-box leaked internalGearbox:\n{bb_puml}"
    );

    let deny_err = execute_script(
        &mut bb_sess,
        bb_policy,
        r#"syssur.export_diagram("plantuml", #{ view: "TopSecretPkg" })"#,
        false,
        false,
        &limits,
    )
    .await
    .expect_err("denied package diagram export must fail");
    assert!(deny_err.contains("not found"), "unexpected err: {deny_err}");
}

#[tokio::test]
async fn lint_report_and_sarif_preserve_sysmlv2_lint_rule_ids() {
    let mut files = BTreeMap::new();
    files.insert(
        "style.sysml".into(),
        "package badPkg {\n    import ScalarValues::*;\n    part def bad_part;\n}\n".into(),
    );
    let session = WorkspaceSession::from_in_memory(files);
    let policy = LocalPolicy::default();

    let lint = lint_report(&session.files, &session.graph, &policy, false);
    assert!(
        lint.diagnostics
            .iter()
            .any(|d| d.is_lint && d.rule.is_some()),
        "expected sysmlv2-lint entries with rule ids: {:?}",
        lint.diagnostics
    );

    let sarif = to_sarif(Some(&lint), None, None);
    let results = sarif["runs"][0]["results"].as_array().unwrap();
    assert!(
        results.iter().any(|r| r["ruleId"]
            .as_str()
            .is_some_and(|id| id.starts_with("SYSSUR-LINT/"))),
        "expected SARIF ruleId with lint rule suffix: {results:?}"
    );
}

#[tokio::test]
async fn code_mode_exports_rdf_turtle_and_json_ld() {
    let mut session = WorkspaceSession::from_in_memory(rover_files());
    let policy = Arc::new(LocalPolicy::default());
    let limits = CodeModeLimits::default();

    let ttl_out = execute_script(
        &mut session,
        policy.clone(),
        r#"syssur.export_interchange("rdf-turtle")"#,
        false,
        false,
        &limits,
    )
    .await
    .expect("rdf-turtle export via code mode");
    let ttl = ttl_out.value.as_str().unwrap();
    assert!(ttl.contains("@prefix sysml:"));
    assert!(ttl.contains("oslc_rm:Requirement"));

    let ld_out = execute_script(
        &mut session,
        policy,
        r#"syssur.export_interchange("json-ld")"#,
        false,
        false,
        &limits,
    )
    .await
    .expect("json-ld export via code mode");
    let ld_json: serde_json::Value =
        serde_json::from_str(ld_out.value.as_str().unwrap()).expect("valid JSON-LD");
    assert!(ld_json["@graph"].as_array().is_some_and(|a| !a.is_empty()));
}

#[tokio::test]
async fn cli_resolves_pinned_cross_repo_git_deps_and_synced_forge_policy() {
    let root = std::env::temp_dir().join(format!("syssur_cli_git_dep_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let lib_repo = root.join("remote-power");
    let app_ws = root.join("app-ws");
    std::fs::create_dir_all(&lib_repo).unwrap();
    std::fs::create_dir_all(&app_ws).unwrap();

    for args in [
        vec!["init"],
        vec!["config", "user.name", "Test"],
        vec!["config", "user.email", "test@syssur.local"],
    ] {
        assert!(tokio::process::Command::new("git")
            .args(&args)
            .current_dir(&lib_repo)
            .status()
            .await
            .unwrap()
            .success());
    }
    std::fs::write(
        lib_repo.join("power_pack.sysml"),
        "package RemotePower {\n    part def HighVoltagePack;\n}\n",
    )
    .unwrap();
    for args in [
        vec!["add", "-A"],
        vec!["commit", "-m", "pin v1"],
        vec!["tag", "v1.0.0"],
    ] {
        assert!(tokio::process::Command::new("git")
            .args(&args)
            .current_dir(&lib_repo)
            .status()
            .await
            .unwrap()
            .success());
    }

    std::fs::write(
        app_ws.join("vehicle.sysml"),
        format!(
            "@GitDependency {{\n    name = \"remote-power\";\n    repo = \"file://{}\";\n    rev = \"v1.0.0\";\n}}\n            package AppVehicle {{\n    private import RemotePower::*;\n    part def EV {{\n        part battery : HighVoltagePack;\n    }}\n}}\n",
            lib_repo.display()
        ),
    )
    .unwrap();

    let args = syssur_cli::WorkspaceCliArgs {
        workspace: Some(app_ws.clone()),
        deps_cache: Some(root.join("cache")),
        offline_deps: false,
        db: None,
        project: None,
        server_ws: None,
        role: None,
        policy: None,
        allow_pkgs: Vec::new(),
        black_box_pkgs: Vec::new(),
        deny_pkgs: Vec::new(),
    };
    let (session, policy, report) = args.open_session_with_deps().await.unwrap();
    let report = report.expect("dependency report populated");
    assert_eq!(report.dependencies.len(), 1);
    let lint = lint_report(&session.files, &session.graph, &*policy, true);
    assert_eq!(lint.error_count, 0, "lint errors: {:?}", lint.diagnostics);
    assert_eq!(
        lint.warning_count, 0,
        "lint warnings: {:?}",
        lint.diagnostics
    );

    // Verify SyncedPolicySpec JSON loads cleanly into LocalPolicy::from_cli
    let synced = syssur_store::forge::SyncedPolicySpec {
        role: syssur_store::forge::ForgeRole::Verifier,
        default_visibility: syssur_store::forge::ForgeVisibility::WhiteBox,
        packages: BTreeMap::from([(
            "RemotePower".to_string(),
            syssur_store::forge::ForgeVisibility::BlackBox,
        )]),
    };
    let policy_path = root.join("synced-policy.json");
    std::fs::write(&policy_path, serde_json::to_string_pretty(&synced).unwrap()).unwrap();
    let loaded_policy = LocalPolicy::from_cli(None, Some(&policy_path), &[], &[], &[])
        .expect("parse synced policy");
    assert_eq!(loaded_policy.role(), Role::Verifier);
    assert_eq!(
        loaded_policy.package_visibility("RemotePower"),
        PackageVisibility::BlackBox
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn alm_cli_reqif_roundtrip_and_codebeamer_sync_work_end_to_end() {
    use axum::routing::{get, post};
    use axum::{Json, Router};
    use syssur_cli::alm::{
        run_alm_command, AlmSubcommand, CliAlmDirection, CliAlmFormat, CliAlmItemKind,
        CliConflictPolicy,
    };

    let root = std::env::temp_dir().join("syssur_cli_alm_e2e");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("reqs.sysml"),
        r#"package Requirements {
    private import ScalarValues::*;
    requirement <'R-1'> MassLimit {
        doc /* Vehicle mass under 1800 kg. */
        attribute massKg : Real;
        require constraint { massKg <= 1800.0 }
    }
    constraint def SpeedCheck {
        attribute v : Real;
        v <= 30.0
    }
}
"#,
    )
    .unwrap();

    // 1. Export ReqIFZ and re-import into a second workspace
    let reqif_out = root.join("export.reqifz");
    let exp = run_alm_command(
        &root,
        AlmSubcommand::ReqifExport {
            out: reqif_out.clone(),
            package: Some("Requirements".into()),
            format: CliAlmFormat::Human,
        },
    )
    .unwrap();
    assert!(exp.output_text.contains("Exported 2"));
    assert!(reqif_out.exists());

    let ws2 = root.join("ws2");
    std::fs::create_dir_all(&ws2).unwrap();
    let imp = run_alm_command(
        &ws2,
        AlmSubcommand::ReqifImport {
            file: reqif_out,
            target_file: "imported.sysml".into(),
            package: "ImportedReqs".into(),
            item_kind: CliAlmItemKind::Requirement,
            apply: true,
            format: CliAlmFormat::Human,
        },
    )
    .unwrap();
    assert!(imp.output_text.contains("Imported 1"));
    let imported_src = std::fs::read_to_string(ws2.join("imported.sysml")).unwrap();
    assert!(imported_src.contains("MassLimit"));
    assert!(imported_src.contains("massKg <= 1800.0"));

    // 2. Mock Codebeamer server + alm diff / sync --apply
    let cb_app = Router::new()
        .route(
            "/v3/projects/9",
            get(|| async { Json(serde_json::json!({ "id": 9, "name": "CB" })) }),
        )
        .route(
            "/v3/items/query",
            post(|| async {
                Json(serde_json::json!({
                    "total": 1,
                    "items": [{
                        "id": 55,
                        "name": "RangeGoal",
                        "description": "Min range 400 km.",
                        "version": 1,
                        "tracker": { "id": 22 }
                    }]
                }))
            }),
        )
        .route(
            "/v3/trackers/22/items",
            post(|Json(mut body): Json<serde_json::Value>| async move {
                body["id"] = serde_json::json!(56);
                body["version"] = serde_json::json!(1);
                body["tracker"] = serde_json::json!({ "id": 22 });
                Json(body)
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let srv = tokio::spawn(async move {
        let _ = axum::serve(listener, cb_app).await;
    });

    let alm_cfg = syssur_alm::AlmWorkspaceConfig {
        connections: vec![syssur_alm::AlmConnectionProfile {
            name: "cb".into(),
            provider: syssur_alm::AlmProviderKind::Codebeamer,
            base_url: format!("http://{addr}"),
            project_id: Some("9".into()),
            auth: syssur_alm::AlmAuthConfig::None,
            trackers: vec![syssur_alm::TrackerMapping {
                tracker_id: "22".into(),
                tracker_name: "Reqs".into(),
                item_kind: syssur_alm::AlmItemKind::Requirement,
                target_file: "reqs.sysml".into(),
                target_package: "Requirements".into(),
                ..Default::default()
            }],
            reqif_path: None,
            oslc_catalog_url: None,
            automation: None,
        }],
    };
    alm_cfg.save_to_workspace(&root).unwrap();

    let diff_res = tokio::task::spawn_blocking({
        let root_c = root.clone();
        move || {
            run_alm_command(
                &root_c,
                AlmSubcommand::Diff {
                    connection: Some("cb".into()),
                    direction: CliAlmDirection::Bidirectional,
                    fail_on_drift: true,
                    format: CliAlmFormat::Human,
                },
            )
            .unwrap()
        }
    })
    .await
    .unwrap();
    assert!(diff_res.has_drift);
    assert!(diff_res.output_text.contains("RangeGoal"));

    let sync_res = tokio::task::spawn_blocking({
        let root_c = root.clone();
        move || {
            run_alm_command(
                &root_c,
                AlmSubcommand::Sync {
                    connection: Some("cb".into()),
                    on_conflict: CliConflictPolicy::Skip,
                    apply: true,
                    format: CliAlmFormat::Human,
                },
            )
            .unwrap()
        }
    })
    .await
    .unwrap();
    assert!(sync_res.output_text.contains("pulled_new=1"));
    assert!(sync_res.output_text.contains("pushed_new=1"));
    let updated_reqs = std::fs::read_to_string(root.join("reqs.sysml")).unwrap();
    assert!(updated_reqs.contains("RangeGoal"));
    assert!(updated_reqs.contains("id = \"56\""));

    srv.abort();
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn mcp_alm_tools_diff_sync_reqif_and_rbac_work() {
    use axum::{routing::get, routing::post, Json, Router};
    use std::sync::Arc;
    use syssur_cli::code_mode::CodeModeLimits;
    use syssur_cli::mcp::{handle_jsonrpc, McpMode, McpServerState};
    use syssur_cli::policy::{LocalPolicy, PackageVisibility, Role};
    use syssur_cli::workspace::{WorkspaceSession, WorkspaceSource};

    let root = std::env::temp_dir().join(format!("syssur_mcp_alm_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let initial_sysml = concat!(
        "package Requirements {\n",
        "    requirement <'SYS-1'> TorqueReq {\n",
        "        doc /* Deliver at least 120 Nm peak torque. */\n",
        "        require constraint { peakTorqueNm >= 120.0; }\n",
        "    }\n",
        "}\n",
    );
    std::fs::write(root.join("reqs.sysml"), initial_sysml).unwrap();

    let cb_app = Router::new()
        .route(
            "/v3/projects/9",
            get(|| async { Json(serde_json::json!({ "id": 9, "name": "EV" })) }),
        )
        .route(
            "/v3/items/query",
            post(|| async {
                Json(serde_json::json!({
                    "total": 1,
                    "items": [{
                        "id": 88,
                        "name": "ChargingTempReq",
                        "description": "Battery cell temp under 55 C.",
                        "version": 1,
                        "tracker": { "id": 22 }
                    }]
                }))
            }),
        )
        .route(
            "/v3/trackers/22/items",
            post(|Json(mut body): Json<serde_json::Value>| async move {
                body["id"] = serde_json::json!(89);
                body["version"] = serde_json::json!(1);
                body["tracker"] = serde_json::json!({ "id": 22 });
                Json(body)
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let srv = tokio::spawn(async move {
        let _ = axum::serve(listener, cb_app).await;
    });

    let alm_cfg = syssur_alm::AlmWorkspaceConfig {
        connections: vec![syssur_alm::AlmConnectionProfile {
            name: "cb".into(),
            provider: syssur_alm::AlmProviderKind::Codebeamer,
            base_url: format!("http://{addr}"),
            project_id: Some("9".into()),
            auth: syssur_alm::AlmAuthConfig::None,
            trackers: vec![syssur_alm::TrackerMapping {
                tracker_id: "22".into(),
                tracker_name: "Reqs".into(),
                item_kind: syssur_alm::AlmItemKind::Requirement,
                target_file: "reqs.sysml".into(),
                target_package: "Requirements".into(),
                ..Default::default()
            }],
            reqif_path: None,
            oslc_catalog_url: None,
            automation: None,
        }],
    };
    alm_cfg.save_to_workspace(&root).unwrap();

    // 1. Viewer policy can call tools/list, reqif_export, and alm_diff, but is denied alm_sync & reqif_import writes
    let viewer_session = WorkspaceSession::load(
        WorkspaceSource::DiskDir(root.clone()),
        std::collections::BTreeMap::new(),
    )
    .await
    .unwrap();
    let viewer_state = Arc::new(McpServerState::new(
        viewer_session,
        Arc::new(LocalPolicy {
            role: Role::Viewer,
            default_visibility: PackageVisibility::WhiteBox,
            package_rules: std::collections::BTreeMap::new(),
        }),
        McpMode::Hybrid,
        CodeModeLimits::default(),
    ));

    let list_resp = handle_jsonrpc(
        &viewer_state,
        serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
    )
    .await
    .unwrap();
    let tool_names: Vec<&str> = list_resp["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert!(tool_names.contains(&"alm_diff"));
    assert!(tool_names.contains(&"alm_sync"));
    assert!(tool_names.contains(&"reqif_import"));
    assert!(tool_names.contains(&"reqif_export"));

    let export_resp = handle_jsonrpc(
        &viewer_state,
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "reqif_export", "arguments": { "format": "reqif" } }
        }),
    )
    .await
    .unwrap();
    assert_eq!(export_resp["result"]["isError"], false);
    let export_payload: serde_json::Value = serde_json::from_str(
        export_resp["result"]["content"][0]["text"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    let exported_xml = export_payload["content_xml"].as_str().unwrap().to_string();
    assert!(exported_xml.contains("TorqueReq"));

    let diff_resp = handle_jsonrpc(
        &viewer_state,
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": { "name": "alm_diff", "arguments": { "connection": "cb" } }
        }),
    )
    .await
    .unwrap();
    assert_eq!(diff_resp["result"]["isError"], false);
    let diff_payload: serde_json::Value =
        serde_json::from_str(diff_resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(diff_payload["has_drift"], true);

    let denied_sync = handle_jsonrpc(
        &viewer_state,
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": { "name": "alm_sync", "arguments": { "connection": "cb", "dry_run": false } }
        }),
    )
    .await
    .unwrap();
    assert_eq!(denied_sync["result"]["isError"], true);
    assert!(denied_sync["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("Permission denied"));

    // 2. Editor policy can reqif_import and alm_sync with persistence to disk
    let editor_session = WorkspaceSession::load(
        WorkspaceSource::DiskDir(root.clone()),
        std::collections::BTreeMap::new(),
    )
    .await
    .unwrap();
    let editor_state = Arc::new(McpServerState::new(
        editor_session,
        Arc::new(LocalPolicy {
            role: Role::Editor,
            default_visibility: PackageVisibility::WhiteBox,
            package_rules: std::collections::BTreeMap::new(),
        }),
        McpMode::Hybrid,
        CodeModeLimits::default(),
    ));

    let sync_resp = handle_jsonrpc(
        &editor_state,
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": { "name": "alm_sync", "arguments": { "connection": "cb", "dry_run": false } }
        }),
    )
    .await
    .unwrap();
    assert_eq!(sync_resp["result"]["isError"], false);
    let disk_after_sync = std::fs::read_to_string(root.join("reqs.sysml")).unwrap();
    assert!(disk_after_sync.contains("ChargingTempReq"));

    let import_resp = handle_jsonrpc(
        &editor_state,
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/call",
            "params": {
                "name": "reqif_import",
                "arguments": {
                    "content_xml": exported_xml.replace("TorqueReq", "ImportedCopyReq"),
                    "target_file": "imported.sysml",
                    "target_package": "ImportedReqs",
                    "dry_run": false
                }
            }
        }),
    )
    .await
    .unwrap();
    assert_eq!(import_resp["result"]["isError"], false);
    let disk_imported = std::fs::read_to_string(root.join("imported.sysml")).unwrap();
    assert!(disk_imported.contains("ImportedCopyReq"));

    srv.abort();
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn migrate_cli_and_mcp_tool_enforce_policy_and_persist() {
    let root = temp_workspace_dir("migrate_mcp");
    let existing_file = root.join("structure.sysml");
    std::fs::write(
        &existing_file,
        "package Structure {\n    part def ExistingChassis;\n}\n",
    )
    .unwrap();

    let xmi = r#"<?xml version="1.0" encoding="UTF-8"?>
<xmi:XMI xmlns:xmi="http://www.omg.org/spec/XMI/20131001"
         xmlns:uml="http://www.omg.org/spec/UML/20161101"
         xmlns:sysml="http://www.omg.org/spec/SysML/20181001/SysML">
  <uml:Model xmi:id="m1" name="Imported">
    <packagedElement xmi:type="uml:Package" xmi:id="p1" name="Structure">
      <packagedElement xmi:type="uml:Class" xmi:id="b1" name="BatteryPack"/>
    </packagedElement>
  </uml:Model>
  <sysml:Block xmi:id="sb1" base_Class="b1"/>
</xmi:XMI>"#;

    let xmi_path = root.join("input.xmi");
    let out_dir = root.join("cli_out");
    let rep_path = root.join("report.md");
    std::fs::write(&xmi_path, xmi).unwrap();

    // 1. CLI run_migrate_command writes .sysml + Markdown report
    let code = syssur_cli::migrate::run_migrate_command(&syssur_cli::migrate::MigrateCommandArgs {
        input: xmi_path.clone(),
        notation: None,
        out: Some(out_dir.clone()),
        mode: syssur_cli::migrate::CliMigrateMode::New,
        collision: syssur_cli::migrate::CliCollisionStrategy::Rename,
        dialect: syssur_cli::migrate::CliSourceDialect::Auto,
        single_file: false,
        trace_ids: true,
        strict: true,
        no_validate: false,
        include_tool_profiles: false,
        no_diagrams: false,
        no_layouts: false,
        report: Some(rep_path.clone()),
        format: syssur_cli::migrate::CliMigrateFormat::Json,
    })
    .expect("cli migrate");
    assert_eq!(code, std::process::ExitCode::SUCCESS);
    assert!(out_dir.join("structure.sysml").exists());
    assert!(std::fs::read_to_string(&rep_path)
        .unwrap()
        .contains("# SysML v1 -> v2 Migration Report"));

    // 1b. Papyrus .uml automatically discovers sibling .notation on disk and emits views.sysml
    let pap_uml = root.join("papyrus_model.uml");
    let pap_not = root.join("papyrus_model.notation");
    let pap_out = root.join("pap_out");
    std::fs::write(
        &pap_uml,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<xmi:XMI xmlns:xmi="http://www.omg.org/spec/XMI/20131001"
         xmlns:uml="http://www.eclipse.org/uml2/5.0.0/UML"
         xmlns:Blocks="http://www.eclipse.org/papyrus/sysml/1.6/SysML/Blocks">
  <uml:Model xmi:id="_m" name="PapCli">
    <packagedElement xmi:type="uml:Class" xmi:id="_c1" name="UnitA"/>
  </uml:Model>
  <Blocks:Block xmi:id="_b1" base_Class="_c1"/>
</xmi:XMI>"#,
    )
    .unwrap();
    std::fs::write(
        &pap_not,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<xmi:XMI xmlns:xmi="http://www.omg.org/XMI" xmlns:notation="http://www.eclipse.org/gmf/runtime/1.0.3/notation">
  <notation:Diagram xmi:id="_d" type="BlockDefinition" name="MainBDD">
    <element href="papyrus_model.uml#_m"/>
    <children xmi:id="_v1" type="Class_Shape">
      <element href="papyrus_model.uml#_c1"/>
      <layoutConstraint x="40" y="60" width="160" height="70"/>
    </children>
  </notation:Diagram>
</xmi:XMI>"#,
    )
    .unwrap();
    let pap_code =
        syssur_cli::migrate::run_migrate_command(&syssur_cli::migrate::MigrateCommandArgs {
            input: pap_uml,
            notation: None,
            out: Some(pap_out.clone()),
            mode: syssur_cli::migrate::CliMigrateMode::New,
            collision: syssur_cli::migrate::CliCollisionStrategy::Rename,
            dialect: syssur_cli::migrate::CliSourceDialect::Auto,
            single_file: false,
            trace_ids: false,
            strict: false,
            no_validate: false,
            include_tool_profiles: false,
            no_diagrams: false,
            no_layouts: false,
            report: None,
            format: syssur_cli::migrate::CliMigrateFormat::Human,
        })
        .expect("papyrus auto-sibling migrate");
    assert_eq!(pap_code, std::process::ExitCode::SUCCESS);
    let pap_views = std::fs::read_to_string(pap_out.join("views.sysml")).expect("views.sysml");
    assert!(pap_views.contains("view MainBDD : GeneralView"));
    assert!(pap_views.contains("@DiagramLayout { data = \"v2;"));

    let strict_pap_code =
        syssur_cli::migrate::run_migrate_command(&syssur_cli::migrate::MigrateCommandArgs {
            input: root.join("papyrus_model.uml"),
            notation: None,
            out: Some(root.join("pap_strict_out")),
            mode: syssur_cli::migrate::CliMigrateMode::New,
            collision: syssur_cli::migrate::CliCollisionStrategy::Rename,
            dialect: syssur_cli::migrate::CliSourceDialect::Auto,
            single_file: false,
            trace_ids: false,
            strict: true,
            no_validate: false,
            include_tool_profiles: false,
            no_diagrams: false,
            no_layouts: false,
            report: None,
            format: syssur_cli::migrate::CliMigrateFormat::Human,
        })
        .expect("strict papyrus auto-sibling migrate");
    assert_eq!(strict_pap_code, std::process::ExitCode::from(1));

    // 2. MCP Viewer policy denies non-dry-run migrate_sysml_v1
    let viewer_session =
        WorkspaceSession::load(WorkspaceSource::DiskDir(root.clone()), BTreeMap::new())
            .await
            .unwrap();
    let viewer_state = Arc::new(McpServerState::new(
        viewer_session,
        Arc::new(LocalPolicy {
            role: Role::Viewer,
            default_visibility: PackageVisibility::WhiteBox,
            package_rules: BTreeMap::new(),
        }),
        McpMode::Hybrid,
        CodeModeLimits::default(),
    ));
    let denied = handle_jsonrpc(
        &viewer_state,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "migrate_sysml_v1",
                "arguments": {
                    "content_xml": xmi,
                    "mode": "extend",
                    "dry_run": false
                }
            }
        }),
    )
    .await
    .unwrap();
    assert_eq!(denied["result"]["isError"], true);

    // 3. MCP Editor policy commits with Rename collision resolution
    let editor_session =
        WorkspaceSession::load(WorkspaceSource::DiskDir(root.clone()), BTreeMap::new())
            .await
            .unwrap();
    let editor_state = Arc::new(McpServerState::new(
        editor_session,
        Arc::new(LocalPolicy {
            role: Role::Editor,
            default_visibility: PackageVisibility::WhiteBox,
            package_rules: BTreeMap::new(),
        }),
        McpMode::Hybrid,
        CodeModeLimits::default(),
    ));
    let ok = handle_jsonrpc(
        &editor_state,
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "migrate_sysml_v1",
                "arguments": {
                    "content_xml": xmi,
                    "mode": "extend",
                    "collision": "rename",
                    "dry_run": false
                }
            }
        }),
    )
    .await
    .unwrap();
    assert_eq!(ok["result"]["isError"], false);
    assert!(root.join("structure_2.sysml").exists());
    let renamed_src = std::fs::read_to_string(root.join("structure_2.sysml")).unwrap();
    assert!(renamed_src.contains("package Structure_2"));
    assert!(renamed_src.contains("part def BatteryPack"));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn cli_export_arxml_classic_adaptive_and_split_by_ecu() {
    let root = temp_workspace_dir("arxml_cli");
    let sysml = r#"
package CliAutosarTest {
    private import ScalarValues::*;
    private import AutomotiveAutosar::AUTOSAR::*;

    part def MechanicalBracket {
        attribute weightKg : Real = 1.2;
    }

    port def SpeedSignalPort {
        @SenderReceiver {
            interfaceName = "If_VehicleSpeed";
        }
        out item speedKph : Real;
    }

    part def SpeedSensorSwc {
        @SwComponent {
            componentKind = "SensorActuator";
            shortName = "Swc_SpeedSensor";
            periodMs = 10.0;
        }
        port speedOut : SpeedSignalPort;
    }

    part def CruiseCtrlSwc {
        @SwComponent {
            componentKind = "Application";
            shortName = "Swc_CruiseCtrl";
            periodMs = 20.0;
        }
        port speedIn : ~SpeedSignalPort;
    }

    part def AdasEcu {
        @Ecu {
            ecuName = "Ecu_Adas";
            platform = "Classic";
            busType = "CAN-FD";
            asilLevel = "ASIL B";
        }
        part sensor : SpeedSensorSwc;
        part ctrl : CruiseCtrlSwc;
        connect sensor.speedOut to ctrl.speedIn;
    }
}
"#;
    std::fs::write(root.join("autosar.sysml"), sysml).unwrap();

    let single_out = root.join("system.arxml");
    let out1 = std::process::Command::new(env!("CARGO_BIN_EXE_syssur"))
        .args([
            "--workspace",
            root.to_str().unwrap(),
            "export",
            "arxml",
            "--platform",
            "classic",
            "--autosar-version",
            "r24-11",
            "--out",
            single_out.to_str().unwrap(),
        ])
        .output()
        .expect("run syssur export arxml classic");
    assert!(
        out1.status.success(),
        "classic export failed: {}",
        String::from_utf8_lossy(&out1.stderr)
    );
    let classic_xml = std::fs::read_to_string(&single_out).unwrap();
    assert!(classic_xml.contains("ECU-INSTANCE"));
    assert!(classic_xml.contains("Ecu_Adas"));
    assert!(classic_xml.contains("ASSEMBLY-SW-CONNECTOR"));
    assert!(!classic_xml.contains("MechanicalBracket"));

    let split_dir = root.join("split_out");
    let out2 = std::process::Command::new(env!("CARGO_BIN_EXE_syssur"))
        .args([
            "--workspace",
            root.to_str().unwrap(),
            "export",
            "arxml",
            "--split-by-ecu",
            "--out",
            split_dir.to_str().unwrap(),
        ])
        .output()
        .expect("run syssur export arxml split-by-ecu");
    assert!(
        out2.status.success(),
        "split-by-ecu export failed: {}",
        String::from_utf8_lossy(&out2.stderr)
    );
    assert!(split_dir.join("Interfaces_DataTypes.arxml").exists());
    assert!(split_dir.join("Components.arxml").exists());
    assert!(split_dir.join("Ecu_Adas.arxml").exists());

    let adaptive_out = root.join("adaptive.arxml");
    let out3 = std::process::Command::new(env!("CARGO_BIN_EXE_syssur"))
        .args([
            "--workspace",
            root.to_str().unwrap(),
            "export",
            "--format",
            "arxml",
            "--platform",
            "adaptive",
            "--out",
            adaptive_out.to_str().unwrap(),
        ])
        .output()
        .expect("run syssur export --format arxml adaptive");
    assert!(
        out3.status.success(),
        "adaptive export failed: {}",
        String::from_utf8_lossy(&out3.stderr)
    );
    let ap_xml = std::fs::read_to_string(&adaptive_out).unwrap();
    assert!(ap_xml.contains("ADAPTIVE-APPLICATION-SW-COMPONENT-TYPE"));
    assert!(ap_xml.contains("MACHINE"));
    assert!(ap_xml.contains("EXECUTABLE"));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn cli_sim_behavior_fmu_trade_study_and_monte_carlo() {
    let root = temp_workspace_dir("sim_cli");
    let sysml = r#"
package CliSimPkg {
    private import ScalarValues::*;
    private import TradeStudies::*;

    part def BatteryPack {
        attribute batteryTempC : Real = 30.0;
        attribute massKg : Real = 400.0;
    }

    state def ThermalSm {
        state Normal;
        state Cooling;
        transition tCool first Normal accept overheat then Cooling;
    }

    requirement def MaxTempReq {
        require constraint { batteryTempC <= 50.0 }
    }
}
"#;
    std::fs::write(root.join("sim.sysml"), sysml).unwrap();

    // 1. syssur sim run --triggers overheat --format sysml
    let out1 = std::process::Command::new(env!("CARGO_BIN_EXE_syssur"))
        .args([
            "--workspace",
            root.to_str().unwrap(),
            "sim",
            "run",
            "--target",
            "ThermalSm",
            "--triggers",
            "overheat",
            "--steps",
            "2",
            "--format",
            "sysml",
        ])
        .output()
        .unwrap();
    assert!(
        out1.status.success(),
        "{}",
        String::from_utf8_lossy(&out1.stderr)
    );
    let s1 = String::from_utf8_lossy(&out1.stdout);
    assert!(s1.contains("occurrence simExecution"));
    assert!(s1.contains("Cooling"));

    // 2. syssur sim fmu (built-in EV Rhai SIL) -> CSV
    let csv_out = root.join("sil.csv");
    let out2 = std::process::Command::new(env!("CARGO_BIN_EXE_syssur"))
        .args([
            "--workspace",
            root.to_str().unwrap(),
            "sim",
            "fmu",
            "--out",
            csv_out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        out2.status.success(),
        "{}",
        String::from_utf8_lossy(&out2.stderr)
    );
    let csv_text = std::fs::read_to_string(&csv_out).unwrap();
    assert!(csv_text.contains("vehicleSpeedKph"));

    // 3. syssur sim monte-carlo
    let out3 = std::process::Command::new(env!("CARGO_BIN_EXE_syssur"))
        .args([
            "--workspace",
            root.to_str().unwrap(),
            "sim",
            "monte-carlo",
            "--samples",
            "60",
            "--format",
            "json",
        ])
        .output()
        .unwrap();
    assert!(
        out3.status.success(),
        "{}",
        String::from_utf8_lossy(&out3.stderr)
    );
    let s3 = String::from_utf8_lossy(&out3.stdout);
    assert!(s3.contains("overall_pass_rate_pct"));

    // 4. syssur sim trade-study
    let out4 = std::process::Command::new(env!("CARGO_BIN_EXE_syssur"))
        .args([
            "--workspace",
            root.to_str().unwrap(),
            "sim",
            "trade-study",
            "--format",
            "markdown",
        ])
        .output()
        .unwrap();
    assert!(
        out4.status.success(),
        "{}",
        String::from_utf8_lossy(&out4.stderr)
    );
    assert!(String::from_utf8_lossy(&out4.stdout).contains("Trade Study"));

    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn docgen_cli_and_mcp_generate_docx_and_korean_pdf_with_policy() {
    let root = temp_workspace_dir("docgen_cli_mcp");
    std::fs::write(
        root.join("model.sysml"),
        r#"package PublicPkg {
    private import ScalarValues::*;
    private import StandardViewDefinitions::*;
    part def Controller { attribute freqHz : Real = 100.0; }
    requirement def <'R1'> PerfReq { doc /* Controller shall run at 100 Hz. */ }
    requirement r1 : PerfReq;
    satisfy r1 by Controller;
    view ov : GeneralView { expose PublicPkg::**; }
}
package SecretPkg {
    part def ProprietaryAlgo;
}
"#,
    )
    .unwrap();

    // 1. CLI `syssur doc init-spec` + `syssur doc generate` (.docx & Korean .pdf)
    let spec_path = root.join("custom.syssur-doc.json");
    let docx_out = root.join("deliverables/sdd.docx");
    let pdf_out = root.join("deliverables/sdd_ko.pdf");

    let init_out = std::process::Command::new(env!("CARGO_BIN_EXE_syssur"))
        .args([
            "doc",
            "init-spec",
            "--preset",
            "sdd",
            "--locale",
            "fr",
            "-o",
            spec_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        init_out.status.success(),
        "{}",
        String::from_utf8_lossy(&init_out.stderr)
    );
    assert!(spec_path.is_file());

    let gen_docx = std::process::Command::new(env!("CARGO_BIN_EXE_syssur"))
        .args([
            "--workspace",
            root.to_str().unwrap(),
            "doc",
            "generate",
            "--spec",
            spec_path.to_str().unwrap(),
            "-o",
            docx_out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        gen_docx.status.success(),
        "{}",
        String::from_utf8_lossy(&gen_docx.stderr)
    );
    let docx_bytes = std::fs::read(&docx_out).unwrap();
    assert!(docx_bytes.starts_with(b"PK\x03\x04"));

    let gen_pdf = std::process::Command::new(env!("CARGO_BIN_EXE_syssur"))
        .args([
            "--workspace",
            root.to_str().unwrap(),
            "doc",
            "generate",
            "--preset",
            "srs",
            "--locale",
            "ko",
            "-o",
            pdf_out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        gen_pdf.status.success(),
        "{}",
        String::from_utf8_lossy(&gen_pdf.stderr)
    );
    let pdf_bytes = std::fs::read(&pdf_out).unwrap();
    assert!(pdf_bytes.starts_with(b"%PDF-1.4\n"));
    assert!(String::from_utf8_lossy(&pdf_bytes).contains("/Encoding /UniKS-UTF16-H"));

    // 2. MCP `generate_document` respects Deny visibility policy (SecretPkg excluded)
    let session = WorkspaceSession::load(WorkspaceSource::DiskDir(root.clone()), BTreeMap::new())
        .await
        .unwrap();
    let mut pkg_rules = BTreeMap::new();
    pkg_rules.insert("SecretPkg".to_string(), PackageVisibility::Deny);
    let state = Arc::new(McpServerState::new(
        session,
        Arc::new(LocalPolicy {
            role: Role::Viewer,
            default_visibility: PackageVisibility::WhiteBox,
            package_rules: pkg_rules,
        }),
        McpMode::Hybrid,
        CodeModeLimits::default(),
    ));
    let req = json!({
        "jsonrpc": "2.0",
        "id": 91,
        "method": "tools/call",
        "params": {
            "name": "generate_document",
            "arguments": {
                "format": "md",
                "preset": "full",
                "locale": "ja"
            }
        }
    });
    let resp = handle_jsonrpc(&state, req).await.unwrap();
    let txt = resp["result"]["content"][0]["text"].as_str().unwrap();
    assert!(txt.contains("Controller"));
    assert!(txt.contains("モデル総合ドキュメント"));
    assert!(
        !txt.contains("ProprietaryAlgo"),
        "Denied package leaked: {txt}"
    );

    let _ = std::fs::remove_dir_all(&root);
}
