use crate::alm_automation::{AlmRegisteredConnection, AlmSyncRunRecord};
use crate::oslc::{TrsChangeEvent, TrsEventKind, TrsState};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::sync::Mutex as StdMutex;
use std::time::{Duration, Instant};
use syssur_auth::{ProjectPolicyDocument, UserIdentity};
use syssur_collab::ProjectCollab;
use syssur_lang::SysmlEngine;
use syssur_store::forge::ForgePermissionSyncResult;
use syssur_store::{ProjectStore, StoreBackend};
use tokio::sync::mpsc;
use tokio::sync::{watch, Mutex, Notify};
use tokio::task::AbortHandle;
use tracing::warn;

const DEFAULT_CACHE_CAPACITY: usize = 256;
const DEFAULT_CACHE_TTL: Duration = Duration::from_secs(30);
const DEFAULT_TRS_EVENT_LIMIT: usize = 1_000;

/// Messages a WebSocket peer may have outstanding before it is considered stalled.
const PEER_QUEUE_CAPACITY: usize = 1_024;

/// Sending half of a peer's bounded outbound queue.
///
/// Dropping a single CRDT delta would silently desynchronize the peer, so a full queue
/// disconnects it instead. On reconnect, the `Hello` handshake transfers what it missed.
#[derive(Clone)]
pub(crate) struct PeerSender {
    queue: mpsc::Sender<String>,
    disconnect: Arc<Notify>,
}

impl PeerSender {
    pub(crate) fn channel() -> (Self, mpsc::Receiver<String>) {
        Self::with_capacity(PEER_QUEUE_CAPACITY)
    }

    fn with_capacity(capacity: usize) -> (Self, mpsc::Receiver<String>) {
        let (queue, receiver) = mpsc::channel(capacity);
        let sender = Self {
            queue,
            disconnect: Arc::new(Notify::new()),
        };
        (sender, receiver)
    }

    /// Queues `message` without waiting, so one stalled peer cannot delay the others.
    pub(crate) fn send(&self, message: String) {
        match self.queue.try_send(message) {
            Ok(()) => {}
            Err(mpsc::error::TrySendError::Full(_)) => {
                warn!("disconnecting WebSocket peer with a full outbound queue");
                self.disconnect();
            }
            Err(mpsc::error::TrySendError::Closed(_)) => {
                tracing::debug!("discarded message for disconnected peer");
            }
        }
    }

    /// Queues `message`, waiting for space. For the peer's own task answering a bulk request.
    pub(crate) async fn send_waiting(&self, message: String) {
        if self.queue.send(message).await.is_err() {
            tracing::debug!("discarded message for disconnected peer");
        }
    }

    pub(crate) fn disconnect(&self) {
        self.disconnect.notify_one();
    }

    pub(crate) async fn disconnected(&self) {
        self.disconnect.notified().await;
    }
}

#[derive(Clone)]
pub(crate) struct PeerSession {
    pub(crate) user: UserIdentity,
    pub(crate) direct_tx: PeerSender,
}

/// Room files and the graph parsed from them, at one set of CRDT versions.
pub(crate) struct RoomSnapshot {
    pub(crate) versions: BTreeMap<String, Vec<u8>>,
    pub(crate) texts: BTreeMap<String, String>,
    pub(crate) graph: syssur_model::DefinitionGraph,
}

pub(crate) struct RoomState {
    pub(crate) collab: Mutex<ProjectCollab>,
    pub(crate) sessions: Mutex<HashMap<u64, PeerSession>>,
    snapshot: Mutex<Option<Arc<RoomSnapshot>>>,
    next_session_id: AtomicU64,
}

