use crate::i18n::keys::TextKey;
use crate::i18n::{tr, Locale};
use crate::ui::theme::{paint_modal_backdrop, ThemeMode, ThemePalette};
use egui::{Color32, RichText, ScrollArea, TextEdit};
use std::collections::BTreeMap;
#[cfg(target_arch = "wasm32")]
use std::sync::mpsc;
use syssur_migrate::{
    migrate_bytes_with_notation, plan_workspace_merge, CollisionStrategy, ImportMode,
    MigrateOptions, MigrationResult, MigrationVerdict, SourceDialect, WorkspaceMergePlan,
};

#[cfg(target_arch = "wasm32")]
type UploadResult = Result<(String, Vec<u8>), String>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum MigratePreviewTab {
    #[default]
    Report,
    Files,
}

pub(crate) enum MigrateUiAction {
    ApplyNewWorkspace {
        files: Vec<(String, String)>,
        project_name: String,
        summary: String,
    },
    ApplyExtendWorkspace {
        files: BTreeMap<String, String>,
        summary: String,
    },
    #[allow(dead_code)]
    Status(String),
}

pub(crate) struct MigrateModalState {
    pub(crate) open: bool,
    pub(crate) source_filename: String,
    pub(crate) source_bytes: Vec<u8>,
    pub(crate) notation_filename: String,
    pub(crate) notation_xml: Option<String>,
    pub(crate) mode: ImportMode,
    pub(crate) collision: CollisionStrategy,
    pub(crate) dialect: SourceDialect,
    pub(crate) single_file: bool,
    pub(crate) trace_ids: bool,
    pub(crate) skip_tool_profiles: bool,
    pub(crate) include_diagrams: bool,
    pub(crate) include_layouts: bool,
    pub(crate) verdict_filter: Option<MigrationVerdict>,
    pub(crate) search_query: String,
    pub(crate) preview_tab: MigratePreviewTab,
    pub(crate) selected_preview_file: Option<String>,
    pub(crate) preview: Option<MigrationResult>,
    pub(crate) merge_plan: Option<WorkspaceMergePlan>,
    pub(crate) error: Option<String>,
    #[cfg(target_arch = "wasm32")]
    upload_rx: Option<mpsc::Receiver<UploadResult>>,
    #[cfg(target_arch = "wasm32")]
    notation_upload_rx: Option<mpsc::Receiver<UploadResult>>,
}

impl Default for MigrateModalState {
    fn default() -> Self {
        Self {
            open: false,
            source_filename: String::new(),
            source_bytes: Vec::new(),
            notation_filename: String::new(),
            notation_xml: None,
            mode: ImportMode::NewWorkspace,
            collision: CollisionStrategy::Rename,
            dialect: SourceDialect::Auto,
            single_file: false,
            trace_ids: false,
            skip_tool_profiles: true,
            include_diagrams: true,
            include_layouts: true,
            verdict_filter: None,
            search_query: String::new(),
            preview_tab: MigratePreviewTab::Report,
            selected_preview_file: None,
            preview: None,
            merge_plan: None,
            error: None,
            #[cfg(target_arch = "wasm32")]
            upload_rx: None,
            #[cfg(target_arch = "wasm32")]
            notation_upload_rx: None,
        }
    }
}

