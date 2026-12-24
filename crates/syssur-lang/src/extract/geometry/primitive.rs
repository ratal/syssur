use super::*;

pub(super) fn shape_kind_from_name(name: &str) -> Option<ShapeKind> {
    match name.to_ascii_lowercase().as_str() {
        "planarcurve" => Some(ShapeKind::PlanarCurve),
        "planarsurface" => Some(ShapeKind::PlanarSurface),
        "line" => Some(ShapeKind::Line),
        "path" => Some(ShapeKind::Path),
        "conicsection" => Some(ShapeKind::ConicSection),
        "ellipse" => Some(ShapeKind::Ellipse),
        "circle" => Some(ShapeKind::Circle),
        "parabola" => Some(ShapeKind::Parabola),
        "hyperbola" => Some(ShapeKind::Hyperbola),
        "polygon" => Some(ShapeKind::Polygon),
        "triangle" => Some(ShapeKind::Triangle),
        "righttriangle" => Some(ShapeKind::RightTriangle),
        "quadrilateral" => Some(ShapeKind::Quadrilateral),
        "rectangle" => Some(ShapeKind::Rectangle),
        "shell" => Some(ShapeKind::Shell),
        "disc" => Some(ShapeKind::Disc),
        "circulardisc" => Some(ShapeKind::CircularDisc),
        "conicsurface" => Some(ShapeKind::ConicSurface),
        "ellipsoid" => Some(ShapeKind::Ellipsoid),
        "sphere" => Some(ShapeKind::Sphere),
        "paraboloid" => Some(ShapeKind::Paraboloid),
        "hyperboloid" => Some(ShapeKind::Hyperboloid),
        "toroid" => Some(ShapeKind::Toroid),
        "torus" => Some(ShapeKind::Torus),
        "rectangulartoroid" => Some(ShapeKind::RectangularToroid),
        "coneorcylinder" => Some(ShapeKind::ConeOrCylinder),
        "cone" => Some(ShapeKind::Cone),
        "eccentriccone" => Some(ShapeKind::EccentricCone),
        "circularcone" => Some(ShapeKind::CircularCone),
        "rightcircularcone" => Some(ShapeKind::RightCircularCone),
        "cylinder" => Some(ShapeKind::Cylinder),
        "eccentriccylinder" => Some(ShapeKind::EccentricCylinder),
        "circularcylinder" => Some(ShapeKind::CircularCylinder),
        "rightcircularcylinder" => Some(ShapeKind::RightCircularCylinder),
        "polyhedron" => Some(ShapeKind::Polyhedron),
        "cuboidortriangularprism" => Some(ShapeKind::CuboidOrTriangularPrism),
        "triangularprism" => Some(ShapeKind::TriangularPrism),
        "righttriangularprism" => Some(ShapeKind::RightTriangularPrism),
        "wedge" => Some(ShapeKind::Wedge),
        "cuboid" => Some(ShapeKind::Cuboid),
        "rectangularcuboid" => Some(ShapeKind::RectangularCuboid),
        "box" => Some(ShapeKind::Box),
        "pyramid" => Some(ShapeKind::Pyramid),
        "tetrahedron" => Some(ShapeKind::Tetrahedron),
        "rectangularpyramid" => Some(ShapeKind::RectangularPyramid),
        "spatialitem" | "shape" | "envelopingshapes" | "shapeitem" => Some(ShapeKind::SpatialItem),
        _ => None,
    }
}

fn default_shape_name(shape_kind: ShapeKind) -> String {
    format!("{shape_kind:?}")
}

