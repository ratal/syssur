//! `syssur-server`: Axum HTTP + WebSocket hub multiplexing per-file Loro CRDT
//! deltas with per-peer RBAC / Black-Box / Deny enforcement, dual SQLite &
//! PostgreSQL persistence (`LISTEN/NOTIFY` multi-replica sync + `pg_advisory_lock`),
//! persistent audit trail, OSLC/ALM services, and pure `.sysml` Git snapshot commits.

mod alm_automation;
mod alm_proxy;
mod diagnostics;
mod omg_api;
mod oslc;
mod rbac;
mod services;

use anyhow::Context;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{FromRequestParts, Path, Request, State};
use axum::http::request::Parts;
use axum::http::{header, HeaderName, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use syssur_analysis::eval::{evaluate_expression, verify_workspace_with_solver};
use syssur_auth::{
    AccessPolicy, AuthConfig, AuthMode, ProjectPolicyDocument, Role, TokenValidator, UserIdentity,
    WriteScope,
};
use syssur_collab::{color_for_user_id, FileDoc, ProjectCollab, SyncMessage, UserPresence};
use syssur_lang::visibility::{
    is_verification_only_diff, package_for_element_id, packages_in_file, project_file_for_policy,
    FileProjection,
};
use syssur_lang::SysmlEngine;
use syssur_store::forge::{sync_forge_permissions, ForgePermissionSyncResult, ForgeSyncConfig};
use syssur_store::git_deps::{
    discover_dependencies, resolve_dependencies, GitDependencySpec, DEFAULT_MAX_DEPTH,
};
use syssur_store::{
    project_repo_dir, ClusterEvent, ProjectStore, StoreBackend, StoredFileSnapshot,
};
use thiserror::Error;
use tokio::sync::mpsc;
use tracing::{info, warn};

mod routes;
mod state;
#[cfg(test)]
mod tests;
mod ws;

pub(crate) use self::routes::with_identity;
use self::routes::*;
use self::services::*;
use self::state::*;
pub(crate) use self::state::{AppState, AuthenticatedUser};
use self::ws::*;
pub(crate) use self::ws::{apply_file_updates_to_room, broadcast_policy_refresh};

/// Error returned by the server composition root.
#[derive(Debug, Error)]
#[error(transparent)]
pub struct ServerRuntimeError(#[from] anyhow::Error);

/// Starts the configured Axum server and blocks until shutdown.
///
/// The binary and embedding integration tests call this same composition root.
pub async fn run() -> Result<(), ServerRuntimeError> {
    run_inner().await.map_err(ServerRuntimeError::from)
}

async fn run_inner() -> anyhow::Result<()> {
    if let Some(arg) = std::env::args().nth(1) {
        if arg == "--version" {
            println!("syssur-server {}", syssur_model::version::LONG_VERSION);
            return Ok(());
        }
        if arg == "-V" {
            println!("syssur-server {}", syssur_model::version::APP_VERSION);
            return Ok(());
        }
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "syssur_server=info".into()),
        )
        .init();

    let db_url = std::env::var("SYSSUR_DB").unwrap_or_else(|_| "sqlite::memory:".to_string());
    let max_conns: u32 = std::env::var("SYSSUR_DB_MAX_CONNS")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or_else(|| {
            if StoreBackend::is_postgres_url(&db_url) {
                16
            } else {
                4
            }
        });
    let git_root = PathBuf::from(
        std::env::var("SYSSUR_GIT_DIR").unwrap_or_else(|_| ".syssur-repos".to_string()),
    );
    let deps_cache = PathBuf::from(
        std::env::var("SYSSUR_DEPS_CACHE").unwrap_or_else(|_| ".syssur-deps-cache".to_string()),
    );
    let auth_config = AuthConfig::from_env()
        .map_err(anyhow::Error::msg)
        .context("load OIDC/JWT auth config")?;
    let auth = TokenValidator::new(auth_config)
        .map_err(anyhow::Error::msg)
        .context("initialize token validator")?;
    let mut policy_cfg = rbac::ServerPolicyConfig::from_env(auth.mode())
        .map_err(anyhow::Error::msg)
        .context("load server policy config")?;
    info!(
        auth_mode = auth.mode().as_str(),
        default_role = policy_cfg.default_role.as_str(),
        default_visibility = policy_cfg.default_visibility.as_str(),
        native_execution = policy_cfg.native_execution,
        issuer = ?auth.config().issuer,
        "initialized syssur-server auth & RBAC"
    );

    let store = StoreBackend::connect(&db_url, max_conns)
        .await
        .context("connect project store")?;
    info!(
        db_backend = store.backend_name(),
        max_conns,
        pg_sync = policy_cfg.pg_sync_enabled && store.is_postgres(),
        "connected project store"
    );

    let addr = std::env::var("SYSSUR_ADDR").unwrap_or_else(|_| "127.0.0.1:8090".to_string());
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .with_context(|| format!("bind server listener at {addr}"))?;
    let is_loopback = listener
        .local_addr()
        .context("read server listener address")?
        .ip()
        .is_loopback();
    let requires_token = auth.mode() == AuthMode::Required;
    policy_cfg.origins = policy_cfg
        .origins
        .requiring_known_host(is_loopback && !requires_token);
    if !is_loopback && !requires_token {
        warn!(
            auth_mode = auth.mode().as_str(),
            "listening on {addr} without mandatory authentication; anyone who can reach this address can use the server"
        );
    }

    let (app, state) =
        build_router_with_policy_and_state(store, git_root, deps_cache, auth, policy_cfg);

    info!(
        version = syssur_model::version::APP_VERSION,
        git_sha = syssur_model::version::GIT_SHA,
        "syssur-server listening on http://{addr}"
    );
    let tasks = state.tasks.clone();
    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            shutdown_signal().await;
            tasks.shutdown().await;
        })
        .await
        .context("serve Axum HTTP and WebSocket application")?;
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(err) = tokio::signal::ctrl_c().await {
            tracing::error!(error = %err, "failed to install Ctrl-C handler");
        }
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(err) => tracing::error!(error = %err, "failed to install SIGTERM handler"),
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {}
        () = terminate => {}
    }
    info!("shutdown signal received");
}

