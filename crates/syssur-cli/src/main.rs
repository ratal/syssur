use clap::{Parser, Subcommand, ValueEnum};
use serde_json::json;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;
use syssur_cli::alm::{run_alm_command, AlmSubcommand};
use syssur_cli::analysis::{
    impact_analysis, lint_report, policy_filtered_graph, to_sarif, traceability_report,
    verify_report, LintReport, TraceabilityReport, VerifyReport,
};
use syssur_cli::code_mode::{execute_script, CodeModeLimits};
use syssur_cli::migrate::{run_migrate_command, MigrateCommandArgs};
use syssur_cli::policy::{file_read_visibility, CliPackageVisibility, PackageVisibility};
use syssur_cli::{init_stderr_tracing, launch_mcp, McpArgs, WorkspaceCliArgs};
use syssur_export::{
    build_scene_for_scope_with_direction, export_mermaid, export_plantuml, export_png, export_svg,
    list_exportable_views, resolve_view_scope, DiagramScene, ExportTheme, LayoutDirection,
    PngOptions, SvgOptions,
};
use syssur_lang::interchange::{
    export_compact_json, export_full_json, export_json_ld, export_kpar, export_rdf_turtle,
    export_xmi,
};
use syssur_lang::SysmlEngine;

mod cli_args;
mod commands;

use self::cli_args::*;
use self::commands::analysis_cmds::*;
use self::commands::diagram::*;
use self::commands::reports::*;

