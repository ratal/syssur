use super::*;

pub(super) fn extract_comment(ctx: &mut MemberContext<'_>, kind: &MemberKind, span: Span) {
    let MemberKind::Comment(c) = kind else {
        return;
    };
    let MemberContext { scope, graph, .. } = ctx;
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

pub(super) fn extract_alias(ctx: &mut MemberContext<'_>, kind: &MemberKind, span: Span) {
    let MemberKind::Alias(a) = kind else {
        return;
    };
    let MemberContext { scope, graph, .. } = ctx;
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

pub(super) fn extract_filter(ctx: &mut MemberContext<'_>, kind: &MemberKind, span: Span) {
    let MemberKind::Filter(expr) = kind else {
        return;
    };
    let MemberContext { scope, graph, .. } = ctx;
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

pub(super) fn extract_textual_rep(ctx: &mut MemberContext<'_>, kind: &MemberKind, span: Span) {
    let MemberKind::TextualRep(rep) = kind else {
        return;
    };
    let MemberContext { scope, graph, .. } = ctx;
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
