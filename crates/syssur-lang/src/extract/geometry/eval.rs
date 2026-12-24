use super::*;

pub(crate) fn collect_csg_roles(body: &[Member]) -> BTreeMap<String, CsgRole> {
    let mut roles = BTreeMap::new();
    for m in body {
        let MemberKind::Usage(u) = &m.kind else {
            continue;
        };
        let is_diff = usage_matches_feature(u, "differencesOf");
        let is_inter = usage_matches_feature(u, "intersectionsOf");
        if !is_diff && !is_inter {
            continue;
        }
        let Some(ubody) = &u.body else {
            continue;
        };
        for cm in ubody {
            let MemberKind::Usage(eu) = &cm.kind else {
                continue;
            };
            if !usage_matches_feature(eu, "elements") {
                continue;
            }
            let Some(val) = &eu.value else {
                continue;
            };
            let elems: Vec<&Expr> = match &val.expr.kind {
                ExprKind::Sequence(items) => items.iter().collect(),
                _ => vec![&val.expr],
            };
            for (idx, item) in elems.into_iter().enumerate() {
                if let ExprKind::Ref(qn) = &item.kind {
                    let full = qn.to_display_string();
                    let short = full.rsplit("::").next().unwrap_or(&full).to_string();
                    if is_diff && idx > 0 {
                        roles.insert(short, CsgRole::Cutout);
                    } else if is_inter && idx > 0 {
                        roles.insert(short, CsgRole::Intersection);
                    }
                }
            }
        }
    }
    roles
}

fn geom_property_um(geom: &GeometryItem, prop: &str) -> Option<i64> {
    geom.parameter_um(prop)
}

fn unwrap_shape_owner_name(expr: &Expr) -> Option<Option<String>> {
    match &expr.kind {
        ExprKind::Ref(qn) => {
            let s = qn.to_display_string();
            let short = s.rsplit("::").next().unwrap_or(&s);
            if short.eq_ignore_ascii_case("shape") {
                Some(None)
            } else {
                None
            }
        }
        ExprKind::Classification {
            operand: Some(inner),
            ..
        } => unwrap_shape_owner_name(inner),
        ExprKind::Sequence(items) if items.len() == 1 => unwrap_shape_owner_name(&items[0]),
        ExprKind::ChainStep { target, member } => {
            let m = target_ref_display(member);
            if m.eq_ignore_ascii_case("shape") {
                if let ExprKind::Ref(qn) = &target.kind {
                    let s = qn.to_display_string();
                    let short = s.rsplit("::").next().unwrap_or(&s).to_string();
                    return Some(Some(short));
                }
            }
            None
        }
        _ => None,
    }
}

/// Evaluates a scalar expression in the active coordinate frame's unit (`unit_name`, e.g. `"mm"`).
/// Explicit length quantities (like `90 [mm]` or `(shape as Box).length`) are automatically
/// converted into `unit_name` so mixed expressions like `-(shape as Box).length / 2` in `[datum]`
/// produce exact coordinates.
pub(crate) fn eval_scalar_expr(
    expr: &Expr,
    scope: &SpatialScope,
    self_geom: Option<&GeometryItem>,
    unit_name: &str,
) -> Option<f64> {
    let unit_um = length_unit_factor_um(unit_name).unwrap_or(1_000_000.0);
    match &expr.kind {
        ExprKind::Literal(Literal::Integer(s) | Literal::Real(s)) => {
            s.replace('_', "").parse::<f64>().ok()
        }
        ExprKind::Ref(qn) => {
            let full = qn.to_display_string();
            let short = full.rsplit("::").next().unwrap_or(&full);
            if short.eq_ignore_ascii_case("pi") {
                return Some(std::f64::consts::PI);
            }
            if let Some(geom) = self_geom {
                if let Some(um) = geom_property_um(geom, short) {
                    return Some(um as f64 / unit_um);
                }
            }
            if let Some(&um) = scope.scalar_lengths_um.get(short) {
                return Some(um as f64 / unit_um);
            }
            scope.scalars.get(short).copied()
        }
        ExprKind::Unary { op, operand } => {
            let v = eval_scalar_expr(operand, scope, self_geom, unit_name)?;
            match op {
                UnaryOp::Plus => Some(v),
                UnaryOp::Minus => Some(-v),
                _ => None,
            }
        }
        ExprKind::Binary { op, lhs, rhs } => {
            let a = eval_scalar_expr(lhs, scope, self_geom, unit_name)?;
            let b = eval_scalar_expr(rhs, scope, self_geom, unit_name)?;
            let res = match op {
                BinaryOp::Add => a + b,
                BinaryOp::Sub => a - b,
                BinaryOp::Mul => a * b,
                BinaryOp::Div => {
                    if b == 0.0 {
                        return None;
                    }
                    a / b
                }
                _ => return None,
            };
            res.is_finite().then_some(res)
        }
        ExprKind::Sequence(items) if items.len() == 1 => {
            eval_scalar_expr(&items[0], scope, self_geom, unit_name)
        }
        ExprKind::Bracket { target, arg } => {
            let raw_unit = format_expr(arg);
            if let Some(target_unit_um) = length_unit_factor_um(&raw_unit) {
                let raw_val = eval_scalar_expr(target, scope, self_geom, &raw_unit)?;
                return Some((raw_val * target_unit_um) / unit_um);
            }
            eval_scalar_expr(target, scope, self_geom, unit_name)
        }
        ExprKind::ChainStep { target, member } => {
            let prop = target_ref_display(member);
            if prop.eq_ignore_ascii_case("num") {
                return eval_scalar_expr(target, scope, self_geom, unit_name);
            }
            if let Some(owner_opt) = unwrap_shape_owner_name(target) {
                let geom = match owner_opt {
                    None => self_geom?,
                    Some(ref sib) => scope.sibling_geoms.get(sib)?,
                };
                let um = geom_property_um(geom, &prop)?;
                return Some(um as f64 / unit_um);
            }
            None
        }
        ExprKind::Invocation { ty, args } if args.len() == 1 => {
            let fn_full = target_ref_display(ty);
            let fn_name = fn_full.rsplit("::").next().unwrap_or(&fn_full);
            let v = eval_scalar_expr(&args[0].value, scope, self_geom, unit_name)?;
            let out = match fn_name.to_ascii_lowercase().as_str() {
                "sqrt" => v.sqrt(),
                "sin" => v.sin(),
                "cos" => v.cos(),
                "tan" => v.tan(),
                "abs" => v.abs(),
                _ => return None,
            };
            out.is_finite().then_some(out)
        }
        _ => None,
    }
}

