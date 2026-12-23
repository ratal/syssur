use crate::cli_args::{Command, SimpleFormat};
use crate::commands::{print_json, CommandError, CommandOutcome, CommandResult};
use syssur_cli::code_mode::{execute_script, CodeModeLimits};
use syssur_cli::policy::LocalPolicy;
use syssur_cli::workspace::WorkspaceSession;

struct ExecOptions {
    code: Option<String>,
    file: Option<std::path::PathBuf>,
    dry_run: bool,
    allow_errors: bool,
    format: SimpleFormat,
}

pub(crate) async fn run(
    workspace: &syssur_cli::WorkspaceCliArgs,
    session: &mut WorkspaceSession,
    policy: std::sync::Arc<LocalPolicy>,
    dependencies: Option<syssur_store::git_deps::DependencyResolutionReport>,
    command: Command,
) -> CommandResult {
    match command {
        Command::Export {
            format_pos,
            format,
            out,
            name,
            view,
            all_views,
            theme,
            scale,
            direction,
            platform,
            autosar_version,
            split_by_ecu,
        } => super::export::run(
            session,
            &policy,
            super::export::ExportOptions {
                format_pos,
                format,
                out,
                name,
                view,
                all_views,
                theme,
                scale,
                direction,
                platform,
                autosar_version,
                split_by_ecu,
            },
        ),
        Command::Fmt { check } => run_fmt(session, check).await,
        Command::Exec {
            code,
            file,
            dry_run,
            allow_errors,
            format,
        } => {
            run_exec(
                session,
                policy,
                ExecOptions {
                    code,
                    file,
                    dry_run,
                    allow_errors,
                    format,
                },
            )
            .await
        }
        Command::Deps { write_lock, format } => {
            run_deps(workspace, dependencies, write_lock, format)
        }
        Command::Doc(args) => {
            let filtered = syssur_cli::analysis::policy_filtered_graph(
                &session.files,
                &session.external_libraries,
                &session.graph,
                &*policy,
            );
            let project_name = workspace
                .workspace
                .as_ref()
                .and_then(|path| path.file_name())
                .and_then(|name| name.to_str())
                .unwrap_or("SysML v2 Model");
            syssur_cli::doc::run_doc_generate(filtered.as_ref(), project_name, &args)
                .map(CommandOutcome::from_exit_code)
                .map_err(|error| CommandError::new("DocGen error", error))
        }
        command if super::verification::is_family(&command) => {
            super::verification::run(session, &policy, command).await
        }
        Command::SyncPermissions { .. }
        | Command::Mcp(_)
        | Command::Alm { .. }
        | Command::Migrate(_) => {
            unreachable!("standalone command passed to workspace handler")
        }
        _ => unreachable!("command family not handled"),
    }
}

async fn run_fmt(session: &mut WorkspaceSession, check: bool) -> CommandResult {
    let mut changed = Vec::new();
    let mut next_files = session.files.clone();
    for (file, source) in &session.files {
        let formatted = syssur_lang::SysmlEngine::format_source(source);
        if &formatted != source {
            changed.push(file.clone());
            next_files.insert(file.clone(), formatted);
        }
    }
    if check {
        if changed.is_empty() {
            println!("All {} file(s) properly formatted.", session.files.len());
            return Ok(CommandOutcome::SUCCESS);
        }
        eprintln!("Unformatted files: {}", changed.join(", "));
        return Ok(CommandOutcome::from_code(1));
    }
    if changed.is_empty() {
        println!("All {} file(s) already formatted.", session.files.len());
        return Ok(CommandOutcome::SUCCESS);
    }
    session
        .commit_files(next_files, &changed)
        .await
        .map_err(|error| CommandError::new("Format failed", error.to_string()))?;
    println!(
        "Formatted {} file(s): {}",
        changed.len(),
        changed.join(", ")
    );
    Ok(CommandOutcome::SUCCESS)
}

async fn run_exec(
    session: &mut WorkspaceSession,
    policy: std::sync::Arc<LocalPolicy>,
    options: ExecOptions,
) -> CommandResult {
    let ExecOptions {
        code,
        file,
        dry_run,
        allow_errors,
        format,
    } = options;
    let script = match (code, file) {
        (Some(code), _) => code,
        (None, Some(path)) => std::fs::read_to_string(&path).map_err(|error| {
            CommandError::new(
                format!("Failed to read script {}", path.display()),
                error.to_string(),
            )
        })?,
        (None, None) => {
            return Err(CommandError::message(
                "Either -e <CODE> or -f <FILE> must be provided",
            ));
        }
    };
    let outcome = execute_script(
        session,
        policy,
        &script,
        dry_run,
        allow_errors,
        &CodeModeLimits::default(),
    )
    .await
    .map_err(CommandError::message)?;
    match format {
        SimpleFormat::Json => print_json(&outcome)?,
        SimpleFormat::Human => {
            for line in &outcome.logs {
                println!("{line}");
            }
            if outcome.value != serde_json::Value::Null {
                print_json(&outcome.value)?;
            }
            for diff in &outcome.diffs {
                println!("{}", diff.unified_diff);
            }
            if let Some(error) = &outcome.error {
                eprintln!("Transaction rolled back: {error}");
            }
        }
    }
    Ok(CommandOutcome::passed(
        !outcome.rolled_back && outcome.error.is_none(),
    ))
}

fn run_deps(
    workspace: &syssur_cli::WorkspaceCliArgs,
    report: Option<syssur_store::git_deps::DependencyResolutionReport>,
    write_lock: bool,
    format: SimpleFormat,
) -> CommandResult {
    let report = report.unwrap_or_default();
    if write_lock {
        let lock = syssur_store::git_deps::build_lockfile(&report);
        let lock_dir = workspace
            .workspace_manifest_dir()
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        let path = lock_dir.join(syssur_store::git_deps::LOCKFILE_FILENAME);
        syssur_store::git_deps::write_lockfile(&path, &lock)
            .map_err(|error| CommandError::new("Error writing lockfile", error.to_string()))?;
    }
    match format {
        SimpleFormat::Json => print_json(&report)?,
        SimpleFormat::Human => {
            println!(
                "Resolved {} pinned Git dependency(ies) ({} library file(s))",
                report.dependencies.len(),
                report.library_files.len()
            );
            for dependency in &report.dependencies {
                let subdir = dependency
                    .subdir
                    .as_deref()
                    .map(|subdir| format!(" subdir={subdir}"))
                    .unwrap_or_default();
                println!(
                    "  {} @ {} ({}){} -> {} file(s) [{}]",
                    dependency.name,
                    dependency.requested_rev,
                    dependency.resolved_commit,
                    subdir,
                    dependency.files.len(),
                    dependency.content_digest
                );
            }
        }
    }
    Ok(CommandOutcome::SUCCESS)
}
