use super::*;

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

fn materialize_item_shape_templates(
    file: &str,
    scope_id: Option<&ElementId>,
    members: &[Member],
    graph: &mut DefinitionGraph,
) {
    for member in members {
        match &member.kind {
            MemberKind::Package(package) => {
                let Some(body) = &package.body else {
                    continue;
                };
                let name = package
                    .id
                    .name
                    .as_ref()
                    .or(package.id.short_name.as_ref())
                    .map(|name| name.value.clone())
                    .unwrap_or_else(|| "<anonymous>".to_string());
                let package_id = scope_id
                    .map(|scope| scope.child(&name))
                    .unwrap_or_else(|| ElementId::new(&name));
                materialize_item_shape_templates(file, Some(&package_id), body, graph);
            }
            MemberKind::Definition(definition) => {
                let Some(name) = definition
                    .id
                    .name
                    .as_ref()
                    .or(definition.id.short_name.as_ref())
                    .map(|name| name.value.clone())
                else {
                    continue;
                };
                let definition_id = scope_id
                    .map(|scope| scope.child(&name))
                    .unwrap_or_else(|| ElementId::new(&name));
                if definition.kind == DefKind::Item {
                    extract_geometry_from_definition(file, &definition_id, definition, graph);
                }
                if let Some(body) = &definition.body {
                    materialize_item_shape_templates(file, Some(&definition_id), body, graph);
                }
            }
            MemberKind::Usage(usage) => {
                if let Some(body) = &usage.body {
                    let child_scope = usage_name(usage)
                        .map(|name| {
                            scope_id
                                .map(|scope| scope.child(&name))
                                .unwrap_or_else(|| ElementId::new(&name))
                        })
                        .or_else(|| scope_id.cloned());
                    materialize_item_shape_templates(file, child_scope.as_ref(), body, graph);
                }
            }
            _ => {}
        }
    }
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
                        } else if infer_shape_kind_with_graph(cu, graph).is_some()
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
                                if g.shape_kind.is_box_like() {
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
    for _pass in 0..4 {
        for (file, unit) in parsed_units {
            materialize_item_shape_templates(file, None, &unit.members, graph);
        }
    }
    let existing_geometry: Vec<_> = graph.geometry_items.values().cloned().collect();
    for item in graph.geometry_items.values_mut() {
        let source_id = ElementId::new(item.source_type.as_str());
        let exact = existing_geometry.iter().find(|candidate| {
            candidate.id != item.id
                && candidate.is_definition_template
                && candidate.owner_id == source_id
        });
        let template = exact.or_else(|| {
            let mut short_matches = existing_geometry.iter().filter(|candidate| {
                candidate.id != item.id
                    && candidate.is_definition_template
                    && candidate.owner_id.short_name() == source_id.short_name()
            });
            let candidate = short_matches.next()?;
            short_matches.next().is_none().then_some(candidate)
        });
        if let Some(template) = template {
            item.inherit_dimensions_from(template);
        }
    }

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
        let is_shape_type_template = g.source_type == g.owner_id.as_str();
        g.is_definition_template = is_shape_type_template || is_instantiated_tpl || is_copied_src;
    }
}
