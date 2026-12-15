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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TextStyle {
    Regular,
    Bold,
    Italic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CjkFontKind {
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

struct TocEntry {
    level: u8,
    label: String,
    page_idx: usize,
    y_pt: f32,
}

struct PageLink {
    rect: [f32; 4],
    target_page_idx: usize,
    target_y: f32,
}

struct PdfPageBuf {
    ops: String,
    links: Vec<PageLink>,
    is_cover: bool,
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

struct DecodedRgbImage {
    width: u32,
    height: u32,
    rgb: Vec<u8>,
}

struct PdfLayoutCtx<'a> {
    ir: &'a DocumentIR,
    page_w: f32,
    page_h: f32,
    margin: f32,
    content_w: f32,
    top_y: f32,
    bottom_y: f32,
    pages: Vec<PdfPageBuf>,
    cur_y: f32,
    toc_entries: Vec<TocEntry>,
    vector_forms: BTreeMap<usize, PdfVectorForm>,
    logo_rgb: Option<DecodedRgbImage>,
    default_cjk: CjkFontKind,
    used_cjk: [bool; 3],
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

pub fn generate_pdf(
    ir: &DocumentIR,
    spec: &DocumentSpec,
    cjk_font_bytes: Option<&[u8]>,
) -> Result<Vec<u8>, DocGenError> {
    let mut ctx = PdfLayoutCtx::new(ir, spec, cjk_font_bytes);
    let primary = spec.theme.primary_rgb();
    let accent = spec.theme.accent_rgb();
    let labels = ir.metadata.locale.labels();

    // 1. Cover Page
    if ir.include_cover {
        ctx.new_page(true);
        if let Some(ref logo) = ctx.logo_rgb {
            let max_w = 130.0f32;
            let ratio = (logo.height as f32 / logo.width.max(1) as f32).clamp(0.15, 2.0);
            let lw = max_w;
            let lh = lw * ratio;
            let ly = ctx.cur_y - lh;
            let mx = ctx.margin;
            let ops = ctx.cur_ops();
            let _ = writeln!(ops, "q {lw:.2} 0 0 {lh:.2} {mx:.2} {ly:.2} cm /Logo Do Q");
            ctx.cur_y = ly - 24.0;
        }

        // Branded banner
        let title_lines = wrap_text(
            &ir.metadata.title,
            22.0,
            TextStyle::Bold,
            ctx.content_w - 36.0,
        );
        let sub_lines = if ir.metadata.subtitle.is_empty() {
            Vec::new()
        } else {
            wrap_text(
                &ir.metadata.subtitle,
                12.0,
                TextStyle::Regular,
                ctx.content_w - 36.0,
            )
        };
        let banner_h =
            36.0 + (title_lines.len() as f32) * 28.0 + (sub_lines.len() as f32) * 18.0 + 16.0;
        let banner_y = ctx.cur_y - banner_h;
        ctx.draw_rect_fill(ctx.margin, banner_y, ctx.content_w, banner_h, primary);

        let mut ty = ctx.cur_y - 34.0;
        for line in &title_lines {
            ctx.draw_text_line(
                ctx.margin + 18.0,
                ty,
                line,
                22.0,
                TextStyle::Bold,
                (255, 255, 255),
            );
            ty -= 28.0;
        }
        for line in &sub_lines {
            ctx.draw_text_line(
                ctx.margin + 18.0,
                ty,
                line,
                12.0,
                TextStyle::Regular,
                (217, 230, 242),
            );
            ty -= 18.0;
        }
        ctx.cur_y = banner_y - 32.0;

        // Metadata table on cover
        let mut meta_rows: Vec<(&str, &str)> = vec![
            (labels.doc_id, &ir.metadata.doc_id),
            (labels.version, &ir.metadata.version),
            (labels.project, &ir.metadata.project_name),
            (labels.author, &ir.metadata.author),
        ];
        if !ir.metadata.date.is_empty() {
            meta_rows.push((labels.date, &ir.metadata.date));
        }
        if !ir.metadata.classification.is_empty() {
            meta_rows.push((labels.classification, &ir.metadata.classification));
        }
        let col1 = ctx.content_w * 0.34;
        for (k, v) in meta_rows {
            let row_h = 24.0;
            let ry = ctx.cur_y - row_h;
            ctx.draw_rect_fill(ctx.margin, ry, col1, row_h, (243, 246, 250));
            ctx.draw_rect_stroke(ctx.margin, ry, ctx.content_w, row_h, (216, 224, 234), 0.5);
            ctx.draw_text_line(
                ctx.margin + 8.0,
                ry + 8.0,
                k,
                10.0,
                TextStyle::Bold,
                primary,
            );
            ctx.draw_text_line(
                ctx.margin + col1 + 8.0,
                ry + 8.0,
                v,
                10.0,
                TextStyle::Regular,
                (30, 41, 59),
            );
            ctx.cur_y = ry;
        }

        // Executive summary callout on cover
        ctx.cur_y -= 28.0;
        let sum_lines = wrap_text(
            &ir.executive_summary_text,
            10.0,
            TextStyle::Regular,
            ctx.content_w - 24.0,
        );
        let box_h = 18.0 + (sum_lines.len() as f32) * 14.0;
        let by = ctx.cur_y - box_h;
        ctx.draw_rect_fill(ctx.margin, by, ctx.content_w, box_h, (248, 250, 252));
        ctx.draw_rect_fill(ctx.margin, by, 4.0, box_h, accent);
        let mut sy = ctx.cur_y - 16.0;
        for l in &sum_lines {
            ctx.draw_text_line(
                ctx.margin + 12.0,
                sy,
                l,
                10.0,
                TextStyle::Regular,
                (51, 65, 85),
            );
            sy -= 14.0;
        }
    }

    // 2. Reserve TOC page(s) before laying out body chapters so Pass 2 populates exact page numbers.
    let toc_start_page = if ir.include_toc {
        let heading_count: usize = ir
            .sections
            .iter()
            .flat_map(|s| s.blocks.iter())
            .filter(|b| matches!(b, DocBlock::Heading { level, .. } if *level <= 2))
            .count();
        let entries_per_page =
            ((ctx.top_y - ctx.bottom_y - 44.0) / 18.0).floor().max(10.0) as usize;
        let toc_pages = heading_count.div_ceil(entries_per_page).max(1);
        let start = ctx.pages.len();
        for _ in 0..toc_pages {
            ctx.new_page(false);
        }
        Some((start, toc_pages))
    } else {
        None
    };

    // 3. Layout body chapters
    ctx.new_page(false);
    for sec in &ir.sections {
        for block in &sec.blocks {
            match block {
                DocBlock::Heading {
                    level,
                    number,
                    text,
                    ..
                } => {
                    let (font_sz, before, after, color) = match *level {
                        1 => (15.5, 14.0, 8.0, primary),
                        2 => (12.5, 10.0, 5.0, accent),
                        _ => (10.5, 8.0, 4.0, (51, 65, 85)),
                    };
                    // Keep-with-next reserve (heading + at least ~42pt of following content)
                    ctx.ensure_space(before + font_sz + after + 42.0);
                    ctx.cur_y -= before;
                    let page_idx = ctx.pages.len() - 1;
                    let heading_y = ctx.cur_y;
                    let full = if number.is_empty() {
                        text.clone()
                    } else {
                        format!("{number}. {text}")
                    };
                    if *level <= 2 {
                        ctx.toc_entries.push(TocEntry {
                            level: *level,
                            label: full.clone(),
                            page_idx,
                            y_pt: heading_y,
                        });
                    }
                    let lines = wrap_text(&full, font_sz, TextStyle::Bold, ctx.content_w);
                    for l in &lines {
                        ctx.cur_y -= font_sz + 2.0;
                        ctx.draw_text_line(
                            ctx.margin,
                            ctx.cur_y,
                            l,
                            font_sz,
                            TextStyle::Bold,
                            color,
                        );
                    }
                    if *level == 1 {
                        ctx.cur_y -= 3.0;
                        ctx.draw_line(
                            ctx.margin,
                            ctx.cur_y,
                            ctx.margin + ctx.content_w,
                            ctx.cur_y,
                            primary,
                            1.0,
                        );
                    }
                    ctx.cur_y -= after;
                }
                DocBlock::Paragraph { text, bold, italic } => {
                    let style = if *bold {
                        TextStyle::Bold
                    } else if *italic {
                        TextStyle::Italic
                    } else {
                        TextStyle::Regular
                    };
                    let lines = wrap_text(text, 9.5, style, ctx.content_w);
                    for l in &lines {
                        ctx.ensure_space(13.5);
                        ctx.cur_y -= 13.0;
                        ctx.draw_text_line(ctx.margin, ctx.cur_y, l, 9.5, style, (30, 41, 59));
                    }
                    ctx.cur_y -= 5.0;
                }
                DocBlock::BulletList { items } => {
                    for it in items {
                        let lines = wrap_text(it, 9.5, TextStyle::Regular, ctx.content_w - 14.0);
                        for (idx, l) in lines.iter().enumerate() {
                            ctx.ensure_space(13.5);
                            ctx.cur_y -= 13.0;
                            if idx == 0 {
                                ctx.draw_text_line(
                                    ctx.margin + 4.0,
                                    ctx.cur_y,
                                    "•",
                                    9.5,
                                    TextStyle::Bold,
                                    accent,
                                );
                            }
                            ctx.draw_text_line(
                                ctx.margin + 14.0,
                                ctx.cur_y,
                                l,
                                9.5,
                                TextStyle::Regular,
                                (30, 41, 59),
                            );
                        }
                    }
                    ctx.cur_y -= 5.0;
                }
                DocBlock::KpiGrid { items } => {
                    if items.is_empty() {
                        continue;
                    }
                    let card_h = 40.0;
                    ctx.ensure_space(card_h + 8.0);
                    let gap = 6.0;
                    let n = items.len() as f32;
                    let card_w = (ctx.content_w - gap * (n - 1.0)) / n;
                    let y = ctx.cur_y - card_h;
                    for (i, k) in items.iter().enumerate() {
                        let x = ctx.margin + (i as f32) * (card_w + gap);
                        let (bg, fg) = tone_pdf_rgb(k.tone);
                        ctx.draw_rect_fill(x, y, card_w, card_h, bg);
                        ctx.draw_rect_stroke(x, y, card_w, card_h, (203, 213, 225), 0.5);
                        let lbl =
                            truncate_to_width(&k.label, 7.5, TextStyle::Regular, card_w - 10.0);
                        let val = truncate_to_width(&k.value, 10.5, TextStyle::Bold, card_w - 10.0);
                        ctx.draw_text_line(
                            x + 6.0,
                            y + card_h - 13.0,
                            &lbl,
                            7.5,
                            TextStyle::Regular,
                            (71, 85, 105),
                        );
                        ctx.draw_text_line(x + 6.0, y + 10.0, &val, 10.5, TextStyle::Bold, fg);
                    }
                    ctx.cur_y = y - 10.0;
                }
                DocBlock::Callout { title, body, tone } => {
                    let (bg, fg) = tone_pdf_rgb(*tone);
                    let body_lines = wrap_text(body, 9.0, TextStyle::Regular, ctx.content_w - 20.0);
                    let box_h = 22.0 + (body_lines.len() as f32) * 12.5 + 8.0;
                    ctx.ensure_space(box_h + 6.0);
                    let y = ctx.cur_y - box_h;
                    ctx.draw_rect_fill(ctx.margin, y, ctx.content_w, box_h, bg);
                    ctx.draw_rect_fill(ctx.margin, y, 3.5, box_h, fg);
                    ctx.draw_rect_stroke(ctx.margin, y, ctx.content_w, box_h, (203, 213, 225), 0.4);
                    ctx.draw_text_line(
                        ctx.margin + 10.0,
                        ctx.cur_y - 15.0,
                        title,
                        9.5,
                        TextStyle::Bold,
                        fg,
                    );
                    let mut ly = ctx.cur_y - 28.0;
                    for l in &body_lines {
                        ctx.draw_text_line(
                            ctx.margin + 10.0,
                            ly,
                            l,
                            9.0,
                            TextStyle::Regular,
                            (30, 41, 59),
                        );
                        ly -= 12.5;
                    }
                    ctx.cur_y = y - 8.0;
                }
                DocBlock::Table {
                    headers,
                    rows,
                    col_weights,
                } => {
                    render_pdf_table(&mut ctx, headers, rows, col_weights, primary);
                }
                DocBlock::Figure(fig) => {
                    let (fw, fh) = ctx
                        .vector_forms
                        .get(&fig.number)
                        .map(|f| (f.width, f.height))
                        .unwrap_or((fig.width.max(1.0), fig.height.max(1.0)));
                    let max_h = (ctx.top_y - ctx.bottom_y - 44.0).min(420.0);
                    let scale = (ctx.content_w / fw).min(max_h / fh).min(1.0);
                    let dw = fw * scale;
                    let dh = fh * scale;
                    ctx.ensure_space(dh + 28.0);
                    let fx = ctx.margin + (ctx.content_w - dw) * 0.5;
                    let fy = ctx.cur_y - dh;
                    ctx.draw_rect_stroke(
                        fx - 2.0,
                        fy - 2.0,
                        dw + 4.0,
                        dh + 4.0,
                        (226, 232, 240),
                        0.5,
                    );
                    if ctx.vector_forms.contains_key(&fig.number) {
                        let fnum = fig.number;
                        let ops = ctx.cur_ops();
                        let _ = writeln!(
                            ops,
                            "q {scale:.5} 0 0 {scale:.5} {fx:.2} {fy:.2} cm /Fig{fnum} Do Q"
                        );
                    }
                    let cap_y = fy - 14.0;
                    let cap_w = estimate_text_width(&fig.caption, 8.5, TextStyle::Italic);
                    let cap_x = (ctx.margin + (ctx.content_w - cap_w) * 0.5).max(ctx.margin);
                    ctx.draw_text_line(
                        cap_x,
                        cap_y,
                        &fig.caption,
                        8.5,
                        TextStyle::Italic,
                        (71, 85, 105),
                    );
                    ctx.cur_y = cap_y - 12.0;
                }
                DocBlock::PageBreak => {
                    ctx.new_page(false);
                }
            }
        }
    }

    // 4. Pass 2 — Populate reserved TOC page(s) with exact page numbers & clickable `/Link` rects
    if let Some((toc_first_idx, toc_page_count)) = toc_start_page {
        let toc_entries: Vec<(u8, String, usize, f32)> = ctx
            .toc_entries
            .iter()
            .map(|e| (e.level, e.label.clone(), e.page_idx, e.y_pt))
            .collect();
        let mut p_offset = 0usize;
        let mut cur_y = ctx.top_y;

        // Draw TOC title on first TOC page
        let toc_title = labels.toc;
        {
            let target_page = toc_first_idx;
            let orig_len = ctx.pages.len();
            let mut temp = std::mem::replace(&mut ctx.pages[target_page], PdfPageBuf::new(false));
            std::mem::swap(&mut temp, &mut ctx.pages[orig_len - 1]);
            // Render TOC title into `pages[orig_len - 1]` (temporarily swapped)
            cur_y -= 16.0;
            ctx.draw_text_line(ctx.margin, cur_y, toc_title, 16.0, TextStyle::Bold, primary);
            cur_y -= 6.0;
            ctx.draw_line(
                ctx.margin,
                cur_y,
                ctx.margin + ctx.content_w,
                cur_y,
                primary,
                1.0,
            );
            cur_y -= 16.0;
            std::mem::swap(&mut temp, &mut ctx.pages[orig_len - 1]);
            ctx.pages[target_page] = temp;
        }

        for (level, label, target_page_idx, target_y) in toc_entries {
            if cur_y - 16.0 < ctx.bottom_y && p_offset + 1 < toc_page_count {
                p_offset += 1;
                cur_y = ctx.top_y - 16.0;
            }
            let toc_page = toc_first_idx + p_offset;
            let orig_len = ctx.pages.len();
            let mut temp = std::mem::replace(&mut ctx.pages[toc_page], PdfPageBuf::new(false));
            std::mem::swap(&mut temp, &mut ctx.pages[orig_len - 1]);

            let indent = if level == 1 { 0.0 } else { 14.0 };
            let style = if level == 1 {
                TextStyle::Bold
            } else {
                TextStyle::Regular
            };
            let page_str = format!("{}", target_page_idx + 1);
            let pg_w = estimate_text_width(&page_str, 9.5, TextStyle::Regular);
            let max_lbl_w = (ctx.content_w - indent - pg_w - 18.0).max(60.0);
            let lbl = truncate_to_width(&label, 9.5, style, max_lbl_w);
            let lbl_w = estimate_text_width(&lbl, 9.5, style);

            ctx.draw_text_line(
                ctx.margin + indent,
                cur_y,
                &lbl,
                9.5,
                style,
                if level == 1 { primary } else { (51, 65, 85) },
            );
            // Subtle dotted leader line
            let dot_x1 = ctx.margin + indent + lbl_w + 6.0;
            let dot_x2 = ctx.margin + ctx.content_w - pg_w - 6.0;
            if dot_x2 > dot_x1 + 8.0 {
                let ops = ctx.cur_ops();
                let _ = writeln!(
                    ops,
                    "q 0.75 0.80 0.86 RG 0.5 w [1 3] 0 d {dot_x1:.2} {:.2} m {dot_x2:.2} {:.2} l S Q",
                    cur_y + 2.0,
                    cur_y + 2.0
                );
            }
            ctx.draw_text_line(
                ctx.margin + ctx.content_w - pg_w,
                cur_y,
                &page_str,
                9.5,
                TextStyle::Regular,
                (71, 85, 105),
            );
            ctx.pages[orig_len - 1].links.push(PageLink {
                rect: [
                    ctx.margin + indent,
                    cur_y - 3.0,
                    ctx.margin + ctx.content_w,
                    cur_y + 11.0,
                ],
                target_page_idx,
                target_y,
            });
            cur_y -= 17.0;

            std::mem::swap(&mut temp, &mut ctx.pages[orig_len - 1]);
            ctx.pages[toc_page] = temp;
        }
    }

    // 5. Pass 2 — Stamp running headers & footers (`Page X / Y`) on all non-cover pages
    let total_pages = ctx.pages.len();
    for p_idx in 0..total_pages {
        if ctx.pages[p_idx].is_cover {
            continue;
        }
        let header_txt = spec
            .page
            .header
            .replace("{title}", &ir.metadata.title)
            .replace("{doc_id}", &ir.metadata.doc_id)
            .replace("{version}", &ir.metadata.version)
            .replace("{project}", &ir.metadata.project_name);
        let footer_txt = spec
            .page
            .footer
            .replace("{title}", &ir.metadata.title)
            .replace("{doc_id}", &ir.metadata.doc_id)
            .replace("{version}", &ir.metadata.version)
            .replace("{project}", &ir.metadata.project_name)
            .replace("{page}", &(p_idx + 1).to_string())
            .replace("{pages}", &total_pages.to_string());

        let orig_len = ctx.pages.len();
        let mut temp = std::mem::replace(&mut ctx.pages[p_idx], PdfPageBuf::new(false));
        std::mem::swap(&mut temp, &mut ctx.pages[orig_len - 1]);

        let hdr_y = ctx.page_h - ctx.margin + 4.0;
        let hdr_trunc = truncate_to_width(&header_txt, 8.0, TextStyle::Regular, ctx.content_w);
        let hdr_w = estimate_text_width(&hdr_trunc, 8.0, TextStyle::Regular);
        ctx.draw_text_line(
            ctx.margin + ctx.content_w - hdr_w,
            hdr_y,
            &hdr_trunc,
            8.0,
            TextStyle::Regular,
            (100, 116, 139),
        );
        ctx.draw_line(
            ctx.margin,
            hdr_y - 4.0,
            ctx.margin + ctx.content_w,
            hdr_y - 4.0,
            (203, 213, 225),
            0.5,
        );

        let ftr_y = ctx.margin - 8.0;
        ctx.draw_line(
            ctx.margin,
            ftr_y + 11.0,
            ctx.margin + ctx.content_w,
            ftr_y + 11.0,
            (203, 213, 225),
            0.5,
        );
        let ftr_trunc = truncate_to_width(&footer_txt, 8.0, TextStyle::Regular, ctx.content_w);
        let ftr_w = estimate_text_width(&ftr_trunc, 8.0, TextStyle::Regular);
        ctx.draw_text_line(
            ctx.margin + ctx.content_w - ftr_w,
            ftr_y,
            &ftr_trunc,
            8.0,
            TextStyle::Regular,
            (100, 116, 139),
        );

        std::mem::swap(&mut temp, &mut ctx.pages[orig_len - 1]);
        ctx.pages[p_idx] = temp;
    }

    // 6. Serialize PDF 1.4 binary with FlateDecode streams, Form XObjects, Outlines, Links & xref
    Ok(serialize_pdf_document(&ctx))
}

fn render_pdf_table(
    ctx: &mut PdfLayoutCtx<'_>,
    headers: &[String],
    rows: &[Vec<TableCell>],
    col_weights: &[f32],
    primary: (u8, u8, u8),
) {
    let ncols = headers.len().max(1);
    let weights: Vec<f32> = if col_weights.len() == ncols {
        col_weights.to_vec()
    } else {
        vec![1.0; ncols]
    };
    let w_sum: f32 = weights.iter().sum::<f32>().max(1.0);
    let col_widths: Vec<f32> = weights
        .iter()
        .map(|w| ctx.content_w * (*w / w_sum))
        .collect();

    let header_wrapped: Vec<Vec<String>> = headers
        .iter()
        .enumerate()
        .map(|(i, h)| wrap_text(h, 8.5, TextStyle::Bold, (col_widths[i] - 8.0).max(20.0)))
        .collect();
    let header_lines = header_wrapped.iter().map(Vec::len).max().unwrap_or(1);
    let header_h = 8.0 + (header_lines as f32) * 11.0;

    let draw_header = |ctx: &mut PdfLayoutCtx<'_>| {
        let hy = ctx.cur_y - header_h;
        ctx.draw_rect_fill(ctx.margin, hy, ctx.content_w, header_h, primary);
        let mut x = ctx.margin;
        for (i, lines) in header_wrapped.iter().enumerate() {
            let mut ly = ctx.cur_y - 12.0;
            for l in lines {
                ctx.draw_text_line(x + 4.0, ly, l, 8.5, TextStyle::Bold, (255, 255, 255));
                ly -= 11.0;
            }
            x += col_widths[i];
        }
        ctx.cur_y = hy;
    };

    ctx.ensure_space(header_h + 24.0);
    draw_header(ctx);

    for (r_idx, row) in rows.iter().enumerate() {
        let wrapped: Vec<Vec<String>> = (0..ncols)
            .map(|c| {
                let txt = row.get(c).map(|cell| cell.text.as_str()).unwrap_or("");
                let style = if row.get(c).is_some_and(|cell| cell.bold) {
                    TextStyle::Bold
                } else {
                    TextStyle::Regular
                };
                wrap_text(txt, 8.0, style, (col_widths[c] - 8.0).max(20.0))
            })
            .collect();
        let max_lines = wrapped.iter().map(Vec::len).max().unwrap_or(1);
        let row_h = 8.0 + (max_lines as f32) * 10.5;

        if ctx.cur_y - row_h < ctx.bottom_y {
            ctx.new_page(false);
            draw_header(ctx);
        }

        let ry = ctx.cur_y - row_h;
        let zebra = if r_idx % 2 == 1 {
            (248, 250, 252)
        } else {
            (255, 255, 255)
        };
        ctx.draw_rect_fill(ctx.margin, ry, ctx.content_w, row_h, zebra);

        let mut x = ctx.margin;
        for (c, lines) in wrapped.iter().enumerate() {
            let cw = col_widths[c];
            let cell = row.get(c);
            let tone = cell.map(|cl| cl.tone).unwrap_or(Tone::Neutral);
            let style = if cell.is_some_and(|cl| cl.bold) {
                TextStyle::Bold
            } else {
                TextStyle::Regular
            };
            let fg = if tone != Tone::Neutral {
                let (tbg, tfg) = tone_pdf_rgb(tone);
                ctx.draw_rect_fill(x + 0.5, ry + 0.5, cw - 1.0, row_h - 1.0, tbg);
                tfg
            } else {
                (30, 41, 59)
            };
            let mut ly = ctx.cur_y - 11.5;
            for l in lines {
                ctx.draw_text_line(x + 4.0, ly, l, 8.0, style, fg);
                ly -= 10.5;
            }
            x += cw;
        }
        ctx.draw_rect_stroke(ctx.margin, ry, ctx.content_w, row_h, (226, 232, 240), 0.4);
        ctx.cur_y = ry;
    }
    ctx.cur_y -= 10.0;
}

fn serialize_pdf_document(ctx: &PdfLayoutCtx<'_>) -> Vec<u8> {
    let mut objects: Vec<Vec<u8>> = Vec::new();
    let alloc = |objs: &mut Vec<Vec<u8>>| -> usize {
        objs.push(Vec::new());
        objs.len() // 1-based PDF object number
    };

    let catalog_id = alloc(&mut objects);
    let pages_id = alloc(&mut objects);
    let info_id = alloc(&mut objects);

    // Base Latin Type1 fonts
    let f1_id = alloc(&mut objects);
    objects[f1_id - 1] =
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_vec();
    let f2_id = alloc(&mut objects);
    objects[f2_id - 1] =
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>"
            .to_vec();
    let f3_id = alloc(&mut objects);
    objects[f3_id - 1] = b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Oblique /Encoding /WinAnsiEncoding >>".to_vec();
    let f4_id = alloc(&mut objects);
    objects[f4_id - 1] =
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Courier /Encoding /WinAnsiEncoding >>".to_vec();

    // Optional CJK Type0 CIDFonts (Korean / Japanese / Simplified Chinese)
    let mut font_res = format!("/F1 {f1_id} 0 R /F2 {f2_id} 0 R /F3 {f3_id} 0 R /F4 {f4_id} 0 R");
    let cjk_specs = [
        (
            ctx.used_cjk[0],
            "F5",
            "HYGoThic-Medium",
            "UniKS-UTF16-H",
            "Korea1",
            2,
        ),
        (
            ctx.used_cjk[1],
            "F6",
            "HeiseiKakuGo-W5",
            "UniJIS-UTF16-H",
            "Japan1",
            6,
        ),
        (
            ctx.used_cjk[2],
            "F7",
            "STSong-Light",
            "UniGB-UTF16-H",
            "GB1",
            5,
        ),
    ];
    for (enabled, fname, base, enc, ordering, supp) in cjk_specs {
        if !enabled {
            continue;
        }
        let desc_id = alloc(&mut objects);
        objects[desc_id - 1] = format!(
            "<< /Type /FontDescriptor /FontName /{base} /Flags 4 \
             /FontBBox [-100 -250 1100 950] /ItalicAngle 0 /Ascent 880 /Descent -120 \
             /CapHeight 730 /StemV 80 >>"
        )
        .into_bytes();
        let cid_id = alloc(&mut objects);
        objects[cid_id - 1] = format!(
            "<< /Type /Font /Subtype /CIDFontType0 /BaseFont /{base} \
             /CIDSystemInfo << /Registry (Adobe) /Ordering ({ordering}) /Supplement {supp} >> \
             /FontDescriptor {desc_id} 0 R /DW 1000 >>"
        )
        .into_bytes();
        let t0_id = alloc(&mut objects);
        objects[t0_id - 1] = format!(
            "<< /Type /Font /Subtype /Type0 /BaseFont /{base}-{enc} \
             /Encoding /{enc} /DescendantFonts [{cid_id} 0 R] >>"
        )
        .into_bytes();
        let _ = write!(font_res, " /{fname} {t0_id} 0 R");
    }

    // XObjects: Vector Diagram Form XObjects + optional PNG Logo Image XObject
    let mut xobj_res = String::new();
    for (&fig_num, form) in &ctx.vector_forms {
        let compressed = zlib_compress(&form.stream_bytes);
        let fid = alloc(&mut objects);
        let mut obj = format!(
            "<< /Type /XObject /Subtype /Form /BBox [0 0 {:.3} {:.3}] \
             /Filter /FlateDecode /Length {} >>\nstream\n",
            form.width,
            form.height,
            compressed.len()
        )
        .into_bytes();
        obj.extend_from_slice(&compressed);
        obj.extend_from_slice(b"\nendstream");
        objects[fid - 1] = obj;
        let _ = write!(xobj_res, " /Fig{fig_num} {fid} 0 R");
    }
    if let Some(ref logo) = ctx.logo_rgb {
        let compressed = zlib_compress(&logo.rgb);
        let lid = alloc(&mut objects);
        let mut obj = format!(
            "<< /Type /XObject /Subtype /Image /Width {} /Height {} \
             /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream\n",
            logo.width,
            logo.height,
            compressed.len()
        )
        .into_bytes();
        obj.extend_from_slice(&compressed);
        obj.extend_from_slice(b"\nendstream");
        objects[lid - 1] = obj;
        let _ = write!(xobj_res, " /Logo {lid} 0 R");
    }

    let resources_id = alloc(&mut objects);
    objects[resources_id - 1] = if xobj_res.is_empty() {
        format!("<< /Font << {font_res} >> >>").into_bytes()
    } else {
        format!("<< /Font << {font_res} >> /XObject <<{xobj_res} >> >>").into_bytes()
    };

    // Pre-allocate Page object IDs so links & outlines can target exact Page object numbers
    let page_ids: Vec<usize> = (0..ctx.pages.len()).map(|_| alloc(&mut objects)).collect();

    for (idx, page) in ctx.pages.iter().enumerate() {
        let compressed = zlib_compress(page.ops.as_bytes());
        let stream_id = alloc(&mut objects);
        let mut s_obj = format!(
            "<< /Filter /FlateDecode /Length {} >>\nstream\n",
            compressed.len()
        )
        .into_bytes();
        s_obj.extend_from_slice(&compressed);
        s_obj.extend_from_slice(b"\nendstream");
        objects[stream_id - 1] = s_obj;

        let mut annot_ids = Vec::new();
        for link in &page.links {
            if let Some(&target_pid) = page_ids.get(link.target_page_idx) {
                let aid = alloc(&mut objects);
                objects[aid - 1] = format!(
                    "<< /Type /Annot /Subtype /Link /Rect [{:.2} {:.2} {:.2} {:.2}] \
                     /Border [0 0 0] /Dest [{target_pid} 0 R /XYZ 0 {:.2} 0] >>",
                    link.rect[0], link.rect[1], link.rect[2], link.rect[3], link.target_y
                )
                .into_bytes();
                annot_ids.push(aid);
            }
        }
        let annots_part = if annot_ids.is_empty() {
            String::new()
        } else {
            let refs = annot_ids
                .iter()
                .map(|a| format!("{a} 0 R"))
                .collect::<Vec<_>>()
                .join(" ");
            format!(" /Annots [{refs}]")
        };

        objects[page_ids[idx] - 1] = format!(
            "<< /Type /Page /Parent {pages_id} 0 R \
             /MediaBox [0 0 {:.2} {:.2}] /Resources {resources_id} 0 R \
             /Contents {stream_id} 0 R{annots_part} >>",
            ctx.page_w, ctx.page_h
        )
        .into_bytes();
    }

    let kids_str = page_ids
        .iter()
        .map(|p| format!("{p} 0 R"))
        .collect::<Vec<_>>()
        .join(" ");
    objects[pages_id - 1] = format!(
        "<< /Type /Pages /Kids [{kids_str}] /Count {} >>",
        page_ids.len()
    )
    .into_bytes();

    // PDF Outlines (Sidebar Bookmarks) with UTF-16BE BOM titles for full CJK & Unicode
    let outline_part = if !ctx.toc_entries.is_empty() {
        let outlines_root = alloc(&mut objects);
        let item_ids: Vec<usize> = ctx
            .toc_entries
            .iter()
            .map(|_| alloc(&mut objects))
            .collect();
        for (i, entry) in ctx.toc_entries.iter().enumerate() {
            let target_pid = page_ids.get(entry.page_idx).copied().unwrap_or(page_ids[0]);
            let prev = if i > 0 {
                format!(" /Prev {} 0 R", item_ids[i - 1])
            } else {
                String::new()
            };
            let next = if i + 1 < item_ids.len() {
                format!(" /Next {} 0 R", item_ids[i + 1])
            } else {
                String::new()
            };
            objects[item_ids[i] - 1] = format!(
                "<< /Title {} /Parent {outlines_root} 0 R{prev}{next} \
                 /Dest [{target_pid} 0 R /XYZ 0 {:.2} 0] >>",
                encode_pdf_unicode_string(&entry.label),
                entry.y_pt
            )
            .into_bytes();
        }
        objects[outlines_root - 1] = format!(
            "<< /Type /Outlines /First {} 0 R /Last {} 0 R /Count {} >>",
            item_ids[0],
            item_ids[item_ids.len() - 1],
            item_ids.len()
        )
        .into_bytes();
        format!(" /Outlines {outlines_root} 0 R /PageMode /UseOutlines")
    } else {
        String::new()
    };

    objects[catalog_id - 1] =
        format!("<< /Type /Catalog /Pages {pages_id} 0 R{outline_part} >>").into_bytes();

    objects[info_id - 1] = format!(
        "<< /Title {} /Author {} /Producer (Syssur DocGen Pure-Rust PDF 1.4) >>",
        encode_pdf_unicode_string(&ctx.ir.metadata.title),
        encode_pdf_unicode_string(&ctx.ir.metadata.author)
    )
    .into_bytes();

    // Write final binary PDF 1.4 with byte-accurate xref table
    let mut pdf: Vec<u8> = Vec::with_capacity(32 * 1024);
    pdf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
    let mut offsets = Vec::with_capacity(objects.len());
    for (idx, body) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        let obj_num = idx + 1;
        let _ = writeln!(pdf_buf_writer(&mut pdf), "{obj_num} 0 obj");
        pdf.extend_from_slice(body);
        pdf.extend_from_slice(b"\nendobj\n");
    }

    let xref_offset = pdf.len();
    let _ = writeln!(pdf_buf_writer(&mut pdf), "xref\n0 {}", objects.len() + 1);
    pdf.extend_from_slice(b"0000000000 65535 f \n");
    for off in &offsets {
        let _ = writeln!(pdf_buf_writer(&mut pdf), "{off:010} 00000 n ");
    }
    let _ = write!(
        pdf_buf_writer(&mut pdf),
        "trailer\n<< /Size {} /Root {catalog_id} 0 R /Info {info_id} 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
        objects.len() + 1
    );
    pdf
}

struct VecWriter<'a>(&'a mut Vec<u8>);
impl<'a> std::fmt::Write for VecWriter<'a> {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        self.0.extend_from_slice(s.as_bytes());
        Ok(())
    }
}
fn pdf_buf_writer(buf: &mut Vec<u8>) -> VecWriter<'_> {
    VecWriter(buf)
}

