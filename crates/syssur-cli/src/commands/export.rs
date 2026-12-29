use crate::cli_args::{CliArxmlPlatform, CliArxmlVersion, CliDirection, CliTheme, ExportFormat};
use crate::commands::diagram::{export_diagram_cli, write_text_out, ExportDiagramCliArgs};
use crate::commands::{CommandError, CommandOutcome, CommandResult};
use std::collections::BTreeMap;
use std::path::PathBuf;
use syssur_cli::analysis::policy_filtered_graph;
use syssur_cli::policy::{file_read_visibility, LocalPolicy};
use syssur_cli::workspace::WorkspaceSession;
use syssur_lang::interchange::{
    export_compact_json, export_full_json, export_json_ld, export_kpar, export_rdf_turtle,
    export_xmi,
};

pub(crate) struct ExportOptions {
    pub(crate) format_pos: Option<ExportFormat>,
    pub(crate) format: ExportFormat,
    pub(crate) out: Option<PathBuf>,
    pub(crate) name: String,
    pub(crate) view: Option<String>,
    pub(crate) all_views: bool,
    pub(crate) theme: CliTheme,
    pub(crate) scale: f32,
    pub(crate) direction: Option<CliDirection>,
    pub(crate) platform: CliArxmlPlatform,
    pub(crate) autosar_version: CliArxmlVersion,
    pub(crate) split_by_ecu: bool,
}

pub(crate) fn run(
    session: &WorkspaceSession,
    policy: &LocalPolicy,
    options: ExportOptions,
) -> CommandResult {
    let ExportOptions {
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
    } = options;
    run_export(ExportRequest {
        session,
        policy,
        format: format_pos.unwrap_or(format),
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
    })
    .map(|()| CommandOutcome::SUCCESS)
    .map_err(|error| CommandError::new("Export failed", error))
}

struct ExportRequest<'a> {
    session: &'a WorkspaceSession,
    policy: &'a LocalPolicy,
    format: ExportFormat,
    out: Option<PathBuf>,
    name: String,
    view: Option<String>,
    all_views: bool,
    theme: CliTheme,
    scale: f32,
    direction: Option<CliDirection>,
    platform: CliArxmlPlatform,
    autosar_version: CliArxmlVersion,
    split_by_ecu: bool,
}

fn run_export(request: ExportRequest<'_>) -> Result<(), String> {
    let ExportRequest {
        session,
        policy,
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
    } = request;
    match format {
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
                .filter(|(file, _)| file_read_visibility(policy, &session.graph, file).is_ok())
                .map(|(name, source)| (name.clone(), source.clone()))
                .collect();
            export_interchange(
                format,
                &readable,
                &session.external_libraries,
                out.as_ref(),
                &name,
            )
        }
        ExportFormat::Svg | ExportFormat::Png | ExportFormat::Plantuml | ExportFormat::Mermaid => {
            let filtered = policy_filtered_graph(
                &session.files,
                &session.external_libraries,
                &session.graph,
                policy,
            );
            export_diagram_cli(
                filtered.as_ref(),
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
            let filtered = policy_filtered_graph(
                &session.files,
                &session.external_libraries,
                &session.graph,
                policy,
            );
            let options = syssur_autosar::ArxmlExportOptions {
                platform: platform.into(),
                version: autosar_version.into(),
                split_by_ecu,
                root_package_name: name,
            };
            let result = syssur_autosar::export_arxml(filtered.as_ref(), &options)
                .map_err(|e| e.to_string())?;
            export_arxml(result, out, split_by_ecu)
        }
        ExportFormat::Docx | ExportFormat::Pdf | ExportFormat::Html | ExportFormat::Md => {
            let filtered = policy_filtered_graph(
                &session.files,
                &session.external_libraries,
                &session.graph,
                policy,
            );
            export_document(filtered.as_ref(), format, out.as_ref(), &name)
        }
    }
}