impl RoomState {
    /// Returns the parsed room, re-parsing only after a file's CRDT version has changed.
    ///
    /// Callers must not hold `collab`. Concurrent callers share a single parse.
    pub(crate) async fn snapshot(&self) -> Arc<RoomSnapshot> {
        let mut cached = self.snapshot.lock().await;
        let (versions, texts) = {
            let collab = self.collab.lock().await;
            let versions = collab.encode_versions();
            if let Some(hit) = cached.as_ref().filter(|hit| hit.versions == versions) {
                return hit.clone();
            }
            (versions, collab.snapshot_texts())
        };
        let parse = move || {
            let graph = SysmlEngine::parse_workspace_graph_with_options(
                &texts,
                &BTreeMap::new(),
                &syssur_lang::lint::LintOptions::default(),
            );
            Arc::new(RoomSnapshot {
                versions,
                texts,
                graph,
            })
        };
        let snapshot = match tokio::task::spawn_blocking(parse).await {
            Ok(snapshot) => snapshot,
            Err(err) => match err.try_into_panic() {
                Ok(panic) => std::panic::resume_unwind(panic),
                // Blocking tasks are only cancelled while the runtime shuts down.
                Err(_) => std::future::pending().await,
            },
        };
        *cached = Some(snapshot.clone());
        snapshot
    }
}

#[derive(Clone, Default)]
pub(crate) struct RoomService {
    rooms: Arc<Mutex<HashMap<String, Arc<RoomState>>>>,
}

impl RoomService {
    pub(crate) async fn get(&self, project_id: &str) -> Option<Arc<RoomState>> {
        self.rooms.lock().await.get(project_id).cloned()
    }

    pub(crate) async fn project_ids(&self) -> Vec<String> {
        self.rooms.lock().await.keys().cloned().collect()
    }

    pub(crate) async fn evict(&self, project_id: &str) {
        self.rooms.lock().await.remove(project_id);
    }

    #[cfg(test)]
    pub(crate) async fn len(&self) -> usize {
        self.rooms.lock().await.len()
    }

    pub(crate) async fn get_or_load(
        &self,
        store: &StoreBackend,
        project_id: &str,
    ) -> Result<Arc<RoomState>, String> {
        let mut rooms = self.rooms.lock().await;
        if let Some(existing) = rooms.get(project_id) {
            return Ok(existing.clone());
        }

        let snapshots = store
            .list_files(project_id)
            .await
            .map_err(|err| format!("failed to load room '{project_id}': {err}"))?;
        let mut collab = ProjectCollab::default();
        for snapshot in snapshots {
            if snapshot.crdt_snapshot.is_empty() {
                collab
                    .open_file(&snapshot.file_path, &snapshot.content)
                    .map_err(|err| {
                        format!(
                            "failed to restore '{}' in room '{project_id}': {err}",
                            snapshot.file_path
                        )
                    })?;
            } else {
                collab
                    .import_file_delta(&snapshot.file_path, &snapshot.crdt_snapshot)
                    .map_err(|err| {
                        format!(
                            "failed to restore CRDT for '{}' in room '{project_id}': {err}",
                            snapshot.file_path
                        )
                    })?;
            }
        }

        let room = Arc::new(RoomState {
            collab: Mutex::new(collab),
            sessions: Mutex::new(HashMap::new()),
            snapshot: Mutex::new(None),
            next_session_id: AtomicU64::new(1),
        });
        rooms.insert(project_id.to_string(), room.clone());
        Ok(room)
    }

    #[cfg(test)]
    pub(crate) async fn join(
        &self,
        store: &StoreBackend,
        project_id: &str,
        user: UserIdentity,
        direct_tx: PeerSender,
    ) -> Result<(Arc<RoomState>, u64), String> {
        let room = self.get_or_load(store, project_id).await?;
        Ok(self.join_loaded(project_id, room, user, direct_tx).await)
    }

    pub(crate) async fn join_loaded(
        &self,
        project_id: &str,
        room: Arc<RoomState>,
        user: UserIdentity,
        direct_tx: PeerSender,
    ) -> (Arc<RoomState>, u64) {
        let mut rooms = self.rooms.lock().await;
        let active = rooms.entry(project_id.to_string()).or_insert(room).clone();
        let session_id = active.next_session_id.fetch_add(1, Ordering::Relaxed);
        active
            .sessions
            .lock()
            .await
            .insert(session_id, PeerSession { user, direct_tx });
        (active, session_id)
    }

    pub(crate) async fn leave(
        &self,
        project_id: &str,
        room: &Arc<RoomState>,
        session_id: u64,
    ) -> bool {
        let mut rooms = self.rooms.lock().await;
        let is_active_room = rooms
            .get(project_id)
            .is_some_and(|active| Arc::ptr_eq(active, room));
        if !is_active_room {
            room.sessions.lock().await.remove(&session_id);
            return false;
        }

        room.sessions.lock().await.remove(&session_id);
        let is_empty = room.sessions.lock().await.is_empty();
        if is_empty {
            rooms.remove(project_id);
        }
        is_empty
    }
}

