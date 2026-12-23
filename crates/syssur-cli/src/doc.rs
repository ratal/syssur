//! CLI `syssur doc` subcommands (`generate`, `presets`, `init-spec`).

use clap::{Args, Subcommand, ValueEnum};
use serde_json::json;
use std::path::PathBuf;
use std::process::ExitCode;
use syssur_docgen::{
    generate_document, DocLocale, DocOutputFormat, DocPreset, DocumentSpec, GenerateAssets,
    SectionKind,
};
use syssur_model::DefinitionGraph;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum CliDocFormat {
    #[default]
    Docx,
    Pdf,
    Html,
    Md,
}

impl From<CliDocFormat> for DocOutputFormat {
    fn from(value: CliDocFormat) -> Self {
        match value {
            CliDocFormat::Docx => Self::Docx,
            CliDocFormat::Pdf => Self::Pdf,
            CliDocFormat::Html => Self::Html,
            CliDocFormat::Md => Self::Markdown,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum CliDocPreset {
    #[default]
    Sdd,
    Srs,
    Icd,
    Vv,
    Safety,
    Cyber,
    Full,
}

impl From<CliDocPreset> for DocPreset {
    fn from(value: CliDocPreset) -> Self {
        match value {
            CliDocPreset::Sdd => Self::Sdd,
            CliDocPreset::Srs => Self::Srs,
            CliDocPreset::Icd => Self::Icd,
            CliDocPreset::Vv => Self::VerificationReport,
            CliDocPreset::Safety => Self::SafetyCaseIso26262,
            CliDocPreset::Cyber => Self::CyberTaraIso21434,
            CliDocPreset::Full => Self::FullModelBook,
        }
    }
}

#[derive(Args, Clone, Debug)]
pub struct DocCommandArgs {
    #[command(subcommand)]
    pub action: DocSubcommand,
}

#[derive(Subcommand, Clone, Debug)]
pub enum DocSubcommand {
    /// Generate a Word (.docx), PDF (.pdf), HTML (.html), or Markdown (.md) engineering report
    Generate {
        /// Output file path (extension auto-detects format when --format is omitted)
        #[arg(long, short = 'o')]
        out: PathBuf,

        /// Output format (docx, pdf, html, md)
        #[arg(long, value_enum)]
        format: Option<CliDocFormat>,

        /// Built-in engineering document preset
        #[arg(long, value_enum, default_value_t = CliDocPreset::Sdd)]
        preset: CliDocPreset,

        /// Optional declarative .syssur-doc.json specification file
        #[arg(long)]
        spec: Option<PathBuf>,

        /// Optional corporate Word .docx template file (inherits styles/headers/footers/cover)
        #[arg(long)]
        template: Option<PathBuf>,

        /// Optional PNG logo for the cover page
        #[arg(long)]
        logo: Option<PathBuf>,

        /// Document title override
        #[arg(long)]
        title: Option<String>,

        /// Document reference ID override (e.g. SDD-EV-001)
        #[arg(long)]
        doc_id: Option<String>,

        /// Document version override (e.g. 1.2)
        #[arg(long)]
        version: Option<String>,

        /// Document author override
        #[arg(long)]
        author: Option<String>,

        /// Document locale (en-US, fr, de, es, it, pt-BR, ja, ko, zh-CN)
        #[arg(long)]
        locale: Option<String>,

        /// Restrict scope to specific package name(s) (repeatable)
        #[arg(long = "package")]
        packages: Vec<String>,

        /// Print JSON summary to stdout
        #[arg(long)]
        json: bool,
    },

    /// List available engineering document presets and composable section IDs
    Presets {
        /// Output as JSON
        #[arg(long)]
        json: bool,
    },

    /// Create a starter .syssur-doc.json specification file ready to customize and version in Git
    InitSpec {
        /// Preset to initialize from
        #[arg(long, value_enum, default_value_t = CliDocPreset::Sdd)]
        preset: CliDocPreset,

        /// Locale code (en-US, fr, de, es, it, pt-BR, ja, ko, zh-CN)
        #[arg(long, default_value = "en-US")]
        locale: String,

        /// Project name
        #[arg(long, default_value = "SysML v2 Project")]
        project: String,

        /// Output .syssur-doc.json path (stdout if omitted)
        #[arg(long, short = 'o')]
        out: Option<PathBuf>,
    },
}

pub fn run_doc_standalone(args: &DocCommandArgs) -> Option<Result<ExitCode, String>> {
    match &args.action {
        DocSubcommand::Presets { json: as_json } => {
            if *as_json {
                let presets: Vec<_> = DocPreset::ALL
                    .iter()
                    .map(|p| {
                        json!({
                            "id": p.id(),
                            "name": p.display_name(DocLocale::EnUs),
                        })
                    })
                    .collect();
                let sections: Vec<_> = SectionKind::ALL
                    .iter()
                    .map(|s| {
                        json!({
                            "id": s.default_id(),
                            "title": s.default_title(DocLocale::EnUs),
                        })
                    })
                    .collect();
                let output = match serde_json::to_string_pretty(&json!({
                    "presets": presets,
                    "sections": sections,
                    "locales": DocLocale::ALL.iter().map(|l| l.code()).collect::<Vec<_>>(),
                })) {
                    Ok(output) => output,
                    Err(e) => {
                        return Some(Err(format!("Failed to serialize DocGen presets: {e}")));
                    }
                };
                println!("{output}");
            } else {
                println!("Available Syssur DocGen presets:");
                for p in DocPreset::ALL {
                    println!("  {:8}  {}", p.id(), p.display_name(DocLocale::EnUs));
                }
                println!("\nComposable section IDs (for .syssur-doc.json & corporate {{{{section:<id>}}}}):");
                for s in SectionKind::ALL {
                    println!(
                        "  {:14}  {}",
                        s.default_id(),
                        s.default_title(DocLocale::EnUs)
                    );
                }
            }
            Some(Ok(ExitCode::SUCCESS))
        }
        DocSubcommand::InitSpec {
            preset,
            locale,
            project,
            out,
        } => {
            let loc = DocLocale::from_code(locale);
            let spec = DocumentSpec::from_preset((*preset).into(), project, loc);
            let res = spec.to_json_pretty().and_then(|txt| {
                if let Some(ref p) = out {
                    if let Some(parent) = p.parent().filter(|d| !d.as_os_str().is_empty()) {
                        std::fs::create_dir_all(parent).map_err(|e| {
                            format!("Failed to create dir {}: {e}", parent.display())
                        })?;
                    }
                    std::fs::write(p, &txt)
                        .map_err(|e| format!("Failed to write {}: {e}", p.display()))?;
                    println!("Wrote starter document spec to {}", p.display());
                } else {
                    println!("{txt}");
                }
                Ok(ExitCode::SUCCESS)
            });
            Some(res)
        }
        DocSubcommand::Generate { .. } => None,
    }
}

pub fn run_doc_generate(
    graph: &DefinitionGraph,
    project_name: &str,
    args: &DocCommandArgs,
) -> Result<ExitCode, String> {
    let DocSubcommand::Generate {
        out,
        format,
        preset,
        spec: spec_path,
        template,
        logo,
        title,
        doc_id,
        version,
        author,
        locale,
        packages,
        json: as_json,
    } = &args.action
    else {
        return Ok(ExitCode::SUCCESS);
    };

    let doc_format: DocOutputFormat = if let Some(f) = format {
        (*f).into()
    } else {
        out.extension()
            .and_then(|e| e.to_str())
            .and_then(DocOutputFormat::from_str_loose)
            .unwrap_or(DocOutputFormat::Docx)
    };

    let mut spec = if let Some(ref sp) = spec_path {
        let raw = std::fs::read_to_string(sp)
            .map_err(|e| format!("Failed to read spec {}: {e}", sp.display()))?;
        DocumentSpec::from_json(&raw)?
    } else {
        let loc = locale
            .as_deref()
            .map(DocLocale::from_code)
            .unwrap_or(DocLocale::EnUs);
        DocumentSpec::from_preset((*preset).into(), project_name, loc)
    };

    if let Some(ref t) = title {
        spec.title = t.clone();
    }
    if let Some(ref id) = doc_id {
        spec.doc_id = id.clone();
    }
    if let Some(ref v) = version {
        spec.version = v.clone();
    }
    if let Some(ref a) = author {
        spec.author = a.clone();
    }
    if let Some(ref l) = locale {
        spec.locale = DocLocale::from_code(l);
    }
    if !packages.is_empty() {
        spec.scope.packages = packages.clone();
    }

    let tpl_path = template
        .clone()
        .or_else(|| spec.docx_template_path.as_ref().map(PathBuf::from));
    let docx_template = match tpl_path {
        Some(ref p) => Some(
            std::fs::read(p)
                .map_err(|e| format!("Failed to read .docx template {}: {e}", p.display()))?,
        ),
        None => None,
    };

    let logo_path = logo
        .clone()
        .or_else(|| spec.theme.logo_path.as_ref().map(PathBuf::from));
    let logo_png = match logo_path {
        Some(ref p) => Some(
            std::fs::read(p).map_err(|e| format!("Failed to read logo {}: {e}", p.display()))?,
        ),
        None => None,
    };

    let assets = GenerateAssets {
        logo_png,
        docx_template,
        cjk_font_bytes: None,
    };

    let generated =
        generate_document(graph, &spec, doc_format, &assets).map_err(|e| e.to_string())?;

    if let Some(parent) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create output dir {}: {e}", parent.display()))?;
    }
    std::fs::write(out, &generated.bytes)
        .map_err(|e| format!("Failed to write {}: {e}", out.display()))?;

    if *as_json {
        let output = serde_json::to_string_pretty(&json!({
            "output": out.display().to_string(),
            "format": generated.format.extension(),
            "bytes": generated.bytes.len(),
            "outline": generated.outline,
        }))
        .map_err(|e| format!("Failed to serialize DocGen output: {e}"))?;
        println!("{output}");
    } else {
        println!(
            "Generated {} ({} bytes, {} section(s), {} table(s), {} vector figure(s))",
            out.display(),
            generated.bytes.len(),
            generated.outline.sections.len(),
            generated.outline.total_tables,
            generated.outline.total_figures
        );
    }
    Ok(ExitCode::SUCCESS)
}
