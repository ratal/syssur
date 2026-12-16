use crate::ast_util::{
    detect_feature_origin, first_type_ref, format_expr, target_ref_display,
    target_ref_to_element_id, usage_name,
};
use crate::units::{
    length_unit_factor_um, parse_angle_degrees, parse_length_to_micrometers,
    parse_length_with_default_unit_um,
};
use std::collections::{BTreeMap, BTreeSet};
use sysmlv2_syntax::ast::{
    Arg, BinaryOp, DefKind, Expr, ExprKind, FeatureSpecialization, Literal, Member, MemberKind,
    SourceUnit, UnaryOp, Usage, UsageKind,
};
use syssur_model::{
    identity_rotation_micro, CsgRole, DefinitionGraph, ElementId, FeatureOrigin, GeometryItem,
    ShapeKind, Span,
};

fn shape_kind_from_name(name: &str) -> Option<ShapeKind> {
    match name.to_ascii_lowercase().as_str() {
        "box" | "cuboid" | "rectangularcuboid" => Some(ShapeKind::Box),
        "cylinder" | "rightcircularcylinder" => Some(ShapeKind::Cylinder),
        "cone" | "rightcircularcone" => Some(ShapeKind::Cone),
        "sphere" => Some(ShapeKind::Sphere),
        "spatialitem" | "shape" | "envelopingshapes" | "shapeitem" => Some(ShapeKind::SpatialItem),
        _ => None,
    }
}

fn default_shape_name(shape_kind: ShapeKind) -> String {
    match shape_kind {
        ShapeKind::Box => "box".to_string(),
        ShapeKind::Cylinder => "cylinder".to_string(),
        ShapeKind::Cone => "cone".to_string(),
        ShapeKind::Sphere => "sphere".to_string(),
        ShapeKind::SpatialItem => "spatialItem".to_string(),
    }
}

pub(crate) fn infer_shape_kind(usage: &Usage) -> Option<ShapeKind> {
    let mut candidates = Vec::new();
    if let Some((ty, _)) = first_type_ref(usage) {
        candidates.push(ty.short_name().to_string());
    }
    for spec in &usage.declaration.specializations {
        match spec {
            FeatureSpecialization::Subsets(t) | FeatureSpecialization::Redefines(t) => {
                for item in t {
                    if let Some(id) = target_ref_to_element_id(item) {
                        candidates.push(id.short_name().to_string());
                    }
                }
            }
            FeatureSpecialization::References(t) => {
                if let Some(id) = target_ref_to_element_id(t) {
                    candidates.push(id.short_name().to_string());
                }
            }
            _ => {}
        }
    }
    for cand in candidates {
        if let Some(kind) = shape_kind_from_name(&cand) {
            return Some(kind);
        }
    }
    None
}

fn shape_ctor_from_value(usage: &Usage) -> Option<(ShapeKind, &[Arg])> {
    let expr = &usage.value.as_ref()?.expr;
    match &expr.kind {
        ExprKind::Constructor { ty, args } | ExprKind::Invocation { ty, args } => {
            let ty_name = target_ref_display(ty);
            let short = ty_name.rsplit("::").next().unwrap_or(&ty_name);
            let kind = shape_kind_from_name(short)?;
            if kind == ShapeKind::SpatialItem {
                return None;
            }
            Some((kind, args.as_slice()))
        }
        _ => None,
    }
}

fn shape_copy_source_from_value(usage: &Usage) -> Option<String> {
    let expr = &usage.value.as_ref()?.expr;
    if let ExprKind::ChainStep { target, member } = &expr.kind {
        if target_ref_display(member).eq_ignore_ascii_case("shape") {
            if let ExprKind::Ref(qn) = &target.kind {
                let full = qn.to_display_string();
                let short = full.rsplit("::").next().unwrap_or(&full);
                return Some(short.to_string());
            }
        }
    }
    None
}

