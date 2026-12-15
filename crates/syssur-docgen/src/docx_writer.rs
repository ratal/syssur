//! Pure-Rust OOXML Word (`.docx`) writer & corporate `.docx` template merger.
//!
//! - Embeds diagrams as **native vector SVG** via Microsoft OOXML `<asvg:svgBlip>`
//!   (`{96DAC541-7B7A-43D3-8B79-37D633B846F1}`) paired with a lightweight 1x PNG fallback.
//! - Supports full UTF-8 including Korean (`ko`), Japanese (`ja`), and Chinese (`zh-CN`)
//!   with proper `<w:rFonts w:eastAsia="..."/>` and `<w:lang w:eastAsia="..."/>` bindings.
//! - Preserves corporate `.docx` styles, themes, headers/footers, and cover pages while
//!   coalescing Word's fragmented `<w:r>` runs before replacing `{{...}}` placeholders.

use crate::ir::{DocBlock, DocFigure, DocSection, DocumentIR, Tone};
use crate::spec::{DocumentSpec, PageOrientation};
use crate::DocGenError;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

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

/// Inspects a corporate `.docx` template and returns all discovered `{{...}}` placeholders
/// across `word/document.xml` and `word/header*.xml` / `word/footer*.xml`.
pub fn inspect_docx_template_placeholders(
    template_bytes: &[u8],
) -> Result<Vec<String>, DocGenError> {
    let entries =
        syssur_lang::interchange::read_zip(template_bytes).map_err(DocGenError::TemplateError)?;
    let mut found = BTreeSet::new();
    for (name, data) in &entries {
        if name == "word/document.xml"
            || (name.starts_with("word/header") && name.ends_with(".xml"))
            || (name.starts_with("word/footer") && name.ends_with(".xml"))
        {
            let text = String::from_utf8_lossy(data);
            let normalized = coalesce_placeholder_runs(&text);
            extract_placeholders_from_text(&normalized, &mut found);
        }
    }
    Ok(found.into_iter().collect())
}

fn extract_placeholders_from_text(xml: &str, out: &mut BTreeSet<String>) {
    let mut rest = xml;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        if let Some(end) = after.find("}}") {
            let key = after[..end].trim();
            if !key.is_empty() && key.len() <= 64 && !key.contains('<') && !key.contains('>') {
                out.insert(format!("{{{{{key}}}}}"));
            }
            rest = &after[end + 2..];
        } else {
            break;
        }
    }
}

