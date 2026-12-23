use super::*;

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

pub(crate) fn shape_ctor_from_value(usage: &Usage) -> Option<(ShapeKind, &[Arg])> {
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

pub(crate) fn shape_copy_source_from_value(usage: &Usage) -> Option<String> {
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

pub(crate) fn apply_dim_kv(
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

pub(crate) fn dim_usage_key(dim_u: &Usage) -> Option<String> {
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
