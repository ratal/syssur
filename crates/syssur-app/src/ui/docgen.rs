//! Interactive Document Generator Wizard modal (Word `.docx`, vector PDF, HTML, Markdown)
//! supporting declarative `.syssur-doc.json` specs, corporate `.docx` templates, PNG logos,
//! 9 locales (including Korean & Japanese), and real-time outline preview on Desktop & WASM.

use crate::i18n::keys::TextKey;
use crate::i18n::{tr, Locale};
use crate::ui::theme::{paint_modal_backdrop, ThemeMode, ThemePalette};
use egui::{Color32, RichText, ScrollArea, TextEdit};
#[cfg(target_arch = "wasm32")]
use std::sync::mpsc;
use syssur_docgen::{
    generate_document, inspect_docx_template_placeholders, preview_outline, DocLocale,
    DocOutlineSummary, DocOutputFormat, DocPreset, DocumentSpec, GenerateAssets, PageOrientation,
    PageSize, SectionKind, SectionSpec,
};
use syssur_export::ExportTheme;
use syssur_model::DefinitionGraph;

#[cfg(target_arch = "wasm32")]
type UploadResult = Result<(String, Vec<u8>), String>;

pub(crate) struct DocGenModalState {
    pub(crate) open: bool,
    pub(crate) initialized_for_project: String,
    pub(crate) spec: DocumentSpec,
    pub(crate) logo_filename: String,
    pub(crate) logo_png: Option<Vec<u8>>,
    pub(crate) template_filename: String,
    pub(crate) docx_template: Option<Vec<u8>>,
    pub(crate) detected_placeholders: Vec<String>,
    pub(crate) outline: DocOutlineSummary,
    pub(crate) outline_dirty: bool,
    pub(crate) status_msg: Option<String>,
    pub(crate) error_msg: Option<String>,
    #[cfg(target_arch = "wasm32")]
    spec_upload_rx: Option<mpsc::Receiver<UploadResult>>,
    #[cfg(target_arch = "wasm32")]
    logo_upload_rx: Option<mpsc::Receiver<UploadResult>>,
    #[cfg(target_arch = "wasm32")]
    template_upload_rx: Option<mpsc::Receiver<UploadResult>>,
}

impl Default for DocGenModalState {
    fn default() -> Self {
        Self {
            open: false,
            initialized_for_project: String::new(),
            spec: DocumentSpec::default(),
            logo_filename: String::new(),
            logo_png: None,
            template_filename: String::new(),
            docx_template: None,
            detected_placeholders: Vec::new(),
            outline: DocOutlineSummary::default(),
            outline_dirty: true,
            status_msg: None,
            error_msg: None,
            #[cfg(target_arch = "wasm32")]
            spec_upload_rx: None,
            #[cfg(target_arch = "wasm32")]
            logo_upload_rx: None,
            #[cfg(target_arch = "wasm32")]
            template_upload_rx: None,
        }
    }
}

impl DocGenModalState {
    pub(crate) fn open_for_project(&mut self, project_name: &str, app_locale: Locale) {
        self.open = true;
        if self.initialized_for_project != project_name {
            self.initialized_for_project = project_name.to_string();
            let doc_locale = map_app_locale(app_locale);
            self.spec = DocumentSpec::from_preset(self.spec.preset, project_name, doc_locale);
        }
        self.outline_dirty = true;
        self.status_msg = None;
        self.error_msg = None;
    }

    pub(crate) fn refresh_outline(&mut self, graph: &DefinitionGraph) {
        self.outline = preview_outline(graph, &self.spec);
        self.outline_dirty = false;
    }

    pub(crate) fn set_template(&mut self, filename: String, bytes: Vec<u8>) {
        match inspect_docx_template_placeholders(&bytes) {
            Ok(phs) => {
                self.template_filename = filename;
                self.docx_template = Some(bytes);
                self.detected_placeholders = phs;
                self.error_msg = None;
            }
            Err(err) => {
                self.error_msg = Some(err.to_string());
            }
        }
    }
}

fn map_app_locale(locale: Locale) -> DocLocale {
    DocLocale::from_code(locale.bcp47())
}

pub(crate) struct DocGenModalContext<'a> {
    pub(crate) graph: &'a DefinitionGraph,
    pub(crate) project_name: &'a str,
    pub(crate) cjk_font_bytes: Option<&'a [u8]>,
    pub(crate) locale: Locale,
    pub(crate) theme: ThemeMode,
}