/// Generates a `.docx` archive — either standalone or merged into an optional corporate `.docx` template.
pub fn generate_docx(
    ir: &DocumentIR,
    spec: &DocumentSpec,
    corporate_template: Option<&[u8]>,
) -> Result<Vec<u8>, DocGenError> {
    if let Some(tpl) = corporate_template {
        merge_corporate_docx(ir, spec, tpl)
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

fn merge_corporate_docx(
    ir: &DocumentIR,
    spec: &DocumentSpec,
    template_bytes: &[u8],
) -> Result<Vec<u8>, DocGenError> {
    let raw_entries =
        syssur_lang::interchange::read_zip(template_bytes).map_err(DocGenError::TemplateError)?;
    let mut entries: BTreeMap<String, Vec<u8>> = raw_entries.into_iter().collect();
    if !entries.contains_key("word/document.xml") {
        return Err(DocGenError::TemplateError(
            "Corporate .docx template is missing word/document.xml".to_string(),
        ));
    }

    let mut media = MediaRegistry::new();
    let content_width_twips = content_width_twips(spec);
    let content_width_emu = i64::from(content_width_twips) * 635;

    let meta_map = metadata_placeholder_map(ir);

    // Pre-render each section's OOXML + full body + TOC so any placeholder can be substituted cleanly.
    let mut section_xml_by_id: BTreeMap<String, String> = BTreeMap::new();
    let mut all_sections_xml = String::new();
    for sec in &ir.sections {
        let mut buf = String::new();
        emit_section_blocks(
            sec,
            spec,
            content_width_twips,
            content_width_emu,
            &mut media,
            &mut buf,
        );
        all_sections_xml.push_str(&buf);
        section_xml_by_id.insert(sec.id.clone(), buf);
    }
    let mut toc_xml = String::new();
    emit_toc_block(ir, &mut toc_xml);

    // 1. Replace metadata placeholders in all headers & footers
    let hf_keys: Vec<String> = entries
        .keys()
        .filter(|k| {
            (k.starts_with("word/header") || k.starts_with("word/footer")) && k.ends_with(".xml")
        })
        .cloned()
        .collect();
    for key in hf_keys {
        if let Some(bytes) = entries.get(&key) {
            let xml = String::from_utf8_lossy(bytes);
            let mut updated = coalesce_placeholder_runs(&xml);
            for (ph, val) in &meta_map {
                updated = updated.replace(ph, &xml_escape(val));
            }
            entries.insert(key, updated.into_bytes());
        }
    }

    // 2. Process word/document.xml: ensure drawing/asvg namespaces, coalesce runs, substitute
    //    metadata & block injection tags ({{toc}}, {{body}}, {{section:<id>}}).
    let doc_raw = String::from_utf8_lossy(&entries["word/document.xml"]).to_string();
    let mut doc_xml = ensure_document_namespaces(&coalesce_placeholder_runs(&doc_raw));
    for (ph, val) in &meta_map {
        doc_xml = doc_xml.replace(ph, &xml_escape(val));
    }

    let mut injected_any_section = false;
    if doc_xml.contains("{{toc}}") {
        doc_xml = replace_placeholder_paragraph(&doc_xml, "{{toc}}", &toc_xml);
    }
    let mut remaining_sections_xml = String::new();
    for sec in &ir.sections {
        let tag = format!("{{{{section:{}}}}}", sec.id);
        if doc_xml.contains(&tag) {
            if let Some(sxml) = section_xml_by_id.get(&sec.id) {
                doc_xml = replace_placeholder_paragraph(&doc_xml, &tag, sxml);
                injected_any_section = true;
            }
        } else if let Some(sxml) = section_xml_by_id.get(&sec.id) {
            remaining_sections_xml.push_str(sxml);
        }
    }

    if doc_xml.contains("{{body}}") {
        let payload = if injected_any_section {
            &remaining_sections_xml
        } else {
            &all_sections_xml
        };
        doc_xml = replace_placeholder_paragraph(&doc_xml, "{{body}}", payload);
        injected_any_section = true;
    }

    if !injected_any_section {
        // Append before final <w:sectPr> (or </w:body>) so corporate page setup stays intact.
        let inject = if ir.include_toc {
            format!("{toc_xml}{all_sections_xml}")
        } else {
            all_sections_xml
        };
        if let Some(pos) = doc_xml.rfind("<w:sectPr") {
            doc_xml.insert_str(pos, &inject);
        } else if let Some(pos) = doc_xml.rfind("</w:body>") {
            doc_xml.insert_str(pos, &inject);
        }
    }

    entries.insert("word/document.xml".to_string(), doc_xml.into_bytes());

    // 3. Merge new media relationships into word/_rels/document.xml.rels
    if !media.rels.is_empty() {
        let mut rels_xml = entries
            .get("word/_rels/document.xml.rels")
            .map(|b| String::from_utf8_lossy(b).to_string())
            .unwrap_or_else(|| {
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
                 <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
                 </Relationships>"
                    .to_string()
            });
        let mut new_rels = String::new();
        for (rid, target) in &media.rels {
            let _ = write!(
                new_rels,
                "<Relationship Id=\"{rid}\" Type=\"{REL_IMAGE}\" Target=\"{target}\"/>"
            );
        }
        if let Some(pos) = rels_xml.rfind("</Relationships>") {
            rels_xml.insert_str(pos, &new_rels);
        }
        entries.insert(
            "word/_rels/document.xml.rels".to_string(),
            rels_xml.into_bytes(),
        );
    }

    // 4. Ensure [Content_Types].xml declares png & svg default extensions
    if let Some(ct_bytes) = entries.get("[Content_Types].xml") {
        let mut ct = String::from_utf8_lossy(ct_bytes).to_string();
        if let Some(pos) = ct.rfind("</Types>") {
            let mut add = String::new();
            if !ct.contains("Extension=\"png\"") {
                add.push_str("<Default Extension=\"png\" ContentType=\"image/png\"/>");
            }
            if !ct.contains("Extension=\"svg\"") {
                add.push_str("<Default Extension=\"svg\" ContentType=\"image/svg+xml\"/>");
            }
            if !add.is_empty() {
                ct.insert_str(pos, &add);
                entries.insert("[Content_Types].xml".to_string(), ct.into_bytes());
            }
        }
    }

    // 5. Add media files (SVG + 1x PNG fallback)
    for (path, bytes) in media.files {
        entries.insert(path, bytes);
    }

    let owned: Vec<(String, Vec<u8>)> = entries.into_iter().collect();
    let refs: Vec<(&str, &[u8])> = owned
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_slice()))
        .collect();
    syssur_lang::interchange::write_zip(&refs).map_err(DocGenError::ArchiveError)
}

fn metadata_placeholder_map(ir: &DocumentIR) -> Vec<(&'static str, String)> {
    vec![
        ("{{title}}", ir.metadata.title.clone()),
        ("{{subtitle}}", ir.metadata.subtitle.clone()),
        ("{{doc_id}}", ir.metadata.doc_id.clone()),
        ("{{version}}", ir.metadata.version.clone()),
        ("{{author}}", ir.metadata.author.clone()),
        ("{{date}}", ir.metadata.date.clone()),
        ("{{project}}", ir.metadata.project_name.clone()),
        ("{{classification}}", ir.metadata.classification.clone()),
        ("{{summary}}", ir.executive_summary_text.clone()),
    ]
}

/// Coalesces fragmented Word `<w:r>` runs inside any `<w:p>...</w:p>` containing `{{`
/// so placeholders split by Word's spellcheck/rsid tags (e.g. `<w:r>{{</w:r><w:r>title}}</w:r>`)
/// become contiguous text while preserving the paragraph's `<w:pPr>` and first run's `<w:rPr>`.
fn coalesce_placeholder_runs(xml: &str) -> String {
    let mut out = String::with_capacity(xml.len());
    let mut cursor = 0usize;
    while let Some(rel_start) = xml[cursor..].find("<w:p") {
        let p_start = cursor + rel_start;
        // Make sure it's `<w:p>` or `<w:p ...>`, not `<w:pPr` or `<w:pStyle`
        let next_byte = xml.as_bytes().get(p_start + 4).copied();
        if !matches!(next_byte, Some(b'>' | b' ' | b'\t' | b'\n' | b'\r')) {
            out.push_str(&xml[cursor..p_start + 4]);
            cursor = p_start + 4;
            continue;
        }
        let Some(rel_end) = xml[p_start..].find("</w:p>") else {
            break;
        };
        let p_end = p_start + rel_end + "</w:p>".len();
        out.push_str(&xml[cursor..p_start]);
        let para = &xml[p_start..p_end];
        if para.contains("{{") && para.contains("}}") {
            out.push_str(&coalesce_single_paragraph(para));
        } else {
            out.push_str(para);
        }
        cursor = p_end;
    }
    out.push_str(&xml[cursor..]);
    out
}

