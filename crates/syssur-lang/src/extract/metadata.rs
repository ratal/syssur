use crate::ast_util::{
    extract_doc_from_members, first_type_ref, format_expr, target_ref_display,
    target_ref_to_element_id, usage_name,
};
use std::collections::BTreeMap;
use sysmlv2_syntax::ast::{
    ExprKind, FeatureSpecialization, Member, MemberKind, QualifiedName, Usage, UsageDetail,
    UsageKind,
};
use syssur_model::{
    DefinitionGraph, ElementId, MetadataAnnotation, SemanticMetadataDef, Span, SysmlElement,
    SysmlElementKind,
};

pub(crate) fn all_custom_keywords(metadata: &[QualifiedName]) -> Vec<String> {
    metadata
        .iter()
        .filter_map(|qn| {
            let s = qn.to_display_string();
            let short = s.rsplit("::").next().unwrap_or(&s).trim().to_string();
            (!short.is_empty()).then_some(short)
        })
        .collect()
}

#[allow(dead_code)]
pub(crate) fn first_custom_keyword(metadata: &[QualifiedName]) -> Option<String> {
    all_custom_keywords(metadata).into_iter().next()
}

pub(crate) fn infer_kind_from_base_type(base_type: &str) -> Option<SysmlElementKind> {
    let short = base_type.rsplit("::").next().unwrap_or(base_type);
    let lower = short.to_ascii_lowercase();
    if lower.contains("attribute") {
        Some(SysmlElementKind::Attribute)
    } else if lower.contains("enum") {
        Some(SysmlElementKind::Enum)
    } else if lower.contains("item") {
        Some(SysmlElementKind::Item)
    } else if lower.contains("connection") {
        Some(SysmlElementKind::Connection)
    } else if lower.contains("interface") {
        Some(SysmlElementKind::Interface)
    } else if lower.contains("allocation") {
        Some(SysmlElementKind::Allocation)
    } else if lower.contains("flow") {
        Some(SysmlElementKind::Flow)
    } else if lower.contains("constraint") {
        Some(SysmlElementKind::Constraint)
    } else if lower.contains("concern") {
        Some(SysmlElementKind::Concern)
    } else if lower.contains("calculation") || lower == "calc" {
        Some(SysmlElementKind::Calc)
    } else if lower.contains("analysiscase") {
        Some(SysmlElementKind::AnalysisCase)
    } else if lower.contains("verificationcase") {
        Some(SysmlElementKind::VerificationCase)
    } else if lower.contains("usecase") {
        Some(SysmlElementKind::UseCase)
    } else if lower.contains("case") {
        Some(SysmlElementKind::Case)
    } else if lower.contains("viewpoint") {
        Some(SysmlElementKind::Viewpoint)
    } else if lower.contains("rendering") {
        Some(SysmlElementKind::Rendering)
    } else if lower.contains("metadata") {
        Some(SysmlElementKind::Metadata)
    } else if lower.contains("occurrence") || lower.contains("usage") {
        Some(SysmlElementKind::Occurrence)
    } else {
        None
    }
}

