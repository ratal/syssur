use crate::extract::metadata::first_custom_keyword;
use sysmlv2_syntax::ast::{
    BinaryOp, ClassificationOp, DefKind, Definition, Expr, ExprKind, FeatureDirection,
    FeatureSpecialization, Literal, Member, MemberKind, Multiplicity, PayloadPart, PortionKind,
    TargetRef, UnaryOp, Usage, UsageDetail, UsageKind, Visibility,
};
use sysmlv2_syntax::diag::Severity;
use syssur_model::{
    DiagnosticSeverity, ElementId, ElementModifiers, FeatureOrigin, PortDirection, SysmlElementKind,
};

pub(crate) fn map_severity(sev: Severity) -> DiagnosticSeverity {
    match sev {
        Severity::Error => DiagnosticSeverity::Error,
        Severity::Warning => DiagnosticSeverity::Warning,
    }
}

pub(crate) fn map_visibility(vis: Option<Visibility>) -> Option<String> {
    vis.map(|v| match v {
        Visibility::Public => "public".to_string(),
        Visibility::Private => "private".to_string(),
        Visibility::Protected => "protected".to_string(),
    })
}

pub(crate) fn def_modifiers(vis: Option<Visibility>, def: &Definition) -> ElementModifiers {
    ElementModifiers {
        visibility: map_visibility(vis),
        direction: None,
        is_abstract: def.prefix.is_abstract,
        is_variation: def.prefix.is_variation,
        is_variant: false,
        is_individual: def.prefix.is_individual || def.kind == DefKind::Individual,
        is_ref: false,
        is_derived: false,
        is_constant: false,
        is_parallel: def.is_parallel,
        is_negated: false,
        value_expr: None,
    }
}

pub(crate) fn usage_modifiers(vis: Option<Visibility>, usage: &Usage) -> ElementModifiers {
    ElementModifiers {
        visibility: map_visibility(vis),
        direction: usage.prefix.direction.map(map_direction),
        is_abstract: usage.prefix.is_abstract,
        is_variation: usage.prefix.is_variation,
        is_variant: usage.prefix.is_variant,
        is_individual: usage.prefix.is_individual,
        is_ref: usage.prefix.is_ref,
        is_derived: usage.prefix.is_derived,
        is_constant: usage.prefix.is_constant,
        is_parallel: usage.is_parallel,
        is_negated: matches!(usage.detail, UsageDetail::Assert { negated: true }),
        value_expr: usage.value.as_ref().map(|v| format_expr(&v.expr)),
    }
}

pub(crate) fn map_def_kind(kind: DefKind) -> Option<SysmlElementKind> {
    Some(match kind {
        DefKind::Attribute => SysmlElementKind::Attribute,
        DefKind::Enum => SysmlElementKind::Enum,
        DefKind::Item => SysmlElementKind::Item,
        DefKind::Occurrence | DefKind::Individual => SysmlElementKind::Occurrence,
        DefKind::Connection => SysmlElementKind::Connection,
        DefKind::Interface => SysmlElementKind::Interface,
        DefKind::Allocation => SysmlElementKind::Allocation,
        DefKind::Flow => SysmlElementKind::Flow,
        DefKind::Calc => SysmlElementKind::Calc,
        DefKind::Constraint => SysmlElementKind::Constraint,
        DefKind::Concern => SysmlElementKind::Concern,
        DefKind::Case => SysmlElementKind::Case,
        DefKind::Analysis => SysmlElementKind::AnalysisCase,
        DefKind::Verification => SysmlElementKind::VerificationCase,
        DefKind::UseCase => SysmlElementKind::UseCase,
        DefKind::Viewpoint => SysmlElementKind::Viewpoint,
        DefKind::Rendering => SysmlElementKind::Rendering,
        DefKind::Metadata | DefKind::Metaclass => SysmlElementKind::Metadata,
        // KerML 1.1 native type kinds
        DefKind::Type | DefKind::Classifier | DefKind::Class | DefKind::Struct => {
            SysmlElementKind::Item
        }
        DefKind::DataType => SysmlElementKind::Attribute,
        DefKind::Assoc | DefKind::AssocStruct => SysmlElementKind::Connection,
        DefKind::Behavior | DefKind::Interaction => SysmlElementKind::Occurrence,
        DefKind::Function => SysmlElementKind::Calc,
        DefKind::Predicate => SysmlElementKind::Constraint,
        _ => return None,
    })
}

