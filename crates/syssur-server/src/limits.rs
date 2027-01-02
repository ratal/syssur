//! Runtime admission and deadline policy for expensive server work.
//!
//! Limits are cloned into every [`AppState`](crate::AppState), but the underlying semaphores
//! are shared. Blocking work retains its permit until the blocking task actually exits, even
//! if the HTTP waiter has already timed out.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;
use thiserror::Error;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

const DEFAULT_BODY_LIMIT_BYTES: usize = 64 * 1024 * 1024;
const DEFAULT_COMPUTE_CONCURRENCY: usize = 4;
const DEFAULT_NETWORK_CONCURRENCY: usize = 8;
const DEFAULT_COMPUTE_TIMEOUT_SECS: u64 = 120;
const DEFAULT_NETWORK_TIMEOUT_SECS: u64 = 60;

/// Shared resource pool selected for one operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WorkKind {
    /// Parsing, verification, FMU and solver work.
    Compute,
    /// ALM, Forge, and dependency/network fetches.
    Network,
}

impl WorkKind {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Compute => "compute",
            Self::Network => "network",
        }
    }
}

/// A classified failure before or while running admitted work.
#[derive(Debug, Error)]
pub(crate) enum WorkRunError {
    /// The non-queueing resource pool is already at capacity.
    #[error("{kind} work is over capacity")]
    Busy { kind: &'static str },
    /// The request stopped waiting for its worker result.
    #[error("{kind} work exceeded {timeout_seconds} second deadline")]
    TimedOut {
        kind: &'static str,
        timeout_seconds: u64,
    },
    /// A blocking worker did not join normally.
    #[error("blocking worker failed: {0}")]
    Worker(#[from] tokio::task::JoinError),
}

/// Environment-driven limits for HTTP bodies and expensive operations.
#[derive(Clone, Debug)]
pub(crate) struct ServerRuntimeLimits {
    body_limit_bytes: usize,
    compute: Arc<Semaphore>,
    network: Arc<Semaphore>,
    compute_timeout: Duration,
    network_timeout: Duration,
}

impl Default for ServerRuntimeLimits {
    fn default() -> Self {
        Self::new(
            DEFAULT_BODY_LIMIT_BYTES,
            DEFAULT_COMPUTE_CONCURRENCY,
            DEFAULT_NETWORK_CONCURRENCY,
            DEFAULT_COMPUTE_TIMEOUT_SECS,
            DEFAULT_NETWORK_TIMEOUT_SECS,
        )
    }
}

impl ServerRuntimeLimits {
    /// Builds limits with explicit values, used by tests and runtime construction.
    pub(crate) fn new(
        body_limit_bytes: usize,
        compute_concurrency: usize,
        network_concurrency: usize,
        compute_timeout_secs: u64,
        network_timeout_secs: u64,
    ) -> Self {
        Self {
            body_limit_bytes: body_limit_bytes.max(1),
            compute: Arc::new(Semaphore::new(compute_concurrency.max(1))),
            network: Arc::new(Semaphore::new(network_concurrency.max(1))),
            compute_timeout: Duration::from_secs(compute_timeout_secs.max(1)),
            network_timeout: Duration::from_secs(network_timeout_secs.max(1)),
        }
    }

    /// Loads documented `SYSSUR_*` limits without silently accepting malformed values.
    pub(crate) fn from_env() -> Result<Self, String> {
        Ok(Self::new(
            env_usize("SYSSUR_HTTP_BODY_LIMIT_BYTES", DEFAULT_BODY_LIMIT_BYTES)?,
            env_usize("SYSSUR_COMPUTE_CONCURRENCY", DEFAULT_COMPUTE_CONCURRENCY)?,
            env_usize("SYSSUR_NETWORK_CONCURRENCY", DEFAULT_NETWORK_CONCURRENCY)?,
            env_u64("SYSSUR_COMPUTE_TIMEOUT_SECS", DEFAULT_COMPUTE_TIMEOUT_SECS)?,
            env_u64("SYSSUR_NETWORK_TIMEOUT_SECS", DEFAULT_NETWORK_TIMEOUT_SECS)?,
        ))
    }

    pub(crate) fn body_limit_bytes(&self) -> usize {
        self.body_limit_bytes
    }

    pub(crate) async fn run_async<F, T>(
        &self,
        kind: WorkKind,
        operation: F,
    ) -> Result<T, WorkRunError>
    where
        F: Future<Output = T>,
    {
        let _permit = self.acquire(kind)?;
        match tokio::time::timeout(self.timeout(kind), operation).await {
            Ok(result) => Ok(result),
            Err(_) => Err(WorkRunError::TimedOut {
                kind: kind.label(),
                timeout_seconds: self.timeout(kind).as_secs(),
            }),
        }
    }

    /// Runs an OS-thread task while retaining the semaphore permit for the full task lifetime.
    ///
    /// A timed-out caller drops only the `JoinHandle`; Tokio cannot abort the blocking closure.
    /// The closure still owns `_permit`, so capacity remains consumed until it exits.
    pub(crate) async fn run_blocking<F, T>(
        &self,
        kind: WorkKind,
        operation: F,
    ) -> Result<T, WorkRunError>
    where
        F: FnOnce() -> T + Send + 'static,
        T: Send + 'static,
    {
        let permit = self.acquire(kind)?;
        let worker = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            operation()
        });
        match tokio::time::timeout(self.timeout(kind), worker).await {
            Ok(Ok(result)) => Ok(result),
            Ok(Err(error)) => Err(WorkRunError::Worker(error)),
            Err(_) => Err(WorkRunError::TimedOut {
                kind: kind.label(),
                timeout_seconds: self.timeout(kind).as_secs(),
            }),
        }
    }

