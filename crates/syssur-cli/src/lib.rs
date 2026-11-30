pub mod analysis;
pub mod code_mode;
pub mod mcp;
pub mod policy;
pub mod workspace;

use crate::code_mode::CodeModeLimits;
use crate::mcp::{run_http, run_stdio, McpMode, McpServerState};
use crate::policy::{LocalPolicy, Role};
use crate::workspace::{WorkspaceSession, WorkspaceSource};
use clap::Args;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Args, Clone, Debug)]
pub struct WorkspaceCliArgs {
    /// Local .sysml/.kerml directory or single file
    #[arg(long, global = true, env = "SYSSUR_WORKSPACE")]
    pub workspace: Option<PathBuf>,

    /// SQLite database URL (requires --project)
    #[arg(long, global = true, env = "SYSSUR_DB")]
    pub db: Option<String>,

    /// Project identifier when using --db
    #[arg(long, global = true, env = "SYSSUR_PROJECT")]
    pub project: Option<String>,

    /// Live syssur-server WebSocket URL (e.g. ws://127.0.0.1:8090/ws/projects/rover-system)
    #[arg(long, global = true, env = "SYSSUR_SERVER_WS")]
    pub server_ws: Option<String>,

    /// RBAC role (viewer, verifier, editor, admin)
    #[arg(long, global = true, value_enum)]
    pub role: Option<Role>,

    /// JSON RBAC policy file
    #[arg(long, global = true)]
    pub policy: Option<PathBuf>,

    /// Package granted white-box read/write access (repeatable)
    #[arg(long = "allow-pkg", global = true)]
    pub allow_pkgs: Vec<String>,

    /// Package restricted to black-box public interface visibility (repeatable)
    #[arg(long = "black-box-pkg", global = true)]
    pub black_box_pkgs: Vec<String>,

    /// Package hidden and denied by policy (repeatable)
    #[arg(long = "deny-pkg", global = true)]
    pub deny_pkgs: Vec<String>,
}

impl WorkspaceCliArgs {
    pub fn resolve_source(&self) -> Result<WorkspaceSource, String> {
        if let Some(ref ws_url) = self.server_ws {
            return Ok(WorkspaceSource::LiveServer {
                ws_url: ws_url.clone(),
            });
        }
        if let Some(ref db_url) = self.db {
            let project_id = self
                .project
                .clone()
                .ok_or_else(|| "--db requires --project <PROJECT_ID>".to_string())?;
            return Ok(WorkspaceSource::Sqlite {
                db_url: db_url.clone(),
                project_id,
            });
        }
        let path = self
            .workspace
            .clone()
            .unwrap_or_else(|| PathBuf::from("."));
        if path.is_file() {
            Ok(WorkspaceSource::DiskFile(path))
        } else {
            Ok(WorkspaceSource::DiskDir(path))
        }
    }

    pub fn build_policy(&self) -> Result<Arc<LocalPolicy>, String> {
        let p = LocalPolicy::from_cli(
            self.role,
            self.policy.as_deref(),
            &self.allow_pkgs,
            &self.black_box_pkgs,
            &self.deny_pkgs,
        )?;
        Ok(Arc::new(p))
    }

    pub async fn open_session(&self) -> Result<(WorkspaceSession, Arc<LocalPolicy>), String> {
        let source = self.resolve_source()?;
        let policy = self.build_policy()?;
        let session = WorkspaceSession::load(source, BTreeMap::new()).await?;
        Ok((session, policy))
    }
}

#[derive(Args, Clone, Debug)]
pub struct McpArgs {
    /// Tool exposure mode: 'code' (search_api + execute) or 'hybrid' (code + classic tools)
    #[arg(long, value_enum, default_value_t = McpMode::Code)]
    pub mode: McpMode,

    /// Serve Streamable HTTP MCP endpoint on <ADDR> (e.g. 127.0.0.1:8091) instead of stdio
    #[arg(long)]
    pub http: Option<String>,

    /// Rhai script execution wall-clock timeout in milliseconds
    #[arg(long, default_value_t = 5_000)]
    pub timeout_ms: u64,

    /// Rhai script maximum operation count
    #[arg(long, default_value_t = 250_000)]
    pub max_ops: u64,
}

pub fn init_stderr_tracing() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| "syssur_cli=info".into());
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .try_init();
}

pub async fn launch_mcp(ws: &WorkspaceCliArgs, mcp: &McpArgs) -> Result<(), String> {
    let (session, policy) = ws.open_session().await?;
    let limits = CodeModeLimits {
        max_operations: mcp.max_ops,
        timeout_ms: mcp.timeout_ms,
        ..CodeModeLimits::default()
    };
    let state = Arc::new(McpServerState::new(session, policy, mcp.mode, limits));
    if let Some(ref addr) = mcp.http {
        run_http(state, addr).await
    } else {
        run_stdio(state).await
    }
}