pub(crate) fn map_usage_kind(
    kind: UsageKind,
    portion: Option<PortionKind>,
    is_individual: bool,
) -> Option<SysmlElementKind> {
    if let Some(p) = portion {
        return Some(match p {
            PortionKind::Timeslice => SysmlElementKind::Timeslice,
            PortionKind::Snapshot => SysmlElementKind::Snapshot,
        });
    }
    Some(match kind {
        UsageKind::Attribute => SysmlElementKind::Attribute,
        UsageKind::Enum => SysmlElementKind::Enum,
        UsageKind::Item => SysmlElementKind::Item,
        UsageKind::Occurrence => SysmlElementKind::Occurrence,
        UsageKind::Default if is_individual => SysmlElementKind::Occurrence,
        UsageKind::Connection => SysmlElementKind::Connection,
        UsageKind::Interface => SysmlElementKind::Interface,
        UsageKind::Allocation => SysmlElementKind::Allocation,
        UsageKind::Flow | UsageKind::SuccessionFlow => SysmlElementKind::Flow,
        UsageKind::Calc => SysmlElementKind::Calc,
        UsageKind::Constraint => SysmlElementKind::Constraint,
        UsageKind::Concern => SysmlElementKind::Concern,
        UsageKind::Case => SysmlElementKind::Case,
        UsageKind::Analysis => SysmlElementKind::AnalysisCase,
        UsageKind::Verification => SysmlElementKind::VerificationCase,
        UsageKind::UseCase => SysmlElementKind::UseCase,
        UsageKind::Viewpoint => SysmlElementKind::Viewpoint,
        UsageKind::Rendering => SysmlElementKind::Rendering,
        UsageKind::Metadata => SysmlElementKind::Metadata,
        UsageKind::Perform => SysmlElementKind::PerformAction,
        UsageKind::Accept => SysmlElementKind::AcceptAction,
        UsageKind::Send => SysmlElementKind::SendAction,
        UsageKind::Assign => SysmlElementKind::AssignAction,
        UsageKind::Terminate => SysmlElementKind::TerminateAction,
        UsageKind::IfNode => SysmlElementKind::IfAction,
        UsageKind::WhileLoop | UsageKind::ForLoop => SysmlElementKind::LoopAction,
        UsageKind::Exhibit => SysmlElementKind::ExhibitState,
        UsageKind::Include => SysmlElementKind::IncludeUseCase,
        UsageKind::AssertConstraint => SysmlElementKind::AssertConstraint,
        UsageKind::Event => SysmlElementKind::EventOccurrence,
        UsageKind::Ref | UsageKind::Default | UsageKind::Feature => SysmlElementKind::RefUsage,
        // KerML 1.1 native feature kinds
        UsageKind::Step => SysmlElementKind::PerformAction,
        UsageKind::Expr => SysmlElementKind::Calc,
        UsageKind::BoolExpr | UsageKind::Invariant => SysmlElementKind::Constraint,
        UsageKind::Connector => SysmlElementKind::Connection,
        _ => return None,
    })
}

pub(crate) fn extract_usage_ref_target(usage: &Usage) -> Option<ElementId> {
    for spec in &usage.declaration.specializations {
        match spec {
            FeatureSpecialization::References(t) => {
                if let Some(id) = target_ref_to_element_id(t) {
                    return Some(id);
                }
            }
            FeatureSpecialization::Subsets(ts) | FeatureSpecialization::Redefines(ts) => {
                if let Some(id) = ts.first().and_then(target_ref_to_element_id) {
                    return Some(id);
                }
            }
            _ => {}
        }
    }
    None
}

