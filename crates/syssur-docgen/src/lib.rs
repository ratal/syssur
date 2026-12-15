//! Pure-Rust, WASM-compatible configurable engineering document generator
//! (Word `.docx` with native vector SVG `asvg:svgBlip` + corporate `.docx` templates,
//! native vector PDF 1.4 with Korean/Japanese/Chinese Type0 CIDFonts, standalone HTML5,
//! and GitHub-Flavored Markdown).

pub mod builder;
pub mod docx_writer;
pub mod html_writer;
pub mod i18n;
pub mod ir;
pub mod md_writer;
mod pdf_vector;
pub mod pdf_writer;
pub mod spec;

#[cfg(test)]
mod tests;

pub use docx_writer::inspect_docx_template_placeholders;
pub use i18n::DocLocale;
pub use ir::{DocOutlineEntry, DocOutlineSummary, DocumentIR};
pub use spec::{
    DocOutputFormat, DocPreset, DocScope, DocTheme, DocumentSpec, PageConfig, PageOrientation,
    PageSize, SectionKind, SectionSpec,
};

use syssur_model::DefinitionGraph;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DocGenError {
    #[error("Archive error while building document: {0}")]
    ArchiveError(String),
    #[error("Corporate .docx template error: {0}")]
    TemplateError(String),
    #[error("Render error: {0}")]
    RenderError(String),
}

/// Optional binary assets supplied alongside `DocumentSpec` (works identically on Desktop & WASM).
#[derive(Clone, Debug, Default)]
pub struct GenerateAssets {
    /// Optional PNG logo bytes for the cover page.
    pub logo_png: Option<Vec<u8>>,
    /// Optional corporate Word `.docx` template bytes to inherit styles/headers/footers/cover.
    pub docx_template: Option<Vec<u8>>,
    /// Optional CJK TTF/OTF font bytes for vectorizing Korean/Japanese/Chinese labels inside diagrams.
    pub cjk_font_bytes: Option<Vec<u8>>,
}

#[derive(Clone, Debug)]
pub struct GeneratedDocument {
    pub format: DocOutputFormat,
    pub bytes: Vec<u8>,
    pub outline: DocOutlineSummary,
}

/// Computes a fast structural outline summary for real-time GUI Wizard preview without
/// rasterizing PNG fallbacks.
pub fn preview_outline(graph: &DefinitionGraph, spec: &DocumentSpec) -> DocOutlineSummary {
    let assets = GenerateAssets::default();
    match builder::build_document_ir(graph, spec, &assets, false) {
        Ok(ir) => ir.outline_summary(),
        Err(_) => DocOutlineSummary::default(),
    }
}

/// Generates a complete engineering deliverable in `.docx`, `.pdf`, `.html`, or `.md`.
pub fn generate_document(
    graph: &DefinitionGraph,
    spec: &DocumentSpec,
    format: DocOutputFormat,
    assets: &GenerateAssets,
) -> Result<GeneratedDocument, DocGenError> {
    let need_png_fallback = format == DocOutputFormat::Docx;
    let ir = builder::build_document_ir(graph, spec, assets, need_png_fallback)?;
    let outline = ir.outline_summary();
    let bytes = match format {
        DocOutputFormat::Docx => {
            docx_writer::generate_docx(&ir, spec, assets.docx_template.as_deref())?
        }
        DocOutputFormat::Pdf => {
            pdf_writer::generate_pdf(&ir, spec, assets.cjk_font_bytes.as_deref())?
        }
        DocOutputFormat::Html => html_writer::generate_html(&ir, spec).into_bytes(),
        DocOutputFormat::Markdown => md_writer::generate_markdown(&ir).into_bytes(),
    };
    Ok(GeneratedDocument {
        format,
        bytes,
        outline,
    })
}
