//! Persistence abstraction (`ProjectStore`) with dual SQLite (`SqliteStore`) and
//! PostgreSQL (`PostgresStore`) backends behind [`StoreBackend`], versioned SQL
//! migrations (`v1`..`v4`), multi-replica PostgreSQL `LISTEN/NOTIFY` & distributed
//! `pg_advisory_lock` support, pure `.sysml` Git-ready directory materialization,
//! cross-repository pinned Git-revision SysML v2 dependency resolution, and
//! GitHub/GitLab/Gitea permission synchronization.

pub mod forge;
mod git;
pub mod git_deps;
pub mod postgres;
mod sqlite;

#[cfg(test)]
mod tests;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use sqlx::pool::PoolConnection;
use sqlx::Postgres;
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use syssur_model::TraceLink;
use thiserror::Error;
use tokio::sync::{broadcast, OwnedMutexGuard};

pub use git::{commit_store_git_snapshot_as, materialize_store_to_dir};
pub use postgres::{advisory_lock_key, postgres_migrations, PostgresStore, PG_CLUSTER_CHANNEL};
pub use sqlite::{sqlite_migrations, SqliteStore};

#[cfg(test)]
pub(crate) use git::run_git;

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
    #[error("invalid store mutation: {0}")]
    InvalidMutation(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectMutation {
    pub project_id: String,
    pub file_upserts: Vec<StoredFileSnapshot>,
    pub file_deletes: Vec<String>,
    pub api_upserts: Vec<StoredApiRecord>,
    pub api_deletes: Vec<(String, String)>,
    pub delete_project: bool,
}

impl ProjectMutation {
    pub fn validate(&self) -> Result<(), StoreError> {
        for file_path in self
            .file_upserts
            .iter()
            .map(|snapshot| snapshot.file_path.as_str())
            .chain(self.file_deletes.iter().map(String::as_str))
        {
            validate_project_file_path(file_path)?;
        }
        if self
            .file_upserts
            .iter()
            .any(|snapshot| snapshot.project_id != self.project_id)
            || self
                .api_upserts
                .iter()
                .any(|record| record.project_id != self.project_id)
        {
            return Err(StoreError::InvalidMutation(
                "mutation records must belong to the mutation project".to_string(),
            ));
        }
        Ok(())
    }
}

pub fn validate_project_file_path(file_path: &str) -> Result<(), StoreError> {
    let path = Path::new(file_path);
    let valid = !file_path.is_empty()
        && !file_path.contains('\\')
        && !path.is_absolute()
        && path.components().all(|component| {
            matches!(component, Component::Normal(_) | Component::CurDir)
                && !matches!(component, Component::Normal(name) if name == ".git")
        });
    if valid {
        Ok(())
    } else {
        Err(StoreError::InvalidMutation(format!(
            "invalid project file path '{file_path}'"
        )))
    }
}

/// Resolves the Git working directory of `project_id` below `root`.
///
/// Project IDs arrive percent-decoded from request paths, so `..` or absolute
/// segments must not be able to select a repository outside `root`.
pub fn project_repo_dir(root: &Path, project_id: &str) -> Result<PathBuf, StoreError> {
    let contained = validate_project_file_path(project_id).is_ok()
        && Path::new(project_id)
            .components()
            .all(|component| matches!(component, Component::Normal(_)));
    if contained {
        Ok(root.join(project_id))
    } else {
        Err(StoreError::InvalidMutation(format!(
            "invalid project id {project_id:?}"
        )))
    }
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
pub struct StoredApiRecord {
    pub project_id: String,
    pub collection: String,
    pub record_id: String,
    pub record_json: String,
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
    async fn mutate_project(&self, mutation: &ProjectMutation) -> Result<(), StoreError>;
    async fn save_file_snapshot(&self, snap: &StoredFileSnapshot) -> Result<(), StoreError>;
    async fn load_file_snapshot(
        &self,
        project_id: &str,
        file_path: &str,
    ) -> Result<Option<StoredFileSnapshot>, StoreError>;
    async fn delete_file_snapshot(
        &self,
        project_id: &str,
        file_path: &str,
    ) -> Result<(), StoreError>;
    async fn list_projects(&self) -> Result<Vec<String>, StoreError>;
    async fn list_files(&self, project_id: &str) -> Result<Vec<StoredFileSnapshot>, StoreError>;
    async fn save_api_record(&self, record: &StoredApiRecord) -> Result<(), StoreError>;
    async fn load_api_record(
        &self,
        project_id: &str,
        collection: &str,
        record_id: &str,
    ) -> Result<Option<StoredApiRecord>, StoreError>;
    async fn list_api_records(
        &self,
        project_id: &str,
        collection: &str,
    ) -> Result<Vec<StoredApiRecord>, StoreError>;
    async fn list_api_collections(&self, project_id: &str) -> Result<Vec<String>, StoreError>;
    async fn delete_api_record(
        &self,
        project_id: &str,
        collection: &str,
        record_id: &str,
    ) -> Result<(), StoreError>;
    async fn delete_project(&self, project_id: &str) -> Result<(), StoreError>;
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

/// Unified database backend automatically selecting [`SqliteStore`] or [`PostgresStore`]
/// from a connection URL (`sqlite:...` vs `postgres://...` / `postgresql://...`).
#[derive(Clone)]
pub enum StoreBackend {
    Sqlite(SqliteStore),
    Postgres(PostgresStore),
}

/// Lock scope implemented by a [`StoreBackend`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectLockScope {
    /// One process only; suitable for a local single-replica server.
    ProcessLocal,
    /// Shared across every PostgreSQL-connected replica.
    DistributedPostgres,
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

    /// Returns whether this backend provides a multi-replica event subscription.
    ///
    /// SQLite intentionally has no cross-process event transport; callers must reconcile from
    /// durable snapshots at connection startup.
    pub const fn supports_cluster_events(&self) -> bool {
        self.is_postgres()
    }

    /// Describes the locking guarantee behind [`StoreBackend::acquire_project_lock`].
    pub const fn project_lock_scope(&self) -> ProjectLockScope {
        match self {
            Self::Sqlite(_) => ProjectLockScope::ProcessLocal,
            Self::Postgres(_) => ProjectLockScope::DistributedPostgres,
        }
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
    async fn mutate_project(&self, mutation: &ProjectMutation) -> Result<(), StoreError> {
        match self {
            Self::Sqlite(s) => s.mutate_project(mutation).await,
            Self::Postgres(p) => p.mutate_project(mutation).await,
        }
    }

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

    async fn delete_file_snapshot(
        &self,
        project_id: &str,
        file_path: &str,
    ) -> Result<(), StoreError> {
        match self {
            Self::Sqlite(s) => s.delete_file_snapshot(project_id, file_path).await,
            Self::Postgres(p) => p.delete_file_snapshot(project_id, file_path).await,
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

    async fn save_api_record(&self, record: &StoredApiRecord) -> Result<(), StoreError> {
        match self {
            Self::Sqlite(s) => s.save_api_record(record).await,
            Self::Postgres(p) => p.save_api_record(record).await,
        }
    }

    async fn load_api_record(
        &self,
        project_id: &str,
        collection: &str,
        record_id: &str,
    ) -> Result<Option<StoredApiRecord>, StoreError> {
        match self {
            Self::Sqlite(s) => s.load_api_record(project_id, collection, record_id).await,
            Self::Postgres(p) => p.load_api_record(project_id, collection, record_id).await,
        }
    }

    async fn list_api_records(
        &self,
        project_id: &str,
        collection: &str,
    ) -> Result<Vec<StoredApiRecord>, StoreError> {
        match self {
            Self::Sqlite(s) => s.list_api_records(project_id, collection).await,
            Self::Postgres(p) => p.list_api_records(project_id, collection).await,
        }
    }

    async fn list_api_collections(&self, project_id: &str) -> Result<Vec<String>, StoreError> {
        match self {
            Self::Sqlite(s) => s.list_api_collections(project_id).await,
            Self::Postgres(p) => p.list_api_collections(project_id).await,
        }
    }

    async fn delete_api_record(
        &self,
        project_id: &str,
        collection: &str,
        record_id: &str,
    ) -> Result<(), StoreError> {
        match self {
            Self::Sqlite(s) => s.delete_api_record(project_id, collection, record_id).await,
            Self::Postgres(p) => p.delete_api_record(project_id, collection, record_id).await,
        }
    }

    async fn delete_project(&self, project_id: &str) -> Result<(), StoreError> {
        match self {
            Self::Sqlite(s) => s.delete_project(project_id).await,
            Self::Postgres(p) => p.delete_project(project_id).await,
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
