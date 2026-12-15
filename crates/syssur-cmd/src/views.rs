use crate::command::{CommandError, TextEdit};
use crate::format::{escape_sysml_string, format_sysml_path, strip_ws};
use crate::scanner::{
    find_body_span, find_header_index, find_spec_or_typing_pos, leading_indent,
    plan_insert_into_container, BodySpan,
};

fn find_view_body_range(
    text: &str,
    view_name: &str,
) -> Result<Option<(usize, usize)>, CommandError> {
    let header_idx = find_header_index(text, &["view def", "view"], view_name)
        .ok_or_else(|| CommandError::MissingContainer(view_name.to_string(), String::new()))?;
    match find_body_span(text, header_idx) {
        BodySpan::Braces { open, close } => Ok(Some((open + 1, close))),
        _ => Ok(None),
    }
}

/// Returns `(line_start, line_end_excl_newline, next_line_start)` for the first top-level
/// statement inside `view_name`'s body matching `predicate(trimmed_line)`.
fn find_top_level_line_in_view_body(
    file: &str,
    text: &str,
    view_name: &str,
    predicate: impl Fn(&str) -> bool,
) -> Result<Option<(usize, usize, usize)>, CommandError> {
    let body = find_view_body_range(text, view_name)
        .map_err(|_| CommandError::MissingContainer(view_name.to_string(), file.to_string()))?;
    let Some((body_start, body_end)) = body else {
        return Ok(None);
    };
    let body_slice = &text[body_start..body_end];
    let mut depth = 0i32;
    let mut rel_pos = 0usize;
    for segment in body_slice.split_inclusive('\n') {
        let seg_start = body_start + rel_pos;
        let line_no_nl = segment.trim_end_matches(&['\r', '\n'][..]);
        let trimmed = line_no_nl.trim();
        let depth_before = depth;
        for &b in line_no_nl.as_bytes() {
            match b {
                b'{' => depth += 1,
                b'}' => depth -= 1,
                _ => {}
            }
        }
        if depth_before == 0 && !trimmed.is_empty() && predicate(trimmed) {
            let line_start = text[..seg_start].rfind('\n').map_or(0, |i| i + 1);
            let line_end = seg_start + line_no_nl.len();
            let next_start = seg_start + segment.len();
            return Ok(Some((line_start, line_end, next_start)));
        }
        rel_pos += segment.len();
    }
    Ok(None)
}

fn remove_matching_line_in_view_body(
    file: &str,
    text: &str,
    view_name: &str,
    predicate: impl Fn(&str) -> bool,
) -> Result<TextEdit, CommandError> {
    if let Some((line_start, line_end, next_start)) =
        find_top_level_line_in_view_body(file, text, view_name, predicate)?
    {
        let (start, end) = if next_start > line_end {
            (line_start, next_start)
        } else {
            let s = line_start.saturating_sub(1);
            (s, line_end)
        };
        return Ok(TextEdit {
            file: file.to_string(),
            start,
            end,
            replacement: String::new(),
        });
    }
    Ok(TextEdit::noop(file))
}

pub(crate) fn remove_expose_in_view_edit(
    file: &str,
    text: &str,
    view_name: &str,
    target_pattern: &str,
) -> Result<TextEdit, CommandError> {
    let target_norm = strip_ws(
        target_pattern
            .trim()
            .trim_start_matches("expose ")
            .trim_end_matches(';'),
    );
    remove_matching_line_in_view_body(file, text, view_name, |trimmed| {
        if let Some(rest) = trimmed.strip_prefix("expose ") {
            if let Some(inner) = rest.strip_suffix(';') {
                return strip_ws(inner) == target_norm;
            }
        }
        false
    })
}

pub(crate) fn add_view_filter_edit(
    file: &str,
    text: &str,
    view_name: &str,
    filter_expr: &str,
) -> Result<TextEdit, CommandError> {
    let clean = filter_expr
        .trim()
        .trim_start_matches("filter ")
        .trim_end_matches(';')
        .trim();
    if clean.is_empty() {
        return Ok(TextEdit::noop(file));
    }
    let stmt = format!("        filter {clean};\n");
    plan_insert_into_container(file, text, &["view def", "view"], view_name, &stmt)
}

pub(crate) fn remove_view_filter_edit(
    file: &str,
    text: &str,
    view_name: &str,
    filter_expr: &str,
) -> Result<TextEdit, CommandError> {
    let target_norm = strip_ws(
        filter_expr
            .trim()
            .trim_start_matches("filter ")
            .trim_end_matches(';'),
    );
    remove_matching_line_in_view_body(file, text, view_name, |trimmed| {
        if let Some(rest) = trimmed.strip_prefix("filter ") {
            if let Some(inner) = rest.strip_suffix(';') {
                return strip_ws(inner) == target_norm;
            }
        }
        false
    })
}

