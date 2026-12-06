use crate::command::{CommandError, TextEdit};
use crate::format::format_sysml_name;
use crate::history::FileTextDelta;
use crate::planner::apply_text_edit;
use crate::scanner::{
    find_body_span, find_element_block_span, find_header_index, header_line_bounds,
    header_line_bounds_in_owner, leading_indent, line_bounds_at, plan_insert_into_container,
    BodySpan, ALL_CONTAINER_PREFIXES,
};

const DEF_USAGE_KEYWORDS: &[&str] = &[
    "use case",
    "requirement",
    "constraint",
    "connection",
    "interface",
    "allocation",
    "occurrence",
    "attribute",
    "verification",
    "analysis",
    "viewpoint",
    "rendering",
    "metadata",
    "concern",
    "action",
    "state",
    "part",
    "port",
    "item",
    "enum",
    "flow",
    "calc",
    "case",
    "view",
];

pub(crate) fn add_specialization_clause(
    file: &str,
    text: &str,
    element_name: &str,
    op: &str,
    target: &str,
) -> Result<TextEdit, CommandError> {
    let header_idx = find_header_index(text, ALL_CONTAINER_PREFIXES, element_name)
        .ok_or_else(|| CommandError::MissingContainer(element_name.to_string(), file.to_string()))?;
    let line_end = text[header_idx..]
        .find('\n')
        .map_or(text.len(), |n| header_idx + n);
    let header_line = &text[header_idx..line_end];
    let insert_pos = header_line
        .find('{')
        .or_else(|| header_line.find(';'))
        .map_or(line_end, |rel| header_idx + rel);
    let prefix = if text[..insert_pos].ends_with(' ') {
        ""
    } else {
        " "
    };
    Ok(TextEdit {
        file: file.to_string(),
        start: insert_pos,
        end: insert_pos,
        replacement: format!("{prefix}{op} {target} "),
    })
}

pub(crate) fn toggle_modifier_edit(
    file: &str,
    text: &str,
    element_name: &str,
    modifier: &str,
) -> Result<TextEdit, CommandError> {
    let (line_start, _header_idx, line_end) = header_line_bounds(file, text, element_name)?;
    let line = &text[line_start..line_end];
    let indent = leading_indent(line);
    let body = &line[indent.len()..];

    if modifier == "parallel" {
        if let Some(pos) = body.find(" parallel") {
            let after = &body[pos + " parallel".len()..];
            return Ok(TextEdit {
                file: file.to_string(),
                start: line_start,
                end: line_end,
                replacement: format!("{indent}{}{after}", &body[..pos]),
            });
        } else if let Some(bpos) = body.find('{') {
            let ins = if bpos > 0 && !body[..bpos].ends_with(' ') {
                " parallel "
            } else {
                "parallel "
            };
            return Ok(TextEdit {
                file: file.to_string(),
                start: line_start,
                end: line_end,
                replacement: format!("{indent}{}{ins}{}", &body[..bpos], &body[bpos..]),
            });
        }
    }

    let tokens: Vec<&str> = body.split_whitespace().collect();
    let new_tokens: Vec<&str> = if modifier == "standard" {
        if tokens.contains(&"standard") {
            tokens.into_iter().filter(|t| *t != "standard").collect()
        } else {
            let pkg_pos = tokens.iter().position(|t| *t == "library" || *t == "package");
            let mut out = tokens;
            if let Some(pos) = pkg_pos {
                if !out.contains(&"library") {
                    out.insert(pos, "library");
                }
                out.insert(pos, "standard");
            } else {
                out.insert(0, "standard");
            }
            out
        }
    } else if modifier == "library" && tokens.contains(&"library") {
        tokens
            .into_iter()
            .filter(|t| *t != "library" && *t != "standard")
            .collect()
    } else if tokens.contains(&modifier) {
        tokens.into_iter().filter(|t| *t != modifier).collect()
    } else {
        let vis_pos = tokens
            .iter()
            .position(|t| matches!(*t, "public" | "private" | "protected"))
            .map_or(0, |p| p + 1);
        let mut out = tokens;
        out.insert(vis_pos, modifier);
        out
    };
    Ok(TextEdit {
        file: file.to_string(),
        start: line_start,
        end: line_end,
        replacement: format!("{indent}{}", new_tokens.join(" ")),
    })
}