fn coalesce_single_paragraph(para: &str) -> String {
    let Some(open_end) = para.find('>') else {
        return para.to_string();
    };
    let open_tag = &para[..=open_end];
    let inner = &para[open_end + 1..para.len() - "</w:p>".len()];

    let ppr = extract_first_element(inner, "<w:pPr", "</w:pPr>").unwrap_or_default();
    let rpr = extract_first_element(inner, "<w:rPr", "</w:rPr>").unwrap_or_default();

    // Extract all `<w:t ...>TEXT</w:t>` text chunks inside the paragraph
    let mut combined = String::new();
    let mut scan = inner;
    while let Some(ts) = scan.find("<w:t") {
        let nb = scan.as_bytes().get(ts + 4).copied();
        if !matches!(nb, Some(b'>' | b' ')) {
            scan = &scan[ts + 4..];
            continue;
        }
        let Some(gt) = scan[ts..].find('>') else {
            break;
        };
        let text_start = ts + gt + 1;
        let Some(te) = scan[text_start..].find("</w:t>") else {
            break;
        };
        combined.push_str(&scan[text_start..text_start + te]);
        scan = &scan[text_start + te + "</w:t>".len()..];
    }

    if combined.is_empty() {
        return para.to_string();
    }
    format!("{open_tag}{ppr}<w:r>{rpr}<w:t xml:space=\"preserve\">{combined}</w:t></w:r></w:p>")
}

fn extract_first_element<'a>(src: &'a str, start_prefix: &str, end_tag: &str) -> Option<&'a str> {
    let s = src.find(start_prefix)?;
    let e = src[s..].find(end_tag)?;
    Some(&src[s..s + e + end_tag.len()])
}

/// Replaces the entire `<w:p>...</w:p>` containing `placeholder` with block-level OOXML `replacement`.
fn replace_placeholder_paragraph(xml: &str, placeholder: &str, replacement: &str) -> String {
    let Some(ph_pos) = xml.find(placeholder) else {
        return xml.to_string();
    };
    let before = &xml[..ph_pos];
    let p_start = before
        .rmatch_indices("<w:p")
        .find(|&(idx, _)| matches!(before.as_bytes().get(idx + 4), Some(b'>' | b' ')))
        .map(|(idx, _)| idx);
    let p_end = xml[ph_pos..]
        .find("</w:p>")
        .map(|rel| ph_pos + rel + "</w:p>".len());
    match (p_start, p_end) {
        (Some(s), Some(e)) => {
            let mut out = String::with_capacity(xml.len() + replacement.len());
            out.push_str(&xml[..s]);
            out.push_str(replacement);
            out.push_str(&xml[e..]);
            out
        }
        _ => xml.replacen(placeholder, replacement, 1),
    }
}

fn ensure_document_namespaces(doc_xml: &str) -> String {
    let Some(doc_start) = doc_xml.find("<w:document") else {
        return doc_xml.to_string();
    };
    let Some(rel_gt) = doc_xml[doc_start..].find('>') else {
        return doc_xml.to_string();
    };
    let gt = doc_start + rel_gt;
    let header = &doc_xml[doc_start..gt];
    let mut additions = String::new();
    for (prefix, uri) in [
        ("xmlns:r", NS_R),
        ("xmlns:wp", NS_WP),
        ("xmlns:a", NS_A),
        ("xmlns:pic", NS_PIC),
        ("xmlns:asvg", NS_ASVG),
    ] {
        if !header.contains(prefix) {
            let _ = write!(additions, " {prefix}=\"{uri}\"");
        }
    }
    if additions.is_empty() {
        return doc_xml.to_string();
    }
    let mut out = String::with_capacity(doc_xml.len() + additions.len());
    out.push_str(&doc_xml[..gt]);
    out.push_str(&additions);
    out.push_str(&doc_xml[gt..]);
    out
}

fn content_width_twips(spec: &DocumentSpec) -> u32 {
    let (pw, _) = spec.page.dimensions_twips();
    let m = spec.page.margin_twips();
    pw.saturating_sub(m * 2).max(4000)
}

