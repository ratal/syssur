use crate::*;

#[derive(Parser)]
#[command(
    name = "syssur",
    version = syssur_model::version::APP_VERSION,
    long_version = syssur_model::version::LONG_VERSION,
    about = "Headless SysML v2 CI/CD checker, Rhai Code Mode runner, and MCP server"
)]
pub(crate) struct Cli {
    #[command(flatten)]
    pub(crate) ws: WorkspaceCliArgs,

    #[command(subcommand)]
    pub(crate) cmd: Command,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum ReportFormat {
    Human,
    Json,
    Sarif,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum SimpleFormat {
    Human,
    Json,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum ExportFormat {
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
pub(crate) enum CliArxmlPlatform {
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
pub(crate) enum CliArxmlVersion {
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
pub(crate) enum CliTheme {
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
pub(crate) enum CliDirection {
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
pub(crate) enum CliForgeKind {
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
pub(crate) enum Command {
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
pub(crate) enum MbpleSubcommand {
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
pub(crate) enum SuspectSubcommand {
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
pub(crate) enum ReqSubcommand {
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
pub(crate) enum MbpleListFormat {
    Human,
    Json,
    Csv,
    Markdown,
}

#[derive(Subcommand, Debug)]
pub(crate) enum CyberSubcommand {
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
pub(crate) enum TaraFormat {
    Human,
    Json,
    Csv,
    Markdown,
}

#[derive(Copy, Clone, Debug, clap::ValueEnum)]
pub(crate) enum AttackFormat {
    Human,
    Json,
    Mermaid,
    Svg,
}

#[derive(Copy, Clone, Debug, clap::ValueEnum)]
pub(crate) enum ComplianceFormat {
    Human,
    Json,
    Markdown,
}

#[derive(Subcommand, Debug)]
pub(crate) enum SafetySubcommand {
    /// Derive FMEA / FMECA grid from instances, actions, and @FailureMode metadata
    Fmea {
        #[arg(long, value_enum, default_value_t = FmeaFormat::Human)]
        format: FmeaFormat,
    },
    /// Derive Fault Tree Analysis (FTA), Minimal Cut Sets, and PMHF metrics
    Fta {
        #[arg(long, value_enum, default_value_t = FtaFormat::Human)]
        format: FtaFormat,
        #[arg(long, default_value_t = syssur_analysis::safety_analysis::DEFAULT_MISSION_HOURS)]
        mission_hours: f64,
        #[arg(long)]
        top_event: Option<String>,
    },
}

#[derive(Copy, Clone, Debug, clap::ValueEnum)]
pub(crate) enum FmeaFormat {
    Human,
    Json,
    Csv,
    Markdown,
}

#[derive(Copy, Clone, Debug, clap::ValueEnum)]
pub(crate) enum FtaFormat {
    Human,
    Json,
    Mermaid,
    Svg,
    #[value(name = "openpsa")]
    OpenPsa,
}

#[derive(Subcommand)]
pub(crate) enum SimSubcommand {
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