pub(crate) fn eval_vec3_expr(
    expr: &Expr,
    scope: &SpatialScope,
    self_geom: Option<&GeometryItem>,
    unit_name: &str,
) -> Option<[f64; 3]> {
    match &expr.kind {
        ExprKind::Bracket { target, arg } => {
            let frame_raw = format_expr(arg);
            let frame_short = frame_raw.rsplit("::").next().unwrap_or(&frame_raw).trim();
            let eff_unit = if length_unit_factor_um(frame_short).is_some() {
                frame_short
            } else {
                scope.unit_for_frame(Some(frame_short))
            };
            eval_vec3_expr(target, scope, self_geom, eff_unit)
        }
        ExprKind::Sequence(items) if items.len() == 3 => {
            let x = eval_scalar_expr(&items[0], scope, self_geom, unit_name)?;
            let y = eval_scalar_expr(&items[1], scope, self_geom, unit_name)?;
            let z = eval_scalar_expr(&items[2], scope, self_geom, unit_name)?;
            Some([x, y, z])
        }
        ExprKind::Sequence(items) if items.len() == 1 => {
            eval_vec3_expr(&items[0], scope, self_geom, unit_name)
        }
        ExprKind::Ref(qn) => {
            let full = qn.to_display_string();
            let short = full.rsplit("::").next().unwrap_or(&full);
            scope.vectors.get(short).copied()
        }
        ExprKind::Unary {
            op: UnaryOp::Minus,
            operand,
        } => {
            let v = eval_vec3_expr(operand, scope, self_geom, unit_name)?;
            Some([-v[0], -v[1], -v[2]])
        }
        _ => None,
    }
}

fn extract_frame_unit_from_expr<'a>(expr: &Expr, scope: &'a SpatialScope) -> &'a str {
    if let ExprKind::Bracket { arg, .. } = &expr.kind {
        let raw = format_expr(arg);
        let short = raw.rsplit("::").next().unwrap_or(&raw).trim();
        if let Some(u) = scope.frame_units.get(short) {
            return u.as_str();
        }
    }
    scope.default_unit.as_str()
}

fn collect_transformation_elements<'a>(body: &'a [Member], out: &mut Vec<&'a Expr>) {
    for m in body {
        let MemberKind::Usage(u) = &m.kind else {
            continue;
        };
        if usage_matches_feature(u, "transformation")
            || usage_matches_feature(u, "TranslationRotationSequence")
        {
            if let Some(tb) = &u.body {
                for tm in tb {
                    let MemberKind::Usage(tu) = &tm.kind else {
                        continue;
                    };
                    if usage_matches_feature(tu, "elements") {
                        if let Some(val) = &tu.value {
                            match &val.expr.kind {
                                ExprKind::Sequence(items) => {
                                    for item in items {
                                        out.push(item);
                                    }
                                }
                                _ => out.push(&val.expr),
                            }
                        }
                    }
                }
            }
        } else if let Some(sub_body) = &u.body {
            if matches!(u.kind, UsageKind::Attribute | UsageKind::Default) {
                collect_transformation_elements(sub_body, out);
            }
        }
    }
}

