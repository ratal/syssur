//! Non-destructive shadow syntax repair for live SysML v2 diagram previews.
//!
//! When the user is mid-typing a declaration (for example `part def Foo {` without `}`
//! or `part def Foo` without `;`), `sysmlv2-syntax` may drop the incomplete block or the
//! enclosing package. This module repairs a *shadow copy* solely for diagram preview;
//! real diagnostics are always computed from the untouched source buffer.

use sysmlv2_model::model::ParsedSource;
use sysmlv2_syntax::ast::{Member, MemberKind};

const BLOCK_KEYWORDS: &[&str] = &[
    "library package",
    "use case def",
    "use case",
    "part def",
    "port def",
    "item def",
    "action def",
    "state def",
    "requirement def",
    "constraint def",
    "calc def",
    "analysis def",
    "verification def",
    "occurrence def",
    "interface def",
    "connection def",
    "allocation def",
    "enumeration def",
    "enum def",
    "view def",
    "viewpoint def",
    "concern def",
    "metadata def",
    "package",
    "part",
    "port",
    "item",
    "action",
    "state",
    "requirement",
    "constraint",
    "calc",
    "analysis",
    "verification",
    "occurrence",
    "interface",
    "connection",
    "allocation",
    "view",
    "viewpoint",
    "concern",
];

const STATEMENT_KEYWORDS: &[&str] = &[
    "private import",
    "public import",
    "import",
    "attribute",
    "inout",
    "out",
    "in",
    "ref",
    "connect",
    "bind",
    "flow",
    "satisfy",
    "allocate",
    "expose",
    "render",
    "first",
    "then",
    "doc",
    "comment",
];

const MODIFIER_PREFIXES: &[&str] = &[
    "private",
    "public",
    "protected",
    "abstract",
    "variation",
    "variant",
    "individual",
    "readonly",
    "derived",
    "ref",
    "standard",
    "end",
];

/// Returns `true` if `ParsedSource::new` reports at least one `Error` diagnostic for `src`.
pub(crate) fn source_has_syntax_errors(file: &str, src: &str) -> bool {
    let parsed = ParsedSource::new(file.to_string(), src);
    parsed
        .diagnostics()
        .iter()
        .any(|d| d.severity == sysmlv2_syntax::diag::Severity::Error)
}

/// Attempts to produce a shadow-repaired copy of an incomplete SysML v2 source buffer.
///
/// Returns `Some(repaired)` only if the repaired text parses with fewer syntax errors
/// or exposes strictly more AST members than `src`.
pub fn repair_incomplete_sysml_for_preview(src: &str) -> Option<String> {
    let (raw_errs, raw_members) = parse_score(src);
    if raw_errs == 0 {
        return None;
    }

    let mut candidates: Vec<String> = Vec::new();

    // Candidate 1: close quotes/comments, complete trailing header/statement, close delimiters.
    let cand1 = repair_pass(src, false);
    if cand1 != src {
        candidates.push(cand1);
    }

    // Candidate 2: strip the last incomplete non-brace line before closing delimiters.
    let cand2 = repair_pass(src, true);
    if cand2 != src && !candidates.contains(&cand2) {
        candidates.push(cand2);
    }

    let mut best: Option<(String, usize, usize)> = None;
    for cand in candidates {
        let (errs, members) = parse_score(&cand);
        let improves = errs < raw_errs || members > raw_members;
        if !improves {
            continue;
        }
        let is_better = match &best {
            None => true,
            Some((_, best_errs, best_members)) => {
                members > *best_members || (members == *best_members && errs < *best_errs)
            }
        };
        if is_better {
            best = Some((cand, errs, members));
        }
    }

    best.map(|(text, _, _)| text)
}

fn parse_score(src: &str) -> (usize, usize) {
    let parsed = ParsedSource::new("<preview>".to_string(), src);
    let errs = parsed
        .diagnostics()
        .iter()
        .filter(|d| d.severity == sysmlv2_syntax::diag::Severity::Error)
        .count();
    let members = count_members_recursive(&parsed.unit().members);
    (errs, members)
}