impl MigrateModalState {
    pub(crate) fn recompute(&mut self, existing_files: &BTreeMap<String, String>) {
        self.error = None;
        if self.source_bytes.is_empty() {
            self.preview = None;
            self.merge_plan = None;
            return;
        }
        let opts = MigrateOptions {
            dialect: self.dialect,
            single_file: self.single_file,
            trace_ids: self.trace_ids,
            strict: false,
            skip_tool_profiles: self.skip_tool_profiles,
            validate: true,
            include_diagrams: self.include_diagrams,
            include_layouts: self.include_layouts,
            root_package_override: None,
        };
        match migrate_bytes_with_notation(
            &self.source_filename,
            &self.source_bytes,
            self.notation_xml.as_deref(),
            &opts,
        ) {
            Ok(res) => {
                if self
                    .selected_preview_file
                    .as_ref()
                    .is_none_or(|f| !res.files.contains_key(f))
                {
                    self.selected_preview_file = res.files.keys().next().cloned();
                }
                self.merge_plan = if self.mode == ImportMode::ExtendWorkspace {
                    Some(plan_workspace_merge(
                        existing_files,
                        &res.files,
                        self.collision,
                    ))
                } else {
                    None
                };
                self.preview = Some(res);
            }
            Err(err) => {
                self.preview = None;
                self.merge_plan = None;
                self.error = Some(err.to_string());
            }
        }
    }
}

