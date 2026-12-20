use crate::ast_util::{
    extract_doc_from_members, first_type_ref, format_expr, target_ref_display,
    target_ref_to_element_id, unwrap_paren_expr, usage_name,
};
use sysmlv2_syntax::ast::{
    BinaryOp, ClassificationOp, Expr, ExprKind, FeatureSpecialization, Literal, Member, MemberKind,
    UnaryOp, Usage, UsageDetail, UsageKind,
};
use syssur_model::{
    DefinitionGraph, ElementId, FilterCmpOp, FilterExpr, RelationshipKind, Span, TraceLink,
    ViewDef, ViewKind,
};

pub(crate) fn extract_view_base_views(usage: &Usage) -> Vec<ElementId> {
    let mut base_views = Vec::new();
    if let Some((ty, _)) = first_type_ref(usage) {
        base_views.push(ty);
    }
    for spec in &usage.declaration.specializations {
        if let FeatureSpecialization::Subsets(targets) | FeatureSpecialization::Redefines(targets) =
            spec
        {
            for t in targets {
                if let Some(id) = target_ref_to_element_id(t) {
                    if !base_views.contains(&id) {
                        base_views.push(id);
                    }
                }
            }
        }
    }
    base_views
}

pub(crate) struct ViewDefInsert<'a> {
    pub file: &'a str,
    pub view_id: ElementId,
    pub name: String,
    pub is_usage: bool,
    pub base_views: Vec<ElementId>,
    pub body: Option<&'a [Member]>,
    pub span: Span,
}

pub(crate) fn insert_view_def(spec: ViewDefInsert<'_>, graph: &mut DefinitionGraph) {
    let ViewDefInsert {
        file,
        view_id,
        name,
        is_usage,
        base_views,
        body,
        span,
    } = spec;
    let kind = infer_view_kind(&name, base_views.first());
    let doc = extract_doc_from_members(body);
    let viewpoints = extract_view_viewpoints(file, &view_id, body, graph);
    let expose_patterns = extract_expose_patterns(body);
    let element_filters = extract_view_filters(body);
    let filter_expressions_raw = extract_view_filter_strings(body);
    let filter_exprs = extract_view_filter_exprs(body);
    let rendering = extract_view_rendering(body);
    let layout_data = extract_view_layout_data(body);
    let child_views = extract_child_views(file, &view_id, body, graph);
    if let Some(members) = body {
        crate::extract::extract_generic_body_members(file, &view_id, members, graph);
    }
    graph.views.insert(
        view_id.clone(),
        ViewDef {
            id: view_id,
            name,
            kind,
            base_views,
            is_usage,
            doc,
            viewpoints,
            expose_patterns,
            element_filters,
            filter_expressions_raw,
            filter_exprs,
            rendering,
            layout_data,
            child_views,
            include_relationships: Vec::new(),
            span,
        },
    );
}

pub(crate) fn extract_child_views(
    file: &str,
    owner_view: &ElementId,
    body: Option<&[Member]>,
    graph: &mut DefinitionGraph,
) -> Vec<ElementId> {
    let Some(members) = body else {
        return Vec::new();
    };
    let mut children = Vec::new();
    for m in members {
        if let MemberKind::Usage(u) = &m.kind {
            if u.kind == UsageKind::View {
                if let Some(cname) = usage_name(u) {
                    let child_id = owner_view.child(&cname);
                    let mspan = Span::new(file, m.span.start as usize, m.span.end as usize);
                    let base_views = extract_view_base_views(u);
                    insert_view_def(
                        ViewDefInsert {
                            file,
                            view_id: child_id.clone(),
                            name: cname,
                            is_usage: true,
                            base_views,
                            body: u.body.as_deref(),
                            span: mspan,
                        },
                        graph,
                    );
                    children.push(child_id);
                }
            }
        }
    }
    children
}

pub(crate) fn extract_expose_patterns(body: Option<&[Member]>) -> Vec<String> {
    let mut expose_patterns = Vec::new();
    if let Some(members) = body {
        for m in members {
            if let MemberKind::Expose(imp) = &m.kind {
                let mut pat = imp.target.to_display_string();
                if imp.is_recursive {
                    pat.push_str("::**");
                } else if imp.is_namespace {
                    pat.push_str("::*");
                }
                expose_patterns.push(pat);
            }
        }
    }
    expose_patterns
}

pub(crate) fn extract_chained_metadata_access(expr: &Expr) -> Option<(String, String, String)> {
    let ExprKind::ChainStep { target, member } = &expr.kind else {
        return None;
    };
    let prop = target_ref_display(member);
    let inner = unwrap_paren_expr(target);
    match &inner.kind {
        ExprKind::Classification {
            op:
                ClassificationOp::AtType
                | ClassificationOp::MetaAtType
                | ClassificationOp::Meta
                | ClassificationOp::As,
            operand: Some(obj),
            ty,
        } => {
            let target_str = match &unwrap_paren_expr(obj).kind {
                ExprKind::MetadataAccess { target } => target.to_display_string(),
                _ => format_expr(obj),
            };
            Some((target_str, target_ref_display(ty), prop))
        }
        ExprKind::MetadataAccess { target } => {
            Some((target.to_display_string(), String::new(), prop))
        }
        _ => None,
    }
}

