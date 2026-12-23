use super::*;

pub(super) fn build_content_types_xml() -> String {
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

pub(super) fn build_root_rels_xml() -> String {
    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
     <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
     <Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/>\
     <Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/>\
     </Relationships>"
        .to_string()
}

pub(super) fn build_document_rels_xml(media_rels: &[(String, String)]) -> String {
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

pub(super) fn build_styles_xml(spec: &DocumentSpec) -> String {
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

pub(super) fn build_settings_xml() -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <w:settings xmlns:w=\"{NS_W}\"><w:updateFields w:val=\"true\"/></w:settings>"
    )
}

pub(super) fn render_running_text(template: &str, ir: &DocumentIR) -> String {
    template
        .replace("{title}", &ir.metadata.title)
        .replace("{doc_id}", &ir.metadata.doc_id)
        .replace("{version}", &ir.metadata.version)
        .replace("{project}", &ir.metadata.project_name)
}

pub(super) fn build_header_xml(ir: &DocumentIR, spec: &DocumentSpec) -> String {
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

pub(super) fn build_footer_xml(ir: &DocumentIR, spec: &DocumentSpec) -> String {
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

pub(super) fn emit_footer_text_run(s: &str, out: &mut String) {
    if !s.is_empty() {
        let _ = write!(
            out,
            "<w:r><w:rPr><w:sz w:val=\"16\"/><w:color w:val=\"64748B\"/></w:rPr>\
             <w:t xml:space=\"preserve\">{}</w:t></w:r>",
            xml_escape(s)
        );
    }
}

pub(super) fn build_core_props_xml(ir: &DocumentIR) -> String {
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
