use super::*;
use std::sync::Arc;
use std::time::Duration;
use syssur_model::{ElementId, RelationshipKind, Span};

#[test]
fn project_repo_dir_stays_below_the_root() {
    let root = Path::new("/srv/repos");
    assert_eq!(
        project_repo_dir(root, "rover-system").unwrap(),
        root.join("rover-system")
    );
    for escaping in [
        "",
        ".",
        "..",
        "../other",
        "a/../../b",
        "/etc",
        "a/.git",
        "a\\b",
    ] {
        assert!(project_repo_dir(root, escaping).is_err(), "{escaping:?}");
    }
}

#[test]
fn sqlite_and_postgres_migrations_end_at_the_latest_version() {
    let sqlite_versions: Vec<i32> = sqlite_migrations()
        .iter()
        .map(|(version, _)| *version)
        .collect();
    let postgres_versions: Vec<i32> = postgres_migrations()
        .iter()
        .map(|(version, _)| *version)
        .collect();

    assert_eq!(sqlite_versions, vec![1, 2, 3, 4]);
    assert_eq!(postgres_versions, sqlite_versions);
    assert_eq!(
        sqlite_versions.last().copied(),
        Some(postgres::SCHEMA_VERSION_LATEST)
    );
}

#[tokio::test]
async fn sqlite_api_records_upsert_list_load_and_delete() {
    let store = StoreBackend::connect("sqlite::memory:", 4).await.unwrap();
    let record_b = StoredApiRecord {
        project_id: "rover".into(),
        collection: "elements".into(),
        record_id: "b".into(),
        record_json: r#"{"@id":"b"}"#.into(),
    };
    let record_a = StoredApiRecord {
        project_id: "rover".into(),
        collection: "elements".into(),
        record_id: "a".into(),
        record_json: r#"{"@id":"a","version":1}"#.into(),
    };
    store.save_api_record(&record_b).await.unwrap();
    store.save_api_record(&record_a).await.unwrap();

    let updated_a = StoredApiRecord {
        record_json: r#"{"@id":"a","version":2}"#.into(),
        ..record_a
    };
    store.save_api_record(&updated_a).await.unwrap();
    store
        .save_api_record(&StoredApiRecord {
            project_id: "rover".into(),
            collection: "branches".into(),
            record_id: "main".into(),
            record_json: r#"{"name":"main"}"#.into(),
        })
        .await
        .unwrap();

    assert_eq!(
        store
            .load_api_record("rover", "elements", "a")
            .await
            .unwrap(),
        Some(updated_a.clone())
    );
    assert_eq!(
        store.list_api_records("rover", "elements").await.unwrap(),
        vec![updated_a, record_b]
    );
    assert_eq!(
        store.list_api_collections("rover").await.unwrap(),
        vec!["branches", "elements"]
    );

    store
        .delete_api_record("rover", "elements", "a")
        .await
        .unwrap();
    assert_eq!(
        store
            .load_api_record("rover", "elements", "a")
            .await
            .unwrap(),
        None
    );
}

