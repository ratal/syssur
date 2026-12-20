use super::*;

pub(super) fn serialize_pdf_document(ctx: &PdfLayoutCtx<'_>) -> Vec<u8> {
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

pub(super) struct VecWriter<'a>(&'a mut Vec<u8>);
impl<'a> std::fmt::Write for VecWriter<'a> {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        self.0.extend_from_slice(s.as_bytes());
        Ok(())
    }
}
pub(super) fn pdf_buf_writer(buf: &mut Vec<u8>) -> VecWriter<'_> {
    VecWriter(buf)
}

pub(super) fn zlib_compress(data: &[u8]) -> Vec<u8> {
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    let _ = enc.write_all(data);
    enc.finish().unwrap_or_else(|_| data.to_vec())
}

pub(super) fn tone_pdf_rgb(tone: Tone) -> ((u8, u8, u8), (u8, u8, u8)) {
    match tone {
        Tone::Neutral => ((248, 250, 252), (30, 41, 59)),
        Tone::Info => ((239, 246, 255), (29, 78, 216)),
        Tone::Success => ((236, 253, 245), (4, 120, 87)),
        Tone::Warning => ((255, 251, 235), (180, 83, 9)),
        Tone::Danger => ((254, 242, 242), (185, 28, 28)),
    }
}

pub(super) fn classify_cjk_char(c: char, default_cjk: CjkFontKind) -> Option<CjkFontKind> {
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

pub(super) fn split_script_runs(
    text: &str,
    default_cjk: CjkFontKind,
) -> Vec<(bool, CjkFontKind, String)> {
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

pub(super) fn char_width_em(c: char, style: TextStyle) -> f32 {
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

pub(super) fn estimate_text_width(s: &str, size: f32, style: TextStyle) -> f32 {
    s.chars().map(|c| char_width_em(c, style) * size).sum()
}

pub(super) fn truncate_to_width(s: &str, size: f32, style: TextStyle, max_w: f32) -> String {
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
pub(super) fn wrap_text(text: &str, size: f32, style: TextStyle, max_w: f32) -> Vec<String> {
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

pub(super) fn encode_utf16be_hex(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 4 + 2);
    out.push('<');
    for u in s.encode_utf16() {
        let _ = write!(out, "{u:04X}");
    }
    out.push('>');
    out
}

pub(super) fn encode_pdf_unicode_string(s: &str) -> String {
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
pub(super) fn encode_winansi_pdf_literal(s: &str) -> String {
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

pub(super) fn char_to_winansi(c: char) -> u8 {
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
pub(super) fn decode_png_to_rgb(bytes: &[u8]) -> Option<DecodedRgbImage> {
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

pub(super) fn paeth(a: u8, b: u8, c: u8) -> u8 {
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
