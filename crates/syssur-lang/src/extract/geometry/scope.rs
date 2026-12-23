use super::*;

#[derive(Default)]
pub(crate) struct SpatialScope {
    pub(crate) frame_units: BTreeMap<String, String>,
    pub(crate) default_unit: String,
    /// Unitless scalar constants in the enclosing scope (e.g. `frontWheelXShift = 1670`).
    pub(crate) scalars: BTreeMap<String, f64>,
    /// Length-dimensioned scalar constants in micrometers (e.g. `rearCylinderSpacing = 90 [mm]`).
    pub(crate) scalar_lengths_um: BTreeMap<String, i64>,
    /// 3D vector constants in the enclosing scope (e.g. `plusXAxis = (1, 0, 0)`).
    pub(crate) vectors: BTreeMap<String, [f64; 3]>,
    /// Previously extracted sibling geometries by short name (for expressions like `rawEngineBlock.shape.width`).
    pub(crate) sibling_geoms: BTreeMap<String, GeometryItem>,
}

fn infer_unit_from_members(body: &[Member]) -> Option<String> {
    for m in body {
        let MemberKind::Usage(u) = &m.kind else {
            continue;
        };
        if let Some(val) = &u.value {
            if let Some(unit) = first_length_unit_in_expr(&val.expr) {
                return Some(unit);
            }
        }
        if let Some(sub) = &u.body {
            if let Some(unit) = infer_unit_from_members(sub) {
                return Some(unit);
            }
        }
    }
    None
}

fn first_length_unit_in_expr(expr: &Expr) -> Option<String> {
    match &expr.kind {
        ExprKind::Bracket { arg, target } => {
            let raw = format_expr(arg);
            let short = raw.rsplit("::").next().unwrap_or(&raw).trim();
            if length_unit_factor_um(short).is_some() {
                return Some(short.to_string());
            }
            first_length_unit_in_expr(target)
        }
        ExprKind::Binary { lhs, rhs, .. } => {
            first_length_unit_in_expr(lhs).or_else(|| first_length_unit_in_expr(rhs))
        }
        ExprKind::Unary { operand, .. } => first_length_unit_in_expr(operand),
        ExprKind::Constructor { args, .. } | ExprKind::Invocation { args, .. } => args
            .iter()
            .find_map(|a| first_length_unit_in_expr(&a.value)),
        ExprKind::Sequence(items) => items.iter().find_map(first_length_unit_in_expr),
        _ => None,
    }
}

impl SpatialScope {
    pub(crate) fn from_members(body: &[Member], inherited_unit: Option<&str>) -> Self {
        let mut scope = Self {
            default_unit: inherited_unit.unwrap_or("m").to_string(),
            ..Self::default()
        };
        let mut explicit_mrefs = false;

        for m in body {
            let MemberKind::Usage(u) = &m.kind else {
                continue;
            };
            if !matches!(u.kind, UsageKind::Attribute | UsageKind::Default) {
                continue;
            }
            let attr_name = usage_name(u).or_else(|| match detect_feature_origin(u) {
                FeatureOrigin::Redefined(t) | FeatureOrigin::Subsetted(t) => {
                    Some(t.short_name().to_string())
                }
                _ => None,
            });
            let short_name = u
                .declaration
                .id
                .short_name
                .as_ref()
                .map(|n| n.value.clone());

            if let Some(u_body) = &u.body {
                if let Some(unit) = extract_mrefs_unit(u_body) {
                    scope.default_unit = unit.clone();
                    explicit_mrefs = true;
                    if let Some(ref an) = attr_name {
                        scope.frame_units.insert(an.clone(), unit.clone());
                    }
                    if let Some(ref sn) = short_name {
                        scope.frame_units.insert(sn.clone(), unit.clone());
                    }
                }
                if let Some(ref an) = attr_name {
                    if let Some(vec3) = extract_array_elements_vec3(u_body, &scope) {
                        scope.vectors.insert(an.clone(), vec3);
                    }
                }
            }

            if let (Some(an), Some(val)) = (attr_name, &u.value) {
                scope.record_attribute_value(&an, &val.expr);
            }
        }

        // If no explicit `mRefs` was declared in this scope (e.g. `Engine`, `Strut`,
        // `PropellerMotorAssy`, `Camera`), inherit the dominant length unit used in its own body.
        if !explicit_mrefs && inherited_unit.is_none() {
            if let Some(inferred) = infer_unit_from_members(body) {
                scope.default_unit = inferred;
            }
        }

        scope
    }