#[derive(Clone)]
struct CacheEntry<T> {
    value: T,
    inserted_at: Instant,
}

struct BoundedCache<T> {
    entries: HashMap<String, CacheEntry<T>>,
    capacity: usize,
    ttl: Duration,
}

impl<T: Clone> BoundedCache<T> {
    fn new(capacity: usize, ttl: Duration) -> Self {
        Self {
            entries: HashMap::new(),
            capacity: capacity.max(1),
            ttl,
        }
    }

    fn get(&mut self, key: &str) -> Option<T> {
        let expired = self
            .entries
            .get(key)
            .is_some_and(|entry| entry.inserted_at.elapsed() >= self.ttl);
        if expired {
            self.entries.remove(key);
            return None;
        }
        self.entries.get(key).map(|entry| entry.value.clone())
    }

    fn insert(&mut self, key: String, value: T) {
        if !self.entries.contains_key(&key) && self.entries.len() >= self.capacity {
            self.evict_oldest();
        }
        self.entries.insert(
            key,
            CacheEntry {
                value,
                inserted_at: Instant::now(),
            },
        );
    }

    fn evict_oldest(&mut self) {
        if let Some(oldest) = self
            .entries
            .iter()
            .min_by_key(|(_, entry)| entry.inserted_at)
            .map(|(key, _)| key.clone())
        {
            self.entries.remove(&oldest);
        }
    }

    fn remove(&mut self, key: &str) {
        self.entries.remove(key);
    }

    fn clear(&mut self) {
        self.entries.clear();
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }
}

struct PolicyServiceState {
    policies: Mutex<BoundedCache<Option<ProjectPolicyDocument>>>,
    permissions: Mutex<HashMap<String, ForgePermissionSyncResult>>,
}

#[derive(Clone)]
pub(crate) struct PolicyService {
    inner: Arc<PolicyServiceState>,
}

impl Default for PolicyService {
    fn default() -> Self {
        Self::new(DEFAULT_CACHE_CAPACITY, DEFAULT_CACHE_TTL)
    }
}

impl PolicyService {
    fn new(capacity: usize, ttl: Duration) -> Self {
        Self {
            inner: Arc::new(PolicyServiceState {
                policies: Mutex::new(BoundedCache::new(capacity, ttl)),
                permissions: Mutex::new(HashMap::new()),
            }),
        }
    }

    pub(crate) async fn get_policy(
        &self,
        project_id: &str,
    ) -> Option<Option<ProjectPolicyDocument>> {
        self.inner.policies.lock().await.get(project_id)
    }

    pub(crate) async fn put_policy(&self, project_id: &str, policy: Option<ProjectPolicyDocument>) {
        self.inner
            .policies
            .lock()
            .await
            .insert(project_id.to_string(), policy);
    }

    pub(crate) async fn invalidate_policy(&self, project_id: &str) {
        self.inner.policies.lock().await.remove(project_id);
    }

    pub(crate) async fn clear_policies(&self) {
        self.inner.policies.lock().await.clear();
    }

    #[cfg(test)]
    pub(crate) async fn policy_len(&self) -> usize {
        self.inner.policies.lock().await.len()
    }

    pub(crate) async fn get_permissions(
        &self,
        project_id: &str,
    ) -> Option<ForgePermissionSyncResult> {
        self.inner.permissions.lock().await.get(project_id).cloned()
    }

    pub(crate) async fn put_permissions(
        &self,
        project_id: &str,
        permissions: ForgePermissionSyncResult,
    ) {
        self.inner
            .permissions
            .lock()
            .await
            .insert(project_id.to_string(), permissions);
    }
}

#[derive(Clone)]
pub(crate) struct TrsService {
    inner: Arc<Mutex<HashMap<String, TrsState>>>,
    event_limit: usize,
}

impl Default for TrsService {
    fn default() -> Self {
        Self::new(DEFAULT_TRS_EVENT_LIMIT)
    }
}

