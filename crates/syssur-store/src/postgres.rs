//! PostgreSQL persistence backend (`PostgresStore`) implementing [`ProjectStore`],
//! versioned schema migrations (`v1`..`v4`), multi-replica `LISTEN/NOTIFY` cluster
//! event propagation, and distributed `pg_advisory_lock` coordination.

use crate::{
    combine_store_error, unlock_postgres_advisory_lock, validate_project_file_path, AuditLogEntry,
    ClusterEvent, ProjectLockGuard, ProjectMutation, ProjectStore, StoreError, StoredApiRecord,
    StoredFileSnapshot, StoredProjectPolicy, StoredTraceEdge,
};
use async_trait::async_trait;
use sqlx::pool::PoolConnection;
use sqlx::postgres::{PgConnectOptions, PgListener, PgPoolOptions};
use sqlx::{AssertSqlSafe, Connection, PgPool, Postgres, Row};
use std::str::FromStr;
use syssur_model::TraceLink;
use tokio::sync::broadcast;
use tracing::{debug, warn};

pub const PG_CLUSTER_CHANNEL: &str = "syssur_events";
pub const SCHEMA_VERSION_LATEST: i32 = 4;

#[derive(Debug, thiserror::Error)]
enum ClusterRelayError {
    #[error("invalid cluster event payload: {0}")]
    InvalidPayload(#[from] serde_json::Error),
    #[error("no cluster event subscribers remain")]
    NoSubscribers,
}

fn relay_cluster_payload(
    tx: &broadcast::Sender<ClusterEvent>,
    payload: &str,
) -> Result<(), ClusterRelayError> {
    let event = serde_json::from_str(payload)?;
    tx.send(event)
        .map(|_| ())
        .map_err(|_| ClusterRelayError::NoSubscribers)
}

/// Deterministic 64-bit FNV-1a key used for `pg_advisory_lock(bigint)` scoping.
pub fn advisory_lock_key(project_id: &str, scope: &str) -> i64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in b"syssur:"
        .iter()
        .chain(scope.as_bytes())
        .chain(b":")
        .chain(project_id.as_bytes())
    {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h as i64
}

/// Returns the ordered PostgreSQL DDL migrations (`(version, sql_statements)`).
pub fn postgres_migrations() -> &'static [(i32, &'static [&'static str])] {
    &[
        (
            1,
            &[
                r#"
                CREATE TABLE IF NOT EXISTS project_files (
                    project_id TEXT NOT NULL,
                    file_path TEXT NOT NULL,
                    content TEXT NOT NULL,
                    crdt_snapshot BYTEA NOT NULL,
                    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
                    PRIMARY KEY (project_id, file_path)
                );
                "#,
                r#"
                CREATE TABLE IF NOT EXISTS trace_links (
                    id BIGSERIAL PRIMARY KEY,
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
                    updated_at_unix BIGINT NOT NULL
                );
                "#],
        ),
        (
            3,
            &[
                r#"
                CREATE TABLE IF NOT EXISTS audit_logs (
                    id BIGSERIAL PRIMARY KEY,
                    project_id TEXT NOT NULL,
                    actor_subject TEXT NOT NULL,
                    actor_name TEXT NOT NULL,
                    role TEXT NOT NULL,
                    action TEXT NOT NULL,
                    target TEXT NOT NULL,
                    outcome TEXT NOT NULL,
                    detail TEXT NOT NULL,
                    created_at_unix BIGINT NOT NULL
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

/// PostgreSQL-backed store with TLS (`rustls`), versioned migrations,
/// multi-replica `LISTEN/NOTIFY` bus, and distributed advisory locks.
#[derive(Clone)]
pub struct PostgresStore {
    pool: PgPool,
}

impl PostgresStore {
    pub async fn connect(url: &str, max_connections: u32) -> Result<Self, StoreError> {
        let opts = PgConnectOptions::from_str(url)?;
        let pool = PgPoolOptions::new()
            .max_connections(max_connections.clamp(2, 128))
            .connect_with(opts)
            .await?;
        let store = Self { pool };
        store.migrate().await?;
        Ok(store)
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    async fn migrate(&self) -> Result<(), StoreError> {
        self.migrate_with(postgres_migrations()).await
    }

    pub(crate) async fn migrate_with(
        &self,
        migrations: &[(i32, &[&str])],
    ) -> Result<(), StoreError> {
        // Serialize concurrent startup migrations across multiple replicas.
        let lock_key = advisory_lock_key("__global__", "schema_migrations");
        let mut conn = self.pool.acquire().await?;
        conn.close_on_drop();
        sqlx::query("SELECT pg_advisory_lock($1);")
            .bind(lock_key)
            .execute(&mut *conn)
            .await
            .map_err(|source| StoreError::AdvisoryLock {
                operation: "acquire",
                key: lock_key,
                source,
            })?;

        let migration_result = async {
            let mut ledger_tx =
                conn.begin()
                    .await
                    .map_err(|source| StoreError::MigrationLedger {
                        backend: "PostgreSQL",
                        source,
                    })?;
            let ledger_result = sqlx::query(
                r#"
                CREATE TABLE IF NOT EXISTS schema_migrations (
                    version INTEGER PRIMARY KEY,
                    applied_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
                );
                "#,
            )
            .execute(&mut *ledger_tx)
            .await
            .map_err(|source| StoreError::MigrationLedger {
                backend: "PostgreSQL",
                source,
            });
            match ledger_result {
                Ok(_) => {
                    ledger_tx
                        .commit()
                        .await
                        .map_err(|source| StoreError::MigrationLedger {
                            backend: "PostgreSQL",
                            source,
                        })?
                }
                Err(error) => {
                    return match ledger_tx.rollback().await {
                        Ok(()) => Err(error),
                        Err(source) => Err(combine_store_error(
                            error,
                            StoreError::DatabaseContext {
                                operation: "rollback PostgreSQL migration ledger",
                                source,
                            },
                        )),
                    };
                }
            }

            for &(version, statements) in migrations {
                let mut tx = conn.begin().await.map_err(|source| StoreError::Migration {
                    backend: "PostgreSQL",
                    version,
                    source,
                })?;
                let apply_result = async {
                    let already: Option<i32> = sqlx::query_scalar(
                        "SELECT version FROM schema_migrations WHERE version = $1;",
                    )
                    .bind(version)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(|source| StoreError::Migration {
                        backend: "PostgreSQL",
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
                                backend: "PostgreSQL",
                                version,
                                source,
                            })?;
                    }
                    sqlx::query("INSERT INTO schema_migrations (version) VALUES ($1);")
                        .bind(version)
                        .execute(&mut *tx)
                        .await
                        .map_err(|source| StoreError::Migration {
                            backend: "PostgreSQL",
                            version,
                            source,
                        })?;
                    Ok(())
                }
                .await;

                match apply_result {
                    Ok(()) => tx.commit().await.map_err(|source| StoreError::Migration {
                        backend: "PostgreSQL",
                        version,
                        source,
                    })?,
                    Err(error) => {
                        return match tx.rollback().await {
                            Ok(()) => Err(error),
                            Err(source) => Err(combine_store_error(
                                error,
                                StoreError::DatabaseContext {
                                    operation: "rollback PostgreSQL migration",
                                    source,
                                },
                            )),
                        };
                    }
                }
            }
            Ok::<(), StoreError>(())
        }
        .await;

        match (
            migration_result,
            unlock_postgres_advisory_lock(&mut conn, lock_key).await,
        ) {
            (Ok(()), Ok(())) => Ok(()),
            (Ok(()), Err(unlock)) => Err(unlock),
            (Err(error), Ok(())) => Err(error),
            (Err(error), Err(unlock)) => Err(combine_store_error(error, unlock)),
        }
    }

    /// Publishes a lightweight JSON cluster event over PostgreSQL `LISTEN/NOTIFY`.
    pub async fn publish_cluster_event(&self, event: &ClusterEvent) -> Result<(), StoreError> {
        let payload =
            serde_json::to_string(event).map_err(|e| StoreError::Serialization(e.to_string()))?;
        sqlx::query("SELECT pg_notify($1, $2);")
            .bind(PG_CLUSTER_CHANNEL)
            .bind(payload)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Spawns a resilient `PgListener` forwarding `syssur_events` notifications
    /// to a broadcast channel for multi-replica cache/room synchronization.
    pub fn subscribe_cluster_events(&self) -> broadcast::Receiver<ClusterEvent> {
        let (tx, rx) = broadcast::channel(256);
        let pool = self.pool.clone();
        tokio::spawn(async move {
            loop {
                match PgListener::connect_with(&pool).await {
                    Ok(mut listener) => {
                        if let Err(err) = listener.listen(PG_CLUSTER_CHANNEL).await {
                            warn!(error = %err, "postgres LISTEN failed; retrying");
                            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                            continue;
                        }
                        debug!(channel = PG_CLUSTER_CHANNEL, "postgres LISTEN active");
                        loop {
                            match listener.recv().await {
                                Ok(notif) => {
                                    if let Err(error) = relay_cluster_payload(&tx, notif.payload())
                                    {
                                        warn!(%error, "failed to relay PostgreSQL cluster event");
                                        if matches!(error, ClusterRelayError::NoSubscribers) {
                                            return;
                                        }
                                    }
                                }
                                Err(err) => {
                                    warn!(error = %err, "postgres LISTEN recv error; reconnecting");
                                    break;
                                }
                            }
                        }
                    }
                    Err(err) => {
                        warn!(error = %err, "postgres PgListener connect failed; retrying");
                    }
                }
                if tx.receiver_count() == 0 {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            }
        });
        rx
    }

    /// Acquires a distributed PostgreSQL session advisory lock for `(project_id, scope)`.
    pub async fn acquire_project_lock(
        &self,
        project_id: &str,
        scope: &str,
    ) -> Result<ProjectLockGuard, StoreError> {
        let key = advisory_lock_key(project_id, scope);
        let mut conn: PoolConnection<Postgres> = self.pool.acquire().await?;
        conn.close_on_drop();
        sqlx::query("SELECT pg_advisory_lock($1);")
            .bind(key)
            .execute(&mut *conn)
            .await
            .map_err(|source| StoreError::AdvisoryLock {
                operation: "acquire",
                key,
                source,
            })?;
        Ok(ProjectLockGuard::from_pg(conn, key))
    }
}

#[async_trait]
impl ProjectStore for PostgresStore {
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
                        "DELETE FROM {table} WHERE project_id = $1;"
                    )))
                    .bind(&mutation.project_id)
                    .execute(&mut *tx)
                    .await?;
                }
                return Ok::<(), StoreError>(());
            }
            for path in &mutation.file_deletes {
                sqlx::query(
                    "DELETE FROM project_files WHERE project_id = $1 AND file_path = $2;",
                )
                .bind(&mutation.project_id)
                .bind(path)
                .execute(&mut *tx)
                .await?;
            }
            for snapshot in &mutation.file_upserts {
                sqlx::query(
                    r#"
                    INSERT INTO project_files (project_id, file_path, content, crdt_snapshot, updated_at)
                    VALUES ($1, $2, $3, $4, NOW())
                    ON CONFLICT (project_id, file_path) DO UPDATE SET
                        content = EXCLUDED.content,
                        crdt_snapshot = EXCLUDED.crdt_snapshot,
                        updated_at = NOW();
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
                    "DELETE FROM api_records WHERE project_id = $1 AND collection = $2 AND record_id = $3;",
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
                    VALUES ($1, $2, $3, $4)
                    ON CONFLICT (project_id, collection, record_id) DO UPDATE SET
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
                        operation: "rollback PostgreSQL project mutation",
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
            VALUES ($1, $2, $3, $4, NOW())
            ON CONFLICT (project_id, file_path) DO UPDATE SET
                content = EXCLUDED.content,
                crdt_snapshot = EXCLUDED.crdt_snapshot,
                updated_at = NOW();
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
            WHERE project_id = $1 AND file_path = $2;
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
        sqlx::query("DELETE FROM project_files WHERE project_id = $1 AND file_path = $2;")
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
            WHERE project_id = $1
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
            VALUES ($1, $2, $3, $4)
            ON CONFLICT (project_id, collection, record_id) DO UPDATE SET
                record_json = EXCLUDED.record_json;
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
            WHERE project_id = $1 AND collection = $2 AND record_id = $3;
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
            WHERE project_id = $1 AND collection = $2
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
            WHERE project_id = $1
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
            "DELETE FROM api_records WHERE project_id = $1 AND collection = $2 AND record_id = $3;",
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
                "DELETE FROM {table} WHERE project_id = $1;"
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
        sqlx::query("DELETE FROM trace_links WHERE project_id = $1;")
            .bind(project_id)
            .execute(&mut *tx)
            .await?;

        for link in links {
            sqlx::query(
                r#"
                INSERT INTO trace_links (project_id, kind, requirement_id, target_path, file_path)
                VALUES ($1, $2, $3, $4, $5);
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
            WHERE project_id = $1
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
            VALUES ($1, $2, $3, $4)
            ON CONFLICT (project_id) DO UPDATE SET
                policy_json = EXCLUDED.policy_json,
                updated_by = EXCLUDED.updated_by,
                updated_at_unix = EXCLUDED.updated_at_unix;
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
            WHERE project_id = $1;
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
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9);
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
            WHERE project_id = $1
            ORDER BY created_at_unix DESC, id DESC
            LIMIT $2;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cluster_event_relay_reports_payload_and_delivery_failures() {
        let (tx, rx) = broadcast::channel(1);
        let invalid = relay_cluster_payload(&tx, "not-json").unwrap_err();
        assert!(matches!(invalid, ClusterRelayError::InvalidPayload(_)));

        drop(rx);
        let payload = serde_json::to_string(&ClusterEvent::PolicyUpdated {
            project_id: "atomicity".into(),
            origin_node: "test".into(),
        })
        .unwrap();
        let delivery = relay_cluster_payload(&tx, &payload).unwrap_err();
        assert!(matches!(delivery, ClusterRelayError::NoSubscribers));
    }
}
