use anyhow::Context;
use clap::Parser;
use std::process::ExitCode;
use syssur_cli::{init_stderr_tracing, launch_mcp, McpArgs, WorkspaceCliArgs};

#[derive(Parser)]
#[command(
    name = "syssur-mcp",
    version = syssur_model::version::APP_VERSION,
    long_version = syssur_model::version::LONG_VERSION,
    about = "SysML v2 MCP server with Rhai Code Mode (alias for `syssur mcp`)"
)]
struct McpCli {
    #[command(flatten)]
    ws: WorkspaceCliArgs,

    #[command(flatten)]
    mcp: McpArgs,
}

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!(
                "Error: {}",
                syssur_model::diagnostics::error_chain(error.as_ref())
            );
            ExitCode::from(2)
        }
    }
}

async fn run() -> anyhow::Result<()> {
    init_stderr_tracing();
    let cli = McpCli::parse();
    launch_mcp(&cli.ws, &cli.mcp)
        .await
        .context("launch MCP server")
}
