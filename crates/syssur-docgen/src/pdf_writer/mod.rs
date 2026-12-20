//! Pure-Rust native PDF 1.4 document writer (Desktop, CLI & WASM).
//!
//! Features:
//! - Two-pass pagination engine with exact TOC page numbers, clickable `/Link` annotations,
//!   and UTF-16BE `/Outlines` sidebar bookmarks.
//! - Native vector diagrams via `/Subtype /Form` XObjects translated directly from `usvg::Tree`.
//! - Full Latin (`WinAnsiEncoding`) + CJK (`UniKS-UTF16-H` Korean, `UniJIS-UTF16-H` Japanese,
//!   `UniGB-UTF16-H` Simplified Chinese) Type0 CIDFont text rendering with mixed-script wrapping.
//! - Multi-page tables with repeating shaded header rows, KPI grids, callouts, cover page,
//!   optional PNG logo decoding, and running `Page X / Y` headers/footers.

use crate::i18n::DocLocale;
use crate::ir::{DocBlock, DocumentIR, TableCell, Tone};
use crate::pdf_vector::{svg_to_pdf_vector_form, PdfVectorForm};
use crate::spec::DocumentSpec;
use crate::DocGenError;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{Read, Write};

mod layout;
mod primitives;

pub use self::layout::generate_pdf;
use self::primitives::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TextStyle {
    Regular,
    Bold,
    Italic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CjkFontKind {
    Korean,   // /F5 -> UniKS-UTF16-H (Korea1)
    Japanese, // /F6 -> UniJIS-UTF16-H (Japan1)
    Chinese,  // /F7 -> UniGB-UTF16-H (GB1)
}

impl CjkFontKind {
    fn from_locale(locale: DocLocale) -> Self {
        match locale {
            DocLocale::Ko => Self::Korean,
            DocLocale::Ja => Self::Japanese,
            DocLocale::ZhCn => Self::Chinese,
            _ => Self::Japanese,
        }
    }

    fn pdf_name(self) -> &'static str {
        match self {
            Self::Korean => "F5",
            Self::Japanese => "F6",
            Self::Chinese => "F7",
        }
    }
}

pub(super) struct TocEntry {
    pub(super) level: u8,
    pub(super) label: String,
    pub(super) page_idx: usize,
    pub(super) y_pt: f32,
}

pub(super) struct PageLink {
    pub(super) rect: [f32; 4],
    pub(super) target_page_idx: usize,
    pub(super) target_y: f32,
}

pub(super) struct PdfPageBuf {
    pub(super) ops: String,
    pub(super) links: Vec<PageLink>,
    pub(super) is_cover: bool,
}

impl PdfPageBuf {
    fn new(is_cover: bool) -> Self {
        Self {
            ops: String::with_capacity(4096),
            links: Vec::new(),
            is_cover,
        }
    }
}

pub(super) struct DecodedRgbImage {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) rgb: Vec<u8>,
}

pub(super) struct PdfLayoutCtx<'a> {
    pub(super) ir: &'a DocumentIR,
    pub(super) page_w: f32,
    pub(super) page_h: f32,
    pub(super) margin: f32,
    pub(super) content_w: f32,
    pub(super) top_y: f32,
    pub(super) bottom_y: f32,
    pub(super) pages: Vec<PdfPageBuf>,
    pub(super) cur_y: f32,
    pub(super) toc_entries: Vec<TocEntry>,
    pub(super) vector_forms: BTreeMap<usize, PdfVectorForm>,
    pub(super) logo_rgb: Option<DecodedRgbImage>,
    pub(super) default_cjk: CjkFontKind,
    pub(super) used_cjk: [bool; 3],
}

impl<'a> PdfLayoutCtx<'a> {
    fn new(ir: &'a DocumentIR, spec: &'a DocumentSpec, cjk_font_bytes: Option<&[u8]>) -> Self {
        let (page_w, page_h) = spec.page.dimensions_pt();
        let margin = spec.page.margin_pt();
        let content_w = (page_w - 2.0 * margin).max(180.0);
        let top_y = page_h - margin - 18.0;
        let bottom_y = margin + 20.0;

        // Pre-compile all diagram SVGs into native PDF vector Form XObjects
        let mut vector_forms = BTreeMap::new();
        for sec in &ir.sections {
            for block in &sec.blocks {
                if let DocBlock::Figure(fig) = block {
                    if let Ok(form) = svg_to_pdf_vector_form(&fig.svg_source, cjk_font_bytes) {
                        vector_forms.insert(fig.number, form);
                    }
                }
            }
        }

        let logo_rgb = ir
            .metadata
            .logo_png
            .as_ref()
            .and_then(|img| decode_png_to_rgb(&img.png_bytes));

        let default_cjk = CjkFontKind::from_locale(ir.metadata.locale);
        let mut used_cjk = [false; 3];
        match ir.metadata.locale {
            DocLocale::Ko => used_cjk[0] = true,
            DocLocale::Ja => used_cjk[1] = true,
            DocLocale::ZhCn => used_cjk[2] = true,
            _ => {}
        }

        Self {
            ir,
            page_w,
            page_h,
            margin,
            content_w,
            top_y,
            bottom_y,
            pages: Vec::new(),
            cur_y: top_y,
            toc_entries: Vec::new(),
            vector_forms,
            logo_rgb,
            default_cjk,
            used_cjk,
        }
    }

