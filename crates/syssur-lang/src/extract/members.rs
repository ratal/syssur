use super::*;
use crate::ast_util::{format_inline_doc, format_multiplicity};

pub(crate) fn extract_members(
    file: &str,
    scope: Option<&ElementId>,
    enclosing_part_def: Option<&ElementId>,
    members: &[Member],
    graph: &mut DefinitionGraph,
) {
    for member in members {
        let span = Span::new(file, member.span.start as usize, member.span.end as usize);
        match &member.kind {
            MemberKind::Package(pkg) => {
                let name = pkg
                    .id
                    .name
                    .as_ref()
                    .or(pkg.id.short_name.as_ref())
                    .map(|n| n.value.clone())
                    .unwrap_or_else(|| "<anonymous>".to_string());
                let pkg_id = match scope {
                    Some(parent) => parent.child(&name),
                    None => ElementId::new(&name),
                };

                let mut imports = Vec::new();
                let mut import_entries = Vec::new();
                let mut filter_exprs = Vec::new();
                if let Some(body) = &pkg.body {
                    for child in body {
                        match &child.kind {
                            MemberKind::Import(imp) => {
                                let target_raw = imp.target.to_display_string();
                                let mut target = target_raw.clone();
                                if imp.is_recursive {
                                    target.push_str("::**");
                                } else if imp.is_namespace {
                                    target.push_str("::*");
                                }
                                let imp_filters: Vec<FilterExpr> =
                                    imp.filters.iter().map(expr_to_filter_expr).collect();
                                if !imp_filters.is_empty() {
                                    let rendered_filters: Vec<String> =
                                        imp.filters.iter().map(format_expr).collect();
                                    target.push('[');
                                    target.push_str(&rendered_filters.join("]["));
                                    target.push(']');
                                }
                                imports.push(target);
                                import_entries.push(PackageImport {
                                    target: target_raw,
                                    is_private: matches!(
                                        child.visibility,
                                        Some(Visibility::Private)
                                    ),
                                    is_namespace: imp.is_namespace,
                                    is_recursive: imp.is_recursive,
                                    filter_exprs: imp_filters,
                                });
                            }
                            MemberKind::Filter(expr) => {
                                filter_exprs.push(expr_to_filter_expr(expr));
                            }
                            _ => {}
                        }
                    }
                    extract_members(file, Some(&pkg_id), None, body, graph);
                }

                extract_prefix_metadata(&pkg.metadata, &pkg_id, &span, graph);
                graph.packages.insert(
                    pkg_id.clone(),
                    PackageNode {
                        id: pkg_id,
                        name,
                        is_library: pkg.is_library,
                        is_standard: pkg.is_standard,
                        imports,
                        import_entries,
                        filter_exprs,
                        filtered_members: Vec::new(),
                        span,
                    },
                );
            }
            MemberKind::Definition(def) => {
                extract_definition(file, scope, member.visibility, def, span, graph);
            }
            MemberKind::Usage(usage) => {
                if let Some(parent_def_id) = enclosing_part_def {
                    attach_usage_to_part_def(file, scope, parent_def_id, usage, span, graph);
                } else {
                    extract_top_level_usage(file, scope, member.visibility, usage, span, graph);
                }
            }
            MemberKind::Dependency(dep) => {
                let owner = scope.cloned().unwrap_or_else(|| ElementId::new(""));
                let name = dep
                    .id
                    .name
                    .as_ref()
                    .or(dep.id.short_name.as_ref())
                    .map(|n| n.value.clone());
                let is_refinement = dep.metadata.iter().any(|m| {
                    let s = m.to_display_string();
                    s.rsplit("::")
                        .next()
                        .unwrap_or(&s)
                        .eq_ignore_ascii_case("refinement")
                });
                let dep_kind = if is_refinement {
                    RelationshipKind::Refinement
                } else {
                    RelationshipKind::Dependency
                };
                for client in &dep.clients {
                    for supplier in &dep.suppliers {
                        let id = owner.child(name.as_deref().unwrap_or("dep"));
                        extract_prefix_metadata(&dep.metadata, &id, &span, graph);
                        graph.connections.push(ConnectionEdge {
                            id,
                            name: name.clone(),
                            kind: dep_kind,
                            interface_def: None,
                            owner_scope: owner.clone(),
                            source_path: client.to_display_string(),
                            target_path: supplier.to_display_string(),
                            end_labels: None,
                            is_definition: false,
                            span: span.clone(),
                        });
                    }
                }
            }
            MemberKind::Comment(c) => {
                let is_anonymous = c.id.name.is_none() && c.id.short_name.is_none();
                let name =
                    c.id.name
                        .as_ref()
                        .or(c.id.short_name.as_ref())
                        .map(|n| n.value.clone())
                        .unwrap_or_else(|| format!("comment_{}", span.start));
                let id = scope
                    .map(|p| p.child(&name))
                    .unwrap_or_else(|| ElementId::new(&name));
                let annotated_elements = c
                    .about
                    .iter()
                    .map(|qn| ElementId::new(qn.to_display_string()))
                    .collect();
                graph.generic_elements.insert(
                    id.clone(),
                    SysmlElement {
                        id,
                        name,
                        kind: SysmlElementKind::Comment,
                        is_def: false,
                        short_id: c.id.short_name.as_ref().map(|n| n.value.clone()),
                        type_ref: None,
                        specializes: vec![],
                        doc: Some(c.body.trim().to_string()),
                        is_anonymous,
                        annotated_elements,
                        locale: c.locale.clone(),
                        language: None,
                        custom_keyword: None,
                        custom_keywords: vec![],
                        members: vec![],
                        result_expr: None,
                        span,
                    },
                );
            }
            MemberKind::Alias(a) => {
                let name =
                    a.id.name
                        .as_ref()
                        .or(a.id.short_name.as_ref())
                        .map(|n| n.value.clone())
                        .unwrap_or_else(|| a.target.to_display_string());
                let id = scope
                    .map(|p| p.child(&name))
                    .unwrap_or_else(|| ElementId::new(&name));
                graph.generic_elements.insert(
                    id.clone(),
                    SysmlElement {
                        id,
                        name,
                        kind: SysmlElementKind::Alias,
                        is_def: false,
                        short_id: a.id.short_name.as_ref().map(|n| n.value.clone()),
                        type_ref: Some(ElementId::new(a.target.to_display_string())),
                        specializes: vec![],
                        doc: None,
                        is_anonymous: false,
                        annotated_elements: vec![],
                        locale: None,
                        language: None,
                        custom_keyword: None,
                        custom_keywords: vec![],
                        members: vec![],
                        result_expr: None,
                        span,
                    },
                );
            }
            MemberKind::Filter(expr) => {
                let id = scope
                    .map(|p| p.child(&format!("filter_{}", span.start)))
                    .unwrap_or_else(|| ElementId::new(format!("filter_{}", span.start)));
                graph.generic_elements.insert(
                    id.clone(),
                    SysmlElement {
                        id,
                        name: format!("filter {}", format_expr(expr)),
                        kind: SysmlElementKind::Filter,
                        is_def: false,
                        short_id: None,
                        type_ref: None,
                        specializes: vec![],
                        doc: Some(format_expr(expr)),
                        is_anonymous: false,
                        annotated_elements: vec![],
                        locale: None,
                        language: None,
                        custom_keyword: None,
                        custom_keywords: vec![],
                        members: vec![],
                        result_expr: None,
                        span,
                    },
                );
            }
            MemberKind::TextualRep(rep) => {
                let is_anonymous = rep.id.name.is_none() && rep.id.short_name.is_none();
                let name = rep
                    .id
                    .name
                    .as_ref()
                    .or(rep.id.short_name.as_ref())
                    .map(|n| n.value.clone())
                    .unwrap_or_else(|| format!("rep_{}", rep.language));
                let id = scope
                    .map(|p| p.child(&name))
                    .unwrap_or_else(|| ElementId::new(&name));
                graph.generic_elements.insert(
                    id.clone(),
                    SysmlElement {
                        id,
                        name,
                        kind: SysmlElementKind::TextualRep,
                        is_def: false,
                        short_id: rep.id.short_name.as_ref().map(|n| n.value.clone()),
                        type_ref: None,
                        specializes: vec![],
                        doc: Some(rep.body.trim().to_string()),
                        is_anonymous,
                        annotated_elements: vec![],
                        locale: None,
                        language: Some(rep.language.clone()),
                        custom_keyword: None,
                        custom_keywords: vec![],
                        members: vec![],
                        result_expr: None,
                        span,
                    },
                );
            }
            MemberKind::RequirementVerification(u) => {
                extract_verify_usage(scope, u, span, graph);
            }
            MemberKind::Import(_)
            | MemberKind::Doc(_)
            | MemberKind::InitialNode(_)
            | MemberKind::Subject(_)
            | MemberKind::Actor(_)
            | MemberKind::Stakeholder(_)
            | MemberKind::Objective(_)
            | MemberKind::RequirementConstraint { .. }
            | MemberKind::FramedConcern(_)
            | MemberKind::StateSubaction { .. }
            | MemberKind::Expose(_)
            | MemberKind::Render(_)
            | MemberKind::Return(_)
            | MemberKind::Result(_)
            | MemberKind::Relationship(_)
            | MemberKind::MultiplicityDecl(_) => {
                // Handled by owning definition/usage extractors or non-graphical at root scope.
            }
        }
    }
}