fn emit_cover_page(
    ir: &DocumentIR,
    spec: &DocumentSpec,
    content_w: u32,
    media: &mut MediaRegistry,
    out: &mut String,
) {
    let primary = spec.theme.primary_hex_no_hash();
    let accent = spec.theme.accent_hex_no_hash();
    let labels = ir.metadata.locale.labels();

    if let Some(ref logo) = ir.metadata.logo_png {
        let rid = media.add_png("syssur_logo", logo.png_bytes.clone());
        let docpr = media.next_docpr();
        let max_w_emu = 1_800_000i64; // ~5 cm
        let ratio = (logo.height as f64 / logo.width.max(1) as f64).clamp(0.15, 2.0);
        let cx = max_w_emu;
        let cy = (cx as f64 * ratio).round() as i64;
        let _ = write!(
            out,
            "<w:p><w:pPr><w:spacing w:after=\"360\"/></w:pPr>{}</w:p>",
            inline_png_drawing(docpr, "Logo", &rid, cx, cy)
        );
    }

    // Branded title banner table
    let _ = write!(
        out,
        "<w:tbl><w:tblPr><w:tblW w:w=\"{content_w}\" w:type=\"dxa\"/>\
         <w:tblCellMar><w:top w:w=\"240\" w:type=\"dxa\"/><w:left w:w=\"240\" w:type=\"dxa\"/>\
         <w:bottom w:w=\"240\" w:type=\"dxa\"/><w:right w:w=\"240\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr>\
         <w:tr><w:tc><w:tcPr><w:tcW w:w=\"{content_w}\" w:type=\"dxa\"/>\
         <w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{primary}\"/></w:tcPr>\
         <w:p><w:pPr><w:spacing w:after=\"120\"/></w:pPr>\
         <w:r><w:rPr><w:b/><w:color w:val=\"FFFFFF\"/><w:sz w:val=\"44\"/></w:rPr>\
         <w:t>{}</w:t></w:r></w:p>",
        xml_escape(&ir.metadata.title)
    );
    if !ir.metadata.subtitle.is_empty() {
        let _ = write!(
            out,
            "<w:p><w:r><w:rPr><w:color w:val=\"D9E6F2\"/><w:sz w:val=\"24\"/></w:rPr>\
             <w:t>{}</w:t></w:r></w:p>",
            xml_escape(&ir.metadata.subtitle)
        );
    }
    out.push_str("</w:tc></w:tr></w:tbl>");
    out.push_str("<w:p><w:pPr><w:spacing w:after=\"360\"/></w:pPr></w:p>");

    // Metadata table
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
    let col1 = content_w / 3;
    let col2 = content_w - col1;
    let _ = write!(
        out,
        "<w:tbl><w:tblPr><w:tblW w:w=\"{content_w}\" w:type=\"dxa\"/>\
         <w:tblBorders>\
         <w:top w:val=\"single\" w:sz=\"6\" w:color=\"{accent}\"/>\
         <w:bottom w:val=\"single\" w:sz=\"6\" w:color=\"{accent}\"/>\
         <w:insideH w:val=\"single\" w:sz=\"4\" w:color=\"D8E0EA\"/>\
         <w:left w:val=\"none\"/><w:right w:val=\"none\"/><w:insideV w:val=\"none\"/>\
         </w:tblBorders>\
         <w:tblCellMar><w:top w:w=\"90\" w:type=\"dxa\"/><w:left w:w=\"140\" w:type=\"dxa\"/>\
         <w:bottom w:w=\"90\" w:type=\"dxa\"/><w:right w:w=\"140\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr>"
    );
    for (k, v) in meta_rows {
        let _ = write!(
            out,
            "<w:tr><w:trPr><w:cantSplit/></w:trPr>\
             <w:tc><w:tcPr><w:tcW w:w=\"{col1}\" w:type=\"dxa\"/>\
             <w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"F3F6FA\"/></w:tcPr>\
             <w:p><w:r><w:rPr><w:b/><w:color w:val=\"{primary}\"/></w:rPr><w:t>{}</w:t></w:r></w:p></w:tc>\
             <w:tc><w:tcPr><w:tcW w:w=\"{col2}\" w:type=\"dxa\"/></w:tcPr>\
             <w:p><w:r><w:t>{}</w:t></w:r></w:p></w:tc></w:tr>",
            xml_escape(k),
            xml_escape(v)
        );
    }
    out.push_str("</w:tbl>");
    emit_page_break(out);
}

fn emit_toc_block(ir: &DocumentIR, out: &mut String) {
    let toc_title = ir.metadata.locale.labels().toc;
    let _ = write!(
        out,
        "<w:p><w:pPr><w:pStyle w:val=\"Heading1\"/></w:pPr>\
         <w:r><w:t>{}</w:t></w:r></w:p>\
         <w:p><w:fldSimple w:instr=\"TOC \\o &quot;1-3&quot; \\h \\z \\u\">\
         <w:r><w:rPr><w:i/><w:color w:val=\"64748B\"/></w:rPr>\
         <w:t>Update fields in Word (F9) to refresh page numbers.</w:t></w:r>\
         </w:fldSimple></w:p>",
        xml_escape(toc_title)
    );
}

fn emit_page_break(out: &mut String) {
    out.push_str("<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>");
}

