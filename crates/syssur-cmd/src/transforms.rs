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
    let target_delta = FileTextDelta::modified(
        target_file,
        target_text.to_string(),
        target_after,
    );

    match mode {
        TransferMode::Copy => Ok(vec![target_delta]),
        TransferMode::Move => {
            let removed = del_end - del_start;
            let mut source_after = String::with_capacity(source_text.len().saturating_sub(removed));
            source_after.push_str(&source_text[..del_start]);
            source_after.push_str(&source_text[del_end..]);
            let source_delta = FileTextDelta::modified(
                source_file,
                source_text.to_string(),
                source_after,
            );
            Ok(vec![target_delta, source_delta])
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SplitPackageOptions {
    pub add_import_in_parent: bool,
    pub preserve_parent_imports: bool,
}

impl Default for SplitPackageOptions {
    fn default() -> Self {
        Self {
            add_import_in_parent: true,
            preserve_parent_imports: true,
        }
    }
}

/// Suggests a lowercase `snake_case` `.sysml` filename for `pkg_name`, preserving
/// any directory prefix from `source_file`.
pub fn suggest_package_filename(pkg_name: &str, source_file: &str) -> String {
    let raw = pkg_name.trim().trim_matches('\'');
    let mut stem = String::new();
    let mut prev_underscore = true;
    let mut prev_lower = false;

    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            if ch.is_ascii_uppercase() && prev_lower && !prev_underscore {
                stem.push('_');
            }
            stem.push(ch.to_ascii_lowercase());
            prev_underscore = false;
            prev_lower = ch.is_ascii_lowercase() || ch.is_ascii_digit();
        } else if !prev_underscore {
            stem.push('_');
            prev_underscore = true;
            prev_lower = false;
        }
    }
    while stem.ends_with('_') {
        stem.pop();
    }
    if stem.is_empty() {
        stem = "package".to_string();
    }
    let filename = format!("{stem}.sysml");
    match source_file.rsplit_once('/') {
        Some((dir, _)) if !dir.trim().is_empty() => format!("{dir}/{filename}"),
        _ => filename,
    }
}

fn scan_direct_imports_in_slice(slice: &str, target_depth: usize, pkg_name: &str) -> Vec<String> {
    let mut depth = 0usize;
    let mut in_block_comment = false;
    let mut out = Vec::new();
    let clean_pkg = pkg_name.trim().trim_matches('\'');
    let quoted_pkg = format_sysml_name(pkg_name);

    for line in slice.lines() {
        let trimmed = line.trim();
        let depth_at_line_start = depth;

        // Track block comments and brace depth on the line.
        let bytes = line.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if in_block_comment {
                if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                    in_block_comment = false;
                    i += 2;
                    continue;
                }
                i += 1;
                continue;
            }
            if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'/') {
                break;
            }
            if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
                in_block_comment = true;
                i += 2;
                continue;
            }
            match bytes[i] {
                b'{' => depth += 1,
                b'}' => depth = depth.saturating_sub(1),
                _ => {}
            }
            i += 1;
        }

        if in_block_comment || depth_at_line_start != target_depth {
            continue;
        }
        let is_import = trimmed.starts_with("import ")
            || trimmed.starts_with("private import ")
            || trimmed.starts_with("public import ");
        if !is_import || !trimmed.ends_with(';') {
            continue;
        }

        let target_part = trimmed
            .trim_start_matches("private ")
            .trim_start_matches("public ")
            .trim_start_matches("import ")
            .trim_end_matches(';')
            .trim();
        let head = target_part
            .split("::")
            .next()
            .unwrap_or("")
            .trim()
            .trim_matches('\'');
        if head == clean_pkg || target_part.starts_with(&format!("{quoted_pkg}::")) {
            continue;
        }
        out.push(trimmed.to_string());
    }
    out
}

fn collect_enclosing_imports(
    source_text: &str,
    pkg_start: usize,
    parent_pkg_span: Option<(usize, usize)>,
    pkg_name: &str,
) -> Vec<String> {
    let mut collected = Vec::new();
    let before = &source_text[..pkg_start.min(source_text.len())];
    for imp in scan_direct_imports_in_slice(before, 0, pkg_name) {
        if !collected.contains(&imp) {
            collected.push(imp);
        }
    }
    if let Some((p_start, _)) = parent_pkg_span {
        if p_start < pkg_start && pkg_start <= source_text.len() {
            for imp in scan_direct_imports_in_slice(&source_text[p_start..pkg_start], 1, pkg_name) {
                if !collected.contains(&imp) {
                    collected.push(imp);
                }
            }
        }
    }
    collected
}