fn shape_source_type(usage: &Usage) -> Option<String> {
    if let Some(val) = &usage.value {
        if let ExprKind::Constructor { ty, .. } | ExprKind::Invocation { ty, .. } = &val.expr.kind {
            return Some(target_ref_display(ty));
        }
    }
    if let Some((ty, _)) = first_type_ref(usage) {
        return Some(ty.short_name().to_string());
    }
    usage
        .declaration
        .specializations
        .iter()
        .find_map(|spec| match spec {
            FeatureSpecialization::Subsets(types) | FeatureSpecialization::Redefines(types) => {
                types
                    .first()
                    .and_then(target_ref_to_element_id)
                    .map(|id| id.short_name().to_string())
            }
            FeatureSpecialization::References(target) => {
                target_ref_to_element_id(target).map(|id| id.short_name().to_string())
            }
            _ => None,
        })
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

fn resolve_shape_element_kind(
    id: &ElementId,
    graph: &DefinitionGraph,
    visited: &mut BTreeSet<String>,
) -> Option<ShapeKind> {
    if let Some(kind) = shape_kind_from_name(id.short_name()) {
        return Some(kind);
    }
    if !visited.insert(id.as_str().to_string()) {
        return None;
    }
    let element = graph.generic_elements.get(id).or_else(|| {
        let matches: Vec<_> = graph
            .generic_elements
            .values()
            .filter(|element| element.id.short_name() == id.short_name())
            .collect();
        (matches.len() == 1).then(|| matches[0])
    })?;
    element
        .type_ref
        .iter()
        .chain(element.specializes.iter())
        .find_map(|base| resolve_shape_element_kind(base, graph, visited))
}

pub(crate) fn infer_shape_kind_with_graph(
    usage: &Usage,
    graph: &DefinitionGraph,
) -> Option<ShapeKind> {
    if let Some(kind) = infer_shape_kind(usage) {
        return Some(kind);
    }
    if let Some((type_id, _)) = first_type_ref(usage) {
        return resolve_shape_element_kind(&type_id, graph, &mut BTreeSet::new());
    }
    for spec in &usage.declaration.specializations {
        let ids = match spec {
            FeatureSpecialization::Subsets(ids) | FeatureSpecialization::Redefines(ids) => {
                ids.iter().filter_map(target_ref_to_element_id).collect()
            }
            FeatureSpecialization::References(id) => {
                target_ref_to_element_id(id).into_iter().collect()
            }
            _ => Vec::new(),
        };
        for id in ids {
            if let Some(kind) = resolve_shape_element_kind(&id, graph, &mut BTreeSet::new()) {
                return Some(kind);
            }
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
            let kind = match short.to_ascii_lowercase().as_str() {
                // Preserve the legacy constructor interpretation used by existing models.
                "cuboid" | "rectangularcuboid" => ShapeKind::Box,
                _ => shape_kind_from_name(short)?,
            };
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

pub(crate) struct GeometryDimensionMutation<'a> {
    pub length_um: &'a mut Option<i64>,
    pub width_um: &'a mut Option<i64>,
    pub height_um: &'a mut Option<i64>,
    pub radius_um: &'a mut Option<i64>,
    pub position_um: &'a mut [i64; 3],
    pub parameters: &'a mut GeometryParameters,
}

pub(crate) fn apply_geometry_dim_kv(
    key: &str,
    um: i64,
    mutation: &mut GeometryDimensionMutation<'_>,
) {
    apply_dim_kv(
        key,
        um,
        mutation.length_um,
        mutation.width_um,
        mutation.height_um,
        mutation.radius_um,
        mutation.position_um,
    );
    mutation.parameters.set_um(key, um);
}

fn positional_dimension_keys(shape_kind: ShapeKind) -> &'static [&'static str] {
    match shape_kind {
        ShapeKind::PlanarCurve | ShapeKind::Line => &["length"],
        ShapeKind::PlanarSurface => &["length", "width"],
        ShapeKind::ConicSection | ShapeKind::Ellipse => &["semiMajorAxis", "semiMinorAxis"],
        ShapeKind::Circle | ShapeKind::CircularDisc | ShapeKind::Sphere => &["radius"],
        ShapeKind::Parabola | ShapeKind::Paraboloid => &["focalDistance"],
        ShapeKind::Hyperbola | ShapeKind::Hyperboloid => &["transverseAxis", "conjugateAxis"],
        ShapeKind::Polygon => &[],
        ShapeKind::Triangle
        | ShapeKind::RightTriangle
        | ShapeKind::TriangularPrism
        | ShapeKind::RightTriangularPrism
        | ShapeKind::Wedge => &["length", "width", "height", "xoffset"],
        ShapeKind::Quadrilateral | ShapeKind::Rectangle | ShapeKind::Disc => &["length", "width"],
        ShapeKind::Ellipsoid => &["semiAxis1", "semiAxis2", "semiAxis3"],
        ShapeKind::Toroid => &["revolutionRadius"],
        ShapeKind::Torus => &["majorRadius", "minorRadius"],
        ShapeKind::RectangularToroid => &["revolutionRadius", "rectangleLength", "rectangleWidth"],
        ShapeKind::ConeOrCylinder => &[
            "semiMajorAxis",
            "semiMinorAxis",
            "height",
            "xoffset",
            "yoffset",
        ],
        ShapeKind::Cone | ShapeKind::EccentricCone => &[
            "semiMajorAxis",
            "semiMinorAxis",
            "height",
            "xoffset",
            "yoffset",
        ],
        ShapeKind::CircularCone | ShapeKind::RightCircularCone => &["radius", "height"],
        ShapeKind::Cylinder | ShapeKind::EccentricCylinder => &[
            "semiMajorAxis",
            "semiMinorAxis",
            "height",
            "xoffset",
            "yoffset",
        ],
        ShapeKind::CircularCylinder | ShapeKind::RightCircularCylinder => &["radius", "height"],
        ShapeKind::Cuboid | ShapeKind::RectangularCuboid | ShapeKind::Box => {
            &["length", "width", "height"]
        }
        ShapeKind::Polyhedron | ShapeKind::CuboidOrTriangularPrism => &[],
        ShapeKind::Pyramid | ShapeKind::RectangularPyramid => {
            &["height", "xoffset", "yoffset", "baseLength", "baseWidth"]
        }
        ShapeKind::Tetrahedron => &["baseLength", "baseWidth", "height", "xoffset", "yoffset"],
        ShapeKind::Shell | ShapeKind::ConicSurface | ShapeKind::Path | ShapeKind::SpatialItem => {
            &[]
        }
    }
}

fn apply_shape_defaults(shape_kind: ShapeKind, parameters: &mut GeometryParameters) {
    if matches!(
        shape_kind,
        ShapeKind::Cone
            | ShapeKind::EccentricCone
            | ShapeKind::CircularCone
            | ShapeKind::RightCircularCone
            | ShapeKind::Cylinder
            | ShapeKind::EccentricCylinder
            | ShapeKind::CircularCylinder
            | ShapeKind::RightCircularCylinder
            | ShapeKind::Pyramid
            | ShapeKind::Tetrahedron
            | ShapeKind::RectangularPyramid
    ) {
        parameters.x_offset_um.get_or_insert(0);
        parameters.y_offset_um.get_or_insert(0);
    }
    if matches!(
        shape_kind,
        ShapeKind::EccentricCone
            | ShapeKind::RightCircularCone
            | ShapeKind::EccentricCylinder
            | ShapeKind::RightCircularCylinder
    ) && shape_kind != ShapeKind::EccentricCone
        && shape_kind != ShapeKind::EccentricCylinder
    {
        parameters.x_offset_um = Some(0);
        parameters.y_offset_um = Some(0);
    }
}

fn derive_shape_parameters(
    shape_kind: ShapeKind,
    radius_um: Option<i64>,
    parameters: &mut GeometryParameters,
) {
    if let Some(radius) = radius_um {
        match shape_kind {
            ShapeKind::CircularDisc
            | ShapeKind::Circle
            | ShapeKind::CircularCone
            | ShapeKind::RightCircularCone
            | ShapeKind::CircularCylinder
            | ShapeKind::RightCircularCylinder => {
                parameters.semi_major_axis_um.get_or_insert(radius);
                parameters.semi_minor_axis_um.get_or_insert(radius);
            }
            ShapeKind::Sphere => {
                parameters.semi_axis1_um.get_or_insert(radius);
                parameters.semi_axis2_um.get_or_insert(radius);
                parameters.semi_axis3_um.get_or_insert(radius);
            }
            _ => {}
        }
    }
    if let Some(major) = parameters.major_radius_um {
        parameters.revolution_radius_um.get_or_insert(major);
    }
}

fn connector_refs(usage: &Usage) -> Vec<String> {
    let (UsageDetail::Connector { ends } | UsageDetail::Binding { ends }) = &usage.detail else {
        return Vec::new();
    };
    ends.iter()
        .map(|end| target_ref_display(&end.target))
        .collect()
}

fn extract_shape_topology_from_body(body: Option<&[Member]>) -> GeometryTopology {
    let mut topology = GeometryTopology::default();
    let Some(body) = body else {
        return topology;
    };
    for member in body {
        let MemberKind::Usage(child) = &member.kind else {
            continue;
        };
        match child.kind {
            UsageKind::Binding => {
                topology.bindings.push(GeometryTopologyRelation {
                    kind: "binding".to_string(),
                    endpoints: connector_refs(child),
                });
            }
            UsageKind::Connection => {
                topology.connections.push(GeometryTopologyRelation {
                    kind: "connection".to_string(),
                    endpoints: connector_refs(child),
                });
            }
            UsageKind::Item | UsageKind::Default | UsageKind::Ref => {
                if let Some(name) =
                    usage_name(child).or_else(|| match detect_feature_origin(child) {
                        FeatureOrigin::Redefined(id) | FeatureOrigin::Subsetted(id) => {
                            Some(id.short_name().to_string())
                        }
                        _ => None,
                    })
                {
                    let mut refs = child
                        .value
                        .as_ref()
                        .map(|value| vec![format_expr(&value.expr)])
                        .unwrap_or_default();
                    if let Some((ty, _)) = first_type_ref(child) {
                        refs.push(ty.short_name().to_string());
                    }
                    refs.sort();
                    refs.dedup();
                    if !refs.is_empty() {
                        topology.members.insert(name, refs);
                    }
                }
            }
            _ => {}
        }
    }
    topology
}

fn extract_shape_topology(usage: &Usage) -> GeometryTopology {
    extract_shape_topology_from_body(usage.body.as_deref())
}

fn geometry_template_for_type(
    type_id: &ElementId,
    graph: &DefinitionGraph,
) -> Option<GeometryItem> {
    if let Some(exact) = graph
        .geometry_items
        .values()
        .find(|item| item.is_definition_template && item.owner_id == *type_id)
    {
        return Some(exact.clone());
    }
    let mut matches = graph.geometry_items.values().filter(|item| {
        item.is_definition_template && item.owner_id.short_name() == type_id.short_name()
    });
    let candidate = matches.next()?.clone();
    matches.next().is_none().then_some(candidate)
}

pub(crate) fn extract_geometry_from_definition(
    file: &str,
    def_id: &ElementId,
    def: &Definition,
    graph: &mut DefinitionGraph,
) -> Option<ElementId> {
    let shape_kind = resolve_shape_element_kind(def_id, graph, &mut BTreeSet::new())?;
    let mut length_um = None;
    let mut width_um = None;
    let mut height_um = None;
    let mut radius_um = None;
    let mut position_um = [0i64; 3];
    let mut raw_dimensions = BTreeMap::new();
    let mut parameters = GeometryParameters::default();
    if let Some(body) = &def.body {
        for member in body {
            let MemberKind::Usage(dimension) = &member.kind else {
                continue;
            };
            let Some(key) = dim_usage_key(dimension) else {
                continue;
            };
            let Some(value) = &dimension.value else {
                continue;
            };
            let expression = format_expr(&value.expr);
            raw_dimensions.insert(key.clone(), expression.clone());
            if let Some(um) = parse_length_to_micrometers(&expression) {
                apply_geometry_dim_kv(
                    &key,
                    um,
                    &mut GeometryDimensionMutation {
                        length_um: &mut length_um,
                        width_um: &mut width_um,
                        height_um: &mut height_um,
                        radius_um: &mut radius_um,
                        position_um: &mut position_um,
                        parameters: &mut parameters,
                    },
                );
            }
        }
    }
    apply_shape_defaults(shape_kind, &mut parameters);
    derive_shape_parameters(shape_kind, radius_um, &mut parameters);

    let id = def_id.child("shape");
    let mut item = GeometryItem {
        id: id.clone(),
        owner_id: def_id.clone(),
        name: def_id.short_name().to_string(),
        shape_kind,
        source_type: def_id.as_str().to_string(),
        length_um,
        width_um,
        height_um,
        radius_um,
        position_um,
        rotation_micro: identity_rotation_micro(),
        box_corner_origin: shape_kind.is_box_like(),
        is_definition_template: true,
        csg_role: CsgRole::Solid,
        raw_dimensions,
        parameters,
        topology: extract_shape_topology_from_body(def.body.as_deref()),
        span: Span::new(
            file,
            def.body
                .as_deref()
                .and_then(|body| body.first())
                .map_or(0, |member| member.span.start as usize),
            def.body
                .as_deref()
                .and_then(|body| body.last())
                .map_or(0, |member| member.span.end as usize),
        ),
    };
    if let Some(element) = graph.generic_elements.get(def_id) {
        for base in element.type_ref.iter().chain(element.specializes.iter()) {
            if let Some(template) = geometry_template_for_type(base, graph) {
                item.inherit_dimensions_from(&template);
                break;
            }
        }
    }
    graph.geometry_items.insert(id.clone(), item);
    Some(id)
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
        .or_else(|| infer_shape_kind_with_graph(usage, graph))?;
    let source_type = shape_source_type(usage).unwrap_or_else(|| default_shape_name(shape_kind));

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
    let mut parameters = GeometryParameters::default();

    if let Some((ctor_kind, args)) = ctor_info {
        let positional_keys = positional_dimension_keys(ctor_kind);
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
                apply_geometry_dim_kv(
                    &k,
                    um,
                    &mut GeometryDimensionMutation {
                        length_um: &mut length_um,
                        width_um: &mut width_um,
                        height_um: &mut height_um,
                        radius_um: &mut radius_um,
                        position_um: &mut position_um,
                        parameters: &mut parameters,
                    },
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
                apply_geometry_dim_kv(
                    &key,
                    um,
                    &mut GeometryDimensionMutation {
                        length_um: &mut length_um,
                        width_um: &mut width_um,
                        height_um: &mut height_um,
                        radius_um: &mut radius_um,
                        position_um: &mut position_um,
                        parameters: &mut parameters,
                    },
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

    apply_shape_defaults(shape_kind, &mut parameters);
    derive_shape_parameters(shape_kind, radius_um, &mut parameters);
    let topology = extract_shape_topology(usage);

    let mut item = GeometryItem {
        id: id.clone(),
        owner_id: owner.clone(),
        name,
        shape_kind,
        source_type,
        length_um,
        width_um,
        height_um,
        radius_um,
        position_um,
        rotation_micro: identity_rotation_micro(),
        box_corner_origin: shape_kind.is_box_like(),
        is_definition_template: is_template,
        csg_role: CsgRole::Solid,
        raw_dimensions,
        parameters,
        topology,
        span,
    };
    if let Some((type_id, _)) = first_type_ref(usage) {
        if let Some(template) = geometry_template_for_type(&type_id, graph) {
            item.inherit_dimensions_from(&template);
        }
    }
    graph.geometry_items.insert(id.clone(), item);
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
