//! Format-agnostic Document Intermediate Representation (`DocumentIR`).

use crate::i18n::DocLocale;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tone {
    #[default]
    Neutral,
    Info,
    Success,
    Warning,
    Danger,
}

#[derive(Clone, Debug)]
pub struct RasterImage {
    pub width: u32,
    pub height: u32,
    pub png_bytes: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct DocMetadata {
    pub title: String,
    pub subtitle: String,
    pub doc_id: String,
    pub version: String,
    pub author: String,
    pub date: String,
    pub project_name: String,
    pub classification: String,
    pub locale: DocLocale,
    pub logo_png: Option<RasterImage>,
}

#[derive(Clone, Debug)]
pub struct KpiCard {
    pub label: String,
    pub value: String,
    pub tone: Tone,
}

#[derive(Clone, Debug)]
pub struct TableCell {
    pub text: String,
    pub tone: Tone,
    pub bold: bool,
}

impl TableCell {
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tone: Tone::Neutral,
            bold: false,
        }
    }

    pub fn bold(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tone: Tone::Neutral,
            bold: true,
        }
    }

    pub fn badge(text: impl Into<String>, tone: Tone) -> Self {
        Self {
            text: text.into(),
            tone,
            bold: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct DocFigure {
    pub number: usize,
    pub caption: String,
    /// Primary 100% vector SVG source (embedded natively in DOCX `asvg:svgBlip`, PDF Form XObject, and HTML).
    pub svg_source: String,
    /// Intrinsic SVG width/height in CSS pixels.
    pub width: f32,
    pub height: f32,
    /// Optional 1x PNG compatibility fallback required by OOXML `<a:blip>` parent of `asvg:svgBlip`.
    pub fallback_png: Option<Vec<u8>>,
}

#[derive(Clone, Debug)]
pub enum DocBlock {
    Heading {
        level: u8,
        number: String,
        text: String,
        anchor: String,
    },
    Paragraph {
        text: String,
        bold: bool,
        italic: bool,
    },
    BulletList {
        items: Vec<String>,
    },
    KpiGrid {
        items: Vec<KpiCard>,
    },
    Callout {
        title: String,
        body: String,
        tone: Tone,
    },
    Table {
        headers: Vec<String>,
        rows: Vec<Vec<TableCell>>,
        col_weights: Vec<f32>,
    },
    Figure(DocFigure),
    PageBreak,
}

#[derive(Clone, Debug)]
pub struct DocSection {
    /// Section identifier (matches corporate `.docx` `{{section:<id>}}`).
    pub id: String,
    pub number: String,
    pub title: String,
    pub blocks: Vec<DocBlock>,
}

#[derive(Clone, Debug)]
pub struct DocumentIR {
    pub metadata: DocMetadata,
    pub include_cover: bool,
    pub include_toc: bool,
    pub executive_summary_text: String,
    pub sections: Vec<DocSection>,
}

/// Lightweight real-time preview summary for the GUI Wizard & CLI/MCP reports.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DocOutlineEntry {
    pub id: String,
    pub number: String,
    pub title: String,
    pub tables: usize,
    pub rows: usize,
    pub figures: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DocOutlineSummary {
    pub title: String,
    pub doc_id: String,
    pub sections: Vec<DocOutlineEntry>,
    pub total_tables: usize,
    pub total_rows: usize,
    pub total_figures: usize,
    pub estimated_pages: usize,
}

impl DocumentIR {
    pub fn outline_summary(&self) -> DocOutlineSummary {
        let mut entries = Vec::with_capacity(self.sections.len());
        let mut total_tables = 0usize;
        let mut total_rows = 0usize;
        let mut total_figures = 0usize;

        for sec in &self.sections {
            let mut tables = 0usize;
            let mut rows = 0usize;
            let mut figures = 0usize;
            for b in &sec.blocks {
                match b {
                    DocBlock::Table { rows: r, .. } => {
                        tables += 1;
                        rows += r.len();
                    }
                    DocBlock::Figure(_) => {
                        figures += 1;
                    }
                    _ => {}
                }
            }
            total_tables += tables;
            total_rows += rows;
            total_figures += figures;
            entries.push(DocOutlineEntry {
                id: sec.id.clone(),
                number: sec.number.clone(),
                title: sec.title.clone(),
                tables,
                rows,
                figures,
            });
        }

        let content_pages =
            ((total_rows / 22) + (total_figures.div_ceil(2)) + (self.sections.len() / 2)).max(1);
        let estimated_pages =
            usize::from(self.include_cover) + usize::from(self.include_toc) + content_pages;

        DocOutlineSummary {
            title: self.metadata.title.clone(),
            doc_id: self.metadata.doc_id.clone(),
            sections: entries,
            total_tables,
            total_rows,
            total_figures,
            estimated_pages,
        }
    }
}