#[cfg(test)]
pub(crate) fn build_router(store: impl Into<StoreBackend>, git_root: PathBuf) -> Router {
    let deps_cache = git_root.join(".deps-cache");
    build_router_with_cache(store, git_root, deps_cache)
}

#[cfg(test)]
pub(crate) fn build_router_with_cache(
    store: impl Into<StoreBackend>,
    git_root: PathBuf,
    deps_cache: PathBuf,
) -> Router {
    build_router_with_auth(store, git_root, deps_cache, TokenValidator::disabled())
}

#[cfg(test)]
pub(crate) fn build_router_with_auth(
    store: impl Into<StoreBackend>,
    git_root: PathBuf,
    deps_cache: PathBuf,
    auth: TokenValidator,
) -> Router {
    let policy_cfg = rbac::ServerPolicyConfig::for_auth_mode(auth.mode());
    build_router_with_policy(store.into(), git_root, deps_cache, auth, policy_cfg)
}

#[cfg(test)]
pub(crate) fn build_router_with_policy(
    store: StoreBackend,
    git_root: PathBuf,
    deps_cache: PathBuf,
    auth: TokenValidator,
    policy_cfg: rbac::ServerPolicyConfig,
) -> Router {
    build_router_with_policy_and_state(store, git_root, deps_cache, auth, policy_cfg).0
}

