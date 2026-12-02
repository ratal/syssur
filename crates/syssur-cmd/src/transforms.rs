use crate::command::{CommandError, TextEdit};
use crate::format::format_sysml_name;
use crate::planner::apply_text_edit;
use crate::scanner::{
    find_element_block_span, find_header_index, header_line_bounds, header_line_bounds_in_owner,
    leading_indent, plan_insert_into_container, ALL_CONTAINER_PREFIXES,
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

pub(crate) fn move_element_to_package_edit(
    file: &str,
    text: &str,
    element_name: &str,
    target_package: &str,
) -> Result<TextEdit, CommandError> {
    let (start, end) = find_element_block_span(text, None, element_name)
        .ok_or_else(|| CommandError::MissingContainer(element_name.to_string(), file.to_string()))?;
    let snippet = &text[start..end];
    let mut without = String::with_capacity(text.len().saturating_sub(end - start));
    without.push_str(&text[..start]);
    without.push_str(&text[end..]);
    let insert_edit = plan_insert_into_container(
        file,
        &without,
        &["library package", "package"],
        target_package,
        snippet,
    )?;
    let final_text = apply_text_edit(&without, &insert_edit);
    Ok(TextEdit {
        file: file.to_string(),
        start: 0,
        end: text.len(),
        replacement: final_text,
    })
}