fn emit_section_blocks(
    sec: &DocSection,
    spec: &DocumentSpec,
    content_w: u32,
    content_w_emu: i64,
    media: &mut MediaRegistry,
    out: &mut String,
) {
    let primary = spec.theme.primary_hex_no_hash();
    for block in &sec.blocks {
        match block {
            DocBlock::Heading {
                level,
                number,
                text,
                ..
            } => {
                let style = match *level {
                    1 => "Heading1",
                    2 => "Heading2",
                    _ => "Heading3",
                };
                let full = if number.is_empty() {
                    text.clone()
                } else {
                    format!("{number}. {text}")
                };
                let _ = write!(
                    out,
                    "<w:p><w:pPr><w:pStyle w:val=\"{style}\"/><w:keepNext/></w:pPr>\
                     <w:r><w:t>{}</w:t></w:r></w:p>",
                    xml_escape(&full)
                );
            }
            DocBlock::Paragraph { text, bold, italic } => {
                let mut rpr = String::new();
                if *bold {
                    rpr.push_str("<w:b/>");
                }
                if *italic {
                    rpr.push_str("<w:i/>");
                }
                let rpr_tag = if rpr.is_empty() {
                    String::new()
                } else {
                    format!("<w:rPr>{rpr}</w:rPr>")
                };
                let _ = write!(
                    out,
                    "<w:p><w:pPr><w:spacing w:after=\"120\"/></w:pPr>\
                     <w:r>{rpr_tag}<w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
                    xml_escape(text)
                );
            }
            DocBlock::BulletList { items } => {
                for item in items {
                    let _ = write!(
                        out,
                        "<w:p><w:pPr><w:ind w:left=\"360\" w:hanging=\"180\"/><w:spacing w:after=\"60\"/></w:pPr>\
                         <w:r><w:t xml:space=\"preserve\">•  {}</w:t></w:r></w:p>",
                        xml_escape(item)
                    );
                }
            }
            DocBlock::KpiGrid { items } => {
                if items.is_empty() {
                    continue;
                }
                let col_w = content_w / (items.len() as u32).max(1);
                let _ = write!(
                    out,
                    "<w:tbl><w:tblPr><w:tblW w:w=\"{content_w}\" w:type=\"dxa\"/>\
                     <w:tblBorders>\
                     <w:top w:val=\"single\" w:sz=\"4\" w:color=\"CBD5E1\"/>\
                     <w:bottom w:val=\"single\" w:sz=\"4\" w:color=\"CBD5E1\"/>\
                     <w:left w:val=\"single\" w:sz=\"4\" w:color=\"CBD5E1\"/>\
                     <w:right w:val=\"single\" w:sz=\"4\" w:color=\"CBD5E1\"/>\
                     <w:insideV w:val=\"single\" w:sz=\"4\" w:color=\"CBD5E1\"/>\
                     <w:insideH w:val=\"none\"/>\
                     </w:tblBorders>\
                     <w:tblCellMar><w:top w:w=\"90\" w:type=\"dxa\"/><w:left w:w=\"120\" w:type=\"dxa\"/>\
                     <w:bottom w:w=\"90\" w:type=\"dxa\"/><w:right w:w=\"120\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr>\
                     <w:tr><w:trPr><w:cantSplit/></w:trPr>"
                );
                for kpi in items {
                    let (bg, fg) = tone_docx_colors(kpi.tone);
                    let _ = write!(
                        out,
                        "<w:tc><w:tcPr><w:tcW w:w=\"{col_w}\" w:type=\"dxa\"/>\
                         <w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{bg}\"/></w:tcPr>\
                         <w:p><w:pPr><w:spacing w:after=\"30\"/></w:pPr>\
                         <w:r><w:rPr><w:sz w:val=\"16\"/><w:color w:val=\"475569\"/></w:rPr>\
                         <w:t>{}</w:t></w:r></w:p>\
                         <w:p><w:r><w:rPr><w:b/><w:sz w:val=\"24\"/><w:color w:val=\"{fg}\"/></w:rPr>\
                         <w:t>{}</w:t></w:r></w:p></w:tc>",
                        xml_escape(&kpi.label),
                        xml_escape(&kpi.value)
                    );
                }
                out.push_str(
                    "</w:tr></w:tbl><w:p><w:pPr><w:spacing w:after=\"100\"/></w:pPr></w:p>",
                );
            }
            DocBlock::Callout { title, body, tone } => {
                let (bg, fg) = tone_docx_colors(*tone);
                let _ = write!(
                    out,
                    "<w:tbl><w:tblPr><w:tblW w:w=\"{content_w}\" w:type=\"dxa\"/>\
                     <w:tblBorders>\
                     <w:left w:val=\"single\" w:sz=\"24\" w:color=\"{fg}\"/>\
                     <w:top w:val=\"single\" w:sz=\"4\" w:color=\"CBD5E1\"/>\
                     <w:right w:val=\"single\" w:sz=\"4\" w:color=\"CBD5E1\"/>\
                     <w:bottom w:val=\"single\" w:sz=\"4\" w:color=\"CBD5E1\"/>\
                     </w:tblBorders>\
                     <w:tblCellMar><w:top w:w=\"90\" w:type=\"dxa\"/><w:left w:w=\"160\" w:type=\"dxa\"/>\
                     <w:bottom w:w=\"90\" w:type=\"dxa\"/><w:right w:w=\"140\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr>\
                     <w:tr><w:trPr><w:cantSplit/></w:trPr><w:tc><w:tcPr><w:tcW w:w=\"{content_w}\" w:type=\"dxa\"/>\
                     <w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{bg}\"/></w:tcPr>\
                     <w:p><w:pPr><w:spacing w:after=\"40\"/></w:pPr>\
                     <w:r><w:rPr><w:b/><w:color w:val=\"{fg}\"/></w:rPr><w:t>{}</w:t></w:r></w:p>\
                     <w:p><w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>\
                     </w:tc></w:tr></w:tbl><w:p><w:pPr><w:spacing w:after=\"100\"/></w:pPr></w:p>",
                    xml_escape(title),
                    xml_escape(body)
                );
            }
            DocBlock::Table {
                headers,
                rows,
                col_weights,
            } => {
                emit_docx_table(headers, rows, col_weights, content_w, &primary, out);
            }
            DocBlock::Figure(fig) => {
                emit_docx_figure(fig, content_w_emu, media, out);
            }
            DocBlock::PageBreak => {
                emit_page_break(out);
            }
        }
    }
}