#[tokio::main]
async fn main() -> ExitCode {
    init_stderr_tracing();
    let cli = Cli::parse();

    if let Command::Mcp(ref mcp_args) = cli.cmd {
        return match launch_mcp(&cli.ws, mcp_args).await {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("Error: {e}");
                ExitCode::from(2)
            }
        };
    }

    if let Command::Alm { action } = cli.cmd {
        let ws_root = cli
            .ws
            .workspace
            .clone()
            .unwrap_or_else(|| PathBuf::from("."));
        let root_dir = if ws_root.is_file() {
            ws_root
                .parent()
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."))
        } else {
            ws_root
        };
        return match tokio::task::spawn_blocking(move || run_alm_command(&root_dir, action)).await {
            Ok(Ok(outcome)) => {
                println!("{}", outcome.output_text);
                if outcome.has_drift {
                    ExitCode::from(1)
                } else {
                    ExitCode::SUCCESS
                }
            }
            Ok(Err(err)) => {
                eprintln!("ALM error: {err}");
                ExitCode::from(2)
            }
            Err(err) => {
                eprintln!("ALM task panicked: {err}");
                ExitCode::from(2)
            }
        };
    }

    if let Command::Migrate(ref migrate_args) = cli.cmd {
        return match run_migrate_command(migrate_args) {
            Ok(code) => code,
            Err(e) => {
                eprintln!("Migrate error: {e}");
                ExitCode::from(2)
            }
        };
    }

    if let Command::Doc(ref doc_args) = cli.cmd {
        if let Some(res) = syssur_cli::doc::run_doc_standalone(doc_args) {
            return match res {
                Ok(code) => code,
                Err(e) => {
                    eprintln!("DocGen error: {e}");
                    ExitCode::from(2)
                }
            };
        }
    }

    if let Command::SyncPermissions {
        forge,
        repo,
        api_base,
        token,
        user,
        default_visibility,
        repo_packages,
        out,
        format,
    } = &cli.cmd
    {
        let vis = match PackageVisibility::from(*default_visibility) {
            PackageVisibility::WhiteBox => syssur_store::forge::ForgeVisibility::WhiteBox,
            PackageVisibility::BlackBox => syssur_store::forge::ForgeVisibility::BlackBox,
            PackageVisibility::Deny => syssur_store::forge::ForgeVisibility::Deny,
        };
        let cfg = syssur_store::forge::ForgeSyncConfig {
            kind: (*forge).into(),
            api_base_url: api_base.clone(),
            repo: repo.clone(),
            token: token.clone(),
            username: user.clone(),
            default_visibility: vis,
            team_package_rules: Vec::new(),
            repo_packages: repo_packages.clone(),
        };
        return match syssur_store::forge::sync_forge_permissions(&cfg).await {
            Ok(synced) => {
                if let Some(dest) = out {
                    let payload = if let Some(ref pol) = synced.policy_for_user {
                        serde_json::to_string_pretty(pol)
                    } else {
                        serde_json::to_string_pretty(&synced)
                    }
                    .unwrap_or_default();
                    if let Err(e) = std::fs::write(dest, format!("{payload}\n")) {
                        eprintln!("Write error: {e}");
                        return ExitCode::from(2);
                    }
                    println!("Wrote synced permissions to {}", dest.display());
                } else {
                    match format {
                        SimpleFormat::Json => {
                            println!(
                                "{}",
                                serde_json::to_string_pretty(&synced).unwrap_or_default()
                            );
                        }
                        SimpleFormat::Human => {
                            println!(
                                "Synced {:?} permissions for {} ({} member(s))",
                                synced.forge,
                                synced.repo,
                                synced.members.len()
                            );
                            for m in &synced.members {
                                println!(
                                    "  {} -> role={:?} ({})",
                                    m.username, m.role, m.forge_permission
                                );
                            }
                            if let Some(ref pol) = synced.policy_for_user {
                                println!(
                                    "  User policy: role={:?}, default_visibility={:?}, packages={}",
                                    pol.role,
                                    pol.default_visibility,
                                    pol.packages.len()
                                );
                            }
                        }
                    }
                }
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("Forge sync failed: {e}");
                ExitCode::from(2)
            }
        };
    }

    let (mut session, policy, dep_report) = match cli.ws.open_session_with_deps().await {
        Ok(res) => res,
        Err(e) => {
            eprintln!("Error loading workspace: {e}");
            return ExitCode::from(2);
        }
    };

    match cli.cmd {
        Command::Lint {
            format,
            deny_warnings,
        } => {
            let rep = lint_report(&session.files, &session.graph, &*policy, deny_warnings);
            match format {
                ReportFormat::Human => print_lint_human(&rep),
                ReportFormat::Json => {
                    println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default())
                }
                ReportFormat::Sarif => println!(
                    "{}",
                    serde_json::to_string_pretty(&to_sarif(Some(&rep), None, None))
                        .unwrap_or_default()
                ),
            }
            if rep.passed {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Command::Trace {
            format,
            kind,
            min_satisfy_coverage,
            min_verify_coverage,
        } => {
            let rep = traceability_report(
                &session.graph,
                &*policy,
                kind.as_deref(),
                min_satisfy_coverage,
                min_verify_coverage,
            );
            match format {
                ReportFormat::Human => print_trace_human(&rep),
                ReportFormat::Json => {
                    println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default())
                }
                ReportFormat::Sarif => println!(
                    "{}",
                    serde_json::to_string_pretty(&to_sarif(None, None, Some(&rep)))
                        .unwrap_or_default()
                ),
            }
            if rep.passed {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Command::Verify {
            format,
            strict,
            solve,
        } => {
            let rep = verify_report(&session.files, &session.graph, &*policy, strict);
            let smt_rep = if solve {
                Some(syssur_analysis::eval::verify_workspace_with_solver(
                    &session.files,
                    &session.external_libraries,
                    true,
                ))
            } else {
                None
            };
            let smt_passed = smt_rep.as_ref().is_none_or(|s| {
                s.violated == 0
                    && (!strict || s.undecided == 0)
                    && s.asil_decompositions.iter().all(|d| d.overall_valid)
            });
            let passed = rep.passed && smt_passed;

            match format {
                ReportFormat::Human => {
                    print_verify_human(&rep);
                    if let Some(ref smt) = smt_rep {
                        println!(
                            "Solver ({}): satisfied={} violated={} undecided={}",
                            smt.engine, smt.satisfied, smt.violated, smt.undecided
                        );
                        for c in &smt.constraints {
                            println!(
                                "  [{}] {} ({}): eval={}{}{}",
                                c.file,
                                c.name,
                                c.element_type,
                                c.eval_status,
                                c.propagate_status
                                    .as_deref()
                                    .map(|p| format!(", propagate={p}"))
                                    .unwrap_or_default(),
                                c.smt_status
                                    .as_deref()
                                    .map(|s| format!(", smt={s}"))
                                    .unwrap_or_default(),
                            );
                            if !c.witnesses.is_empty() {
                                let w: Vec<String> = c
                                    .witnesses
                                    .iter()
                                    .map(|(k, v)| format!("{k}={v}"))
                                    .collect();
                                println!("    witness: {}", w.join(", "));
                            }
                        }
                        if !smt.narrowed_ranges.is_empty() {
                            println!("  Narrowed feature domains:");
                            for r in &smt.narrowed_ranges {
                                println!("    {}: {}", r.feature, r.range);
                            }
                        }
                        if !smt.asil_decompositions.is_empty() {
                            println!(
                                "  ISO 26262-9 ASIL decompositions ({}):",
                                smt.asil_decompositions.len()
                            );
                            for d in &smt.asil_decompositions {
                                let badge = if d.overall_valid { "PASS" } else { "FAIL" };
                                println!(
                                    "    [{badge}] {} ({}) — {} [algebraic: {}, FFI: {}]",
                                    d.source_element,
                                    d.kind,
                                    d.formula,
                                    d.algebraic_status,
                                    if d.independence.verified {
                                        "verified"
                                    } else {
                                        "violated"
                                    }
                                );
                                if !d.witnesses.is_empty() {
                                    let w: Vec<String> = d
                                        .witnesses
                                        .iter()
                                        .map(|(k, v)| format!("{k}={v}"))
                                        .collect();
                                    println!("      witness: {}", w.join(", "));
                                }
                                for f in &d.independence.findings {
                                    println!("      ffi finding: {f}");
                                }
                                for j in &d.independence.ffi_justifications {
                                    println!("      ffi ok: {j}");
                                }
                            }
                        }
                    }
                }
                ReportFormat::Json => {
                    if let Some(ref smt) = smt_rep {
                        let combined = json!({
                            "passed": passed,
                            "verify": rep,
                            "solver": smt,
                        });
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&combined).unwrap_or_default()
                        );
                    } else {
                        println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
                    }
                }
                ReportFormat::Sarif => println!(
                    "{}",
                    serde_json::to_string_pretty(&to_sarif(None, Some(&rep), None))
                        .unwrap_or_default()
                ),
            }
            if passed {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Command::Check {
            format,
            deny_warnings,
            min_satisfy_coverage,
            min_verify_coverage,
            strict,
        } => {
            let l = lint_report(&session.files, &session.graph, &*policy, deny_warnings);
            let t = traceability_report(
                &session.graph,
                &*policy,
                None,
                min_satisfy_coverage,
                min_verify_coverage,
            );
            let v = verify_report(&session.files, &session.graph, &*policy, strict);
            let passed = l.passed && t.passed && v.passed;

            match format {
                ReportFormat::Human => {
                    print_lint_human(&l);
                    print_trace_human(&t);
                    print_verify_human(&v);
                }
                ReportFormat::Json => {
                    let combined = json!({
                        "passed": passed,
                        "lint": l,
                        "trace": t,
                        "verify": v,
                    });
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&combined).unwrap_or_default()
                    );
                }
                ReportFormat::Sarif => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&to_sarif(Some(&l), Some(&v), Some(&t)))
                            .unwrap_or_default()
                    );
                }
            }
            if passed {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Command::Impact {
            target,
            depth,
            format,
        } => match impact_analysis(&session.graph, &*policy, &target, depth) {
            Ok(rep) => {
                match format {
                    SimpleFormat::Human => {
                        println!("Impact root: {} (depth <= {})", rep.root, rep.max_depth);
                        println!("  Upstream: {}", rep.upstream.join(", "));
                        println!("  Downstream: {}", rep.downstream.join(", "));
                        if !rep.affected_requirements.is_empty() {
                            println!(
                                "  Affected requirements: {}",
                                rep.affected_requirements.join(", ")
                            );
                        }
                        if !rep.affected_views.is_empty() {
                            println!("  Affected views: {}", rep.affected_views.join(", "));
                        }
                    }
                    SimpleFormat::Json => {
                        println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default())
                    }
                }
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("Error: {e}");
                ExitCode::from(2)
            }
        },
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
        } => {
            let format = format_pos.unwrap_or(format);
            let result: Result<(), String> = (|| match format {
                ExportFormat::Kpar
                | ExportFormat::CompactJson
                | ExportFormat::FullJson
                | ExportFormat::Xmi
                | ExportFormat::RdfTurtle
                | ExportFormat::JsonLd
                | ExportFormat::Sysml => {
                    let readable: BTreeMap<String, String> = session
                        .files
                        .iter()
                        .filter(|(f, _)| file_read_visibility(&*policy, &session.graph, f).is_ok())
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect();
                    match format {
                        ExportFormat::Kpar => {
                            let bytes = export_kpar(&name, &readable, &session.external_libraries)?;
                            let dest = out.ok_or_else(|| {
                                "--out <PATH> is required for --format kpar".to_string()
                            })?;
                            std::fs::write(&dest, bytes)
                                .map_err(|e| format!("Write error: {e}"))?;
                            println!("Exported {}", dest.display());
                            Ok(())
                        }
                        ExportFormat::CompactJson => {
                            let s = export_compact_json(&readable, &session.external_libraries)?;
                            write_text_out(out.as_ref(), &s)
                        }
                        ExportFormat::FullJson => {
                            let s = export_full_json(&readable, &session.external_libraries)?;
                            write_text_out(out.as_ref(), &s)
                        }
                        ExportFormat::Xmi => {
                            let s = export_xmi(&readable, &session.external_libraries)?;
                            write_text_out(out.as_ref(), &s)
                        }
                        ExportFormat::RdfTurtle => {
                            let s = export_rdf_turtle(&readable, &session.external_libraries)?;
                            write_text_out(out.as_ref(), &s)
                        }
                        ExportFormat::JsonLd => {
                            let s = export_json_ld(&readable, &session.external_libraries)?;
                            write_text_out(out.as_ref(), &s)
                        }
                        ExportFormat::Sysml => {
                            let mut bundled = String::new();
                            for (fname, src) in &readable {
                                bundled.push_str(&format!("// === {fname} ===\n{src}\n"));
                            }
                            write_text_out(out.as_ref(), &bundled)
                        }
                        _ => unreachable!(),
                    }
                }
                ExportFormat::Svg
                | ExportFormat::Png
                | ExportFormat::Plantuml
                | ExportFormat::Mermaid => {
                    let filtered_graph = policy_filtered_graph(
                        &session.files,
                        &session.external_libraries,
                        &session.graph,
                        &*policy,
                    );
                    export_diagram_cli(
                        filtered_graph.as_ref(),
                        ExportDiagramCliArgs {
                            format,
                            out: out.as_ref(),
                            view: view.as_deref(),
                            all_views,
                            theme: theme.into(),
                            scale,
                            direction_override: direction.map(Into::into),
                        },
                    )
                }
                ExportFormat::Arxml => {
                    let filtered_graph = policy_filtered_graph(
                        &session.files,
                        &session.external_libraries,
                        &session.graph,
                        &*policy,
                    );
                    let opts = syssur_autosar::ArxmlExportOptions {
                        platform: platform.into(),
                        version: autosar_version.into(),
                        split_by_ecu,
                        root_package_name: name.clone(),
                    };
                    let res = syssur_autosar::export_arxml(filtered_graph.as_ref(), &opts)?;
                    for w in &res.report.warnings {
                        eprintln!("Warning: {w}");
                    }
                    if split_by_ecu {
                        let out_dir = out.ok_or_else(|| {
                            "--out <DIR> is required when using --split-by-ecu".to_string()
                        })?;
                        std::fs::create_dir_all(&out_dir)
                            .map_err(|e| format!("Create directory error: {e}"))?;
                        for f in &res.files {
                            let dest = out_dir.join(&f.filename);
                            std::fs::write(&dest, &f.content)
                                .map_err(|e| format!("Write {} failed: {e}", dest.display()))?;
                        }
                        println!(
                            "Exported {} ARXML file(s) ({}, {}) to {} [ECUs: {}, SWCs: {}, Interfaces: {}, Ports: {}, Connectors: {}, Runnables: {}]",
                            res.files.len(),
                            res.report.platform.label(),
                            res.report.version.label(),
                            out_dir.display(),
                            res.report.ecu_count,
                            res.report.swc_count,
                            res.report.interface_count,
                            res.report.port_count,
                            res.report.connector_count,
                            res.report.runnable_count,
                        );
                        Ok(())
                    } else {
                        let content = res
                            .files
                            .first()
                            .map(|f| f.content.as_str())
                            .unwrap_or_default();
                        write_text_out(out.as_ref(), content)
                    }
                }
                ExportFormat::Docx | ExportFormat::Pdf | ExportFormat::Html | ExportFormat::Md => {
                    let filtered_graph = policy_filtered_graph(
                        &session.files,
                        &session.external_libraries,
                        &session.graph,
                        &*policy,
                    );
                    let doc_fmt = match format {
                        ExportFormat::Docx => syssur_docgen::DocOutputFormat::Docx,
                        ExportFormat::Pdf => syssur_docgen::DocOutputFormat::Pdf,
                        ExportFormat::Html => syssur_docgen::DocOutputFormat::Html,
                        _ => syssur_docgen::DocOutputFormat::Markdown,
                    };
                    let spec = syssur_docgen::DocumentSpec::from_preset(
                        syssur_docgen::DocPreset::Sdd,
                        &name,
                        syssur_docgen::DocLocale::EnUs,
                    );
                    let gen = syssur_docgen::generate_document(
                        filtered_graph.as_ref(),
                        &spec,
                        doc_fmt,
                        &syssur_docgen::GenerateAssets::default(),
                    )
                    .map_err(|e| e.to_string())?;
                    if let Some(dest) = out.as_ref() {
                        std::fs::write(dest, &gen.bytes)
                            .map_err(|e| format!("Write error: {e}"))?;
                        println!("Exported {} ({} bytes)", dest.display(), gen.bytes.len());
                        Ok(())
                    } else if matches!(
                        doc_fmt,
                        syssur_docgen::DocOutputFormat::Html
                            | syssur_docgen::DocOutputFormat::Markdown
                    ) {
                        println!("{}", String::from_utf8_lossy(&gen.bytes));
                        Ok(())
                    } else {
                        Err("--out <FILE> is required for binary docx/pdf export".to_string())
                    }
                }
            })();
            match result {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("Export failed: {e}");
                    ExitCode::from(2)
                }
            }
        }
        Command::Fmt { check } => {
            let mut changed = Vec::new();
            let mut next_files = session.files.clone();
            for (fname, src) in &session.files {
                let fmt = SysmlEngine::format_source(src);
                if &fmt != src {
                    changed.push(fname.clone());
                    next_files.insert(fname.clone(), fmt);
                }
            }
            if check {
                if changed.is_empty() {
                    println!("All {} file(s) properly formatted.", session.files.len());
                    ExitCode::SUCCESS
                } else {
                    eprintln!("Unformatted files: {}", changed.join(", "));
                    ExitCode::from(1)
                }
            } else if changed.is_empty() {
                println!("All {} file(s) already formatted.", session.files.len());
                ExitCode::SUCCESS
            } else {
                match session.commit_files(next_files, &changed).await {
                    Ok(()) => {
                        println!(
                            "Formatted {} file(s): {}",
                            changed.len(),
                            changed.join(", ")
                        );
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("Format failed: {e}");
                        ExitCode::from(2)
                    }
                }
            }
        }
        Command::Exec {
            code,
            file,
            dry_run,
            allow_errors,
            format,
        } => {
            let script = match (code, file) {
                (Some(c), _) => c,
                (None, Some(path)) => match std::fs::read_to_string(&path) {
                    Ok(s) => s,
                    Err(e) => {
                        eprintln!("Failed to read script {}: {e}", path.display());
                        return ExitCode::from(2);
                    }
                },
                (None, None) => {
                    eprintln!("Either -e <CODE> or -f <FILE> must be provided");
                    return ExitCode::from(2);
                }
            };
            let limits = CodeModeLimits::default();
            match execute_script(
                &mut session,
                policy,
                &script,
                dry_run,
                allow_errors,
                &limits,
            )
            .await
            {
                Ok(outcome) => {
                    match format {
                        SimpleFormat::Json => {
                            println!(
                                "{}",
                                serde_json::to_string_pretty(&outcome).unwrap_or_default()
                            );
                        }
                        SimpleFormat::Human => {
                            for line in &outcome.logs {
                                println!("{line}");
                            }
                            if outcome.value != serde_json::Value::Null {
                                println!(
                                    "{}",
                                    serde_json::to_string_pretty(&outcome.value)
                                        .unwrap_or_default()
                                );
                            }
                            for d in &outcome.diffs {
                                println!("{}", d.unified_diff);
                            }
                            if let Some(ref err) = outcome.error {
                                eprintln!("Transaction rolled back: {err}");
                            }
                        }
                    }
                    if outcome.rolled_back || outcome.error.is_some() {
                        ExitCode::from(1)
                    } else {
                        ExitCode::SUCCESS
                    }
                }
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::from(2)
                }
            }
        }
        Command::Deps { write_lock, format } => {
            let report = dep_report.unwrap_or_default();
            if write_lock {
                let lock = syssur_store::git_deps::build_lockfile(&report);
                let lock_dir = cli
                    .ws
                    .workspace_manifest_dir()
                    .unwrap_or_else(|| PathBuf::from("."));
                let lock_path = lock_dir.join(syssur_store::git_deps::LOCKFILE_FILENAME);
                if let Err(e) = syssur_store::git_deps::write_lockfile(&lock_path, &lock) {
                    eprintln!("Error writing lockfile: {e}");
                    return ExitCode::from(2);
                }
            }
            match format {
                SimpleFormat::Json => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&report).unwrap_or_default()
                    );
                }
                SimpleFormat::Human => {
                    println!(
                        "Resolved {} pinned Git dependency(ies) ({} library file(s))",
                        report.dependencies.len(),
                        report.library_files.len()
                    );
                    for d in &report.dependencies {
                        let sub = d
                            .subdir
                            .as_deref()
                            .map(|s| format!(" subdir={s}"))
                            .unwrap_or_default();
                        println!(
                            "  {} @ {} ({}){} -> {} file(s) [{}]",
                            d.name,
                            d.requested_rev,
                            d.resolved_commit,
                            sub,
                            d.files.len(),
                            d.content_digest
                        );
                    }
                }
            }
            ExitCode::SUCCESS
        }
        Command::Safety { action } => match action {
            SafetySubcommand::Fmea { format } => {
                let rep = syssur_analysis::safety_analysis::generate_fmea(&session.graph);
                match format {
                    FmeaFormat::Json => {
                        println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
                    }
                    FmeaFormat::Csv => {
                        print!(
                            "{}",
                            syssur_analysis::safety_analysis::format_fmea_csv(&rep)
                        );
                    }
                    FmeaFormat::Markdown => {
                        print!(
                            "{}",
                            syssur_analysis::safety_analysis::format_fmea_markdown(&rep)
                        );
                    }
                    FmeaFormat::Human => {
                        println!(
                            "FMEA/FMECA: {} row(s) (High AP: {}, Med AP: {}, Low AP: {}, Max RPN: {}, Total Residual FIT: {})",
                            rep.rows.len(),
                            rep.high_ap_count,
                            rep.medium_ap_count,
                            rep.low_ap_count,
                            rep.max_rpn.map_or("—".to_string(), |v| v.to_string()),
                            rep.total_residual_fit
                                .map_or("—".to_string(), |v| format!("{v:.2}")),
                        );
                        for r in &rep.rows {
                            println!(
                                "  [{}] {} | {} | {} | RPN={} AP={} FIT_res={}",
                                r.id,
                                r.instance_path,
                                r.function_or_action,
                                r.failure_mode,
                                r.rpn.map_or("—".to_string(), |v| v.to_string()),
                                r.action_priority.map_or("—", |ap| ap.label()),
                                r.residual_fit
                                    .map_or("—".to_string(), |v| format!("{v:.2}")),
                            );
                        }
                    }
                }
                ExitCode::SUCCESS
            }
            SafetySubcommand::Fta {
                format,
                mission_hours,
                top_event,
            } => {
                let mut rep =
                    syssur_analysis::safety_analysis::generate_fta(&session.graph, mission_hours);
                if let Some(ref q) = top_event {
                    let ql = q.to_ascii_lowercase();
                    rep.trees.retain(|t| {
                        t.top_event_name.to_ascii_lowercase().contains(&ql)
                            || t.top_event_id.as_str().to_ascii_lowercase().contains(&ql)
                    });
                }
                match format {
                    FtaFormat::Json => {
                        println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
                    }
                    FtaFormat::Mermaid => {
                        for t in &rep.trees {
                            println!("%% {}", t.top_event_name);
                            print!(
                                "{}",
                                syssur_analysis::safety_analysis::format_fta_mermaid(t)
                            );
                        }
                    }
                    FtaFormat::Svg => {
                        if let Some(t) = rep.trees.first() {
                            print!("{}", syssur_analysis::safety_analysis::format_fta_svg(t));
                        }
                    }
                    FtaFormat::OpenPsa => {
                        if let Some(t) = rep.trees.first() {
                            print!(
                                "{}",
                                syssur_analysis::safety_analysis::format_fta_open_psa_xml(t)
                            );
                        }
                    }
                    FtaFormat::Human => {
                        println!(
                            "FTA: {} tree(s) (mission = {:.0} h)",
                            rep.trees.len(),
                            rep.mission_hours
                        );
                        for t in &rep.trees {
                            println!(
                                "  [{}] target={:?} PMHF={} target_FIT={} complies={:?} | MCS={} (SPF={}, DPF={})",
                                t.top_event_name,
                                t.target_asil,
                                t.computed_pmhf_fit
                                    .map_or("—".to_string(), |v| format!("{v:.3} FIT")),
                                t.pmhf_target_fit
                                    .map_or("—".to_string(), |v| format!("{v:.1} FIT")),
                                t.pmhf_meets_target,
                                t.minimal_cut_sets.len(),
                                t.spf_count,
                                t.dpf_count,
                            );
                            for m in t.minimal_cut_sets.iter().take(12) {
                                println!(
                                    "    MCS[ord={}]: {} (FIT_eq={})",
                                    m.order,
                                    m.events.join(" AND "),
                                    m.equivalent_fit
                                        .map_or("—".to_string(), |v| format!("{v:.4}")),
                                );
                            }
                        }
                    }
                }
                ExitCode::SUCCESS
            }
        },
        Command::Cyber { action } => match action {
            CyberSubcommand::Tara { format } => {
                let rep = syssur_analysis::cyber::generate_tara(&session.graph);
                match format {
                    TaraFormat::Json => {
                        println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
                    }
                    TaraFormat::Csv => {
                        print!("{}", syssur_analysis::cyber::format_tara_csv(&rep));
                    }
                    TaraFormat::Markdown => {
                        print!("{}", syssur_analysis::cyber::format_tara_markdown(&rep));
                    }
                    TaraFormat::Human => {
                        println!(
                            "TARA: {} asset(s), {} threat(s) (Max Risk: {}/5, High/Critical: {}, Unmitigated High: {}, Safety-linked: {})",
                            rep.assets.len(),
                            rep.threats.len(),
                            rep.max_risk,
                            rep.critical_high_count,
                            rep.unmitigated_high_count,
                            rep.safety_linked_count,
                        );
                        for t in &rep.threats {
                            println!(
                                "  [{}] {} | asset={} | STRIDE={} | CWE={} | Risk={}/5 -> {} ({})",
                                t.id,
                                t.name,
                                t.target_asset,
                                t.stride.label(),
                                t.cwe_id.as_deref().unwrap_or("—"),
                                t.risk_value,
                                t.residual_risk,
                                t.cal.label(),
                            );
                        }
                    }
                }
                ExitCode::SUCCESS
            }
            CyberSubcommand::Attacks { format, target } => {
                let mut rep = syssur_analysis::cyber::generate_attack_paths(&session.graph);
                if let Some(ref q) = target {
                    let ql = q.to_ascii_lowercase();
                    rep.trees.retain(|t| {
                        t.target_asset.to_ascii_lowercase().contains(&ql)
                            || t.title.to_ascii_lowercase().contains(&ql)
                    });
                    rep.multi_hop_paths.retain(|p| {
                        p.target_asset.to_ascii_lowercase().contains(&ql)
                            || p.entry_asset.to_ascii_lowercase().contains(&ql)
                    });
                }
                match format {
                    AttackFormat::Json => {
                        println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
                    }
                    AttackFormat::Mermaid => {
                        for t in &rep.trees {
                            println!("%% {}", t.title);
                            print!("{}", syssur_analysis::cyber::format_attack_tree_mermaid(t));
                        }
                    }
                    AttackFormat::Svg => {
                        if let Some(t) = rep.trees.first() {
                            print!("{}", syssur_analysis::cyber::format_attack_tree_svg(t));
                        }
                    }
                    AttackFormat::Human => {
                        println!(
                            "Attack Paths: {} tree(s), {} multi-hop path(s)",
                            rep.trees.len(),
                            rep.multi_hop_paths.len(),
                        );
                        for t in &rep.trees {
                            println!(
                                "  [{}] asset={} | feasibility={} | steps={} (unmitigated={})",
                                t.title,
                                t.target_asset,
                                t.overall_feasibility.label(),
                                t.step_count,
                                t.unmitigated_steps,
                            );
                        }
                        for p in &rep.multi_hop_paths {
                            println!(
                                "    {}: {} [feas={}, CWE={}]",
                                p.id,
                                p.hops.join(" -> "),
                                p.estimated_feasibility.label(),
                                p.cwe_hints.join(", "),
                            );
                        }
                    }
                }
                ExitCode::SUCCESS
            }
            CyberSubcommand::Compliance { format } => {
                let rep = syssur_analysis::cyber::generate_compliance_report(&session.graph);
                let has_errors = rep.findings.iter().any(|f| f.severity == "Error");
                match format {
                    ComplianceFormat::Json => {
                        println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
                    }
                    ComplianceFormat::Markdown => {
                        print!(
                            "{}",
                            syssur_analysis::cyber::format_compliance_markdown(&rep)
                        );
                    }
                    ComplianceFormat::Human => {
                        println!(
                            "ISO 21434 / UNECE R155: {}/7 categories addressed ({} mitigated), score={}%",
                            rep.categories_addressed,
                            rep.categories_mitigated,
                            rep.compliance_pct,
                        );
                        for c in &rep.unece_coverage {
                            println!(
                                "  [{}] {} — {} (threats={}, mitigated={}, max_risk={})",
                                c.code,
                                c.title,
                                c.status,
                                c.threat_count,
                                c.mitigated_count,
                                c.max_risk
                            );
                        }
                        for f in &rep.findings {
                            println!("  [{}] {}: {}", f.severity, f.rule, f.message);
                        }
                    }
                }
                if has_errors {
                    ExitCode::from(1)
                } else {
                    ExitCode::SUCCESS
                }
            }
        },
        Command::Mbple { action } => run_mbple_command(&session.graph, action),
        Command::Suspect { action } => run_suspect_command(&mut session, action).await,
        Command::Req { action } => run_req_command(&mut session, action).await,
        Command::Sim { action } => run_sim_command(&session.graph, action),
        Command::Doc(doc_args) => {
            let filtered = policy_filtered_graph(
                &session.files,
                &session.external_libraries,
                &session.graph,
                &*policy,
            );
            let proj_name = cli
                .ws
                .workspace
                .as_ref()
                .and_then(|p| p.file_name())
                .and_then(|s| s.to_str())
                .unwrap_or("SysML v2 Model");
            match syssur_cli::doc::run_doc_generate(filtered.as_ref(), proj_name, &doc_args) {
                Ok(code) => code,
                Err(e) => {
                    eprintln!("DocGen error: {e}");
                    ExitCode::from(2)
                }
            }
        }
        Command::SyncPermissions { .. }
        | Command::Mcp(_)
        | Command::Alm { .. }
        | Command::Migrate(_) => unreachable!(),
    }
}