impl TrsService {
    fn new(event_limit: usize) -> Self {
        Self {
            inner: Arc::new(Mutex::new(HashMap::new())),
            event_limit: event_limit.max(1),
        }
    }

    pub(crate) async fn contains(&self, project_id: &str) -> bool {
        self.inner.lock().await.contains_key(project_id)
    }

    pub(crate) async fn record(&self, project_id: &str, next_map: BTreeMap<String, String>) {
        let mut all = self.inner.lock().await;
        let entry = all.entry(project_id.to_string()).or_default();
        for (uuid, iri) in &next_map {
            entry.next_order += 1;
            let kind = if entry.known_resources.contains_key(uuid) {
                TrsEventKind::Modification
            } else {
                TrsEventKind::Creation
            };
            entry.events.push_back(TrsChangeEvent {
                id: format!("urn:syssur:trs:{project_id}:{}", entry.next_order),
                changed_iri: iri.clone(),
                order: entry.next_order,
                kind,
            });
        }
        let deleted: Vec<_> = entry
            .known_resources
            .iter()
            .filter(|(uuid, _)| !next_map.contains_key(*uuid))
            .map(|(_, iri)| iri.clone())
            .collect();
        for iri in deleted {
            entry.next_order += 1;
            entry.events.push_back(TrsChangeEvent {
                id: format!("urn:syssur:trs:{project_id}:{}", entry.next_order),
                changed_iri: iri,
                order: entry.next_order,
                kind: TrsEventKind::Deletion,
            });
        }
        entry.known_resources = next_map;
        while entry.events.len() > self.event_limit {
            entry.events.pop_front();
        }
    }

    pub(crate) async fn event_count(&self, project_id: &str) -> usize {
        self.inner
            .lock()
            .await
            .get(project_id)
            .map_or(0, |state| state.events.len())
    }

    pub(crate) async fn cutoff_event(&self, project_id: &str) -> Option<String> {
        self.inner
            .lock()
            .await
            .get(project_id)
            .and_then(|state| state.events.back().map(|event| event.id.clone()))
    }

    pub(crate) async fn events(&self, project_id: &str) -> Vec<TrsChangeEvent> {
        self.inner
            .lock()
            .await
            .get(project_id)
            .map(|state| state.events.iter().cloned().collect())
            .unwrap_or_default()
    }
}

#[derive(Default)]
struct AlmServiceState {
    registry: HashMap<(String, String), AlmRegisteredConnection>,
    runs: VecDeque<AlmSyncRunRecord>,
}

type AlmSyncLockKey = (String, String);
type AlmSyncLockMap = HashMap<AlmSyncLockKey, std::sync::Weak<Mutex<()>>>;
type SharedAlmSyncLockMap = Arc<StdMutex<AlmSyncLockMap>>;

#[derive(Clone, Default)]
pub(crate) struct AlmService {
    inner: Arc<Mutex<AlmServiceState>>,
    sync_locks: SharedAlmSyncLockMap,
}

struct AlmSyncLockCleanup {
    key: AlmSyncLockKey,
    locks: SharedAlmSyncLockMap,
}

impl Drop for AlmSyncLockCleanup {
    fn drop(&mut self) {
        let mut locks = self.locks.lock().unwrap_or_else(|err| err.into_inner());
        let is_idle = locks
            .get(&self.key)
            .is_none_or(|entry| entry.strong_count() == 0);
        if is_idle {
            locks.remove(&self.key);
        }
    }
}

impl AlmService {
    pub(crate) fn with_registry(
        registry: HashMap<(String, String), AlmRegisteredConnection>,
    ) -> Self {
        Self {
            inner: Arc::new(Mutex::new(AlmServiceState {
                registry,
                ..AlmServiceState::default()
            })),
            sync_locks: Arc::new(StdMutex::new(HashMap::new())),
        }
    }

    pub(crate) async fn registration(
        &self,
        project_id: &str,
        connection: &str,
    ) -> Option<AlmRegisteredConnection> {
        self.inner
            .lock()
            .await
            .registry
            .get(&(project_id.to_string(), connection.to_string()))
            .cloned()
    }

    pub(crate) async fn registrations(&self) -> Vec<AlmRegisteredConnection> {
        self.inner.lock().await.registry.values().cloned().collect()
    }