pub(crate) fn set_view_rendering_edit(
    file: &str,
    text: &str,
    view_name: &str,
    rendering: Option<&str>,
) -> Result<TextEdit, CommandError> {
    let clean = rendering
        .map(|r| {
            r.trim()
                .trim_start_matches("render ")
                .trim_end_matches(';')
                .trim()
        })
        .unwrap_or("");
    if clean.is_empty() {
        return remove_matching_line_in_view_body(file, text, view_name, |trimmed| {
            trimmed.starts_with("render ") && trimmed.ends_with(';')
        });
    }
    let formatted_target = format_sysml_path(clean);
    if let Some((line_start, line_end, _)) =
        find_top_level_line_in_view_body(file, text, view_name, |trimmed| {
            trimmed.starts_with("render ") && trimmed.ends_with(';')
        })?
    {
        let indent = leading_indent(&text[line_start..line_end]);
        return Ok(TextEdit {
            file: file.to_string(),
            start: line_start,
            end: line_end,
            replacement: format!("{indent}render {formatted_target};"),
        });
    }
    let stmt = format!("        render {formatted_target};\n");
    plan_insert_into_container(file, text, &["view def", "view"], view_name, &stmt)
}

fn is_diagram_layout_line(trimmed: &str) -> bool {
    trimmed.starts_with("@DiagramLayout") || trimmed.starts_with("metadata DiagramLayout")
}

pub(crate) fn set_view_layout_edit(
    file: &str,
    text: &str,
    view_name: &str,
    layout_data: Option<&str>,
) -> Result<TextEdit, CommandError> {
    let clean = layout_data.map(str::trim).unwrap_or("");
    if clean.is_empty() {
        return remove_matching_line_in_view_body(file, text, view_name, is_diagram_layout_line);
    }
    let escaped = escape_sysml_string(clean);
    let stmt_inline = format!("@DiagramLayout {{ data = \"{escaped}\"; }}");
    if let Some((line_start, line_end, _)) =
        find_top_level_line_in_view_body(file, text, view_name, is_diagram_layout_line)?
    {
        let indent = leading_indent(&text[line_start..line_end]);
        return Ok(TextEdit {
            file: file.to_string(),
            start: line_start,
            end: line_end,
            replacement: format!("{indent}{stmt_inline}"),
        });
    }
    let stmt = format!("        {stmt_inline}\n");
    plan_insert_into_container(file, text, &["view def", "view"], view_name, &stmt)
}

pub(crate) fn add_view_satisfy_viewpoint_edit(
    file: &str,
    text: &str,
    view_name: &str,
    viewpoint: &str,
) -> Result<TextEdit, CommandError> {
    let clean = viewpoint
        .trim()
        .trim_start_matches("satisfy ")
        .trim_end_matches(';')
        .trim();
    if clean.is_empty() {
        return Ok(TextEdit::noop(file));
    }
    let stmt = format!("        satisfy {};\n", format_sysml_path(clean));
    plan_insert_into_container(file, text, &["view def", "view"], view_name, &stmt)
}

pub(crate) fn remove_view_satisfy_viewpoint_edit(
    file: &str,
    text: &str,
    view_name: &str,
    viewpoint: &str,
) -> Result<TextEdit, CommandError> {
    let clean = viewpoint
        .trim()
        .trim_start_matches("satisfy ")
        .trim_end_matches(';')
        .trim();
    let short = clean
        .rsplit("::")
        .next()
        .unwrap_or(clean)
        .trim_matches('\'');
    remove_matching_line_in_view_body(file, text, view_name, |trimmed| {
        if let Some(rest) = trimmed
            .strip_prefix("satisfy ")
            .or_else(|| trimmed.strip_prefix("assert satisfy "))
        {
            if let Some(inner) = rest.strip_suffix(';') {
                let target_tok = inner.split(" by ").next().unwrap_or(inner).trim();
                let tok_short = target_tok
                    .rsplit("::")
                    .next()
                    .unwrap_or(target_tok)
                    .trim_matches('\'');
                return target_tok == clean || tok_short == short;
            }
        } else if let Some(rest) = trimmed.strip_prefix("viewpoint ") {
            if let Some(inner) = rest.strip_suffix(';') {
                return inner.trim() == clean
                    || inner
                        .split(':')
                        .next()
                        .unwrap_or(inner)
                        .trim()
                        .trim_matches('\'')
                        == short;
            }
        }
        false
    })
}

pub(crate) fn set_view_type_edit(
    file: &str,
    text: &str,
    view_name: &str,
    is_def: bool,
    base_view: Option<&str>,
) -> Result<TextEdit, CommandError> {
    let header_idx = find_header_index(text, &["view def", "view"], view_name)
        .ok_or_else(|| CommandError::MissingContainer(view_name.to_string(), file.to_string()))?;
    let rest = &text[header_idx..];
    let term_rel = rest
        .find('{')
        .into_iter()
        .chain(rest.find(';'))
        .min()
        .ok_or_else(|| CommandError::MissingContainer(view_name.to_string(), file.to_string()))?;
    let term_abs = header_idx + term_rel;
    let term_ch = text.as_bytes()[term_abs] as char;
    let header_slice = &text[header_idx..term_abs];
    let prefix = match find_spec_or_typing_pos(header_slice) {
        Some(rel) => header_slice[..rel].trim_end(),
        None => header_slice.trim_end(),
    };
    let clean_base = base_view.map(str::trim).unwrap_or("");
    let op = if is_def { ":>" } else { ":" };
    let replacement = if clean_base.is_empty() {
        if term_ch == '{' {
            format!("{prefix} ")
        } else {
            prefix.to_string()
        }
    } else {
        let formatted_base = format_sysml_path(clean_base);
        if term_ch == '{' {
            format!("{prefix} {op} {formatted_base} ")
        } else {
            format!("{prefix} {op} {formatted_base}")
        }
    };
    Ok(TextEdit {
        file: file.to_string(),
        start: header_idx,
        end: term_abs,
        replacement,
    })
}
