use crate::git::{commit_store_git_snapshot_as, materialize_store_to_dir};
use crate::{
    combine_store_error, validate_project_file_path, AuditLogEntry, ProjectLockGuard,
    ProjectMutation, ProjectStore, StoreError, StoredApiRecord, StoredFileSnapshot,
    StoredProjectPolicy, StoredTraceEdge,
};
use async_trait::async_trait;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::{AssertSqlSafe, Connection, Row, SqlitePool};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;
use syssur_model::TraceLink;
use tokio::sync::Mutex;

/// Returns ordered SQLite DDL migrations matching `postgres_migrations()` (`v1`..`v4`).
pub fn sqlite_migrations() -> &'static [(i32, &'static [&'static str])] {
    &[
        (
            1,
            &[
                r#"
                CREATE TABLE IF NOT EXISTS project_files (
                    project_id TEXT NOT NULL,
                    file_path TEXT NOT NULL,
                    content TEXT NOT NULL,
                    crdt_snapshot BLOB NOT NULL,
                    updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
                    PRIMARY KEY (project_id, file_path)
                );
                "#,
                r#"
                CREATE TABLE IF NOT EXISTS trace_links (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    project_id TEXT NOT NULL,
                    kind TEXT NOT NULL,
                    requirement_id TEXT NOT NULL,
                    target_path TEXT NOT NULL,
                    file_path TEXT NOT NULL
                );
                "#,
                "CREATE INDEX IF NOT EXISTS idx_trace_links_project ON trace_links(project_id);",
            ],
        ),
        (
            2,
            &[r#"
                CREATE TABLE IF NOT EXISTS project_policies (
                    project_id TEXT PRIMARY KEY,
                    policy_json TEXT NOT NULL,
                    updated_by TEXT NOT NULL,
                    updated_at_unix INTEGER NOT NULL
                );
                "#],
        ),
        (
            3,
            &[
                r#"
                CREATE TABLE IF NOT EXISTS audit_logs (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    project_id TEXT NOT NULL,
                    actor_subject TEXT NOT NULL,
                    actor_name TEXT NOT NULL,
                    role TEXT NOT NULL,
                    action TEXT NOT NULL,
                    target TEXT NOT NULL,
                    outcome TEXT NOT NULL,
                    detail TEXT NOT NULL,
                    created_at_unix INTEGER NOT NULL
                );
                "#,
                "CREATE INDEX IF NOT EXISTS idx_audit_logs_project_time ON audit_logs(project_id, created_at_unix DESC, id DESC);",
            ],
        ),
        (
            4,
            &[r#"
                CREATE TABLE IF NOT EXISTS api_records (
                    project_id TEXT NOT NULL,
                    collection TEXT NOT NULL,
                    record_id TEXT NOT NULL,
                    record_json TEXT NOT NULL,
                    PRIMARY KEY (project_id, collection, record_id)
                );
                "#],
        ),
    ]
}

type LocalLockMap = Arc<Mutex<HashMap<(String, String), Arc<Mutex<()>>>>>;

/// SQLite-backed store using ANSI-compatible DDL matching [`PostgresStore`](crate::PostgresStore).
#[derive(Clone)]
pub struct SqliteStore {
    pool: SqlitePool,
    local_locks: LocalLockMap,
}

impl SqliteStore {
    pub async fn connect(url: &str) -> Result<Self, StoreError> {
        Self::connect_with_max_conns(url, 4).await
    }

    pub async fn connect_with_max_conns(url: &str, max_conns: u32) -> Result<Self, StoreError> {
        let opts = SqliteConnectOptions::from_str(url)?
            .create_if_missing(true)
            .busy_timeout(Duration::from_secs(30));
        let pool = SqlitePoolOptions::new()
            .max_connections(max_conns.clamp(1, 32))
            .connect_with(opts)
            .await?;
        let store = Self {
            pool,
            local_locks: Arc::new(Mutex::new(HashMap::new())),
        };
        store.migrate().await?;
        Ok(store)
    }

    #[cfg(test)]
    pub(crate) fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    async fn migrate(&self) -> Result<(), StoreError> {
        self.migrate_with(sqlite_migrations()).await
    }

    pub(crate) async fn migrate_with(
        &self,
        migrations: &[(i32, &[&str])],
    ) -> Result<(), StoreError> {
        let mut conn = self.pool.acquire().await?;

        let mut ledger_tx = conn.begin_with("BEGIN IMMEDIATE").await.map_err(|source| {
            StoreError::MigrationLedger {
                backend: "SQLite",
                source,
            }
        })?;
        let ledger_result = sqlx::query(
            r#"
            CREATE TABLE IF NOT EXISTS schema_migrations (
                version INTEGER PRIMARY KEY,
                applied_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
            );
            "#,
        )
        .execute(&mut *ledger_tx)
        .await
        .map_err(|source| StoreError::MigrationLedger {
            backend: "SQLite",
            source,
        });
        match ledger_result {
            Ok(_) => ledger_tx
                .commit()
                .await
                .map_err(|source| StoreError::MigrationLedger {
                    backend: "SQLite",
                    source,
                })?,
            Err(error) => {
                return match ledger_tx.rollback().await {
                    Ok(()) => Err(error),
                    Err(source) => Err(combine_store_error(
                        error,
                        StoreError::DatabaseContext {
                            operation: "rollback SQLite migration ledger",
                            source,
                        },
                    )),
                };
            }
        }

        for &(version, statements) in migrations {
            let mut tx = conn.begin_with("BEGIN IMMEDIATE").await.map_err(|source| {
                StoreError::Migration {
                    backend: "SQLite",
                    version,
                    source,
                }
            })?;
            let apply_result = async {
                let already: Option<i32> =
                    sqlx::query_scalar("SELECT version FROM schema_migrations WHERE version = ?1;")
                        .bind(version)
                        .fetch_optional(&mut *tx)
                        .await
                        .map_err(|source| StoreError::Migration {
                            backend: "SQLite",
                            version,
                            source,
                        })?;
                if already.is_some() {
                    return Ok::<(), StoreError>(());
                }
                for stmt in statements {
                    sqlx::query(AssertSqlSafe(*stmt))
                        .execute(&mut *tx)
                        .await
                        .map_err(|source| StoreError::Migration {
                            backend: "SQLite",
                            version,
                            source,
                        })?;
                }
                sqlx::query("INSERT INTO schema_migrations (version) VALUES (?1);")
                    .bind(version)
                    .execute(&mut *tx)
                    .await
                    .map_err(|source| StoreError::Migration {
                        backend: "SQLite",
                        version,
                        source,
                    })?;
                Ok(())
            }
            .await;

            match apply_result {
                Ok(()) => tx.commit().await.map_err(|source| StoreError::Migration {
                    backend: "SQLite",
                    version,
                    source,
                })?,
                Err(error) => {
                    return match tx.rollback().await {
                        Ok(()) => Err(error),
                        Err(source) => Err(combine_store_error(
                            error,
                            StoreError::DatabaseContext {
                                operation: "rollback SQLite migration",
                                source,
                            },
                        )),
                    };
                }
            }
        }
        Ok(())
    }

    pub async fn acquire_project_lock(
        &self,
        project_id: &str,
        scope: &str,
    ) -> Result<ProjectLockGuard, StoreError> {
        let mutex = {
            let mut guard = self.local_locks.lock().await;
            guard
                .entry((project_id.to_string(), scope.to_string()))
                .or_insert_with(|| Arc::new(Mutex::new(())))
                .clone()
        };
        let owned = mutex.lock_owned().await;
        Ok(ProjectLockGuard::from_local(owned))
    }

    /// Writes canonical `.sysml` files to a target directory (pure Everything-as-Code, zero sidecars).
    pub async fn materialize_to_dir(
        &self,
        project_id: &str,
        target_dir: &Path,
    ) -> Result<BTreeMap<String, String>, StoreError> {
        materialize_store_to_dir(self, project_id, target_dir).await
    }

    /// Materializes pure `.sysml` files into `repo_dir` and creates a Git commit.
    pub async fn commit_git_snapshot(
        &self,
        project_id: &str,
        repo_dir: &Path,
        message: &str,
    ) -> Result<(String, Vec<String>), StoreError> {
        commit_store_git_snapshot_as(self, project_id, repo_dir, message, None, None).await
    }

    /// Materializes pure `.sysml` files into `repo_dir` and creates a Git commit with
    /// optional explicit author attribution (`Name <email>`).
    pub async fn commit_git_snapshot_as(
        &self,
        project_id: &str,
        repo_dir: &Path,
        message: &str,
        author_name: Option<&str>,
        author_email: Option<&str>,
    ) -> Result<(String, Vec<String>), StoreError> {
        commit_store_git_snapshot_as(
            self,
            project_id,
            repo_dir,
            message,
            author_name,
            author_email,
        )
        .await
    }
}

#[async_trait]
impl ProjectStore for SqliteStore {
    async fn mutate_project(&self, mutation: &ProjectMutation) -> Result<(), StoreError> {
        mutation.validate()?;
        let mut tx = self.pool.begin().await?;
        let result = async {
            if mutation.delete_project {
                for table in [
                    "project_files",
                    "api_records",
                    "trace_links",
                    "project_policies",
                    "audit_logs",
                ] {
                    sqlx::query(AssertSqlSafe(format!(
                        "DELETE FROM {table} WHERE project_id = ?1;"
                    )))
                    .bind(&mutation.project_id)
                    .execute(&mut *tx)
                    .await?;
                }
                return Ok::<(), StoreError>(());
            }
            for path in &mutation.file_deletes {
                sqlx::query("DELETE FROM project_files WHERE project_id = ?1 AND file_path = ?2;")
                    .bind(&mutation.project_id)
                    .bind(path)
                    .execute(&mut *tx)
                    .await?;
            }
            for snapshot in &mutation.file_upserts {
                sqlx::query(
                    r#"
                    INSERT INTO project_files (project_id, file_path, content, crdt_snapshot, updated_at)
                    VALUES (?1, ?2, ?3, ?4, CURRENT_TIMESTAMP)
                    ON CONFLICT(project_id, file_path) DO UPDATE SET
                        content = excluded.content,
                        crdt_snapshot = excluded.crdt_snapshot,
                        updated_at = CURRENT_TIMESTAMP;
                    "#,
                )
                .bind(&snapshot.project_id)
                .bind(&snapshot.file_path)
                .bind(&snapshot.content)
                .bind(&snapshot.crdt_snapshot)
                .execute(&mut *tx)
                .await?;
            }
            for (collection, record_id) in &mutation.api_deletes {
                sqlx::query(
                    "DELETE FROM api_records WHERE project_id = ?1 AND collection = ?2 AND record_id = ?3;",
                )
                .bind(&mutation.project_id)
                .bind(collection)
                .bind(record_id)
                .execute(&mut *tx)
                .await?;
            }
            for record in &mutation.api_upserts {
                sqlx::query(
                    r#"
                    INSERT INTO api_records (project_id, collection, record_id, record_json)
                    VALUES (?1, ?2, ?3, ?4)
                    ON CONFLICT(project_id, collection, record_id) DO UPDATE SET
                        record_json = EXCLUDED.record_json;
                    "#,
                )
                .bind(&record.project_id)
                .bind(&record.collection)
                .bind(&record.record_id)
                .bind(&record.record_json)
                .execute(&mut *tx)
                .await?;
            }
            Ok(())
        }
        .await;
        match result {
            Ok(()) => tx.commit().await.map_err(StoreError::from),
            Err(error) => match tx.rollback().await {
                Ok(()) => Err(error),
                Err(source) => Err(combine_store_error(
                    error,
                    StoreError::DatabaseContext {
                        operation: "rollback SQLite project mutation",
                        source,
                    },
                )),
            },
        }
    }

    async fn save_file_snapshot(&self, snap: &StoredFileSnapshot) -> Result<(), StoreError> {
        validate_project_file_path(&snap.file_path)?;
        sqlx::query(
            r#"
            INSERT INTO project_files (project_id, file_path, content, crdt_snapshot, updated_at)
            VALUES (?1, ?2, ?3, ?4, CURRENT_TIMESTAMP)
            ON CONFLICT(project_id, file_path) DO UPDATE SET
                content = excluded.content,
                crdt_snapshot = excluded.crdt_snapshot,
                updated_at = CURRENT_TIMESTAMP;
            "#,
        )
        .bind(&snap.project_id)
        .bind(&snap.file_path)
        .bind(&snap.content)
        .bind(&snap.crdt_snapshot)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn load_file_snapshot(
        &self,
        project_id: &str,
        file_path: &str,
    ) -> Result<Option<StoredFileSnapshot>, StoreError> {
        let row = sqlx::query(
            r#"
            SELECT project_id, file_path, content, crdt_snapshot
            FROM project_files
            WHERE project_id = ?1 AND file_path = ?2;
            "#,
        )
        .bind(project_id)
        .bind(file_path)
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.map(|r| StoredFileSnapshot {
            project_id: r.get("project_id"),
            file_path: r.get("file_path"),
            content: r.get("content"),
            crdt_snapshot: r.get("crdt_snapshot"),
        }))
    }

    async fn delete_file_snapshot(
        &self,
        project_id: &str,
        file_path: &str,
    ) -> Result<(), StoreError> {
        validate_project_file_path(file_path)?;
        sqlx::query("DELETE FROM project_files WHERE project_id = ?1 AND file_path = ?2;")
            .bind(project_id)
            .bind(file_path)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    async fn list_projects(&self) -> Result<Vec<String>, StoreError> {
        let rows = sqlx::query(
            r#"
            SELECT project_id FROM project_files
            UNION
            SELECT project_id FROM api_records
            ORDER BY project_id;
            "#,
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(|r| r.get("project_id")).collect())
    }

    async fn list_files(&self, project_id: &str) -> Result<Vec<StoredFileSnapshot>, StoreError> {
        let rows = sqlx::query(
            r#"
            SELECT project_id, file_path, content, crdt_snapshot
            FROM project_files
            WHERE project_id = ?1
            ORDER BY file_path ASC;
            "#,
        )
        .bind(project_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| StoredFileSnapshot {
                project_id: r.get("project_id"),
                file_path: r.get("file_path"),
                content: r.get("content"),
                crdt_snapshot: r.get("crdt_snapshot"),
            })
            .collect())
    }

    async fn save_api_record(&self, record: &StoredApiRecord) -> Result<(), StoreError> {
        sqlx::query(
            r#"
            INSERT INTO api_records (project_id, collection, record_id, record_json)
            VALUES (?1, ?2, ?3, ?4)
            ON CONFLICT(project_id, collection, record_id) DO UPDATE SET
                record_json = excluded.record_json;
            "#,
        )
        .bind(&record.project_id)
        .bind(&record.collection)
        .bind(&record.record_id)
        .bind(&record.record_json)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn load_api_record(
        &self,
        project_id: &str,
        collection: &str,
        record_id: &str,
    ) -> Result<Option<StoredApiRecord>, StoreError> {
        let row = sqlx::query(
            r#"
            SELECT project_id, collection, record_id, record_json
            FROM api_records
            WHERE project_id = ?1 AND collection = ?2 AND record_id = ?3;
            "#,
        )
        .bind(project_id)
        .bind(collection)
        .bind(record_id)
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.map(|r| StoredApiRecord {
            project_id: r.get("project_id"),
            collection: r.get("collection"),
            record_id: r.get("record_id"),
            record_json: r.get("record_json"),
        }))
    }

    async fn list_api_records(
        &self,
        project_id: &str,
        collection: &str,
    ) -> Result<Vec<StoredApiRecord>, StoreError> {
        let rows = sqlx::query(
            r#"
            SELECT project_id, collection, record_id, record_json
            FROM api_records
            WHERE project_id = ?1 AND collection = ?2
            ORDER BY record_id ASC;
            "#,
        )
        .bind(project_id)
        .bind(collection)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| StoredApiRecord {
                project_id: r.get("project_id"),
                collection: r.get("collection"),
                record_id: r.get("record_id"),
                record_json: r.get("record_json"),
            })
            .collect())
    }

    async fn list_api_collections(&self, project_id: &str) -> Result<Vec<String>, StoreError> {
        let rows = sqlx::query(
            r#"
            SELECT DISTINCT collection
            FROM api_records
            WHERE project_id = ?1
            ORDER BY collection ASC;
            "#,
        )
        .bind(project_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(|r| r.get("collection")).collect())
    }

    async fn delete_api_record(
        &self,
        project_id: &str,
        collection: &str,
        record_id: &str,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "DELETE FROM api_records WHERE project_id = ?1 AND collection = ?2 AND record_id = ?3;",
        )
        .bind(project_id)
        .bind(collection)
        .bind(record_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn delete_project(&self, project_id: &str) -> Result<(), StoreError> {
        let mut tx = self.pool.begin().await?;
        for table in [
            "project_files",
            "api_records",
            "trace_links",
            "project_policies",
            "audit_logs",
        ] {
            sqlx::query(AssertSqlSafe(format!(
                "DELETE FROM {table} WHERE project_id = ?1;"
            )))
            .bind(project_id)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    async fn replace_trace_links(
        &self,
        project_id: &str,
        links: &[TraceLink],
    ) -> Result<(), StoreError> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("DELETE FROM trace_links WHERE project_id = ?1;")
            .bind(project_id)
            .execute(&mut *tx)
            .await?;

        for link in links {
            sqlx::query(
                r#"
                INSERT INTO trace_links (project_id, kind, requirement_id, target_path, file_path)
                VALUES (?1, ?2, ?3, ?4, ?5);
                "#,
            )
            .bind(project_id)
            .bind(format!("{:?}", link.kind))
            .bind(link.requirement.as_str())
            .bind(&link.target)
            .bind(&link.span.file)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    async fn query_trace_links(
        &self,
        project_id: &str,
    ) -> Result<Vec<StoredTraceEdge>, StoreError> {
        let rows = sqlx::query(
            r#"
            SELECT project_id, kind, requirement_id, target_path, file_path
            FROM trace_links
            WHERE project_id = ?1
            ORDER BY requirement_id ASC;
            "#,
        )
        .bind(project_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| StoredTraceEdge {
                project_id: r.get("project_id"),
                kind: r.get("kind"),
                requirement_id: r.get("requirement_id"),
                target_path: r.get("target_path"),
                file_path: r.get("file_path"),
            })
            .collect())
    }

    async fn save_project_policy(&self, policy: &StoredProjectPolicy) -> Result<(), StoreError> {
        sqlx::query(
            r#"
            INSERT INTO project_policies (project_id, policy_json, updated_by, updated_at_unix)
            VALUES (?1, ?2, ?3, ?4)
            ON CONFLICT(project_id) DO UPDATE SET
                policy_json = excluded.policy_json,
                updated_by = excluded.updated_by,
                updated_at_unix = excluded.updated_at_unix;
            "#,
        )
        .bind(&policy.project_id)
        .bind(&policy.policy_json)
        .bind(&policy.updated_by)
        .bind(policy.updated_at_unix as i64)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn load_project_policy(
        &self,
        project_id: &str,
    ) -> Result<Option<StoredProjectPolicy>, StoreError> {
        let row = sqlx::query(
            r#"
            SELECT project_id, policy_json, updated_by, updated_at_unix
            FROM project_policies
            WHERE project_id = ?1;
            "#,
        )
        .bind(project_id)
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.map(|r| {
            let ts: i64 = r.get("updated_at_unix");
            StoredProjectPolicy {
                project_id: r.get("project_id"),
                policy_json: r.get("policy_json"),
                updated_by: r.get("updated_by"),
                updated_at_unix: ts.max(0) as u64,
            }
        }))
    }

    async fn append_audit_log(&self, entry: &AuditLogEntry) -> Result<(), StoreError> {
        sqlx::query(
            r#"
            INSERT INTO audit_logs (
                project_id, actor_subject, actor_name, role, action, target, outcome, detail, created_at_unix
            )
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9);
            "#,
        )
        .bind(&entry.project_id)
        .bind(&entry.actor_subject)
        .bind(&entry.actor_name)
        .bind(&entry.role)
        .bind(&entry.action)
        .bind(&entry.target)
        .bind(&entry.outcome)
        .bind(&entry.detail)
        .bind(entry.created_at_unix as i64)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn query_audit_logs(
        &self,
        project_id: &str,
        limit: usize,
    ) -> Result<Vec<AuditLogEntry>, StoreError> {
        let clamped = (limit.clamp(1, 1000)) as i64;
        let rows = sqlx::query(
            r#"
            SELECT id, project_id, actor_subject, actor_name, role, action, target, outcome, detail, created_at_unix
            FROM audit_logs
            WHERE project_id = ?1
            ORDER BY created_at_unix DESC, id DESC
            LIMIT ?2;
            "#,
        )
        .bind(project_id)
        .bind(clamped)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| {
                let ts: i64 = r.get("created_at_unix");
                AuditLogEntry {
                    id: r.get("id"),
                    project_id: r.get("project_id"),
                    actor_subject: r.get("actor_subject"),
                    actor_name: r.get("actor_name"),
                    role: r.get("role"),
                    action: r.get("action"),
                    target: r.get("target"),
                    outcome: r.get("outcome"),
                    detail: r.get("detail"),
                    created_at_unix: ts.max(0) as u64,
                }
            })
            .collect())
    }
}