    fn new_page(&mut self, is_cover: bool) {
        self.pages.push(PdfPageBuf::new(is_cover));
        self.cur_y = if is_cover {
            self.page_h - self.margin
        } else {
            self.top_y
        };
    }

    fn ensure_space(&mut self, needed_pt: f32) {
        if self.pages.is_empty() || self.cur_y - needed_pt < self.bottom_y {
            self.new_page(false);
        }
    }

    fn cur_ops(&mut self) -> &mut String {
        if self.pages.is_empty() {
            self.new_page(false);
        }
        let last = self.pages.len() - 1;
        &mut self.pages[last].ops
    }

    fn mark_cjk(&mut self, kind: CjkFontKind) {
        match kind {
            CjkFontKind::Korean => self.used_cjk[0] = true,
            CjkFontKind::Japanese => self.used_cjk[1] = true,
            CjkFontKind::Chinese => self.used_cjk[2] = true,
        }
    }

    fn draw_text_line(
        &mut self,
        x: f32,
        y: f32,
        text: &str,
        size: f32,
        style: TextStyle,
        rgb: (u8, u8, u8),
    ) {
        let runs = split_script_runs(text, self.default_cjk);
        for &(is_cjk, kind, _) in &runs {
            if is_cjk {
                self.mark_cjk(kind);
            }
        }
        let ops = self.cur_ops();
        let _ = writeln!(
            ops,
            "BT {:.4} {:.4} {:.4} rg 1 0 0 1 {:.2} {:.2} Tm",
            f32::from(rgb.0) / 255.0,
            f32::from(rgb.1) / 255.0,
            f32::from(rgb.2) / 255.0,
            x,
            y
        );
        let latin_font = match style {
            TextStyle::Regular => "F1",
            TextStyle::Bold => "F2",
            TextStyle::Italic => "F3",
        };
        for (is_cjk, kind, seg) in runs {
            if is_cjk {
                let _ = writeln!(
                    ops,
                    "/{} {:.2} Tf {} Tj",
                    kind.pdf_name(),
                    size,
                    encode_utf16be_hex(&seg)
                );
            } else {
                let _ = writeln!(
                    ops,
                    "/{latin_font} {:.2} Tf ({}) Tj",
                    size,
                    encode_winansi_pdf_literal(&seg)
                );
            }
        }
        ops.push_str("ET\n");
    }

    fn draw_rect_fill(&mut self, x: f32, y: f32, w: f32, h: f32, rgb: (u8, u8, u8)) {
        let ops = self.cur_ops();
        let _ = writeln!(
            ops,
            "q {:.4} {:.4} {:.4} rg {:.2} {:.2} {:.2} {:.2} re f Q",
            f32::from(rgb.0) / 255.0,
            f32::from(rgb.1) / 255.0,
            f32::from(rgb.2) / 255.0,
            x,
            y,
            w,
            h
        );
    }

    fn draw_rect_stroke(&mut self, x: f32, y: f32, w: f32, h: f32, rgb: (u8, u8, u8), lw: f32) {
        let ops = self.cur_ops();
        let _ = writeln!(
            ops,
            "q {:.4} {:.4} {:.4} RG {:.2} w {:.2} {:.2} {:.2} {:.2} re S Q",
            f32::from(rgb.0) / 255.0,
            f32::from(rgb.1) / 255.0,
            f32::from(rgb.2) / 255.0,
            lw,
            x,
            y,
            w,
            h
        );
    }

    fn draw_line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, rgb: (u8, u8, u8), lw: f32) {
        let ops = self.cur_ops();
        let _ = writeln!(
            ops,
            "q {:.4} {:.4} {:.4} RG {:.2} w {:.2} {:.2} m {:.2} {:.2} l S Q",
            f32::from(rgb.0) / 255.0,
            f32::from(rgb.1) / 255.0,
            f32::from(rgb.2) / 255.0,
            lw,
            x1,
            y1,
            x2,
            y2
        );
    }
}
