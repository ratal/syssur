use crate::ast_util::{
    first_type_ref, format_expr, target_ref_display, target_ref_to_element_id, unwrap_paren_expr,
    usage_name,
};
use syssur_model::{DefinitionGraph, ElementId, FilterCmpOp, FilterExpr, Span, ViewDef, ViewKind};
use sysmlv2_syntax::ast::{
    BinaryOp, ClassificationOp, Expr, ExprKind, FeatureSpecialization, Literal, Member, MemberKind,
    UnaryOp, UsageKind,
};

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
                    let mut base_views = Vec::new();
                    if let Some((ty, _)) = first_type_ref(u) {
                        base_views.push(ty);
                    }
                    for spec in &u.declaration.specializations {
                        if let FeatureSpecialization::Subsets(targets)
                        | FeatureSpecialization::Redefines(targets) = spec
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
                    let kind = infer_view_kind(&cname, base_views.first());
                    let expose_patterns = extract_expose_patterns(u.body.as_deref());
                    let element_filters = extract_view_filters(u.body.as_deref());
                    let filter_exprs = extract_view_filter_exprs(u.body.as_deref());
                    let rendering = extract_view_rendering(u.body.as_deref());
                    let sub_children = extract_child_views(file, &child_id, u.body.as_deref(), graph);
                    graph.views.insert(
                        child_id.clone(),
                        ViewDef {
                            id: child_id.clone(),
                            name: cname,
                            kind,
                            base_views,
                            is_usage: true,
                            expose_patterns,
                            element_filters,
                            filter_exprs,
                            rendering,
                            child_views: sub_children,
                            include_relationships: Vec::new(),
                            span: mspan,
                        },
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
        ExprKind::MetadataAccess { target } => Some((target.to_display_string(), String::new(), prop)),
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
                    op: ClassificationOp::AtType | ClassificationOp::MetaAtType | ClassificationOp::Meta,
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


