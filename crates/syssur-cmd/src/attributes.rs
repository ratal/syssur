use crate::command::{CommandError, TextEdit};
use crate::format::{format_attribute_stmt, format_endpoint, format_sysml_name};
use crate::scanner::{
    find_body_span, find_container_inner_span, find_header_index, header_line_bounds,
    leading_indent, line_bounds_at, plan_insert_into_container, BodySpan, ALL_CONTAINER_PREFIXES,
};

/// Finds a direct-child `attribute ...;` line matching `attr_name` at brace depth 0 inside `owner_name`.
fn find_attr_line_in_owner<'a>(
    text: &'a str,
    owner_name: &str,
    attr_name: &str,
) -> Option<(usize, usize, &'a str, bool)> {
    let (inner_start, inner_end) =
        find_container_inner_span(text, &["part def", "part", "item def", "item"], owner_name)?;
    let short = attr_name.trim().trim_matches('\'');
    let quoted = format!("'{short}'");
    let mut depth = 0usize;
    let mut pos = inner_start;
    for line in text[inner_start..inner_end].split_inclusive('\n') {
        let line_start = pos;
        let line_end = pos + line.len();
        pos = line_end;
        let trimmed = line.trim();
        let at_top = depth == 0;
        for &b in line.as_bytes() {
            match b {
                b'{' => depth += 1,
                b'}' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
        if !at_top {
            continue;
        }
        let body = trimmed.split("//").next().unwrap_or("").trim();
        if !body.contains("attribute ") && !body.starts_with("attribute\t") {
            continue;
        }
        if !body.ends_with(';') || body.contains('{') {
            continue;
        }
        let matches_name = body.contains(&quoted)
            || body
                .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .any(|tok| tok == short);
        if matches_name {
            let indent = leading_indent(line);
            let is_redef = body.contains("redefines ") || body.contains(":>>");
            return Some((line_start, line_end, indent, is_redef));
        }
    }
    None
}

pub(crate) fn update_attribute_edit(
    file: &str,
    text: &str,
    owner_name: &str,
    old_name: &str,
    new_name: &str,
    type_name: Option<&str>,
    value_expr: Option<&str>,
) -> Result<TextEdit, CommandError> {
    if let Some((start, end, indent, is_redef)) =
        find_attr_line_in_owner(text, owner_name, old_name)
    {
        let mut replacement =
            format_attribute_stmt(indent, is_redef, new_name, type_name, value_expr);
        if !text[start..end].ends_with('\n') && replacement.ends_with('\n') {
            replacement.pop();
        }
        return Ok(TextEdit {
            file: file.to_string(),
            start,
            end,
            replacement,
        });
    }
    // Overriding an inherited attribute locally on a PartDef/PartUsage: insert `attribute redefines`.
    let stmt = format_attribute_stmt("        ", true, new_name, type_name, value_expr);
    plan_insert_into_container(
        file,
        text,
        &["part def", "part", "item def", "item"],
        owner_name,
        &stmt,
    )
}

pub(crate) fn delete_attribute_edit(
    file: &str,
    text: &str,
    owner_name: &str,
    attr_name: &str,
) -> Result<TextEdit, CommandError> {
    if let Some((start, end, _, _)) = find_attr_line_in_owner(text, owner_name, attr_name) {
        return Ok(TextEdit {
            file: file.to_string(),
            start,
            end,
            replacement: String::new(),
        });
    }
    Err(CommandError::MissingContainer(
        format!("{owner_name}::{attr_name}"),
        file.to_string(),
    ))
}

pub(crate) fn update_part_def_specializes_edit(
    file: &str,
    text: &str,
    def_name: &str,
    specializes: &str,
) -> Result<TextEdit, CommandError> {
    let header_idx = find_header_index(text, &["part def"], def_name)
        .ok_or_else(|| CommandError::MissingContainer(def_name.to_string(), file.to_string()))?;
    let rest = &text[header_idx..];
    let term_rel = rest
        .find('{')
        .into_iter()
        .chain(rest.find(';'))
        .min()
        .ok_or_else(|| CommandError::MissingContainer(def_name.to_string(), file.to_string()))?;
    let term_abs = header_idx + term_rel;
    let term_ch = text.as_bytes()[term_abs] as char;
    let header_slice = &text[header_idx..term_abs];

    let spec_pos = header_slice
        .find(":>")
        .or_else(|| header_slice.find(" specializes "));
    let clean_spec = specializes.trim();
    let replacement = match spec_pos {
        Some(rel) => {
            let prefix = header_slice[..rel].trim_end();
            if clean_spec.is_empty() {
                if term_ch == '{' {
                    format!("{prefix} ")
                } else {
                    prefix.to_string()
                }
            } else if term_ch == '{' {
                format!("{prefix} :> {clean_spec} ")
            } else {
                format!("{prefix} :> {clean_spec}")
            }
        }
        None => {
            let prefix = header_slice.trim_end();
            if clean_spec.is_empty() {
                header_slice.to_string()
            } else if term_ch == '{' {
                format!("{prefix} :> {clean_spec} ")
            } else {
                format!("{prefix} :> {clean_spec}")
            }
        }
    };

    Ok(TextEdit {
        file: file.to_string(),
        start: header_idx,
        end: term_abs,
        replacement,
    })
}

pub(crate) fn set_feature_value_edit(
    file: &str,
    text: &str,
    element_name: &str,
    value_expr: &str,
) -> Result<TextEdit, CommandError> {
    let (line_start, header_idx, line_end) = header_line_bounds(file, text, element_name)?;
    let expr = value_expr.trim();
    let head = &text[line_start..header_idx];
    let rest = &text[header_idx..line_end];
    let term_rel = rest
        .find('{')
        .or_else(|| rest.find(';'))
        .unwrap_or(rest.len());
    let before_term = &rest[..term_rel];
    let term_tail = &rest[term_rel..];

    let base_before = match before_term.find(" = ") {
        Some(eq) => before_term[..eq].trim_end(),
        None => before_term.trim_end(),
    };
    let updated = if expr.is_empty() {
        format!("{head}{base_before}{term_tail}")
    } else if term_tail.starts_with('{') {
        format!("{head}{base_before} = {expr} {term_tail}")
    } else {
        format!("{head}{base_before} = {expr}{term_tail}")
    };
    Ok(TextEdit {
        file: file.to_string(),
        start: line_start,
        end: line_end,
        replacement: updated,
    })
}

pub(crate) fn update_part_type_edit(
    file: &str,
    text: &str,
    part_name: &str,
    new_type: &str,
    multiplicity: Option<u32>,
) -> Result<TextEdit, CommandError> {
    let header_idx = find_header_index(text, &["part"], part_name)
        .ok_or_else(|| CommandError::MissingContainer(part_name.to_string(), file.to_string()))?;
    let (line_start, line_end) = line_bounds_at(text, header_idx);
    let line = &text[line_start..line_end];
    let indent = leading_indent(line);
    let suffix = if line.trim_end().ends_with('{') {
        " {"
    } else {
        ";"
    };
    let pname = format_sysml_name(part_name);
    let type_part = if new_type.trim().is_empty() {
        String::new()
    } else {
        format!(" : {}", format_sysml_name(new_type))
    };
    let mult_part = multiplicity.map(|m| format!(" [{m}]")).unwrap_or_default();

    Ok(TextEdit {
        file: file.to_string(),
        start: line_start,
        end: line_end,
        replacement: format!("{indent}part {pname}{type_part}{mult_part}{suffix}"),
    })
}

pub(crate) fn update_element_doc_edit(
    file: &str,
    text: &str,
    element_name: &str,
    new_doc: &str,
) -> Result<TextEdit, CommandError> {
    let header_idx =
        find_header_index(text, ALL_CONTAINER_PREFIXES, element_name).ok_or_else(|| {
            CommandError::MissingContainer(element_name.to_string(), file.to_string())
        })?;
    let clean_doc = new_doc.trim().replace("*/", "* /");
    let (line_start, _) = line_bounds_at(text, header_idx);
    let indent = leading_indent(&text[line_start..header_idx]);

    let (open_abs, close_abs) = match find_body_span(text, header_idx) {
        BodySpan::Semicolon(semi_abs) => {
            return Ok(TextEdit {
                file: file.to_string(),
                start: semi_abs,
                end: semi_abs + 1,
                replacement: format!(" {{\n{indent}    doc /* {clean_doc} */\n{indent}}}"),
            });
        }
        BodySpan::Braces { open, close } => (open, close),
        BodySpan::UnclosedBrace(open) => (open, text.len()),
        BodySpan::None => {
            return Err(CommandError::MissingContainer(
                element_name.to_string(),
                file.to_string(),
            ));
        }
    };

    let body = &text[open_abs + 1..close_abs];
    if let Some(doc_rel) = body.find("doc /*") {
        if let Some(end_rel) = body[doc_rel..].find("*/") {
            let abs_start = open_abs + 1 + doc_rel;
            let abs_end = abs_start + end_rel + 2;
            return Ok(TextEdit {
                file: file.to_string(),
                start: abs_start,
                end: abs_end,
                replacement: format!("doc /* {clean_doc} */"),
            });
        }
    }

    let insert_at = open_abs + 1;
    Ok(TextEdit {
        file: file.to_string(),
        start: insert_at,
        end: insert_at,
        replacement: format!("\n{indent}    doc /* {clean_doc} */"),
    })
}

pub(crate) fn update_element_short_id_edit(
    file: &str,
    text: &str,
    element_name: &str,
    new_short_id: &str,
) -> Result<TextEdit, CommandError> {
    let prefixes = ["requirement def", "requirement", "part def", "part"];
    let header_idx = find_header_index(text, &prefixes, element_name).ok_or_else(|| {
        CommandError::MissingContainer(element_name.to_string(), file.to_string())
    })?;
    let line_end = text[header_idx..]
        .find('\n')
        .map_or(text.len(), |n| header_idx + n);
    let header_line = &text[header_idx..line_end];
    let clean_id = new_short_id.trim();

    if let (Some(lt), Some(gt)) = (header_line.find('<'), header_line.find('>')) {
        if lt < gt {
            let abs_start = header_idx + lt;
            let abs_end = header_idx + gt + 1;
            let replacement = if clean_id.is_empty() {
                String::new()
            } else {
                format!("<'{clean_id}'>")
            };
            return Ok(TextEdit {
                file: file.to_string(),
                start: abs_start,
                end: abs_end,
                replacement,
            });
        }
    }

    if let Some(sp) = header_line.find(' ') {
        let kw_end = if header_line.starts_with("requirement def ") {
            "requirement def ".len()
        } else if header_line.starts_with("part def ") {
            "part def ".len()
        } else {
            sp + 1
        };
        let insert_at = header_idx + kw_end;
        return Ok(TextEdit {
            file: file.to_string(),
            start: insert_at,
            end: insert_at,
            replacement: if clean_id.is_empty() {
                String::new()
            } else {
                format!("<'{clean_id}'> ")
            },
        });
    }

    Err(CommandError::MissingContainer(
        element_name.to_string(),
        file.to_string(),
    ))
}

pub(crate) fn update_succession_guard_edit(
    file: &str,
    text: &str,
    source: &str,
    target: &str,
    new_guard: &str,
) -> Result<TextEdit, CommandError> {
    let src_fmt = format_endpoint(source);
    let dst_fmt = format_endpoint(target);
    let guard_trimmed = new_guard.trim();

    let mut offset = 0usize;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim();
        let has_first = trimmed.starts_with("first ") || trimmed.starts_with("succession ");
        if has_first && trimmed.contains(&src_fmt) && trimmed.contains(&dst_fmt) {
            let indent = leading_indent(line);
            let ending = if line.ends_with('\n') { "\n" } else { "" };
            let replacement = if guard_trimmed.is_empty() {
                format!("{indent}first {src_fmt} then {dst_fmt};{ending}")
            } else {
                format!("{indent}first {src_fmt} if {guard_trimmed} then {dst_fmt};{ending}")
            };
            return Ok(TextEdit {
                file: file.to_string(),
                start: offset,
                end: offset + line.len(),
                replacement,
            });
        }
        offset += line.len();
    }

    Err(CommandError::MissingContainer(
        format!("{source} -> {target}"),
        file.to_string(),
    ))
}

pub(crate) fn update_transition_edit(
    file: &str,
    text: &str,
    source: &str,
    target: &str,
    trigger: &str,
    guard: &str,
    effect: &str,
) -> Result<TextEdit, CommandError> {
    let src_fmt = format_endpoint(source);
    let dst_fmt = format_endpoint(target);

    let mut offset = 0usize;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.starts_with("transition ")
            && trimmed.contains(&src_fmt)
            && trimmed.contains(&dst_fmt)
        {
            let indent = leading_indent(line);
            let ending = if line.ends_with('\n') { "\n" } else { "" };
            let trig = if trigger.trim().is_empty() {
                String::new()
            } else {
                format!(" accept {}", trigger.trim())
            };
            let grd = if guard.trim().is_empty() {
                String::new()
            } else {
                format!(" if {}", guard.trim())
            };
            let eff = if effect.trim().is_empty() {
                String::new()
            } else {
                format!(" do {}", effect.trim())
            };
            return Ok(TextEdit {
                file: file.to_string(),
                start: offset,
                end: offset + line.len(),
                replacement: format!(
                    "{indent}transition first {src_fmt}{trig}{grd}{eff} then {dst_fmt};{ending}"
                ),
            });
        }
        offset += line.len();
    }

    Err(CommandError::MissingContainer(
        format!("transition {source} -> {target}"),
        file.to_string(),
    ))
}