pub(crate) fn set_visibility_edit(
    file: &str,
    text: &str,
    element_name: &str,
    visibility: Option<&str>,
) -> Result<TextEdit, CommandError> {
    let (line_start, _header_idx, line_end) = header_line_bounds(file, text, element_name)?;
    let line = &text[line_start..line_end];
    let indent = leading_indent(line);
    let mut tokens: Vec<&str> = line[indent.len()..]
        .split_whitespace()
        .filter(|t| !matches!(*t, "public" | "private" | "protected"))
        .collect();
    if let Some(vis) = visibility.filter(|v| !v.is_empty()) {
        tokens.insert(0, vis);
    }
    Ok(TextEdit {
        file: file.to_string(),
        start: line_start,
        end: line_end,
        replacement: format!("{indent}{}", tokens.join(" ")),
    })
}

pub(crate) fn set_direction_edit(
    file: &str,
    text: &str,
    owner_name: Option<&str>,
    element_name: &str,
    direction: Option<&str>,
) -> Result<TextEdit, CommandError> {
    let (line_start, _header_idx, line_end) =
        header_line_bounds_in_owner(file, text, owner_name, element_name)?;
    let line = &text[line_start..line_end];
    let indent = leading_indent(line);
    let mut tokens: Vec<&str> = line[indent.len()..]
        .split_whitespace()
        .filter(|t| !matches!(*t, "in" | "out" | "inout"))
        .collect();
    if let Some(dir) = direction.filter(|d| !d.is_empty()) {
        let vis_pos = tokens
            .iter()
            .position(|t| matches!(*t, "public" | "private" | "protected"))
            .map_or(0, |p| p + 1);
        tokens.insert(vis_pos, dir);
    }
    Ok(TextEdit {
        file: file.to_string(),
        start: line_start,
        end: line_end,
        replacement: format!("{indent}{}", tokens.join(" ")),
    })
}

pub(crate) fn toggle_port_conjugation_edit(
    file: &str,
    text: &str,
    owner_name: Option<&str>,
    port_name: &str,
) -> Result<TextEdit, CommandError> {
    let (line_start, _header_idx, line_end) =
        header_line_bounds_in_owner(file, text, owner_name, port_name)?;
    let line = &text[line_start..line_end];
    let replacement = if let Some(pos) = line.find(": ~") {
        let mut s = line.to_string();
        s.replace_range(pos..pos + 3, ": ");
        s
    } else if let Some(pos) = line.find(": ") {
        let mut s = line.to_string();
        s.replace_range(pos..pos + 2, ": ~");
        s
    } else {
        line.to_string()
    };
    Ok(TextEdit {
        file: file.to_string(),
        start: line_start,
        end: line_end,
        replacement,
    })
}

pub(crate) fn toggle_def_usage_edit(
    file: &str,
    text: &str,
    element_name: &str,
) -> Result<TextEdit, CommandError> {
    let (line_start, header_idx, line_end) = header_line_bounds(file, text, element_name)?;
    let rest = &text[header_idx..line_end];
    let indent_and_prefix = &text[line_start..header_idx];

    for kw in DEF_USAGE_KEYWORDS {
        if let Some(after_kw) = rest.strip_prefix(kw) {
            if let Some(tail) = after_kw.strip_prefix(" def ") {
                return Ok(TextEdit {
                    file: file.to_string(),
                    start: line_start,
                    end: line_end,
                    replacement: format!("{indent_and_prefix}{kw} {tail}"),
                });
            }
            if let Some(tail) = after_kw.strip_prefix(' ') {
                return Ok(TextEdit {
                    file: file.to_string(),
                    start: line_start,
                    end: line_end,
                    replacement: format!("{indent_and_prefix}{kw} def {tail}"),
                });
            }
        }
    }

    Err(CommandError::MissingContainer(
        element_name.to_string(),
        file.to_string(),
    ))
}