fn apply_dim_kv(
    key: &str,
    um: i64,
    length_um: &mut Option<i64>,
    width_um: &mut Option<i64>,
    height_um: &mut Option<i64>,
    radius_um: &mut Option<i64>,
    position_um: &mut [i64; 3],
) {
    match key.to_ascii_lowercase().as_str() {
        "length" | "depth" | "dx" => *length_um = Some(um),
        "width" | "breadth" | "dy" => *width_um = Some(um),
        "height" | "dz" => *height_um = Some(um),
        "radius" | "r" => *radius_um = Some(um),
        "diameter" | "d" => *radius_um = Some(um / 2),
        "x" | "posx" => position_um[0] = um,
        "y" | "posy" => position_um[1] = um,
        "z" | "posz" => position_um[2] = um,
        _ => {}
    }
}

pub(crate) fn extract_geometry_from_usage(
    owner: &ElementId,
    usage: &Usage,
    span: Span,
    is_template: bool,
    graph: &mut DefinitionGraph,
) -> Option<ElementId> {
    // Shape copies like `item :>> shape = motorShape.shape;` are resolved in Stage 1 of
    // `resolve_spatial_assemblies` once all definitions and top-level parts are extracted.
    if shape_copy_source_from_value(usage).is_some() {
        return None;
    }

    let ctor_info = shape_ctor_from_value(usage);
    let shape_kind = ctor_info
        .map(|(k, _)| k)
        .or_else(|| infer_shape_kind(usage))?;

    // Skip empty abstract shape slots (e.g. `item :>> shape [1];` or `item :>> shape : Shell { metadata ... }`)
    // that have no constructor and no dimension members.
    if shape_kind == ShapeKind::SpatialItem
        && usage.value.is_none()
        && usage.body.as_ref().is_none_or(Vec::is_empty)
    {
        return None;
    }

    let explicit_name = usage_name(usage);
    let (id, name) = if let Some(n) = explicit_name {
        let id = if owner.as_str().is_empty() {
            ElementId::new(&n)
        } else {
            owner.child(&n)
        };
        (id, n)
    } else if !owner.as_str().is_empty() {
        (owner.child("shape"), owner.short_name().to_string())
    } else {
        let fallback = default_shape_name(shape_kind);
        (ElementId::new(&fallback), fallback)
    };

    let mut length_um = None;
    let mut width_um = None;
    let mut height_um = None;
    let mut radius_um = None;
    let mut position_um = [0i64; 3];
    let mut raw_dimensions = BTreeMap::new();

    if let Some((ctor_kind, args)) = ctor_info {
        let positional_keys: &[&str] = match ctor_kind {
            ShapeKind::Box => &["length", "width", "height"],
            ShapeKind::Cylinder | ShapeKind::Cone => &["radius", "height"],
            ShapeKind::Sphere => &["radius"],
            ShapeKind::SpatialItem => &[],
        };
        for (idx, arg) in args.iter().enumerate() {
            let key = arg
                .name
                .as_ref()
                .map(|n| n.to_display_string())
                .or_else(|| positional_keys.get(idx).map(|s| (*s).to_string()));
            let Some(k) = key else {
                continue;
            };
            let expr_str = format_expr(&arg.value);
            raw_dimensions.insert(k.clone(), expr_str.clone());
            if let Some(um) = parse_length_to_micrometers(&expr_str) {
                apply_dim_kv(
                    &k,
                    um,
                    &mut length_um,
                    &mut width_um,
                    &mut height_um,
                    &mut radius_um,
                    &mut position_um,
                );
            }
        }
    }

    if let Some(body) = &usage.body {
        for m in body {
            let MemberKind::Usage(dim_u) = &m.kind else {
                continue;
            };
            let Some(key) = dim_usage_key(dim_u) else {
                continue;
            };
            let Some(val) = &dim_u.value else {
                continue;
            };
            let expr_str = format_expr(&val.expr);
            raw_dimensions.insert(key.clone(), expr_str.clone());
            if let Some(um) = parse_length_to_micrometers(&expr_str) {
                apply_dim_kv(
                    &key,
                    um,
                    &mut length_um,
                    &mut width_um,
                    &mut height_um,
                    &mut radius_um,
                    &mut position_um,
                );
            }
        }
    }

    // Skip `SpatialItem` declarations whose body only held non-dimension metadata (e.g., `ExternalShapeRef`).
    if shape_kind == ShapeKind::SpatialItem
        && length_um.is_none()
        && width_um.is_none()
        && height_um.is_none()
        && radius_um.is_none()
        && raw_dimensions.is_empty()
    {
        return None;
    }

    graph.geometry_items.insert(
        id.clone(),
        GeometryItem {
            id: id.clone(),
            owner_id: owner.clone(),
            name,
            shape_kind,
            length_um,
            width_um,
            height_um,
            radius_um,
            position_um,
            rotation_micro: identity_rotation_micro(),
            box_corner_origin: shape_kind == ShapeKind::Box,
            is_definition_template: is_template,
            csg_role: CsgRole::Solid,
            raw_dimensions,
            span,
        },
    );
    Some(id)
}