pub(crate) fn format_owned_part_feature(u: &Usage) -> Option<String> {
    let prefix = if u.prefix.is_variant { "variant " } else { "" };
    if let UsageDetail::Assert { negated } = &u.detail {
        let neg = if *negated { "not " } else { "" };
        let body_expr = u.body.as_deref().and_then(|ms| {
            ms.iter().find_map(|m| match &m.kind {
                MemberKind::Result(e) => Some(format_expr(e)),
                _ => None,
            })
        });
        let target = usage_name(u)
            .or_else(|| first_type_ref(u).map(|(t, _)| t.short_name().to_string()))
            .or_else(|| extract_usage_ref_target(u).map(|t| t.short_name().to_string()))
            .or(body_expr)?;
        return Some(format!("{prefix}assert {neg}constraint {target}"));
    }
    let kw = if let Some(p) = u.prefix.portion {
        match p {
            PortionKind::Timeslice => "timeslice ",
            PortionKind::Snapshot => "snapshot ",
        }
    } else {
        match u.kind {
            UsageKind::Ref => "ref ",
            UsageKind::Item => "item ",
            UsageKind::Occurrence => "occurrence ",
            UsageKind::Event => "event ",
            UsageKind::Exhibit => "exhibit state ",
            UsageKind::State => "state ",
            UsageKind::Perform => "perform ",
            UsageKind::Action => "action ",
            UsageKind::Calc => "calc ",
            UsageKind::Constraint => "constraint ",
            UsageKind::AssertConstraint => "assert constraint ",
            UsageKind::Extended => {
                return first_custom_keyword(&u.prefix.metadata).and_then(|ck| {
                    let name = usage_name(u)?;
                    let ty = first_type_ref(u)
                        .map(|(t, _)| format!(" : {}", t.short_name()))
                        .unwrap_or_default();
                    Some(format!("#{ck} {name}{ty}"))
                });
            }
            UsageKind::Default => "",
            _ => return None,
        }
    };
    let name = usage_name(u)
        .or_else(|| first_type_ref(u).map(|(t, _)| t.short_name().to_string()))
        .or_else(|| extract_usage_ref_target(u).map(|t| t.short_name().to_string()))?;
    let ty = if usage_name(u).is_some() {
        first_type_ref(u)
            .map(|(t, _)| format!(" : {}", t.short_name()))
            .unwrap_or_default()
    } else {
        String::new()
    };
    let val = u
        .value
        .as_ref()
        .map(|v| format!(" = {}", format_expr(&v.expr)))
        .unwrap_or_default();
    Some(format!("{prefix}{kw}{name}{ty}{val}"))
}

pub(crate) fn format_multiplicity_bare(mult: &Multiplicity) -> String {
    if let Some(ref lo) = mult.lower {
        format!("{}..{}", format_expr(lo), format_expr(&mult.upper))
    } else {
        format_expr(&mult.upper)
    }
}

pub(crate) fn format_multiplicity(mult: &Multiplicity) -> String {
    format!("[{}]", format_multiplicity_bare(mult))
}

pub(crate) fn format_param_usage(u: &Usage) -> Option<String> {
    let dir = u
        .prefix
        .direction
        .map(|d| match map_direction(d) {
            PortDirection::In => "in ",
            PortDirection::Out => "out ",
            PortDirection::InOut => "inout ",
        })
        .unwrap_or("");
    let name = usage_name(u)?;
    let ty = first_type_ref(u)
        .map(|(t, _)| format!(" : {}", t.short_name()))
        .unwrap_or_default();
    let mult = u
        .declaration
        .multiplicity
        .as_deref()
        .map(format_multiplicity)
        .unwrap_or_default();
    let val = u
        .value
        .as_ref()
        .map(|v| format!(" = {}", format_expr(&v.expr)))
        .unwrap_or_default();
    Some(format!("{dir}{name}{ty}{mult}{val}"))
}