pub(crate) fn build_router_with_policy_and_state(
    store: StoreBackend,
    git_root: PathBuf,
    deps_cache: PathBuf,
    auth: TokenValidator,
    policy_cfg: rbac::ServerPolicyConfig,
) -> (Router, AppState) {
    let mut init_alm_registry = HashMap::new();
    if let Ok(cfg_path) = std::env::var("SYSSUR_ALM_CONFIG") {
        let p = PathBuf::from(cfg_path.trim());
        match std::fs::read_to_string(&p) {
            Ok(raw) => match syssur_alm::AlmWorkspaceConfig::from_json_str(&raw) {
                Ok(cfg) => {
                    for profile in cfg.connections {
                        if let Some(ref auto) = profile.automation {
                            if auto.enabled {
                                let pid = auto
                                    .project_id
                                    .clone()
                                    .or_else(|| profile.project_id.clone())
                                    .unwrap_or_else(|| "default".to_string());
                                init_alm_registry.insert(
                                    (pid.clone(), profile.name.clone()),
                                    alm_automation::AlmRegisteredConnection {
                                        project_id: pid,
                                        profile,
                                        credentials: syssur_alm::AlmCredentials::default(),
                                        last_run_unix: None,
                                    },
                                );
                            }
                        }
                    }
                }
                Err(err) => warn!(
                    config = %p.display(),
                    error = %err,
                    "failed to parse ALM automation configuration"
                ),
            },
            Err(err) => warn!(
                config = %p.display(),
                error = %err,
                "failed to read ALM automation configuration"
            ),
        }
    }

    let node_id = format!("node-{}-{}", std::process::id(), rbac::now_unix_secs());
    let pg_sync = policy_cfg.pg_sync_enabled && store.is_postgres();
    let state = AppState {
        store,
        git_root,
        deps_cache,
        auth,
        policy_cfg,
        node_id,
        rooms: RoomService::default(),
        policies: PolicyService::default(),
        trs: TrsService::default(),
        alm: AlmService::with_registry(init_alm_registry),
        tasks: BackgroundTasks::default(),
    };
    alm_automation::spawn_alm_scheduler(state.clone());
    if pg_sync {
        spawn_cluster_event_relay(state.clone());
    }

    let router = Router::new()
        .route("/health", get(health))
        .route("/ws/projects/{project_id}", get(ws_handler))
        .route("/api/v1/auth/me", get(api_auth_me).options(cors_preflight))
        .route(
            "/api/v1/projects/{project_id}/sessions",
            get(api_project_sessions).options(cors_preflight),
        )
        .route(
            "/api/v1/projects/{project_id}/policy",
            get(rbac::api_get_project_policy)
                .put(rbac::api_put_project_policy)
                .options(cors_preflight),
        )
        .route(
            "/api/v1/projects/{project_id}/audit",
            get(rbac::api_get_project_audit).options(cors_preflight),
        )
        .route("/api/v1/verify", post(api_verify).options(cors_preflight))
        .route("/api/v1/eval", post(api_eval).options(cors_preflight))
        .route(
            "/api/v1/sim/capabilities",
            get(api_sim_capabilities).options(cors_preflight),
        )
        .route(
            "/api/v1/sim/fmu/inspect",
            post(api_sim_fmu_inspect).options(cors_preflight),
        )
        .route(
            "/api/v1/sim/fmu/run",
            post(api_sim_fmu_run).options(cors_preflight),
        )
        .route(
            "/api/v1/sim/solver/eval",
            post(api_sim_solver_eval).options(cors_preflight),
        )
        .route(
            "/api/v1/deps/resolve",
            post(api_deps_resolve).options(cors_preflight),
        )
        .route(
            "/api/v1/forge/sync-permissions",
            post(api_forge_sync_permissions).options(cors_preflight),
        )
        .route(
            "/api/v1/forge/permissions/{project_id}",
            get(api_forge_get_permissions).options(cors_preflight),
        )
        .route(
            "/api/v1/alm/test",
            post(alm_proxy::api_alm_test).options(cors_preflight),
        )
        .route(
            "/api/v1/alm/fields",
            post(alm_proxy::api_alm_fields).options(cors_preflight),
        )
        .route(
            "/api/v1/alm/diff",
            post(alm_proxy::api_alm_diff).options(cors_preflight),
        )
        .route(
            "/api/v1/alm/sync",
            post(alm_proxy::api_alm_sync).options(cors_preflight),
        )
        .route(
            "/api/v1/alm/webhooks/{project_id}/{connection}",
            post(alm_automation::api_alm_webhook).options(cors_preflight),
        )
        .route(
            "/api/v1/alm/automation",
            get(alm_automation::api_alm_automation_list).options(cors_preflight),
        )
        .route(
            "/api/v1/alm/automation/register",
            post(alm_automation::api_alm_automation_register).options(cors_preflight),
        )
        .route(
            "/api/v1/alm/automation/{project_id}/{connection}",
            delete(alm_automation::api_alm_automation_delete).options(cors_preflight),
        )
        .route(
            "/oslc/catalog",
            get(oslc::get_oslc_catalog).options(cors_preflight),
        )
        .route(
            "/oslc/projects/{project_id}/sp",
            get(oslc::get_oslc_service_provider).options(cors_preflight),
        )
        .route(
            "/oslc/projects/{project_id}/query",
            get(oslc::get_oslc_query).options(cors_preflight),
        )
        .route(
            "/oslc/projects/{project_id}/resources/{uuid}",
            get(oslc::get_oslc_resource).options(cors_preflight),
        )
        .route(
            "/oslc/projects/{project_id}/dialogs/select",
            get(oslc::get_oslc_selection_dialog).options(cors_preflight),
        )
        .route(
            "/oslc/projects/{project_id}/dialogs/create",
            get(oslc::get_oslc_creation_dialog)
                .post(oslc::post_oslc_creation_dialog)
                .options(cors_preflight),
        )
        .route(
            "/oslc/projects/{project_id}/trs",
            get(oslc::get_oslc_trs).options(cors_preflight),
        )
        .route(
            "/oslc/projects/{project_id}/trs/base",
            get(oslc::get_oslc_trs_base).options(cors_preflight),
        )
        .route(
            "/oslc/projects/{project_id}/trs/changelog",
            get(oslc::get_oslc_trs_changelog).options(cors_preflight),
        )
        .route(
            "/api/omg/v2/projects",
            get(omg_api::list_projects)
                .post(omg_api::create_project)
                .options(cors_preflight),
        )
        .route(
            "/api/omg/v2/projects/{project_id}",
            get(omg_api::get_project)
                .put(omg_api::update_project)
                .delete(omg_api::delete_project)
                .options(cors_preflight),
        )
        .route(
            "/api/omg/v2/projects/{project_id}/branches",
            get(omg_api::list_branches)
                .post(omg_api::create_branch)
                .options(cors_preflight),
        )
        .route(
            "/api/omg/v2/projects/{project_id}/branches/{branch_id}",
            get(omg_api::get_branch)
                .delete(omg_api::delete_branch)
                .options(cors_preflight),
        )
        .route(
            "/api/omg/v2/projects/{project_id}/branches/{branch_id}/merge",
            post(omg_api::merge_branch).options(cors_preflight),
        )
        .route(
            "/api/omg/v2/projects/{project_id}/tags",
            get(omg_api::list_tags)
                .post(omg_api::create_tag)
                .options(cors_preflight),
        )
        .route(
            "/api/omg/v2/projects/{project_id}/tags/{tag_id}",
            get(omg_api::get_tag)
                .delete(omg_api::delete_tag)
                .options(cors_preflight),
        )
        .route(
            "/api/omg/v2/projects/{project_id}/commit",
            post(omg_api::create_commit).options(cors_preflight),
        )
        .route(
            "/api/omg/v2/projects/{project_id}/commits",
            get(omg_api::list_commits)
                .post(omg_api::create_commit)
                .options(cors_preflight),
        )
        .route(
            "/api/omg/v2/projects/{project_id}/commits/{commit_id}",
            get(omg_api::get_commit).options(cors_preflight),
        )
        .route(
            "/api/omg/v2/projects/{project_id}/commits/{commit_id}/changes",
            get(omg_api::list_changes).options(cors_preflight),
        )
        .route(
            "/api/omg/v2/projects/{project_id}/commits/{commit_id}/changes/{change_id}",
            get(omg_api::get_change).options(cors_preflight),
        )
        .route(
            "/api/omg/v2/projects/{project_id}/commits/{commit_id}/diff",
            get(omg_api::commit_diff).options(cors_preflight),
        )
        .route(
            "/api/omg/v2/projects/{project_id}/commits/{commit_id}/diff/{target_commit_id}",
            get(omg_api::commit_diff_to).options(cors_preflight),
        )
        .route(
            "/api/omg/v2/projects/{project_id}/commits/{commit_id}/elements",
            get(omg_api::list_elements).options(cors_preflight),
        )
        .route(
            "/api/omg/v2/projects/{project_id}/commits/{commit_id}/elements/{element_id}",
            get(omg_api::get_element).options(cors_preflight),
        )
        .route(
            "/api/omg/v2/projects/{project_id}/commits/{commit_id}/roots",
            get(omg_api::list_roots).options(cors_preflight),
        )
        .route(
            "/api/omg/v2/projects/{project_id}/commits/{commit_id}/elements/{element_id}/relationships",
            get(omg_api::list_element_relationships).options(cors_preflight),
        )
        .route(
            "/api/omg/v2/projects/{project_id}/queries",
            get(omg_api::list_queries)
                .post(omg_api::create_query)
                .options(cors_preflight),
        )
        .route(
            "/api/omg/v2/projects/{project_id}/queries/{query_id}",
            get(omg_api::get_query)
                .put(omg_api::update_query)
                .delete(omg_api::delete_query)
                .options(cors_preflight),
        )
        .route(
            "/api/omg/v2/projects/{project_id}/queries/{query_id}/results",
            get(omg_api::get_query_results).options(cors_preflight),
        )
        .route(
            "/api/omg/v2/projects/{project_id}/commits/{commit_id}/query-results",
            get(omg_api::get_query_results_commit)
                .post(omg_api::post_query_results_commit)
                .options(cors_preflight),
        )
        .route(
            "/api/omg/v2/projects/{project_id}/query-results",
            get(omg_api::get_query_results_project)
                .post(omg_api::post_query_results_project)
                .options(cors_preflight),
        )
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            enforce_origin_policy,
        ))
        .with_state(state.clone());
    (router, state)
}
