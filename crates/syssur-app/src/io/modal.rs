use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IoModalKind {
    Import,
    Export,
}

#[derive(Clone, Debug)]
pub struct IoModalState {
    pub open: bool,
    pub kind: IoModalKind,
    pub paste_filename: String,
    pub paste_content: String,
    pub replace_workspace: bool,
    pub mount_as_library: bool,
    pub diagram_theme: syssur_export::ExportTheme,
    pub png_scale: f32,
    pub arxml_platform: syssur_autosar::ArxmlPlatform,
    pub arxml_version: syssur_autosar::ArxmlVersion,
}

impl Default for IoModalState {
    fn default() -> Self {
        Self {
            open: false,
            kind: IoModalKind::Import,
            paste_filename: "imported.sysml".to_string(),
            paste_content: String::new(),
            replace_workspace: true,
            mount_as_library: false,
            diagram_theme: syssur_export::ExportTheme::Light,
            png_scale: 2.0,
            arxml_platform: syssur_autosar::ArxmlPlatform::Classic,
            arxml_version: syssur_autosar::ArxmlVersion::R23_11,
        }
    }
}

pub(crate) fn safe_diagram_stem(title: &str) -> String {
    let clean: String = title
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = clean.trim_matches('_');
    if trimmed.is_empty() {
        "diagram".to_string()
    } else {
        trimmed.to_string()
    }
}

#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveTarget {
    SingleFile {
        workspace_file: String,
        path: std::path::PathBuf,
    },
    Folder(std::path::PathBuf),
    FileMap(BTreeMap<String, std::path::PathBuf>),
}

impl SaveTarget {
    pub fn display_label(&self) -> String {
        match self {
            Self::SingleFile { path, .. } => path.display().to_string(),
            Self::Folder(dir) => dir.display().to_string(),
            Self::FileMap(map) => {
                if let Some(first) = map.values().next() {
                    if map.len() == 1 {
                        return first.display().to_string();
                    }
                    if let Some(parent) = first.parent() {
                        return format!("{} ({} files)", parent.display(), map.len());
                    }
                }
                format!("{} file(s)", map.len())
            }
        }
    }
}

pub enum IoAction {
    ImportFiles {
        files: Vec<(String, String)>,
        replace_workspace: bool,
        save_target: Option<SaveTarget>,
    },
    MountLibraries {
        files: Vec<(String, String)>,
    },
    Status(String),
}

pub struct IoModalContext<'a> {
    pub project_name: &'a str,
    pub active_file: &'a str,
    pub files: &'a BTreeMap<String, String>,
    pub external_libraries: &'a BTreeMap<String, String>,
    pub active_scene: Option<&'a syssur_export::DiagramScene>,
    pub graph: &'a syssur_model::DefinitionGraph,
    pub locale: Locale,
}

