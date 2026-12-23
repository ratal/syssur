use anyhow::Context;
use clap::{Parser, Subcommand, ValueEnum};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;
use syssur_cli::alm::AlmSubcommand;
use syssur_cli::analysis::{LintReport, TraceabilityReport, VerifyReport};
use syssur_cli::migrate::MigrateCommandArgs;
use syssur_cli::policy::CliPackageVisibility;
use syssur_cli::{init_stderr_tracing, McpArgs, WorkspaceCliArgs};
use syssur_export::{
    build_scene_for_scope_with_direction, export_mermaid, export_plantuml, export_png, export_svg,
    list_exportable_views, resolve_view_scope, DiagramScene, ExportTheme, LayoutDirection,
    PngOptions, SvgOptions,
};

mod cli_args;
mod commands;

use self::cli_args::Cli;
use self::cli_args::*;
#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(exit_code) => exit_code,
        Err(error) => {
            eprintln!(
                "Error: {}",
                syssur_model::diagnostics::error_chain(error.as_ref())
            );
            ExitCode::from(2)
        }
    }
}

async fn run() -> anyhow::Result<ExitCode> {
    init_stderr_tracing();
    let cli = Cli::parse();

    if let Some(result) = commands::standalone::run(&cli).await {
        return Ok(commands::outcome::finish(result));
    }

    let (mut session, policy, dependencies) = cli
        .ws
        .open_session_with_deps()
        .await
        .context("load workspace")?;
    Ok(commands::outcome::finish(
        commands::workspace::run(&cli.ws, &mut session, policy, dependencies, cli.cmd).await,
    ))
}
