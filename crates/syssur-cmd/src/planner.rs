use crate::attributes::{
    delete_attribute_edit, set_feature_value_edit, update_attribute_edit, update_element_doc_edit,
    update_element_short_id_edit, update_part_def_specializes_edit, update_part_type_edit,
    update_succession_guard_edit, update_transition_edit,
};
use crate::command::{CommandError, SyssurCommand, TextEdit};
use crate::format::{
    format_attribute_stmt, format_endpoint, format_sysml_name, format_sysml_path,
    replace_sysml_name_tokens,
};
use crate::scanner::{
    find_element_block_span, find_header_index, plan_insert_into_container, ALL_CONTAINER_PREFIXES,
};
use crate::transforms::{
    add_specialization_clause, change_element_kind_edit, extract_definition_edit,
    move_element_to_package_edit, set_direction_edit, set_visibility_edit, toggle_def_usage_edit,
    toggle_modifier_edit, toggle_port_conjugation_edit,
};
use crate::views::{
    add_view_filter_edit, add_view_satisfy_viewpoint_edit, remove_expose_in_view_edit,
    remove_view_filter_edit, remove_view_satisfy_viewpoint_edit, set_view_layout_edit,
    set_view_rendering_edit, set_view_type_edit,
};

mod attributes;
mod elements;
mod structure;
mod views;

/// Compiles a `SyssurCommand` into a span-anchored `TextEdit` against the current `.sysml` text.
pub fn plan_text_edit(cmd: &SyssurCommand, current_text: &str) -> Result<TextEdit, CommandError> {
    if matches!(
        cmd,
        SyssurCommand::CreatePackage { .. }
            | SyssurCommand::CreateView { .. }
            | SyssurCommand::ExposeInView { .. }
            | SyssurCommand::RemoveExposeInView { .. }
            | SyssurCommand::AddViewFilter { .. }
            | SyssurCommand::RemoveViewFilter { .. }
            | SyssurCommand::SetViewRendering { .. }
            | SyssurCommand::SetViewLayout { .. }
            | SyssurCommand::AddViewSatisfyViewpoint { .. }
            | SyssurCommand::RemoveViewSatisfyViewpoint { .. }
            | SyssurCommand::SetViewType { .. }
    ) {
        return views::plan(cmd, current_text);
    }
    if matches!(
        cmd,
        SyssurCommand::CreatePartDef { .. }
            | SyssurCommand::CreatePartUsage { .. }
            | SyssurCommand::CreatePort { .. }
            | SyssurCommand::CreateConnection { .. }
            | SyssurCommand::CreateInterface { .. }
            | SyssurCommand::CreateAction { .. }
            | SyssurCommand::CreateControlNode { .. }
            | SyssurCommand::CreateSuccession { .. }
            | SyssurCommand::CreateRequirement { .. }
            | SyssurCommand::LinkSatisfy { .. }
    ) {
        return structure::plan(cmd, current_text);
    }
    if matches!(
        cmd,
        SyssurCommand::RenameElement { .. }
            | SyssurCommand::UpdateElementDoc { .. }
            | SyssurCommand::UpdateElementShortId { .. }
            | SyssurCommand::UpdateSuccessionGuard { .. }
            | SyssurCommand::UpdatePartUsageType { .. }
            | SyssurCommand::DeleteElement { .. }
            | SyssurCommand::CreateSysmlElement { .. }
            | SyssurCommand::CreateStateTransition { .. }
            | SyssurCommand::CreateRelationship { .. }
            | SyssurCommand::ToggleModifier { .. }
            | SyssurCommand::SetVisibility { .. }
            | SyssurCommand::SetDirection { .. }
            | SyssurCommand::TogglePortConjugation { .. }
            | SyssurCommand::ToggleDefUsage { .. }
            | SyssurCommand::ChangeElementKind { .. }
            | SyssurCommand::ExtractDefinition { .. }
            | SyssurCommand::MoveElementToPackage { .. }
            | SyssurCommand::SetFeatureValue { .. }
            | SyssurCommand::UpdateTransition { .. }
    ) {
        return elements::plan(cmd, current_text);
    }
    attributes::plan(cmd, current_text)
}
pub fn apply_text_edit(text: &str, edit: &TextEdit) -> String {
    let removed = edit.end.saturating_sub(edit.start);
    let mut out =
        String::with_capacity(text.len().saturating_sub(removed) + edit.replacement.len());
    out.push_str(&text[..edit.start]);
    out.push_str(&edit.replacement);
    out.push_str(&text[edit.end..]);
    out
}