fn zlib_compress(data: &[u8]) -> Vec<u8> {
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    let _ = enc.write_all(data);
    enc.finish().unwrap_or_else(|_| data.to_vec())
}

fn tone_pdf_rgb(tone: Tone) -> ((u8, u8, u8), (u8, u8, u8)) {
    match tone {
        Tone::Neutral => ((248, 250, 252), (30, 41, 59)),
        Tone::Info => ((239, 246, 255), (29, 78, 216)),
        Tone::Success => ((236, 253, 245), (4, 120, 87)),
        Tone::Warning => ((255, 251, 235), (180, 83, 9)),
        Tone::Danger => ((254, 242, 242), (185, 28, 28)),
    }
}

fn classify_cjk_char(c: char, default_cjk: CjkFontKind) -> Option<CjkFontKind> {
    let u = c as u32;
    if (0xAC00..=0xD7AF).contains(&u)
        || (0x1100..=0x11FF).contains(&u)
        || (0x3130..=0x318F).contains(&u)
    {
        Some(CjkFontKind::Korean)
    } else if (0x3040..=0x30FF).contains(&u) || (0x31F0..=0x31FF).contains(&u) {
        Some(CjkFontKind::Japanese)
    } else if (0x4E00..=0x9FFF).contains(&u)
        || (0x3400..=0x4DBF).contains(&u)
        || (0x3000..=0x303F).contains(&u)
        || (0xFF00..=0xFFEF).contains(&u)
    {
        Some(default_cjk)
    } else {
        None
    }
}

