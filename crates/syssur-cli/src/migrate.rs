use clap::{Args, ValueEnum};
use serde_json::json;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;
use syssur_migrate::{
    migrate_bytes_with_notation, plan_workspace_merge, CollisionStrategy, ImportMode,
    MigrateOptions, SourceDialect,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum CliMigrateMode {
    #[default]
    New,
    Extend,
}

impl From<CliMigrateMode> for ImportMode {
    fn from(value: CliMigrateMode) -> Self {
        match value {
            CliMigrateMode::New => Self::NewWorkspace,
            CliMigrateMode::Extend => Self::ExtendWorkspace,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum CliCollisionStrategy {
    #[default]
    Rename,
    Merge,
    Skip,
}

impl From<CliCollisionStrategy> for CollisionStrategy {
    fn from(value: CliCollisionStrategy) -> Self {
        match value {
            CliCollisionStrategy::Rename => Self::Rename,
            CliCollisionStrategy::Merge => Self::Merge,
            CliCollisionStrategy::Skip => Self::Skip,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum CliSourceDialect {
    #[default]
    Auto,
    OmgXmi,
    Papyrus,
    Cameo,
    Ea,
}

impl From<CliSourceDialect> for SourceDialect {
    fn from(value: CliSourceDialect) -> Self {
        match value {
            CliSourceDialect::Auto => Self::Auto,
            CliSourceDialect::OmgXmi => Self::OmgXmi,
            CliSourceDialect::Papyrus => Self::Papyrus,
            CliSourceDialect::Cameo => Self::Cameo,
            CliSourceDialect::Ea => Self::EnterpriseArchitect,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum CliMigrateFormat {
    #[default]
    Human,
    Json,
}

#[derive(Args, Clone, Debug)]
pub struct MigrateCommandArgs {
    /// Input SysML v1 file (.xmi, .uml, .mdzip, .xml, .zip)
    pub input: PathBuf,

    /// Optional Eclipse Papyrus .notation file (auto-detected alongside .uml when omitted)
    #[arg(long)]
    pub notation: Option<PathBuf>,

    /// Output workspace directory for generated .sysml files
    #[arg(long, short = 'o')]
    pub out: Option<PathBuf>,

    /// Workspace mode: create a new workspace or extend an existing directory
    #[arg(long, value_enum, default_value_t = CliMigrateMode::New)]
    pub mode: CliMigrateMode,

    /// Collision resolution strategy when --mode extend encounters existing files/packages
    #[arg(long, value_enum, default_value_t = CliCollisionStrategy::Rename)]
    pub collision: CliCollisionStrategy,

    /// Source authoring dialect (auto-detected by default)
    #[arg(long, value_enum, default_value_t = CliSourceDialect::Auto)]
    pub dialect: CliSourceDialect,

    /// Emit all migrated packages into a single .sysml file
    #[arg(long)]
    pub single_file: bool,

    /// Include opt-in @MigrationSource(xmiId=...) annotations on migrated elements
    #[arg(long)]
    pub trace_ids: bool,

    /// Require complete migration with only mapped/skipped normative or structural rules
    #[arg(long)]
    pub strict: bool,

    /// Skip post-migration validation against the bundled OMG 2026-10 stdlib
    #[arg(long)]
    pub no_validate: bool,

    /// Do not skip standard UML/SysML libraries and tool customization profiles
    #[arg(long)]
    pub include_tool_profiles: bool,

    /// Skip generating SysML v2 view blocks (views.sysml) from v1 diagrams
    #[arg(long)]
    pub no_diagrams: bool,

    /// Omit @DiagramLayout absolute coordinates from migrated views (use auto-layout)
    #[arg(long)]
    pub no_layouts: bool,

    /// Optional path to write the Migration Report (.json or .md)
    #[arg(long)]
    pub report: Option<PathBuf>,

    /// Stdout report format
    #[arg(long, value_enum, default_value_t = CliMigrateFormat::Human)]
    pub format: CliMigrateFormat,
}

fn read_existing_sysml(dir: &std::path::Path) -> Result<BTreeMap<String, String>, String> {
    let mut existing = BTreeMap::new();
    let entries = std::fs::read_dir(dir)
        .map_err(|e| format!("Failed to read output directory {}: {e}", dir.display()))?;
    for ent in entries {
        let ent =
            ent.map_err(|e| format!("Failed to read output entry in {}: {e}", dir.display()))?;
        let path = ent.path();
        if path.is_file()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("sysml") || e.eq_ignore_ascii_case("kerml"))
        {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or_else(|| format!("Output path {} is not valid UTF-8", path.display()))?;
            let body = std::fs::read_to_string(&path)
                .map_err(|e| format!("Failed to read existing {}: {e}", path.display()))?;
            existing.insert(name.to_string(), body);
        }
    }
    Ok(existing)
}

pub fn run_migrate_command(args: &MigrateCommandArgs) -> Result<ExitCode, String> {
    let bytes = std::fs::read(&args.input)
        .map_err(|e| format!("Failed to read input {}: {e}", args.input.display()))?;
    let filename = args
        .input
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("model.xmi");

    let notation_xml = if let Some(ref np) = args.notation {
        Some(
            std::fs::read_to_string(np)
                .map_err(|e| format!("Failed to read notation file {}: {e}", np.display()))?,
        )
    } else if args
        .input
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("uml"))
    {
        let sibling = args.input.with_extension("notation");
        if sibling.is_file() {
            Some(std::fs::read_to_string(&sibling).map_err(|e| {
                format!(
                    "Failed to read discovered notation file {}: {e}",
                    sibling.display()
                )
            })?)
        } else {
            None
        }
    } else {
        None
    };

    let opts = MigrateOptions {
        dialect: args.dialect.into(),
        single_file: args.single_file,
        trace_ids: args.trace_ids,
        strict: false, // retain the preview report; gate all persistence below
        skip_tool_profiles: !args.include_tool_profiles,
        validate: !args.no_validate,
        include_diagrams: !args.no_diagrams,
        include_layouts: !args.no_layouts,
        root_package_override: None,
    };

    let result = migrate_bytes_with_notation(filename, &bytes, notation_xml.as_deref(), &opts)
        .map_err(|e| e.to_string())?;

    let strict_accepted = result.report.is_strict_acceptable();
    let mut files_to_write = result.files.clone();
    let mut merge_plan = None;

    // Preview and report the completed migration first. Strict rejection must not
    // create an output directory or persist generated files or a report.
    if let Some(out_dir) = args
        .out
        .as_ref()
        .filter(|_| !args.strict || strict_accepted)
    {
        std::fs::create_dir_all(out_dir).map_err(|e| {
            format!(
                "Failed to create output directory {}: {e}",
                out_dir.display()
            )
        })?;
        if args.mode == CliMigrateMode::Extend {
            let existing = read_existing_sysml(out_dir)?;
            let plan = plan_workspace_merge(&existing, &result.files, args.collision.into());
            files_to_write = plan.files_to_write.clone();
            merge_plan = Some(plan);
        }
        for (fname, content) in &files_to_write {
            let dest = out_dir.join(fname);
            std::fs::write(&dest, content)
                .map_err(|e| format!("Failed to write {}: {e}", dest.display()))?;
        }
    }

    if let Some(rep_path) = args
        .report
        .as_ref()
        .filter(|_| !args.strict || strict_accepted)
    {
        let as_md = rep_path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"));
        let rep_body = if as_md {
            result.report.to_markdown()
        } else {
            result
                .report
                .to_json_pretty()
                .map_err(|e| format!("Failed to serialize report: {e}"))?
        };
        if let Some(parent) = rep_path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent).map_err(|e| {
                format!(
                    "Failed to create report directory {}: {e}",
                    parent.display()
                )
            })?;
        }
        std::fs::write(rep_path, rep_body)
            .map_err(|e| format!("Failed to write report {}: {e}", rep_path.display()))?;
    }

    match args.format {
        CliMigrateFormat::Json => {
            let output = serde_json::to_string_pretty(&json!({
                "detected_dialect": result.detected_dialect.as_str(),
                "files": files_to_write,
                "merge_plan": merge_plan,
                "report": result.report,
                "strict": {
                    "requested": args.strict,
                    "accepted": strict_accepted,
                },
            }))
            .map_err(|e| format!("Failed to serialize migration output: {e}"))?;
            println!("{output}");
        }
        CliMigrateFormat::Human => {
            let s = &result.report.summary;
            let status = if args.strict && !strict_accepted {
                "Strict migration rejected"
            } else {
                "Migrated"
            };
            println!(
                "{status} `{filename}` (dialect={}, files={}): {} mapped, {} approximated, {} unmapped, {} skipped; validation: {} error(s), {} warning(s)",
                result.detected_dialect.as_str(),
                files_to_write.len(),
                s.mapped,
                s.approximated,
                s.unmapped,
                s.skipped,
                s.validation_errors,
                s.validation_warnings
            );
            if let Some(out_dir) = args
                .out
                .as_ref()
                .filter(|_| !args.strict || strict_accepted)
            {
                for fname in files_to_write.keys() {
                    println!("  wrote {}", out_dir.join(fname).display());
                }
            }
            if let Some(ref plan) = merge_plan {
                for c in &plan.collisions {
                    println!(
                        "  collision `{}` -> {} ({})",
                        c.original_file,
                        c.action,
                        c.resolved_file.as_deref().unwrap_or("skipped")
                    );
                }
            }
            if let Some(rep_path) = args
                .report
                .as_ref()
                .filter(|_| !args.strict || strict_accepted)
            {
                println!("  report {}", rep_path.display());
            }
        }
    }

    if args.strict && !strict_accepted {
        Ok(ExitCode::from(1))
    } else {
        Ok(ExitCode::SUCCESS)
    }
}