fn export_interchange(
    format: ExportFormat,
    files: &BTreeMap<String, String>,
    external_libraries: &BTreeMap<String, String>,
    out: Option<&PathBuf>,
    name: &str,
) -> Result<(), String> {
    match format {
        ExportFormat::Kpar => {
            let destination =
                out.ok_or_else(|| "--out <PATH> is required for --format kpar".to_string())?;
            if destination
                .extension()
                .and_then(|extension| extension.to_str())
                .is_none_or(|extension| !extension.eq_ignore_ascii_case("kpar"))
            {
                return Err("KPAR output path must end in .kpar".to_string());
            }
            let bytes = export_kpar(name, files, external_libraries)?;
            std::fs::write(destination, bytes).map_err(|error| format!("Write error: {error}"))?;
            println!("Exported {}", destination.display());
            Ok(())
        }
        ExportFormat::CompactJson => {
            write_text_out(out, &export_compact_json(files, external_libraries)?)
        }
        ExportFormat::FullJson => {
            write_text_out(out, &export_full_json(files, external_libraries)?)
        }
        ExportFormat::Xmi => write_text_out(out, &export_xmi(files, external_libraries)?),
        ExportFormat::RdfTurtle => {
            write_text_out(out, &export_rdf_turtle(files, external_libraries)?)
        }
        ExportFormat::JsonLd => write_text_out(out, &export_json_ld(files, external_libraries)?),
        ExportFormat::Sysml => {
            let mut bundled = String::new();
            for (file, source) in files {
                bundled.push_str(&format!("// === {file} ===\n{source}\n"));
            }
            write_text_out(out, &bundled)
        }
        _ => unreachable!(),
    }
}

fn export_arxml(
    result: syssur_autosar::ArxmlExportResult,
    out: Option<PathBuf>,
    split_by_ecu: bool,
) -> Result<(), String> {
    for warning in &result.report.warnings {
        eprintln!("Warning: {warning}");
    }
    if split_by_ecu {
        let output_dir =
            out.ok_or_else(|| "--out <DIR> is required when using --split-by-ecu".to_string())?;
        std::fs::create_dir_all(&output_dir)
            .map_err(|error| format!("Create directory error: {error}"))?;
        for file in &result.files {
            let destination = output_dir.join(&file.filename);
            std::fs::write(&destination, &file.content)
                .map_err(|error| format!("Write {} failed: {error}", destination.display()))?;
        }
        println!(
            "Exported {} ARXML file(s) ({}, {}) to {} [ECUs: {}, SWCs: {}, Interfaces: {}, Ports: {}, Connectors: {}, Runnables: {}]",
            result.files.len(),
            result.report.platform.label(),
            result.report.version.label(),
            output_dir.display(),
            result.report.ecu_count,
            result.report.swc_count,
            result.report.interface_count,
            result.report.port_count,
            result.report.connector_count,
            result.report.runnable_count,
        );
        return Ok(());
    }
    let content = result
        .files
        .first()
        .map(|file| file.content.as_str())
        .ok_or_else(|| "ARXML export produced no output file".to_string())?;
    write_text_out(out.as_ref(), content)
}

fn export_document(
    graph: &syssur_model::DefinitionGraph,
    format: ExportFormat,
    out: Option<&PathBuf>,
    name: &str,
) -> Result<(), String> {
    let document_format = match format {
        ExportFormat::Docx => syssur_docgen::DocOutputFormat::Docx,
        ExportFormat::Pdf => syssur_docgen::DocOutputFormat::Pdf,
        ExportFormat::Html => syssur_docgen::DocOutputFormat::Html,
        _ => syssur_docgen::DocOutputFormat::Markdown,
    };
    let spec = syssur_docgen::DocumentSpec::from_preset(
        syssur_docgen::DocPreset::Sdd,
        name,
        syssur_docgen::DocLocale::EnUs,
    );
    let generated = syssur_docgen::generate_document(
        graph,
        &spec,
        document_format,
        &syssur_docgen::GenerateAssets::default(),
    )
    .map_err(|error| error.to_string())?;
    if let Some(destination) = out {
        std::fs::write(destination, &generated.bytes)
            .map_err(|error| format!("Write error: {error}"))?;
        println!(
            "Exported {} ({} bytes)",
            destination.display(),
            generated.bytes.len()
        );
        Ok(())
    } else if matches!(
        document_format,
        syssur_docgen::DocOutputFormat::Html | syssur_docgen::DocOutputFormat::Markdown
    ) {
        println!("{}", String::from_utf8_lossy(&generated.bytes));
        Ok(())
    } else {
        Err("--out <FILE> is required for binary docx/pdf export".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kpar_export_requires_kpar_output_suffix() {
        let files = BTreeMap::from([("model.sysml".to_string(), "package Demo {}".to_string())]);
        let destination = PathBuf::from("model.zip");
        let error = export_interchange(
            ExportFormat::Kpar,
            &files,
            &BTreeMap::new(),
            Some(&destination),
            "demo",
        )
        .expect_err("non-KPAR output suffix must fail");
        assert!(error.contains(".kpar"), "got: {error}");
    }
}