fn emit_docx_table(
    headers: &[String],
    rows: &[Vec<crate::ir::TableCell>],
    col_weights: &[f32],
    content_w: u32,
    primary_hex: &str,
    out: &mut String,
) {
    let ncols = headers.len().max(1);
    let weights: Vec<f32> = if col_weights.len() == ncols {
        col_weights.to_vec()
    } else {
        vec![1.0; ncols]
    };
    let w_sum: f32 = weights.iter().sum::<f32>().max(1.0);
    let col_widths: Vec<u32> = weights
        .iter()
        .map(|w| ((content_w as f32) * (*w / w_sum)).round().max(400.0) as u32)
        .collect();

    let _ = write!(
        out,
        "<w:tbl><w:tblPr><w:tblW w:w=\"{content_w}\" w:type=\"dxa\"/>\
         <w:tblBorders>\
         <w:top w:val=\"single\" w:sz=\"6\" w:color=\"{primary_hex}\"/>\
         <w:bottom w:val=\"single\" w:sz=\"6\" w:color=\"{primary_hex}\"/>\
         <w:left w:val=\"single\" w:sz=\"4\" w:color=\"CBD5E1\"/>\
         <w:right w:val=\"single\" w:sz=\"4\" w:color=\"CBD5E1\"/>\
         <w:insideH w:val=\"single\" w:sz=\"4\" w:color=\"E2E8F0\"/>\
         <w:insideV w:val=\"single\" w:sz=\"4\" w:color=\"E2E8F0\"/>\
         </w:tblBorders>\
         <w:tblCellMar><w:top w:w=\"70\" w:type=\"dxa\"/><w:left w:w=\"100\" w:type=\"dxa\"/>\
         <w:bottom w:w=\"70\" w:type=\"dxa\"/><w:right w:w=\"100\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr>"
    );

    // Repeating shaded header row
    out.push_str("<w:tr><w:trPr><w:tblHeader/><w:cantSplit/></w:trPr>");
    for (idx, h) in headers.iter().enumerate() {
        let cw = col_widths.get(idx).copied().unwrap_or(1000);
        let _ = write!(
            out,
            "<w:tc><w:tcPr><w:tcW w:w=\"{cw}\" w:type=\"dxa\"/>\
             <w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{primary_hex}\"/></w:tcPr>\
             <w:p><w:r><w:rPr><w:b/><w:sz w:val=\"18\"/><w:color w:val=\"FFFFFF\"/></w:rPr>\
             <w:t>{}</w:t></w:r></w:p></w:tc>",
            xml_escape(h)
        );
    }
    out.push_str("</w:tr>");

    for (r_idx, row) in rows.iter().enumerate() {
        let zebra = if r_idx % 2 == 1 { "F8FAFC" } else { "FFFFFF" };
        out.push_str("<w:tr><w:trPr><w:cantSplit/></w:trPr>");
        for (c_idx, cell) in row.iter().enumerate() {
            let cw = col_widths.get(c_idx).copied().unwrap_or(1000);
            let (fill, fg) = if cell.tone == Tone::Neutral {
                (zebra, "1E293B")
            } else {
                tone_docx_colors(cell.tone)
            };
            let bold_tag = if cell.bold { "<w:b/>" } else { "" };
            let _ = write!(
                out,
                "<w:tc><w:tcPr><w:tcW w:w=\"{cw}\" w:type=\"dxa\"/>\
                 <w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{fill}\"/></w:tcPr>\
                 <w:p><w:r><w:rPr>{bold_tag}<w:sz w:val=\"18\"/><w:color w:val=\"{fg}\"/></w:rPr>\
                 <w:t xml:space=\"preserve\">{}</w:t></w:r></w:p></w:tc>",
                xml_escape(&cell.text)
            );
        }
        out.push_str("</w:tr>");
    }

    out.push_str("</w:tbl><w:p><w:pPr><w:spacing w:after=\"120\"/></w:pPr></w:p>");
}

fn emit_docx_figure(
    fig: &DocFigure,
    max_width_emu: i64,
    media: &mut MediaRegistry,
    out: &mut String,
) {
    let svg_rid = media.add_svg("syssur_fig", fig.svg_source.as_bytes().to_vec());
    let png_rid = fig
        .fallback_png
        .as_ref()
        .map(|png| media.add_png("syssur_fig", png.clone()));
    let docpr = media.next_docpr();

    // Scale vector figure proportionally to fit content width and max height (~16 cm)
    let raw_cx = (fig.width.max(1.0) as f64) * 9525.0;
    let raw_cy = (fig.height.max(1.0) as f64) * 9525.0;
    let max_h_emu = 5_800_000.0f64;
    let scale = (max_width_emu as f64 / raw_cx)
        .min(max_h_emu / raw_cy)
        .min(1.0);
    let cx = (raw_cx * scale).round().max(9525.0) as i64;
    let cy = (raw_cy * scale).round().max(9525.0) as i64;

    let drawing = if let Some(png_r) = png_rid {
        inline_svg_with_png_fallback_drawing(docpr, &fig.caption, &png_r, &svg_rid, cx, cy)
    } else {
        inline_png_drawing(docpr, &fig.caption, &svg_rid, cx, cy)
    };

    let _ = write!(
        out,
        "<w:p><w:pPr><w:jc w:val=\"center\"/><w:keepNext/><w:spacing w:before=\"120\" w:after=\"60\"/></w:pPr>\
         {drawing}</w:p>\
         <w:p><w:pPr><w:jc w:val=\"center\"/><w:spacing w:after=\"180\"/></w:pPr>\
         <w:r><w:rPr><w:i/><w:sz w:val=\"18\"/><w:color w:val=\"475569\"/></w:rPr>\
         <w:t>{}</w:t></w:r></w:p>",
        xml_escape(&fig.caption)
    );
}

