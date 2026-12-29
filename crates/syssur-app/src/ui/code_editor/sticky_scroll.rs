//! VS Code-style sticky scroll for the SysML v2 code editor: pins enclosing
//! `{ ... }` declaration header lines at the top of the scroll viewport with
//! synchronized line numbers, syntax highlighting, smooth push-out, and click-to-jump.

use super::highlight::{color_for_kind, severity_color};
use egui::text::LayoutJob;
use egui::{Align2, Color32, CursorIcon, FontId, Pos2, Rect, Sense, Stroke, TextFormat, Ui};
use std::collections::BTreeMap;
use syssur_lang::highlight::HighlightSpan;
use syssur_model::DiagnosticSeverity;

pub const MAX_STICKY_LINES: usize = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StickyScope {
    /// 1-based line number of the displayed header line.
    pub header_line: usize,
    /// Byte start of the header line in the source text.
    pub header_byte_start: usize,
    /// Byte end (excluding `\r`/`\n`) of the header line in the source text.
    pub header_byte_end: usize,
    /// 1-based line number containing `{`.
    pub open_line: usize,
    /// 1-based line number containing the matching `}`.
    pub close_line: usize,
    /// Byte offset of the matching `}`, or `None` for an unclosed scope.
    pub close_byte: Option<usize>,
    /// Zero-based brace nesting depth.
    pub depth: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActiveStickyEntry<'a> {
    pub scope: &'a StickyScope,
    /// Upward displacement in logical pixels as the scope's closing line pushes the header out.
    pub push_up: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LexState {
    Code,
    LineComment,
    BlockComment,
    DoubleQuote,
    SingleQuote,
}

pub(super) fn line_byte_ranges(src: &str) -> Vec<(usize, usize)> {
    let bytes = src.as_bytes();
    let mut ranges = Vec::new();
    let mut start = 0usize;
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'\n' {
            let end = if i > start && bytes[i - 1] == b'\r' {
                i - 1
            } else {
                i
            };
            ranges.push((start, end));
            start = i + 1;
        }
    }
    let end = if bytes.len() > start && bytes[bytes.len() - 1] == b'\r' {
        bytes.len() - 1
    } else {
        bytes.len()
    };
    ranges.push((start, end));
    ranges
}

fn is_candidate_header_line(line: &str) -> bool {
    let t = line.trim();
    !t.is_empty()
        && !t.starts_with("//")
        && !t.starts_with("/*")
        && !t.starts_with('*')
        && !t.starts_with('}')
}

fn resolve_header_line(src: &str, line_ranges: &[(usize, usize)], open_line: usize) -> usize {
    let idx = open_line.saturating_sub(1);
    if let Some(&(s, e)) = line_ranges.get(idx) {
        let trimmed = src[s..e].trim();
        if !trimmed.is_empty() && trimmed != "{" && !trimmed.starts_with('{') {
            return open_line;
        }
    }
    let min_idx = idx.saturating_sub(3);
    for cand in (min_idx..idx).rev() {
        if let Some(&(s, e)) = line_ranges.get(cand) {
            if is_candidate_header_line(&src[s..e]) {
                return cand + 1;
            }
        }
    }
    open_line
}