    pub(crate) fn record_attribute_value(&mut self, name: &str, expr: &Expr) {
        let unit = self.default_unit.clone();
        if let Some(vec3) = eval_vec3_expr(expr, self, None, &unit) {
            self.vectors.insert(name.to_string(), vec3);
            return;
        }
        let expr_str = format_expr(expr);
        if expr_str.contains('[') {
            if let Some(um) = parse_length_to_micrometers(&expr_str) {
                self.scalar_lengths_um.insert(name.to_string(), um);
                return;
            }
            if let Some(v) = eval_scalar_expr(expr, self, None, &unit) {
                let unit_um = length_unit_factor_um(&unit).unwrap_or(1_000_000.0);
                self.scalar_lengths_um
                    .insert(name.to_string(), (v * unit_um).round() as i64);
            }
        } else if let Some(v) = eval_scalar_expr(expr, self, None, &unit) {
            self.scalars.insert(name.to_string(), v);
        }
    }

    pub(crate) fn unit_for_frame(&self, frame_name: Option<&str>) -> &str {
        if let Some(name) = frame_name {
            if let Some(u) = self.frame_units.get(name) {
                return u.as_str();
            }
        }
        self.default_unit.as_str()
    }
}

pub(crate) fn usage_matches_feature(u: &Usage, target: &str) -> bool {
    if usage_name(u).is_some_and(|n| n.eq_ignore_ascii_case(target)) {
        return true;
    }
    if u.declaration
        .id
        .short_name
        .as_ref()
        .is_some_and(|n| n.value.eq_ignore_ascii_case(target))
    {
        return true;
    }
    u.declaration.specializations.iter().any(|s| match s {
        FeatureSpecialization::Redefines(ts) | FeatureSpecialization::Subsets(ts) => {
            ts.iter().any(|t| {
                target_ref_to_element_id(t)
                    .is_some_and(|id| id.short_name().eq_ignore_ascii_case(target))
            })
        }
        FeatureSpecialization::TypedBy(refs) => refs.iter().any(|r| {
            target_ref_to_element_id(&r.target)
                .is_some_and(|id| id.short_name().eq_ignore_ascii_case(target))
        }),
        _ => false,
    })
}

fn extract_mrefs_unit(body: &[Member]) -> Option<String> {
    for m in body {
        let MemberKind::Usage(u) = &m.kind else {
            continue;
        };
        if !usage_matches_feature(u, "mRefs") {
            continue;
        }
        let expr = &u.value.as_ref()?.expr;
        let first_unit = match &expr.kind {
            ExprKind::Sequence(items) => items.first().map(format_expr),
            ExprKind::Ref(qn) => Some(qn.to_display_string()),
            _ => None,
        }?;
        let short = first_unit.rsplit("::").next().unwrap_or(&first_unit).trim();
        if length_unit_factor_um(short).is_some() {
            return Some(short.to_string());
        }
    }
    None
}

fn extract_array_elements_vec3(body: &[Member], scope: &SpatialScope) -> Option<[f64; 3]> {
    for m in body {
        let MemberKind::Usage(u) = &m.kind else {
            continue;
        };
        if !usage_matches_feature(u, "elements") {
            continue;
        }
        let expr = &u.value.as_ref()?.expr;
        if let Some(v) = eval_vec3_expr(expr, scope, None, "m") {
            return Some(v);
        }
    }
    None
}
