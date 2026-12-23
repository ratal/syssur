use super::package_transfer::{extract_line_aligned_block, reindent_block};
use super::*;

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
                extracted =
                    insert_lines_after_package_open(clean_new, &extracted, ext_hdr, &imp_block)?;
            } else if let Some(first_semi_brace) = extracted.find('{') {
                let hdr_offset = extracted[..first_semi_brace].rfind("package").unwrap_or(0);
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
    let (src_start, src_end) =
        find_element_block_span(text, None, element_name).ok_or_else(|| {
            CommandError::MissingContainer(element_name.to_string(), file.to_string())
        })?;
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
