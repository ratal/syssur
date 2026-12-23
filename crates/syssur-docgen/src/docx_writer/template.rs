use super::blocks::{emit_section_blocks, emit_toc_block};
use super::*;
use std::collections::{BTreeMap, BTreeSet};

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

pub(super) fn extract_placeholders_from_text(xml: &str, out: &mut BTreeSet<String>) {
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

pub(super) fn merge_corporate_docx(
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

pub(super) fn metadata_placeholder_map(ir: &DocumentIR) -> Vec<(&'static str, String)> {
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
pub(super) fn coalesce_placeholder_runs(xml: &str) -> String {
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

pub(super) fn coalesce_single_paragraph(para: &str) -> String {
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

pub(super) fn extract_first_element<'a>(
    src: &'a str,
    start_prefix: &str,
    end_tag: &str,
) -> Option<&'a str> {
    let s = src.find(start_prefix)?;
    let e = src[s..].find(end_tag)?;
    Some(&src[s..s + e + end_tag.len()])
}

/// Replaces the entire `<w:p>...</w:p>` containing `placeholder` with block-level OOXML `replacement`.
pub(super) fn replace_placeholder_paragraph(
    xml: &str,
    placeholder: &str,
    replacement: &str,
) -> String {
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

pub(super) fn ensure_document_namespaces(doc_xml: &str) -> String {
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
