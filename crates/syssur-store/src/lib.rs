//! Persistence abstraction (`ProjectStore`) with dual SQLite (`SqliteStore`) and
//! PostgreSQL (`PostgresStore`) backends behind [`StoreBackend`], versioned SQL
//! migrations (`v1`..`v3`), multi-replica PostgreSQL `LISTEN/NOTIFY` & distributed
//! `pg_advisory_lock` support, pure `.sysml` Git-ready directory materialization,
//! cross-repository pinned Git-revision SysML v2 dependency resolution, and
//! GitHub/GitLab/Gitea permission synchronization.

pub mod forge;
pub mod git_deps;
pub mod postgres;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use sqlx::pool::PoolConnection;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::{AssertSqlSafe, Connection, Postgres, Row, SqlitePool};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;
use syssur_model::TraceLink;
use thiserror::Error;
use tokio::sync::{broadcast, Mutex, OwnedMutexGuard};

pub use postgres::{advisory_lock_key, postgres_migrations, PostgresStore, PG_CLUSTER_CHANNEL};

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    #[error("database {operation} failed: {source}")]
    DatabaseContext {
        operation: &'static str,
        #[source]
        source: sqlx::Error,
    },
    #[error("failed to initialize the {backend} migration ledger: {source}")]
    MigrationLedger {
        backend: &'static str,
        #[source]
        source: sqlx::Error,
    },
    #[error("failed to apply {backend} migration {version}: {source}")]
    Migration {
        backend: &'static str,
        version: i32,
        #[source]
        source: sqlx::Error,
    },
    #[error("failed to {operation} PostgreSQL advisory lock {key}: {source}")]
    AdvisoryLock {
        operation: &'static str,
        key: i64,
        #[source]
        source: sqlx::Error,
    },
    #[error("PostgreSQL advisory lock {key} was not held while releasing it")]
    AdvisoryLockNotHeld { key: i64 },
    #[error("{primary}; additional cleanup failure: {secondary}")]
    Combined {
        #[source]
        primary: Box<StoreError>,
        secondary: Box<StoreError>,
    },
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("git error: {0}")]
    Git(String),
    #[error("serialization error: {0}")]
    Serialization(String),
}

fn combine_store_error(primary: StoreError, secondary: StoreError) -> StoreError {
    StoreError::Combined {
        primary: Box::new(primary),
        secondary: Box::new(secondary),
    }
}