/// Scans SysML v2 source for multi-line `{ ... }` scopes while ignoring comments,
/// double-quoted strings, and single-quoted unrestricted names.
pub fn compute_sticky_scopes(src: &str) -> Vec<StickyScope> {
    if src.is_empty() {
        return Vec::new();
    }
    let line_ranges = line_byte_ranges(src);
    let total_lines = line_ranges.len();
    let bytes = src.as_bytes();
    let mut scopes = Vec::new();
    let mut stack: Vec<(usize, usize, usize)> = Vec::new(); // (header_line, open_line, depth)
    let mut state = LexState::Code;
    let mut line = 1usize;
    let mut i = 0usize;

    while i < bytes.len() {
        let b = bytes[i];
        match state {
            LexState::Code => match b {
                b'\n' => {
                    line += 1;
                    i += 1;
                }
                b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'/' => {
                    state = LexState::LineComment;
                    i += 2;
                }
                b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'*' => {
                    state = LexState::BlockComment;
                    i += 2;
                }
                b'"' => {
                    state = LexState::DoubleQuote;
                    i += 1;
                }
                b'\'' => {
                    state = LexState::SingleQuote;
                    i += 1;
                }
                b'{' => {
                    let header_line = resolve_header_line(src, &line_ranges, line);
                    let depth = stack.len();
                    stack.push((header_line, line, depth));
                    i += 1;
                }
                b'}' => {
                    if let Some((header_line, open_line, depth)) = stack.pop() {
                        if line > open_line {
                            if let Some(&(hs, he)) = line_ranges.get(header_line.saturating_sub(1))
                            {
                                if !src[hs..he].trim().is_empty() {
                                    scopes.push(StickyScope {
                                        header_line,
                                        header_byte_start: hs,
                                        header_byte_end: he,
                                        open_line,
                                        close_line: line,
                                        close_byte: Some(i),
                                        depth,
                                    });
                                }
                            }
                        }
                    }
                    i += 1;
                }
                _ => i += 1,
            },
            LexState::LineComment => {
                if b == b'\n' {
                    line += 1;
                    state = LexState::Code;
                }
                i += 1;
            }
            LexState::BlockComment => {
                if b == b'\n' {
                    line += 1;
                    i += 1;
                } else if b == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                    state = LexState::Code;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            LexState::DoubleQuote => {
                if b == b'\\' && i + 1 < bytes.len() {
                    if bytes[i + 1] == b'\n' {
                        line += 1;
                    }
                    i += 2;
                } else {
                    if b == b'\n' {
                        line += 1;
                    } else if b == b'"' {
                        state = LexState::Code;
                    }
                    i += 1;
                }
            }
            LexState::SingleQuote => {
                if b == b'\\' && i + 1 < bytes.len() {
                    if bytes[i + 1] == b'\n' {
                        line += 1;
                    }
                    i += 2;
                } else {
                    if b == b'\n' {
                        line += 1;
                    } else if b == b'\'' {
                        state = LexState::Code;
                    }
                    i += 1;
                }
            }
        }
    }

    for (header_line, open_line, depth) in stack {
        if total_lines > open_line {
            if let Some(&(hs, he)) = line_ranges.get(header_line.saturating_sub(1)) {
                if !src[hs..he].trim().is_empty() {
                    scopes.push(StickyScope {
                        header_line,
                        header_byte_start: hs,
                        header_byte_end: he,
                        open_line,
                        close_line: total_lines,
                        close_byte: None,
                        depth,
                    });
                }
            }
        }
    }

    scopes.sort_by_key(|s| (s.header_line, s.depth));
    scopes
}

/// Computes the ordered stack of enclosing sticky headers visible at `scrolled_top_y`,
/// along with smooth upward push-out offsets near each scope's closing brace.
pub fn compute_active_sticky<'a>(
    scopes: &'a [StickyScope],
    scrolled_top_y: f32,
    row_h: f32,
    max_lines: usize,
) -> Vec<ActiveStickyEntry<'a>> {
    if scopes.is_empty() || row_h <= 0.0 || max_lines == 0 || scrolled_top_y <= 0.5 {
        return Vec::new();
    }

    let mut active = Vec::new();
    let mut parent: Option<&StickyScope> = None;

    for slot in 0..max_lines {
        let slot_top_y = slot as f32 * row_h;
        let target_depth = parent.map_or(0, |p| p.depth + 1);
        let picked = scopes
            .iter()
            .filter(|s| s.depth == target_depth)
            .filter(|s| match parent {
                Some(p) => {
                    s.open_line >= p.open_line
                        && s.close_line <= p.close_line
                        && s.header_line > p.header_line
                }
                None => true,
            })
            .filter(|s| {
                let header_y = (s.header_line.saturating_sub(1)) as f32 * row_h - scrolled_top_y;
                let close_y = (s.close_line.saturating_sub(1)) as f32 * row_h - scrolled_top_y;
                header_y < slot_top_y - 0.5 && close_y > slot_top_y
            })
            .max_by_key(|s| s.header_line);

        let Some(scope) = picked else {
            break;
        };
        let close_y = (scope.close_line.saturating_sub(1)) as f32 * row_h - scrolled_top_y;
        let slot_bottom_y = (slot + 1) as f32 * row_h;
        let push_up = (slot_bottom_y - close_y).clamp(0.0, row_h);
        active.push(ActiveStickyEntry { scope, push_up });
        parent = Some(scope);
    }

    active
}

