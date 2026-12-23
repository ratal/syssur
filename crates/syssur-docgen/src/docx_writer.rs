//! Pure-Rust OOXML Word (`.docx`) writer & corporate `.docx` template merger.
//!
//! - Embeds diagrams as **native vector SVG** via Microsoft OOXML `<asvg:svgBlip>`
//!   (`{96DAC541-7B7A-43D3-8B79-37D633B846F1}`) paired with a lightweight 1x PNG fallback.
//! - Supports full UTF-8 including Korean (`ko`), Japanese (`ja`), and Chinese (`zh-CN`)
//!   with proper `<w:rFonts w:eastAsia="..."/>` and `<w:lang w:eastAsia="..."/>` bindings.
//! - Preserves corporate `.docx` styles, themes, headers/footers, and cover pages while
//!   coalescing Word's fragmented `<w:r>` runs before replacing `{{...}}` placeholders.

use crate::ir::DocumentIR;
use crate::spec::{DocumentSpec, PageOrientation};
use crate::DocGenError;
use std::fmt::Write as _;

mod blocks;
mod package;
mod template;

pub use template::inspect_docx_template_placeholders;

use blocks::{
    content_width_twips, emit_cover_page, emit_page_break, emit_section_blocks, emit_toc_block,
};
use package::{
    build_content_types_xml, build_core_props_xml, build_document_rels_xml, build_footer_xml,
    build_header_xml, build_root_rels_xml, build_settings_xml, build_styles_xml,
};

const NS_W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const NS_R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const NS_WP: &str = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";
const NS_A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const NS_PIC: &str = "http://schemas.openxmlformats.org/drawingml/2006/picture";
const NS_ASVG: &str = "http://schemas.microsoft.com/office/drawing/2016/SVG/main";
const REL_IMAGE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";

struct MediaRegistry {
    next_id: usize,
    next_docpr_id: usize,
    /// `(zip_path, bytes)`
    files: Vec<(String, Vec<u8>)>,
    /// `(rId, target_relative_to_word_dir)`
    rels: Vec<(String, String)>,
}

impl MediaRegistry {
    fn new() -> Self {
        Self {
            next_id: 1,
            next_docpr_id: 100,
            files: Vec::new(),
            rels: Vec::new(),
        }
    }

    fn add_png(&mut self, prefix: &str, png_bytes: Vec<u8>) -> String {
        let id = self.next_id;
        self.next_id += 1;
        let rid = format!("rIdSyssur{id}");
        let rel_target = format!("media/{prefix}_{id}.png");
        self.files.push((format!("word/{rel_target}"), png_bytes));
        self.rels.push((rid.clone(), rel_target));
        rid
    }

    fn add_svg(&mut self, prefix: &str, svg_bytes: Vec<u8>) -> String {
        let id = self.next_id;
        self.next_id += 1;
        let rid = format!("rIdSyssur{id}");
        let rel_target = format!("media/{prefix}_{id}.svg");
        self.files.push((format!("word/{rel_target}"), svg_bytes));
        self.rels.push((rid.clone(), rel_target));
        rid
    }

    fn next_docpr(&mut self) -> usize {
        let id = self.next_docpr_id;
        self.next_docpr_id += 1;
        id
    }
}

/// Generates a `.docx` archive — either standalone or merged into an optional corporate `.docx` template.
pub fn generate_docx(
    ir: &DocumentIR,
    spec: &DocumentSpec,
    corporate_template: Option<&[u8]>,
) -> Result<Vec<u8>, DocGenError> {
    if let Some(tpl) = corporate_template {
        template::merge_corporate_docx(ir, spec, tpl)
    } else {
        generate_standalone_docx(ir, spec)
    }
}

fn generate_standalone_docx(ir: &DocumentIR, spec: &DocumentSpec) -> Result<Vec<u8>, DocGenError> {
    let mut media = MediaRegistry::new();
    let content_width_twips = content_width_twips(spec);
    let content_width_emu = i64::from(content_width_twips) * 635;

    let mut body_xml = String::with_capacity(16 * 1024);
    if ir.include_cover {
        emit_cover_page(ir, spec, content_width_twips, &mut media, &mut body_xml);
    }
    if ir.include_toc {
        emit_toc_block(ir, &mut body_xml);
        emit_page_break(&mut body_xml);
    }
    for sec in &ir.sections {
        emit_section_blocks(
            sec,
            spec,
            content_width_twips,
            content_width_emu,
            &mut media,
            &mut body_xml,
        );
    }

    let (page_w, page_h) = spec.page.dimensions_twips();
    let margin = spec.page.margin_twips();
    let orient_attr = match spec.page.orientation {
        PageOrientation::Portrait => "",
        PageOrientation::Landscape => " w:orient=\"landscape\"",
    };
    let title_pg = if ir.include_cover { "<w:titlePg/>" } else { "" };
    let _ = write!(
        body_xml,
        "<w:sectPr>\
         <w:headerReference w:type=\"default\" r:id=\"rIdHdr1\"/>\
         <w:footerReference w:type=\"default\" r:id=\"rIdFtr1\"/>\
         <w:pgSz w:w=\"{page_w}\" w:h=\"{page_h}\"{orient_attr}/>\
         <w:pgMar w:top=\"{margin}\" w:right=\"{margin}\" w:bottom=\"{margin}\" w:left=\"{margin}\" w:header=\"720\" w:footer=\"720\" w:gutter=\"0\"/>\
         {title_pg}\
         </w:sectPr>"
    );

    let document_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <w:document xmlns:w=\"{NS_W}\" xmlns:r=\"{NS_R}\" xmlns:wp=\"{NS_WP}\" xmlns:a=\"{NS_A}\" xmlns:pic=\"{NS_PIC}\" xmlns:asvg=\"{NS_ASVG}\">\
         <w:body>{body_xml}</w:body></w:document>"
    );

    let content_types = build_content_types_xml();
    let root_rels = build_root_rels_xml();
    let doc_rels = build_document_rels_xml(&media.rels);
    let styles_xml = build_styles_xml(spec);
    let settings_xml = build_settings_xml();
    let header_xml = build_header_xml(ir, spec);
    let footer_xml = build_footer_xml(ir, spec);
    let core_xml = build_core_props_xml(ir);

    let mut owned: Vec<(String, Vec<u8>)> = vec![
        (
            "[Content_Types].xml".to_string(),
            content_types.into_bytes(),
        ),
        ("_rels/.rels".to_string(), root_rels.into_bytes()),
        ("docProps/core.xml".to_string(), core_xml.into_bytes()),
        ("word/document.xml".to_string(), document_xml.into_bytes()),
        (
            "word/_rels/document.xml.rels".to_string(),
            doc_rels.into_bytes(),
        ),
        ("word/styles.xml".to_string(), styles_xml.into_bytes()),
        ("word/settings.xml".to_string(), settings_xml.into_bytes()),
        ("word/header1.xml".to_string(), header_xml.into_bytes()),
        ("word/footer1.xml".to_string(), footer_xml.into_bytes()),
    ];
    owned.extend(media.files);

    let refs: Vec<(&str, &[u8])> = owned
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_slice()))
        .collect();
    syssur_lang::interchange::write_zip(&refs).map_err(DocGenError::ArchiveError)
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' | '\n' | '\r' => out.push(' '),
            c if (c as u32) < 0x20 => {}
            other => out.push(other),
        }
    }
    out
}
