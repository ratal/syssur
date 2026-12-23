use super::*;
use crate::ir::{DocBlock, DocFigure, DocSection, Tone};

pub(super) fn content_width_twips(spec: &DocumentSpec) -> u32 {
    let (pw, _) = spec.page.dimensions_twips();
    let m = spec.page.margin_twips();
    pw.saturating_sub(m * 2).max(4000)
}

pub(super) fn emit_cover_page(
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

pub(super) fn emit_toc_block(ir: &DocumentIR, out: &mut String) {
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

pub(super) fn emit_page_break(out: &mut String) {
    out.push_str("<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>");
}

pub(super) fn emit_section_blocks(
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

pub(super) fn emit_docx_table(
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

pub(super) fn emit_docx_figure(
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

pub(super) fn inline_svg_with_png_fallback_drawing(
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

pub(super) fn inline_png_drawing(
    docpr_id: usize,
    name: &str,
    rid: &str,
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
         <pic:blipFill><a:blip r:embed=\"{rid}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>\
         <pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm>\
         <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr>\
         </pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"
    )
}

pub(super) fn tone_docx_colors(tone: Tone) -> (&'static str, &'static str) {
    match tone {
        Tone::Neutral => ("F8FAFC", "1E293B"),
        Tone::Info => ("EFF6FF", "1D4ED8"),
        Tone::Success => ("ECFDF5", "047857"),
        Tone::Warning => ("FFFBEB", "B45309"),
        Tone::Danger => ("FEF2F2", "B91C1C"),
    }
}
