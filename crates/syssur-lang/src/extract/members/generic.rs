use super::*;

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
