use crate::ast_util::{
    detect_feature_origin, end_target_display, extract_doc_from_members,
    extract_multiplicity_count, first_type_ref, format_expr, format_owned_part_feature,
    map_direction, target_ref_display, target_ref_to_element_id, usage_name,
};
use crate::extract::metadata::{
    extract_metadata_usage, extract_prefix_metadata, has_prefix_keyword,
    insert_metadata_element_if_anchored, meta_short,
};
use std::collections::BTreeMap;
use syssur_model::{
    AttributeUsage, ConnectionEdge, DefinitionGraph, ElementId, FeatureOrigin, GeometryItem,
    PortDirection, PortUsage, RelationshipKind, ShapeKind, Span, TradeStudyAlternative,
    TradeStudyNode, PartUsage,
};
use sysmlv2_syntax::ast::{FeatureSpecialization, Member, MemberKind, Usage, UsageDetail, UsageKind};

pub(crate) fn build_part_usage(
    file: &str,
    parent_id: &ElementId,
    usage: &Usage,
    span: Span,
    graph: &mut DefinitionGraph,
) -> Option<PartUsage> {
    let origin = detect_feature_origin(usage);
    let name = usage_name(usage).or_else(|| match &origin {
        FeatureOrigin::Redefined(target) => Some(target.short_name().to_string()),
        FeatureOrigin::Subsetted(target) => Some(target.short_name().to_string()),
        _ => None,
    })?;

    let id = parent_id.child(&name);
    let type_def = first_type_ref(usage).map(|(t, _)| t);
    let multiplicity = usage
        .declaration
        .multiplicity
        .as_deref()
        .and_then(extract_multiplicity_count);

    let mut nested_parts = Vec::new();
    let mut ports = Vec::new();
    let mut attributes = Vec::new();
    let mut owned_features = Vec::new();
    if let Some(body) = &usage.body {
        for member in body {
            let mspan = Span::new(file, member.span.start as usize, member.span.end as usize);
            if let MemberKind::Usage(child) = &member.kind {
                if child.kind == UsageKind::Part {
                    if let Some(np) = build_part_usage(file, &id, child, mspan.clone(), graph) {
                        extract_prefix_metadata(&child.prefix.metadata, &np.id, &mspan, graph);
                        nested_parts.push(np);
                    }
                } else if child.kind == UsageKind::Port {
                    let pd = first_type_ref(child);
                    let pname = usage_name(child).unwrap_or_else(|| "port".into());
                    let port_id = id.child(&pname);
                    extract_prefix_metadata(&child.prefix.metadata, &port_id, &mspan, graph);
                    ports.push(PortUsage {
                        id: port_id,
                        name: pname,
                        port_def: pd.as_ref().map(|(t, _)| t.clone()),
                        is_conjugated: pd.as_ref().is_some_and(|(_, conj)| *conj),
                        direction: child
                            .prefix
                            .direction
                            .map(map_direction)
                            .unwrap_or(PortDirection::InOut),
                        origin: detect_feature_origin(child),
                        span: mspan,
                    });
                } else if child.kind == UsageKind::Attribute {
                    if let Some(attr) = build_attribute_usage(&id, child, mspan.clone()) {
                        extract_prefix_metadata(&child.prefix.metadata, &attr.id, &mspan, graph);
                        attributes.push(attr);
                    }
                } else if child.kind == UsageKind::Metadata {
                    extract_metadata_usage(&id, child, mspan.clone(), graph);
                    insert_metadata_element_if_anchored(&id, child, mspan, graph);
                } else if matches!(
                    child.kind,
                    UsageKind::Item | UsageKind::Occurrence | UsageKind::Default
                ) {
                    extract_geometry_from_usage(file, &id, child, mspan, graph);
                    if let Some(lbl) = format_owned_part_feature(child) {
                        owned_features.push(lbl);
                    }
                } else if matches!(
                    child.kind,
                    UsageKind::Ref
                        | UsageKind::Event
                        | UsageKind::AssertConstraint
                        | UsageKind::Exhibit
                        | UsageKind::Perform
                        | UsageKind::Extended
                ) {
                    if let Some(lbl) = format_owned_part_feature(child) {
                        owned_features.push(lbl);
                    }
                }
            }
        }
    }

    Some(PartUsage {
        id,
        name,
        type_def,
        multiplicity,
        origin,
        ports,
        nested_parts,
        attributes,
        owned_features,
        span,
    })
}

