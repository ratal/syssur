use super::state::CodeEditorState;
use super::sticky_scroll::{compute_sticky_scopes, StickyScope};
use syssur_collab::ProjectCollab;
use syssur_lang::highlight::{highlight_sysml, HighlightSpan};
use syssur_model::{DiagnosticItem, DiagnosticSeverity};

pub(super) fn fnv1a64(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

pub(super) fn char_to_byte_idx(s: &str, char_idx: usize) -> usize {
    if char_idx == 0 {
        return 0;
    }
    s.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}

pub(super) fn byte_to_char_idx(s: &str, byte_idx: usize) -> usize {
    let mut clamped = byte_idx.min(s.len());
    while clamped > 0 && !s.is_char_boundary(clamped) {
        clamped -= 1;
    }
    s[..clamped].chars().count()
}

fn clamp_char_boundary(s: &str, idx: usize) -> usize {
    let mut b = idx.min(s.len());
    while b > 0 && !s.is_char_boundary(b) {
        b -= 1;
    }
    b
}

/// Converts a `[byte_start..byte_end]` jump span to a header-line selection `(char_start, char_end)`
/// when the span covers a multi-line declaration block, keeping single-line spans intact.
pub fn clamp_jump_selection_to_header_line(
    src: &str,
    byte_start: usize,
    byte_end: usize,
) -> (usize, usize) {
    let s = clamp_char_boundary(src, byte_start);
    let raw_e = clamp_char_boundary(src, byte_end.max(s));
    let e = match src[s..raw_e].find('\n') {
        Some(nl_off) => {
            let trimmed = src[s..s + nl_off].trim_end();
            s + trimmed.len()
        }
        None => raw_e,
    };
    (byte_to_char_idx(src, s), byte_to_char_idx(src, e))
}

pub(super) fn line_col_1based(s: &str, byte_idx: usize) -> (usize, usize) {
    let clamped = byte_idx.min(s.len());
    let mut b = clamped;
    while b > 0 && !s.is_char_boundary(b) {
        b -= 1;
    }
    let prefix = &s[..b];
    let line = prefix.bytes().filter(|&x| x == b'\n').count() + 1;
    let col = prefix
        .rsplit('\n')
        .next()
        .map(|l| l.chars().count() + 1)
        .unwrap_or(1);
    (line, col)
}

pub(super) fn update_cached_highlights<'a>(
    state: &'a mut CodeEditorState,
    file: &str,
    src: &str,
    enabled: bool,
) -> Option<&'a [HighlightSpan]> {
    if !enabled {
        return None;
    }
    let hash = fnv1a64(src);
    if state.cached_file != file || state.cached_hash != hash {
        state.cached_file = file.to_string();
        state.cached_hash = hash;
        state.cached_spans = highlight_sysml(src);
    }
    Some(&state.cached_spans)
}

pub(super) fn update_cached_sticky_scopes<'a>(
    state: &'a mut CodeEditorState,
    file: &str,
    src: &str,
    enabled: bool,
) -> &'a [StickyScope] {
    if !enabled {
        return &[];
    }
    let hash = fnv1a64(src);
    if state.cached_sticky_file != file || state.cached_sticky_hash != hash {
        state.cached_sticky_file = file.to_string();
        state.cached_sticky_hash = hash;
        state.cached_sticky_scopes = compute_sticky_scopes(src);
    }
    &state.cached_sticky_scopes
}

pub(super) fn try_auto_indent(
    text: &mut String,
    prev_len: usize,
    cursor_char: usize,
) -> Option<usize> {
    if text.len() != prev_len + 1 || cursor_char == 0 {
        return None;
    }
    let cursor_byte = char_to_byte_idx(text, cursor_char);
    if cursor_byte == 0 || text.as_bytes().get(cursor_byte - 1) != Some(&b'\n') {
        return None;
    }
    let before_nl = &text[..cursor_byte - 1];
    let prev_line = before_nl.rsplit('\n').next().unwrap_or("");
    let base_indent: String = prev_line
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    let extra = if prev_line.trim_end().ends_with('{') {
        "    "
    } else {
        ""
    };
    let indent = format!("{base_indent}{extra}");
    if indent.is_empty() {
        return None;
    }
    let added_chars = indent.chars().count();
    text.insert_str(cursor_byte, &indent);
    Some(cursor_char + added_chars)
}

pub(super) fn format_diagnostic_line(
    diag: &DiagnosticItem,
    collab: &ProjectCollab,
) -> (String, String, String) {
    let tag = match diag.severity {
        DiagnosticSeverity::Error => "ERR",
        DiagnosticSeverity::Warning => "WARN",
        DiagnosticSeverity::Info => "INFO",
        DiagnosticSeverity::Hint => "HINT",
    };
    let loc = collab
        .files
        .get(&diag.span.file)
        .map(|doc| {
            let t = doc.text();
            let (l, c) = line_col_1based(&t, diag.span.start);
            format!("{}:{l}:{c}", diag.span.file)
        })
        .unwrap_or_else(|| diag.span.file.clone());
    let rule_tag = diag
        .rule
        .as_deref()
        .map(|r| format!(" [{r}]"))
        .unwrap_or_default();
    let tag_and_loc = format!("[{tag}]{rule_tag} [{loc}]");
    let full_line = format!("{tag_and_loc} {}", diag.message);
    (tag_and_loc, full_line, loc)
}