/// Renders the Document Generator Wizard modal and returns an optional status line message.
pub(crate) fn show_docgen_modal(
    ctx: &egui::Context,
    state: &mut DocGenModalState,
    dctx: &DocGenModalContext<'_>,
) -> Option<String> {
    if !state.open {
        return None;
    }

    #[cfg(target_arch = "wasm32")]
    poll_wasm_uploads(state);

    if state.outline_dirty {
        state.refresh_outline(dctx.graph);
    }

    paint_modal_backdrop(ctx, dctx.theme);
    let palette = ThemePalette::for_mode(dctx.theme);
    let locale = dctx.locale;
    let mut open = state.open;
    let mut status_out: Option<String> = None;
    let mut dirty = false;

    egui::Window::new(tr(locale, TextKey::DocGenOpen))
        .open(&mut open)
        .order(egui::Order::Foreground)
        .resizable(true)
        .default_width(920.0)
        .default_height(640.0)
        .min_width(680.0)
        .show(ctx, |ui| {
            // Top Preset + Spec JSON bar
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Preset:").strong());
                let prev_preset = state.spec.preset;
                egui::ComboBox::from_id_salt("docgen_preset_combo")
                    .selected_text(state.spec.preset.display_name(state.spec.locale))
                    .width(290.0)
                    .show_ui(ui, |ui| {
                        for p in DocPreset::ALL {
                            ui.selectable_value(
                                &mut state.spec.preset,
                                p,
                                p.display_name(state.spec.locale),
                            );
                        }
                    });
                if state.spec.preset != prev_preset {
                    let loc = state.spec.locale;
                    state.spec = DocumentSpec::from_preset(state.spec.preset, dctx.project_name, loc);
                    dirty = true;
                }

                ui.separator();
                if ui.button(tr(locale, TextKey::DocGenLoadSpec)).clicked() {
                    load_spec_json_clicked(ctx, state, &mut dirty);
                }
                if ui.button(tr(locale, TextKey::DocGenSaveSpec)).clicked() {
                    save_spec_json_clicked(state, &mut status_out);
                }
            });

            ui.separator();

            // Main two-column split: Configuration (left) | Outline Preview & Export (right)
            ui.columns(2, |cols| {
                // LEFT COLUMN: Configuration
                ScrollArea::vertical()
                    .id_salt("docgen_config_scroll")
                    .max_height(490.0)
                    .show(&mut cols[0], |ui| {
                        // 1. Metadata
                        ui.label(RichText::new(tr(locale, TextKey::DocGenMetadata)).strong());
                        egui::Grid::new("docgen_meta_grid")
                            .num_columns(2)
                            .spacing([8.0, 4.0])
                            .show(ui, |ui| {
                                ui.label(tr(locale, TextKey::DocGenTitle));
                                if ui
                                    .add(
                                        TextEdit::singleline(&mut state.spec.title)
                                            .desired_width(280.0),
                                    )
                                    .changed()
                                {
                                    dirty = true;
                                }
                                ui.end_row();

                                ui.label(tr(locale, TextKey::DocGenIdVersion));
                                ui.horizontal(|ui| {
                                    ui.add(
                                        TextEdit::singleline(&mut state.spec.doc_id)
                                            .desired_width(150.0),
                                    );
                                    ui.add(
                                        TextEdit::singleline(&mut state.spec.version)
                                            .desired_width(70.0),
                                    );
                                });
                                ui.end_row();

                                ui.label(tr(locale, TextKey::DocGenAuthor));
                                ui.add(
                                    TextEdit::singleline(&mut state.spec.author)
                                        .desired_width(280.0),
                                );
                                ui.end_row();

                                ui.label(tr(locale, TextKey::DocGenLanguage));
                                let prev_loc = state.spec.locale;
                                egui::ComboBox::from_id_salt("docgen_locale_combo")
                                    .selected_text(state.spec.locale.display_name())
                                    .width(220.0)
                                    .show_ui(ui, |ui| {
                                        for loc in DocLocale::ALL {
                                            ui.selectable_value(
                                                &mut state.spec.locale,
                                                loc,
                                                loc.display_name(),
                                            );
                                        }
                                    });
                                if state.spec.locale != prev_loc {
                                    dirty = true;
                                }
                                ui.end_row();
                            });

                        ui.add_space(8.0);
                        ui.separator();

                        // 2. Page, Theme, Logo & Corporate .docx Template
                        ui.label(RichText::new(tr(locale, TextKey::DocGenLayout)).strong());
                        ui.horizontal_wrapped(|ui| {
                            ui.selectable_value(&mut state.spec.page.size, PageSize::A4, "A4");
                            ui.selectable_value(&mut state.spec.page.size, PageSize::Letter, "Letter");
                            ui.separator();
                            ui.selectable_value(
                                &mut state.spec.page.orientation,
                                PageOrientation::Portrait,
                                tr(locale, TextKey::DocGenPortrait),
                            );
                            ui.selectable_value(
                                &mut state.spec.page.orientation,
                                PageOrientation::Landscape,
                                tr(locale, TextKey::DocGenLandscape),
                            );
                            ui.separator();
                            ui.selectable_value(
                                &mut state.spec.theme.diagram_theme,
                                ExportTheme::Light,
                                tr(locale, TextKey::DocGenDiagramLight),
                            );
                            ui.selectable_value(
                                &mut state.spec.theme.diagram_theme,
                                ExportTheme::Dark,
                                tr(locale, TextKey::DocGenDiagramDark),
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.label(tr(locale, TextKey::DocGenBrandColor));
                            ui.add(
                                TextEdit::singleline(&mut state.spec.theme.primary_color)
                                    .desired_width(82.0),
                            );
                            if ui.button(tr(locale, TextKey::DocGenPickLogo)).clicked() {
                                pick_logo_clicked(ctx, state);
                            }
                            if !state.logo_filename.is_empty() {
                                ui.label(
                                    RichText::new(&state.logo_filename)
                                        .small()
                                        .color(palette.accent),
                                );
                                if ui.small_button("x").clicked() {
                                    state.logo_filename.clear();
                                    state.logo_png = None;
                                }
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            if ui.button(tr(locale, TextKey::DocGenPickTemplate)).clicked() {
                                pick_template_clicked(ctx, state);
                            }
                            if !state.template_filename.is_empty() {
                                ui.label(
                                    RichText::new(&state.template_filename)
                                        .small()
                                        .color(palette.accent),
                                );
                                if ui.small_button("x").clicked() {
                                    state.template_filename.clear();
                                    state.docx_template = None;
                                    state.detected_placeholders.clear();
                                }
                            }
                        });

                        ui.add_space(8.0);
                        ui.separator();

                        // 3. Package Scope
                        ui.label(RichText::new(tr(locale, TextKey::DocGenScope)).strong());
                        if ui
                            .checkbox(
                                &mut state.spec.scope.exclude_libraries,
                                tr(locale, TextKey::DocGenExcludeLibraries),
                            )
                            .changed()
                        {
                            dirty = true;
                        }
                        let user_pkgs: Vec<String> = dctx
                            .graph
                            .packages
                            .values()
                            .filter(|p| !p.is_library)
                            .map(|p| p.name.clone())
                            .collect();
                        if !user_pkgs.is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                for pkg in &user_pkgs {
                                    let mut checked = state.spec.scope.packages.is_empty()
                                        || state.spec.scope.packages.iter().any(|p| p == pkg);
                                    if ui.checkbox(&mut checked, pkg).changed() {
                                        if state.spec.scope.packages.is_empty() {
                                            state.spec.scope.packages = user_pkgs
                                                .iter()
                                                .filter(|p| *p != pkg)
                                                .cloned()
                                                .collect();
                                        } else if checked {
                                            if !state.spec.scope.packages.contains(pkg) {
                                                state.spec.scope.packages.push(pkg.clone());
                                            }
                                            if state.spec.scope.packages.len() == user_pkgs.len() {
                                                state.spec.scope.packages.clear();
                                            }
                                        } else {
                                            state.spec.scope.packages.retain(|p| p != pkg);
                                        }
                                        dirty = true;
                                    }
                                }
                            });
                        }

                        ui.add_space(8.0);
                        ui.separator();

                        // 4. Composable Sections (Toggle & Reorder)
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(tr(locale, TextKey::DocGenSections)).strong());
                            if ui.small_button(tr(locale, TextKey::DocGenAddText)).clicked() {
                                let mut s = SectionSpec::new(SectionKind::CustomMarkdown);
                                s.id = format!("custom_{}", state.spec.sections.len() + 1);
                                s.title = Some("Introduction".to_string());
                                s.body = Some("Enter custom overview text here...".to_string());
                                state.spec.sections.push(s);
                                dirty = true;
                            }
                        });
                        let sec_len = state.spec.sections.len();
                        let mut swap_req: Option<(usize, usize)> = None;
                        let mut remove_req: Option<usize> = None;
                        for idx in 0..sec_len {
                            let sec = &mut state.spec.sections[idx];
                            ui.horizontal(|ui| {
                                if ui.checkbox(&mut sec.enabled, "").changed() {
                                    dirty = true;
                                }
                                let default_lbl = sec.kind.default_title(state.spec.locale);
                                let mut title_buf =
                                    sec.title.clone().unwrap_or_else(|| default_lbl.to_string());
                                if ui
                                    .add(
                                        TextEdit::singleline(&mut title_buf).desired_width(210.0),
                                    )
                                    .changed()
                                {
                                    sec.title = if title_buf == default_lbl {
                                        None
                                    } else {
                                        Some(title_buf)
                                    };
                                    dirty = true;
                                }
                                if ui.add_enabled(idx > 0, egui::Button::new("^").small()).clicked()
                                {
                                    swap_req = Some((idx, idx - 1));
                                }
                                if ui
                                    .add_enabled(idx + 1 < sec_len, egui::Button::new("v").small())
                                    .clicked()
                                {
                                    swap_req = Some((idx, idx + 1));
                                }
                                if sec.kind == SectionKind::CustomMarkdown
                                    && ui.small_button("x").clicked()
                                {
                                    remove_req = Some(idx);
                                }
                            });
                            if sec.kind == SectionKind::CustomMarkdown && sec.enabled {
                                let mut body = sec.body.clone().unwrap_or_default();
                                if ui
                                    .add(
                                        TextEdit::multiline(&mut body)
                                            .desired_rows(2)
                                            .desired_width(340.0),
                                    )
                                    .changed()
                                {
                                    sec.body = Some(body);
                                    dirty = true;
                                }
                            }
                        }
                        if let Some((a, b)) = swap_req {
                            state.spec.sections.swap(a, b);
                            dirty = true;
                        }
                        if let Some(rm) = remove_req {
                            state.spec.sections.remove(rm);
                            dirty = true;
                        }
                    });

                // RIGHT COLUMN: Real-Time Outline Preview & 1-Click Exports
                cols[1].vertical(|ui| {
                    ui.label(RichText::new(tr(locale, TextKey::DocGenPreview)).strong());
                    ui.label(
                        RichText::new(format!(
                            "{} chapter(s) • {} table(s) ({} rows) • {} vector figure(s) • ~{} page(s)",
                            state.outline.sections.len(),
                            state.outline.total_tables,
                            state.outline.total_rows,
                            state.outline.total_figures,
                            state.outline.estimated_pages
                        ))
                        .small()
                        .color(palette.accent),
                    );
                    if !state.detected_placeholders.is_empty() {
                        ui.label(
                            RichText::new(format!(
                                "Corporate .docx tags: {}",
                                state.detected_placeholders.join(", ")
                            ))
                            .small()
                            .color(Color32::from_rgb(100, 200, 130)),
                        );
                    }
                    ui.separator();

                    ScrollArea::vertical()
                        .id_salt("docgen_outline_scroll")
                        .max_height(355.0)
                        .show(ui, |ui| {
                            if state.spec.sections.iter().any(|s| s.enabled && s.kind == SectionKind::CoverPage) {
                                ui.label(
                                    RichText::new(format!(
                                        "Cover: {} [{} v{}]",
                                        state.spec.title, state.spec.doc_id, state.spec.version
                                    ))
                                    .small()
                                    .strong(),
                                );
                            }
                            if state.spec.sections.iter().any(|s| s.enabled && s.kind == SectionKind::TableOfContents) {
                                ui.label(
                                    RichText::new(format!("• {}", state.spec.locale.labels().toc))
                                        .small()
                                        .color(palette.text_muted),
                                );
                            }
                            for entry in &state.outline.sections {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!("{}. {}", entry.number, entry.title))
                                            .strong(),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "[{{{{section:{}}}}}] ({} tbl, {} fig)",
                                            entry.id, entry.tables, entry.figures
                                        ))
                                        .small()
                                        .color(palette.text_muted),
                                    );
                                });
                            }
                        });

                    ui.separator();
                    ui.label(RichText::new(tr(locale, TextKey::DocGenExportHeading)).strong());
                    ui.horizontal_wrapped(|ui| {
                        for (fmt, key) in [
                            (DocOutputFormat::Docx, TextKey::DocGenExportDocx),
                            (DocOutputFormat::Pdf, TextKey::DocGenExportPdf),
                            (DocOutputFormat::Html, TextKey::DocGenExportHtml),
                            (DocOutputFormat::Markdown, TextKey::DocGenExportMd),
                        ] {
                            if ui.button(tr(locale, key)).clicked() {
                                export_document_clicked(state, dctx, fmt, &mut status_out);
                            }
                        }
                    });

                    if let Some(ref ok) = state.status_msg {
                        ui.colored_label(Color32::from_rgb(100, 200, 130), ok);
                    }
                    if let Some(ref err) = state.error_msg {
                        ui.colored_label(Color32::from_rgb(235, 95, 95), err);
                    }
                });
            });
        });

    if dirty {
        state.outline_dirty = true;
    }
    state.open = open;
    status_out
}