#[tokio::test]
async fn sqlite_project_visibility_and_deletion_include_api_records() {
    let store = StoreBackend::connect("sqlite::memory:", 4).await.unwrap();
    store
        .save_api_record(&StoredApiRecord {
            project_id: "api-only".into(),
            collection: "projects".into(),
            record_id: "project-1".into(),
            record_json: r#"{"name":"API only"}"#.into(),
        })
        .await
        .unwrap();
    store
        .save_file_snapshot(&StoredFileSnapshot {
            project_id: "with-files".into(),
            file_path: "model.sysml".into(),
            content: "package Model {}".into(),
            crdt_snapshot: Vec::new(),
        })
        .await
        .unwrap();

    assert_eq!(
        store.list_projects().await.unwrap(),
        vec!["api-only", "with-files"]
    );

    store
        .delete_file_snapshot("with-files", "model.sysml")
        .await
        .unwrap();
    assert_eq!(store.list_projects().await.unwrap(), vec!["api-only"]);

    store
        .save_file_snapshot(&StoredFileSnapshot {
            project_id: "api-only".into(),
            file_path: "generated.sysml".into(),
            content: "package Generated {}".into(),
            crdt_snapshot: vec![1],
        })
        .await
        .unwrap();
    store
        .save_project_policy(&StoredProjectPolicy {
            project_id: "api-only".into(),
            policy_json: "{}".into(),
            updated_by: "test".into(),
            updated_at_unix: 1,
        })
        .await
        .unwrap();
    store
        .append_audit_log(&AuditLogEntry {
            id: 0,
            project_id: "api-only".into(),
            actor_subject: "test".into(),
            actor_name: "Test".into(),
            role: "admin".into(),
            action: "record.create".into(),
            target: "project-1".into(),
            outcome: "allowed".into(),
            detail: String::new(),
            created_at_unix: 1,
        })
        .await
        .unwrap();
    store
        .replace_trace_links(
            "api-only",
            &[TraceLink {
                kind: RelationshipKind::Satisfy,
                requirement: ElementId::new("Requirement"),
                target: "api-only.target".into(),
                is_asserted: false,
                is_negated: false,
                span: Span::new("generated.sysml", 0, 1),
            }],
        )
        .await
        .unwrap();

    store.delete_project("api-only").await.unwrap();
    assert!(store.list_projects().await.unwrap().is_empty());
    assert!(store
        .list_api_records("api-only", "projects")
        .await
        .unwrap()
        .is_empty());
    assert!(store.list_files("api-only").await.unwrap().is_empty());
    assert!(store
        .load_file_snapshot("api-only", "generated.sysml")
        .await
        .unwrap()
        .is_none());
    assert!(store
        .load_project_policy("api-only")
        .await
        .unwrap()
        .is_none());
    assert!(store
        .query_trace_links("api-only")
        .await
        .unwrap()
        .is_empty());
    assert!(store
        .query_audit_logs("api-only", 10)
        .await
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn sqlite_store_saves_snapshots_policies_audit_and_trace_links() {
    let store = StoreBackend::connect("sqlite::memory:", 4).await.unwrap();
    assert_eq!(store.backend_name(), "sqlite");
    assert!(!store.is_postgres());
    assert!(StoreBackend::is_postgres_url(
        "postgres://syssur:syssur@localhost:5432/syssur"
    ));
    assert!(StoreBackend::is_postgres_url(
        "postgresql://user@db.internal/syssur?sslmode=require"
    ));

    let snap = StoredFileSnapshot {
        project_id: "rover".into(),
        file_path: "power.sysml".into(),
        content: "package Power {}".into(),
        crdt_snapshot: vec![1, 2, 3],
    };
    store.save_file_snapshot(&snap).await.unwrap();
    let loaded = store
        .load_file_snapshot("rover", "power.sysml")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(loaded, snap);

    // Policy persistence round-trip
    let pol = StoredProjectPolicy {
        project_id: "rover".into(),
        policy_json: r#"{"default_role":"viewer","rules":[]}"#.into(),
        updated_by: "alice".into(),
        updated_at_unix: 1_700_000_000,
    };
    store.save_project_policy(&pol).await.unwrap();
    assert_eq!(
        store.load_project_policy("rover").await.unwrap().as_ref(),
        Some(&pol)
    );

    // Audit log append & reverse-chronological query
    store
        .append_audit_log(&AuditLogEntry {
            id: 0,
            project_id: "rover".into(),
            actor_subject: "u-1".into(),
            actor_name: "Alice".into(),
            role: "admin".into(),
            action: "policy.update".into(),
            target: "rover".into(),
            outcome: "allowed".into(),
            detail: "set SecretPkg=black-box".into(),
            created_at_unix: 100,
        })
        .await
        .unwrap();
    store
        .append_audit_log(&AuditLogEntry {
            id: 0,
            project_id: "rover".into(),
            actor_subject: "u-2".into(),
            actor_name: "Bob".into(),
            role: "viewer".into(),
            action: "ws.delta".into(),
            target: "power.sysml".into(),
            outcome: "denied".into(),
            detail: "viewer cannot mutate".into(),
            created_at_unix: 200,
        })
        .await
        .unwrap();
    let logs = store.query_audit_logs("rover", 10).await.unwrap();
    assert_eq!(logs.len(), 2);
    assert_eq!(logs[0].action, "ws.delta");
    assert_eq!(logs[0].outcome, "denied");
    assert_eq!(logs[1].action, "policy.update");

    // Schema parity check between SQLite & PostgreSQL migrations
    let sq_versions: Vec<i32> = sqlite_migrations().iter().map(|(v, _)| *v).collect();
    let pg_versions: Vec<i32> = postgres_migrations().iter().map(|(v, _)| *v).collect();
    assert_eq!(sq_versions, pg_versions);
    assert_ne!(
        advisory_lock_key("rover", "git"),
        advisory_lock_key("rover", "alm")
    );

    store
        .replace_trace_links(
            "rover",
            &[TraceLink {
                kind: RelationshipKind::Satisfy,
                requirement: ElementId::new("PowerBudgetReq"),
                target: "nominalRover.powertrain".into(),
                is_asserted: false,
                is_negated: false,
                span: Span::new("vehicle.sysml", 0, 10),
            }],
        )
        .await
        .unwrap();
    let links = store.query_trace_links("rover").await.unwrap();
    assert_eq!(links.len(), 1);
    assert_eq!(links[0].requirement_id, "PowerBudgetReq");

    let temp_repo = std::path::Path::new("target")
        .join("syssur-store-tests")
        .join(format!("git_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_repo);
    let (sha, files) = store
        .commit_git_snapshot_as(
            "rover",
            &temp_repo,
            "Initial snapshot",
            Some("Alice Engineer"),
            Some("alice@syssur.example"),
        )
        .await
        .unwrap();
    assert!(!sha.is_empty());
    assert_eq!(files, vec!["power.sysml".to_string()]);
    assert!(temp_repo.join(".git").exists());
    assert!(temp_repo.join("power.sysml").exists());
    let log_author = run_git(&temp_repo, &["log", "-1", "--format=%an <%ae>"])
        .await
        .unwrap();
    assert_eq!(log_author.trim(), "Alice Engineer <alice@syssur.example>");

    store
        .save_file_snapshot(&StoredFileSnapshot {
            project_id: "rover".into(),
            file_path: "obsolete.sysml".into(),
            content: "package Obsolete;".into(),
            crdt_snapshot: vec![],
        })
        .await
        .unwrap();
    store
        .commit_git_snapshot("rover", &temp_repo, "Add obsolete")
        .await
        .unwrap();
    store
        .delete_file_snapshot("rover", "obsolete.sysml")
        .await
        .unwrap();
    store
        .commit_git_snapshot("rover", &temp_repo, "Remove obsolete")
        .await
        .unwrap();
    assert!(!temp_repo.join("obsolete.sysml").exists());
    assert!(!run_git(&temp_repo, &["ls-files"])
        .await
        .unwrap()
        .lines()
        .any(|path| path == "obsolete.sysml"));
    let traversal = store
        .materialize_to_dir("rover", &temp_repo.join("../escape"))
        .await;
    assert!(traversal.is_ok());
    let invalid = store
        .save_file_snapshot(&StoredFileSnapshot {
            project_id: "rover".into(),
            file_path: "../escape.sysml".into(),
            content: "package Escape;".into(),
            crdt_snapshot: vec![],
        })
        .await;
    assert!(matches!(invalid, Err(StoreError::InvalidMutation(_))));
    #[cfg(unix)]
    {
        store
            .save_file_snapshot(&StoredFileSnapshot {
                project_id: "rover".into(),
                file_path: "linked/escape.sysml".into(),
                content: "package Escape;".into(),
                crdt_snapshot: vec![],
            })
            .await
            .unwrap();
        let outside = temp_repo.with_extension("outside");
        std::fs::remove_dir_all(&outside).ok();
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, temp_repo.join("linked")).unwrap();
        let symlinked = store.materialize_to_dir("rover", &temp_repo).await;
        assert!(matches!(symlinked, Err(StoreError::InvalidMutation(_))));
        assert!(!outside.join("escape.sysml").exists());
        std::fs::remove_file(temp_repo.join("linked")).unwrap();
        store
            .delete_file_snapshot("rover", "linked/escape.sysml")
            .await
            .unwrap();
        std::fs::remove_dir_all(outside).ok();
    }
    let _ = std::fs::remove_dir_all(&temp_repo);
}

#[tokio::test]
async fn sqlite_project_mutation_rolls_back_all_tables_on_failure() {
    let store = SqliteStore::connect("sqlite::memory:").await.unwrap();
    sqlx::query("DROP TABLE api_records;")
        .execute(store.pool())
        .await
        .unwrap();
    let mutation = ProjectMutation {
        project_id: "atomic".into(),
        file_upserts: vec![StoredFileSnapshot {
            project_id: "atomic".into(),
            file_path: "model.sysml".into(),
            content: "package Atomic;".into(),
            crdt_snapshot: vec![1],
        }],
        api_upserts: vec![StoredApiRecord {
            project_id: "atomic".into(),
            collection: "projects".into(),
            record_id: "atomic".into(),
            record_json: "{}".into(),
        }],
        ..ProjectMutation::default()
    };
    assert!(store.mutate_project(&mutation).await.is_err());
    assert!(store
        .load_file_snapshot("atomic", "model.sysml")
        .await
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn sqlite_migration_failure_rolls_back_ddl_and_ledger_entry() {
    let store = SqliteStore::connect("sqlite::memory:").await.unwrap();
    let version = 9_100;
    let statements: &[&str] = &[
        "CREATE TABLE migration_atomic_test (id INTEGER PRIMARY KEY);",
        "THIS IS NOT VALID SQL;",
    ];
    let migrations = [(version, statements)];

    let error = store.migrate_with(&migrations).await.unwrap_err();
    assert!(matches!(
        error,
        StoreError::Migration {
            backend: "SQLite",
            version: found,
            ..
        } if found == version
    ));

    let table_exists: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'migration_atomic_test';",
        )
        .fetch_one(store.pool())
        .await
        .unwrap();
    let ledger_exists: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM schema_migrations WHERE version = ?1;")
            .bind(version)
            .fetch_one(store.pool())
            .await
            .unwrap();
    assert_eq!(table_exists, 0);
    assert_eq!(ledger_exists, 0);
}

#[tokio::test]
async fn sqlite_concurrent_migrations_apply_once() {
    const VERSION: i32 = 9_101;
    const MIGRATIONS: &[(i32, &[&str])] = &[(
        VERSION,
        &[
            "CREATE TABLE migration_concurrency_test (id INTEGER PRIMARY KEY);",
            "INSERT INTO migration_concurrency_test (id) VALUES (1);",
        ],
    )];

    let test_dir = std::path::Path::new("target").join("syssur-store-tests");
    tokio::fs::create_dir_all(&test_dir).await.unwrap();
    let db_path = test_dir.join(format!("migration_concurrency_{}.db", std::process::id()));
    let _ = tokio::fs::remove_file(&db_path).await;
    let url = format!("sqlite://{}", db_path.display());
    let store = SqliteStore::connect_with_max_conns(&url, 6).await.unwrap();

    let barrier = Arc::new(tokio::sync::Barrier::new(6));
    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..6 {
        let store = store.clone();
        let barrier = barrier.clone();
        tasks.spawn(async move {
            barrier.wait().await;
            store.migrate_with(MIGRATIONS).await
        });
    }
    while let Some(result) = tasks.join_next().await {
        result.unwrap().unwrap();
    }

    let ledger_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM schema_migrations WHERE version = ?1;")
            .bind(VERSION)
            .fetch_one(store.pool())
            .await
            .unwrap();
    let row_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM migration_concurrency_test;")
        .fetch_one(store.pool())
        .await
        .unwrap();
    assert_eq!(ledger_count, 1);
    assert_eq!(row_count, 1);

    store.pool().close().await;
    tokio::fs::remove_file(&db_path).await.unwrap();
}

#[tokio::test]
async fn sqlite_project_lock_serializes_callers() {
    let store = StoreBackend::Sqlite(SqliteStore::connect("sqlite::memory:").await.unwrap());
    assert!(!store.supports_cluster_events());
    assert_eq!(store.project_lock_scope(), ProjectLockScope::ProcessLocal);
    assert!(store.subscribe_cluster_events().is_none());
    store
        .publish_cluster_event(&ClusterEvent::PolicyUpdated {
            project_id: "local".into(),
            origin_node: "node".into(),
        })
        .await
        .expect("SQLite cluster publish is an explicit no-op");
    let first = store
        .acquire_project_lock("concurrent", "git")
        .await
        .unwrap();
    let waiter_store = store.clone();
    let waiter =
        tokio::spawn(async move { waiter_store.acquire_project_lock("concurrent", "git").await });

    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(!waiter.is_finished());
    first.release().await.unwrap();

    let second = tokio::time::timeout(Duration::from_secs(2), waiter)
        .await
        .expect("second local lock acquisition timed out")
        .unwrap()
        .unwrap();
    second.release().await.unwrap();
}

/// Real PostgreSQL integration test: runs automatically when `SYSSUR_TEST_POSTGRES_URL` is set
/// (e.g. in CI `postgres-integration` job or local `docker compose up -d postgres`).
#[tokio::test]
async fn postgres_store_snapshots_policies_audit_notify_and_advisory_locks() {
    let Ok(pg_url) = std::env::var("SYSSUR_TEST_POSTGRES_URL") else {
        return;
    };
    let store = StoreBackend::connect(&pg_url, 8).await.unwrap();
    assert_eq!(store.backend_name(), "postgres");
    assert!(store.is_postgres());
    assert!(store.supports_cluster_events());
    assert_eq!(
        store.project_lock_scope(),
        ProjectLockScope::DistributedPostgres
    );

    let pid = format!("pg-test-{}", std::process::id());
    let mut rx = store.subscribe_cluster_events().unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(250)).await;

    let snap = StoredFileSnapshot {
        project_id: pid.clone(),
        file_path: "model.sysml".into(),
        content: "package PgPkg { part def Ecu; }".into(),
        crdt_snapshot: vec![9, 8, 7, 6],
    };
    store.save_file_snapshot(&snap).await.unwrap();
    assert_eq!(
        store
            .load_file_snapshot(&pid, "model.sysml")
            .await
            .unwrap()
            .as_ref(),
        Some(&snap)
    );

    let pol = StoredProjectPolicy {
        project_id: pid.clone(),
        policy_json: r#"{"default_role":"viewer","rules":[]}"#.into(),
        updated_by: "ci-admin".into(),
        updated_at_unix: 1_700_000_123,
    };
    store.save_project_policy(&pol).await.unwrap();
    assert_eq!(
        store.load_project_policy(&pid).await.unwrap().as_ref(),
        Some(&pol)
    );

    store
        .append_audit_log(&AuditLogEntry {
            id: 0,
            project_id: pid.clone(),
            actor_subject: "ci-admin".into(),
            actor_name: "CI Admin".into(),
            role: "admin".into(),
            action: "policy.update".into(),
            target: pid.clone(),
            outcome: "allowed".into(),
            detail: "pg integration test".into(),
            created_at_unix: 1_700_000_124,
        })
        .await
        .unwrap();
    let logs = store.query_audit_logs(&pid, 5).await.unwrap();
    assert!(!logs.is_empty());
    assert_eq!(logs[0].actor_subject, "ci-admin");

    // Verify distributed advisory locks serialize independent callers and release cleanly.
    let lock = store.acquire_project_lock(&pid, "git").await.unwrap();
    let cancelled_store = store.clone();
    let cancelled_pid = pid.clone();
    let cancelled_waiter = tokio::spawn(async move {
        cancelled_store
            .acquire_project_lock(&cancelled_pid, "git")
            .await
    });
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert!(!cancelled_waiter.is_finished());
    cancelled_waiter.abort();
    let Err(cancelled) = cancelled_waiter.await else {
        panic!("aborted PostgreSQL lock waiter unexpectedly completed");
    };
    assert!(cancelled.is_cancelled());

    let waiter_store = store.clone();
    let waiter_pid = pid.clone();
    let waiter =
        tokio::spawn(async move { waiter_store.acquire_project_lock(&waiter_pid, "git").await });
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(!waiter.is_finished());
    lock.release().await.unwrap();
    let next_lock = tokio::time::timeout(std::time::Duration::from_secs(5), waiter)
        .await
        .expect("second PostgreSQL lock acquisition timed out")
        .unwrap()
        .unwrap();
    next_lock.release().await.unwrap();

    // A failed migration must roll back both DDL and its migration ledger update.
    let StoreBackend::Postgres(pg) = &store else {
        unreachable!("the test URL selected a non-PostgreSQL backend");
    };
    const FAILURE_VERSION: i32 = 9_102;
    sqlx::query("DROP TABLE IF EXISTS syssur_migration_atomic_test;")
        .execute(pg.pool())
        .await
        .unwrap();
    sqlx::query("DELETE FROM schema_migrations WHERE version = $1;")
        .bind(FAILURE_VERSION)
        .execute(pg.pool())
        .await
        .unwrap();
    let statements: &[&str] = &[
        "CREATE TABLE syssur_migration_atomic_test (id INTEGER PRIMARY KEY);",
        "THIS IS NOT VALID SQL;",
    ];
    let migrations = [(FAILURE_VERSION, statements)];
    let error = pg.migrate_with(&migrations).await.unwrap_err();
    assert!(matches!(
        error,
        StoreError::Migration {
            backend: "PostgreSQL",
            version: FAILURE_VERSION,
            ..
        }
    ));
    let table_exists: bool = sqlx::query_scalar(
        "SELECT to_regclass('public.syssur_migration_atomic_test') IS NOT NULL;",
    )
    .fetch_one(pg.pool())
    .await
    .unwrap();
    let ledger_exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM schema_migrations WHERE version = $1);")
            .bind(FAILURE_VERSION)
            .fetch_one(pg.pool())
            .await
            .unwrap();
    assert!(!table_exists);
    assert!(!ledger_exists);

    // Verify LISTEN/NOTIFY propagation
    let ev = ClusterEvent::PolicyUpdated {
        project_id: pid.clone(),
        origin_node: "node-a".into(),
    };
    store.publish_cluster_event(&ev).await.unwrap();
    let received = tokio::time::timeout(std::time::Duration::from_secs(5), rx.recv())
        .await
        .expect("notify timeout")
        .expect("notify channel closed");
    assert_eq!(received, ev);
}