fn split_script_runs(text: &str, default_cjk: CjkFontKind) -> Vec<(bool, CjkFontKind, String)> {
    let mut runs: Vec<(bool, CjkFontKind, String)> = Vec::new();
    for ch in text.chars() {
        let cjk = classify_cjk_char(ch, default_cjk);
        let (is_cjk, kind) = match cjk {
            Some(k) => (true, k),
            None => (false, default_cjk),
        };
        if let Some(last) = runs.last_mut() {
            if last.0 == is_cjk && (!is_cjk || last.1 == kind) {
                last.2.push(ch);
                continue;
            }
        }
        runs.push((is_cjk, kind, ch.to_string()));
    }
    runs
}

fn char_width_em(c: char, style: TextStyle) -> f32 {
    if classify_cjk_char(c, CjkFontKind::Japanese).is_some() {
        return 1.0;
    }
    let bold_factor = if style == TextStyle::Bold { 1.06 } else { 1.0 };
    let base = match c {
        ' ' => 0.28,
        'i' | 'l' | '!' | '|' | '.' | ',' | ':' | ';' | '\'' | 'I' | 'j' | 't' | 'f' | 'r' => 0.30,
        'm' | 'w' | 'M' | 'W' | '@' | '%' => 0.86,
        'A'..='Z' => 0.68,
        '0'..='9' => 0.56,
        _ => 0.54,
    };
    base * bold_factor
}