    pub(crate) async fn register(
        &self,
        project_id: &str,
        connection: &str,
        entry: AlmRegisteredConnection,
    ) {
        self.inner
            .lock()
            .await
            .registry
            .insert((project_id.to_string(), connection.to_string()), entry);
    }

    pub(crate) async fn remove_registration(&self, project_id: &str, connection: &str) -> bool {
        self.inner
            .lock()
            .await
            .registry
            .remove(&(project_id.to_string(), connection.to_string()))
            .is_some()
    }

    pub(crate) async fn mark_run(&self, project_id: &str, connection: &str, timestamp: u64) {
        if let Some(entry) = self
            .inner
            .lock()
            .await
            .registry
            .get_mut(&(project_id.to_string(), connection.to_string()))
        {
            entry.last_run_unix = Some(timestamp);
        }
    }

    pub(crate) async fn record_run(&self, record: AlmSyncRunRecord, limit: usize) {
        let mut inner = self.inner.lock().await;
        inner.runs.push_front(record);
        inner.runs.truncate(limit.max(1));
    }

    pub(crate) async fn runs(&self) -> Vec<AlmSyncRunRecord> {
        self.inner.lock().await.runs.iter().cloned().collect()
    }

    pub(crate) async fn with_sync_lock<F, Fut, T>(
        &self,
        project_id: &str,
        connection: &str,
        operation: F,
    ) -> T
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = T>,
    {
        let key = (project_id.to_string(), connection.to_string());
        let lock = {
            let mut locks = self
                .sync_locks
                .lock()
                .unwrap_or_else(|err| err.into_inner());
            if let Some(active) = locks.get(&key).and_then(std::sync::Weak::upgrade) {
                active
            } else {
                let lock = Arc::new(Mutex::new(()));
                locks.insert(key.clone(), Arc::downgrade(&lock));
                lock
            }
        };
        let cleanup = AlmSyncLockCleanup {
            key,
            locks: self.sync_locks.clone(),
        };
        let guard = lock.lock_owned().await;
        let result = operation().await;
        drop(guard);
        drop(cleanup);
        result
    }

    #[cfg(test)]
    pub(crate) fn sync_lock_count(&self) -> usize {
        self.sync_locks
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .len()
    }
}

struct BackgroundTaskEntry {
    name: String,
    supervisor: AbortHandle,
    child: AbortHandle,
}

struct BackgroundTaskState {
    shutdown: watch::Sender<bool>,
    next_id: AtomicU64,
    tasks: StdMutex<HashMap<u64, BackgroundTaskEntry>>,
}

#[derive(Clone, Default)]
pub(crate) struct BackgroundTasks {
    inner: Arc<BackgroundTaskState>,
}

impl Default for BackgroundTaskState {
    fn default() -> Self {
        let (shutdown, _) = watch::channel(false);
        Self {
            shutdown,
            next_id: AtomicU64::new(1),
            tasks: StdMutex::new(HashMap::new()),
        }
    }
}

pub(crate) struct BackgroundTaskHandle {
    id: u64,
    weak: std::sync::Weak<BackgroundTaskState>,
}

impl BackgroundTaskHandle {
    pub(crate) fn abort(self) {
        let Some(inner) = self.weak.upgrade() else {
            return;
        };
        let entry = inner
            .tasks
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .remove(&self.id);
        if let Some(entry) = entry {
            entry.child.abort();
            entry.supervisor.abort();
        }
    }
}