fn count_members_recursive(members: &[Member]) -> usize {
    let mut count = 0usize;
    for m in members {
        count += 1;
        match &m.kind {
            MemberKind::Package(pkg) => {
                if let Some(body) = &pkg.body {
                    count += count_members_recursive(body);
                }
            }
            MemberKind::Definition(def) => {
                if let Some(body) = &def.body {
                    count += count_members_recursive(body);
                }
            }
            MemberKind::Usage(usage) => {
                if let Some(body) = &usage.body {
                    count += count_members_recursive(body);
                }
            }
            _ => {}
        }
    }
    count
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LexState {
    Normal,
    LineComment,
    BlockComment,
    DoubleQuote,
    SingleQuote,
}

fn repair_pass(src: &str, strip_last_incomplete_line: bool) -> String {
    let mut out = src.to_string();

    // 1. Scan comments, quotes, and delimiter stack.
    let mut state = LexState::Normal;
    let mut stack: Vec<char> = Vec::new();
    let bytes = out.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        let next = bytes.get(i + 1).copied();
        match state {
            LexState::Normal => match (b, next) {
                (b'/', Some(b'/')) => {
                    state = LexState::LineComment;
                    i += 2;
                    continue;
                }
                (b'/', Some(b'*')) => {
                    state = LexState::BlockComment;
                    i += 2;
                    continue;
                }
                (b'"', _) => state = LexState::DoubleQuote,
                (b'\'', _) => state = LexState::SingleQuote,
                (b'{', _) | (b'(', _) | (b'[', _) => stack.push(b as char),
                (b'}', _) => pop_matching(&mut stack, '{'),
                (b')', _) => pop_matching(&mut stack, '('),
                (b']', _) => pop_matching(&mut stack, '['),
                _ => {}
            },
            LexState::LineComment => {
                if b == b'\n' {
                    state = LexState::Normal;
                }
            }
            LexState::BlockComment => {
                if b == b'*' && next == Some(b'/') {
                    state = LexState::Normal;
                    i += 2;
                    continue;
                }
            }
            LexState::DoubleQuote => {
                if b == b'\\' {
                    i += 2;
                    continue;
                }
                if b == b'"' {
                    state = LexState::Normal;
                }
            }
            LexState::SingleQuote => {
                if b == b'\\' {
                    i += 2;
                    continue;
                }
                if b == b'\'' {
                    state = LexState::Normal;
                }
            }
        }
        i += 1;
    }

    // 2. Close unclosed comment or literal at EOF.
    match state {
        LexState::BlockComment => out.push_str(" */"),
        LexState::DoubleQuote => out.push('"'),
        LexState::SingleQuote => out.push('\''),
        LexState::Normal | LexState::LineComment => {}
    }

    // 3. Complete or strip incomplete lines at EOF and right before unmatched `}` lines.
    out = patch_incomplete_lines(&out, strip_last_incomplete_line);

    // 4. Close any remaining open delimiters from the patched buffer.
    let open_stack = scan_delimiter_stack(&out);
    for ch in open_stack.into_iter().rev() {
        match ch {
            '(' => out.push(')'),
            '[' => out.push(']'),
            '{' => out.push_str("\n}"),
            _ => {}
        }
    }

    out
}

fn pop_matching(stack: &mut Vec<char>, expected: char) {
    if let Some(pos) = stack.iter().rposition(|&c| c == expected) {
        stack.truncate(pos);
    }
}

fn scan_delimiter_stack(src: &str) -> Vec<char> {
    let mut state = LexState::Normal;
    let mut stack: Vec<char> = Vec::new();
    let bytes = src.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        let next = bytes.get(i + 1).copied();
        match state {
            LexState::Normal => match (b, next) {
                (b'/', Some(b'/')) => {
                    state = LexState::LineComment;
                    i += 2;
                    continue;
                }
                (b'/', Some(b'*')) => {
                    state = LexState::BlockComment;
                    i += 2;
                    continue;
                }
                (b'"', _) => state = LexState::DoubleQuote,
                (b'\'', _) => state = LexState::SingleQuote,
                (b'{', _) | (b'(', _) | (b'[', _) => stack.push(b as char),
                (b'}', _) => pop_matching(&mut stack, '{'),
                (b')', _) => pop_matching(&mut stack, '('),
                (b']', _) => pop_matching(&mut stack, '['),
                _ => {}
            },
            LexState::LineComment => {
                if b == b'\n' {
                    state = LexState::Normal;
                }
            }
            LexState::BlockComment => {
                if b == b'*' && next == Some(b'/') {
                    state = LexState::Normal;
                    i += 2;
                    continue;
                }
            }
            LexState::DoubleQuote => {
                if b == b'\\' {
                    i += 2;
                    continue;
                }
                if b == b'"' {
                    state = LexState::Normal;
                }
            }
            LexState::SingleQuote => {
                if b == b'\\' {
                    i += 2;
                    continue;
                }
                if b == b'\'' {
                    state = LexState::Normal;
                }
            }
        }
        i += 1;
    }
    stack
}