async fn unlock_postgres_advisory_lock(
    conn: &mut PoolConnection<Postgres>,
    key: i64,
) -> Result<(), StoreError> {
    let unlocked: bool = sqlx::query_scalar("SELECT pg_advisory_unlock($1);")
        .bind(key)
        .fetch_one(&mut **conn)
        .await
        .map_err(|source| StoreError::AdvisoryLock {
            operation: "release",
            key,
            source,
        })?;

    if !unlocked {
        return Err(StoreError::AdvisoryLockNotHeld { key });
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredFileSnapshot {
    pub project_id: String,
    pub file_path: String,
    pub content: String,
    pub crdt_snapshot: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredTraceEdge {
    pub project_id: String,
    pub kind: String,
    pub requirement_id: String,
    pub target_path: String,
    pub file_path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredProjectPolicy {
    pub project_id: String,
    pub policy_json: String,
    pub updated_by: String,
    pub updated_at_unix: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditLogEntry {
    #[serde(default)]
    pub id: i64,
    pub project_id: String,
    pub actor_subject: String,
    pub actor_name: String,
    pub role: String,
    pub action: String,
    pub target: String,
    pub outcome: String,
    pub detail: String,
    pub created_at_unix: u64,
}

/// Multi-replica coordination event propagated over PostgreSQL `LISTEN/NOTIFY`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ClusterEvent {
    FileUpdated {
        project_id: String,
        file_path: String,
        origin_node: String,
    },
    PolicyUpdated {
        project_id: String,
        origin_node: String,
    },
}

/// RAII distributed (PostgreSQL `pg_advisory_lock`) or local (SQLite in-process `Mutex`)
/// project lock guard serializing Git snapshot commits and scheduled ALM runs.
pub struct ProjectLockGuard {
    inner: LockGuardInner,
}

enum LockGuardInner {
    Local {
        _guard: OwnedMutexGuard<()>,
    },
    Postgres {
        conn: Option<PoolConnection<Postgres>>,
        key: i64,
    },
}

impl ProjectLockGuard {
    pub(crate) fn from_local(guard: OwnedMutexGuard<()>) -> Self {
        Self {
            inner: LockGuardInner::Local { _guard: guard },
        }
    }

    pub(crate) fn from_pg(conn: PoolConnection<Postgres>, key: i64) -> Self {
        Self {
            inner: LockGuardInner::Postgres {
                conn: Some(conn),
                key,
            },
        }
    }

    /// Explicitly unlocks the advisory lock.
    ///
    /// The checked-out connection is closed even after a successful unlock. This ensures a
    /// cancelled release future can never return a connection with a session lock still held.
    pub async fn release(mut self) -> Result<(), StoreError> {
        if let LockGuardInner::Postgres { ref mut conn, key } = self.inner {
            if let Some(mut c) = conn.take() {
                c.close_on_drop();
                unlock_postgres_advisory_lock(&mut c, key).await?;
            }
        }
        Ok(())
    }
}

impl Drop for ProjectLockGuard {
    fn drop(&mut self) {
        if let LockGuardInner::Postgres { ref mut conn, key } = self.inner {
            if let Some(mut c) = conn.take() {
                c.close_on_drop();
                if let Ok(handle) = tokio::runtime::Handle::try_current() {
                    handle.spawn(async move {
                        if let Err(error) = unlock_postgres_advisory_lock(&mut c, key).await {
                            tracing::warn!(
                                %error,
                                %key,
                                "failed to release PostgreSQL advisory lock from drop"
                            );
                        }
                    });
                } else {
                    let raw = c.detach();
                    drop(raw);
                    tracing::warn!(
                        %key,
                        "closing PostgreSQL connection without a runtime while releasing advisory lock"
                    );
                }
            }
        }
    }
}

#[async_trait]
pub trait ProjectStore: Send + Sync {
    async fn save_file_snapshot(&self, snap: &StoredFileSnapshot) -> Result<(), StoreError>;
    async fn load_file_snapshot(
        &self,
        project_id: &str,
        file_path: &str,
    ) -> Result<Option<StoredFileSnapshot>, StoreError>;
    async fn list_projects(&self) -> Result<Vec<String>, StoreError>;
    async fn list_files(&self, project_id: &str) -> Result<Vec<StoredFileSnapshot>, StoreError>;
    async fn replace_trace_links(
        &self,
        project_id: &str,
        links: &[TraceLink],
    ) -> Result<(), StoreError>;
    async fn query_trace_links(&self, project_id: &str)
        -> Result<Vec<StoredTraceEdge>, StoreError>;
    async fn save_project_policy(&self, policy: &StoredProjectPolicy) -> Result<(), StoreError>;
    async fn load_project_policy(
        &self,
        project_id: &str,
    ) -> Result<Option<StoredProjectPolicy>, StoreError>;
    async fn append_audit_log(&self, entry: &AuditLogEntry) -> Result<(), StoreError>;
    async fn query_audit_logs(
        &self,
        project_id: &str,
        limit: usize,
    ) -> Result<Vec<AuditLogEntry>, StoreError>;
}

/// Returns ordered SQLite DDL migrations matching `postgres_migrations()` (`v1`..`v3`).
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
    ]
}

type LocalLockMap = Arc<Mutex<HashMap<(String, String), Arc<Mutex<()>>>>>;

/// SQLite-backed store using ANSI-compatible DDL matching [`PostgresStore`].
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

    async fn migrate(&self) -> Result<(), StoreError> {
        self.migrate_with(sqlite_migrations()).await
    }

    async fn migrate_with(&self, migrations: &[(i32, &[&str])]) -> Result<(), StoreError> {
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

/// Unified database backend automatically selecting [`SqliteStore`] or [`PostgresStore`]
/// from a connection URL (`sqlite:...` vs `postgres://...` / `postgresql://...`).
#[derive(Clone)]
pub enum StoreBackend {
    Sqlite(SqliteStore),
    Postgres(PostgresStore),
}

impl StoreBackend {
    /// Returns `true` if `url` targets PostgreSQL.
    pub fn is_postgres_url(url: &str) -> bool {
        let lower = url.trim().to_ascii_lowercase();
        lower.starts_with("postgres://") || lower.starts_with("postgresql://")
    }

    /// Connects to SQLite or PostgreSQL based on `url`, applying versioned schema migrations.
    pub async fn connect(url: &str, max_connections: u32) -> Result<Self, StoreError> {
        if Self::is_postgres_url(url) {
            Ok(Self::Postgres(
                PostgresStore::connect(url, max_connections).await?,
            ))
        } else {
            Ok(Self::Sqlite(
                SqliteStore::connect_with_max_conns(url, max_connections).await?,
            ))
        }
    }

    pub const fn backend_name(&self) -> &'static str {
        match self {
            Self::Sqlite(_) => "sqlite",
            Self::Postgres(_) => "postgres",
        }
    }

    pub const fn is_postgres(&self) -> bool {
        matches!(self, Self::Postgres(_))
    }

    /// Subscribes to PostgreSQL `LISTEN/NOTIFY` cluster events (`None` on SQLite).
    pub fn subscribe_cluster_events(&self) -> Option<broadcast::Receiver<ClusterEvent>> {
        match self {
            Self::Sqlite(_) => None,
            Self::Postgres(pg) => Some(pg.subscribe_cluster_events()),
        }
    }

    /// Publishes a cluster event (`NOTIFY` on PostgreSQL, no-op on SQLite).
    pub async fn publish_cluster_event(&self, event: &ClusterEvent) -> Result<(), StoreError> {
        match self {
            Self::Sqlite(_) => Ok(()),
            Self::Postgres(pg) => pg.publish_cluster_event(event).await,
        }
    }

    /// Acquires a per-`(project_id, scope)` lock (distributed `pg_advisory_lock` on PostgreSQL,
    /// in-process `Mutex` on SQLite).
    pub async fn acquire_project_lock(
        &self,
        project_id: &str,
        scope: &str,
    ) -> Result<ProjectLockGuard, StoreError> {
        match self {
            Self::Sqlite(sq) => sq.acquire_project_lock(project_id, scope).await,
            Self::Postgres(pg) => pg.acquire_project_lock(project_id, scope).await,
        }
    }

    pub async fn materialize_to_dir(
        &self,
        project_id: &str,
        target_dir: &Path,
    ) -> Result<BTreeMap<String, String>, StoreError> {
        materialize_store_to_dir(self, project_id, target_dir).await
    }

    pub async fn commit_git_snapshot(
        &self,
        project_id: &str,
        repo_dir: &Path,
        message: &str,
    ) -> Result<(String, Vec<String>), StoreError> {
        let guard = self.acquire_project_lock(project_id, "git").await?;
        let res =
            commit_store_git_snapshot_as(self, project_id, repo_dir, message, None, None).await;
        match (res, guard.release().await) {
            (result, Ok(())) => result,
            (Ok(_), Err(error)) => Err(error),
            (Err(error), Err(cleanup)) => Err(combine_store_error(error, cleanup)),
        }
    }

    pub async fn commit_git_snapshot_as(
        &self,
        project_id: &str,
        repo_dir: &Path,
        message: &str,
        author_name: Option<&str>,
        author_email: Option<&str>,
    ) -> Result<(String, Vec<String>), StoreError> {
        let guard = self.acquire_project_lock(project_id, "git").await?;
        let res = commit_store_git_snapshot_as(
            self,
            project_id,
            repo_dir,
            message,
            author_name,
            author_email,
        )
        .await;
        match (res, guard.release().await) {
            (result, Ok(())) => result,
            (Ok(_), Err(error)) => Err(error),
            (Err(error), Err(cleanup)) => Err(combine_store_error(error, cleanup)),
        }
    }
}

impl From<SqliteStore> for StoreBackend {
    fn from(value: SqliteStore) -> Self {
        Self::Sqlite(value)
    }
}

impl From<PostgresStore> for StoreBackend {
    fn from(value: PostgresStore) -> Self {
        Self::Postgres(value)
    }
}

#[async_trait]
impl ProjectStore for StoreBackend {
    async fn save_file_snapshot(&self, snap: &StoredFileSnapshot) -> Result<(), StoreError> {
        match self {
            Self::Sqlite(s) => s.save_file_snapshot(snap).await,
            Self::Postgres(p) => p.save_file_snapshot(snap).await,
        }
    }

    async fn load_file_snapshot(
        &self,
        project_id: &str,
        file_path: &str,
    ) -> Result<Option<StoredFileSnapshot>, StoreError> {
        match self {
            Self::Sqlite(s) => s.load_file_snapshot(project_id, file_path).await,
            Self::Postgres(p) => p.load_file_snapshot(project_id, file_path).await,
        }
    }

    async fn list_projects(&self) -> Result<Vec<String>, StoreError> {
        match self {
            Self::Sqlite(s) => s.list_projects().await,
            Self::Postgres(p) => p.list_projects().await,
        }
    }

    async fn list_files(&self, project_id: &str) -> Result<Vec<StoredFileSnapshot>, StoreError> {
        match self {
            Self::Sqlite(s) => s.list_files(project_id).await,
            Self::Postgres(p) => p.list_files(project_id).await,
        }
    }

    async fn replace_trace_links(
        &self,
        project_id: &str,
        links: &[TraceLink],
    ) -> Result<(), StoreError> {
        match self {
            Self::Sqlite(s) => s.replace_trace_links(project_id, links).await,
            Self::Postgres(p) => p.replace_trace_links(project_id, links).await,
        }
    }

    async fn query_trace_links(
        &self,
        project_id: &str,
    ) -> Result<Vec<StoredTraceEdge>, StoreError> {
        match self {
            Self::Sqlite(s) => s.query_trace_links(project_id).await,
            Self::Postgres(p) => p.query_trace_links(project_id).await,
        }
    }

    async fn save_project_policy(&self, policy: &StoredProjectPolicy) -> Result<(), StoreError> {
        match self {
            Self::Sqlite(s) => s.save_project_policy(policy).await,
            Self::Postgres(p) => p.save_project_policy(policy).await,
        }
    }

    async fn load_project_policy(
        &self,
        project_id: &str,
    ) -> Result<Option<StoredProjectPolicy>, StoreError> {
        match self {
            Self::Sqlite(s) => s.load_project_policy(project_id).await,
            Self::Postgres(p) => p.load_project_policy(project_id).await,
        }
    }

    async fn append_audit_log(&self, entry: &AuditLogEntry) -> Result<(), StoreError> {
        match self {
            Self::Sqlite(s) => s.append_audit_log(entry).await,
            Self::Postgres(p) => p.append_audit_log(entry).await,
        }
    }

    async fn query_audit_logs(
        &self,
        project_id: &str,
        limit: usize,
    ) -> Result<Vec<AuditLogEntry>, StoreError> {
        match self {
            Self::Sqlite(s) => s.query_audit_logs(project_id, limit).await,
            Self::Postgres(p) => p.query_audit_logs(project_id, limit).await,
        }
    }
}

/// Generic Git-ready `.sysml` materializer working over any [`ProjectStore`].
pub async fn materialize_store_to_dir<S: ProjectStore + ?Sized>(
    store: &S,
    project_id: &str,
    target_dir: &Path,
) -> Result<BTreeMap<String, String>, StoreError> {
    let files = store.list_files(project_id).await?;
    let mut written = BTreeMap::new();
    for f in files {
        let dest = target_dir.join(&f.file_path);
        if let Some(parent) = dest.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        tokio::fs::write(&dest, f.content.as_bytes()).await?;
        written.insert(f.file_path, f.content);
    }
    Ok(written)
}

/// Generic pure-`.sysml` Git snapshot committer working over any [`ProjectStore`].
pub async fn commit_store_git_snapshot_as<S: ProjectStore + ?Sized>(
    store: &S,
    project_id: &str,
    repo_dir: &Path,
    message: &str,
    author_name: Option<&str>,
    author_email: Option<&str>,
) -> Result<(String, Vec<String>), StoreError> {
    tokio::fs::create_dir_all(repo_dir).await?;
    if !repo_dir.join(".git").exists() {
        run_git(repo_dir, &["init"]).await?;
        run_git(repo_dir, &["config", "user.name", "Syssur Snapshot Bot"]).await?;
        run_git(repo_dir, &["config", "user.email", "syssur@local"]).await?;
    }

    let written = materialize_store_to_dir(store, project_id, repo_dir).await?;
    let file_list: Vec<String> = written.keys().cloned().collect();
    run_git(repo_dir, &["add", "-A"]).await?;

    let status = run_git(repo_dir, &["status", "--porcelain"]).await?;
    if status.trim().is_empty() {
        let head = run_git(repo_dir, &["rev-parse", "--short", "HEAD"])
            .await
            .unwrap_or_else(|_| "clean".to_string());
        return Ok((head.trim().to_string(), file_list));
    }

    if author_name.is_some() || author_email.is_some() {
        let clean_name = sanitize_git_field(author_name.unwrap_or(""), "Syssur User");
        let clean_email = sanitize_git_field(author_email.unwrap_or(""), "syssur@local");
        let author = format!("{clean_name} <{clean_email}>");
        run_git(repo_dir, &["commit", "--author", &author, "-m", message]).await?;
    } else {
        run_git(repo_dir, &["commit", "-m", message]).await?;
    }
    let sha = run_git(repo_dir, &["rev-parse", "--short", "HEAD"]).await?;
    Ok((sha.trim().to_string(), file_list))
}

fn sanitize_git_field(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| !matches!(c, '\r' | '\n' | '<' | '>'))
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

async fn run_git(repo_dir: &Path, args: &[&str]) -> Result<String, StoreError> {
    let out = tokio::process::Command::new("git")
        .args(args)
        .current_dir(repo_dir)
        .output()
        .await?;
    if !out.status.success() {
        return Err(StoreError::Git(
            String::from_utf8_lossy(&out.stderr).trim().to_string(),
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

#[async_trait]
impl ProjectStore for SqliteStore {
    async fn save_file_snapshot(&self, snap: &StoredFileSnapshot) -> Result<(), StoreError> {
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

    async fn list_projects(&self) -> Result<Vec<String>, StoreError> {
        let rows =
            sqlx::query("SELECT DISTINCT project_id FROM project_files ORDER BY project_id;")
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

#[cfg(test)]
mod tests {
    use super::*;
    use syssur_model::{ElementId, RelationshipKind, Span};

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
        let _ = std::fs::remove_dir_all(&temp_repo);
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
        .fetch_one(&store.pool)
        .await
        .unwrap();
        let ledger_exists: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM schema_migrations WHERE version = ?1;")
                .bind(version)
                .fetch_one(&store.pool)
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
                .fetch_one(&store.pool)
                .await
                .unwrap();
        let row_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM migration_concurrency_test;")
            .fetch_one(&store.pool)
            .await
            .unwrap();
        assert_eq!(ledger_count, 1);
        assert_eq!(row_count, 1);

        store.pool.close().await;
        tokio::fs::remove_file(&db_path).await.unwrap();
    }

    #[tokio::test]
    async fn sqlite_project_lock_serializes_callers() {
        let store = SqliteStore::connect("sqlite::memory:").await.unwrap();
        let first = store
            .acquire_project_lock("concurrent", "git")
            .await
            .unwrap();
        let waiter_store = store.clone();
        let waiter =
            tokio::spawn(
                async move { waiter_store.acquire_project_lock("concurrent", "git").await },
            );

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
        let waiter_store = store.clone();
        let waiter_pid = pid.clone();
        let waiter =
            tokio::spawn(
                async move { waiter_store.acquire_project_lock(&waiter_pid, "git").await },
            );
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
        let ledger_exists: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM schema_migrations WHERE version = $1);",
        )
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
}