    /// Runs side-effecting blocking work to a real terminal result.
    ///
    /// This variant deliberately has no caller deadline: a timeout response would leave the
    /// operation ambiguous while native or remote side effects continue. The operation still
    /// holds its non-queueing admission permit until completion.
    pub(crate) async fn run_blocking_durable<F, T>(
        &self,
        kind: WorkKind,
        operation: F,
    ) -> Result<T, WorkRunError>
    where
        F: FnOnce() -> T + Send + 'static,
        T: Send + 'static,
    {
        let permit = self.acquire(kind)?;
        let worker = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            operation()
        });
        worker.await.map_err(WorkRunError::Worker)
    }

    fn acquire(&self, kind: WorkKind) -> Result<OwnedSemaphorePermit, WorkRunError> {
        let semaphore = match kind {
            WorkKind::Compute => &self.compute,
            WorkKind::Network => &self.network,
        };
        semaphore
            .clone()
            .try_acquire_owned()
            .map_err(|_| WorkRunError::Busy { kind: kind.label() })
    }

    fn timeout(&self, kind: WorkKind) -> Duration {
        match kind {
            WorkKind::Compute => self.compute_timeout,
            WorkKind::Network => self.network_timeout,
        }
    }
}

fn env_usize(name: &str, default: usize) -> Result<usize, String> {
    parse_positive_env(name, default)
}

fn env_u64(name: &str, default: u64) -> Result<u64, String> {
    parse_positive_env(name, default)
}

fn parse_positive_env<T>(name: &str, default: T) -> Result<T, String>
where
    T: std::str::FromStr + PartialOrd + Copy + From<u8>,
    T::Err: std::fmt::Display,
{
    let value = parse_env(name, default)?;
    if value < T::from(1) {
        return Err(format!("{name} must be greater than zero"));
    }
    Ok(value)
}

fn parse_env<T>(name: &str, default: T) -> Result<T, String>
where
    T: std::str::FromStr,
    T::Err: std::fmt::Display,
{
    match std::env::var(name) {
        Ok(raw) => raw
            .trim()
            .parse()
            .map_err(|error| format!("invalid {name}={raw:?}: {error}")),
        Err(std::env::VarError::NotPresent) => Ok(default),
        Err(error) => Err(format!("failed to read {name}: {error}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test]
    async fn async_work_is_bounded_without_queueing() {
        let limits = ServerRuntimeLimits::new(1_024, 1, 1, 2, 2);
        let started = Arc::new(AtomicUsize::new(0));
        let release = Arc::new(tokio::sync::Notify::new());
        let worker_limits = limits.clone();
        let worker_started = started.clone();
        let worker_release = release.clone();
        let task = tokio::spawn(async move {
            worker_limits
                .run_async(WorkKind::Compute, async move {
                    worker_started.fetch_add(1, Ordering::SeqCst);
                    worker_release.notified().await;
                    7
                })
                .await
        });

        tokio::time::timeout(Duration::from_secs(1), async {
            while started.load(Ordering::SeqCst) == 0 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert!(matches!(
            limits.run_async(WorkKind::Compute, async { 1 }).await,
            Err(WorkRunError::Busy { .. })
        ));
        release.notify_one();
        assert_eq!(task.await.unwrap().unwrap(), 7);
    }

    #[tokio::test]
    async fn blocking_permit_survives_waiter_timeout() {
        let limits = ServerRuntimeLimits::new(1_024, 1, 1, 1, 1);
        let release = Arc::new(std::sync::Barrier::new(2));
        let release_for_worker = release.clone();
        let timed_out = limits
            .run_blocking(WorkKind::Compute, move || {
                release_for_worker.wait();
                1
            })
            .await;
        // The worker blocks before the timeout, so run this assertion in a separate task.
        assert!(matches!(timed_out, Err(WorkRunError::TimedOut { .. })));
        assert!(matches!(
            limits.run_async(WorkKind::Compute, async { 1 }).await,
            Err(WorkRunError::Busy { .. })
        ));
        release.wait();
    }

    #[tokio::test]
    async fn durable_blocking_work_waits_for_terminal_outcome() {
        let limits = ServerRuntimeLimits::new(1_024, 1, 1, 1, 1);
        let started = std::time::Instant::now();
        let result = limits
            .run_blocking_durable(WorkKind::Compute, || {
                std::thread::sleep(Duration::from_millis(1_050));
                7
            })
            .await
            .unwrap();
        assert_eq!(result, 7);
        assert!(started.elapsed() >= Duration::from_secs(1));
    }

    #[test]
    fn zero_or_malformed_limits_are_rejected() {
        let old = std::env::var_os("SYSSUR_COMPUTE_CONCURRENCY");
        std::env::set_var("SYSSUR_COMPUTE_CONCURRENCY", "0");
        assert!(ServerRuntimeLimits::from_env()
            .unwrap_err()
            .contains("greater than zero"));
        std::env::set_var("SYSSUR_COMPUTE_CONCURRENCY", "not-a-number");
        assert!(ServerRuntimeLimits::from_env()
            .unwrap_err()
            .contains("invalid"));
        match old {
            Some(value) => std::env::set_var("SYSSUR_COMPUTE_CONCURRENCY", value),
            None => std::env::remove_var("SYSSUR_COMPUTE_CONCURRENCY"),
        }
    }
}