pub fn show_io_modal(
    ctx: &egui::Context,
    state: &mut IoModalState,
    io_ctx: &IoModalContext<'_>,
) -> Option<IoAction> {
    let IoModalContext {
        project_name,
        active_file,
        files,
        external_libraries,
        active_scene,
        graph,
        locale,
    } = *io_ctx;
    if !state.open {
        return None;
    }
    let mut open = state.open;
    let mut result = None;

    egui::Window::new(tr(locale, TextKey::ImportExportTitle))
        .open(&mut open)
        .order(egui::Order::Foreground)
        .resizable(true)
        .default_width(480.0)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(
                    &mut state.kind,
                    IoModalKind::Import,
                    tr(locale, TextKey::ImportAction),
                );
                ui.selectable_value(
                    &mut state.kind,
                    IoModalKind::Export,
                    tr(locale, TextKey::ExportSysml),
                );
            });
            ui.separator();

            match state.kind {
                IoModalKind::Import => {
                    ui.horizontal(|ui| {
                        ui.checkbox(
                            &mut state.mount_as_library,
                            "Mount as External Model Library",
                        );
                        if !state.mount_as_library {
                            ui.checkbox(
                                &mut state.replace_workspace,
                                "Replace current project",
                            );
                        }
                    });
                    ui.separator();
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        if ui
                            .button(
                                "Choose .sysml / .kerml / .json / .xmi / .kpar File(s)...",
                            )
                            .clicked()
                        {
                            let (picked, save_target) = pick_model_files_with_target_native();
                            if !picked.is_empty() {
                                if state.mount_as_library {
                                    result = Some(IoAction::MountLibraries { files: picked });
                                } else {
                                    result = Some(IoAction::ImportFiles {
                                        files: picked,
                                        replace_workspace: state.replace_workspace,
                                        save_target,
                                    });
                                }
                                state.open = false;
                            }
                        }
                        ui.separator();
                    }

                    ui.label(
                        RichText::new("Paste .sysml / .kerml or SysML v2 Interchange JSON:")
                            .strong(),
                    );
                    ui.horizontal(|ui| {
                        ui.label(tr(locale, TextKey::FilenameLabel));
                        ui.text_edit_singleline(&mut state.paste_filename);
                    });
                    ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                        ui.add_sized(
                            [ui.available_width(), 200.0],
                            TextEdit::multiline(&mut state.paste_content).code_editor(),
                        );
                    });
                    ui.horizontal(|ui| {
                        if ui.button(tr(locale, TextKey::ImportAction)).clicked() {
                            let name = state.paste_filename.trim();
                            let body = state.paste_content.trim();
                            if !name.is_empty() && !body.is_empty() {
                                let imported = if body.starts_with('<') {
                                    import_interchange_xmi(body)
                                } else if body.starts_with('[') || body.starts_with('{') {
                                    import_interchange_json(body)
                                } else {
                                    let final_name =
                                        if name.ends_with(".sysml") || name.ends_with(".kerml") {
                                            name.to_string()
                                        } else {
                                            format!("{name}.sysml")
                                        };
                                    Ok(vec![(final_name, state.paste_content.clone())])
                                };
                                match imported {
                                    Ok(parsed_files) => {
                                        if state.mount_as_library {
                                            result = Some(IoAction::MountLibraries {
                                                files: parsed_files,
                                            });
                                        } else {
                                            result = Some(IoAction::ImportFiles {
                                                files: parsed_files,
                                                replace_workspace: state.replace_workspace,
                                                save_target: None,
                                            });
                                        }
                                        state.open = false;
                                    }
                                    Err(err) => {
                                        result = Some(IoAction::Status(format!(
                                            "Interchange import failed: {err}"
                                        )));
                                    }
                                }
                            }
                        }
                        if ui.button(tr(locale, TextKey::Close)).clicked() {
                            state.open = false;
                        }
                    });
                }
                IoModalKind::Export => {
                    ui.label(format!("Active file: {active_file}"));
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(tr(locale, TextKey::ExportActiveFile)).clicked() {
                            if let Some(content) = files.get(active_file) {
                                result = Some(IoAction::Status(export_single_file(
                                    active_file,
                                    content,
                                )));
                            }
                        }
                        if ui.button(tr(locale, TextKey::ExportAllFiles)).clicked() {
                            result = Some(IoAction::Status(export_all_files(files)));
                        }
                    });

                    ui.separator();
                    ui.label(RichText::new(tr(locale, TextKey::Interchange)).strong());
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Export .kpar Archive").clicked() {
                            let status = match export_kpar(project_name, files, external_libraries)
                            {
                                Ok(bytes) => {
                                    export_binary_file(&format!("{project_name}.kpar"), "kpar", &bytes)
                                }
                                Err(err) => format!("Export .kpar failed: {err}"),
                            };
                            result = Some(IoAction::Status(status));
                        }
                        if ui.button("Compact JSON").clicked() {
                            let status = match export_compact_json(files, external_libraries) {
                                Ok(json) => export_text_ext(
                                    &format!("{project_name}.compact.json"),
                                    "json",
                                    &json,
                                ),
                                Err(err) => format!("Export Compact JSON failed: {err}"),
                            };
                            result = Some(IoAction::Status(status));
                        }
                        if ui.button("Full JSON").clicked() {
                            let status = match export_full_json(files, external_libraries) {
                                Ok(json) => export_text_ext(
                                    &format!("{project_name}.full.json"),
                                    "json",
                                    &json,
                                ),
                                Err(err) => format!("Export Full JSON failed: {err}"),
                            };
                            result = Some(IoAction::Status(status));
                        }
                        if ui.button("XMI 2.5.1").clicked() {
                            let status = match export_xmi(files, external_libraries) {
                                Ok(xmi) => export_text_ext(
                                    &format!("{project_name}.xmi"),
                                    "xmi",
                                    &xmi,
                                ),
                                Err(err) => format!("Export XMI failed: {err}"),
                            };
                            result = Some(IoAction::Status(status));
                        }
                        if ui.button("RDF/Turtle (.ttl)").clicked() {
                            let status = match export_rdf_turtle(files, external_libraries) {
                                Ok(ttl) => export_text_ext(
                                    &format!("{project_name}.ttl"),
                                    "ttl",
                                    &ttl,
                                ),
                                Err(err) => format!("Export RDF/Turtle failed: {err}"),
                            };
                            result = Some(IoAction::Status(status));
                        }
                        if ui.button("JSON-LD (.jsonld)").clicked() {
                            let status = match export_json_ld(files, external_libraries) {
                                Ok(ld) => export_text_ext(
                                    &format!("{project_name}.jsonld"),
                                    "jsonld",
                                    &ld,
                                ),
                                Err(err) => format!("Export JSON-LD failed: {err}"),
                            };
                            result = Some(IoAction::Status(status));
                        }
                    });

                    ui.separator();
                    ui.label(RichText::new("AUTOSAR ARXML").strong());
                    ui.horizontal(|ui| {
                        ui.label("Platform:");
                        ui.selectable_value(
                            &mut state.arxml_platform,
                            syssur_autosar::ArxmlPlatform::Classic,
                            "Classic",
                        );
                        ui.selectable_value(
                            &mut state.arxml_platform,
                            syssur_autosar::ArxmlPlatform::Adaptive,
                            "Adaptive",
                        );
                        ui.separator();
                        ui.label("Version:");
                        for ver in [
                            syssur_autosar::ArxmlVersion::R22_11,
                            syssur_autosar::ArxmlVersion::R23_11,
                            syssur_autosar::ArxmlVersion::R24_11,
                        ] {
                            ui.selectable_value(&mut state.arxml_version, ver, ver.label());
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(tr(locale, TextKey::ExportArxml)).clicked() {
                            let opts = syssur_autosar::ArxmlExportOptions {
                                platform: state.arxml_platform,
                                version: state.arxml_version,
                                split_by_ecu: false,
                                root_package_name: safe_diagram_stem(project_name),
                            };
                            let status = match syssur_autosar::export_arxml(graph, &opts) {
                                Ok(res) => {
                                    if let Some(first) = res.files.first() {
                                        let save_msg = export_text_ext(
                                            &first.filename,
                                            "arxml",
                                            &first.content,
                                        );
                                        format!(
                                            "{save_msg} ({}, {} | ECUs: {}, SWCs: {}, Ifaces: {}, Ports: {}, Conns: {})",
                                            res.report.platform.label(),
                                            res.report.version.label(),
                                            res.report.ecu_count,
                                            res.report.swc_count,
                                            res.report.interface_count,
                                            res.report.port_count,
                                            res.report.connector_count,
                                        )
                                    } else {
                                        "Export ARXML produced no output files".to_string()
                                    }
                                }
                                Err(err) => format!("Export ARXML failed: {err}"),
                            };
                            result = Some(IoAction::Status(status));
                        }
                    });

                    ui.separator();
                    ui.label(
                        RichText::new("Diagram Export (Active View)")
                            .strong(),
                    );
                    if let Some(scene) = active_scene {
                        let stem = safe_diagram_stem(&scene.title);
                        ui.horizontal(|ui| {
                            ui.label("Theme:");
                            ui.selectable_value(
                                &mut state.diagram_theme,
                                syssur_export::ExportTheme::Light,
                                "Light",
                            );
                            ui.selectable_value(
                                &mut state.diagram_theme,
                                syssur_export::ExportTheme::Dark,
                                "Dark",
                            );
                            ui.separator();
                            ui.label("PNG Scale:");
                            for sc in [1.0f32, 2.0, 3.0] {
                                ui.selectable_value(
                                    &mut state.png_scale,
                                    sc,
                                    format!("{}x", sc as u32),
                                );
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("Export SVG").clicked() {
                                let svg = syssur_export::export_svg(
                                    scene,
                                    &syssur_export::SvgOptions {
                                        theme: state.diagram_theme,
                                        ..Default::default()
                                    },
                                );
                                result = Some(IoAction::Status(export_text_ext(
                                    &format!("{stem}.svg"),
                                    "svg",
                                    &svg,
                                )));
                            }
                            if ui.button("Export PNG").clicked() {
                                let status = match syssur_export::export_png(
                                    scene,
                                    &syssur_export::PngOptions {
                                        theme: state.diagram_theme,
                                        scale: state.png_scale,
                                        ..Default::default()
                                    },
                                ) {
                                    Ok(bytes) => export_binary_file(
                                        &format!("{stem}.png"),
                                        "png",
                                        &bytes,
                                    ),
                                    Err(err) => format!("Export PNG failed: {err}"),
                                };
                                result = Some(IoAction::Status(status));
                            }
                            if ui.button("Export PlantUML (.puml)").clicked() {
                                let puml = syssur_export::export_plantuml(scene);
                                result = Some(IoAction::Status(export_text_ext(
                                    &format!("{stem}.puml"),
                                    "puml",
                                    &puml,
                                )));
                            }
                            if ui.button("Export Mermaid (.mmd)").clicked() {
                                let mmd = syssur_export::export_mermaid(scene);
                                result = Some(IoAction::Status(export_text_ext(
                                    &format!("{stem}.mmd"),
                                    "mmd",
                                    &mmd,
                                )));
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            if ui.small_button("Copy SVG").clicked() {
                                let svg = syssur_export::export_svg(
                                    scene,
                                    &syssur_export::SvgOptions {
                                        theme: state.diagram_theme,
                                        ..Default::default()
                                    },
                                );
                                ctx.copy_text(svg);
                                result = Some(IoAction::Status(
                                    "Copied diagram SVG to clipboard".to_string(),
                                ));
                            }
                            if ui.small_button("Copy PlantUML").clicked() {
                                ctx.copy_text(syssur_export::export_plantuml(scene));
                                result = Some(IoAction::Status(
                                    "Copied PlantUML diagram to clipboard".to_string(),
                                ));
                            }
                            if ui.small_button("Copy Mermaid").clicked() {
                                ctx.copy_text(syssur_export::export_mermaid(scene));
                                result = Some(IoAction::Status(
                                    "Copied Mermaid diagram to clipboard".to_string(),
                                ));
                            }
                        });
                    } else {
                        ui.label(
                            RichText::new("Focus a diagram tab to export SVG, PNG, PlantUML, or Mermaid.")
                                .weak(),
                        );
                    }

                    ui.separator();
                    if let Some(content) = files.get(active_file) {
                        ui.label(RichText::new(format!("Preview ({active_file}):")).weak());
                        let mut preview = content.clone();
                        ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                            ui.add_sized(
                                [ui.available_width(), 200.0],
                                TextEdit::multiline(&mut preview).code_editor(),
                            );
                        });
                    }
                    if ui.button(tr(locale, TextKey::Close)).clicked() {
                        state.open = false;
                    }
                }
            }
        });

    state.open &= open;
    result
}