pub struct StickyOverlayParams<'a> {
    pub display_file: &'a str,
    pub text: &'a str,
    pub scopes: &'a [StickyScope],
    pub line_numbers: &'a [usize],
    pub syntax_spans: Option<&'a [HighlightSpan]>,
    pub line_sevs: &'a BTreeMap<usize, DiagnosticSeverity>,
    pub viewport: Rect,
    pub code_origin_x: f32,
    pub code_origin_y: f32,
    pub row_h: f32,
    pub gutter_w: f32,
    pub fold_gutter_w: f32,
    pub show_line_numbers: bool,
    pub mono_font: &'a FontId,
    pub default_fg: Color32,
    pub dark_mode: bool,
}

fn clamp_char_boundary(src: &str, idx: usize) -> usize {
    let mut pos = idx.min(src.len());
    while pos > 0 && !src.is_char_boundary(pos) {
        pos -= 1;
    }
    pos
}

struct StickyLineStyle<'a> {
    syntax_spans: Option<&'a [HighlightSpan]>,
    mono_font: &'a FontId,
    default_fg: Color32,
    dark_mode: bool,
    line_height: f32,
}

fn build_sticky_line_job(
    full_text: &str,
    line_start: usize,
    line_end: usize,
    style: &StickyLineStyle<'_>,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    job.keep_trailing_whitespace = true;

    let ls = clamp_char_boundary(full_text, line_start);
    let le = clamp_char_boundary(full_text, line_end.max(ls));
    let line_str = &full_text[ls..le];
    if line_str.is_empty() {
        return job;
    }

    let Some(spans) = style.syntax_spans else {
        job.append(
            line_str,
            0.0,
            TextFormat {
                font_id: style.mono_font.clone(),
                color: style.default_fg,
                line_height: Some(style.line_height),
                ..Default::default()
            },
        );
        return job;
    };

    let line_len = line_str.len();
    let mut cursor = 0usize;
    for sp in spans {
        if sp.end <= ls {
            continue;
        }
        if sp.start >= le {
            break;
        }
        let a = clamp_char_boundary(line_str, sp.start.saturating_sub(ls));
        let b = clamp_char_boundary(line_str, (sp.end.min(le)).saturating_sub(ls));
        if a > cursor {
            job.append(
                &line_str[cursor..a],
                0.0,
                TextFormat {
                    font_id: style.mono_font.clone(),
                    color: style.default_fg,
                    line_height: Some(style.line_height),
                    ..Default::default()
                },
            );
        }
        if a < b {
            let (fg, italics) = color_for_kind(sp.kind, style.dark_mode, style.default_fg);
            job.append(
                &line_str[a..b],
                0.0,
                TextFormat {
                    font_id: style.mono_font.clone(),
                    color: fg,
                    italics,
                    line_height: Some(style.line_height),
                    ..Default::default()
                },
            );
            cursor = b;
        }
    }
    if cursor < line_len {
        job.append(
            &line_str[cursor..line_len],
            0.0,
            TextFormat {
                font_id: style.mono_font.clone(),
                color: style.default_fg,
                line_height: Some(style.line_height),
                ..Default::default()
            },
        );
    }
    job
}

