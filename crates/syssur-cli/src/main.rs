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

#[derive(Parser)]
#[command(
    name = "syssur",
    version = syssur_model::version::APP_VERSION,
    long_version = syssur_model::version::LONG_VERSION,
    about = "Headless SysML v2 CI/CD checker, Rhai Code Mode runner, and MCP server"
)]
struct Cli {
    #[command(flatten)]
    ws: WorkspaceCliArgs,

    #[command(subcommand)]
    cmd: Command,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum ReportFormat {
    Human,
    Json,
    Sarif,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum SimpleFormat {
    Human,
    Json,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum ExportFormat {
    Kpar,
    CompactJson,
    FullJson,
    Xmi,
    #[value(alias = "turtle")]
    RdfTurtle,
    #[value(alias = "jsonld")]
    JsonLd,
    Sysml,
    Svg,
    Png,
    Plantuml,
    Mermaid,
    Arxml,
    Docx,
    Pdf,
    Html,
    Md,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
enum CliArxmlPlatform {
    #[default]
    Classic,
    Adaptive,
}

impl From<CliArxmlPlatform> for syssur_autosar::ArxmlPlatform {
    fn from(value: CliArxmlPlatform) -> Self {
        match value {
            CliArxmlPlatform::Classic => Self::Classic,
            CliArxmlPlatform::Adaptive => Self::Adaptive,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
enum CliArxmlVersion {
    #[value(name = "r22-11", alias = "R22-11")]
    R22_11,
    #[default]
    #[value(name = "r23-11", alias = "R23-11")]
    R23_11,
    #[value(name = "r24-11", alias = "R24-11")]
    R24_11,
}

impl From<CliArxmlVersion> for syssur_autosar::ArxmlVersion {
    fn from(value: CliArxmlVersion) -> Self {
        match value {
            CliArxmlVersion::R22_11 => Self::R22_11,
            CliArxmlVersion::R23_11 => Self::R23_11,
            CliArxmlVersion::R24_11 => Self::R24_11,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
enum CliTheme {
    #[default]
    Light,
    Dark,
}

impl From<CliTheme> for ExportTheme {
    fn from(value: CliTheme) -> Self {
        match value {
            CliTheme::Light => ExportTheme::Light,
            CliTheme::Dark => ExportTheme::Dark,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum CliDirection {
    Tb,
    Lr,
}

impl From<CliDirection> for LayoutDirection {
    fn from(value: CliDirection) -> Self {
        match value {
            CliDirection::Tb => LayoutDirection::TopToBottom,
            CliDirection::Lr => LayoutDirection::LeftToRight,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum CliForgeKind {
    #[value(name = "github")]
    GitHub,
    #[value(name = "gitlab")]
    GitLab,
    #[value(name = "gitea")]
    Gitea,
}

impl From<CliForgeKind> for syssur_store::forge::ForgeKind {
    fn from(value: CliForgeKind) -> Self {
        match value {
            CliForgeKind::GitHub => Self::GitHub,
            CliForgeKind::GitLab => Self::GitLab,
            CliForgeKind::Gitea => Self::Gitea,
        }
    }
}

#[derive(Subcommand)]
enum Command {
    /// Run all CI/CD checks (lint + traceability + constraint verification)
    Check {
        #[arg(long, value_enum, default_value_t = ReportFormat::Human)]
        format: ReportFormat,
        #[arg(long)]
        deny_warnings: bool,
        #[arg(long)]
        min_satisfy_coverage: Option<f64>,
        #[arg(long)]
        min_verify_coverage: Option<f64>,
        #[arg(long)]
        strict: bool,
    },
    /// Run SysML v2 syntax and semantic diagnostics
    Lint {
        #[arg(long, value_enum, default_value_t = ReportFormat::Human)]
        format: ReportFormat,
        #[arg(long)]
        deny_warnings: bool,
    },
    /// Check cross-package traceability links and coverage thresholds
    Trace {
        #[arg(long, value_enum, default_value_t = ReportFormat::Human)]
        format: ReportFormat,
        #[arg(long)]
        kind: Option<String>,
        #[arg(long)]
        min_satisfy_coverage: Option<f64>,
        #[arg(long)]
        min_verify_coverage: Option<f64>,
    },
    /// Evaluate SysML v2 requirements and constraints
    Verify {
        #[arg(long, value_enum, default_value_t = ReportFormat::Human)]
        format: ReportFormat,
        #[arg(long)]
        strict: bool,
        /// Run interval propagation & Z3 SMT solver (when available) on undecided constraints
        #[arg(long)]
        solve: bool,
    },
    /// Run upstream/downstream impact analysis for an ElementId or short name
    Impact {
        target: String,
        #[arg(long, default_value_t = 4)]
        depth: usize,
        #[arg(long, value_enum, default_value_t = SimpleFormat::Human)]
        format: SimpleFormat,
    },
    /// Export workspace in SysML v2 interchange (.kpar, JSON, XMI, .sysml), AUTOSAR (.arxml), or diagram (SVG, PNG, PlantUML, Mermaid) formats
    Export {
        /// Optional positional export format (e.g. `syssur export arxml --out ecu.arxml`)
        #[arg(value_enum)]
        format_pos: Option<ExportFormat>,
        #[arg(long, value_enum, default_value_t = ExportFormat::CompactJson)]
        format: ExportFormat,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long, default_value = "syssur-project")]
        name: String,
        /// Target view name, ElementId, or package for diagram exports
        #[arg(long)]
        view: Option<String>,
        /// Export all visible views and packages into the `--out` directory
        #[arg(long, conflicts_with = "view")]
        all_views: bool,
        /// Diagram color theme for SVG/PNG export
        #[arg(long, value_enum, default_value_t = CliTheme::Light)]
        theme: CliTheme,
        /// PNG rasterization scale factor (0.5..=4.0)
        #[arg(long, default_value_t = 2.0)]
        scale: f32,
        /// Override diagram layout direction
        #[arg(long, value_enum)]
        direction: Option<CliDirection>,
        /// AUTOSAR target platform for ARXML export (`classic` or `adaptive`)
        #[arg(long, value_enum, default_value_t = CliArxmlPlatform::Classic)]
        platform: CliArxmlPlatform,
        /// AUTOSAR schema release version for ARXML export (`r22-11`, `r23-11`, or `r24-11`)
        #[arg(long, value_enum, default_value_t = CliArxmlVersion::R23_11)]
        autosar_version: CliArxmlVersion,
        /// Emit multi-file ARXML split (`Interfaces_DataTypes.arxml`, `Components.arxml`, `<Ecu>.arxml`) into `--out <DIR>`
        #[arg(long)]
        split_by_ecu: bool,
    },
    /// Format .sysml/.kerml files (or verify formatting in CI with --check)
    Fmt {
        #[arg(long)]
        check: bool,
    },
    /// Execute a sandboxed Rhai Code Mode script against the workspace
    Exec {
        /// Inline Rhai script
        #[arg(short = 'e', long = "eval", conflicts_with = "file")]
        code: Option<String>,
        /// Path to .rhai script file
        #[arg(short = 'f', long = "file")]
        file: Option<PathBuf>,
        /// Stage and return diffs + diagnostics without committing changes
        #[arg(long)]
        dry_run: bool,
        /// Commit edits even if new SysML diagnostics were introduced
        #[arg(long)]
        allow_errors: bool,
        #[arg(long, value_enum, default_value_t = SimpleFormat::Human)]
        format: SimpleFormat,
    },
    /// Resolve pinned Git-revision SysML v2 dependencies across repositories
    Deps {
        #[arg(long)]
        write_lock: bool,
        #[arg(long, value_enum, default_value_t = SimpleFormat::Human)]
        format: SimpleFormat,
    },
    /// Sync repository permissions from GitHub, GitLab, or Gitea into a Syssur RBAC policy
    SyncPermissions {
        #[arg(long, value_enum)]
        forge: CliForgeKind,
        #[arg(long)]
        repo: String,
        #[arg(long)]
        api_base: Option<String>,
        #[arg(long, env = "SYSSUR_FORGE_TOKEN")]
        token: Option<String>,
        #[arg(long)]
        user: Option<String>,
        #[arg(long, value_enum, default_value_t = CliPackageVisibility::WhiteBox)]
        default_visibility: CliPackageVisibility,
        #[arg(long = "repo-pkg")]
        repo_packages: Vec<String>,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long, value_enum, default_value_t = SimpleFormat::Human)]
        format: SimpleFormat,
    },
    /// Start the SysML v2 MCP server (Code Mode by default)
    Mcp(McpArgs),
    /// Synchronize requirements & constraints with ALM tools (Codebeamer, OSLC, ReqIF)
    Alm {
        #[command(subcommand)]
        action: AlmSubcommand,
    },
    /// Import and migrate a SysML v1 model (.xmi, .uml, .mdzip, .xml) into SysML v2
    Migrate(MigrateCommandArgs),
    /// Generate configurable engineering deliverables (Word .docx, vector PDF, HTML, Markdown)
    Doc(syssur_cli::doc::DocCommandArgs),
    /// Automated ISO 26262 safety analysis artifact generation (FMEA/FMECA and FTA)
    Safety {
        #[command(subcommand)]
        action: SafetySubcommand,
    },
    /// Automated ISO/SAE 21434 cybersecurity modeling, TARA, MITRE CWE attack paths, and UNECE R155 compliance
    Cyber {
        #[command(subcommand)]
        action: CyberSubcommand,
    },
    /// Model-Based Product Line Engineering (MBPLE): variation points, CSP/Z3 solving, and materialization
    Mbple {
        #[command(subcommand)]
        action: MbpleSubcommand,
    },
    /// Traceability Suspect Links: baseline upstream elements, detect drift, acknowledge links
    Suspect {
        #[command(subcommand)]
        action: SuspectSubcommand,
    },
    /// Requirements Engineering: auto-numbering, uniqueness check, glossary, and constraint formalization
    Req {
        #[command(subcommand)]
        action: ReqSubcommand,
    },
    /// Simulation: native SysML v2 behavioral execution, FMI 2.0/3.0 CS+ME & Rhai SIL, Trade Studies, Monte-Carlo, and multiphysics solvers
    Sim {
        #[command(subcommand)]
        action: SimSubcommand,
    },
}

#[derive(Subcommand, Debug)]
enum MbpleSubcommand {
    /// List variation points, inter-variation constraints, and named configurations
    List {
        #[arg(long, value_enum, default_value_t = MbpleListFormat::Human)]
        format: MbpleListFormat,
    },
    /// Evaluate partial/full variant selections (`--select point=variant`) and run optional Z3 SMT check
    Check {
        #[arg(long)]
        select: Vec<String>,
        #[arg(long)]
        z3: bool,
        #[arg(long, value_enum, default_value_t = MbpleListFormat::Human)]
        format: MbpleListFormat,
    },
    /// Auto-complete partial selections into a valid configuration using the CSP/SAT solver
    Solve {
        #[arg(long)]
        select: Vec<String>,
        #[arg(long, value_enum, default_value_t = MbpleListFormat::Human)]
        format: MbpleListFormat,
    },
    /// Materialize a valid configuration as concrete SysML v2 source
    Materialize {
        #[arg(long)]
        name: String,
        #[arg(long, default_value = "")]
        base_def: String,
        #[arg(long)]
        select: Vec<String>,
    },
}

#[derive(Subcommand, Debug)]
enum SuspectSubcommand {
    /// Inspect Satisfy/Verify/Refine/Derive links for direct or transitive upstream drift
    Status {
        #[arg(long, value_enum, default_value_t = MbpleListFormat::Human)]
        format: MbpleListFormat,
        #[arg(long)]
        fail_on_suspect: bool,
    },
    /// Initialize or refresh `@SuspectBaseline` metadata on all upstream elements
    Baseline {
        #[arg(long)]
        actor: Option<String>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Acknowledge suspect links by writing `@LinkReview` metadata
    Ack {
        #[arg(long)]
        link: Vec<String>,
        #[arg(long)]
        all: bool,
        #[arg(long)]
        reviewer: Option<String>,
        #[arg(long)]
        rationale: Option<String>,
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Subcommand, Debug)]
enum ReqSubcommand {
    /// Audit requirement IDs, INCOSE quality scores, glossary terms, and formalization candidates
    Check {
        #[arg(long, value_enum, default_value_t = MbpleListFormat::Human)]
        format: MbpleListFormat,
        #[arg(long)]
        fail_on_duplicate: bool,
    },
    /// Assign unique IDs to requirements missing short IDs (and optionally renumber duplicates)
    Number {
        #[arg(long)]
        fix_duplicates: bool,
        #[arg(long)]
        dry_run: bool,
    },
    /// List explicit `@GlossaryTerm` entries and auto-indexed model glossary terms
    Glossary {
        #[arg(long, value_enum, default_value_t = MbpleListFormat::Human)]
        format: MbpleListFormat,
    },
    /// Suggest or insert SysML v2 `require constraint { ... }` from requirement text and glossary
    Formalize {
        #[arg(long)]
        req: Option<String>,
        #[arg(long)]
        apply: bool,
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Copy, Clone, Debug, clap::ValueEnum)]
enum MbpleListFormat {
    Human,
    Json,
    Csv,
    Markdown,
}

#[derive(Subcommand, Debug)]
enum CyberSubcommand {
    /// Derive ISO/SAE 21434 TARA risk matrix (STRIDE, S/F/O/P Impact, Attack Potential, CAL)
    Tara {
        #[arg(long, value_enum, default_value_t = TaraFormat::Human)]
        format: TaraFormat,
    },
    /// Derive MITRE CWE attack trees and multi-hop architectural attack paths
    Attacks {
        #[arg(long, value_enum, default_value_t = AttackFormat::Human)]
        format: AttackFormat,
        #[arg(long)]
        target: Option<String>,
    },
    /// Check ISO/SAE 21434 compliance rules and UNECE R155 Annex 5 coverage
    Compliance {
        #[arg(long, value_enum, default_value_t = ComplianceFormat::Human)]
        format: ComplianceFormat,
    },
}

#[derive(Copy, Clone, Debug, clap::ValueEnum)]
enum TaraFormat {
    Human,
    Json,
    Csv,
    Markdown,
}

#[derive(Copy, Clone, Debug, clap::ValueEnum)]
enum AttackFormat {
    Human,
    Json,
    Mermaid,
    Svg,
}

#[derive(Copy, Clone, Debug, clap::ValueEnum)]
enum ComplianceFormat {
    Human,
    Json,
    Markdown,
}

#[derive(Subcommand, Debug)]
enum SafetySubcommand {
    /// Derive FMEA / FMECA grid from instances, actions, and @FailureMode metadata
    Fmea {
        #[arg(long, value_enum, default_value_t = FmeaFormat::Human)]
        format: FmeaFormat,
    },
    /// Derive Fault Tree Analysis (FTA), Minimal Cut Sets, and PMHF metrics
    Fta {
        #[arg(long, value_enum, default_value_t = FtaFormat::Human)]
        format: FtaFormat,
        #[arg(long, default_value_t = syssur_lang::safety_analysis::DEFAULT_MISSION_HOURS)]
        mission_hours: f64,
        #[arg(long)]
        top_event: Option<String>,
    },
}

#[derive(Copy, Clone, Debug, clap::ValueEnum)]
enum FmeaFormat {
    Human,
    Json,
    Csv,
    Markdown,
}

#[derive(Copy, Clone, Debug, clap::ValueEnum)]
enum FtaFormat {
    Human,
    Json,
    Mermaid,
    Svg,
    #[value(name = "openpsa")]
    OpenPsa,
}

fn print_lint_human(rep: &LintReport) {
    println!(
        "Lint: {} ({} error(s), {} warning(s), {} info, {} hint(s))",
        if rep.passed { "PASSED" } else { "FAILED" },
        rep.error_count,
        rep.warning_count,
        rep.info_count,
        rep.hint_count
    );
    for d in &rep.diagnostics {
        let badge = match &d.rule {
            Some(r) => format!("[{}:{r}]", d.severity),
            None => format!("[{}]", d.severity),
        };
        println!(
            "  {badge} {}:{}:{} — {}",
            d.file, d.line, d.column, d.message
        );
    }
}

fn print_trace_human(rep: &TraceabilityReport) {
    println!(
        "Traceability: {} (reqs={}, satisfy={:.1}% ({}/{}), verify={:.1}% ({}/{}), cross_pkg_links={})",
        if rep.passed { "PASSED" } else { "FAILED" },
        rep.total_requirements,
        rep.satisfy_coverage_pct,
        rep.satisfied_count,
        rep.total_requirements,
        rep.verify_coverage_pct,
        rep.verified_count,
        rep.total_requirements,
        rep.cross_package_links
    );
    if !rep.uncovered_requirements.is_empty() {
        println!(
            "  Uncovered requirements: {}",
            rep.uncovered_requirements.join(", ")
        );
    }
}

fn print_verify_human(rep: &VerifyReport) {
    println!(
        "Verify: {} (total={}, satisfied={}, violated={}, undecided={})",
        if rep.passed { "PASSED" } else { "FAILED" },
        rep.total,
        rep.satisfied,
        rep.violated,
        rep.undecided
    );
    for v in &rep.verdicts {
        let extra = v
            .reason
            .as_ref()
            .map(|r| format!(" ({r})"))
            .unwrap_or_default();
        println!(
            "  [{}] {} ({}:{}){}",
            v.status, v.name, v.file, v.line, extra
        );
    }
}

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
                Some(syssur_lang::eval::verify_workspace_with_solver(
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
                let rep = syssur_lang::safety_analysis::generate_fmea(&session.graph);
                match format {
                    FmeaFormat::Json => {
                        println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
                    }
                    FmeaFormat::Csv => {
                        print!("{}", syssur_lang::safety_analysis::format_fmea_csv(&rep));
                    }
                    FmeaFormat::Markdown => {
                        print!(
                            "{}",
                            syssur_lang::safety_analysis::format_fmea_markdown(&rep)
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
                    syssur_lang::safety_analysis::generate_fta(&session.graph, mission_hours);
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
                            print!("{}", syssur_lang::safety_analysis::format_fta_mermaid(t));
                        }
                    }
                    FtaFormat::Svg => {
                        if let Some(t) = rep.trees.first() {
                            print!("{}", syssur_lang::safety_analysis::format_fta_svg(t));
                        }
                    }
                    FtaFormat::OpenPsa => {
                        if let Some(t) = rep.trees.first() {
                            print!(
                                "{}",
                                syssur_lang::safety_analysis::format_fta_open_psa_xml(t)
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
                let rep = syssur_lang::cyber::generate_tara(&session.graph);
                match format {
                    TaraFormat::Json => {
                        println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
                    }
                    TaraFormat::Csv => {
                        print!("{}", syssur_lang::cyber::format_tara_csv(&rep));
                    }
                    TaraFormat::Markdown => {
                        print!("{}", syssur_lang::cyber::format_tara_markdown(&rep));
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
                let mut rep = syssur_lang::cyber::generate_attack_paths(&session.graph);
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
                            print!("{}", syssur_lang::cyber::format_attack_tree_mermaid(t));
                        }
                    }
                    AttackFormat::Svg => {
                        if let Some(t) = rep.trees.first() {
                            print!("{}", syssur_lang::cyber::format_attack_tree_svg(t));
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
                let rep = syssur_lang::cyber::generate_compliance_report(&session.graph);
                let has_errors = rep.findings.iter().any(|f| f.severity == "Error");
                match format {
                    ComplianceFormat::Json => {
                        println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
                    }
                    ComplianceFormat::Markdown => {
                        print!("{}", syssur_lang::cyber::format_compliance_markdown(&rep));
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

fn write_text_out(out: Option<&PathBuf>, content: &str) -> Result<(), String> {
    if let Some(dest) = out {
        std::fs::write(dest, content).map_err(|e| format!("Write error: {e}"))?;
        println!("Exported {}", dest.display());
    } else {
        println!("{content}");
    }
    Ok(())
}

fn sanitize_diagram_stem(title: &str) -> String {
    let raw: String = title
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = raw.trim_matches('_');
    if trimmed.is_empty() {
        "diagram".to_string()
    } else {
        trimmed.to_string()
    }
}

fn diagram_extension(format: ExportFormat) -> &'static str {
    match format {
        ExportFormat::Svg => "svg",
        ExportFormat::Png => "png",
        ExportFormat::Plantuml => "puml",
        ExportFormat::Mermaid => "mmd",
        _ => "txt",
    }
}

fn render_diagram_payload(
    scene: &DiagramScene,
    format: ExportFormat,
    theme: ExportTheme,
    scale: f32,
) -> Result<Vec<u8>, String> {
    match format {
        ExportFormat::Svg => Ok(export_svg(
            scene,
            &SvgOptions {
                theme,
                ..SvgOptions::default()
            },
        )
        .into_bytes()),
        ExportFormat::Png => export_png(
            scene,
            &PngOptions {
                theme,
                scale,
                ..PngOptions::default()
            },
        ),
        ExportFormat::Plantuml => Ok(export_plantuml(scene).into_bytes()),
        ExportFormat::Mermaid => Ok(export_mermaid(scene).into_bytes()),
        _ => Err("Unsupported diagram format".to_string()),
    }
}

struct ExportDiagramCliArgs<'a> {
    format: ExportFormat,
    out: Option<&'a PathBuf>,
    view: Option<&'a str>,
    all_views: bool,
    theme: ExportTheme,
    scale: f32,
    direction_override: Option<LayoutDirection>,
}

fn export_diagram_cli(
    graph: &syssur_model::DefinitionGraph,
    args: ExportDiagramCliArgs<'_>,
) -> Result<(), String> {
    let ExportDiagramCliArgs {
        format,
        out,
        view,
        all_views,
        theme,
        scale,
        direction_override,
    } = args;
    if all_views {
        let dir =
            out.ok_or_else(|| "--out <DIR> is required when using --all-views".to_string())?;
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("Failed to create output directory {}: {e}", dir.display()))?;
        let views = list_exportable_views(graph);
        if views.is_empty() {
            return Err("No exportable views or packages found in visible workspace".to_string());
        }
        let ext = diagram_extension(format);
        let mut used_stems = std::collections::BTreeMap::<String, usize>::new();
        for (title, scope, view_kind) in views {
            let scene = build_scene_for_scope_with_direction(
                graph,
                &scope,
                view_kind,
                direction_override,
                &title,
            );
            let bytes = render_diagram_payload(&scene, format, theme, scale)?;
            let base = sanitize_diagram_stem(&title);
            let count = used_stems.entry(base.clone()).or_insert(0);
            let stem = if *count == 0 {
                base
            } else {
                format!("{base}_{}", *count)
            };
            *count += 1;
            let dest = dir.join(format!("{stem}.{ext}"));
            std::fs::write(&dest, bytes).map_err(|e| format!("Write error: {e}"))?;
            println!("Exported {}", dest.display());
        }
        return Ok(());
    }

    let (scope, view_kind, title) = resolve_view_scope(graph, view)?;
    let scene =
        build_scene_for_scope_with_direction(graph, &scope, view_kind, direction_override, title);
    let bytes = render_diagram_payload(&scene, format, theme, scale)?;
    if format == ExportFormat::Png {
        let dest = out.ok_or_else(|| "--out <PATH> is required for --format png".to_string())?;
        std::fs::write(dest, bytes).map_err(|e| format!("Write error: {e}"))?;
        println!("Exported {}", dest.display());
        Ok(())
    } else {
        let text = String::from_utf8(bytes).map_err(|e| format!("UTF-8 error: {e}"))?;
        write_text_out(out, &text)
    }
}

fn parse_select_pairs(pairs: &[String]) -> std::collections::BTreeMap<String, String> {
    let mut map = std::collections::BTreeMap::new();
    for pair in pairs {
        if let Some((k, v)) = pair.split_once('=') {
            let kt = k.trim();
            let vt = v.trim();
            if !kt.is_empty() && !vt.is_empty() {
                map.insert(kt.to_string(), vt.to_string());
            }
        }
    }
    map
}

fn run_mbple_command(graph: &syssur_model::DefinitionGraph, action: MbpleSubcommand) -> ExitCode {
    let model = syssur_lang::variability::extract_variability_model(graph);
    match action {
        MbpleSubcommand::List { format } => {
            let empty = std::collections::BTreeMap::new();
            let eval = syssur_lang::variability::evaluate_configuration(&model, &empty);
            match format {
                MbpleListFormat::Json => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&model).unwrap_or_default()
                    );
                }
                MbpleListFormat::Csv => {
                    print!(
                        "{}",
                        syssur_lang::variability::format_variability_csv(&model, &eval, &empty)
                    );
                }
                MbpleListFormat::Markdown => {
                    print!(
                        "{}",
                        syssur_lang::variability::format_variability_markdown(
                            &model, &eval, &empty
                        )
                    );
                }
                MbpleListFormat::Human => {
                    println!(
                        "MBPLE Variability Model: {} variation point(s), {} constraint(s), {} named config(s)",
                        model.points.len(),
                        model.constraints.len(),
                        model.configurations.len()
                    );
                    for p in &model.points {
                        let names: Vec<&str> = p.variants.iter().map(|v| v.name.as_str()).collect();
                        println!(
                            "  [{}] {} => [{}]",
                            p.discipline.label(),
                            p.name,
                            names.join(", ")
                        );
                    }
                    for c in &model.constraints {
                        println!("  [{}] {}: {}", c.kind.label(), c.name, c.expression);
                    }
                }
            }
            ExitCode::SUCCESS
        }
        MbpleSubcommand::Check { select, z3, format } => {
            let sel = parse_select_pairs(&select);
            let eval = syssur_lang::variability::evaluate_configuration(&model, &sel);
            let z3_rep = if z3 {
                Some(syssur_lang::variability::verify_configuration_with_z3(
                    &model, &sel,
                ))
            } else {
                None
            };
            match format {
                MbpleListFormat::Json => {
                    let payload = serde_json::json!({
                        "evaluation": eval,
                        "z3": z3_rep,
                    });
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&payload).unwrap_or_default()
                    );
                }
                MbpleListFormat::Csv => {
                    print!(
                        "{}",
                        syssur_lang::variability::format_variability_csv(&model, &eval, &sel)
                    );
                }
                MbpleListFormat::Markdown => {
                    print!(
                        "{}",
                        syssur_lang::variability::format_variability_markdown(&model, &eval, &sel)
                    );
                }
                MbpleListFormat::Human => {
                    println!(
                        "MBPLE Check: consistent={}, complete={}, blocked={}",
                        eval.is_consistent,
                        eval.is_complete,
                        eval.blocked_choices.len()
                    );
                    if let Some(ref zr) = z3_rep {
                        println!("  Solver [{}]: {}", zr.engine, zr.sat_status);
                    }
                    for o in &eval.outcomes {
                        println!("  [{}] {}: {}", o.status.label(), o.name, o.expression);
                    }
                    for b in &eval.blocked_choices {
                        println!(
                            "  BLOCKED {}.{} => {}",
                            b.point_name,
                            b.variant_name,
                            b.reasons.join("; ")
                        );
                    }
                }
            }
            if eval.is_consistent {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        MbpleSubcommand::Solve { select, format } => {
            let sel = parse_select_pairs(&select);
            let Some(completed) =
                syssur_lang::variability::autocomplete_configuration(&model, &sel)
            else {
                eprintln!("UNSAT: no valid completion exists for the provided selections.");
                return ExitCode::from(1);
            };
            let eval = syssur_lang::variability::evaluate_configuration(&model, &completed);
            match format {
                MbpleListFormat::Json => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&completed).unwrap_or_default()
                    );
                }
                MbpleListFormat::Csv => {
                    print!(
                        "{}",
                        syssur_lang::variability::format_variability_csv(&model, &eval, &completed)
                    );
                }
                MbpleListFormat::Markdown => {
                    print!(
                        "{}",
                        syssur_lang::variability::format_variability_markdown(
                            &model, &eval, &completed
                        )
                    );
                }
                MbpleListFormat::Human => {
                    println!(
                        "SAT witness configuration ({} selections):",
                        completed.len()
                    );
                    for (k, v) in &completed {
                        println!("  {k} = {v}");
                    }
                }
            }
            ExitCode::SUCCESS
        }
        MbpleSubcommand::Materialize {
            name,
            base_def,
            select,
        } => {
            let sel = parse_select_pairs(&select);
            let eval = syssur_lang::variability::evaluate_configuration(&model, &sel);
            if !eval.is_consistent {
                eprintln!(
                    "Cannot materialize inconsistent configuration: {}",
                    eval.unsat_core.join("; ")
                );
                return ExitCode::from(1);
            }
            let snippet = syssur_lang::variability::materialize_configuration_sysml(
                &model, &name, &base_def, &sel,
            );
            println!("{snippet}");
            ExitCode::SUCCESS
        }
    }
}

async fn run_suspect_command(
    session: &mut syssur_cli::workspace::WorkspaceSession,
    action: SuspectSubcommand,
) -> ExitCode {
    match action {
        SuspectSubcommand::Status {
            format,
            fail_on_suspect,
        } => {
            let rep = syssur_lang::suspect::analyze_suspect_links(&session.graph);
            match format {
                MbpleListFormat::Json => {
                    println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
                }
                MbpleListFormat::Csv => {
                    print!("{}", syssur_lang::suspect::format_suspect_csv(&rep));
                }
                MbpleListFormat::Markdown => {
                    print!("{}", syssur_lang::suspect::format_suspect_markdown(&rep));
                }
                MbpleListFormat::Human => {
                    println!(
                        "Suspect Links: direct={}, transitive={}, clean={}, unbaselined={}",
                        rep.direct_suspect_count,
                        rep.transitive_suspect_count,
                        rep.clean_count,
                        rep.unbaselined_count
                    );
                    for l in &rep.links {
                        println!(
                            "  [{}] {} ({} -> {}) path=[{}]",
                            l.status.label(),
                            l.kind.label(),
                            l.upstream_name,
                            l.downstream_name,
                            l.propagation_path.join(" -> ")
                        );
                        for d in &l.diffs {
                            println!("    diff {}: '{}' -> '{}'", d.field, d.before, d.after);
                        }
                    }
                }
            }
            if fail_on_suspect && rep.total_suspect_count() > 0 {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            }
        }
        SuspectSubcommand::Baseline { actor, dry_run } => {
            let actor_name = actor
                .or_else(|| std::env::var("USER").ok())
                .unwrap_or_else(|| "syssur-cli".to_string());
            let ts = syssur_lang::suspect::utc_timestamp_now();
            let updates = syssur_lang::suspect::plan_baseline_edits(
                &session.files,
                &session.graph,
                &actor_name,
                &ts,
            );
            apply_cli_suspect_updates(session, updates, dry_run).await
        }
        SuspectSubcommand::Ack {
            link,
            all,
            reviewer,
            rationale,
            dry_run,
        } => {
            let rep = syssur_lang::suspect::analyze_suspect_links(&session.graph);
            let target_ids: Vec<String> = if all {
                rep.links
                    .iter()
                    .filter(|l| l.status.is_suspect())
                    .map(|l| l.id.clone())
                    .collect()
            } else {
                link
            };
            if target_ids.is_empty() {
                println!("No matching suspect links to acknowledge.");
                return ExitCode::SUCCESS;
            }
            let rev = reviewer
                .or_else(|| std::env::var("USER").ok())
                .unwrap_or_else(|| "syssur-cli".to_string());
            let rat = rationale.unwrap_or_else(|| "Verified and acknowledged via CLI".to_string());
            let ts = syssur_lang::suspect::utc_timestamp_now();
            let updates = syssur_lang::suspect::plan_acknowledge_edits(
                &session.files,
                &session.graph,
                &target_ids,
                &rev,
                &ts,
                &rat,
            );
            apply_cli_suspect_updates(session, updates, dry_run).await
        }
    }
}

async fn apply_cli_suspect_updates(
    session: &mut syssur_cli::workspace::WorkspaceSession,
    updates: BTreeMap<String, String>,
    dry_run: bool,
) -> ExitCode {
    if updates.is_empty() {
        println!("No workspace edits required.");
        return ExitCode::SUCCESS;
    }
    if dry_run {
        println!("Dry-run: would update {} file(s):", updates.len());
        for f in updates.keys() {
            println!("  {f}");
        }
        return ExitCode::SUCCESS;
    }
    let changed: Vec<String> = updates.keys().cloned().collect();
    let mut next_files = session.files.clone();
    for (f, content) in updates {
        next_files.insert(f, content);
    }
    match session.commit_files(next_files, &changed).await {
        Ok(()) => {
            println!("Updated {} file(s).", changed.len());
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("Failed to commit suspect updates: {err}");
            ExitCode::from(1)
        }
    }
}

async fn run_req_command(
    session: &mut syssur_cli::workspace::WorkspaceSession,
    action: ReqSubcommand,
) -> ExitCode {
    match action {
        ReqSubcommand::Check {
            format,
            fail_on_duplicate,
        } => {
            let rep = syssur_lang::req_engineering::analyze_requirements(&session.graph);
            match format {
                MbpleListFormat::Json => {
                    println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
                }
                MbpleListFormat::Csv => {
                    print!(
                        "{}",
                        syssur_lang::req_engineering::format_req_analysis_csv(&rep)
                    );
                }
                MbpleListFormat::Markdown => {
                    print!(
                        "{}",
                        syssur_lang::req_engineering::format_req_analysis_markdown(&rep)
                    );
                }
                MbpleListFormat::Human => {
                    println!(
                        "Requirements: total={}, duplicates={}, missing_ids={}, avg_quality={}/100, formalizable={}, glossary={}",
                        rep.items.len(),
                        rep.duplicate_id_count,
                        rep.missing_id_count,
                        rep.avg_quality_score,
                        rep.formalizable_count,
                        rep.glossary.len()
                    );
                    for it in &rep.items {
                        println!(
                            "  [{}] {} ({}) quality={}/100 terms=[{}]",
                            it.id_status.label(),
                            it.short_id.as_deref().unwrap_or("—"),
                            it.name,
                            it.quality_score,
                            it.matched_glossary_terms.join(", ")
                        );
                        for sug in &it.suggestions {
                            println!(
                                "    suggest ({}%): {}",
                                sug.confidence_pct,
                                sug.sysml_snippet.replace('\n', " ")
                            );
                        }
                    }
                }
            }
            if fail_on_duplicate && rep.duplicate_id_count > 0 {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            }
        }
        ReqSubcommand::Number {
            fix_duplicates,
            dry_run,
        } => {
            let mut updates = syssur_lang::req_engineering::plan_assign_missing_ids(
                &session.files,
                &session.graph,
            );
            if fix_duplicates {
                let mut staged = session.files.clone();
                for (f, c) in &updates {
                    staged.insert(f.clone(), c.clone());
                }
                let next_graph = session.parse_files(&staged);
                let dup_updates =
                    syssur_lang::req_engineering::plan_fix_duplicate_ids(&staged, &next_graph);
                for (f, c) in dup_updates {
                    updates.insert(f, c);
                }
            }
            apply_cli_suspect_updates(session, updates, dry_run).await
        }
        ReqSubcommand::Glossary { format } => {
            let entries = syssur_lang::req_engineering::extract_glossary(&session.graph);
            match format {
                MbpleListFormat::Json => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&entries).unwrap_or_default()
                    );
                }
                _ => {
                    println!("Glossary entries: {}", entries.len());
                    for g in &entries {
                        println!(
                            "  [{}] {} -> {} ({}) aliases=[{}]",
                            g.source.label(),
                            g.term,
                            g.binds_to,
                            g.unit,
                            g.aliases.join(", ")
                        );
                    }
                }
            }
            ExitCode::SUCCESS
        }
        ReqSubcommand::Formalize {
            req,
            apply,
            dry_run,
        } => {
            let rep = syssur_lang::req_engineering::analyze_requirements(&session.graph);
            let target_item = rep.items.iter().find(|it| {
                !it.suggestions.is_empty()
                    && req.as_deref().is_none_or(|q| {
                        it.name.eq_ignore_ascii_case(q)
                            || it
                                .short_id
                                .as_deref()
                                .is_some_and(|s| s.eq_ignore_ascii_case(q))
                            || it.id.as_str().eq_ignore_ascii_case(q)
                    })
            });
            let Some(item) = target_item else {
                println!("No matching formalizable requirement found.");
                return ExitCode::SUCCESS;
            };
            let sug = &item.suggestions[0];
            println!("Requirement `{}` -> {}", item.name, sug.sysml_snippet);
            if apply {
                let updates = syssur_lang::req_engineering::plan_insert_formalized_constraint(
                    &session.files,
                    &session.graph,
                    &item.id,
                    sug,
                );
                return apply_cli_suspect_updates(session, updates, dry_run).await;
            }
            ExitCode::SUCCESS
        }
    }
}

#[derive(Subcommand)]
enum SimSubcommand {
    /// Step-by-step native SysML v2 / KerML behavioral execution (Actions, States, Sequences)
    Run {
        /// Target Action, State, or Sequence name (defaults to first executable behavior)
        #[arg(long)]
        target: Option<String>,
        #[arg(long, default_value_t = 10)]
        steps: usize,
        #[arg(long, default_value_t = 0.5)]
        dt: f64,
        /// Comma-separated signals to inject before stepping
        #[arg(long)]
        triggers: Option<String>,
        /// Output format: human, json, csv, sysml
        #[arg(long, default_value = "human")]
        format: String,
    },
    /// Run FMI 2.0/3.0 Co-Simulation or Model Exchange FMU or a Rhai SIL script
    Fmu {
        /// Path to an `.fmu` archive
        #[arg(long)]
        fmu: Option<PathBuf>,
        /// Path to a `.rhai` SIL script (uses built-in EV Thermal Cruise SIL script if neither --fmu nor --script is provided)
        #[arg(long)]
        script: Option<PathBuf>,
        /// FMI mode: cs | me
        #[arg(long, default_value = "me")]
        mode: String,
        /// ODE integrator for Model Exchange: euler | rk4 | rk45
        #[arg(long, default_value = "rk4")]
        ode: String,
        #[arg(long, default_value_t = 5.0)]
        duration: f64,
        #[arg(long, default_value_t = 0.25)]
        dt: f64,
        /// Output CSV path (or prints JSON summary to stdout)
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Evaluate SysML v2 TradeStudy alternatives, Pareto frontier, and Tornado sensitivity
    TradeStudy {
        #[arg(long)]
        study: Option<String>,
        /// Output format: human, json, markdown, csv
        #[arg(long, default_value = "human")]
        format: String,
    },
    /// Run deterministic Monte-Carlo uncertainty & requirement pass-rate analysis
    MonteCarlo {
        #[arg(long, default_value_t = 500)]
        samples: usize,
        #[arg(long, default_value_t = 42)]
        seed: u64,
        #[arg(long, default_value_t = true)]
        lhs: bool,
        /// Output format: human, json, markdown, csv
        #[arg(long, default_value = "human")]
        format: String,
    },
    /// Evaluate an external multiphysics solver backend (openmodelica, matlab, mathematica, http)
    Solver {
        #[arg(long)]
        backend: String,
        #[arg(long)]
        script: String,
        #[arg(long)]
        endpoint: Option<String>,
    },
}

fn run_sim_command(graph: &syssur_model::DefinitionGraph, action: SimSubcommand) -> ExitCode {
    match action {
        SimSubcommand::Run {
            target,
            steps,
            dt,
            triggers,
            format,
        } => {
            let targets = syssur_sim::behavior::list_executable_behaviors(graph);
            let chosen = if let Some(ref q) = target {
                targets.into_iter().find(|t| {
                    t.element_id().short_name().eq_ignore_ascii_case(q)
                        || t.element_id().as_str().eq_ignore_ascii_case(q)
                })
            } else {
                targets.into_iter().next()
            };
            let Some(chosen) = chosen else {
                eprintln!("No executable Action, State, or Sequence behavior found in workspace.");
                return ExitCode::from(2);
            };
            let mut eng = syssur_sim::behavior::SysmlBehaviorEngine::new(graph, chosen);
            if let Some(trig_csv) = triggers {
                for s in trig_csv.split(',') {
                    eng.inject_signal(s);
                }
            }
            eng.run_until_breakpoint(graph, steps, dt);
            match format.to_ascii_lowercase().as_str() {
                "json" => println!(
                    "{}",
                    serde_json::to_string_pretty(&eng.snapshots).unwrap_or_default()
                ),
                "csv" => println!("{}", eng.export_csv()),
                "sysml" => println!("{}", eng.export_sysml_snapshots()),
                _ => {
                    println!(
                        "Behavior {}: {} step(s), t={:.2}s, active=[{}]",
                        eng.target.display_label(),
                        eng.step,
                        eng.sim_time_s,
                        eng.active_nodes
                            .iter()
                            .map(|id| id.short_name())
                            .collect::<Vec<_>>()
                            .join(", ")
                    );
                }
            }
            ExitCode::SUCCESS
        }
        SimSubcommand::Fmu {
            fmu,
            script,
            mode,
            ode,
            duration,
            dt,
            out,
        } => {
            if let Some(fmu_path) = fmu {
                let bytes = match std::fs::read(&fmu_path) {
                    Ok(b) => b,
                    Err(e) => {
                        eprintln!("Failed to read FMU {}: {e}", fmu_path.display());
                        return ExitCode::from(2);
                    }
                };
                let cfg = syssur_sim::fmi::FmuRunConfig {
                    mode: syssur_sim::fmi::archive::FmiMode::parse_str(&mode)
                        .unwrap_or(syssur_sim::fmi::archive::FmiMode::CoSimulation),
                    ode_method: syssur_sim::fmi::ode::OdeMethod::parse_str(&ode)
                        .unwrap_or(syssur_sim::fmi::ode::OdeMethod::Rk4),
                    duration_s: duration,
                    step_size_s: dt,
                    parameters: BTreeMap::new(),
                };
                match syssur_sim::fmi::run_fmu_bytes(&bytes, &cfg) {
                    Ok(res) => {
                        if let Some(dest) = out {
                            if let Err(e) = std::fs::write(&dest, res.series.to_csv()) {
                                eprintln!("Write error: {e}");
                                return ExitCode::from(2);
                            }
                            println!("Wrote {} steps to {}", res.steps, dest.display());
                        } else {
                            println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
                        }
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("FMU run failed: {e}");
                        ExitCode::from(2)
                    }
                }
            } else {
                let src = if let Some(sp) = script {
                    match std::fs::read_to_string(&sp) {
                        Ok(s) => s,
                        Err(e) => {
                            eprintln!("Failed to read Rhai script {}: {e}", sp.display());
                            return ExitCode::from(2);
                        }
                    }
                } else {
                    syssur_sim::rhai_sil::DEFAULT_EV_SIL_RHAI_SCRIPT.to_string()
                };
                let res = syssur_sim::rhai_sil::run_rhai_sil_script(graph, &src);
                if !res.success {
                    eprintln!("Rhai SIL failed: {}", res.error.unwrap_or_default());
                    return ExitCode::from(2);
                }
                if let Some(dest) = out {
                    if let Err(e) = std::fs::write(&dest, res.series.to_csv()) {
                        eprintln!("Write error: {e}");
                        return ExitCode::from(2);
                    }
                    println!("Wrote SIL time series to {}", dest.display());
                } else {
                    println!("{}", serde_json::to_string_pretty(&res).unwrap_or_default());
                }
                ExitCode::SUCCESS
            }
        }
        SimSubcommand::TradeStudy { study, format } => {
            let rep =
                syssur_sim::study::run_trade_study(graph, study.as_deref(), &[], &BTreeMap::new());
            match format.to_ascii_lowercase().as_str() {
                "json" => println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default()),
                "markdown" | "md" => println!("{}", rep.to_markdown()),
                "csv" => println!("{}", rep.to_csv()),
                _ => println!("{}", rep.to_markdown()),
            }
            ExitCode::SUCCESS
        }
        SimSubcommand::MonteCarlo {
            samples,
            seed,
            lhs,
            format,
        } => {
            let mut cfg = syssur_sim::study::default_monte_carlo_from_graph(graph);
            cfg.samples = samples;
            cfg.seed = seed;
            cfg.latin_hypercube = lhs;
            match syssur_sim::study::run_monte_carlo(&cfg) {
                Ok(rep) => {
                    match format.to_ascii_lowercase().as_str() {
                        "json" => {
                            println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default())
                        }
                        "csv" => println!("{}", rep.to_csv()),
                        _ => println!("{}", rep.to_markdown()),
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("Monte-Carlo failed: {e}");
                    ExitCode::from(2)
                }
            }
        }
        SimSubcommand::Solver {
            backend,
            script,
            endpoint,
        } => {
            let Some(bk) = syssur_sim::solvers::SolverBackend::parse_str(&backend) else {
                eprintln!("Unknown solver backend '{backend}'");
                return ExitCode::from(2);
            };
            let resp = syssur_sim::solvers::evaluate_external_solver(
                &syssur_sim::solvers::SolverRequest {
                    backend: bk,
                    script_or_expression: script,
                    inputs: BTreeMap::new(),
                    endpoint_url: endpoint,
                    timeout_ms: 15_000,
                },
            );
            println!(
                "{}",
                serde_json::to_string_pretty(&resp).unwrap_or_default()
            );
            if resp.success {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
    }
}
