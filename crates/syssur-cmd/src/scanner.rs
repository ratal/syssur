use crate::command::{CommandError, TextEdit};
use crate::format::format_sysml_name;

pub(crate) const ALL_CONTAINER_PREFIXES: &[&str] = &[
    "standard library package",
    "library package",
    "package",
    "part def",
    "part",
    "port def",
    "port",
    "action def",
    "action",
    "state def",
    "state",
    "requirement def",
    "requirement",
    "constraint def",
    "constraint",
    "concern def",
    "concern",
    "calc def",
    "calc",
    "use case def",
    "use case",
    "analysis def",
    "analysis",
    "verification def",
    "verification",
    "case def",
    "case",
    "item def",
    "item",
    "attribute def",
    "attribute",
    "enum def",
    "enum",
    "occurrence def",
    "occurrence",
    "connection def",
    "connection",
    "interface def",
    "interface",
    "allocation def",
    "allocation",
    "flow def",
    "flow",
    "view def",
    "view",
    "viewpoint def",
    "viewpoint",
    "rendering def",
    "rendering",
    "metadata def",
    "metadata",
    "fork",
    "join",
    "decide",
    "merge",
    "comment",
    "alias",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BodySpan {
    Semicolon(usize),
    Braces { open: usize, close: usize },
    UnclosedBrace(usize),
    None,
}

/// Scans forward from `header_idx` to determine whether the declaration ends
/// with `;` or has a balanced `{ ... }` body. Uses byte indexing because `{`, `}`,
/// and `;` are ASCII bytes that never appear in UTF-8 continuation bytes.
pub(crate) fn find_body_span(text: &str, header_idx: usize) -> BodySpan {
    let bytes = text.as_bytes();
    let mut i = header_idx;
    while i < bytes.len() {
        match bytes[i] {
            b';' => return BodySpan::Semicolon(i),
            b'{' => {
                let open = i;
                let mut depth = 0usize;
                while i < bytes.len() {
                    match bytes[i] {
                        b'{' => depth += 1,
                        b'}' => {
                            depth -= 1;
                            if depth == 0 {
                                return BodySpan::Braces { open, close: i };
                            }
                        }
                        _ => {}
                    }
                    i += 1;
                }
                return BodySpan::UnclosedBrace(open);
            }
            _ => i += 1,
        }
    }
    BodySpan::None
}

/// Returns `(line_start, line_end_excl_newline)` for the line containing byte index `idx`.
pub(crate) fn line_bounds_at(text: &str, idx: usize) -> (usize, usize) {
    let line_start = text[..idx].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[idx..].find('\n').map_or(text.len(), |n| idx + n);
    (line_start, line_end)
}

/// Returns a zero-allocation slice containing leading spaces/tabs of `line`.
pub(crate) fn leading_indent(line: &str) -> &str {
    let n = line
        .bytes()
        .take_while(|&b| b == b' ' || b == b'\t')
        .count();
    &line[..n]
}

/// Finds `"{prefix} {candidate}"` at whitespace/header boundaries without allocating a pattern `String`.
pub(crate) fn find_whole_header_parts(text: &str, prefix: &str, candidate: &str) -> Option<usize> {
    if prefix.is_empty() || candidate.is_empty() {
        return None;
    }
    let bytes = text.as_bytes();
    let mut from = 0usize;
    while let Some(rel) = text[from..].find(prefix) {
        let idx = from + rel;
        let after_prefix = idx + prefix.len();
        if bytes.get(after_prefix) == Some(&b' ') {
            let cand_start = after_prefix + 1;
            if text[cand_start..].starts_with(candidate) {
                let prev_ok = text[..idx]
                    .chars()
                    .next_back()
                    .is_none_or(char::is_whitespace);
                let after = cand_start + candidate.len();
                let next_ok = text[after..]
                    .chars()
                    .next()
                    .is_none_or(|c| c.is_whitespace() || matches!(c, '{' | ';' | ':' | '['));
                if prev_ok && next_ok {
                    return Some(idx);
                }
            }
        }
        from = idx + prefix.len();
    }
    None
}

pub(crate) fn find_header_index(text: &str, kind_prefixes: &[&str], name: &str) -> Option<usize> {
    let raw = name.trim();
    let formatted = format_sysml_name(name);
    let short_target = raw.trim_matches('\'');
    let quoted = format!("'{short_target}'");

    // Deduplicate candidate spellings to avoid redundant whole-file scans and zero-out heap churn.
    let mut cand_buf = [formatted.as_str(), "", ""];
    let mut cand_len = 1usize;
    if quoted.as_str() != formatted.as_str() {
        cand_buf[cand_len] = quoted.as_str();
        cand_len += 1;
    }
    if raw != formatted.as_str() && raw != quoted.as_str() {
        cand_buf[cand_len] = raw;
        cand_len += 1;
    }
    let candidates = &cand_buf[..cand_len];

    for prefix in kind_prefixes {
        for cand in candidates {
            if let Some(idx) = find_whole_header_parts(text, prefix, cand) {
                return Some(idx);
            }
        }
    }

    // Fallback: declarations with `<'ID'>` or modifiers between keyword and name.
    for prefix in kind_prefixes {
        if prefix.is_empty() {
            continue;
        }
        let mut search_from = 0usize;
        while let Some(rel) = text[search_from..].find(prefix) {
            let abs = search_from + rel;
            let prev_ok = text[..abs]
                .chars()
                .next_back()
                .is_none_or(char::is_whitespace);
            let after_kw = abs + prefix.len();
            let kw_end_ok = text[after_kw..]
                .chars()
                .next()
                .is_some_and(char::is_whitespace);
            if prev_ok && kw_end_ok {
                let line_end = text[abs..].find('\n').map_or(text.len(), |n| abs + n);
                let header_slice = &text[abs..line_end];
                if header_slice.contains(&quoted)
                    || header_slice
                        .split_whitespace()
                        .any(|tok| tok.trim_end_matches(['{', ';', ':', '[']) == short_target)
                {
                    return Some(abs);
                }
            }
            search_from = abs + prefix.len();
        }
    }
    None
}

pub(crate) fn find_container_inner_span(
    text: &str,
    kind_prefixes: &[&str],
    owner_name: &str,
) -> Option<(usize, usize)> {
    let header_idx = find_header_index(text, kind_prefixes, owner_name)?;
    match find_body_span(text, header_idx) {
        BodySpan::Braces { open, close } => Some((open + 1, close)),
        _ => None,
    }
}

pub(crate) fn find_element_block_span(
    text: &str,
    kind_hint: Option<&str>,
    name: &str,
) -> Option<(usize, usize)> {
    let header_idx = if let Some(hint) = kind_hint {
        find_header_index(text, &[hint], name)
            .or_else(|| find_header_index(text, ALL_CONTAINER_PREFIXES, name))?
    } else {
        find_header_index(text, ALL_CONTAINER_PREFIXES, name)?
    };
    let (line_start, line_end) = line_bounds_at(text, header_idx);
    let mut end = match find_body_span(text, header_idx) {
        BodySpan::Semicolon(semi_abs) => semi_abs + 1,
        BodySpan::Braces { close, .. } => close + 1,
        BodySpan::UnclosedBrace(_) => return None,
        BodySpan::None => line_end,
    };

    if text[end..].starts_with("\r\n") {
        end += 2;
    } else if text[end..].starts_with('\n') {
        end += 1;
    }
    Some((line_start, end))
}

pub(crate) fn header_line_bounds(
    file: &str,
    text: &str,
    element_name: &str,
) -> Result<(usize, usize, usize), CommandError> {
    let header_idx = find_header_index(text, ALL_CONTAINER_PREFIXES, element_name)
        .ok_or_else(|| CommandError::MissingContainer(element_name.to_string(), file.to_string()))?;
    let (line_start, line_end) = line_bounds_at(text, header_idx);
    Ok((line_start, header_idx, line_end))
}

pub(crate) fn header_line_bounds_in_owner(
    file: &str,
    text: &str,
    owner_name: Option<&str>,
    element_name: &str,
) -> Result<(usize, usize, usize), CommandError> {
    if let Some(owner) = owner_name.map(str::trim).filter(|o| !o.is_empty()) {
        if let Some(owner_idx) = find_header_index(text, ALL_CONTAINER_PREFIXES, owner) {
            if let BodySpan::Braces { open, close } = find_body_span(text, owner_idx) {
                if let Some(rel_idx) = find_header_index(
                    &text[open..=close],
                    ALL_CONTAINER_PREFIXES,
                    element_name,
                ) {
                    let header_idx = open + rel_idx;
                    let (line_start, line_end) = line_bounds_at(text, header_idx);
                    return Ok((line_start, header_idx, line_end));
                }
            }
        }
    }
    header_line_bounds(file, text, element_name)
}

pub(crate) fn plan_insert_into_container(
    file: &str,
    text: &str,
    kind_prefixes: &[&str],
    container_name: &str,
    stmt: &str,
) -> Result<TextEdit, CommandError> {
    let header_idx = find_header_index(text, kind_prefixes, container_name)
        .ok_or_else(|| CommandError::MissingContainer(container_name.to_string(), file.to_string()))?;

    match find_body_span(text, header_idx) {
        BodySpan::Semicolon(semi_abs) => {
            let (line_start, _) = line_bounds_at(text, header_idx);
            let indent = leading_indent(&text[line_start..header_idx]);
            Ok(TextEdit {
                file: file.to_string(),
                start: semi_abs,
                end: semi_abs + 1,
                replacement: format!(" {{\n{stmt}{indent}}}"),
            })
        }
        BodySpan::Braces { close, .. } => {
            let line_start = text[..close].rfind('\n').map_or(close, |i| i + 1);
            let insert_at = if text[line_start..close]
                .bytes()
                .all(|b| b == b' ' || b == b'\t')
            {
                line_start
            } else {
                close
            };
            Ok(TextEdit {
                file: file.to_string(),
                start: insert_at,
                end: insert_at,
                replacement: stmt.to_string(),
            })
        }
        BodySpan::UnclosedBrace(_) | BodySpan::None => Err(CommandError::MissingContainer(
            container_name.to_string(),
            file.to_string(),
        )),
    }
}

pub(crate) fn find_spec_or_typing_pos(header: &str) -> Option<usize> {
    let bytes = header.as_bytes();
    let mut in_single = false;
    let mut i = 0usize;
    while i < bytes.len() {
        let ch = bytes[i] as char;
        if ch == '\'' {
            in_single = !in_single;
            i += 1;
            continue;
        }
        if !in_single
            && (header[i..].starts_with(":>")
                || (ch == ':' && !header[i..].starts_with("::"))
                || header[i..].starts_with(" specializes "))
        {
            return Some(i);
        }
        i += 1;
    }
    None
}