pub(crate) fn extract_generic_body_members(
    file: &str,
    owner: &ElementId,
    body: &[Member],
    graph: &mut DefinitionGraph,
) {
    let insert_member = |graph: &mut DefinitionGraph,
                         m: &Member,
                         u: &Usage,
                         kind: SysmlElementKind,
                         name: String,
                         type_ref: Option<ElementId>,
                         mspan: Span|
     -> ElementId {
        let child_id = owner.child(&name);
        graph
            .element_modifiers
            .insert(child_id.clone(), usage_modifiers(m.visibility, u));
        extract_nested_metadata_from_body(&child_id, u.body.as_deref(), file, graph);
        let (members, result_expr) = extract_element_body_summary(kind, u.body.as_deref());
        let custom_keywords = all_custom_keywords(&u.prefix.metadata);
        let custom_keyword = custom_keywords.first().cloned();
        graph.generic_elements.insert(
            child_id.clone(),
            SysmlElement {
                id: child_id.clone(),
                name,
                kind,
                is_def: false,
                short_id: u
                    .declaration
                    .id
                    .short_name
                    .as_ref()
                    .map(|n| n.value.clone()),
                type_ref,
                specializes: extract_usage_specializes(u),
                doc: extract_doc_from_members(u.body.as_deref()),
                is_anonymous: false,
                annotated_elements: vec![],
                locale: None,
                language: None,
                custom_keyword,
                custom_keywords,
                members,
                result_expr,
                span: mspan,
            },
        );
        child_id
    };

    for m in body {
        let mspan = Span::new(file, m.span.start as usize, m.span.end as usize);
        match &m.kind {
            MemberKind::Subject(u) => {
                if let Some(name) = usage_name(u) {
                    insert_member(
                        graph,
                        m,
                        u,
                        SysmlElementKind::Subject,
                        name,
                        first_type_ref(u).map(|(t, _)| t),
                        mspan,
                    );
                }
            }
            MemberKind::Actor(u) => {
                if let Some(name) = usage_name(u) {
                    insert_member(
                        graph,
                        m,
                        u,
                        SysmlElementKind::Actor,
                        name,
                        first_type_ref(u).map(|(t, _)| t),
                        mspan,
                    );
                }
            }
            MemberKind::Stakeholder(u) => {
                if let Some(name) = usage_name(u) {
                    insert_member(
                        graph,
                        m,
                        u,
                        SysmlElementKind::Stakeholder,
                        name,
                        first_type_ref(u).map(|(t, _)| t),
                        mspan,
                    );
                }
            }
            MemberKind::FramedConcern(u) => {
                let type_ref = first_type_ref(u).map(|(t, _)| t).or_else(|| {
                    u.declaration
                        .specializations
                        .iter()
                        .find_map(|spec| match spec {
                            FeatureSpecialization::References(t) => target_ref_to_element_id(t),
                            FeatureSpecialization::Subsets(targets) => {
                                targets.first().and_then(target_ref_to_element_id)
                            }
                            _ => None,
                        })
                });
                if let Some(name) =
                    usage_name(u).or_else(|| type_ref.as_ref().map(|t| t.short_name().to_string()))
                {
                    insert_member(
                        graph,
                        m,
                        u,
                        SysmlElementKind::Concern,
                        name,
                        type_ref,
                        mspan,
                    );
                }
            }
            MemberKind::Usage(u)
                if matches!(
                    u.kind,
                    UsageKind::Include
                        | UsageKind::UseCase
                        | UsageKind::Case
                        | UsageKind::Analysis
                        | UsageKind::Verification
                        | UsageKind::Occurrence
                        | UsageKind::Event
                ) || u.prefix.portion.is_some()
                    || (u.prefix.is_individual && u.kind == UsageKind::Default) =>
            {
                if let Some(elem_kind) =
                    map_usage_kind(u.kind, u.prefix.portion, u.prefix.is_individual)
                {
                    let type_ref = first_type_ref(u).map(|(t, _)| t).or_else(|| {
                        if u.kind == UsageKind::Include {
                            u.declaration
                                .specializations
                                .iter()
                                .find_map(|spec| match spec {
                                    FeatureSpecialization::References(t) => {
                                        target_ref_to_element_id(t)
                                    }
                                    FeatureSpecialization::Subsets(targets) => {
                                        targets.first().and_then(target_ref_to_element_id)
                                    }
                                    _ => None,
                                })
                        } else {
                            None
                        }
                    });
                    let redef_or_sub_name =
                        u.declaration
                            .specializations
                            .iter()
                            .find_map(|spec| match spec {
                                FeatureSpecialization::Redefines(targets)
                                | FeatureSpecialization::Subsets(targets) => targets
                                    .first()
                                    .and_then(target_ref_to_element_id)
                                    .map(|t| t.short_name().to_string()),
                                FeatureSpecialization::References(t) => {
                                    target_ref_to_element_id(t).map(|t| t.short_name().to_string())
                                }
                                _ => None,
                            });
                    if let Some(name) = usage_name(u)
                        .or(redef_or_sub_name)
                        .or_else(|| type_ref.as_ref().map(|t| t.short_name().to_string()))
                    {
                        let child_id = insert_member(graph, m, u, elem_kind, name, type_ref, mspan);
                        if let Some(sub_body) = &u.body {
                            extract_body_verifications(file, &child_id, sub_body, graph);
                            extract_generic_body_members(file, &child_id, sub_body, graph);
                        }
                    }
                }
            }
            MemberKind::Usage(u)
                if matches!(
                    u.kind,
                    UsageKind::State
                        | UsageKind::Exhibit
                        | UsageKind::Action
                        | UsageKind::Perform
                        | UsageKind::Part
                        | UsageKind::Calc
                        | UsageKind::Rendering
                        | UsageKind::Viewpoint
                        | UsageKind::Concern
                        | UsageKind::View
                        | UsageKind::Extended
                        | UsageKind::Connection
                        | UsageKind::Interface
                        | UsageKind::Flow
                        | UsageKind::SuccessionFlow
                        | UsageKind::Allocation
                        | UsageKind::Binding
                ) =>
            {
                extract_top_level_usage(file, Some(owner), m.visibility, u, mspan, graph);
            }
            MemberKind::Render(u) if usage_name(u).is_some() => {
                extract_top_level_usage(file, Some(owner), m.visibility, u, mspan, graph);
            }
            MemberKind::Definition(def) => {
                extract_definition(file, Some(owner), m.visibility, def, mspan, graph);
            }
            _ => {}
        }
    }
}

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
            MemberKind::Usage(u) => match elem_kind {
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
                                    let cmult =
                                        cross.decl.multiplicity.as_deref().map(format_multiplicity);
                                    match (cname, cmult.as_deref()) {
                                        (Some(cn), Some(cm)) => format!("{cn}{cm} "),
                                        (Some(cn), None) => format!("{cn} "),
                                        (None, Some(cm)) => format!("{cm} "),
                                        (None, None) => String::new(),
                                    }
                                })
                                .unwrap_or_default();
                            let kind_kw = if u.prefix.end_cross.is_some()
                                || u.declaration.multiplicity.is_some()
                            {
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
                                UsageKind::Constraint | UsageKind::AssertConstraint => {
                                    "constraint "
                                }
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
                _ => {}
            },
            _ => {}
        }
    }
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
    (items, result_expr)
}