impl BackgroundTasks {
    pub(crate) fn spawn<F>(&self, name: impl Into<String>, future: F) -> BackgroundTaskHandle
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let name = name.into();
        let id = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        let mut shutdown = self.inner.shutdown.subscribe();
        let child = tokio::spawn(future);
        let child_abort = child.abort_handle();
        let (start_tx, start_rx) = tokio::sync::oneshot::channel();
        let weak = Arc::downgrade(&self.inner);
        let task_name = name.clone();
        let tracked_child_abort = child_abort.clone();
        let supervisor = tokio::spawn(async move {
            let _ = start_rx.await;
            tokio::select! {
                result = child => {
                    match result {
                        Ok(()) => tracing::debug!(task = %task_name, "background task completed"),
                        Err(err) if err.is_cancelled() => tracing::debug!(task = %task_name, "background task cancelled"),
                        Err(err) => tracing::error!(task = %task_name, error = %err, "background task failed"),
                    }
                }
                _ = shutdown.changed() => {
                    if *shutdown.borrow() {
                        child_abort.abort();
                    }
                }
            }
            if let Some(inner) = weak.upgrade() {
                inner
                    .tasks
                    .lock()
                    .unwrap_or_else(|err| err.into_inner())
                    .remove(&id);
            }
        });
        let supervisor_abort = supervisor.abort_handle();
        self.inner
            .tasks
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .insert(
                id,
                BackgroundTaskEntry {
                    name,
                    supervisor: supervisor_abort,
                    child: tracked_child_abort,
                },
            );
        let _ = start_tx.send(());
        BackgroundTaskHandle {
            id,
            weak: Arc::downgrade(&self.inner),
        }
    }

    pub(crate) async fn shutdown(&self) {
        self.inner.shutdown.send_replace(true);
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while self.active_count() != 0 && tokio::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let remaining: Vec<_> = self
            .inner
            .tasks
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .drain()
            .map(|(_, entry)| entry)
            .collect();
        for entry in remaining {
            tracing::warn!(task = %entry.name, "aborting background task during shutdown");
            entry.child.abort();
            entry.supervisor.abort();
        }
    }

    pub(crate) fn active_count(&self) -> usize {
        self.inner
            .tasks
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use syssur_store::SqliteStore;

    #[tokio::test]
    async fn concurrent_room_joins_share_state_and_last_disconnect_evicts() {
        let store: StoreBackend = SqliteStore::connect("sqlite::memory:")
            .await
            .unwrap()
            .into();
        let rooms = RoomService::default();
        let mut joins = Vec::new();
        for index in 0..8 {
            let rooms = rooms.clone();
            let store = store.clone();
            joins.push(tokio::spawn(async move {
                let (sender, _receiver) = PeerSender::channel();
                let mut user = UserIdentity::anonymous();
                user.subject = format!("user-{index}");
                rooms.join(&store, "shared", user, sender).await.unwrap()
            }));
        }

        let mut sessions = Vec::new();
        for join in joins {
            sessions.push(join.await.unwrap());
        }
        assert_eq!(rooms.len().await, 1);
        assert!(sessions
            .iter()
            .all(|(room, _)| Arc::ptr_eq(room, &sessions[0].0)));
        assert_eq!(sessions[0].0.sessions.lock().await.len(), 8);

        for (room, session_id) in sessions.iter().take(7) {
            assert!(!rooms.leave("shared", room, *session_id).await);
        }
        assert!(rooms.leave("shared", &sessions[7].0, sessions[7].1).await);
        assert_eq!(rooms.len().await, 0);
    }

    #[tokio::test]
    async fn full_peer_queue_requests_disconnect_instead_of_growing() {
        let (sender, mut receiver) = PeerSender::with_capacity(2);
        for index in 0..3 {
            sender.send(index.to_string());
        }
        tokio::time::timeout(Duration::from_secs(1), sender.disconnected())
            .await
            .expect("overflow should request a disconnect");
        assert_eq!(receiver.recv().await.as_deref(), Some("0"));
        assert_eq!(receiver.recv().await.as_deref(), Some("1"));
        assert!(receiver.try_recv().is_err());
    }

    #[tokio::test]
    async fn room_snapshot_is_reused_until_a_file_changes() {
        let store: StoreBackend = SqliteStore::connect("sqlite::memory:")
            .await
            .unwrap()
            .into();
        let room = RoomService::default()
            .get_or_load(&store, "cached")
            .await
            .unwrap();
        room.collab
            .lock()
            .await
            .open_file("a.sysml", "package A;")
            .unwrap();

        let first = room.snapshot().await;
        assert!(Arc::ptr_eq(&first, &room.snapshot().await));

        room.collab
            .lock()
            .await
            .set_file_text("a.sysml", "package B;")
            .unwrap();
        let second = room.snapshot().await;
        assert_eq!(second.texts["a.sysml"], "package B;");
        assert!(second.graph.packages.values().any(|p| p.name == "B"));
        assert!(!second.graph.packages.values().any(|p| p.name == "A"));
    }

    #[tokio::test]
    async fn permissions_outlive_policy_cache_ttl() {
        let policies = PolicyService::new(2, Duration::from_millis(1));
        let result = ForgePermissionSyncResult {
            forge: syssur_store::forge::ForgeKind::GitHub,
            repo: "org/repo".into(),
            api_base_url: "https://api.github.com".into(),
            synced_at_unix: 1,
            members: Vec::new(),
            policy_for_user: None,
        };
        policies.put_permissions("project", result.clone()).await;
        policies
            .put_policy("project", Some(ProjectPolicyDocument::default()))
            .await;

        tokio::time::sleep(Duration::from_millis(5)).await;

        assert_eq!(policies.get_permissions("project").await, Some(result));
        assert_eq!(policies.get_policy("project").await, None);
    }

    #[tokio::test]
    async fn policy_cache_expires_and_evicts_oldest_entry() {
        let policies = PolicyService::new(2, Duration::from_millis(20));
        policies.put_policy("one", None).await;
        tokio::time::sleep(Duration::from_millis(2)).await;
        policies.put_policy("two", None).await;
        policies.put_policy("three", None).await;
        assert_eq!(policies.policy_len().await, 2);
        assert!(policies.get_policy("one").await.is_none());
        assert!(policies.get_policy("two").await.is_some());

        tokio::time::sleep(Duration::from_millis(25)).await;
        assert!(policies.get_policy("two").await.is_none());
        assert!(policies.get_policy("three").await.is_none());
    }

    #[tokio::test]
    async fn trs_service_bounds_event_history() {
        let trs = TrsService::new(2);
        for revision in 0..3 {
            trs.record(
                "project",
                BTreeMap::from([(
                    format!("resource-{revision}"),
                    format!("urn:resource-{revision}"),
                )]),
            )
            .await;
        }
        assert_eq!(trs.event_count("project").await, 2);
        let events = trs.events("project").await;
        assert_eq!(events.last().map(|event| event.order), Some(5));
    }

    #[tokio::test]
    async fn alm_sync_locks_serialize_without_retaining_idle_keys() {
        use std::sync::atomic::AtomicUsize;

        let alm = AlmService::default();
        let active = Arc::new(AtomicUsize::new(0));
        let maximum = Arc::new(AtomicUsize::new(0));
        let barrier = Arc::new(tokio::sync::Barrier::new(4));
        let mut tasks = Vec::new();
        for _ in 0..4 {
            let alm = alm.clone();
            let active = active.clone();
            let maximum = maximum.clone();
            let barrier = barrier.clone();
            tasks.push(tokio::spawn(async move {
                barrier.wait().await;
                alm.with_sync_lock("project", "connection", || async move {
                    let current = active.fetch_add(1, Ordering::SeqCst) + 1;
                    maximum.fetch_max(current, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(5)).await;
                    active.fetch_sub(1, Ordering::SeqCst);
                })
                .await;
            }));
        }
        for task in tasks {
            task.await.unwrap();
        }
        assert_eq!(maximum.load(Ordering::SeqCst), 1);
        assert_eq!(alm.sync_lock_count(), 0);
    }

    #[tokio::test]
    async fn cancelled_alm_operation_releases_and_forgets_its_lock() {
        let alm = AlmService::default();
        let started = Arc::new(tokio::sync::Notify::new());
        let started_in_task = started.clone();
        let task_alm = alm.clone();
        let task = tokio::spawn(async move {
            task_alm
                .with_sync_lock("project", "connection", || async move {
                    started_in_task.notify_one();
                    std::future::pending::<()>().await;
                })
                .await;
        });
        started.notified().await;
        assert_eq!(alm.sync_lock_count(), 1);
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
        assert_eq!(alm.sync_lock_count(), 0);
    }

    #[tokio::test]
    async fn background_tasks_are_cancelled_on_shutdown() {
        let tasks = BackgroundTasks::default();
        tasks.spawn("pending", async {
            std::future::pending::<()>().await;
        });
        assert_eq!(tasks.active_count(), 1);
        tasks.shutdown().await;
        assert_eq!(tasks.active_count(), 0);
    }
}