fn patch_incomplete_lines(src: &str, strip_last_incomplete_line: bool) -> String {
    let had_trailing_nl = src.ends_with('\n');
    let mut lines: Vec<String> = src.lines().map(str::to_string).collect();
    if lines.is_empty() {
        return src.to_string();
    }

    // Find indices of non-empty, non-comment lines.
    let code_indices: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter_map(|(idx, line)| {
            let trimmed = strip_line_comment(line).trim();
            (!trimmed.is_empty()).then_some(idx)
        })
        .collect();

    if code_indices.is_empty() {
        return src.to_string();
    }

    // Also inspect lines immediately before a closing `}` (e.g., user typed `part def NewBlock` inside a package).
    let mut targets: Vec<usize> = Vec::new();
    for win in code_indices.windows(2) {
        let cur = win[0];
        let next = win[1];
        if strip_line_comment(&lines[next]).trim().starts_with('}') {
            targets.push(cur);
        }
    }
    if let Some(&last_idx) = code_indices.last() {
        if !targets.contains(&last_idx) {
            targets.push(last_idx);
        }
    }

    for idx in targets {
        let raw_line = &lines[idx];
        let code = strip_line_comment(raw_line).trim_end();
        let trimmed = code.trim();
        if trimmed.is_empty()
            || trimmed == "}"
            || trimmed.ends_with(';')
            || trimmed.ends_with('{')
            || trimmed.ends_with('}')
        {
            continue;
        }
        if trimmed.starts_with("/*") || trimmed.ends_with("*/") || trimmed.starts_with('*') {
            continue;
        }

        if strip_last_incomplete_line {
            let is_complete_header = matches_block_header_with_name(trimmed);
            if !is_complete_header {
                lines[idx].clear();
                continue;
            }
        }

        if matches_block_header_with_name(trimmed) {
            if !trimmed.ends_with(':') && !trimmed.ends_with(":>") && !trimmed.ends_with(":>>") {
                lines[idx] = format!("{code} {{}}");
            } else {
                lines[idx].clear();
            }
        } else if matches_bare_keyword_or_fragment(trimmed) {
            lines[idx].clear();
        } else if matches_statement_with_body(trimmed) {
            if !trimmed.ends_with(':')
                && !trimmed.ends_with('=')
                && !trimmed.ends_with(":>")
                && !trimmed.ends_with(":>>")
            {
                lines[idx] = format!("{code};");
            } else {
                lines[idx].clear();
            }
        } else if strip_last_incomplete_line {
            lines[idx].clear();
        }
    }

    let mut joined = lines.join("\n");
    if had_trailing_nl {
        joined.push('\n');
    }
    joined
}

fn strip_line_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut in_dq = false;
    let mut in_sq = false;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if in_dq {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_dq = false;
            }
        } else if in_sq {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'\'' {
                in_sq = false;
            }
        } else if b == b'"' {
            in_dq = true;
        } else if b == b'\'' {
            in_sq = true;
        } else if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            return &line[..i];
        }
        i += 1;
    }
    line
}

fn strip_leading_modifiers(mut s: &str) -> &str {
    loop {
        let trimmed = s.trim_start();
        let Some(next_ws) = trimmed.find(char::is_whitespace) else {
            return trimmed;
        };
        let word = &trimmed[..next_ws];
        if MODIFIER_PREFIXES.contains(&word) {
            s = &trimmed[next_ws..];
        } else {
            return trimmed;
        }
    }
}

fn strip_keyword<'a>(s: &'a str, keywords: &[&str]) -> Option<&'a str> {
    for &kw in keywords {
        if let Some(rest) = s.strip_prefix(kw) {
            if rest.is_empty()
                || rest
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_whitespace() || c == '<')
            {
                return Some(rest.trim_start());
            }
        }
    }
    None
}

fn starts_with_valid_name(s: &str) -> bool {
    let trimmed = s.trim_start();
    if trimmed.is_empty() {
        return false;
    }
    if let Some(rest) = trimmed.strip_prefix('\'') {
        return rest.contains('\'');
    }
    let first = trimmed.chars().next().unwrap_or('\0');
    first.is_ascii_alphabetic() || first == '_'
}

