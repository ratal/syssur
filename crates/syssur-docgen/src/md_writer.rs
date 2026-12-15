//! GitHub-Flavored Markdown report writer from `DocumentIR`.

use crate::ir::{DocBlock, DocumentIR};
use std::fmt::Write as _;

pub fn generate_markdown(ir: &DocumentIR) -> String {
    let labels = ir.metadata.locale.labels();
    let mut out = String::with_capacity(8 * 1024);

    let _ = writeln!(out, "# {}\n", ir.metadata.title);
    if !ir.metadata.subtitle.is_empty() {
        let _ = writeln!(out, "_{}_\n", ir.metadata.subtitle);
    }

    if ir.include_cover {
        let _ = writeln!(out, "| Field | Value |");
        let _ = writeln!(out, "| :--- | :--- |");
        for (k, v) in [
            (labels.doc_id, &ir.metadata.doc_id),
            (labels.version, &ir.metadata.version),
            (labels.project, &ir.metadata.project_name),
            (labels.author, &ir.metadata.author),
            (labels.date, &ir.metadata.date),
            (labels.classification, &ir.metadata.classification),
        ] {
            if !v.is_empty() {
                let _ = writeln!(out, "| **{}** | {} |", md_cell(k), md_cell(v));
            }
        }
        out.push('\n');
    }

    if ir.include_toc {
        let _ = writeln!(out, "## {}\n", labels.toc);
        for sec in &ir.sections {
            let _ = writeln!(out, "- {}. {}", sec.number, sec.title);
        }
        out.push('\n');
    }

    for sec in &ir.sections {
        for block in &sec.blocks {
            match block {
                DocBlock::Heading {
                    level,
                    number,
                    text,
                    ..
                } => {
                    let hashes = match *level {
                        1 => "##",
                        2 => "###",
                        _ => "####",
                    };
                    if number.is_empty() {
                        let _ = writeln!(out, "{hashes} {text}\n");
                    } else {
                        let _ = writeln!(out, "{hashes} {number}. {text}\n");
                    }
                }
                DocBlock::Paragraph { text, bold, italic } => {
                    if *bold {
                        let _ = writeln!(out, "**{text}**\n");
                    } else if *italic {
                        let _ = writeln!(out, "*{text}*\n");
                    } else {
                        let _ = writeln!(out, "{text}\n");
                    }
                }
                DocBlock::BulletList { items } => {
                    for it in items {
                        let _ = writeln!(out, "- {it}");
                    }
                    out.push('\n');
                }
                DocBlock::KpiGrid { items } => {
                    let _ = writeln!(out, "| Metric | Value |");
                    let _ = writeln!(out, "| :--- | :--- |");
                    for k in items {
                        let _ =
                            writeln!(out, "| {} | **{}** |", md_cell(&k.label), md_cell(&k.value));
                    }
                    out.push('\n');
                }
                DocBlock::Callout { title, body, .. } => {
                    let _ = writeln!(out, "> **{title}**  ");
                    let _ = writeln!(out, "> {body}\n");
                }
                DocBlock::Table { headers, rows, .. } => {
                    let _ = writeln!(
                        out,
                        "| {} |",
                        headers
                            .iter()
                            .map(|h| md_cell(h))
                            .collect::<Vec<_>>()
                            .join(" | ")
                    );
                    let _ = writeln!(out, "| {} |", vec![":---"; headers.len()].join(" | "));
                    for row in rows {
                        let _ = writeln!(
                            out,
                            "| {} |",
                            row.iter()
                                .map(|c| md_cell(&c.text))
                                .collect::<Vec<_>>()
                                .join(" | ")
                        );
                    }
                    out.push('\n');
                }
                DocBlock::Figure(fig) => {
                    let _ = writeln!(
                        out,
                        "> _[Vector SVG Diagram: {} ({:.0}×{:.0}px)]_\n",
                        fig.caption, fig.width, fig.height
                    );
                }
                DocBlock::PageBreak => {
                    out.push_str("---\n\n");
                }
            }
        }
    }

    out
}

fn md_cell(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}