pub(crate) fn change_element_kind_edit(
    file: &str,
    text: &str,
    element_name: &str,
    new_keyword: &str,
) -> Result<TextEdit, CommandError> {
    let (line_start, header_idx, line_end) = header_line_bounds(file, text, element_name)?;
    let rest = &text[header_idx..line_end];
    let trimmed_new = new_keyword.trim();
    for prefix in ALL_CONTAINER_PREFIXES {
        if let Some(after) = rest.strip_prefix(prefix) {
            if after.starts_with(' ') {
                let is_def = prefix.ends_with(" def");
                let def_suffix = if is_def && !trimmed_new.ends_with(" def") {
                    " def"
                } else {
                    ""
                };
                let indent_and_prefix = &text[line_start..header_idx];
                return Ok(TextEdit {
                    file: file.to_string(),
                    start: line_start,
                    end: line_end,
                    replacement: format!("{indent_and_prefix}{trimmed_new}{def_suffix}{after}"),
                });
            }
        }
    }
    Err(CommandError::MissingContainer(
        element_name.to_string(),
        file.to_string(),
    ))
}

pub(crate) fn extract_definition_edit(
    file: &str,
    text: &str,
    package: &str,
    usage_name: &str,
    def_name: &str,
) -> Result<TextEdit, CommandError> {
    let (_line_start, header_idx, line_end) = header_line_bounds(file, text, usage_name)?;
    let rest = &text[header_idx..line_end];
    let kind_kw = rest.split_whitespace().next().unwrap_or("part");
    let fname = format_sysml_name(def_name);
    let def_stmt = format!("    {kind_kw} def {fname} {{\n    }}\n");
    let step1 = plan_insert_into_container(file, text, &["package"], package, &def_stmt)?;
    let mid = apply_text_edit(text, &step1);
    let step2 = add_specialization_clause(file, &mid, usage_name, ":", &fname)?;
    let final_text = apply_text_edit(&mid, &step2);
    Ok(TextEdit {
        file: file.to_string(),
        start: 0,
        end: text.len(),
        replacement: final_text,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferMode {
    Move,
    Copy,
}

/// Expands `[start..end)` to cover whole lines when the leading text before `start` on its line
/// is purely horizontal whitespace, and includes trailing spaces/tabs + one trailing newline.
/// Returns `Some((del_start, del_end, line_aligned))`.
pub(crate) fn extract_line_aligned_block(
    text: &str,
    start: usize,
    end: usize,
) -> Option<(usize, usize, bool)> {
    if start >= end
        || end > text.len()
        || !text.is_char_boundary(start)
        || !text.is_char_boundary(end)
    {
        return None;
    }

    let line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
    let line_aligned = text[line_start..start]
        .bytes()
        .all(|b| matches!(b, b' ' | b'\t'));
    let del_start = if line_aligned { line_start } else { start };

    let mut del_end = end;
    if line_aligned {
        while del_end < text.len() && matches!(text.as_bytes()[del_end], b' ' | b'\t') {
            del_end += 1;
        }
        if text[del_end..].starts_with("\r\n") {
            del_end += 2;
        } else if text[del_end..].starts_with('\n') {
            del_end += 1;
        }
    }

    Some((del_start, del_end, line_aligned))
}

/// Normalizes indentation of `snippet` so its outermost non-empty lines sit at `target_indent`
/// while preserving relative nested indentation and ending with a single `\n`.
pub(crate) fn reindent_block(snippet: &str, target_indent: &str, first_line_aligned: bool) -> String {
    let normalized = snippet.replace("\r\n", "\n");
    let trimmed = normalized.trim_end_matches('\n');
    let lines: Vec<&str> = trimmed.split('\n').collect();
    if lines.is_empty() {
        return String::new();
    }

    let skip_first = !first_line_aligned && lines.len() > 1;
    let common_indent = lines
        .iter()
        .enumerate()
        .filter(|(idx, line)| !line.trim().is_empty() && (!skip_first || *idx > 0))
        .map(|(_, line)| leading_indent(line).len())
        .min()
        .unwrap_or(0);

    let mut out = String::with_capacity(trimmed.len() + target_indent.len() * lines.len() + 1);
    for (idx, line) in lines.iter().enumerate() {
        if line.trim().is_empty() {
            out.push('\n');
            continue;
        }
        let strip = if skip_first && idx == 0 {
            leading_indent(line).len()
        } else {
            common_indent.min(leading_indent(line).len())
        };
        out.push_str(target_indent);
        out.push_str(&line[strip..]);
        out.push('\n');
    }
    out
}

pub(crate) fn plan_insert_into_package_span(
    file: &str,
    text: &str,
    target_pkg_span: (usize, usize),
    block: &str,
    first_line_aligned: bool,
) -> Result<TextEdit, CommandError> {
    let pkg_hdr_idx = target_pkg_span.0;
    if pkg_hdr_idx >= text.len() {
        return Err(CommandError::MissingContainer(
            "target package".to_string(),
            file.to_string(),
        ));
    }
    let (pkg_line_start, _) = line_bounds_at(text, pkg_hdr_idx);
    let pkg_indent = leading_indent(&text[pkg_line_start..pkg_hdr_idx]);
    let body_indent = format!("{pkg_indent}    ");
    let indented = reindent_block(block, &body_indent, first_line_aligned);

    match find_body_span(text, pkg_hdr_idx) {
        BodySpan::Semicolon(semi_abs) => Ok(TextEdit {
            file: file.to_string(),
            start: semi_abs,
            end: semi_abs + 1,
            replacement: format!(" {{\n{indented}{pkg_indent}}}"),
        }),
        BodySpan::Braces { open, close } => {
            let close_line_start = text[..close].rfind('\n').map_or(0, |i| i + 1);
            if close_line_start <= open {
                if text[open + 1..close].trim().is_empty() {
                    Ok(TextEdit {
                        file: file.to_string(),
                        start: open + 1,
                        end: close,
                        replacement: format!("\n{indented}{pkg_indent}"),
                    })
                } else {
                    Ok(TextEdit {
                        file: file.to_string(),
                        start: close,
                        end: close,
                        replacement: format!("\n{indented}{pkg_indent}"),
                    })
                }
            } else if text[close_line_start..close]
                .bytes()
                .all(|b| matches!(b, b' ' | b'\t'))
            {
                Ok(TextEdit {
                    file: file.to_string(),
                    start: close_line_start,
                    end: close_line_start,
                    replacement: indented,
                })
            } else {
                Ok(TextEdit {
                    file: file.to_string(),
                    start: close,
                    end: close,
                    replacement: format!("\n{indented}{pkg_indent}"),
                })
            }
        }
        BodySpan::UnclosedBrace(_) | BodySpan::None => Err(CommandError::MissingContainer(
            "target package".to_string(),
            file.to_string(),
        )),
    }
}

/// Plans atomic text delta(s) to move or copy an element/sub-package span into a target package.
pub fn plan_transfer_span_to_package(
    mode: TransferMode,
    source_file: &str,
    source_text: &str,
    source_span: (usize, usize),
    target_file: &str,
    target_text: &str,
    target_pkg_span: (usize, usize),
) -> Result<Vec<FileTextDelta>, CommandError> {
    let (del_start, del_end, line_aligned) =
        extract_line_aligned_block(source_text, source_span.0, source_span.1).ok_or_else(|| {
            CommandError::InvalidOperation(format!(
                "Invalid source span {}..{} in '{source_file}'",
                source_span.0, source_span.1
            ))
        })?;
    let snippet = source_text[del_start..del_end].to_string();

    if source_file == target_file {
        if mode == TransferMode::Move
            && target_pkg_span.0 >= source_span.0
            && target_pkg_span.1 <= source_span.1
        {
            return Err(CommandError::InvalidOperation(
                "Cannot move a package into itself or a descendant package".to_string(),
            ));
        }

        let after = match mode {
            TransferMode::Copy => {
                let edit = plan_insert_into_package_span(
                    target_file,
                    source_text,
                    target_pkg_span,
                    &snippet,
                    line_aligned,
                )?;
                apply_text_edit(source_text, &edit)
            }
            TransferMode::Move => {
                let removed = del_end - del_start;
                let mut without = String::with_capacity(source_text.len().saturating_sub(removed));
                without.push_str(&source_text[..del_start]);
                without.push_str(&source_text[del_end..]);

                let adjusted_target = if del_end <= target_pkg_span.0 {
                    (target_pkg_span.0 - removed, target_pkg_span.1 - removed)
                } else if del_start >= target_pkg_span.1 {
                    target_pkg_span
                } else if del_start >= target_pkg_span.0 && del_end <= target_pkg_span.1 {
                    (target_pkg_span.0, target_pkg_span.1 - removed)
                } else {
                    return Err(CommandError::InvalidOperation(
                        "Source and target package spans overlap".to_string(),
                    ));
                };

                let edit = plan_insert_into_package_span(
                    target_file,
                    &without,
                    adjusted_target,
                    &snippet,
                    line_aligned,
                )?;
                apply_text_edit(&without, &edit)
            }
        };

        return Ok(vec![FileTextDelta {
            file: source_file.to_string(),
            before: source_text.to_string(),
            after,
        }]);
    }

    let insert_edit = plan_insert_into_package_span(
        target_file,
        target_text,
        target_pkg_span,
        &snippet,
        line_aligned,
    )?;
    let target_after = apply_text_edit(target_text, &insert_edit);
    let target_delta = FileTextDelta {
        file: target_file.to_string(),
        before: target_text.to_string(),
        after: target_after,
    };

    match mode {
        TransferMode::Copy => Ok(vec![target_delta]),
        TransferMode::Move => {
            let removed = del_end - del_start;
            let mut source_after = String::with_capacity(source_text.len().saturating_sub(removed));
            source_after.push_str(&source_text[..del_start]);
            source_after.push_str(&source_text[del_end..]);
            let source_delta = FileTextDelta {
                file: source_file.to_string(),
                before: source_text.to_string(),
                after: source_after,
            };
            Ok(vec![target_delta, source_delta])
        }
    }
}

pub(crate) fn move_element_to_package_edit(
    file: &str,
    text: &str,
    element_name: &str,
    target_package: &str,
) -> Result<TextEdit, CommandError> {
    let (src_start, src_end) = find_element_block_span(text, None, element_name)
        .ok_or_else(|| CommandError::MissingContainer(element_name.to_string(), file.to_string()))?;
    let pkg_prefixes = ["standard library package", "library package", "package"];
    let pkg_hdr = find_header_index(text, &pkg_prefixes, target_package).ok_or_else(|| {
        CommandError::MissingContainer(target_package.to_string(), file.to_string())
    })?;
    let pkg_end = match find_body_span(text, pkg_hdr) {
        BodySpan::Semicolon(s) => s + 1,
        BodySpan::Braces { close, .. } => close + 1,
        _ => {
            return Err(CommandError::MissingContainer(
                target_package.to_string(),
                file.to_string(),
            ))
        }
    };
    let deltas = plan_transfer_span_to_package(
        TransferMode::Move,
        file,
        text,
        (src_start, src_end),
        file,
        text,
        (pkg_hdr, pkg_end),
    )?;
    let final_text = deltas
        .into_iter()
        .next()
        .map(|d| d.after)
        .unwrap_or_else(|| text.to_string());
    Ok(TextEdit {
        file: file.to_string(),
        start: 0,
        end: text.len(),
        replacement: final_text,
    })
}