fn suggested_filename(spec: &DocumentSpec, fmt: DocOutputFormat) -> String {
    let raw = if !spec.doc_id.trim().is_empty() {
        spec.doc_id.trim()
    } else {
        spec.preset.id()
    };
    let stem: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("{stem}.{}", fmt.extension())
}

fn export_document_clicked(
    state: &mut DocGenModalState,
    dctx: &DocGenModalContext<'_>,
    fmt: DocOutputFormat,
    status_out: &mut Option<String>,
) {
    state.status_msg = None;
    state.error_msg = None;
    let assets = GenerateAssets {
        logo_png: state.logo_png.clone(),
        docx_template: state.docx_template.clone(),
        cjk_font_bytes: dctx.cjk_font_bytes.map(|b| b.to_vec()),
    };
    let generated = match generate_document(dctx.graph, &state.spec, fmt, &assets) {
        Ok(g) => g,
        Err(err) => {
            state.error_msg = Some(err.to_string());
            return;
        }
    };
    let fname = suggested_filename(&state.spec, fmt);
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Some(path) = rfd::FileDialog::new()
            .set_file_name(&fname)
            .add_filter(fmt.extension().to_uppercase(), &[fmt.extension()])
            .save_file()
        {
            match std::fs::write(&path, &generated.bytes) {
                Ok(()) => {
                    let msg = format!(
                        "Exported {} ({} KB, {} figures)",
                        path.display(),
                        generated.bytes.len().div_ceil(1024),
                        generated.outline.total_figures
                    );
                    state.status_msg = Some(msg.clone());
                    *status_out = Some(msg);
                }
                Err(e) => state.error_msg = Some(format!("Write failed: {e}")),
            }
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        match crate::io::trigger_browser_download_bytes(&fname, &generated.bytes) {
            Ok(()) => {
                let msg = format!(
                    "Downloaded {fname} ({} KB, {} figures)",
                    generated.bytes.len().div_ceil(1024),
                    generated.outline.total_figures
                );
                state.status_msg = Some(msg.clone());
                *status_out = Some(msg);
            }
            Err(e) => state.error_msg = Some(e),
        }
    }
}

