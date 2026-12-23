use crate::cli_args::{Cli, Command, SimpleFormat};
use crate::commands::{print_json, CommandError, CommandOutcome, CommandResult};
use std::path::{Path, PathBuf};
use syssur_cli::alm::run_alm_command;
use syssur_cli::migrate::run_migrate_command;
use syssur_cli::policy::{CliPackageVisibility, PackageVisibility};
use syssur_cli::{launch_mcp, WorkspaceCliArgs};

pub(crate) async fn run(cli: &Cli) -> Option<CommandResult> {
    match &cli.cmd {
        Command::Mcp(args) => Some(
            launch_mcp(&cli.ws, args)
                .await
                .map(|()| CommandOutcome::SUCCESS)
                .map_err(|error| CommandError::from_error("MCP error", error)),
        ),
        Command::Alm { action } => {
            let root = workspace_root(&cli.ws);
            Some(
                tokio::task::spawn_blocking({
                    let action = action.clone();
                    let root = root.clone();
                    move || run_alm_command(&root, action)
                })
                .await
                .map_err(|error| CommandError::from_error("ALM task panicked", error))
                .and_then(|result| result.map_err(|error| CommandError::new("ALM error", error)))
                .map(|outcome| {
                    println!("{}", outcome.output_text);
                    CommandOutcome::from_code(if outcome.has_drift { 1 } else { 0 })
                }),
            )
        }
        Command::Migrate(args) => Some(
            run_migrate_command(args)
                .map(CommandOutcome::from_exit_code)
                .map_err(|error| CommandError::new("Migrate error", error)),
        ),
        Command::Doc(args) => syssur_cli::doc::run_doc_standalone(args).map(|result| {
            result
                .map(CommandOutcome::from_exit_code)
                .map_err(|error| CommandError::new("DocGen error", error))
        }),
        Command::SyncPermissions {
            forge,
            repo,
            api_base,
            token,
            user,
            default_visibility,
            repo_packages,
            out,
            format,
        } => Some(
            run_sync_permissions(SyncPermissionArgs {
                forge: *forge,
                repo,
                api_base: api_base.as_deref(),
                token: token.as_deref(),
                user: user.as_deref(),
                default_visibility: *default_visibility,
                repo_packages,
                out: out.as_deref(),
                format: *format,
            })
            .await,
        ),
        _ => None,
    }
}

fn workspace_root(args: &WorkspaceCliArgs) -> PathBuf {
    let root = args.workspace.clone().unwrap_or_else(|| PathBuf::from("."));
    if root.is_file() {
        root.parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."))
    } else {
        root
    }
}

struct SyncPermissionArgs<'a> {
    forge: crate::cli_args::CliForgeKind,
    repo: &'a str,
    api_base: Option<&'a str>,
    token: Option<&'a str>,
    user: Option<&'a str>,
    default_visibility: CliPackageVisibility,
    repo_packages: &'a [String],
    out: Option<&'a Path>,
    format: SimpleFormat,
}

async fn run_sync_permissions(args: SyncPermissionArgs<'_>) -> CommandResult {
    let default_visibility = match PackageVisibility::from(args.default_visibility) {
        PackageVisibility::WhiteBox => syssur_store::forge::ForgeVisibility::WhiteBox,
        PackageVisibility::BlackBox => syssur_store::forge::ForgeVisibility::BlackBox,
        PackageVisibility::Deny => syssur_store::forge::ForgeVisibility::Deny,
    };
    let config = syssur_store::forge::ForgeSyncConfig {
        kind: args.forge.into(),
        api_base_url: args.api_base.map(str::to_string),
        repo: args.repo.to_string(),
        token: args.token.map(str::to_string),
        username: args.user.map(str::to_string),
        default_visibility,
        team_package_rules: Vec::new(),
        repo_packages: args.repo_packages.to_vec(),
    };
    let synced = syssur_store::forge::sync_forge_permissions(&config)
        .await
        .map_err(|error| CommandError::from_error("Forge sync failed", error))?;

    if let Some(destination) = args.out {
        let payload = if let Some(policy) = &synced.policy_for_user {
            serde_json::to_string_pretty(policy)
        } else {
            serde_json::to_string_pretty(&synced)
        }
        .map_err(|error| {
            CommandError::from_error("Permission output serialization failed", error)
        })?;
        std::fs::write(destination, format!("{payload}\n"))
            .map_err(|error| CommandError::from_error("Write error", error))?;
        println!("Wrote synced permissions to {}", destination.display());
    } else {
        match args.format {
            SimpleFormat::Json => print_json(&synced)?,
            SimpleFormat::Human => print_sync_human(&synced),
        }
    }
    Ok(CommandOutcome::SUCCESS)
}

fn print_sync_human(synced: &syssur_store::forge::ForgePermissionSyncResult) {
    println!(
        "Synced {:?} permissions for {} ({} member(s))",
        synced.forge,
        synced.repo,
        synced.members.len()
    );
    for member in &synced.members {
        println!(
            "  {} -> role={:?} ({})",
            member.username, member.role, member.forge_permission
        );
    }
    if let Some(policy) = &synced.policy_for_user {
        println!(
            "  User policy: role={:?}, default_visibility={:?}, packages={}",
            policy.role,
            policy.default_visibility,
            policy.packages.len()
        );
    }
}