pub(crate) fn build_attribute_usage(
    parent_id: &ElementId,
    usage: &Usage,
    span: Span,
) -> Option<AttributeUsage> {
    let origin = detect_feature_origin(usage);
    let name = usage_name(usage).or_else(|| match &origin {
        FeatureOrigin::Redefined(target) => Some(target.short_name().to_string()),
        FeatureOrigin::Subsetted(target) => Some(target.short_name().to_string()),
        _ => None,
    })?;
    let type_name = first_type_ref(usage)
        .map(|(id, _)| id.0)
        .or_else(|| {
            usage.declaration.specializations.iter().find_map(|s| match s {
                FeatureSpecialization::Subsets(targets) => targets
                    .first()
                    .and_then(target_ref_to_element_id)
                    .map(|id| format!(":> {}", id.0)),
                _ => None,
            })
        });
    let value_expr = usage.value.as_ref().map(|v| format_expr(&v.expr));
    Some(AttributeUsage {
        id: parent_id.child(&name),
        name,
        type_name,
        value_expr,
        origin,
        span,
    })
}

pub(crate) fn build_port_usage(
    parent_id: &ElementId,
    usage: &Usage,
    span: Span,
    graph: &DefinitionGraph,
) -> Option<PortUsage> {
    let name = usage_name(usage)?;
    let type_info = first_type_ref(usage);
    let is_conjugated = type_info.as_ref().is_some_and(|(_, c)| *c);
    let port_def = type_info.map(|(id, _)| id);

    let direction = if let Some(explicit_dir) = usage.prefix.direction {
        map_direction(explicit_dir).effective_direction(is_conjugated)
    } else if let Some(ref pd_id) = port_def {
        if let Some(pd) = graph.resolve_port_def(pd_id) {
            pd.direction.effective_direction(is_conjugated)
        } else {
            PortDirection::InOut
        }
    } else {
        PortDirection::InOut
    };

    Some(PortUsage {
        id: parent_id.child(&name),
        name,
        port_def,
        is_conjugated,
        direction,
        origin: detect_feature_origin(usage),
        span,
    })
}


pub(crate) fn connection_kind_for_usage(usage: &Usage, interface_def: Option<&ElementId>) -> RelationshipKind {
    if has_prefix_keyword(usage, "derivation")
        || interface_def
            .is_some_and(|id| meta_short(id.as_str()).to_ascii_lowercase().contains("derivation"))
    {
        return RelationshipKind::Derivation;
    }
    if has_prefix_keyword(usage, "causation")
        || has_prefix_keyword(usage, "multicausation")
        || interface_def.is_some_and(|id| {
            let l = meta_short(id.as_str()).to_ascii_lowercase();
            l.contains("causation") || l.contains("cause")
        })
    {
        return RelationshipKind::Causation;
    }
    match usage.kind {
        UsageKind::Interface => RelationshipKind::Interface,
        UsageKind::Allocation => RelationshipKind::Allocate,
        _ => RelationshipKind::Connection,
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
        let lower = cand.to_ascii_lowercase();
        if lower == "box" || lower == "cuboid" || lower == "rectangularcuboid" {
            return Some(ShapeKind::Box);
        } else if lower == "cylinder" || lower == "rightcircularcylinder" {
            return Some(ShapeKind::Cylinder);
        } else if lower == "cone" || lower == "rightcircularcone" {
            return Some(ShapeKind::Cone);
        } else if lower == "sphere" {
            return Some(ShapeKind::Sphere);
        } else if lower == "spatialitem"
            || lower == "shape"
            || lower == "envelopingshapes"
            || lower == "shapeitem"
        {
            return Some(ShapeKind::SpatialItem);
        }
    }
    None
}

pub(crate) fn extract_geometry_from_usage(
    _file: &str,
    owner: &ElementId,
    usage: &Usage,
    span: Span,
    graph: &mut DefinitionGraph,
) {
    let Some(shape_kind) = infer_shape_kind(usage) else {
        return;
    };
    let name = usage_name(usage).unwrap_or_else(|| match shape_kind {
        ShapeKind::Box => "box".to_string(),
        ShapeKind::Cylinder => "cylinder".to_string(),
        ShapeKind::Cone => "cone".to_string(),
        ShapeKind::Sphere => "sphere".to_string(),
        ShapeKind::SpatialItem => "spatialItem".to_string(),
    });
    let id = if owner.as_str().is_empty() {
        ElementId::new(&name)
    } else {
        owner.child(&name)
    };

    let mut length_um = None;
    let mut width_um = None;
    let mut height_um = None;
    let mut radius_um = None;
    let mut position_um = [0i64; 3];
    let mut raw_dimensions = BTreeMap::new();

    if let Some(body) = &usage.body {
        for m in body {
            let MemberKind::Usage(dim_u) = &m.kind else {
                continue;
            };
            let dim_key = dim_u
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
                .or_else(|| usage_name(dim_u));
            let Some(key) = dim_key else {
                continue;
            };
            let Some(val) = &dim_u.value else {
                continue;
            };
            let expr_str = format_expr(&val.expr);
            raw_dimensions.insert(key.clone(), expr_str.clone());
            if let Some(um) = crate::units::parse_length_to_micrometers(&expr_str) {
                match key.to_ascii_lowercase().as_str() {
                    "length" | "depth" | "dx" => length_um = Some(um),
                    "width" | "breadth" | "dy" => width_um = Some(um),
                    "height" | "dz" => height_um = Some(um),
                    "radius" | "r" => radius_um = Some(um),
                    "diameter" | "d" => radius_um = Some(um / 2),
                    "x" | "posx" => position_um[0] = um,
                    "y" | "posy" => position_um[1] = um,
                    "z" | "posz" => position_um[2] = um,
                    _ => {}
                }
            }
        }
    }

    graph.geometry_items.insert(
        id.clone(),
        GeometryItem {
            id,
            owner_id: owner.clone(),
            name,
            shape_kind,
            length_um,
            width_um,
            height_um,
            radius_um,
            position_um,
            raw_dimensions,
            span,
        },
    );
}

