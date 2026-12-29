//! SysML v2 syntax color palette and layered `LayoutJob` builder combining AST syntax
//! coloring, inline linter/semantic underlines, and search-match highlights.

use egui::{text::LayoutJob, Color32, FontId, Stroke, TextFormat};
use syssur_lang::highlight::{HighlightKind, HighlightSpan};
use syssur_model::{DiagnosticItem, DiagnosticSeverity};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeMatch {
    pub byte_start: usize,
    pub byte_end: usize,
    pub char_start: usize,
    pub char_end: usize,
    pub line: usize,
}

/// Finds all matches of `query` in `text` with exact UTF-8 byte & char spans + 1-based line numbers.
pub fn find_code_matches(text: &str, query: &str, case_sensitive: bool) -> Vec<CodeMatch> {
    if query.is_empty() || text.is_empty() {
        return Vec::new();
    }
    let query_chars: Vec<char> = query
        .chars()
        .map(|c| {
            if case_sensitive {
                c
            } else {
                c.to_lowercase().next().unwrap_or(c)
            }
        })
        .collect();
    if query_chars.is_empty() {
        return Vec::new();
    }
    let mut text_chars: Vec<(usize, char, usize)> = Vec::new();
    let mut line = 1usize;
    for (byte_idx, ch) in text.char_indices() {
        let folded = if case_sensitive {
            ch
        } else {
            ch.to_lowercase().next().unwrap_or(ch)
        };
        text_chars.push((byte_idx, folded, line));
        if ch == '\n' {
            line += 1;
        }
    }
    let qlen = query_chars.len();
    let mut matches = Vec::new();
    let mut i = 0usize;
    while i + qlen <= text_chars.len() {
        if (0..qlen).all(|k| text_chars[i + k].1 == query_chars[k]) {
            let byte_start = text_chars[i].0;
            let byte_end = if i + qlen < text_chars.len() {
                text_chars[i + qlen].0
            } else {
                text.len()
            };
            matches.push(CodeMatch {
                byte_start,
                byte_end,
                char_start: i,
                char_end: i + qlen,
                line: text_chars[i].2,
            });
            i += qlen;
        } else {
            i += 1;
        }
    }
    matches
}

pub fn severity_color(sev: DiagnosticSeverity, dark_mode: bool) -> Color32 {
    if dark_mode {
        match sev {
            DiagnosticSeverity::Error => Color32::from_rgb(245, 105, 105),
            DiagnosticSeverity::Warning => Color32::from_rgb(240, 190, 75),
            DiagnosticSeverity::Info => Color32::from_rgb(110, 190, 250),
            DiagnosticSeverity::Hint => Color32::from_rgb(145, 160, 175),
        }
    } else {
        match sev {
            DiagnosticSeverity::Error => Color32::from_rgb(205, 35, 35),
            DiagnosticSeverity::Warning => Color32::from_rgb(185, 120, 10),
            DiagnosticSeverity::Info => Color32::from_rgb(25, 110, 195),
            DiagnosticSeverity::Hint => Color32::from_rgb(100, 110, 125),
        }
    }
}