fn inline_svg_with_png_fallback_drawing(
    docpr_id: usize,
    name: &str,
    png_rid: &str,
    svg_rid: &str,
    cx: i64,
    cy: i64,
) -> String {
    let esc = xml_escape(name);
    format!(
        "<w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\">\
         <wp:extent cx=\"{cx}\" cy=\"{cy}\"/>\
         <wp:docPr id=\"{docpr_id}\" name=\"{esc}\"/>\
         <a:graphic><a:graphicData uri=\"{NS_PIC}\">\
         <pic:pic>\
         <pic:nvPicPr><pic:cNvPr id=\"{docpr_id}\" name=\"{esc}\"/><pic:cNvPicPr/></pic:nvPicPr>\
         <pic:blipFill>\
         <a:blip r:embed=\"{png_rid}\">\
           <a:extLst>\
             <a:ext uri=\"{{96DAC541-7B7A-43D3-8B79-37D633B846F1}}\">\
               <asvg:svgBlip xmlns:asvg=\"{NS_ASVG}\" r:embed=\"{svg_rid}\"/>\
             </a:ext>\
           </a:extLst>\
         </a:blip>\
         <a:stretch><a:fillRect/></a:stretch>\
         </pic:blipFill>\
         <pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm>\
         <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr>\
         </pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"
    )
}

fn inline_png_drawing(docpr_id: usize, name: &str, rid: &str, cx: i64, cy: i64) -> String {
    let esc = xml_escape(name);
    format!(
        "<w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\">\
         <wp:extent cx=\"{cx}\" cy=\"{cy}\"/>\
         <wp:docPr id=\"{docpr_id}\" name=\"{esc}\"/>\
         <a:graphic><a:graphicData uri=\"{NS_PIC}\">\
         <pic:pic>\
         <pic:nvPicPr><pic:cNvPr id=\"{docpr_id}\" name=\"{esc}\"/><pic:cNvPicPr/></pic:nvPicPr>\
         <pic:blipFill><a:blip r:embed=\"{rid}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>\
         <pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm>\
         <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr>\
         </pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"
    )
}

fn tone_docx_colors(tone: Tone) -> (&'static str, &'static str) {
    match tone {
        Tone::Neutral => ("F8FAFC", "1E293B"),
        Tone::Info => ("EFF6FF", "1D4ED8"),
        Tone::Success => ("ECFDF5", "047857"),
        Tone::Warning => ("FFFBEB", "B45309"),
        Tone::Danger => ("FEF2F2", "B91C1C"),
    }
}

fn build_content_types_xml() -> String {
    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
     <Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
     <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
     <Default Extension=\"xml\" ContentType=\"application/xml\"/>\
     <Default Extension=\"png\" ContentType=\"image/png\"/>\
     <Default Extension=\"svg\" ContentType=\"image/svg+xml\"/>\
     <Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/>\
     <Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/>\
     <Override PartName=\"/word/settings.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml\"/>\
     <Override PartName=\"/word/header1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml\"/>\
     <Override PartName=\"/word/footer1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml\"/>\
     <Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/>\
     </Types>"
        .to_string()
}

fn build_root_rels_xml() -> String {
    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
     <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
     <Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/>\
     <Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/>\
     </Relationships>"
        .to_string()
}

fn build_document_rels_xml(media_rels: &[(String, String)]) -> String {
    let mut xml = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
                   <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
                   <Relationship Id=\"rIdStyles\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>\
                   <Relationship Id=\"rIdSettings\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings\" Target=\"settings.xml\"/>\
                   <Relationship Id=\"rIdHdr1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/header\" Target=\"header1.xml\"/>\
                   <Relationship Id=\"rIdFtr1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/footer\" Target=\"footer1.xml\"/>"
        .to_string();
    for (rid, target) in media_rels {
        let _ = write!(
            xml,
            "<Relationship Id=\"{rid}\" Type=\"{REL_IMAGE}\" Target=\"{target}\"/>"
        );
    }
    xml.push_str("</Relationships>");
    xml
}