fn estimate_text_width(s: &str, size: f32, style: TextStyle) -> f32 {
    s.chars().map(|c| char_width_em(c, style) * size).sum()
}

fn truncate_to_width(s: &str, size: f32, style: TextStyle, max_w: f32) -> String {
    if estimate_text_width(s, size, style) <= max_w {
        return s.to_string();
    }
    let ell_w = estimate_text_width("...", size, style);
    let mut out = String::new();
    let mut cur = 0.0f32;
    for ch in s.chars() {
        let cw = char_width_em(ch, style) * size;
        if cur + cw + ell_w > max_w {
            break;
        }
        out.push(ch);
        cur += cw;
    }
    out.push_str("...");
    out
}

/// CJK + Latin aware word/character line wrapper.
fn wrap_text(text: &str, size: f32, style: TextStyle, max_w: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for raw_para in text.split('\n') {
        if raw_para.trim().is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut cur = String::new();
        let mut cur_w = 0.0f32;
        let mut token = String::new();
        let mut token_w = 0.0f32;

        let flush_token = |token: &mut String,
                           token_w: &mut f32,
                           cur: &mut String,
                           cur_w: &mut f32,
                           lines: &mut Vec<String>| {
            if token.is_empty() {
                return;
            }
            if !cur.is_empty() && *cur_w + *token_w > max_w {
                lines.push(cur.trim_end().to_string());
                cur.clear();
                *cur_w = 0.0;
                let trimmed = token.trim_start();
                *token = trimmed.to_string();
                *token_w = estimate_text_width(token, size, style);
            }
            // Hard-break oversized single words (e.g. long qualified SysML paths)
            if *token_w > max_w {
                for ch in token.chars() {
                    let cw = char_width_em(ch, style) * size;
                    if !cur.is_empty() && *cur_w + cw > max_w {
                        lines.push(std::mem::take(cur));
                        *cur_w = 0.0;
                    }
                    cur.push(ch);
                    *cur_w += cw;
                }
            } else {
                cur.push_str(token);
                *cur_w += *token_w;
            }
            token.clear();
            *token_w = 0.0;
        };

        for ch in raw_para.chars() {
            let cw = char_width_em(ch, style) * size;
            if classify_cjk_char(ch, CjkFontKind::Japanese).is_some() {
                flush_token(&mut token, &mut token_w, &mut cur, &mut cur_w, &mut lines);
                if !cur.is_empty() && cur_w + cw > max_w {
                    lines.push(cur.trim_end().to_string());
                    cur.clear();
                    cur_w = 0.0;
                }
                cur.push(ch);
                cur_w += cw;
            } else if ch.is_whitespace() {
                flush_token(&mut token, &mut token_w, &mut cur, &mut cur_w, &mut lines);
                if !cur.is_empty() && cur_w + cw <= max_w {
                    cur.push(' ');
                    cur_w += cw;
                }
            } else {
                token.push(ch);
                token_w += cw;
            }
        }
        flush_token(&mut token, &mut token_w, &mut cur, &mut cur_w, &mut lines);
        if !cur.is_empty() {
            lines.push(cur.trim_end().to_string());
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn encode_utf16be_hex(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 4 + 2);
    out.push('<');
    for u in s.encode_utf16() {
        let _ = write!(out, "{u:04X}");
    }
    out.push('>');
    out
}

fn encode_pdf_unicode_string(s: &str) -> String {
    if s.is_ascii() {
        format!("({})", encode_winansi_pdf_literal(s))
    } else {
        let mut out = String::with_capacity(s.len() * 4 + 6);
        out.push_str("<FEFF");
        for u in s.encode_utf16() {
            let _ = write!(out, "{u:04X}");
        }
        out.push('>');
        out
    }
}

/// Encodes a Latin string into a PDF literal string using Windows-1252 (`WinAnsiEncoding`).
fn encode_winansi_pdf_literal(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        let byte = char_to_winansi(ch);
        match byte {
            b'(' => out.push_str("\\("),
            b')' => out.push_str("\\)"),
            b'\\' => out.push_str("\\\\"),
            0x20..=0x7E => out.push(byte as char),
            b => {
                let _ = write!(out, "\\{b:03o}");
            }
        }
    }
    out
}

fn char_to_winansi(c: char) -> u8 {
    let u = c as u32;
    if (0x20..=0x7E).contains(&u) || (0xA0..=0xFF).contains(&u) {
        return u as u8;
    }
    match c {
        '€' => 0x80,
        '‚' => 0x82,
        '„' => 0x84,
        '…' => 0x85,
        '†' => 0x86,
        '‡' => 0x87,
        '‰' => 0x89,
        'Š' => 0x8A,
        '‹' | '›' => b'>',
        'Œ' => 0x8C,
        'Ž' => 0x8E,
        '‘' => 0x91,
        '’' => 0x92,
        '“' => 0x93,
        '”' => 0x94,
        '•' => 0x95,
        '–' => 0x96,
        '—' => 0x97,
        '™' => 0x99,
        'š' => 0x9A,
        'œ' => 0x9C,
        'ž' => 0x9E,
        'Ÿ' => 0x9F,
        '→' | '⇒' => b'>',
        '←' => b'<',
        '≥' => b'>',
        '≤' => b'<',
        _ => b'?',
    }
}

/// Lightweight pure-Rust PNG decoder for optional user-uploaded logos (8-bit RGB / RGBA / Grayscale, non-interlaced),
/// compositing alpha onto white so logos embed cleanly into PDF `/DeviceRGB` XObjects.
fn decode_png_to_rgb(bytes: &[u8]) -> Option<DecodedRgbImage> {
    const SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if bytes.len() < 33 || &bytes[0..8] != SIG {
        return None;
    }
    let mut pos = 8usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut bit_depth = 0u8;
    let mut color_type = 0u8;
    let mut idat = Vec::new();

    while pos + 12 <= bytes.len() {
        let len = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
            as usize;
        let ctype = &bytes[pos + 4..pos + 8];
        let data_start = pos + 8;
        let data_end = data_start.checked_add(len)?;
        if data_end + 4 > bytes.len() {
            break;
        }
        let data = &bytes[data_start..data_end];
        if ctype == b"IHDR" && data.len() >= 13 {
            width = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
            height = u32::from_be_bytes([data[4], data[5], data[6], data[7]]);
            bit_depth = data[8];
            color_type = data[9];
            if data[12] != 0 {
                return None; // interlaced not supported
            }
        } else if ctype == b"IDAT" {
            idat.extend_from_slice(data);
        } else if ctype == b"IEND" {
            break;
        }
        pos = data_end + 4;
    }

    if width == 0 || height == 0 || bit_depth != 8 {
        return None;
    }
    let bpp: usize = match color_type {
        0 => 1, // Grayscale
        2 => 3, // RGB
        6 => 4, // RGBA
        _ => return None,
    };

    let mut decoder = ZlibDecoder::new(idat.as_slice());
    let mut raw = Vec::new();
    decoder.read_to_end(&mut raw).ok()?;

    let stride = (width as usize) * bpp;
    let expected = (height as usize) * (stride + 1);
    if raw.len() < expected {
        return None;
    }

    let mut recon = vec![0u8; (height as usize) * stride];
    for y in 0..height as usize {
        let filter = raw[y * (stride + 1)];
        let src = &raw[y * (stride + 1) + 1..(y + 1) * (stride + 1)];
        let row_off = y * stride;
        for i in 0..stride {
            let a = if i >= bpp {
                recon[row_off + i - bpp]
            } else {
                0
            };
            let b = if y > 0 {
                recon[(y - 1) * stride + i]
            } else {
                0
            };
            let c = if y > 0 && i >= bpp {
                recon[(y - 1) * stride + i - bpp]
            } else {
                0
            };
            let val = match filter {
                0 => src[i],
                1 => src[i].wrapping_add(a),
                2 => src[i].wrapping_add(b),
                3 => src[i].wrapping_add(((u16::from(a) + u16::from(b)) / 2) as u8),
                4 => src[i].wrapping_add(paeth(a, b, c)),
                _ => return None,
            };
            recon[row_off + i] = val;
        }
    }

    let mut rgb = Vec::with_capacity((width as usize) * (height as usize) * 3);
    match color_type {
        0 => {
            for &g in &recon {
                rgb.extend_from_slice(&[g, g, g]);
            }
        }
        2 => rgb = recon,
        6 => {
            for &[r, g, b, a] in recon.as_chunks::<4>().0 {
                let af = f32::from(a) / 255.0;
                let blend = |ch: u8| ((f32::from(ch) * af) + 255.0 * (1.0 - af)).round() as u8;
                rgb.extend_from_slice(&[blend(r), blend(g), blend(b)]);
            }
        }
        _ => return None,
    }

    Some(DecodedRgbImage { width, height, rgb })
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let a = i32::from(a);
    let b = i32::from(b);
    let c = i32::from(c);
    let p = a + b - c;
    let pa = (p - a).abs();
    let pb = (p - b).abs();
    let pc = (p - c).abs();
    if pa <= pb && pa <= pc {
        a as u8
    } else if pb <= pc {
        b as u8
    } else {
        c as u8
    }
}