pub fn color_for_kind(
    kind: HighlightKind,
    dark_mode: bool,
    default_fg: Color32,
) -> (Color32, bool) {
    if dark_mode {
        match kind {
            HighlightKind::Keyword => (Color32::from_rgb(198, 134, 240), false),
            HighlightKind::Modifier => (Color32::from_rgb(138, 173, 244), false),
            HighlightKind::TypeName => (Color32::from_rgb(104, 211, 200), false),
            HighlightKind::ElementName => (Color32::from_rgb(226, 232, 245), false),
            HighlightKind::Namespace => (Color32::from_rgb(232, 198, 120), false),
            HighlightKind::Metadata => (Color32::from_rgb(240, 145, 195), false),
            HighlightKind::String => (Color32::from_rgb(152, 212, 136), false),
            HighlightKind::UnrestrictedName => (Color32::from_rgb(218, 202, 138), false),
            HighlightKind::Number => (Color32::from_rgb(240, 170, 108), false),
            HighlightKind::DocComment => (Color32::from_rgb(132, 176, 138), true),
            HighlightKind::Comment => (Color32::from_rgb(130, 140, 156), true),
            HighlightKind::Operator => (Color32::from_rgb(168, 204, 230), false),
            HighlightKind::Punctuation => (Color32::from_rgb(175, 182, 196), false),
            HighlightKind::Error => (Color32::from_rgb(245, 115, 115), false),
            HighlightKind::Plain => (default_fg, false),
        }
    } else {
        match kind {
            HighlightKind::Keyword => (Color32::from_rgb(135, 35, 165), false),
            HighlightKind::Modifier => (Color32::from_rgb(35, 80, 175), false),
            HighlightKind::TypeName => (Color32::from_rgb(15, 125, 125), false),
            HighlightKind::ElementName => (Color32::from_rgb(30, 40, 65), false),
            HighlightKind::Namespace => (Color32::from_rgb(150, 95, 10), false),
            HighlightKind::Metadata => (Color32::from_rgb(175, 45, 120), false),
            HighlightKind::String => (Color32::from_rgb(45, 125, 45), false),
            HighlightKind::UnrestrictedName => (Color32::from_rgb(130, 100, 20), false),
            HighlightKind::Number => (Color32::from_rgb(175, 85, 15), false),
            HighlightKind::DocComment => (Color32::from_rgb(55, 115, 65), true),
            HighlightKind::Comment => (Color32::from_rgb(105, 115, 125), true),
            HighlightKind::Operator => (Color32::from_rgb(50, 95, 140), false),
            HighlightKind::Punctuation => (Color32::from_rgb(90, 95, 110), false),
            HighlightKind::Error => (Color32::from_rgb(205, 35, 35), false),
            HighlightKind::Plain => (default_fg, false),
        }
    }
}

fn clamp_char_boundary(src: &str, idx: usize) -> usize {
    let mut pos = idx.min(src.len());
    while pos > 0 && !src.is_char_boundary(pos) {
        pos -= 1;
    }
    pos
}

pub struct CodeLayoutStyle<'a> {
    pub mono_font: &'a FontId,
    pub default_fg: Color32,
    pub dark_mode: bool,
    pub wrap_width: f32,
    pub line_height: f32,
}

/// Builds a `LayoutJob` composing syntax highlight spans, diagnostic underlines, and search matches.
pub fn build_code_layout_job(
    src: &str,
    syntax_spans: Option<&[HighlightSpan]>,
    diags: &[&DiagnosticItem],
    matches: &[CodeMatch],
    active_match_idx: usize,
    style: &CodeLayoutStyle<'_>,
) -> LayoutJob {
    let CodeLayoutStyle {
        mono_font,
        default_fg,
        dark_mode,
        wrap_width,
        line_height,
    } = *style;
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width;
    job.keep_trailing_whitespace = true;

    if src.is_empty() {
        return job;
    }

    let len = src.len();
    let mut diag_ranges: Vec<(usize, usize, DiagnosticSeverity)> = Vec::new();
    for d in diags {
        let s = clamp_char_boundary(src, d.span.start);
        let e = clamp_char_boundary(src, d.span.end);
        if s < e {
            diag_ranges.push((s, e, d.severity));
        } else if d.span.start < len {
            // Zero-width span at a valid offset: underline the next single character so it stays visible.
            let cs = clamp_char_boundary(src, d.span.start);
            if let Some(ch) = src[cs..].chars().next() {
                let ce = (cs + ch.len_utf8()).min(len);
                if cs < ce {
                    diag_ranges.push((cs, ce, d.severity));
                }
            }
        }
    }

    let mut boundaries: Vec<usize> = Vec::with_capacity(
        2 + syntax_spans.map_or(0, |s| s.len() * 2) + diag_ranges.len() * 2 + matches.len() * 2,
    );
    boundaries.push(0);
    boundaries.push(len);

    if let Some(spans) = syntax_spans {
        for s in spans {
            boundaries.push(clamp_char_boundary(src, s.start));
            boundaries.push(clamp_char_boundary(src, s.end));
        }
    }
    for &(s, e, _) in &diag_ranges {
        boundaries.push(s);
        boundaries.push(e);
    }
    for m in matches {
        boundaries.push(clamp_char_boundary(src, m.byte_start));
        boundaries.push(clamp_char_boundary(src, m.byte_end));
    }

    boundaries.sort_unstable();
    boundaries.dedup();

    let mut syntax_cursor = 0usize;
    let cur_match = if matches.is_empty() {
        None
    } else {
        Some(active_match_idx % matches.len())
    };

    for pair in boundaries.windows(2) {
        let a = pair[0];
        let b = pair[1];
        if a >= b {
            continue;
        }

        let mut fg = default_fg;
        let mut italics = false;
        if let Some(spans) = syntax_spans {
            while syntax_cursor < spans.len() && spans[syntax_cursor].end <= a {
                syntax_cursor += 1;
            }
            if let Some(sp) = spans.get(syntax_cursor) {
                if sp.start <= a && sp.end >= b {
                    let (c, it) = color_for_kind(sp.kind, dark_mode, default_fg);
                    fg = c;
                    italics = it;
                }
            }
        }

        // Highest-severity overlapping diagnostic (Error < Warning < Info < Hint).
        let diag_sev = diag_ranges
            .iter()
            .filter(|&&(ds, de, _)| ds < b && de > a)
            .map(|&(_, _, sev)| sev)
            .min();
        let underline = match diag_sev {
            Some(sev) => Stroke::new(1.5, severity_color(sev, dark_mode)),
            None => Stroke::NONE,
        };

        let mut bg = Color32::TRANSPARENT;
        if let Some(m_idx) = matches
            .iter()
            .position(|m| m.byte_start < b && m.byte_end > a)
        {
            if Some(m_idx) == cur_match {
                fg = Color32::from_rgb(15, 18, 24);
                bg = Color32::from_rgb(225, 155, 45);
            } else {
                fg = Color32::from_gray(240);
                bg = Color32::from_rgb(95, 82, 32);
            }
        }

        job.append(
            &src[a..b],
            0.0,
            TextFormat {
                font_id: mono_font.clone(),
                color: fg,
                background: bg,
                italics,
                underline,
                line_height: Some(line_height),
                ..Default::default()
            },
        );
    }

    job
}