fn dim_usage_key(dim_u: &Usage) -> Option<String> {
    dim_u
        .declaration
        .specializations
        .iter()
        .find_map(|s| match s {
            FeatureSpecialization::Redefines(t) | FeatureSpecialization::Subsets(t) => t
                .first()
                .and_then(target_ref_to_element_id)
                .map(|i| i.short_name().to_string()),
            _ => None,
        })
        .or_else(|| usage_name(dim_u))
}

#[derive(Default)]
struct SpatialScope {
    frame_units: BTreeMap<String, String>,
    default_unit: String,
    /// Unitless scalar constants in the enclosing scope (e.g. `frontWheelXShift = 1670`).
    scalars: BTreeMap<String, f64>,
    /// Length-dimensioned scalar constants in micrometers (e.g. `rearCylinderSpacing = 90 [mm]`).
    scalar_lengths_um: BTreeMap<String, i64>,
    /// 3D vector constants in the enclosing scope (e.g. `plusXAxis = (1, 0, 0)`).
    vectors: BTreeMap<String, [f64; 3]>,
    /// Previously extracted sibling geometries by short name (for expressions like `rawEngineBlock.shape.width`).
    sibling_geoms: BTreeMap<String, GeometryItem>,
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
    fn from_members(body: &[Member], inherited_unit: Option<&str>) -> Self {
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

    fn record_attribute_value(&mut self, name: &str, expr: &Expr) {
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

    fn unit_for_frame(&self, frame_name: Option<&str>) -> &str {
        if let Some(name) = frame_name {
            if let Some(u) = self.frame_units.get(name) {
                return u.as_str();
            }
        }
        self.default_unit.as_str()
    }
}

fn usage_matches_feature(u: &Usage, target: &str) -> bool {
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

fn collect_csg_roles(body: &[Member]) -> BTreeMap<String, CsgRole> {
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
    match prop.to_ascii_lowercase().as_str() {
        "length" | "depth" => geom.length_um,
        "width" | "breadth" => geom.width_um,
        "height" => geom.height_um,
        "radius" => geom.radius_um,
        "diameter" => geom.radius_um.map(|r| r * 2),
        _ => None,
    }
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
fn eval_scalar_expr(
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

fn eval_vec3_expr(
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

fn eval_transform_from_body(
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

fn resolve_shape_dimensions_with_scope(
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
                apply_dim_kv(
                    &key,
                    um,
                    &mut geom.length_um,
                    &mut geom.width_um,
                    &mut geom.height_um,
                    &mut geom.radius_um,
                    &mut geom.position_um,
                );
            } else {
                let expr_str = format_expr(&val.expr);
                if let Some(um) = parse_length_with_default_unit_um(&expr_str, unit) {
                    apply_dim_kv(
                        &key,
                        um,
                        &mut geom.length_um,
                        &mut geom.width_um,
                        &mut geom.height_um,
                        &mut geom.radius_um,
                        &mut geom.position_um,
                    );
                }
            }
        }
    }
}

fn child_usage_name(child: &Usage) -> Option<String> {
    usage_name(child).or_else(|| match detect_feature_origin(child) {
        FeatureOrigin::Redefined(t) | FeatureOrigin::Subsetted(t) => {
            Some(t.short_name().to_string())
        }
        _ => None,
    })
}

fn find_geometry_by_owner_short(short_name: &str, graph: &DefinitionGraph) -> Option<GeometryItem> {
    graph
        .geometry_items
        .values()
        .find(|g| g.owner_id.short_name() == short_name)
        .cloned()
}

fn resolve_part_def_id(type_def: &ElementId, graph: &DefinitionGraph) -> Option<ElementId> {
    if graph.part_defs.contains_key(type_def) {
        return Some(type_def.clone());
    }
    let short = type_def.short_name();
    graph
        .part_defs
        .keys()
        .find(|k| k.short_name() == short)
        .cloned()
}

fn collect_shapes_owned_by_def(def_id: &ElementId, graph: &DefinitionGraph) -> Vec<GeometryItem> {
    let prefix = format!("{}::", def_id.as_str());
    graph
        .geometry_items
        .values()
        .filter(|g| g.owner_id == *def_id || g.owner_id.as_str().starts_with(&prefix))
        .cloned()
        .collect()
}

struct PendingPlacement {
    child_id: ElementId,
    child_name: String,
    type_def: ElementId,
    parent_is_def: bool,
    has_explicit_transform: bool,
    transform: Option<([i64; 3], [[i64; 3]; 3])>,
    csg_role: CsgRole,
    span: Span,
}

struct AssemblyPassState {
    placements: Vec<PendingPlacement>,
    referenced_sources: BTreeSet<ElementId>,
    instantiated_defs: BTreeSet<ElementId>,
}

fn walk_local_geometry_members(
    file: &str,
    scope_id: Option<&ElementId>,
    members: &[Member],
    in_def: bool,
    inherited_unit: Option<&str>,
    graph: &mut DefinitionGraph,
    state: &mut AssemblyPassState,
) {
    let mut spatial_scope = SpatialScope::from_members(members, inherited_unit);
    let csg_roles = collect_csg_roles(members);

    for m in members {
        let mspan = Span::new(file, m.span.start as usize, m.span.end as usize);
        match &m.kind {
            MemberKind::Package(pkg) => {
                let name = pkg
                    .id
                    .name
                    .as_ref()
                    .or(pkg.id.short_name.as_ref())
                    .map(|n| n.value.clone())
                    .unwrap_or_else(|| "<anonymous>".to_string());
                let pkg_id = match scope_id {
                    Some(p) => p.child(&name),
                    None => ElementId::new(&name),
                };
                if let Some(body) = &pkg.body {
                    walk_local_geometry_members(
                        file,
                        Some(&pkg_id),
                        body,
                        false,
                        None,
                        graph,
                        state,
                    );
                }
            }
            MemberKind::Definition(def) if def.kind == DefKind::Part => {
                let Some(name) = def
                    .id
                    .name
                    .as_ref()
                    .or(def.id.short_name.as_ref())
                    .map(|n| n.value.clone())
                else {
                    continue;
                };
                let def_id = match scope_id {
                    Some(p) => p.child(&name),
                    None => ElementId::new(&name),
                };
                if let Some(body) = &def.body {
                    walk_local_geometry_members(
                        file,
                        Some(&def_id),
                        body,
                        true,
                        None,
                        graph,
                        state,
                    );
                }
            }
            MemberKind::Usage(child) => {
                if matches!(child.kind, UsageKind::Attribute | UsageKind::Default) {
                    if let (Some(an), Some(val)) = (usage_name(child), &child.value) {
                        spatial_scope.record_attribute_value(&an, &val.expr);
                    }
                    continue;
                }
                if !matches!(
                    child.kind,
                    UsageKind::Part | UsageKind::Item | UsageKind::Occurrence
                ) {
                    continue;
                }
                let Some(child_name) = child_usage_name(child) else {
                    continue;
                };
                let child_id = match scope_id {
                    Some(p) if !p.as_str().is_empty() => p.child(&child_name),
                    _ => ElementId::new(&child_name),
                };
                let child_csg = csg_roles
                    .get(&child_name)
                    .copied()
                    .unwrap_or(CsgRole::Solid);

                // Extract any nested shape usage inside this child (`item :>> shape : Cylinder { ... }`,
                // `item :>> shape = motorShape.shape;`, etc.)
                let mut direct_shape_usage: Option<&Usage> = None;
                if let Some(cbody) = &child.body {
                    for cm in cbody {
                        let MemberKind::Usage(cu) = &cm.kind else {
                            continue;
                        };
                        if !matches!(
                            cu.kind,
                            UsageKind::Item | UsageKind::Occurrence | UsageKind::Default
                        ) {
                            continue;
                        }
                        let cspan = Span::new(file, cm.span.start as usize, cm.span.end as usize);
                        if let Some(src_short) = shape_copy_source_from_value(cu) {
                            if let Some(mut copied) =
                                find_geometry_by_owner_short(&src_short, graph)
                            {
                                state.referenced_sources.insert(copied.owner_id.clone());
                                copied.id = child_id.child("shape");
                                copied.owner_id = child_id.clone();
                                copied.name = child_name.clone();
                                copied.position_um = [0, 0, 0];
                                copied.rotation_micro = identity_rotation_micro();
                                copied.is_definition_template = in_def;
                                copied.csg_role = child_csg;
                                copied.span = cspan;
                                graph.geometry_items.insert(copied.id.clone(), copied);
                                direct_shape_usage = Some(cu);
                            }
                        } else if infer_shape_kind(cu).is_some()
                            || shape_ctor_from_value(cu).is_some()
                        {
                            let already = graph
                                .geometry_items
                                .values()
                                .any(|g| g.owner_id == child_id);
                            if !already {
                                extract_geometry_from_usage(&child_id, cu, cspan, in_def, graph);
                            }
                            direct_shape_usage = Some(cu);
                        }
                    }
                }

                // Resolve sibling/forward dimensions and local transforms on any direct shape owned by `child_id`
                let direct_gid = graph
                    .geometry_items
                    .values()
                    .find(|g| g.owner_id == child_id)
                    .map(|g| g.id.clone());

                if let Some(gid) = direct_gid {
                    if let Some(su) = direct_shape_usage {
                        resolve_shape_dimensions_with_scope(su, &spatial_scope, &gid, graph);
                    }
                    let snapshot = graph.geometry_items.get(&gid).cloned();
                    if let (Some(cbody), Some(snap)) = (&child.body, snapshot.as_ref()) {
                        if let Some((pos_um, rot_micro)) =
                            eval_transform_from_body(cbody, &spatial_scope, Some(snap))
                        {
                            if let Some(g) = graph.geometry_items.get_mut(&gid) {
                                g.apply_parent_transform(pos_um, rot_micro);
                                if g.shape_kind == ShapeKind::Box {
                                    g.box_corner_origin = true;
                                }
                            }
                        }
                    }
                    if let Some(g) = graph.geometry_items.get_mut(&gid) {
                        g.name = child_name.clone();
                        if child_csg != CsgRole::Solid {
                            g.csg_role = child_csg;
                        }
                        spatial_scope
                            .sibling_geoms
                            .insert(child_name.clone(), g.clone());
                    }
                } else if child.kind == UsageKind::Part {
                    if let Some((type_def, _)) = first_type_ref(child) {
                        let resolved_def = resolve_part_def_id(&type_def, graph);
                        let direct_tpl = resolved_def.as_ref().and_then(|did| {
                            graph
                                .geometry_items
                                .values()
                                .find(|g| g.owner_id == *did)
                                .cloned()
                        });
                        let transform = child.body.as_deref().and_then(|cb| {
                            eval_transform_from_body(cb, &spatial_scope, direct_tpl.as_ref())
                        });
                        let has_explicit_transform = transform.is_some();
                        if let Some(def_id) = resolved_def {
                            state.instantiated_defs.insert(def_id);
                        }
                        state.placements.push(PendingPlacement {
                            child_id: child_id.clone(),
                            child_name: child_name.clone(),
                            type_def,
                            parent_is_def: in_def,
                            has_explicit_transform,
                            transform,
                            csg_role: child_csg,
                            span: mspan,
                        });
                    }
                }

                // Recurse into child `part` bodies (e.g. `part vehicle { ... }`, `part quadCopter { part mainBody { ... } }`)
                if child.kind == UsageKind::Part {
                    if let Some(cbody) = &child.body {
                        walk_local_geometry_members(
                            file,
                            Some(&child_id),
                            cbody,
                            in_def,
                            Some(spatial_scope.default_unit.as_str()),
                            graph,
                            state,
                        );
                    }
                }
            }
            _ => {}
        }
    }
}

/// Multi-pass spatial assembly & CSG resolver executed after all files have been parsed.
/// Resolves shape copies (`motorShape.shape`), forward-referenced & composite `part def`
/// instantiations (`Car::powerSource : Engine`, `quadCopter::strut1..4 : Strut`),
/// rigid-body transform composition, CSG roles (`differencesOf` / `intersectionsOf`), and
/// smart `is_definition_template` tagging.
pub(crate) fn resolve_spatial_assemblies(
    parsed_units: &BTreeMap<String, SourceUnit>,
    graph: &mut DefinitionGraph,
) {
    let mut state = AssemblyPassState {
        placements: Vec::new(),
        referenced_sources: BTreeSet::new(),
        instantiated_defs: BTreeSet::new(),
    };

    // Stage 1: Resolve local shapes, shape copies, sibling expressions, local transforms & CSG roles.
    for (file, unit) in parsed_units {
        walk_local_geometry_members(file, None, &unit.members, false, None, graph, &mut state);
    }

    // Stage 2: Instantiate composite `part` usages (supports forward & cross-file `part def`s
    // and multi-level nesting via fixed-point iteration).
    let mut materialized = BTreeSet::new();
    for _iter in 0..3 {
        let mut added_any = false;
        for pl in &state.placements {
            if materialized.contains(&pl.child_id) {
                continue;
            }
            // Inside a `part def`, only instantiate sub-parts with an explicit transform
            // (avoids spawning unpositioned multiplicity placeholders like `lugBolts[1..5]`).
            if pl.parent_is_def && !pl.has_explicit_transform {
                continue;
            }
            let Some(def_id) = resolve_part_def_id(&pl.type_def, graph) else {
                continue;
            };
            let templates = collect_shapes_owned_by_def(&def_id, graph);
            if templates.is_empty() {
                continue;
            }
            state.instantiated_defs.insert(def_id.clone());

            let (pos_um, rot_micro) = pl
                .transform
                .unwrap_or(([0, 0, 0], identity_rotation_micro()));
            let def_prefix = format!("{}::", def_id.as_str());

            for tpl in templates {
                let (new_owner, new_id, new_name) = if tpl.owner_id == def_id {
                    (
                        pl.child_id.clone(),
                        pl.child_id.child("shape"),
                        pl.child_name.clone(),
                    )
                } else {
                    let suffix = tpl
                        .owner_id
                        .as_str()
                        .strip_prefix(&def_prefix)
                        .unwrap_or(tpl.owner_id.short_name());
                    let new_owner = ElementId::new(format!("{}::{suffix}", pl.child_id.as_str()));
                    let new_id = new_owner.child("shape");
                    let new_name = format!("{}.{}", pl.child_name, tpl.name);
                    (new_owner, new_id, new_name)
                };

                let mut inst = tpl;
                inst.id = new_id;
                inst.owner_id = new_owner;
                inst.name = new_name;
                inst.is_definition_template = false;
                inst.span = pl.span.clone();
                if pl.csg_role != CsgRole::Solid {
                    inst.csg_role = pl.csg_role;
                }
                inst.apply_parent_transform(pos_um, rot_micro);
                graph.geometry_items.insert(inst.id.clone(), inst);
            }

            materialized.insert(pl.child_id.clone());
            added_any = true;
        }
        if !added_any {
            break;
        }
    }

    // Stage 3: Tag reusable component definitions & copied shape sources as definition templates,
    // while keeping root uninstantiated definitions (like `Car` in `CarWithShapeAndCSG`) and
    // placed instances visible by default.
    for g in graph.geometry_items.values_mut() {
        let is_instantiated_tpl = state.instantiated_defs.iter().any(|def_id| {
            g.owner_id == *def_id
                || g.owner_id
                    .as_str()
                    .starts_with(&format!("{}::", def_id.as_str()))
        });
        let is_copied_src = state.referenced_sources.contains(&g.owner_id);
        g.is_definition_template = is_instantiated_tpl || is_copied_src;
    }
}
