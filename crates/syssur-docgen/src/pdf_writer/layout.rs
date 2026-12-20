use super::*;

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

pub(super) fn render_pdf_table(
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
