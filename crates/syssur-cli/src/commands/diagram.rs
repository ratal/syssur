use crate::*;

pub(crate) fn write_text_out(out: Option<&PathBuf>, content: &str) -> Result<(), String> {
    if let Some(dest) = out {
        std::fs::write(dest, content).map_err(|e| format!("Write error: {e}"))?;
        println!("Exported {}", dest.display());
    } else {
        println!("{content}");
    }
    Ok(())
}

pub(crate) fn sanitize_diagram_stem(title: &str) -> String {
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

pub(crate) fn diagram_extension(format: ExportFormat) -> &'static str {
    match format {
        ExportFormat::Svg => "svg",
        ExportFormat::Png => "png",
        ExportFormat::Plantuml => "puml",
        ExportFormat::Mermaid => "mmd",
        _ => "txt",
    }
}

pub(crate) fn render_diagram_payload(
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

pub(crate) struct ExportDiagramCliArgs<'a> {
    pub(crate) format: ExportFormat,
    pub(crate) out: Option<&'a PathBuf>,
    pub(crate) view: Option<&'a str>,
    pub(crate) all_views: bool,
    pub(crate) theme: ExportTheme,
    pub(crate) scale: f32,
    pub(crate) direction_override: Option<LayoutDirection>,
}

pub(crate) fn export_diagram_cli(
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