pub(crate) fn collect_part_attrs_flat(body: &[Member], prefix: &str, out: &mut BTreeMap<String, String>) {
    for m in body {
        let MemberKind::Usage(u) = &m.kind else {
            continue;
        };
        if u.kind == UsageKind::Part {
            let sub_name = usage_name(u).or_else(|| match detect_feature_origin(u) {
                FeatureOrigin::Redefined(t) | FeatureOrigin::Subsetted(t) => {
                    Some(t.short_name().to_string())
                }
                _ => None,
            });
            if let (Some(sn), Some(sub_body)) = (sub_name, &u.body) {
                let next_prefix = if prefix.is_empty() {
                    sn
                } else {
                    format!("{prefix}.{sn}")
                };
                collect_part_attrs_flat(sub_body, &next_prefix, out);
            }
        } else if matches!(u.kind, UsageKind::Attribute | UsageKind::Default) {
            let attr_name = usage_name(u).or_else(|| match detect_feature_origin(u) {
                FeatureOrigin::Redefined(t) | FeatureOrigin::Subsetted(t) => {
                    Some(t.short_name().to_string())
                }
                _ => None,
            });
            if let Some(an) = attr_name {
                let key = if prefix.is_empty() {
                    an
                } else {
                    format!("{prefix}.{an}")
                };
                if let Some(val) = &u.value {
                    out.insert(key, format_expr(&val.expr));
                }
            }
        }
    }
}

pub(crate) fn extract_trade_study(
    file: &str,
    id: &ElementId,
    name: &str,
    type_ref: Option<&ElementId>,
    body: Option<&[Member]>,
    span: Span,
    graph: &mut DefinitionGraph,
) {
    let is_trade_study = type_ref.is_some_and(|t| {
        t.short_name().eq_ignore_ascii_case("TradeStudy")
            || t.short_name().to_ascii_lowercase().contains("tradestudy")
    });
    if !is_trade_study {
        return;
    }
    let Some(members) = body else {
        return;
    };

    let mut objective: Option<String> = None;
    let mut subject: Option<String> = None;
    let mut alternatives: Vec<TradeStudyAlternative> = Vec::new();
    let mut selected_alternative: Option<String> = None;

    for m in members {
        let mspan = Span::new(file, m.span.start as usize, m.span.end as usize);
        match &m.kind {
            MemberKind::Subject(u) => {
                if subject.is_none() {
                    subject = usage_name(u).or_else(|| {
                        first_type_ref(u).map(|(t, _)| t.short_name().to_string())
                    });
                }
            }
            MemberKind::Objective(o) => {
                objective = first_type_ref(o)
                    .map(|(t, _)| t.short_name().to_string())
                    .or_else(|| usage_name(o))
                    .or_else(|| extract_doc_from_members(o.body.as_deref()));
            }
            MemberKind::Return(r) => {
                selected_alternative = usage_name(r).or_else(|| {
                    first_type_ref(r).map(|(t, _)| t.short_name().to_string())
                });
            }
            MemberKind::Usage(u) if u.kind == UsageKind::Part => {
                if let Some(alt_name) = usage_name(u) {
                    let alt_id = id.child(&alt_name);
                    let mut attributes = BTreeMap::new();
                    if let Some(alt_body) = &u.body {
                        collect_part_attrs_flat(alt_body, "", &mut attributes);
                    }
                    alternatives.push(TradeStudyAlternative {
                        id: alt_id,
                        name: alt_name,
                        attributes,
                        span: mspan,
                    });
                }
            }
            _ => {}
        }
    }

    graph.trade_studies.insert(
        id.clone(),
        TradeStudyNode {
            id: id.clone(),
            name: name.to_string(),
            objective,
            subject,
            alternatives,
            selected_alternative,
            span,
        },
    );
}