pub(crate) fn extract_semantic_metadata_def(
    id: &ElementId,
    name: &str,
    short_name: Option<String>,
    specializes: &[ElementId],
    body: Option<&[Member]>,
    span: Span,
    graph: &mut DefinitionGraph,
) {
    let is_semantic = specializes
        .iter()
        .any(|s| s.short_name().eq_ignore_ascii_case("SemanticMetadata"));
    let mut base_type: Option<String> = None;
    let mut annotated_element_types: Vec<String> = Vec::new();
    if let Some(members) = body {
        for m in members {
            let MemberKind::Usage(u) = &m.kind else {
                continue;
            };
            let key = usage_name(u).or_else(|| {
                u.declaration.specializations.iter().find_map(|s| match s {
                    FeatureSpecialization::Redefines(t) | FeatureSpecialization::Subsets(t) => t
                        .first()
                        .and_then(target_ref_to_element_id)
                        .map(|tid| tid.short_name().to_string()),
                    _ => None,
                })
            });
            match key.as_deref() {
                Some("baseType") => {
                    if let Some(val) = &u.value {
                        let extracted = match &val.expr.kind {
                            ExprKind::Classification { ty, .. } => target_ref_display(ty),
                            ExprKind::Ref(qn) => qn.to_display_string(),
                            _ => format_expr(&val.expr),
                        };
                        base_type = Some(extracted);
                    }
                }
                Some("annotatedElement") => {
                    for spec in &u.declaration.specializations {
                        match spec {
                            FeatureSpecialization::TypedBy(refs) => {
                                for r in refs {
                                    let disp = target_ref_display(&r.target);
                                    if !disp.is_empty() && !annotated_element_types.contains(&disp)
                                    {
                                        annotated_element_types.push(disp);
                                    }
                                }
                            }
                            FeatureSpecialization::Subsets(targets) => {
                                for t in targets {
                                    let disp = target_ref_display(t);
                                    if !disp.is_empty() && !annotated_element_types.contains(&disp)
                                    {
                                        annotated_element_types.push(disp);
                                    }
                                }
                            }
                            FeatureSpecialization::References(t) => {
                                let disp = target_ref_display(t);
                                if !disp.is_empty() && !annotated_element_types.contains(&disp) {
                                    annotated_element_types.push(disp);
                                }
                            }
                            _ => {}
                        }
                    }
                    if let Some(val) = &u.value {
                        let extracted = match &val.expr.kind {
                            ExprKind::Classification { ty, .. } => target_ref_display(ty),
                            ExprKind::Ref(qn) => qn.to_display_string(),
                            _ => format_expr(&val.expr),
                        };
                        if !extracted.is_empty() && !annotated_element_types.contains(&extracted) {
                            annotated_element_types.push(extracted);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    if !is_semantic && base_type.is_none() && annotated_element_types.is_empty() {
        return;
    }
    let inferred_kind = base_type.as_deref().and_then(infer_kind_from_base_type);
    graph.semantic_metadata_defs.insert(
        id.clone(),
        SemanticMetadataDef {
            id: id.clone(),
            name: name.to_string(),
            short_name,
            base_type,
            annotated_element_types,
            inferred_kind,
            span,
        },
    );
}

pub(crate) fn meta_short(raw: &str) -> &str {
    raw.rsplit("::").next().unwrap_or(raw)
}

pub(crate) fn has_prefix_keyword(usage: &Usage, kw: &str) -> bool {
    usage
        .prefix
        .metadata
        .iter()
        .any(|m| meta_short(&m.to_display_string()).eq_ignore_ascii_case(kw))
}

pub(crate) fn extract_prefix_metadata(
    metadata: &[sysmlv2_syntax::ast::QualifiedName],
    target: &ElementId,
    span: &Span,
    graph: &mut DefinitionGraph,
) {
    for qn in metadata {
        let mc = qn.to_display_string();
        if mc.is_empty() {
            continue;
        }
        graph.metadata_annotations.push(MetadataAnnotation {
            metaclass: mc,
            target: target.clone(),
            is_prefix: true,
            properties: BTreeMap::new(),
            span: span.clone(),
        });
    }
}

pub(crate) fn collect_metadata_properties(
    members: &[Member],
    prefix: &str,
    out: &mut BTreeMap<String, String>,
) {
    for m in members {
        if let MemberKind::Usage(u) = &m.kind {
            let key_base = usage_name(u).or_else(|| {
                u.declaration.specializations.iter().find_map(|s| match s {
                    FeatureSpecialization::Redefines(t) | FeatureSpecialization::Subsets(t) => t
                        .first()
                        .and_then(target_ref_to_element_id)
                        .map(|id| id.short_name().to_string()),
                    _ => None,
                })
            });
            let Some(k) = key_base else {
                continue;
            };
            let full_key = if prefix.is_empty() {
                k
            } else {
                format!("{prefix}.{k}")
            };
            if let Some(val) = &u.value {
                out.insert(full_key.clone(), format_expr(&val.expr));
            }
            if let Some(sub_body) = &u.body {
                collect_metadata_properties(sub_body, &full_key, out);
            }
        }
    }
}

pub(crate) fn insert_metadata_element_if_anchored(
    owner: &ElementId,
    usage: &Usage,
    span: Span,
    graph: &mut DefinitionGraph,
) {
    let annotated_elements: Vec<ElementId> = match &usage.detail {
        UsageDetail::Metadata { about } => about
            .iter()
            .map(|qn| ElementId::new(qn.to_display_string()))
            .collect(),
        _ => Vec::new(),
    };
    let explicit_name = usage_name(usage);
    if explicit_name.is_none() && annotated_elements.is_empty() {
        return;
    }
    let type_ref = first_type_ref(usage).map(|(t, _)| t);
    let is_anonymous = explicit_name.is_none();
    let short_meta = type_ref
        .as_ref()
        .map(|t| t.short_name())
        .unwrap_or("Metadata");
    if short_meta.eq_ignore_ascii_case("DiagramLayout") {
        return;
    }
    let name = explicit_name.unwrap_or_else(|| format!("{short_meta}_{}", span.start));
    let elem_id = if owner.as_str().is_empty() {
        ElementId::new(&name)
    } else {
        owner.child(&name)
    };
    let mut props = BTreeMap::new();
    if let Some(body) = &usage.body {
        collect_metadata_properties(body, "", &mut props);
    }
    let members: Vec<String> = props
        .into_iter()
        .map(|(k, v)| format!("{k} = {v}"))
        .collect();
    let custom_keywords = all_custom_keywords(&usage.prefix.metadata);
    let custom_keyword = custom_keywords.first().cloned();
    graph.generic_elements.insert(
        elem_id.clone(),
        SysmlElement {
            id: elem_id,
            name,
            kind: SysmlElementKind::Metadata,
            is_def: false,
            short_id: usage
                .declaration
                .id
                .short_name
                .as_ref()
                .map(|n| n.value.clone()),
            type_ref,
            specializes: vec![],
            doc: extract_doc_from_members(usage.body.as_deref()),
            is_anonymous,
            annotated_elements,
            locale: None,
            language: None,
            custom_keyword,
            custom_keywords,
            members,
            result_expr: None,
            span,
        },
    );
}

pub(crate) fn extract_nested_metadata_from_body(
    owner: &ElementId,
    body: Option<&[Member]>,
    file: &str,
    graph: &mut DefinitionGraph,
) {
    let Some(members) = body else {
        return;
    };
    for m in members {
        if let MemberKind::Usage(u) = &m.kind {
            if u.kind == UsageKind::Metadata {
                let mspan = Span::new(file, m.span.start as usize, m.span.end as usize);
                extract_metadata_usage(owner, u, mspan.clone(), graph);
                insert_metadata_element_if_anchored(owner, u, mspan, graph);
            }
        }
    }
}

pub(crate) fn extract_metadata_usage(
    owner: &ElementId,
    usage: &Usage,
    span: Span,
    graph: &mut DefinitionGraph,
) {
    let metaclass = first_type_ref(usage)
        .map(|(id, _)| id.0)
        .or_else(|| usage_name(usage))
        .unwrap_or_else(|| "Metadata".to_string());
    if metaclass
        .rsplit("::")
        .next()
        .unwrap_or(&metaclass)
        .eq_ignore_ascii_case("DiagramLayout")
    {
        return;
    }

    let mut properties = BTreeMap::new();
    if let Some(body) = &usage.body {
        collect_metadata_properties(body, "", &mut properties);
    }

    let targets: Vec<ElementId> = match &usage.detail {
        UsageDetail::Metadata { about } if !about.is_empty() => about
            .iter()
            .map(|qn| {
                let raw = qn.to_display_string();
                if owner.as_str().is_empty() || raw.starts_with(owner.as_str()) {
                    ElementId::new(raw)
                } else {
                    owner.child(&raw)
                }
            })
            .collect(),
        _ => vec![owner.clone()],
    };

    for target in targets {
        graph.metadata_annotations.push(MetadataAnnotation {
            metaclass: metaclass.clone(),
            target,
            is_prefix: false,
            properties: properties.clone(),
            span: span.clone(),
        });
    }
}