pub(crate) fn extract_property_path(expr: &Expr) -> Option<(Option<String>, String)> {
    match &expr.kind {
        ExprKind::Ref(qn) => {
            let disp = qn.to_display_string();
            if let Some((meta, prop)) = disp.rsplit_once("::") {
                Some((Some(meta.to_string()), prop.to_string()))
            } else {
                Some((None, disp))
            }
        }
        ExprKind::ChainStep { target, member } => {
            let prop = target_ref_display(member);
            let meta = match &target.kind {
                ExprKind::Ref(qn) => Some(qn.to_display_string()),
                ExprKind::Classification {
                    op:
                        ClassificationOp::AtType | ClassificationOp::MetaAtType | ClassificationOp::Meta,
                    operand: None,
                    ty,
                } => Some(target_ref_display(ty)),
                _ => None,
            };
            Some((meta, prop))
        }
        _ => None,
    }
}

pub(crate) fn build_property_cmp(lhs: &Expr, op: FilterCmpOp, rhs: &Expr) -> FilterExpr {
    if let Some((target, metaclass, property)) = extract_chained_metadata_access(lhs) {
        FilterExpr::ChainedPropertyCheck {
            target,
            metaclass,
            property,
            op: Some(op),
            expected: Some(format_expr(rhs)),
        }
    } else if let Some((metaclass, property)) = extract_property_path(lhs) {
        FilterExpr::PropertyCheck {
            metaclass,
            property,
            op: Some(op),
            expected: Some(format_expr(rhs)),
        }
    } else {
        FilterExpr::Raw(format!("{} {:?}", format_expr(lhs), op))
    }
}

pub(crate) fn expr_to_filter_expr(expr: &Expr) -> FilterExpr {
    match &expr.kind {
        ExprKind::Literal(Literal::Bool(b)) => FilterExpr::BoolLiteral(*b),
        ExprKind::Unary {
            op: UnaryOp::Not,
            operand,
        } => FilterExpr::Not(Box::new(expr_to_filter_expr(operand))),
        ExprKind::Classification {
            op:
                ClassificationOp::AtType
                | ClassificationOp::MetaAtType
                | ClassificationOp::Meta
                | ClassificationOp::IsType
                | ClassificationOp::HasType,
            ty,
            ..
        } => FilterExpr::HasMetadata(target_ref_display(ty)),
        ExprKind::Binary { op, lhs, rhs } => match op {
            BinaryOp::CondAnd | BinaryOp::AndAmp => FilterExpr::And(
                Box::new(expr_to_filter_expr(lhs)),
                Box::new(expr_to_filter_expr(rhs)),
            ),
            BinaryOp::CondOr | BinaryOp::OrBar => FilterExpr::Or(
                Box::new(expr_to_filter_expr(lhs)),
                Box::new(expr_to_filter_expr(rhs)),
            ),
            BinaryOp::Eq | BinaryOp::Same => build_property_cmp(lhs, FilterCmpOp::Eq, rhs),
            BinaryOp::NotEq | BinaryOp::NotSame => build_property_cmp(lhs, FilterCmpOp::Ne, rhs),
            BinaryOp::Lt => build_property_cmp(lhs, FilterCmpOp::Lt, rhs),
            BinaryOp::LtEq => build_property_cmp(lhs, FilterCmpOp::Le, rhs),
            BinaryOp::Gt => build_property_cmp(lhs, FilterCmpOp::Gt, rhs),
            BinaryOp::GtEq => build_property_cmp(lhs, FilterCmpOp::Ge, rhs),
            _ => FilterExpr::Raw(format_expr(expr)),
        },
        ExprKind::Ref(_) | ExprKind::ChainStep { .. } => {
            if let Some((target, metaclass, property)) = extract_chained_metadata_access(expr) {
                FilterExpr::ChainedPropertyCheck {
                    target,
                    metaclass,
                    property,
                    op: None,
                    expected: None,
                }
            } else if let Some((metaclass, property)) = extract_property_path(expr) {
                FilterExpr::PropertyCheck {
                    metaclass,
                    property,
                    op: None,
                    expected: None,
                }
            } else {
                FilterExpr::Raw(format_expr(expr))
            }
        }
        _ => FilterExpr::Raw(format_expr(expr)),
    }
}

