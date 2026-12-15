//! Standalone HTML5 report renderer with inline vector `<svg>` diagrams,
//! `@media print` styling, sidebar TOC, and CJK typography stacks.

use crate::i18n::DocLocale;
use crate::ir::{DocBlock, DocumentIR, Tone};
use crate::spec::DocumentSpec;
use base64::Engine as _;
use std::fmt::Write as _;

pub fn generate_html(ir: &DocumentIR, spec: &DocumentSpec) -> String {
    let primary = &spec.theme.primary_color;
    let accent = &spec.theme.accent_color;
    let labels = ir.metadata.locale.labels();
    let font_stack = match ir.metadata.locale {
        DocLocale::Ko => "\"Malgun Gothic\", \"Apple SD Gothic Neo\", \"Noto Sans KR\", sans-serif",
        DocLocale::Ja => "\"Yu Gothic\", \"Hiragino Sans\", \"Noto Sans JP\", sans-serif",
        DocLocale::ZhCn => "\"Microsoft YaHei\", \"PingFang SC\", \"Noto Sans SC\", sans-serif",
        _ => "Inter, system-ui, -apple-system, \"Segoe UI\", Roboto, sans-serif",
    };

    let mut out = String::with_capacity(16 * 1024);
    let _ = writeln!(
        out,
        "<!DOCTYPE html><html lang=\"{}\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <title>{}</title><style>\
         :root{{--primary:{primary};--accent:{accent};}}\
         body{{font-family:{font_stack};color:#1e293b;margin:0;background:#f8fafc;line-height:1.5;}}\
         .layout{{display:flex;max-width:1280px;margin:0 auto;}}\
         nav.toc{{width:260px;flex-shrink:0;position:sticky;top:0;height:100vh;overflow:auto;background:#fff;border-right:1px solid #e2e8f0;padding:20px;box-sizing:border-box;}}\
         nav.toc h2{{font-size:13px;text-transform:uppercase;letter-spacing:.06em;color:var(--primary);margin-top:0;}}\
         nav.toc a{{display:block;color:#334155;text-decoration:none;padding:4px 0;font-size:13px;}}\
         nav.toc a:hover{{color:var(--accent);}}\
         main{{flex:1;padding:32px 44px;background:#fff;min-width:0;}}\
         .cover{{background:var(--primary);color:#fff;padding:32px;border-radius:10px;margin-bottom:24px;}}\
         .cover h1{{margin:0 0 8px 0;font-size:28px;}}\
         .cover .sub{{opacity:.85;font-size:15px;}}\
         .meta-grid{{display:grid;grid-template-columns:repeat(auto-fit,minmax(180px,1fr));gap:10px;margin:16px 0 28px;}}\
         .meta-item{{background:#f1f5f9;padding:10px 12px;border-radius:6px;font-size:13px;}}\
         .meta-item b{{display:block;color:var(--primary);font-size:11px;text-transform:uppercase;}}\
         h1.sec{{color:var(--primary);border-bottom:2px solid var(--primary);padding-bottom:6px;margin-top:36px;font-size:22px;}}\
         h2.sec{{color:var(--accent);margin-top:24px;font-size:17px;}}\
         h3.sec{{color:#334155;margin-top:18px;font-size:15px;}}\
         .kpi-grid{{display:grid;grid-template-columns:repeat(auto-fit,minmax(160px,1fr));gap:12px;margin:14px 0 18px;}}\
         .kpi{{padding:12px 14px;border-radius:8px;border:1px solid #e2e8f0;}}\
         .kpi .lbl{{font-size:11px;text-transform:uppercase;color:#475569;}}\
         .kpi .val{{font-size:18px;font-weight:700;margin-top:4px;}}\
         .callout{{padding:12px 16px;border-left:4px solid var(--accent);border-radius:4px;margin:14px 0;}}\
         table{{width:100%;border-collapse:collapse;margin:14px 0 20px;font-size:13px;}}\
         th{{background:var(--primary);color:#fff;text-align:left;padding:8px 10px;}}\
         td{{padding:7px 10px;border-bottom:1px solid #e2e8f0;vertical-align:top;}}\
         tr:nth-child(even) td{{background:#f8fafc;}}\
         figure{{margin:18px 0;text-align:center;border:1px solid #e2e8f0;border-radius:8px;padding:12px;background:#fff;}}\
         figure svg{{max-width:100%;height:auto;}}\
         figcaption{{font-size:12px;color:#475569;margin-top:8px;font-style:italic;}}\
         .t-info{{background:#eff6ff;color:#1d4ed8;}}\
         .t-success{{background:#ecfdf5;color:#047857;}}\
         .t-warning{{background:#fffbeb;color:#b45309;}}\
         .t-danger{{background:#fef2f2;color:#b91c1c;}}\
         .badge{{display:inline-block;padding:2px 7px;border-radius:4px;font-weight:700;font-size:11px;}}\
         @media print{{nav.toc{{display:none;}} main{{padding:0;}} .cover{{break-after:page;}}}}\
         </style></head><body><div class=\"layout\">",
        ir.metadata.locale.code(),
        html_escape(&ir.metadata.title)
    );

    if ir.include_toc {
        let _ = writeln!(
            out,
            "<nav class=\"toc\"><h2>{}</h2>",
            html_escape(labels.toc)
        );
        for sec in &ir.sections {
            let anchor = sec
                .blocks
                .first()
                .and_then(|b| match b {
                    DocBlock::Heading { anchor, .. } => Some(anchor.as_str()),
                    _ => None,
                })
                .unwrap_or(&sec.id);
            let _ = writeln!(
                out,
                "<a href=\"#{anchor}\">{}. {}</a>",
                html_escape(&sec.number),
                html_escape(&sec.title)
            );
        }
        out.push_str("</nav>");
    }

    out.push_str("<main>");
    if ir.include_cover {
        out.push_str("<div class=\"cover\">");
        if let Some(ref logo) = ir.metadata.logo_png {
            let b64 = base64::engine::general_purpose::STANDARD.encode(&logo.png_bytes);
            let _ = writeln!(
                out,
                "<img src=\"data:image/png;base64,{b64}\" alt=\"Logo\" style=\"max-height:56px;margin-bottom:12px;\"/>"
            );
        }
        let _ = writeln!(out, "<h1>{}</h1>", html_escape(&ir.metadata.title));
        if !ir.metadata.subtitle.is_empty() {
            let _ = writeln!(
                out,
                "<div class=\"sub\">{}</div>",
                html_escape(&ir.metadata.subtitle)
            );
        }
        out.push_str("</div><div class=\"meta-grid\">");
        for (k, v) in [
            (labels.doc_id, &ir.metadata.doc_id),
            (labels.version, &ir.metadata.version),
            (labels.project, &ir.metadata.project_name),
            (labels.author, &ir.metadata.author),
            (labels.date, &ir.metadata.date),
            (labels.classification, &ir.metadata.classification),
        ] {
            if !v.is_empty() {
                let _ = writeln!(
                    out,
                    "<div class=\"meta-item\"><b>{}</b>{}</div>",
                    html_escape(k),
                    html_escape(v)
                );
            }
        }
        out.push_str("</div>");
    }

    for sec in &ir.sections {
        for block in &sec.blocks {
            match block {
                DocBlock::Heading {
                    level,
                    number,
                    text,
                    anchor,
                } => {
                    let tag = match *level {
                        1 => "h1",
                        2 => "h2",
                        _ => "h3",
                    };
                    let full = if number.is_empty() {
                        text.clone()
                    } else {
                        format!("{number}. {text}")
                    };
                    let _ = writeln!(
                        out,
                        "<{tag} class=\"sec\" id=\"{}\">{}</{tag}>",
                        html_escape(anchor),
                        html_escape(&full)
                    );
                }
                DocBlock::Paragraph { text, bold, italic } => {
                    let mut content = html_escape(text);
                    if *bold {
                        content = format!("<strong>{content}</strong>");
                    }
                    if *italic {
                        content = format!("<em>{content}</em>");
                    }
                    let _ = writeln!(out, "<p>{content}</p>");
                }
                DocBlock::BulletList { items } => {
                    out.push_str("<ul>");
                    for it in items {
                        let _ = writeln!(out, "<li>{}</li>", html_escape(it));
                    }
                    out.push_str("</ul>");
                }
                DocBlock::KpiGrid { items } => {
                    out.push_str("<div class=\"kpi-grid\">");
                    for k in items {
                        let cls = tone_class(k.tone);
                        let _ = writeln!(
                            out,
                            "<div class=\"kpi {cls}\"><div class=\"lbl\">{}</div><div class=\"val\">{}</div></div>",
                            html_escape(&k.label),
                            html_escape(&k.value)
                        );
                    }
                    out.push_str("</div>");
                }
                DocBlock::Callout { title, body, tone } => {
                    let cls = tone_class(*tone);
                    let _ = writeln!(
                        out,
                        "<div class=\"callout {cls}\"><strong>{}</strong><br/>{}</div>",
                        html_escape(title),
                        html_escape(body)
                    );
                }
                DocBlock::Table { headers, rows, .. } => {
                    out.push_str("<table><thead><tr>");
                    for h in headers {
                        let _ = write!(out, "<th>{}</th>", html_escape(h));
                    }
                    out.push_str("</tr></thead><tbody>");
                    for row in rows {
                        out.push_str("<tr>");
                        for cell in row {
                            if cell.tone != Tone::Neutral {
                                let cls = tone_class(cell.tone);
                                let _ = write!(
                                    out,
                                    "<td><span class=\"badge {cls}\">{}</span></td>",
                                    html_escape(&cell.text)
                                );
                            } else if cell.bold {
                                let _ = write!(
                                    out,
                                    "<td><strong>{}</strong></td>",
                                    html_escape(&cell.text)
                                );
                            } else {
                                let _ = write!(out, "<td>{}</td>", html_escape(&cell.text));
                            }
                        }
                        out.push_str("</tr>");
                    }
                    out.push_str("</tbody></table>");
                }
                DocBlock::Figure(fig) => {
                    let _ = writeln!(
                        out,
                        "<figure>{}<figcaption>{}</figcaption></figure>",
                        fig.svg_source,
                        html_escape(&fig.caption)
                    );
                }
                DocBlock::PageBreak => {
                    out.push_str("<div style=\"page-break-after:always;\"></div>");
                }
            }
        }
    }

    out.push_str("</main></div></body></html>");
    out
}

fn tone_class(tone: Tone) -> &'static str {
    match tone {
        Tone::Neutral => "",
        Tone::Info => "t-info",
        Tone::Success => "t-success",
        Tone::Warning => "t-warning",
        Tone::Danger => "t-danger",
    }
}

fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            other => out.push(other),
        }
    }
    out
}