fn add_package_import_edit(
    file: &str,
    text: &str,
    package_name: &str,
    target: &str,
    is_private: bool,
) -> Result<TextEdit, CommandError> {
    let vis = if is_private { "private " } else { "" };
    let clean_target = format_sysml_path(target.trim_end_matches("::*").trim_end_matches("::**"));
    let suffix = if target.ends_with("::**") {
        "::**"
    } else if target.ends_with("::*") || !target.contains("::") {
        "::*"
    } else {
        ""
    };
    let stmt_trim = format!("{vis}import {clean_target}{suffix};");
    if text.contains(&format!("import {clean_target}{suffix};")) {
        return Ok(TextEdit::noop(file));
    }

    if let Some(header_idx) = find_header_index(
        text,
        &["standard library package", "library package", "package"],
        package_name,
    ) {
        if let Some(brace_rel) = text[header_idx..].find('{') {
            let after_brace = header_idx + brace_rel + 1;
            let insert_at = if text[after_brace..].starts_with('\n') {
                after_brace + 1
            } else {
                after_brace
            };
            let prefix = if insert_at == after_brace { "\n" } else { "" };
            return Ok(TextEdit {
                file: file.to_string(),
                start: insert_at,
                end: insert_at,
                replacement: format!("{prefix}    {stmt_trim}\n"),
            });
        }
    }

    plan_insert_into_container(
        file,
        text,
        &["standard library package", "library package", "package"],
        package_name,
        &format!("    {stmt_trim}\n"),
    )
}

fn delete_element_edit(
    file: &str,
    text: &str,
    kind_hint: Option<&str>,
    name: &str,
) -> Result<TextEdit, CommandError> {
    let (start, end) = find_element_block_span(text, kind_hint, name)
        .ok_or_else(|| CommandError::MissingContainer(name.to_string(), file.to_string()))?;
    Ok(TextEdit {
        file: file.to_string(),
        start,
        end,
        replacement: String::new(),
    })
}

fn delete_span_edit(
    file: &str,
    text: &str,
    start: usize,
    end: usize,
) -> Result<TextEdit, CommandError> {
    if start >= end
        || end > text.len()
        || !text.is_char_boundary(start)
        || !text.is_char_boundary(end)
    {
        return Err(CommandError::MissingContainer(
            format!("span {start}..{end}"),
            file.to_string(),
        ));
    }

    let line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
    let leading_only_ws = text[line_start..start]
        .bytes()
        .all(|b| b == b' ' || b == b'\t');
    let del_start = if leading_only_ws { line_start } else { start };

    let mut del_end = end;
    while del_end < text.len() && matches!(text.as_bytes()[del_end], b' ' | b'\t') {
        del_end += 1;
    }
    if leading_only_ws {
        if text[del_end..].starts_with("\r\n") {
            del_end += 2;
        } else if text[del_end..].starts_with('\n') {
            del_end += 1;
        }
    }

    Ok(TextEdit {
        file: file.to_string(),
        start: del_start,
        end: del_end,
        replacement: String::new(),
    })
}

struct SysmlElementSpec<'a> {
    container: &'a str,
    keyword: &'a str,
    name: &'a str,
    is_def: bool,
    specializes: Option<&'a str>,
    type_ref: Option<&'a str>,
    doc: Option<&'a str>,
}