fn matches_block_header_with_name(trimmed: &str) -> bool {
    let body = strip_leading_modifiers(trimmed);
    let Some(mut rest) = strip_keyword(body, BLOCK_KEYWORDS) else {
        return false;
    };
    if rest.starts_with('<') {
        if let Some(end) = rest.find('>') {
            rest = rest[end + 1..].trim_start();
        }
    }
    starts_with_valid_name(rest)
}

fn matches_bare_keyword_or_fragment(trimmed: &str) -> bool {
    let body = strip_leading_modifiers(trimmed);
    if let Some(rest) = strip_keyword(body, BLOCK_KEYWORDS) {
        return rest.is_empty();
    }
    if let Some(rest) = strip_keyword(body, STATEMENT_KEYWORDS) {
        return rest.is_empty();
    }
    // Single bare identifier word with no terminator inside a package/block (e.g. `par`).
    !trimmed.contains(' ')
        && !trimmed.contains('\t')
        && !trimmed.contains(':')
        && !trimmed.contains('=')
        && trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !matches!(trimmed, "doc" | "entry" | "exit" | "do" | "else")
}

fn matches_statement_with_body(trimmed: &str) -> bool {
    let body = strip_leading_modifiers(trimmed);
    let Some(rest) = strip_keyword(body, STATEMENT_KEYWORDS) else {
        return false;
    };
    !rest.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repairs_unclosed_part_def_and_extracts_new_block() {
        let src = "package Demo {\n    part def Existing;\n    part def NewSensor {\n";
        let repaired = repair_incomplete_sysml_for_preview(src).expect("should repair");
        let parsed = ParsedSource::new("demo.sysml".to_string(), &repaired);
        assert!(
            parsed
                .diagnostics()
                .iter()
                .all(|d| d.severity != sysmlv2_syntax::diag::Severity::Error),
            "repaired should parse cleanly: {repaired:?} diags={:?}",
            parsed.diagnostics()
        );
        let top = &parsed.unit().members;
        assert_eq!(top.len(), 1);
        let MemberKind::Package(pkg) = &top[0].kind else {
            panic!("expected package");
        };
        let body = pkg.body.as_ref().expect("pkg body");
        assert_eq!(body.len(), 2);
    }

    #[test]
    fn repairs_header_without_terminator_and_nested_incomplete_body() {
        let src1 = "package Demo {\n    part def Existing;\n    part def NewSensor\n}\n";
        let repaired1 = repair_incomplete_sysml_for_preview(src1).expect("repair header");
        let parsed1 = ParsedSource::new("demo.sysml".to_string(), &repaired1);
        assert!(parsed1
            .diagnostics()
            .iter()
            .all(|d| d.severity != sysmlv2_syntax::diag::Severity::Error));
        let MemberKind::Package(pkg) = &parsed1.unit().members[0].kind else {
            panic!("expected package");
        };
        assert_eq!(pkg.body.as_ref().unwrap().len(), 2);

        let src2 = "package Demo {\n    part def NewSensor {\n        attribute mass : Real\n";
        let repaired2 = repair_incomplete_sysml_for_preview(src2).expect("repair nested");
        let parsed2 = ParsedSource::new("demo.sysml".to_string(), &repaired2);
        let MemberKind::Package(pkg2) = &parsed2.unit().members[0].kind else {
            panic!("expected package");
        };
        assert_eq!(pkg2.body.as_ref().unwrap().len(), 1);
    }

    #[test]
    fn strips_dangling_unnamed_keyword_without_dropping_enclosing_package() {
        let src = "package Demo {\n    part def Existing;\n    part def \n}\n";
        let repaired = repair_incomplete_sysml_for_preview(src).expect("strip dangling kw");
        let parsed = ParsedSource::new("demo.sysml".to_string(), &repaired);
        assert!(
            parsed
                .diagnostics()
                .iter()
                .all(|d| d.severity != sysmlv2_syntax::diag::Severity::Error),
            "repaired should parse cleanly: {repaired:?}"
        );
        let MemberKind::Package(pkg) = &parsed.unit().members[0].kind else {
            panic!("expected package");
        };
        assert_eq!(pkg.body.as_ref().unwrap().len(), 1);
    }
}