pub(crate) fn format_inline_doc(doc: &str) -> String {
    let normalized = doc.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.chars().count() > 56 {
        let mut s: String = normalized.chars().take(53).collect();
        s.push('…');
        s
    } else {
        normalized
    }
}

pub(crate) fn format_req_constraint_line(prefix: &str, u: &Usage) -> String {
    let mult = u
        .declaration
        .multiplicity
        .as_deref()
        .map(|m| format!(" {}", format_multiplicity(m)))
        .unwrap_or_default();
    if let Some(expr_str) = u.body.as_deref().and_then(|ms| {
        ms.iter().find_map(|m| match &m.kind {
            MemberKind::Result(e) => Some(format_expr(e)),
            _ => None,
        })
    }) {
        if let Some(n) = usage_name(u) {
            return format!("{prefix} {n}{mult} {{ {expr_str} }}");
        }
        return format!("{prefix}{mult} {{ {expr_str} }}");
    }
    if let Some(doc_str) = extract_doc_from_members(u.body.as_deref())
        .map(|d| format_inline_doc(&d))
        .filter(|s| !s.is_empty())
    {
        if let Some(n) = usage_name(u) {
            return format!("{prefix} {n}{mult}: {doc_str}");
        }
        return format!("{prefix}{mult}: {doc_str}");
    }
    if let Some(n) = usage_name(u) {
        let spec = first_type_ref(u)
            .map(|(t, _)| format!(" : {}", t.short_name()))
            .or_else(|| {
                u.declaration.specializations.iter().find_map(|s| match s {
                    FeatureSpecialization::Redefines(ts) => ts
                        .first()
                        .and_then(target_ref_to_element_id)
                        .map(|t| format!(" :>> {}", t.short_name())),
                    FeatureSpecialization::Subsets(ts) => ts
                        .first()
                        .and_then(target_ref_to_element_id)
                        .map(|t| format!(" :> {}", t.short_name())),
                    FeatureSpecialization::References(t) => {
                        target_ref_to_element_id(t).map(|t| format!(" ::> {}", t.short_name()))
                    }
                    _ => None,
                })
            })
            .unwrap_or_default();
        return format!("{prefix} {n}{spec}{mult}");
    }
    first_type_ref(u)
        .map(|(t, _)| t)
        .or_else(|| extract_usage_ref_target(u))
        .map(|t| format!("{prefix} {}{mult}", t.short_name()))
        .unwrap_or_else(|| format!("{prefix} constraint{mult}"))
}

pub(crate) fn extract_doc_from_members(body: Option<&[Member]>) -> Option<String> {
    body.and_then(|members| {
        members
            .iter()
            .find_map(|m| match &m.kind {
                MemberKind::Doc(d) => {
                    let t = d.body.trim();
                    (!t.is_empty()).then(|| t.to_string())
                }
                _ => None,
            })
            .or_else(|| {
                members.iter().find_map(|m| match &m.kind {
                    MemberKind::Objective(obj) => extract_doc_from_members(obj.body.as_deref()),
                    _ => None,
                })
            })
    })
}

pub(crate) fn unwrap_paren_expr(mut expr: &Expr) -> &Expr {
    while let ExprKind::Sequence(items) = &expr.kind {
        if items.len() == 1 {
            expr = &items[0];
        } else {
            break;
        }
    }
    expr
}

pub(crate) fn extract_usage_specializes(usage: &Usage) -> Vec<ElementId> {
    let mut specs = Vec::new();
    for spec in &usage.declaration.specializations {
        match spec {
            FeatureSpecialization::Subsets(t) | FeatureSpecialization::Redefines(t) => {
                for item in t {
                    if let Some(id) = target_ref_to_element_id(item) {
                        specs.push(id);
                    }
                }
            }
            FeatureSpecialization::References(t) => {
                if let Some(id) = target_ref_to_element_id(t) {
                    specs.push(id);
                }
            }
            _ => {}
        }
    }
    specs
}