pub(crate) fn build_connection_edges(
    owner_scope: &ElementId,
    usage: &Usage,
    span: Span,
) -> Vec<ConnectionEdge> {
    let name = usage_name(usage);
    let id = owner_scope.child(name.as_deref().unwrap_or("conn"));
    let interface_def = first_type_ref(usage).map(|(id, _)| id);

    match &usage.detail {
        UsageDetail::Connector { ends } if ends.len() >= 2 => {
            let kind = connection_kind_for_usage(usage, interface_def.as_ref());
            let src = target_ref_display(&ends[0].target);
            ends[1..]
                .iter()
                .enumerate()
                .map(|(i, end)| ConnectionEdge {
                    id: if i == 0 {
                        id.clone()
                    } else {
                        ElementId::new(format!("{}_end{}", id, i + 1))
                    },
                    name: name.clone(),
                    kind,
                    interface_def: interface_def.clone(),
                    owner_scope: owner_scope.clone(),
                    source_path: src.clone(),
                    target_path: target_ref_display(&end.target),
                    span: span.clone(),
                })
                .collect()
        }
        UsageDetail::Binding { ends } if ends.len() >= 2 => vec![ConnectionEdge {
            id,
            name,
            kind: RelationshipKind::Binding,
            interface_def,
            owner_scope: owner_scope.clone(),
            source_path: target_ref_display(&ends[0].target),
            target_path: target_ref_display(&ends[1].target),
            span,
        }],
        UsageDetail::Flow {
            source: Some(src),
            target: Some(dst),
            payload,
        } => {
            let payload_lbl = payload.as_ref().and_then(|p| {
                p.specializations.iter().find_map(|s| match s {
                    FeatureSpecialization::TypedBy(refs) => refs
                        .first()
                        .and_then(|r| target_ref_to_element_id(&r.target))
                        .map(|t| t.short_name().to_string()),
                    _ => None,
                })
            });
            let kind = if usage.kind == UsageKind::SuccessionFlow {
                RelationshipKind::SuccessionFlow
            } else {
                RelationshipKind::Flow
            };
            vec![ConnectionEdge {
                id,
                name: name.or(payload_lbl),
                kind,
                interface_def,
                owner_scope: owner_scope.clone(),
                source_path: target_ref_display(&src.target),
                target_path: target_ref_display(&dst.target),
                span,
            }]
        }
        _ => {
            // Handle body-end syntax: `#derivation connection { end #original ::> a; end #derive ::> b; }`
            // or `#causation connection { end #cause ::> a; end #effect ::> b; }`.
            let Some(body) = &usage.body else {
                return Vec::new();
            };
            let mut sources = Vec::new();
            let mut targets = Vec::new();
            let mut generic_ends = Vec::new();
            for m in body {
                let MemberKind::Usage(end_u) = &m.kind else {
                    continue;
                };
                if !end_u.prefix.is_end {
                    continue;
                }
                let Some(path) = end_target_display(end_u) else {
                    continue;
                };
                if has_prefix_keyword(end_u, "original") || has_prefix_keyword(end_u, "cause") {
                    sources.push(path);
                } else if has_prefix_keyword(end_u, "derive")
                    || has_prefix_keyword(end_u, "derived")
                    || has_prefix_keyword(end_u, "effect")
                {
                    targets.push(path);
                } else {
                    generic_ends.push(path);
                }
            }
            if sources.is_empty() && targets.is_empty() && generic_ends.len() >= 2 {
                sources.push(generic_ends.remove(0));
                targets.extend(generic_ends);
            } else if sources.is_empty() && !generic_ends.is_empty() {
                sources.push(generic_ends.remove(0));
            } else if targets.is_empty() && !generic_ends.is_empty() {
                targets.extend(generic_ends);
            }

            let kind = connection_kind_for_usage(usage, interface_def.as_ref());
            let mut edges = Vec::new();
            for (si, src) in sources.iter().enumerate() {
                for (ti, dst) in targets.iter().enumerate() {
                    let edge_id = if si == 0 && ti == 0 {
                        id.clone()
                    } else {
                        ElementId::new(format!("{}_{}_{}", id.as_str(), si, ti))
                    };
                    edges.push(ConnectionEdge {
                        id: edge_id,
                        name: name.clone(),
                        kind,
                        interface_def: interface_def.clone(),
                        owner_scope: owner_scope.clone(),
                        source_path: src.clone(),
                        target_path: dst.clone(),
                        span: span.clone(),
                    });
                }
            }
            edges
        }
    }
}