fn load_spec_json_clicked(ctx: &egui::Context, state: &mut DocGenModalState, dirty: &mut bool) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = ctx;
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Syssur Doc Spec", &["json"])
            .pick_file()
        {
            match std::fs::read_to_string(&path).and_then(|raw| {
                DocumentSpec::from_json(&raw)
                    .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
            }) {
                Ok(loaded) => {
                    state.spec = loaded;
                    state.status_msg = Some(format!("Loaded spec {}", path.display()));
                    state.error_msg = None;
                    *dirty = true;
                }
                Err(e) => state.error_msg = Some(format!("Failed to load spec: {e}")),
            }
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = dirty;
        let (tx, rx) = mpsc::channel();
        state.spec_upload_rx = Some(rx);
        let ctx_c = ctx.clone();
        if let Err(err) = crate::io::trigger_browser_file_upload_bytes(".json", move |res| {
            let _ = tx.send(res);
            ctx_c.request_repaint();
        }) {
            state.spec_upload_rx = None;
            state.error_msg = Some(err);
        }
    }
}

fn save_spec_json_clicked(state: &mut DocGenModalState, status_out: &mut Option<String>) {
    let json_txt = match state.spec.to_json_pretty() {
        Ok(t) => t,
        Err(e) => {
            state.error_msg = Some(e);
            return;
        }
    };
    let fname = format!("{}.syssur-doc.json", state.spec.preset.id());
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(path) = rfd::FileDialog::new()
        .set_file_name(&fname)
        .add_filter("Syssur Doc Spec", &["json"])
        .save_file()
    {
        match std::fs::write(&path, &json_txt) {
            Ok(()) => {
                let msg = format!("Saved spec {}", path.display());
                state.status_msg = Some(msg.clone());
                *status_out = Some(msg);
            }
            Err(e) => state.error_msg = Some(format!("Save spec failed: {e}")),
        }
    }
    #[cfg(target_arch = "wasm32")]
    match crate::io::trigger_browser_download_bytes(&fname, json_txt.as_bytes()) {
        Ok(()) => {
            let msg = format!("Downloaded {fname}");
            state.status_msg = Some(msg.clone());
            *status_out = Some(msg);
        }
        Err(e) => state.error_msg = Some(e),
    }
}