fn insert_lines_after_package_open(
    file: &str,
    text: &str,
    pkg_hdr_idx: usize,
    lines_block: &str,
) -> Result<String, CommandError> {
    match find_body_span(text, pkg_hdr_idx) {
        BodySpan::Semicolon(semi_abs) => {
            let (line_start, _) = line_bounds_at(text, pkg_hdr_idx);
            let pkg_indent = leading_indent(&text[line_start..pkg_hdr_idx]);
            let edit = TextEdit {
                file: file.to_string(),
                start: semi_abs,
                end: semi_abs + 1,
                replacement: format!(" {{\n{lines_block}{pkg_indent}}}"),
            };
            Ok(apply_text_edit(text, &edit))
        }
        BodySpan::Braces { open, close } => {
            let close_line_start = text[..close].rfind('\n').map_or(0, |i| i + 1);
            let (line_start, _) = line_bounds_at(text, pkg_hdr_idx);
            let pkg_indent = leading_indent(&text[line_start..pkg_hdr_idx]);
            if close_line_start <= open {
                if text[open + 1..close].trim().is_empty() {
                    let edit = TextEdit {
                        file: file.to_string(),
                        start: open + 1,
                        end: close,
                        replacement: format!("\n{lines_block}{pkg_indent}"),
                    };
                    Ok(apply_text_edit(text, &edit))
                } else {
                    let edit = TextEdit {
                        file: file.to_string(),
                        start: open + 1,
                        end: open + 1,
                        replacement: format!("\n{lines_block}{pkg_indent}    "),
                    };
                    Ok(apply_text_edit(text, &edit))
                }
            } else {
                let after_open = open + 1;
                let (insert_at, prefix) = if text[after_open..].starts_with("\r\n") {
                    (after_open + 2, "")
                } else if text[after_open..].starts_with('\n') {
                    (after_open + 1, "")
                } else {
                    (after_open, "\n")
                };
                let edit = TextEdit {
                    file: file.to_string(),
                    start: insert_at,
                    end: insert_at,
                    replacement: format!("{prefix}{lines_block}"),
                };
                Ok(apply_text_edit(text, &edit))
            }
        }
        BodySpan::UnclosedBrace(_) | BodySpan::None => Err(CommandError::MissingContainer(
            "package".to_string(),
            file.to_string(),
        )),
    }
}

/// Plans atomic file deltas to extract a package or sub-package into a new `.sysml` file.
pub fn plan_extract_package_to_file(
    source_file: &str,
    source_text: &str,
    pkg_name: &str,
    pkg_span: (usize, usize),
    parent_pkg_span: Option<(usize, usize)>,
    new_file: &str,
    options: SplitPackageOptions,
) -> Result<Vec<FileTextDelta>, CommandError> {
    let clean_new = new_file.trim();
    if clean_new.is_empty() {
        return Err(CommandError::InvalidOperation(
            "Target filename cannot be empty".to_string(),
        ));
    }
    if !(clean_new.ends_with(".sysml") || clean_new.ends_with(".kerml")) {
        return Err(CommandError::InvalidOperation(
            "Target filename must end with .sysml or .kerml".to_string(),
        ));
    }
    if clean_new == source_file {
        return Err(CommandError::InvalidOperation(
            "Target filename must differ from source file".to_string(),
        ));
    }
    if clean_new.split(['/', '\\']).any(|seg| seg == "..") {
        return Err(CommandError::InvalidOperation(
            "Target filename cannot contain '..'".to_string(),
        ));
    }

    let (del_start, del_end, line_aligned) =
        extract_line_aligned_block(source_text, pkg_span.0, pkg_span.1).ok_or_else(|| {
            CommandError::InvalidOperation(format!(
                "Invalid package span {}..{} in '{source_file}'",
                pkg_span.0, pkg_span.1
            ))
        })?;
    let snippet = &source_text[del_start..del_end];
    let mut extracted = reindent_block(snippet, "", line_aligned);

    if options.preserve_parent_imports {
        let imports: Vec<String> =
            collect_enclosing_imports(source_text, pkg_span.0, parent_pkg_span, pkg_name)
                .into_iter()
                .filter(|imp| !extracted.contains(imp))
                .collect();
        if !imports.is_empty() {
            let mut imp_block = String::new();
            for imp in imports {
                imp_block.push_str(&format!("    {imp}\n"));
            }
            if let Some(ext_hdr) = find_header_index(
                &extracted,
                &["standard library package", "library package", "package"],
                pkg_name,
            ) {
                extracted = insert_lines_after_package_open(clean_new, &extracted, ext_hdr, &imp_block)?;
            } else if let Some(first_semi_brace) = extracted.find('{') {
                let hdr_offset = extracted[..first_semi_brace]
                    .rfind("package")
                    .unwrap_or(0);
                extracted =
                    insert_lines_after_package_open(clean_new, &extracted, hdr_offset, &imp_block)?;
            }
        }
    }

    let removed = del_end - del_start;
    let mut without = String::with_capacity(source_text.len().saturating_sub(removed));
    without.push_str(&source_text[..del_start]);
    without.push_str(&source_text[del_end..]);

    let source_after = if options.add_import_in_parent {
        if let Some((p_start, p_end)) = parent_pkg_span {
            if p_start < del_start && p_end >= del_end {
                let (p_line_start, _) = line_bounds_at(&without, p_start);
                let parent_indent = leading_indent(&without[p_line_start..p_start]);
                let fname = format_sysml_name(pkg_name);
                let import_stmt = format!("private import {fname}::*;");
                let already_imported = match find_body_span(&without, p_start) {
                    BodySpan::Braces { open, close } => {
                        without[open..=close].contains(&format!("import {fname}::"))
                    }
                    _ => false,
                };
                if already_imported {
                    without
                } else {
                    let line = format!("{parent_indent}    {import_stmt}\n");
                    insert_lines_after_package_open(source_file, &without, p_start, &line)?
                }
            } else {
                without
            }
        } else {
            without
        }
    } else {
        without
    };

    Ok(vec![
        FileTextDelta::created(clean_new, extracted),
        FileTextDelta::modified(source_file, source_text.to_string(), source_after),
    ])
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