/// Paints the pinned sticky-scroll header stack over the top edge of the code editor
/// viewport and returns the clicked `StickyScope`, if any.
pub fn paint_sticky_scroll_overlay<'a>(
    ui: &mut Ui,
    params: &StickyOverlayParams<'a>,
) -> Option<&'a StickyScope> {
    let viewport = params.viewport;
    let row_h = params.row_h;
    if row_h <= 0.0 || viewport.height() < row_h * 4.0 {
        return None;
    }
    let effective_max = MAX_STICKY_LINES.min(((viewport.height() * 0.35) / row_h).floor() as usize);
    if effective_max == 0 {
        return None;
    }
    let scrolled_top_y = viewport.top() - params.code_origin_y;
    let active = compute_active_sticky(params.scopes, scrolled_top_y, row_h, effective_max);
    if active.is_empty() {
        return None;
    }

    let bg_normal = if params.dark_mode {
        Color32::from_rgb(30, 34, 43)
    } else {
        Color32::from_rgb(246, 248, 252)
    };
    let bg_hover = if params.dark_mode {
        Color32::from_rgb(42, 48, 60)
    } else {
        Color32::from_rgb(232, 238, 248)
    };
    let gutter_bg = if params.dark_mode {
        Color32::from_rgb(24, 27, 34)
    } else {
        Color32::from_rgb(238, 241, 246)
    };
    let border_col = if params.dark_mode {
        Color32::from_rgb(45, 50, 62)
    } else {
        Color32::from_rgb(208, 214, 224)
    };
    let num_color = if params.dark_mode {
        Color32::from_rgb(108, 118, 136)
    } else {
        Color32::from_rgb(120, 130, 145)
    };

    let code_left = viewport.left() + params.gutter_w;
    let font_row_h = ui.fonts_mut(|fonts| fonts.row_height(params.mono_font));
    let mut prev_bottom = viewport.top();
    let mut clicked: Option<&'a StickyScope> = None;
    let mut stack_bottom = viewport.top();

    for (i, entry) in active.iter().enumerate() {
        let row_top = viewport.top() + i as f32 * row_h - entry.push_up;
        let row_bottom = row_top + row_h;
        let clip_top = if i == 0 { viewport.top() } else { prev_bottom };
        let clip_bottom = row_bottom.min(viewport.bottom());
        if clip_bottom <= clip_top {
            continue;
        }
        let clip_rect = Rect::from_min_max(
            Pos2::new(viewport.left(), clip_top),
            Pos2::new(viewport.right(), clip_bottom),
        );
        let resp = ui.interact(
            clip_rect,
            ui.scope_id().with((
                "sticky_scroll_row",
                params.display_file,
                entry.scope.header_line,
            )),
            Sense::click(),
        );
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if resp.clicked() {
            clicked = Some(entry.scope);
        }

        let row_bg = if resp.hovered() { bg_hover } else { bg_normal };
        let row_painter = ui.painter().with_clip_rect(clip_rect);
        row_painter.rect_filled(clip_rect, 0.0, row_bg);

        if params.show_line_numbers && params.gutter_w > 0.0 {
            let gutter_rect = Rect::from_min_max(
                Pos2::new(viewport.left(), clip_top),
                Pos2::new(code_left, clip_bottom),
            );
            let g_bg = if resp.hovered() { bg_hover } else { gutter_bg };
            row_painter.rect_filled(gutter_rect, 0.0, g_bg);
            let border_x = code_left - 1.0;
            row_painter.line_segment(
                [
                    Pos2::new(border_x, clip_top),
                    Pos2::new(border_x, clip_bottom),
                ],
                Stroke::new(1.0, border_col),
            );
            let source_line = params
                .line_numbers
                .get(entry.scope.header_line.saturating_sub(1))
                .copied()
                .unwrap_or(entry.scope.header_line);
            if let Some(&sev) = params.line_sevs.get(&source_line) {
                row_painter.circle_filled(
                    Pos2::new(viewport.left() + 7.0, row_top + row_h * 0.5),
                    3.2,
                    severity_color(sev, params.dark_mode),
                );
            }
            row_painter.text(
                Pos2::new(
                    code_left - params.fold_gutter_w - 6.0,
                    row_top + (params.row_h - font_row_h).max(0.0) * 0.5,
                ),
                Align2::RIGHT_TOP,
                format!("{source_line}"),
                params.mono_font.clone(),
                num_color,
            );
        }

        let code_clip = Rect::from_min_max(
            Pos2::new(code_left, clip_top),
            Pos2::new(viewport.right(), clip_bottom),
        );
        let job = build_sticky_line_job(
            params.text,
            entry.scope.header_byte_start,
            entry.scope.header_byte_end,
            &StickyLineStyle {
                syntax_spans: params.syntax_spans,
                mono_font: params.mono_font,
                default_fg: params.default_fg,
                dark_mode: params.dark_mode,
                line_height: params.row_h,
            },
        );
        let galley = ui.fonts_mut(|f| f.layout_job(job));
        ui.painter().with_clip_rect(code_clip).galley(
            Pos2::new(params.code_origin_x, row_top),
            galley,
            params.default_fg,
        );

        prev_bottom = clip_bottom;
        stack_bottom = clip_bottom;
    }

    if stack_bottom > viewport.top() {
        let vp_painter = ui.painter().with_clip_rect(viewport);
        vp_painter.line_segment(
            [
                Pos2::new(viewport.left(), stack_bottom),
                Pos2::new(viewport.right(), stack_bottom),
            ],
            Stroke::new(1.0, border_col),
        );
        let base_alpha = if params.dark_mode { 55u8 } else { 28u8 };
        for (idx, frac) in [1.0f32, 0.55, 0.25].iter().enumerate() {
            let y0 = stack_bottom + 1.0 + idx as f32;
            let strip = Rect::from_min_max(
                Pos2::new(viewport.left(), y0),
                Pos2::new(viewport.right(), (y0 + 1.2).min(viewport.bottom())),
            );
            if strip.height() > 0.0 {
                let a = (base_alpha as f32 * frac) as u8;
                vp_painter.rect_filled(strip, 0.0, Color32::from_black_alpha(a));
            }
        }
    }

    clicked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_nested_scopes_and_ignores_comments_strings_single_line_and_quotes() {
        let src = "\
package Demo {
    // fake { comment
    /* multi
       } fake { */
    part def 'quoted { name }' {
        doc /* { ignored } */
        attribute label = \"} not a brace {\";
        part singleLine { attribute x; }
        part child {
            attribute y;
        }
    }
    part unclosed {
        attribute z;
";
        let scopes = compute_sticky_scopes(src);
        let summary: Vec<(usize, usize, usize, usize)> = scopes
            .iter()
            .map(|s| (s.header_line, s.open_line, s.close_line, s.depth))
            .collect();
        assert_eq!(
            summary,
            vec![(1, 1, 15, 0), (5, 5, 12, 1), (9, 9, 11, 2), (13, 13, 15, 1),]
        );
        assert_eq!(
            &src[scopes[1].header_byte_start..scopes[1].header_byte_end],
            "    part def 'quoted { name }' {"
        );
    }

    #[test]
    fn resolves_allman_brace_header_line() {
        let src = "package Allman\n{\n    part def A\n    {\n        attribute x;\n    }\n}\n";
        let scopes = compute_sticky_scopes(src);
        assert_eq!(scopes.len(), 2);
        assert_eq!(scopes[0].header_line, 1);
        assert_eq!(scopes[0].open_line, 2);
        assert_eq!(scopes[0].close_line, 7);
        assert_eq!(scopes[1].header_line, 3);
        assert_eq!(scopes[1].open_line, 4);
        assert_eq!(scopes[1].close_line, 6);
    }

    #[test]
    fn compute_active_sticky_handles_top_nesting_push_out_and_cap() {
        let row_h = 20.0;
        let scopes = vec![
            StickyScope {
                header_line: 1,
                header_byte_start: 0,
                header_byte_end: 10,
                open_line: 1,
                close_line: 40,
                close_byte: Some(10),
                depth: 0,
            },
            StickyScope {
                header_line: 2,
                header_byte_start: 11,
                header_byte_end: 20,
                open_line: 2,
                close_line: 20,
                close_byte: Some(20),
                depth: 1,
            },
            StickyScope {
                header_line: 3,
                header_byte_start: 21,
                header_byte_end: 30,
                open_line: 3,
                close_line: 10,
                close_byte: Some(30),
                depth: 2,
            },
        ];

        // At scroll top, nothing is pinned.
        assert!(compute_active_sticky(&scopes, 0.0, row_h, 5).is_empty());

        // Deep inside scope 3 (top = line 6, y = 100): all 3 pinned with zero push-out.
        let active = compute_active_sticky(&scopes, 100.0, row_h, 5);
        assert_eq!(
            active
                .iter()
                .map(|e| (e.scope.header_line, e.push_up))
                .collect::<Vec<_>>(),
            vec![(1, 0.0), (2, 0.0), (3, 0.0)]
        );

        // Cap limits stack depth.
        let capped = compute_active_sticky(&scopes, 100.0, row_h, 2);
        assert_eq!(capped.len(), 2);
        assert_eq!(capped[0].scope.header_line, 1);
        assert_eq!(capped[1].scope.header_line, 2);

        // Near close_line 10 (y = 180). With scroll_y = 130, close_y = 50 while slot 2 bottom = 60 -> push_up = 10.
        let pushing = compute_active_sticky(&scopes, 130.0, row_h, 5);
        assert_eq!(pushing.len(), 3);
        assert!((pushing[2].push_up - 10.0).abs() < 1e-4);

        // After close_line 10 (scroll_y = 150, close_y = 30 <= slot 2 top = 40): scope 3 popped.
        let popped = compute_active_sticky(&scopes, 150.0, row_h, 5);
        assert_eq!(
            popped
                .iter()
                .map(|e| e.scope.header_line)
                .collect::<Vec<_>>(),
            vec![1, 2]
        );
    }
}
