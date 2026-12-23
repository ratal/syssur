use super::*;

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
pub(crate) fn reindent_block(
    snippet: &str,
    target_indent: &str,
    first_line_aligned: bool,
) -> String {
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

        return Ok(vec![FileTextDelta::modified(
            source_file,
            source_text.to_string(),
            after,
        )]);
    }

    let insert_edit = plan_insert_into_package_span(
        target_file,
        target_text,
        target_pkg_span,
        &snippet,
        line_aligned,
    )?;
    let target_after = apply_text_edit(target_text, &insert_edit);
    let target_delta = FileTextDelta::modified(target_file, target_text.to_string(), target_after);

    match mode {
        TransferMode::Copy => Ok(vec![target_delta]),
        TransferMode::Move => {
            let removed = del_end - del_start;
            let mut source_after = String::with_capacity(source_text.len().saturating_sub(removed));
            source_after.push_str(&source_text[..del_start]);
            source_after.push_str(&source_text[del_end..]);
            let source_delta =
                FileTextDelta::modified(source_file, source_text.to_string(), source_after);
            Ok(vec![target_delta, source_delta])
        }
    }
}
