use super::*;

pub(super) fn handle(
    viewer: &mut CenterTabViewer<'_>,
    ui: &mut Ui,
    tab_id: usize,
    req: ToolbarExport,
) {
    if let Some(scene) = viewer.app.scene_for_tab(tab_id) {
        let stem = crate::io::safe_diagram_stem(&scene.title);
        let theme = viewer.app.modals.io.diagram_theme;
        let scale = viewer.app.modals.io.png_scale;
        viewer.app.status_line = match req {
            ToolbarExport::SaveSvg => {
                let s = syssur_export::export_svg(
                    &scene,
                    &syssur_export::SvgOptions {
                        theme,
                        ..Default::default()
                    },
                );
                crate::io::export_text_ext(&format!("{stem}.svg"), "svg", &s)
            }
            ToolbarExport::SavePng => {
                match syssur_export::export_png(
                    &scene,
                    &syssur_export::PngOptions {
                        theme,
                        scale,
                        ..Default::default()
                    },
                ) {
                    Ok(bytes) => {
                        crate::io::export_binary_file(&format!("{stem}.png"), "png", &bytes)
                    }
                    Err(err) => format!("Export PNG failed: {err}"),
                }
            }
            ToolbarExport::SavePlantUml => {
                let p = syssur_export::export_plantuml(&scene);
                crate::io::export_text_ext(&format!("{stem}.puml"), "puml", &p)
            }
            ToolbarExport::SaveMermaid => {
                let m = syssur_export::export_mermaid(&scene);
                crate::io::export_text_ext(&format!("{stem}.mmd"), "mmd", &m)
            }
            ToolbarExport::CopySvg => {
                let s = syssur_export::export_svg(
                    &scene,
                    &syssur_export::SvgOptions {
                        theme,
                        ..Default::default()
                    },
                );
                ui.ctx().copy_text(s);
                "Copied diagram SVG to clipboard".to_string()
            }
            ToolbarExport::CopyPlantUml => {
                ui.ctx().copy_text(syssur_export::export_plantuml(&scene));
                "Copied PlantUML diagram to clipboard".to_string()
            }
            ToolbarExport::CopyMermaid => {
                ui.ctx().copy_text(syssur_export::export_mermaid(&scene));
                "Copied Mermaid diagram to clipboard".to_string()
            }
        };
    }
}