fn create_sysml_element_edit(
    file: &str,
    text: &str,
    spec: &SysmlElementSpec<'_>,
) -> Result<TextEdit, CommandError> {
    let SysmlElementSpec {
        container,
        keyword,
        name,
        is_def,
        specializes,
        type_ref,
        doc,
    } = *spec;
    let fname = format_sysml_name(name);
    let kw = keyword.trim();

    if kw == "package" || kw == "library package" {
        let insert_at = text.len();
        let prefix = if text.ends_with('\n') || text.is_empty() {
            ""
        } else {
            "\n"
        };
        return Ok(TextEdit {
            file: file.to_string(),
            start: insert_at,
            end: insert_at,
            replacement: format!(
                "{prefix}\n{kw} {fname} {{\n    private import StandardViewDefinitions::*;\n}}\n"
            ),
        });
    }

    let stmt = match kw {
        "comment" => {
            let body = doc.unwrap_or("Comment text");
            format!("    comment {fname} /* {body} */\n")
        }
        "import" => format!("    private import {fname}::*;\n"),
        "alias" => {
            let tgt = type_ref.unwrap_or("Target");
            format!("    alias {fname} for {tgt};\n")
        }
        "filter" => format!("    filter {name};\n"),
        "perform action" => format!("        perform action {fname};\n"),
        "exhibit state" => format!("        exhibit state {fname};\n"),
        "include use case" => format!("        include use case {fname};\n"),
        "assert constraint" => format!("        assert constraint {fname};\n"),
        "accept" => format!("        accept {fname} : Event;\n"),
        "send" => format!("        send {fname}();\n"),
        "assign" => format!("        assign {fname} := true;\n"),
        "terminate" => "        terminate;\n".to_string(),
        "if" => format!("        if true {{ action {fname}; }}\n"),
        "while" | "loop" => format!("        while true {{ action {fname}; }}\n"),
        "for" => format!("        for i in 1..2 {{ action {fname}; }}\n"),
        "subject" | "actor" | "stakeholder" => {
            let ty = type_ref
                .filter(|t| !t.trim().is_empty())
                .map(|t| format!(" : {}", format_sysml_name(t)))
                .unwrap_or_default();
            format!("        {kw} {fname}{ty};\n")
        }
        "event" | "timeslice" | "snapshot" => {
            let prefix = if kw == "event" {
                "event occurrence"
            } else {
                kw
            };
            format!("        {prefix} {fname};\n")
        }
        "ref" => {
            let ty = type_ref
                .filter(|t| !t.trim().is_empty())
                .map(|t| format!(" : {}", format_sysml_name(t)))
                .unwrap_or_default();
            format!("        ref {fname}{ty};\n")
        }
        "verification" => {
            let def_kw = if is_def {
                "verification def"
            } else {
                "verification"
            };
            let doc_line = doc
                .filter(|d| !d.trim().is_empty())
                .map(|d| format!("        doc /* {} */\n", d.trim()))
                .unwrap_or_default();
            format!("    {def_kw} {fname} {{\n{doc_line}        objective {{ }}\n    }}\n")
        }
        "enum" if is_def => {
            format!(
                "    enum def {fname} {{\n        enum optionA;\n        enum optionB;\n    }}\n"
            )
        }
        _ => {
            let def_part = if is_def { " def" } else { "" };
            let spec_part = specializes
                .filter(|s| !s.trim().is_empty())
                .map(|s| format!(" :> {}", format_sysml_name(s)))
                .unwrap_or_default();
            let type_part = type_ref
                .filter(|t| !t.trim().is_empty())
                .map(|t| format!(" : {}", format_sysml_name(t)))
                .unwrap_or_default();
            if let Some(d) = doc.filter(|d| !d.trim().is_empty()) {
                format!(
                    "    {kw}{def_part} {fname}{spec_part}{type_part} {{\n        doc /* {} */\n    }}\n",
                    d.trim()
                )
            } else if is_def
                || matches!(
                    kw,
                    "part" | "action" | "state" | "case" | "use case" | "analysis" | "requirement"
                )
            {
                format!("    {kw}{def_part} {fname}{spec_part}{type_part} {{\n    }}\n")
            } else {
                format!("    {kw}{def_part} {fname}{spec_part}{type_part};\n")
            }
        }
    };

    plan_insert_into_container(file, text, ALL_CONTAINER_PREFIXES, container, &stmt)
}

struct RelationshipSpec<'a> {
    owner_scope: &'a str,
    kind: &'a str,
    source: &'a str,
    target: &'a str,
    label: Option<&'a str>,
    guard: Option<&'a str>,
}

fn create_relationship_edit(
    file: &str,
    text: &str,
    spec: &RelationshipSpec<'_>,
) -> Result<TextEdit, CommandError> {
    let RelationshipSpec {
        owner_scope,
        kind,
        source,
        target,
        label,
        guard,
    } = *spec;
    let src_fmt = format_endpoint(source);
    let dst_fmt = format_endpoint(target);

    match kind {
        "specialization" | "subsetting" | "redefinition" | "reference_subsetting" | "typing" => {
            let op = match kind {
                "redefinition" => ":>>",
                "reference_subsetting" => "::>",
                "typing" => ":",
                _ => ":>",
            };
            return add_specialization_clause(file, text, source, op, &dst_fmt);
        }
        _ => {}
    }

    let stmt = match kind {
        "connection" => format!("        connect {src_fmt} to {dst_fmt};\n"),
        "interface" => {
            let lname = label
                .filter(|l| !l.trim().is_empty())
                .map(format_sysml_name)
                .unwrap_or_else(|| "link".to_string());
            format!("        interface {lname} connect {src_fmt} to {dst_fmt};\n")
        }
        "binding" => format!("        bind {src_fmt} = {dst_fmt};\n"),
        "flow" => format!("        flow from {src_fmt} to {dst_fmt};\n"),
        "allocate" => format!("        allocate {src_fmt} to {dst_fmt};\n"),
        "dependency" => format!("    dependency from {src_fmt} to {dst_fmt};\n"),
        "satisfy" => format!("    satisfy {dst_fmt} by {src_fmt};\n"),
        "verify" => format!("        objective {{ verify {dst_fmt}; }}\n"),
        "transition" => {
            let grd = guard
                .map(str::trim)
                .filter(|g| !g.is_empty())
                .map(|g| format!(" if {g}"))
                .unwrap_or_default();
            format!("        transition first {src_fmt}{grd} then {dst_fmt};\n")
        }
        "succession" | "guarded_succession" => {
            let grd = guard
                .map(str::trim)
                .filter(|g| !g.is_empty())
                .map(|g| format!(" if {g}"))
                .unwrap_or_default();
            format!("        first {src_fmt}{grd} then {dst_fmt};\n")
        }
        _ => format!("        connect {src_fmt} to {dst_fmt};\n"),
    };

    plan_insert_into_container(file, text, ALL_CONTAINER_PREFIXES, owner_scope, &stmt)
}
