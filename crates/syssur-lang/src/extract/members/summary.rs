use super::*;
use crate::ast_util::{format_inline_doc, format_multiplicity};

pub(crate) fn extract_element_body_summary(
    elem_kind: SysmlElementKind,
    body: Option<&[Member]>,
) -> (Vec<String>, Option<String>) {
    let Some(members) = body else {
        return (Vec::new(), None);
    };
    let mut items = Vec::new();
    let mut result_expr = None;
    for m in members {
        match &m.kind {
            MemberKind::Result(e) => {
                result_expr = Some(format_expr(e));
            }
            MemberKind::Return(r) => {
                if let Some(lbl) = format_param_usage(r) {
                    items.push(format!("return {lbl}"));
                }
            }
            MemberKind::Objective(obj) => {
                let obj_name = usage_name(obj);
                let obj_ty = first_type_ref(obj).map(|(t, _)| t.short_name().to_string());
                let header = match (obj_name.as_deref(), obj_ty.as_deref()) {
                    (Some(n), Some(t)) => format!("objective {n} : {t}"),
                    (Some(n), None) => format!("objective {n}"),
                    (None, Some(t)) => format!("objective : {t}"),
                    (None, None) => "objective".to_string(),
                };
                items.push(header);
                if let Some(obj_members) = &obj.body {
                    for om in obj_members {
                        match &om.kind {
                            MemberKind::RequirementConstraint { kind, usage } => {
                                let kw = match kind {
                                    RequirementConstraintKind::Assumption => "assume",
                                    RequirementConstraintKind::Requirement => "require",
                                };
                                items.push(format_req_constraint_line(kw, usage));
                            }
                            MemberKind::Doc(d) => {
                                let s = format_inline_doc(&d.body);
                                if !s.is_empty() {
                                    items.push(format!("  {s}"));
                                }
                            }
                            MemberKind::Result(e) => {
                                result_expr.get_or_insert_with(|| format_expr(e));
                            }
                            MemberKind::Usage(u) if u.kind == UsageKind::Attribute => {
                                if let Some(lbl) = format_param_usage(u) {
                                    items.push(format!("objective {lbl}"));
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            MemberKind::Subject(u) => {
                let name = usage_name(u);
                let ty = first_type_ref(u).map(|(t, _)| t.short_name().to_string());
                let line = match (name.as_deref(), ty.as_deref()) {
                    (Some(n), Some(t)) => format!("subject {n} : {t}"),
                    (Some(n), None) => format!("subject {n}"),
                    (None, Some(t)) => format!("subject : {t}"),
                    (None, None) => "subject".to_string(),
                };
                items.push(line);
            }
            MemberKind::Actor(u) => {
                if let Some(n) = usage_name(u) {
                    let ty = first_type_ref(u)
                        .map(|(t, _)| format!(" : {}", t.short_name()))
                        .unwrap_or_default();
                    items.push(format!("actor {n}{ty}"));
                }
            }
            MemberKind::Stakeholder(u) => {
                if let Some(n) = usage_name(u) {
                    let ty = first_type_ref(u)
                        .map(|(t, _)| format!(" : {}", t.short_name()))
                        .unwrap_or_default();
                    items.push(format!("stakeholder {n}{ty}"));
                }
            }
            MemberKind::FramedConcern(u) => {
                let name = usage_name(u);
                let ty = first_type_ref(u).map(|(t, _)| t.short_name().to_string());
                let line = match (name.as_deref(), ty.as_deref()) {
                    (Some(n), Some(t)) => format!("frame {n} : {t}"),
                    (Some(n), None) => format!("frame {n}"),
                    (None, Some(t)) => format!("frame : {t}"),
                    (None, None) => "frame".to_string(),
                };
                items.push(line);
                if let Some(doc_str) = extract_doc_from_members(u.body.as_deref())
                    .map(|d| format_inline_doc(&d))
                    .filter(|s| !s.is_empty())
                {
                    items.push(format!("  {doc_str}"));
                }
            }
            MemberKind::RequirementConstraint { kind, usage } => {
                let kw = match kind {
                    RequirementConstraintKind::Assumption => "assume",
                    RequirementConstraintKind::Requirement => "require",
                };
                items.push(format_req_constraint_line(kw, usage));
            }
            MemberKind::Usage(u) => append_usage_summary(elem_kind, u, &mut items),
            _ => {}
        }
    }
    let items = group_summary_items(elem_kind, items);
    (items, result_expr)
}

fn append_usage_summary(elem_kind: SysmlElementKind, u: &Usage, items: &mut Vec<String>) {
    match elem_kind {
        SysmlElementKind::Enum => {
            if let Some(n) = usage_name(u) {
                let val = u
                    .value
                    .as_ref()
                    .map(|v| format!(" = {}", format_expr(&v.expr)))
                    .unwrap_or_default();
                items.push(format!("{n}{val}"));
            }
        }
        SysmlElementKind::Calc
        | SysmlElementKind::Constraint
        | SysmlElementKind::AssertConstraint => {
            if u.prefix.direction.is_some()
                || matches!(
                    u.kind,
                    UsageKind::Attribute
                        | UsageKind::Default
                        | UsageKind::Ref
                        | UsageKind::Constraint
                        | UsageKind::AssertConstraint
                        | UsageKind::Calc
                )
            {
                if let Some(lbl) = format_param_usage(u) {
                    let prefix = match u.kind {
                        UsageKind::Constraint => "constraint ",
                        UsageKind::AssertConstraint => "assert constraint ",
                        UsageKind::Calc => "calc ",
                        _ => "",
                    };
                    items.push(format!("{prefix}{lbl}"));
                } else if let Some(redef) =
                    u.declaration.specializations.iter().find_map(|s| match s {
                        FeatureSpecialization::Redefines(t) => {
                            t.first().and_then(target_ref_to_element_id).map(|id| id.0)
                        }
                        _ => None,
                    })
                {
                    let ty = first_type_ref(u)
                        .map(|(t, _)| format!(" : {}", t.short_name()))
                        .unwrap_or_default();
                    let val = u
                        .value
                        .as_ref()
                        .map(|v| format!(" = {}", format_expr(&v.expr)))
                        .unwrap_or_default();
                    items.push(format!(":>> {redef}{ty}{val}"));
                }
            }
        }
        SysmlElementKind::Connection
        | SysmlElementKind::Interface
        | SysmlElementKind::Allocation
        | SysmlElementKind::Flow => {
            if u.prefix.is_end {
                if let Some(n) = usage_name(u).or_else(|| end_target_display(u)) {
                    let cross_part = u
                        .prefix
                        .end_cross
                        .as_deref()
                        .map(|cross| {
                            let cname = cross
                                .decl
                                .id
                                .name
                                .as_ref()
                                .or(cross.decl.id.short_name.as_ref())
                                .map(|id| id.value.as_str());
                            let cmult = cross.decl.multiplicity.as_deref().map(format_multiplicity);
                            match (cname, cmult.as_deref()) {
                                (Some(cn), Some(cm)) => format!("{cn}{cm} "),
                                (Some(cn), None) => format!("{cn} "),
                                (None, Some(cm)) => format!("{cm} "),
                                (None, None) => String::new(),
                            }
                        })
                        .unwrap_or_default();
                    let kind_kw =
                        if u.prefix.end_cross.is_some() || u.declaration.multiplicity.is_some() {
                            match u.kind {
                                UsageKind::Item => "item ",
                                UsageKind::Part => "part ",
                                UsageKind::Port => "port ",
                                _ => "",
                            }
                        } else {
                            ""
                        };
                    let ty = first_type_ref(u)
                        .map(|(t, conj)| {
                            format!(" : {}{}", if conj { "~" } else { "" }, t.short_name())
                        })
                        .unwrap_or_default();
                    let mult = u
                        .declaration
                        .multiplicity
                        .as_deref()
                        .map(format_multiplicity)
                        .unwrap_or_default();
                    items.push(format!("end {cross_part}{kind_kw}{n}{ty}{mult}"));
                }
            } else if matches!(
                u.kind,
                UsageKind::Attribute
                    | UsageKind::Ref
                    | UsageKind::Default
                    | UsageKind::Item
                    | UsageKind::Part
                    | UsageKind::Constraint
                    | UsageKind::AssertConstraint
            ) {
                if let Some(lbl) = format_param_usage(u) {
                    let prefix = match u.kind {
                        UsageKind::Part => "part ",
                        UsageKind::Item => "item ",
                        UsageKind::Constraint | UsageKind::AssertConstraint => "constraint ",
                        _ => "",
                    };
                    items.push(format!("{prefix}{lbl}"));
                } else if let Some(redef) =
                    u.declaration.specializations.iter().find_map(|s| match s {
                        FeatureSpecialization::Redefines(t) => {
                            t.first().and_then(target_ref_to_element_id).map(|id| id.0)
                        }
                        _ => None,
                    })
                {
                    let ty = first_type_ref(u)
                        .map(|(t, _)| format!(" : {}", t.short_name()))
                        .unwrap_or_default();
                    let val = u
                        .value
                        .as_ref()
                        .map(|v| format!(" = {}", format_expr(&v.expr)))
                        .unwrap_or_default();
                    items.push(format!(":>> {redef}{ty}{val}"));
                }
            }
        }
        SysmlElementKind::Case
        | SysmlElementKind::AnalysisCase
        | SysmlElementKind::VerificationCase
        | SysmlElementKind::UseCase => {
            if u.prefix.direction.is_some()
                || matches!(
                    u.kind,
                    UsageKind::Attribute
                        | UsageKind::Constraint
                        | UsageKind::Calc
                        | UsageKind::Action
                        | UsageKind::Analysis
                        | UsageKind::Verification
                        | UsageKind::UseCase
                        | UsageKind::Include
                        | UsageKind::Perform
                )
            {
                if let Some(lbl) = format_param_usage(u) {
                    let prefix = match u.kind {
                        UsageKind::Constraint => "constraint ",
                        UsageKind::Calc => "calc ",
                        UsageKind::Action => "action ",
                        UsageKind::Analysis => "analysis ",
                        UsageKind::Verification => "verification ",
                        UsageKind::UseCase => "use case ",
                        UsageKind::Include => "include ",
                        UsageKind::Perform => "perform ",
                        _ => "",
                    };
                    items.push(format!("{prefix}{lbl}"));
                }
            }
        }
        SysmlElementKind::Attribute
        | SysmlElementKind::Item
        | SysmlElementKind::Occurrence
        | SysmlElementKind::Timeslice
        | SysmlElementKind::Snapshot
        | SysmlElementKind::Metadata
            if u.prefix.portion.is_none()
                && matches!(
                    u.kind,
                    UsageKind::Attribute
                        | UsageKind::Ref
                        | UsageKind::Default
                        | UsageKind::Item
                        | UsageKind::Part
                        | UsageKind::Constraint
                        | UsageKind::AssertConstraint
                ) =>
        {
            if let Some(lbl) = format_param_usage(u) {
                let prefix = match u.kind {
                    UsageKind::Part => "part ",
                    UsageKind::Item => "item ",
                    UsageKind::Constraint | UsageKind::AssertConstraint => "constraint ",
                    _ => "",
                };
                items.push(format!("{prefix}{lbl}"));
            } else if let Some(redef) = u.declaration.specializations.iter().find_map(|s| match s {
                FeatureSpecialization::Redefines(t) => {
                    t.first().and_then(target_ref_to_element_id).map(|id| id.0)
                }
                _ => None,
            }) {
                let ty = first_type_ref(u)
                    .map(|(t, _)| format!(" : {}", t.short_name()))
                    .unwrap_or_default();
                let val = u
                    .value
                    .as_ref()
                    .map(|v| format!(" = {}", format_expr(&v.expr)))
                    .unwrap_or_default();
                items.push(format!(":>> {redef}{ty}{val}"));
            }
        }
        _ => {}
    }
}

fn group_summary_items(elem_kind: SysmlElementKind, mut items: Vec<String>) -> Vec<String> {
    if !items.is_empty() {
        match elem_kind {
            SysmlElementKind::Item
            | SysmlElementKind::Occurrence
            | SysmlElementKind::Timeslice
            | SysmlElementKind::Snapshot => {
                let mut attrs = Vec::new();
                let mut item_rows = Vec::new();
                let mut part_rows = Vec::new();
                for it in items {
                    if it.starts_with("item ") {
                        item_rows.push(it);
                    } else if it.starts_with("part ") {
                        part_rows.push(it);
                    } else {
                        attrs.push(it);
                    }
                }
                let mut grouped = Vec::new();
                if !attrs.is_empty() {
                    grouped.push("## attributes".to_string());
                    grouped.extend(attrs);
                }
                if !item_rows.is_empty() {
                    grouped.push("## items".to_string());
                    grouped.extend(item_rows);
                }
                if !part_rows.is_empty() {
                    grouped.push("## parts".to_string());
                    grouped.extend(part_rows);
                }
                items = grouped;
            }
            SysmlElementKind::Connection
            | SysmlElementKind::Interface
            | SysmlElementKind::Allocation
            | SysmlElementKind::Flow => {
                let has_end = items.iter().any(|it| it.starts_with("end "));
                let has_non_end = items.iter().any(|it| !it.starts_with("end "));
                if has_end && has_non_end {
                    let mut member_rows = Vec::new();
                    let mut end_rows = Vec::new();
                    for it in items {
                        if it.starts_with("end ") {
                            end_rows.push(it);
                        } else {
                            member_rows.push(it);
                        }
                    }
                    let all_items = member_rows.iter().all(|it| it.starts_with("item "));
                    let mut grouped = Vec::new();
                    grouped.push(if all_items {
                        "## items".to_string()
                    } else {
                        "## members".to_string()
                    });
                    grouped.extend(member_rows);
                    grouped.push("## ends".to_string());
                    grouped.extend(end_rows);
                    items = grouped;
                }
            }
            _ => {}
        }
    }
    items
}