pub(crate) fn format_payload_part(payload: &PayloadPart) -> Option<String> {
    for spec in &payload.specializations {
        if let FeatureSpecialization::TypedBy(refs) = spec {
            if let Some(id) = refs
                .first()
                .and_then(|r| target_ref_to_element_id(&r.target))
            {
                return Some(id.short_name().to_string());
            }
        }
    }
    payload
        .id
        .name
        .as_ref()
        .or(payload.id.short_name.as_ref())
        .map(|n| n.value.clone())
}

pub(crate) fn format_expr(expr: &Expr) -> String {
    match &expr.kind {
        ExprKind::Literal(lit) => match lit {
            Literal::Bool(b) => b.to_string(),
            Literal::String(s) => format!("\"{s}\""),
            Literal::Integer(n) | Literal::Real(n) => n.clone(),
            Literal::Infinity => "*".to_string(),
        },
        ExprKind::Null => "null".to_string(),
        ExprKind::Ref(qn) => qn.to_display_string(),
        ExprKind::Unary { op, operand } => {
            let prefix = match op {
                UnaryOp::Plus => "+",
                UnaryOp::Minus => "-",
                UnaryOp::Tilde => "~",
                UnaryOp::Not => "not ",
            };
            format!("{prefix}{}", format_expr(operand))
        }
        ExprKind::Binary { op, lhs, rhs } => {
            let sym = match op {
                BinaryOp::NullCoalescing => "??",
                BinaryOp::Implies => "implies",
                BinaryOp::OrBar => "|",
                BinaryOp::CondOr => "or",
                BinaryOp::Xor => "xor",
                BinaryOp::AndAmp => "&",
                BinaryOp::CondAnd => "and",
                BinaryOp::Eq => "==",
                BinaryOp::NotEq => "!=",
                BinaryOp::Same => "===",
                BinaryOp::NotSame => "!==",
                BinaryOp::Lt => "<",
                BinaryOp::Gt => ">",
                BinaryOp::LtEq => "<=",
                BinaryOp::GtEq => ">=",
                BinaryOp::Range => "..",
                BinaryOp::Add => "+",
                BinaryOp::Sub => "-",
                BinaryOp::Mul => "*",
                BinaryOp::Div => "/",
                BinaryOp::Rem => "%",
                BinaryOp::Pow => "**",
                BinaryOp::Caret => "^",
            };
            format!("{} {sym} {}", format_expr(lhs), format_expr(rhs))
        }
        ExprKind::ChainStep { target, member } => {
            format!("{}.{}", format_expr(target), target_ref_display(member))
        }
        ExprKind::Bracket { target, arg } => {
            format!("{} [{}]", format_expr(target), format_expr(arg))
        }
        ExprKind::Conditional {
            cond,
            then_branch,
            else_branch,
        } => format!(
            "if {} ? {} else {}",
            format_expr(cond),
            format_expr(then_branch),
            format_expr(else_branch)
        ),
        ExprKind::Classification { op, operand, ty } => {
            let kw = match op {
                ClassificationOp::AtType => "@",
                ClassificationOp::MetaAtType => "@@",
                ClassificationOp::IsType => "istype ",
                ClassificationOp::HasType => "hastype ",
                ClassificationOp::As => "as ",
                ClassificationOp::Meta => "meta ",
            };
            match operand {
                Some(lhs) => format!("{} {kw}{}", format_expr(lhs), target_ref_display(ty)),
                None => format!("{kw}{}", target_ref_display(ty)),
            }
        }
        ExprKind::Constructor { ty, args } => {
            let rendered_args = args
                .iter()
                .map(|a| match &a.name {
                    Some(n) => format!("{} = {}", n.to_display_string(), format_expr(&a.value)),
                    None => format_expr(&a.value),
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!("new {}({rendered_args})", target_ref_display(ty))
        }
        ExprKind::Invocation { ty, args } => {
            let rendered_args = args
                .iter()
                .map(|a| match &a.name {
                    Some(n) => format!("{} = {}", n.to_display_string(), format_expr(&a.value)),
                    None => format_expr(&a.value),
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!("{}({rendered_args})", target_ref_display(ty))
        }
        ExprKind::Sequence(items) => {
            let rendered = items.iter().map(format_expr).collect::<Vec<_>>().join(", ");
            format!("({rendered})")
        }
        ExprKind::Index { target, index } => {
            format!("{}#({})", format_expr(target), format_expr(index))
        }
        _ => "<expr>".to_string(),
    }
}

pub(crate) fn end_target_display(u: &Usage) -> Option<String> {
    for spec in &u.declaration.specializations {
        match spec {
            FeatureSpecialization::References(t) => {
                return Some(target_ref_display(t));
            }
            FeatureSpecialization::Subsets(targets) | FeatureSpecialization::Redefines(targets) => {
                if let Some(first) = targets.first() {
                    return Some(target_ref_display(first));
                }
            }
            FeatureSpecialization::TypedBy(refs) => {
                if let Some(first) = refs.first() {
                    return Some(target_ref_display(&first.target));
                }
            }
            _ => {}
        }
    }
    usage_name(u)
}

pub(crate) fn detect_feature_origin(usage: &Usage) -> FeatureOrigin {
    for spec in &usage.declaration.specializations {
        match spec {
            FeatureSpecialization::Redefines(targets) => {
                if let Some(id) = targets.first().and_then(target_ref_to_element_id) {
                    return FeatureOrigin::Redefined(id);
                }
            }
            FeatureSpecialization::Subsets(targets) => {
                if let Some(id) = targets.first().and_then(target_ref_to_element_id) {
                    return FeatureOrigin::Subsetted(id);
                }
            }
            _ => {}
        }
    }
    FeatureOrigin::Owned
}

pub(crate) fn first_type_ref(usage: &Usage) -> Option<(ElementId, bool)> {
    for spec in &usage.declaration.specializations {
        if let FeatureSpecialization::TypedBy(refs) = spec {
            if let Some(tr) = refs.first() {
                if let Some(id) = target_ref_to_element_id(&tr.target) {
                    return Some((id, tr.is_conjugated));
                }
            }
        }
    }
    None
}

pub(crate) fn usage_name(usage: &Usage) -> Option<String> {
    usage
        .declaration
        .id
        .name
        .as_ref()
        .or(usage.declaration.id.short_name.as_ref())
        .map(|n| n.value.clone())
}

pub(crate) fn target_ref_to_element_id(target: &TargetRef) -> Option<ElementId> {
    if target.is_unspelled() {
        return None;
    }
    Some(ElementId::new(target_ref_display(target)))
}

pub(crate) fn target_ref_display(target: &TargetRef) -> String {
    match target {
        TargetRef::Name(qn) => qn.to_display_string(),
        TargetRef::Chain(links) => links
            .iter()
            .map(|qn| qn.to_display_string())
            .collect::<Vec<_>>()
            .join("."),
    }
}

pub(crate) fn extract_multiplicity_count(mult: &Multiplicity) -> Option<u32> {
    if let ExprKind::Literal(Literal::Integer(raw)) = &mult.upper.kind {
        return raw.parse::<u32>().ok();
    }
    None
}

pub(crate) fn map_direction(dir: FeatureDirection) -> PortDirection {
    match dir {
        FeatureDirection::In => PortDirection::In,
        FeatureDirection::Out => PortDirection::Out,
        FeatureDirection::InOut => PortDirection::InOut,
    }
}