pub(crate) fn show_migrate_modal(
    ctx: &egui::Context,
    state: &mut MigrateModalState,
    existing_files: &BTreeMap<String, String>,
    locale: Locale,
    theme: ThemeMode,
) -> Option<MigrateUiAction> {
    if !state.open {
        return None;
    }

    #[cfg(target_arch = "wasm32")]
    if let Some(rx) = state.upload_rx.take() {
        match rx.try_recv() {
            Ok(Ok((fname, bytes))) => {
                state.source_filename = fname;
                state.source_bytes = bytes;
                state.recompute(existing_files);
            }
            Ok(Err(err)) => {
                state.error = Some(err);
            }
            Err(mpsc::TryRecvError::Empty) => {
                state.upload_rx = Some(rx);
            }
            Err(mpsc::TryRecvError::Disconnected) => {}
        }
    }
    #[cfg(target_arch = "wasm32")]
    if let Some(rx) = state.notation_upload_rx.take() {
        match rx.try_recv() {
            Ok(Ok((fname, bytes))) => {
                state.notation_filename = fname;
                state.notation_xml = Some(String::from_utf8_lossy(&bytes).to_string());
                state.recompute(existing_files);
            }
            Ok(Err(err)) => {
                state.error = Some(err);
            }
            Err(mpsc::TryRecvError::Empty) => {
                state.notation_upload_rx = Some(rx);
            }
            Err(mpsc::TryRecvError::Disconnected) => {}
        }
    }

    paint_modal_backdrop(ctx, theme);
    let palette = ThemePalette::for_mode(theme);
    let mut open = state.open;
    let mut close_requested = false;
    let mut action: Option<MigrateUiAction> = None;
    let mut needs_recompute = false;

    egui::Window::new(tr(locale, TextKey::ImportSysmlV1))
        .open(&mut open)
        .order(egui::Order::Foreground)
        .resizable(true)
        .default_width(820.0)
        .default_height(600.0)
        .min_width(580.0)
        .show(ctx, |ui| {
            // 1. Source File Picker Row
            ui.horizontal(|ui| {
                #[cfg(not(target_arch = "wasm32"))]
                if ui.button("Choose .xmi / .uml / .mdzip / .sysml...").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("SysML v1 Models", &["xmi", "uml", "mdzip", "xml", "zip", "sysml"])
                        .add_filter("All Files", &["*"])
                        .pick_file()
                    {
                        match std::fs::read(&path) {
                            Ok(bytes) => {
                                state.source_filename = path
                                    .file_name()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("model.xmi")
                                    .to_string();
                                state.source_bytes = bytes;
                                // Auto-detect sibling Papyrus .notation file alongside .uml
                                state.notation_filename.clear();
                                state.notation_xml = None;
                                if path
                                    .extension()
                                    .and_then(|e| e.to_str())
                                    .is_some_and(|e| e.eq_ignore_ascii_case("uml"))
                                {
                                    let sibling = path.with_extension("notation");
                                    if let Ok(nxml) = std::fs::read_to_string(&sibling) {
                                        state.notation_filename = sibling
                                            .file_name()
                                            .and_then(|s| s.to_str())
                                            .unwrap_or("model.notation")
                                            .to_string();
                                        state.notation_xml = Some(nxml);
                                    }
                                }
                                needs_recompute = true;
                            }
                            Err(e) => {
                                state.error = Some(format!("Failed to read file: {e}"));
                            }
                        }
                    }
                }
                #[cfg(not(target_arch = "wasm32"))]
                if ui.button(tr(locale, TextKey::MigratePickNotation)).clicked() {
                    if let Some(npath) = rfd::FileDialog::new()
                        .add_filter("Papyrus Notation", &["notation", "xml"])
                        .add_filter("All Files", &["*"])
                        .pick_file()
                    {
                        match std::fs::read_to_string(&npath) {
                            Ok(nxml) => {
                                state.notation_filename = npath
                                    .file_name()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("model.notation")
                                    .to_string();
                                state.notation_xml = Some(nxml);
                                needs_recompute = true;
                            }
                            Err(e) => {
                                state.error = Some(format!("Failed to read notation file: {e}"));
                            }
                        }
                    }
                }
                #[cfg(target_arch = "wasm32")]
                if ui.button("Choose .xmi / .uml / .mdzip / .sysml...").clicked() {
                    let (tx, rx) = mpsc::channel();
                    state.upload_rx = Some(rx);
                    let ctx_c = ctx.clone();
                    if let Err(err) = crate::io::trigger_browser_file_upload_bytes(
                        ".xmi,.uml,.mdzip,.xml,.zip,.sysml",
                        move |res| {
                            let _ = tx.send(res);
                            ctx_c.request_repaint();
                        },
                    ) {
                        state.upload_rx = None;
                        state.error = Some(err);
                    }
                }
                #[cfg(target_arch = "wasm32")]
                if ui.button(tr(locale, TextKey::MigratePickNotation)).clicked() {
                    let (tx, rx) = mpsc::channel();
                    state.notation_upload_rx = Some(rx);
                    let ctx_c = ctx.clone();
                    if let Err(err) = crate::io::trigger_browser_file_upload_bytes(
                        ".notation,.xml",
                        move |res| {
                            let _ = tx.send(res);
                            ctx_c.request_repaint();
                        },
                    ) {
                        state.notation_upload_rx = None;
                        state.error = Some(err);
                    }
                }

                if state.source_filename.is_empty() {
                    ui.label(
                        RichText::new("No file selected (.xmi, .uml, .mdzip, .zip, .xml, .sysml — OMG XMI, Papyrus, Cameo, EA)")
                            .small()
                            .color(palette.text_muted),
                    );
                } else {
                    ui.label(RichText::new(&state.source_filename).strong());
                    if !state.notation_filename.is_empty() {
                        ui.label(
                            RichText::new(format!("+ {}", state.notation_filename))
                                .small()
                                .color(palette.accent),
                        );
                        if ui.small_button("x").clicked() {
                            state.notation_filename.clear();
                            state.notation_xml = None;
                            needs_recompute = true;
                        }
                    }
                    if let Some(ref prev) = state.preview {
                        ui.label(
                            RichText::new(format!("[{}]", prev.detected_dialect.display_name()))
                                .small()
                                .color(palette.accent),
                        );
                    }
                }
            });

            ui.separator();

            // 2. Workspace Mode & Options Bar
            ui.horizontal(|ui| {
                ui.label(RichText::new("Target:").strong());
                if ui
                    .selectable_value(
                        &mut state.mode,
                        ImportMode::NewWorkspace,
                        tr(locale, TextKey::MigrateNewWorkspace),
                    )
                    .changed()
                {
                    needs_recompute = true;
                }
                if ui
                    .selectable_value(
                        &mut state.mode,
                        ImportMode::ExtendWorkspace,
                        tr(locale, TextKey::MigrateExtendWorkspace),
                    )
                    .changed()
                {
                    needs_recompute = true;
                }

                if state.mode == ImportMode::ExtendWorkspace {
                    ui.separator();
                    ui.label("On collision:");
                    for (strat, lbl) in [
                        (CollisionStrategy::Rename, "Rename"),
                        (CollisionStrategy::Merge, "Merge"),
                        (CollisionStrategy::Skip, "Skip"),
                    ] {
                        if ui.selectable_value(&mut state.collision, strat, lbl).changed() {
                            needs_recompute = true;
                        }
                    }
                }
            });

            ui.horizontal(|ui| {
                ui.label("Dialect:");
                let d_prev = state.dialect;
                egui::ComboBox::from_id_salt("migrate_dialect_combo")
                    .selected_text(state.dialect.display_name())
                    .show_ui(ui, |ui| {
                        for d in [
                            SourceDialect::Auto,
                            SourceDialect::OmgXmi,
                            SourceDialect::Papyrus,
                            SourceDialect::Cameo,
                            SourceDialect::EnterpriseArchitect,
                        ] {
                            ui.selectable_value(&mut state.dialect, d, d.display_name());
                        }
                    });
                if state.dialect != d_prev {
                    needs_recompute = true;
                }

                if ui.checkbox(&mut state.single_file, "Single .sysml file").changed() {
                    needs_recompute = true;
                }
                if ui.checkbox(&mut state.trace_ids, "@MigrationSource IDs").changed() {
                    needs_recompute = true;
                }
                if ui.checkbox(&mut state.skip_tool_profiles, "Skip tool profiles").changed() {
                    needs_recompute = true;
                }
            });

            ui.horizontal(|ui| {
                if ui
                    .checkbox(
                        &mut state.include_diagrams,
                        tr(locale, TextKey::MigrateIncludeDiagrams),
                    )
                    .changed()
                {
                    needs_recompute = true;
                }
                ui.add_enabled_ui(state.include_diagrams, |ui| {
                    if ui
                        .checkbox(
                            &mut state.include_layouts,
                            tr(locale, TextKey::MigrateIncludeLayouts),
                        )
                        .changed()
                    {
                        needs_recompute = true;
                    }
                });
            });

            if needs_recompute {
                state.recompute(existing_files);
            }

            if let Some(ref err) = state.error {
                ui.colored_label(Color32::from_rgb(235, 95, 95), err);
            }

            if let Some(ref plan) = state.merge_plan {
                if !plan.collisions.is_empty() {
                    ui.label(
                        RichText::new(format!(
                            "⚠ {} workspace collision(s) detected — resolved using `{:?}`",
                            plan.collisions.len(),
                            state.collision
                        ))
                        .small()
                        .color(Color32::from_rgb(235, 190, 80)),
                    );
                }
            }

            ui.separator();

            // 3. Preview & Interactive Migration Report
            if let Some(ref prev) = state.preview {
                let s = &prev.report.summary;
                let apply_accepted = prev.report.is_apply_acceptable();
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut state.preview_tab, MigratePreviewTab::Report, "Migration Report");
                    ui.selectable_value(
                        &mut state.preview_tab,
                        MigratePreviewTab::Files,
                        format!("Generated Files ({})", prev.files.len()),
                    );
                    ui.separator();
                    let err_col = if s.validation_errors > 0 {
                        Color32::from_rgb(235, 95, 95)
                    } else {
                        Color32::from_rgb(100, 200, 130)
                    };
                    ui.label(RichText::new(format!("Mapped: {}", s.mapped)).small());
                    ui.label(RichText::new(format!("Approximated: {}", s.approximated)).small());
                    ui.label(RichText::new(format!("Unmapped: {}", s.unmapped)).small());
                    ui.label(RichText::new(format!("Skipped: {}", s.skipped)).small());
                    ui.label(
                        RichText::new(format!(
                            "Validation: {} err, {} warn",
                            s.validation_errors, s.validation_warnings
                        ))
                        .small()
                        .color(err_col),
                    );
                    if !apply_accepted {
                        ui.label(
                            RichText::new("Apply blocked: migration is incomplete or has validation errors")
                                .small()
                                .color(Color32::from_rgb(235, 95, 95)),
                        );
                    }
                });

                match state.preview_tab {
                    MigratePreviewTab::Report => {
                        ui.horizontal(|ui| {
                            ui.selectable_value(&mut state.verdict_filter, None, "All");
                            ui.selectable_value(
                                &mut state.verdict_filter,
                                Some(MigrationVerdict::Mapped),
                                "Mapped",
                            );
                            ui.selectable_value(
                                &mut state.verdict_filter,
                                Some(MigrationVerdict::Approximated),
                                "Approximated",
                            );
                            ui.selectable_value(
                                &mut state.verdict_filter,
                                Some(MigrationVerdict::Unmapped),
                                "Unmapped",
                            );
                            ui.selectable_value(
                                &mut state.verdict_filter,
                                Some(MigrationVerdict::Skipped),
                                "Skipped",
                            );
                            ui.add(
                                TextEdit::singleline(&mut state.search_query)
                                    .hint_text("Filter element, xmi:id, target...")
                                    .desired_width(220.0),
                            );
                        });

                        let q = state.search_query.trim().to_ascii_lowercase();
                        ScrollArea::vertical()
                            .id_salt("migrate_report_scroll")
                            .max_height(310.0)
                            .show(ui, |ui| {
                                for e in &prev.report.entries {
                                    if let Some(vf) = state.verdict_filter {
                                        if e.verdict != vf {
                                            continue;
                                        }
                                    }
                                    if !q.is_empty()
                                        && !e.source_name.to_ascii_lowercase().contains(&q)
                                        && !e.xmi_id.to_ascii_lowercase().contains(&q)
                                        && !e
                                            .v2_target
                                            .as_deref()
                                            .unwrap_or("")
                                            .to_ascii_lowercase()
                                            .contains(&q)
                                    {
                                        continue;
                                    }
                                    let badge_col = match e.verdict {
                                        MigrationVerdict::Mapped => Color32::from_rgb(100, 200, 130),
                                        MigrationVerdict::Approximated => {
                                            Color32::from_rgb(240, 190, 80)
                                        }
                                        MigrationVerdict::Unmapped => Color32::from_rgb(235, 95, 95),
                                        MigrationVerdict::Skipped => palette.text_muted,
                                    };
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            RichText::new(format!("[{}]", e.verdict.as_str()))
                                                .small()
                                                .strong()
                                                .color(badge_col),
                                        );
                                        ui.label(RichText::new(&e.source_name).strong().small());
                                        ui.label(
                                            RichText::new(format!("({})", e.source_kind))
                                                .small()
                                                .color(palette.text_muted),
                                        );
                                        if let Some(ref tgt) = e.v2_target {
                                            ui.label(RichText::new(format!("-> {tgt}")).small().code());
                                        }
                                        ui.label(
                                            RichText::new(format!("— {}", e.note))
                                                .small()
                                                .color(palette.text_muted),
                                        );
                                    });
                                }
                            });
                    }
                    MigratePreviewTab::Files => {
                        let shown_files: &BTreeMap<String, String> = if let Some(ref plan) = state.merge_plan {
                            &plan.files_to_write
                        } else {
                            &prev.files
                        };
                        ui.horizontal_wrapped(|ui| {
                            for fname in shown_files.keys() {
                                let selected = state.selected_preview_file.as_deref() == Some(fname);
                                if ui.selectable_label(selected, fname).clicked() {
                                    state.selected_preview_file = Some(fname.clone());
                                }
                            }
                        });
                        let active_text = state
                            .selected_preview_file
                            .as_ref()
                            .and_then(|f| shown_files.get(f))
                            .or_else(|| shown_files.values().next())
                            .map(String::as_str)
                            .unwrap_or("");
                        ScrollArea::vertical()
                            .id_salt("migrate_file_preview_scroll")
                            .max_height(310.0)
                            .show(ui, |ui| {
                                let mut buf = active_text.to_string();
                                ui.add(
                                    TextEdit::multiline(&mut buf)
                                        .code_editor()
                                        .desired_width(ui.available_width())
                                        .interactive(false),
                                );
                            });
                    }
                }

                ui.separator();

                // 4. Footer Actions: Export Report (JSON/MD) + Apply Import
                ui.horizontal(|ui| {
                    if ui.button(format!("{} (JSON)", tr(locale, TextKey::MigrateExportReport))).clicked() {
                        match prev.report.to_json_pretty() {
                            Ok(json_str) => {
                                #[cfg(not(target_arch = "wasm32"))]
                                if let Some(dest) = rfd::FileDialog::new()
                                    .set_file_name("migration-report.json")
                                    .add_filter("JSON", &["json"])
                                    .save_file()
                                {
                                    if let Err(e) = std::fs::write(dest, json_str) {
                                        state.error = Some(format!(
                                            "Failed to export migration JSON report: {e}"
                                        ));
                                    }
                                }
                                #[cfg(target_arch = "wasm32")]
                                if let Err(e) = crate::io::trigger_browser_download_bytes(
                                    "migration-report.json",
                                    json_str.as_bytes(),
                                ) {
                                    state.error =
                                        Some(format!("Failed to download migration JSON: {e}"));
                                }
                            }
                            Err(e) => state.error = Some(format!(
                                "Failed to serialize migration JSON report: {e}"
                            )),
                        }
                    }
                    if ui.button(format!("{} (Markdown)", tr(locale, TextKey::MigrateExportReport))).clicked() {
                        let md_str = prev.report.to_markdown();
                        #[cfg(not(target_arch = "wasm32"))]
                        if let Some(dest) = rfd::FileDialog::new()
                            .set_file_name("migration-report.md")
                            .add_filter("Markdown", &["md"])
                            .save_file()
                        {
                            if let Err(e) = std::fs::write(dest, md_str) {
                                state.error = Some(format!(
                                    "Failed to export migration Markdown report: {e}"
                                ));
                            }
                        }
                        #[cfg(target_arch = "wasm32")]
                        if let Err(e) = crate::io::trigger_browser_download_bytes(
                                "migration-report.md",
                                md_str.as_bytes(),
                            ) {
                                state.error =
                                    Some(format!("Failed to download migration report: {e}"));
                            }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let apply_enabled = !prev.files.is_empty() && prev.report.is_apply_acceptable();
                        if ui
                            .add_enabled(apply_enabled, egui::Button::new(tr(locale, TextKey::MigrateApply)))
                            .clicked()
                        {
                            let summary = format!(
                                "Migrated `{}` ({} file(s), {} mapped)",
                                state.source_filename,
                                prev.files.len(),
                                s.mapped
                            );
                            match state.mode {
                                ImportMode::NewWorkspace => {
                                    let stem = std::path::Path::new(&state.source_filename)
                                        .file_stem()
                                        .and_then(|x| x.to_str())
                                        .unwrap_or("migrated")
                                        .to_string();
                                    let files: Vec<(String, String)> = prev
                                        .files
                                        .iter()
                                        .map(|(k, v)| (k.clone(), v.clone()))
                                        .collect();
                                    action = Some(MigrateUiAction::ApplyNewWorkspace {
                                        files,
                                        project_name: stem,
                                        summary,
                                    });
                                }
                                ImportMode::ExtendWorkspace => {
                                    let write_map = state
                                        .merge_plan
                                        .as_ref()
                                        .map(|p| p.files_to_write.clone())
                                        .unwrap_or_else(|| prev.files.clone());
                                    action = Some(MigrateUiAction::ApplyExtendWorkspace {
                                        files: write_map,
                                        summary,
                                    });
                                }
                            }
                            close_requested = true;
                        }
                    });
                });
            }
        });

    state.open = open && !close_requested;
    action
}