#[cfg(test)]
mod tests {
    use super::*;
    use syssur_lang::highlight::highlight_sysml;
    use syssur_model::Span;

    #[test]
    fn layout_job_covers_entire_utf8_source_with_syntax_diag_and_search() {
        let src = "package Demo {\n    // temp ≤ 80 °C\n    part def Motor;\n}\n";
        let syntax = highlight_sysml(src);
        let motor_pos = src.find("Motor").unwrap();
        let diag = DiagnosticItem {
            severity: DiagnosticSeverity::Warning,
            message: "test warn".to_string(),
            span: Span::new("demo.sysml", motor_pos, motor_pos + 5),
            rule: Some("naming-convention".to_string()),
            is_lint: true,
            fixes: Vec::new(),
        };
        let matches = find_code_matches(src, "Motor", true);
        let job = build_code_layout_job(
            src,
            Some(&syntax),
            &[&diag],
            &matches,
            0,
            &CodeLayoutStyle {
                mono_font: &FontId::monospace(13.0),
                default_fg: Color32::WHITE,
                dark_mode: true,
                wrap_width: f32::INFINITY,
                line_height: 18.0,
            },
        );
        assert_eq!(job.text, src);
        assert!(!job.sections.is_empty());
        assert_eq!(
            job.sections.first().unwrap().byte_range.start,
            egui::text::ByteIndex(0)
        );
        assert_eq!(
            job.sections.last().unwrap().byte_range.end,
            egui::text::ByteIndex(src.len())
        );
        assert!(job
            .sections
            .iter()
            .any(|s| s.format.underline != Stroke::NONE));
        assert!(job
            .sections
            .iter()
            .any(|s| s.format.background != Color32::TRANSPARENT));
        assert!(job
            .sections
            .iter()
            .all(|section| section.format.line_height == Some(18.0)));
    }

    #[test]
    fn code_search_finds_utf8_matches_case_modes_and_lines() {
        let src =
            "package Demo {\n  part def Pump; // température ≤ 80 °C\n  part pump1 : Pump;\n}\n";
        assert!(find_code_matches(src, "", false).is_empty());
        assert!(find_code_matches(src, "MissingToken", false).is_empty());

        let ci = find_code_matches(src, "pump", false);
        assert_eq!(ci.len(), 3);
        assert_eq!(ci[0].line, 2);
        assert_eq!(&src[ci[0].byte_start..ci[0].byte_end], "Pump");
        assert_eq!(ci[1].line, 3);
        assert_eq!(&src[ci[1].byte_start..ci[1].byte_end], "pump");
        assert_eq!(ci[2].line, 3);
        assert_eq!(&src[ci[2].byte_start..ci[2].byte_end], "Pump");

        let cs = find_code_matches(src, "Pump", true);
        assert_eq!(cs.len(), 2);
        assert_eq!(cs[0].line, 2);
        assert_eq!(cs[1].line, 3);
    }
}