fn pick_logo_clicked(ctx: &egui::Context, state: &mut DocGenModalState) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = ctx;
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("PNG Logo", &["png"])
            .pick_file()
        {
            match std::fs::read(&path) {
                Ok(bytes) => {
                    state.logo_filename = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("logo.png")
                        .to_string();
                    state.logo_png = Some(bytes);
                    state.error_msg = None;
                }
                Err(e) => state.error_msg = Some(format!("Failed to read logo: {e}")),
            }
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        let (tx, rx) = mpsc::channel();
        state.logo_upload_rx = Some(rx);
        let ctx_c = ctx.clone();
        if let Err(err) = crate::io::trigger_browser_file_upload_bytes(".png", move |res| {
            let _ = tx.send(res);
            ctx_c.request_repaint();
        }) {
            state.logo_upload_rx = None;
            state.error_msg = Some(err);
        }
    }
}

fn pick_template_clicked(ctx: &egui::Context, state: &mut DocGenModalState) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = ctx;
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Word Template (.docx)", &["docx"])
            .pick_file()
        {
            match std::fs::read(&path) {
                Ok(bytes) => {
                    let fname = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("template.docx")
                        .to_string();
                    state.set_template(fname, bytes);
                }
                Err(e) => state.error_msg = Some(format!("Failed to read template: {e}")),
            }
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        let (tx, rx) = mpsc::channel();
        state.template_upload_rx = Some(rx);
        let ctx_c = ctx.clone();
        if let Err(err) = crate::io::trigger_browser_file_upload_bytes(".docx", move |res| {
            let _ = tx.send(res);
            ctx_c.request_repaint();
        }) {
            state.template_upload_rx = None;
            state.error_msg = Some(err);
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn poll_wasm_uploads(state: &mut DocGenModalState) {
    if let Some(rx) = state.spec_upload_rx.take() {
        match rx.try_recv() {
            Ok(Ok((fname, bytes))) => {
                match DocumentSpec::from_json(&String::from_utf8_lossy(&bytes)) {
                    Ok(loaded) => {
                        state.spec = loaded;
                        state.outline_dirty = true;
                        state.status_msg = Some(format!("Loaded spec {fname}"));
                        state.error_msg = None;
                    }
                    Err(e) => state.error_msg = Some(e),
                }
            }
            Ok(Err(e)) => state.error_msg = Some(e),
            Err(mpsc::TryRecvError::Empty) => state.spec_upload_rx = Some(rx),
            Err(mpsc::TryRecvError::Disconnected) => {}
        }
    }
    if let Some(rx) = state.logo_upload_rx.take() {
        match rx.try_recv() {
            Ok(Ok((fname, bytes))) => {
                state.logo_filename = fname;
                state.logo_png = Some(bytes);
                state.error_msg = None;
            }
            Ok(Err(e)) => state.error_msg = Some(e),
            Err(mpsc::TryRecvError::Empty) => state.logo_upload_rx = Some(rx),
            Err(mpsc::TryRecvError::Disconnected) => {}
        }
    }
    if let Some(rx) = state.template_upload_rx.take() {
        match rx.try_recv() {
            Ok(Ok((fname, bytes))) => state.set_template(fname, bytes),
            Ok(Err(e)) => state.error_msg = Some(e),
            Err(mpsc::TryRecvError::Empty) => state.template_upload_rx = Some(rx),
            Err(mpsc::TryRecvError::Disconnected) => {}
        }
    }
}