pub(crate) fn extract_view_filter_exprs(body: Option<&[Member]>) -> Vec<FilterExpr> {
    let mut exprs = Vec::new();
    if let Some(members) = body {
        for m in members {
            if let MemberKind::Filter(expr) = &m.kind {
                exprs.push(expr_to_filter_expr(expr));
            }
        }
    }
    exprs
}

pub(crate) fn extract_view_rendering(body: Option<&[Member]>) -> Option<String> {
    let members = body?;
    for m in members {
        if let MemberKind::Render(u) = &m.kind {
            if let Some((type_id, _)) = first_type_ref(u) {
                return Some(type_id.0);
            }
            for spec in &u.declaration.specializations {
                match spec {
                    FeatureSpecialization::Subsets(t) | FeatureSpecialization::Redefines(t) => {
                        if let Some(id) = t.first().and_then(target_ref_to_element_id) {
                            return Some(id.0);
                        }
                    }
                    FeatureSpecialization::References(t) => {
                        if let Some(id) = target_ref_to_element_id(t) {
                            return Some(id.0);
                        }
                    }
                    _ => {}
                }
            }
            if let Some(name) = usage_name(u) {
                return Some(name);
            }
        }
    }
    None
}

pub(crate) fn extract_view_layout_data(body: Option<&[Member]>) -> Option<String> {
    let members = body?;
    for m in members {
        if let MemberKind::Usage(u) = &m.kind {
            if u.kind != UsageKind::Metadata {
                continue;
            }
            let metaclass = first_type_ref(u)
                .map(|(id, _)| id.0)
                .or_else(|| usage_name(u))
                .unwrap_or_default();
            let short = metaclass.rsplit("::").next().unwrap_or(&metaclass);
            if !short.eq_ignore_ascii_case("DiagramLayout") {
                continue;
            }
            if let Some(sub) = &u.body {
                for sm in sub {
                    if let MemberKind::Usage(su) = &sm.kind {
                        if usage_name(su).as_deref() == Some("data") {
                            if let Some(val) = &su.value {
                                match &val.expr.kind {
                                    ExprKind::Literal(Literal::String(raw)) => {
                                        return Some(unescape_sysml_string(raw));
                                    }
                                    _ => {
                                        let formatted = format_expr(&val.expr);
                                        let stripped = formatted
                                            .trim()
                                            .strip_prefix('"')
                                            .and_then(|s| s.strip_suffix('"'))
                                            .unwrap_or(formatted.trim());
                                        return Some(unescape_sysml_string(stripped));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

fn unescape_sysml_string(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub(crate) fn extract_view_filter_strings(body: Option<&[Member]>) -> Vec<String> {
    let mut filters = Vec::new();
    if let Some(members) = body {
        for m in members {
            if let MemberKind::Filter(expr) = &m.kind {
                filters.push(format_expr(expr));
            }
        }
    }
    filters
}

pub(crate) fn extract_view_viewpoints(
    file: &str,
    owner_view: &ElementId,
    body: Option<&[Member]>,
    graph: &mut DefinitionGraph,
) -> Vec<String> {
    let mut viewpoints = Vec::new();
    let Some(members) = body else {
        return viewpoints;
    };
    for m in members {
        let MemberKind::Usage(u) = &m.kind else {
            continue;
        };
        if u.kind == UsageKind::Satisfy {
            let vp_id = u
                .declaration
                .specializations
                .iter()
                .find_map(|spec| match spec {
                    FeatureSpecialization::References(t) => target_ref_to_element_id(t),
                    FeatureSpecialization::Subsets(targets) => {
                        targets.first().and_then(target_ref_to_element_id)
                    }
                    FeatureSpecialization::TypedBy(refs) => refs
                        .first()
                        .and_then(|tr| target_ref_to_element_id(&tr.target)),
                    _ => None,
                })
                .or_else(|| usage_name(u).map(ElementId::new));
            if let Some(vp_id) = vp_id {
                let disp = vp_id.0.clone();
                if !viewpoints.contains(&disp) {
                    viewpoints.push(disp);
                }
                let (is_asserted, is_negated, target) = match &u.detail {
                    UsageDetail::Satisfy {
                        asserted,
                        negated,
                        by,
                    } => (
                        *asserted,
                        *negated,
                        by.as_ref()
                            .map(target_ref_display)
                            .unwrap_or_else(|| owner_view.0.clone()),
                    ),
                    _ => (false, false, owner_view.0.clone()),
                };
                graph.trace_links.push(TraceLink {
                    kind: RelationshipKind::Satisfy,
                    requirement: vp_id,
                    target,
                    is_asserted,
                    is_negated,
                    span: Span::new(file, m.span.start as usize, m.span.end as usize),
                });
            }
        } else if u.kind == UsageKind::Viewpoint {
            let typed = first_type_ref(u).map(|(id, _)| id);
            let name = usage_name(u);
            let disp = match (&name, &typed) {
                (Some(n), Some(t)) => format!("{n} : {}", t.0),
                (Some(n), None) => n.clone(),
                (None, Some(t)) => format!(": {}", t.0),
                (None, None) => continue,
            };
            if !viewpoints.contains(&disp) {
                viewpoints.push(disp);
            }
            if let Some(vp_id) = typed.or_else(|| name.map(ElementId::new)) {
                graph.trace_links.push(TraceLink {
                    kind: RelationshipKind::Satisfy,
                    requirement: vp_id,
                    target: owner_view.0.clone(),
                    is_asserted: false,
                    is_negated: false,
                    span: Span::new(file, m.span.start as usize, m.span.end as usize),
                });
            }
        }
    }
    viewpoints
}

pub(crate) fn extract_view_filters(body: Option<&[Member]>) -> Vec<String> {
    fn collect_expr(expr: &Expr, out: &mut Vec<String>) {
        match &expr.kind {
            ExprKind::Literal(Literal::Bool(false)) => out.push("false".to_string()),
            ExprKind::Classification {
                op:
                    ClassificationOp::AtType
                    | ClassificationOp::MetaAtType
                    | ClassificationOp::Meta
                    | ClassificationOp::IsType
                    | ClassificationOp::HasType,
                ty,
                ..
            } => out.push(target_ref_display(ty)),
            ExprKind::Binary {
                op: BinaryOp::CondOr | BinaryOp::OrBar | BinaryOp::CondAnd | BinaryOp::AndAmp,
                lhs,
                rhs,
            } => {
                collect_expr(lhs, out);
                collect_expr(rhs, out);
            }
            _ => {}
        }
    }

    let mut filters = Vec::new();
    if let Some(members) = body {
        for m in members {
            if let MemberKind::Filter(expr) = &m.kind {
                collect_expr(expr, &mut filters);
            }
        }
    }
    filters
}

pub(crate) fn infer_standard_view_kind(type_ref: &ElementId) -> Option<ViewKind> {
    let s = type_ref.short_name();
    if s.eq_ignore_ascii_case("StateTransitionView")
        || s.eq_ignore_ascii_case("stv")
        || s.contains("StateTransition")
    {
        Some(ViewKind::StateTransition)
    } else if s.eq_ignore_ascii_case("ActionFlowView")
        || s.eq_ignore_ascii_case("afv")
        || s.contains("ActionFlow")
    {
        Some(ViewKind::ActionFlow)
    } else if s.eq_ignore_ascii_case("SequenceView")
        || s.eq_ignore_ascii_case("sv")
        || s.contains("Sequence")
    {
        Some(ViewKind::Sequence)
    } else if s.eq_ignore_ascii_case("InterconnectionView")
        || s.eq_ignore_ascii_case("iv")
        || s.contains("Interconnection")
        || s.contains("Nested")
    {
        Some(ViewKind::Interconnection)
    } else if s.eq_ignore_ascii_case("GeometryView")
        || s.eq_ignore_ascii_case("gev")
        || s.contains("Geometry")
        || s.contains("Spatial")
    {
        Some(ViewKind::Geometry)
    } else if s.eq_ignore_ascii_case("GridView")
        || s.eq_ignore_ascii_case("grv")
        || s.contains("Grid")
        || s.contains("Table")
        || s.contains("Tabular")
        || s.contains("Matrix")
    {
        Some(ViewKind::Grid)
    } else if s.eq_ignore_ascii_case("BrowserView")
        || s.eq_ignore_ascii_case("bv")
        || s.contains("Browser")
    {
        Some(ViewKind::Browser)
    } else if s.eq_ignore_ascii_case("GeneralView")
        || s.eq_ignore_ascii_case("gv")
        || s.contains("General")
    {
        Some(ViewKind::General)
    } else {
        None
    }
}

pub(crate) fn infer_view_kind(name: &str, type_ref: Option<&ElementId>) -> ViewKind {
    if let Some(tr) = type_ref {
        if let Some(kind) = infer_standard_view_kind(tr) {
            return kind;
        }
    }
    let lower = name.to_ascii_lowercase();
    if lower.contains("state") || lower.contains("transition") {
        ViewKind::StateTransition
    } else if lower.contains("action") || lower.contains("flow") || lower.contains("behavior") {
        ViewKind::ActionFlow
    } else if lower.contains("sequence") {
        ViewKind::Sequence
    } else if lower.contains("interconnection")
        || lower.contains("interface")
        || lower.contains("nested")
    {
        ViewKind::Interconnection
    } else if lower.contains("geometry") || lower.contains("spatial") {
        ViewKind::Geometry
    } else if lower.contains("grid") || lower.contains("matrix") {
        ViewKind::Grid
    } else if lower.contains("browser") {
        ViewKind::Browser
    } else {
        ViewKind::General
    }
}