fn build_styles_xml(spec: &DocumentSpec) -> String {
    let primary = spec.theme.primary_hex_no_hash();
    let accent = spec.theme.accent_hex_no_hash();
    let (lang_tag, ea_font) = spec.locale.docx_lang_and_ea_font();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <w:styles xmlns:w=\"{NS_W}\">\
         <w:docDefaults><w:rPrDefault><w:rPr>\
           <w:rFonts w:ascii=\"Calibri\" w:hAnsi=\"Calibri\" w:eastAsia=\"{ea_font}\" w:cs=\"Calibri\"/>\
           <w:sz w:val=\"20\"/><w:color w:val=\"1E293B\"/>\
           <w:lang w:val=\"{lang_tag}\" w:eastAsia=\"{lang_tag}\"/>\
         </w:rPr></w:rPrDefault></w:docDefaults>\
         <w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\">\
           <w:name w:val=\"Normal\"/>\
         </w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"Heading1\">\
           <w:name w:val=\"heading 1\"/><w:basedOn w:val=\"Normal\"/>\
           <w:pPr><w:keepNext/><w:spacing w:before=\"280\" w:after=\"120\"/>\
             <w:pBdr><w:bottom w:val=\"single\" w:sz=\"8\" w:space=\"4\" w:color=\"{primary}\"/></w:pBdr>\
             <w:outlineLvl w:val=\"0\"/></w:pPr>\
           <w:rPr><w:b/><w:color w:val=\"{primary}\"/><w:sz w:val=\"32\"/></w:rPr>\
         </w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"Heading2\">\
           <w:name w:val=\"heading 2\"/><w:basedOn w:val=\"Normal\"/>\
           <w:pPr><w:keepNext/><w:spacing w:before=\"220\" w:after=\"80\"/><w:outlineLvl w:val=\"1\"/></w:pPr>\
           <w:rPr><w:b/><w:color w:val=\"{accent}\"/><w:sz w:val=\"26\"/></w:rPr>\
         </w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"Heading3\">\
           <w:name w:val=\"heading 3\"/><w:basedOn w:val=\"Normal\"/>\
           <w:pPr><w:keepNext/><w:spacing w:before=\"160\" w:after=\"60\"/><w:outlineLvl w:val=\"2\"/></w:pPr>\
           <w:rPr><w:b/><w:color w:val=\"334155\"/><w:sz w:val=\"22\"/></w:rPr>\
         </w:style>\
         </w:styles>"
    )
}

fn build_settings_xml() -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <w:settings xmlns:w=\"{NS_W}\"><w:updateFields w:val=\"true\"/></w:settings>"
    )
}

fn render_running_text(template: &str, ir: &DocumentIR) -> String {
    template
        .replace("{title}", &ir.metadata.title)
        .replace("{doc_id}", &ir.metadata.doc_id)
        .replace("{version}", &ir.metadata.version)
        .replace("{project}", &ir.metadata.project_name)
}

fn build_header_xml(ir: &DocumentIR, spec: &DocumentSpec) -> String {
    let text = render_running_text(&spec.page.header, ir);
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <w:hdr xmlns:w=\"{NS_W}\">\
         <w:p><w:pPr><w:jc w:val=\"right\"/>\
         <w:pBdr><w:bottom w:val=\"single\" w:sz=\"4\" w:space=\"4\" w:color=\"CBD5E1\"/></w:pBdr></w:pPr>\
         <w:r><w:rPr><w:sz w:val=\"16\"/><w:color w:val=\"64748B\"/></w:rPr>\
         <w:t>{}</w:t></w:r></w:p></w:hdr>",
        xml_escape(&text)
    )
}

fn build_footer_xml(ir: &DocumentIR, spec: &DocumentSpec) -> String {
    let raw = render_running_text(&spec.page.footer, ir);
    let mut runs = String::new();
    let mut rest = raw.as_str();
    while !rest.is_empty() {
        let next_page = rest.find("{page}");
        let next_pages = rest.find("{pages}");
        match (next_page, next_pages) {
            (Some(p), Some(ps)) if p < ps => {
                emit_footer_text_run(&rest[..p], &mut runs);
                runs.push_str(
                    "<w:fldSimple w:instr=\"PAGE\"><w:r><w:t>1</w:t></w:r></w:fldSimple>",
                );
                rest = &rest[p + "{page}".len()..];
            }
            (_, Some(ps)) if next_page.is_none_or(|p| ps < p) => {
                emit_footer_text_run(&rest[..ps], &mut runs);
                runs.push_str(
                    "<w:fldSimple w:instr=\"NUMPAGES\"><w:r><w:t>1</w:t></w:r></w:fldSimple>",
                );
                rest = &rest[ps + "{pages}".len()..];
            }
            (Some(p), None) => {
                emit_footer_text_run(&rest[..p], &mut runs);
                runs.push_str(
                    "<w:fldSimple w:instr=\"PAGE\"><w:r><w:t>1</w:t></w:r></w:fldSimple>",
                );
                rest = &rest[p + "{page}".len()..];
            }
            _ => {
                emit_footer_text_run(rest, &mut runs);
                break;
            }
        }
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <w:ftr xmlns:w=\"{NS_W}\">\
         <w:p><w:pPr><w:jc w:val=\"right\"/>\
         <w:pBdr><w:top w:val=\"single\" w:sz=\"4\" w:space=\"4\" w:color=\"CBD5E1\"/></w:pBdr></w:pPr>\
         {runs}</w:p></w:ftr>"
    )
}

fn emit_footer_text_run(s: &str, out: &mut String) {
    if !s.is_empty() {
        let _ = write!(
            out,
            "<w:r><w:rPr><w:sz w:val=\"16\"/><w:color w:val=\"64748B\"/></w:rPr>\
             <w:t xml:space=\"preserve\">{}</w:t></w:r>",
            xml_escape(s)
        );
    }
}

fn build_core_props_xml(ir: &DocumentIR) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" \
         xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\
         <dc:title>{}</dc:title>\
         <dc:creator>{}</dc:creator>\
         <dc:description>Generated by Syssur DocGen</dc:description>\
         </cp:coreProperties>",
        xml_escape(&ir.metadata.title),
        xml_escape(&ir.metadata.author)
    )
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
