//! Generic Application Lifecycle Manager (ALM) connectivity for Syssur:
//! - Pluggable `AlmConnector` abstraction + canonical requirement/constraint model
//! - Codebeamer REST API v3 driver (trackers, CBQL query, custom constraint fields, create/update)
//! - OMG ReqIF 1.2 (`.reqif` / `.reqifz`) import/export
//! - OSLC-RM 2.1 / Core 3.0 RDF consumer
//! - Metadata-first `@AlmItem` 3-way diff, conflict resolution, and SysML v2 `TextEdit` planner

pub mod codebeamer;
pub mod config;
pub mod connector;
pub mod model;
pub mod oauth;
pub mod oslc;
pub mod reqif;
pub mod sync;

#[cfg(test)]
mod tests;

pub use codebeamer::parse_tracker_fields_json;
pub use config::{
    AlmAuthConfig, AlmAutomationConfig, AlmConnectionProfile, AlmCredentials, AlmSecretStore,
    AlmWorkspaceConfig, TrackerMapping,
};
pub use connector::{build_auth_header, AlmConnector};
#[cfg(not(target_arch = "wasm32"))]
pub use connector::build_connector;
pub use model::{
    compute_sync_hash, AlmError, AlmFieldInfo, AlmItemKind, AlmItemMeta, AlmProviderKind,
    AlmRecord, AlmTraceKind, AlmTraceRef, AlmTrackerInfo,
};
#[cfg(not(target_arch = "wasm32"))]
pub use oauth::{
    begin_pkce_loopback_session, ensure_fresh_credentials, exchange_authorization_code,
    exchange_client_credentials, finish_pkce_loopback_session, generate_pkce_pair,
    refresh_oauth2_token, run_pkce_loopback_flow, PendingPkceSession,
};
pub use oauth::{build_authorize_url, now_unix_secs};
pub use reqif::{export_reqif_bytes, parse_reqif_bytes, ReqIfConnector};
pub use sync::{
    compute_sync_plan, extract_local_alm_records, plan_sysml_edits, AppliedItemUpdate,
    ConflictResolution, LocalAlmElement, SyncActionKind, SyncDirection, SyncExecutionReport,
    SyncPlan, SyncPlanItem,
};
#[cfg(not(target_arch = "wasm32"))]
pub use sync::execute_sync;