pub(crate) fn eval_transform_from_body(
    body: &[Member],
    scope: &SpatialScope,
    self_geom: Option<&GeometryItem>,
) -> Option<([i64; 3], [[i64; 3]; 3])> {
    let mut elements = Vec::new();
    collect_transformation_elements(body, &mut elements);
    if elements.is_empty() {
        return None;
    }

    let mut pos_um = [0i64; 3];
    let mut rot_micro = identity_rotation_micro();
    let mut applied = false;

    for elem in elements {
        let (ExprKind::Constructor { ty, args } | ExprKind::Invocation { ty, args }) = &elem.kind
        else {
            continue;
        };
        let ty_name = target_ref_display(ty);
        let short = ty_name.rsplit("::").next().unwrap_or(&ty_name);
        if short.eq_ignore_ascii_case("Translation") {
            if let Some(arg0) = args.first() {
                let unit = extract_frame_unit_from_expr(&arg0.value, scope);
                let unit_um = length_unit_factor_um(unit).unwrap_or(1_000_000.0);
                if let Some(t) = eval_vec3_expr(&arg0.value, scope, self_geom, unit) {
                    pos_um[0] += (t[0] * unit_um).round() as i64;
                    pos_um[1] += (t[1] * unit_um).round() as i64;
                    pos_um[2] += (t[2] * unit_um).round() as i64;
                    applied = true;
                }
            }
        } else if short.eq_ignore_ascii_case("Rotation") && args.len() >= 2 {
            let axis_unit = extract_frame_unit_from_expr(&args[0].value, scope);
            let axis_opt = eval_vec3_expr(&args[0].value, scope, self_geom, axis_unit);
            let angle_str = format_expr(&args[1].value);
            let angle_opt = parse_angle_degrees(&angle_str)
                .or_else(|| eval_scalar_expr(&args[1].value, scope, self_geom, "m"));
            if let (Some(axis), Some(angle_deg)) = (axis_opt, angle_opt) {
                let rot = GeometryItem::rotation_from_axis_angle(axis, angle_deg);
                rot_micro = GeometryItem::multiply_rotation(rot_micro, rot);
                applied = true;
            }
        }
    }

    applied.then_some((pos_um, rot_micro))
}

pub(crate) fn resolve_shape_dimensions_with_scope(
    shape_usage: &Usage,
    scope: &SpatialScope,
    gid: &ElementId,
    graph: &mut DefinitionGraph,
) {
    let Some(body) = &shape_usage.body else {
        return;
    };
    let unit = scope.default_unit.as_str();
    let unit_um = length_unit_factor_um(unit).unwrap_or(1_000_000.0);

    // Two passes so forward sibling references inside a shape body (e.g.
    // `:>> radius = height * tan(20 * pi/180) [mm]; :>> height = 500 [mm];`) resolve cleanly.
    for _pass in 0..2 {
        let Some(snapshot) = graph.geometry_items.get(gid).cloned() else {
            return;
        };
        let Some(geom) = graph.geometry_items.get_mut(gid) else {
            return;
        };
        for m in body {
            let MemberKind::Usage(dim_u) = &m.kind else {
                continue;
            };
            let (Some(key), Some(val)) = (dim_usage_key(dim_u), &dim_u.value) else {
                continue;
            };
            if let Some(v) = eval_scalar_expr(&val.expr, scope, Some(&snapshot), unit) {
                let um = (v * unit_um).round() as i64;
                apply_geometry_dim_kv(
                    &key,
                    um,
                    &mut GeometryDimensionMutation {
                        length_um: &mut geom.length_um,
                        width_um: &mut geom.width_um,
                        height_um: &mut geom.height_um,
                        radius_um: &mut geom.radius_um,
                        position_um: &mut geom.position_um,
                        parameters: &mut geom.parameters,
                    },
                );
            } else {
                let expr_str = format_expr(&val.expr);
                if let Some(um) = parse_length_with_default_unit_um(&expr_str, unit) {
                    apply_geometry_dim_kv(
                        &key,
                        um,
                        &mut GeometryDimensionMutation {
                            length_um: &mut geom.length_um,
                            width_um: &mut geom.width_um,
                            height_um: &mut geom.height_um,
                            radius_um: &mut geom.radius_um,
                            position_um: &mut geom.position_um,
                            parameters: &mut geom.parameters,
                        },
                    );
                }
            }
        }
    }
}
