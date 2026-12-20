pub(crate) mod behavior;
pub(crate) mod geometry;
pub(crate) mod metadata;
pub(crate) mod projection;
pub(crate) mod requirements;
pub(crate) mod resolve;
pub(crate) mod structure;
pub(crate) mod views;

use crate::ast_util::{
    def_modifiers, end_target_display, extract_doc_from_members, extract_usage_ref_target,
    extract_usage_specializes, first_type_ref, format_expr, format_owned_part_feature,
    format_param_usage, format_req_constraint_line, map_def_kind, map_direction, map_usage_kind,
    target_ref_to_element_id, usage_modifiers, usage_name,
};
use crate::extract::behavior::{extract_action_body, extract_sequence_body, extract_state_body};
use crate::extract::geometry::extract_geometry_from_usage;
use crate::extract::metadata::{
    all_custom_keywords, extract_metadata_usage, extract_nested_metadata_from_body,
    extract_prefix_metadata, extract_semantic_metadata_def, insert_metadata_element_if_anchored,
};
use crate::extract::requirements::{
    collect_nested_part_satisfies, extract_body_verifications, extract_requirement_body,
    extract_satisfy_usage, extract_verify_usage,
};
use crate::extract::structure::{
    build_attribute_usage, build_connection_edges, build_part_usage, build_port_usage,
    extract_trade_study,
};
use crate::extract::views::{
    expr_to_filter_expr, extract_view_base_views, insert_view_def, ViewDefInsert,
};
use sysmlv2_syntax::ast::{
    DefKind, Definition, FeatureSpecialization, Member, MemberKind, RequirementConstraintKind,
    Usage, UsageKind, Visibility,
};
use syssur_model::{
    ActionNode, ActionNodeKind, ConnectionEdge, DefinitionGraph, ElementId, FilterExpr,
    PackageImport, PackageNode, PartDef, PortDef, PortDirection, RelationshipKind, RequirementNode,
    SequenceNode, Span, StateNode, SysmlElement, SysmlElementKind,
};

pub(crate) fn extract_members(
    file: &str,
    scope: Option<&ElementId>,
    enclosing_part_def: Option<&ElementId>,
    members: &[Member],
    graph: &mut DefinitionGraph,
) {
    for member in members {
        let span = Span::new(file, member.span.start as usize, member.span.end as usize);
        match &member.kind {
            MemberKind::Package(pkg) => {
                let name = pkg
                    .id
                    .name
                    .as_ref()
                    .or(pkg.id.short_name.as_ref())
                    .map(|n| n.value.clone())
                    .unwrap_or_else(|| "<anonymous>".to_string());
                let pkg_id = match scope {
                    Some(parent) => parent.child(&name),
                    None => ElementId::new(&name),
                };

                let mut imports = Vec::new();
                let mut import_entries = Vec::new();
                let mut filter_exprs = Vec::new();
                if let Some(body) = &pkg.body {
                    for child in body {
                        match &child.kind {
                            MemberKind::Import(imp) => {
                                let target_raw = imp.target.to_display_string();
                                let mut target = target_raw.clone();
                                if imp.is_recursive {
                                    target.push_str("::**");
                                } else if imp.is_namespace {
                                    target.push_str("::*");
                                }
                                let imp_filters: Vec<FilterExpr> =
                                    imp.filters.iter().map(expr_to_filter_expr).collect();
                                if !imp_filters.is_empty() {
                                    let rendered_filters: Vec<String> =
                                        imp.filters.iter().map(format_expr).collect();
                                    target.push('[');
                                    target.push_str(&rendered_filters.join("]["));
                                    target.push(']');
                                }
                                imports.push(target);
                                import_entries.push(PackageImport {
                                    target: target_raw,
                                    is_private: matches!(
                                        child.visibility,
                                        Some(Visibility::Private)
                                    ),
                                    is_namespace: imp.is_namespace,
                                    is_recursive: imp.is_recursive,
                                    filter_exprs: imp_filters,
                                });
                            }
                            MemberKind::Filter(expr) => {
                                filter_exprs.push(expr_to_filter_expr(expr));
                            }
                            _ => {}
                        }
                    }
                    extract_members(file, Some(&pkg_id), None, body, graph);
                }

                extract_prefix_metadata(&pkg.metadata, &pkg_id, &span, graph);
                graph.packages.insert(
                    pkg_id.clone(),
                    PackageNode {
                        id: pkg_id,
                        name,
                        is_library: pkg.is_library,
                        is_standard: pkg.is_standard,
                        imports,
                        import_entries,
                        filter_exprs,
                        filtered_members: Vec::new(),
                        span,
                    },
                );
            }
            MemberKind::Definition(def) => {
                extract_definition(file, scope, member.visibility, def, span, graph);
            }
            MemberKind::Usage(usage) => {
                if let Some(parent_def_id) = enclosing_part_def {
                    attach_usage_to_part_def(file, scope, parent_def_id, usage, span, graph);
                } else {
                    extract_top_level_usage(file, scope, member.visibility, usage, span, graph);
                }
            }
            MemberKind::Dependency(dep) => {
                let owner = scope.cloned().unwrap_or_else(|| ElementId::new(""));
                let name = dep
                    .id
                    .name
                    .as_ref()
                    .or(dep.id.short_name.as_ref())
                    .map(|n| n.value.clone());
                let is_refinement = dep.metadata.iter().any(|m| {
                    let s = m.to_display_string();
                    s.rsplit("::")
                        .next()
                        .unwrap_or(&s)
                        .eq_ignore_ascii_case("refinement")
                });
                let dep_kind = if is_refinement {
                    RelationshipKind::Refinement
                } else {
                    RelationshipKind::Dependency
                };
                for client in &dep.clients {
                    for supplier in &dep.suppliers {
                        let id = owner.child(name.as_deref().unwrap_or("dep"));
                        extract_prefix_metadata(&dep.metadata, &id, &span, graph);
                        graph.connections.push(ConnectionEdge {
                            id,
                            name: name.clone(),
                            kind: dep_kind,
                            interface_def: None,
                            owner_scope: owner.clone(),
                            source_path: client.to_display_string(),
                            target_path: supplier.to_display_string(),
                            span: span.clone(),
                        });
                    }
                }
            }
            MemberKind::Comment(c) => {
                let is_anonymous = c.id.name.is_none() && c.id.short_name.is_none();
                let name =
                    c.id.name
                        .as_ref()
                        .or(c.id.short_name.as_ref())
                        .map(|n| n.value.clone())
                        .unwrap_or_else(|| format!("comment_{}", span.start));
                let id = scope
                    .map(|p| p.child(&name))
                    .unwrap_or_else(|| ElementId::new(&name));
                let annotated_elements = c
                    .about
                    .iter()
                    .map(|qn| ElementId::new(qn.to_display_string()))
                    .collect();
                graph.generic_elements.insert(
                    id.clone(),
                    SysmlElement {
                        id,
                        name,
                        kind: SysmlElementKind::Comment,
                        is_def: false,
                        short_id: c.id.short_name.as_ref().map(|n| n.value.clone()),
                        type_ref: None,
                        specializes: vec![],
                        doc: Some(c.body.trim().to_string()),
                        is_anonymous,
                        annotated_elements,
                        locale: c.locale.clone(),
                        language: None,
                        custom_keyword: None,
                        custom_keywords: vec![],
                        members: vec![],
                        result_expr: None,
                        span,
                    },
                );
            }
            MemberKind::Alias(a) => {
                let name =
                    a.id.name
                        .as_ref()
                        .or(a.id.short_name.as_ref())
                        .map(|n| n.value.clone())
                        .unwrap_or_else(|| a.target.to_display_string());
                let id = scope
                    .map(|p| p.child(&name))
                    .unwrap_or_else(|| ElementId::new(&name));
                graph.generic_elements.insert(
                    id.clone(),
                    SysmlElement {
                        id,
                        name,
                        kind: SysmlElementKind::Alias,
                        is_def: false,
                        short_id: a.id.short_name.as_ref().map(|n| n.value.clone()),
                        type_ref: Some(ElementId::new(a.target.to_display_string())),
                        specializes: vec![],
                        doc: None,
                        is_anonymous: false,
                        annotated_elements: vec![],
                        locale: None,
                        language: None,
                        custom_keyword: None,
                        custom_keywords: vec![],
                        members: vec![],
                        result_expr: None,
                        span,
                    },
                );
            }
            MemberKind::Filter(expr) => {
                let id = scope
                    .map(|p| p.child(&format!("filter_{}", span.start)))
                    .unwrap_or_else(|| ElementId::new(format!("filter_{}", span.start)));
                graph.generic_elements.insert(
                    id.clone(),
                    SysmlElement {
                        id,
                        name: format!("filter {}", format_expr(expr)),
                        kind: SysmlElementKind::Filter,
                        is_def: false,
                        short_id: None,
                        type_ref: None,
                        specializes: vec![],
                        doc: Some(format_expr(expr)),
                        is_anonymous: false,
                        annotated_elements: vec![],
                        locale: None,
                        language: None,
                        custom_keyword: None,
                        custom_keywords: vec![],
                        members: vec![],
                        result_expr: None,
                        span,
                    },
                );
            }
            MemberKind::TextualRep(rep) => {
                let is_anonymous = rep.id.name.is_none() && rep.id.short_name.is_none();
                let name = rep
                    .id
                    .name
                    .as_ref()
                    .or(rep.id.short_name.as_ref())
                    .map(|n| n.value.clone())
                    .unwrap_or_else(|| format!("rep_{}", rep.language));
                let id = scope
                    .map(|p| p.child(&name))
                    .unwrap_or_else(|| ElementId::new(&name));
                graph.generic_elements.insert(
                    id.clone(),
                    SysmlElement {
                        id,
                        name,
                        kind: SysmlElementKind::TextualRep,
                        is_def: false,
                        short_id: rep.id.short_name.as_ref().map(|n| n.value.clone()),
                        type_ref: None,
                        specializes: vec![],
                        doc: Some(rep.body.trim().to_string()),
                        is_anonymous,
                        annotated_elements: vec![],
                        locale: None,
                        language: Some(rep.language.clone()),
                        custom_keyword: None,
                        custom_keywords: vec![],
                        members: vec![],
                        result_expr: None,
                        span,
                    },
                );
            }
            MemberKind::RequirementVerification(u) => {
                extract_verify_usage(scope, u, span, graph);
            }
            MemberKind::Import(_)
            | MemberKind::Doc(_)
            | MemberKind::InitialNode(_)
            | MemberKind::Subject(_)
            | MemberKind::Actor(_)
            | MemberKind::Stakeholder(_)
            | MemberKind::Objective(_)
            | MemberKind::RequirementConstraint { .. }
            | MemberKind::FramedConcern(_)
            | MemberKind::StateSubaction { .. }
            | MemberKind::Expose(_)
            | MemberKind::Render(_)
            | MemberKind::Return(_)
            | MemberKind::Result(_)
            | MemberKind::Relationship(_)
            | MemberKind::MultiplicityDecl(_) => {
                // Handled by owning definition/usage extractors or non-graphical at root scope.
            }
        }
    }
}

pub(crate) fn extract_definition(
    file: &str,
    scope: Option<&ElementId>,
    vis: Option<Visibility>,
    def: &Definition,
    span: Span,
    graph: &mut DefinitionGraph,
) {
    let Some(name_node) = def.id.name.as_ref().or(def.id.short_name.as_ref()) else {
        return;
    };
    let name = name_node.value.clone();
    let def_id = match scope {
        Some(parent) => parent.child(&name),
        None => ElementId::new(&name),
    };
    graph
        .element_modifiers
        .insert(def_id.clone(), def_modifiers(vis, def));
    extract_prefix_metadata(&def.prefix.metadata, &def_id, &span, graph);

    match def.kind {
        DefKind::Part => {
            let specializes = def
                .specializes
                .iter()
                .filter_map(target_ref_to_element_id)
                .collect();
            let mut part_def = PartDef {
                id: def_id.clone(),
                name,
                specializes,
                ports: Vec::new(),
                parts: Vec::new(),
                attributes: Vec::new(),
                attribute_usages: Vec::new(),
                owned_features: Vec::new(),
                doc: extract_doc_from_members(def.body.as_deref()),
                span,
            };

            if let Some(body) = &def.body {
                for member in body {
                    let mspan =
                        Span::new(file, member.span.start as usize, member.span.end as usize);
                    match &member.kind {
                        MemberKind::Usage(usage) => match usage.kind {
                            UsageKind::Part => {
                                if let Some(pu) =
                                    build_part_usage(file, &def_id, usage, mspan, graph)
                                {
                                    collect_nested_part_satisfies(
                                        file,
                                        &pu.id,
                                        usage.body.as_deref(),
                                        graph,
                                    );
                                    part_def.parts.push(pu);
                                }
                            }
                            UsageKind::Port => {
                                if let Some(port) =
                                    build_port_usage(&def_id, usage, mspan.clone(), graph)
                                {
                                    extract_prefix_metadata(
                                        &usage.prefix.metadata,
                                        &port.id,
                                        &mspan,
                                        graph,
                                    );
                                    part_def.ports.push(port);
                                }
                            }
                            UsageKind::Attribute => {
                                if let Some(attr) =
                                    build_attribute_usage(&def_id, usage, mspan.clone())
                                {
                                    let amods = crate::ast_util::usage_modifiers(None, usage);
                                    if amods.is_variation || amods.is_variant {
                                        graph.element_modifiers.insert(attr.id.clone(), amods);
                                    }
                                    extract_prefix_metadata(
                                        &usage.prefix.metadata,
                                        &attr.id,
                                        &mspan,
                                        graph,
                                    );
                                    part_def.attributes.push(attr.display_label());
                                    part_def.attribute_usages.push(attr);
                                }
                            }
                            UsageKind::Metadata => {
                                extract_metadata_usage(&def_id, usage, mspan.clone(), graph);
                                insert_metadata_element_if_anchored(&def_id, usage, mspan, graph);
                            }
                            UsageKind::Item | UsageKind::Occurrence | UsageKind::Default => {
                                extract_geometry_from_usage(
                                    &def_id,
                                    usage,
                                    mspan.clone(),
                                    true,
                                    graph,
                                );
                                if usage.prefix.portion.is_some()
                                    || usage.kind == UsageKind::Occurrence
                                {
                                    extract_generic_body_members(
                                        file,
                                        &def_id,
                                        std::slice::from_ref(member),
                                        graph,
                                    );
                                }
                                if let Some(lbl) = format_owned_part_feature(usage) {
                                    part_def.owned_features.push(lbl);
                                }
                            }
                            UsageKind::Ref
                            | UsageKind::Event
                            | UsageKind::Constraint
                            | UsageKind::AssertConstraint => {
                                if let Some(mut lbl) = format_owned_part_feature(usage) {
                                    if matches!(
                                        usage.kind,
                                        UsageKind::Constraint | UsageKind::AssertConstraint
                                    ) {
                                        if let Some(body_expr) =
                                            usage.body.as_deref().and_then(|ms| {
                                                ms.iter().find_map(|m| match &m.kind {
                                                    MemberKind::Result(e) => Some(format_expr(e)),
                                                    _ => None,
                                                })
                                            })
                                        {
                                            if !lbl.contains(&body_expr) {
                                                lbl = format!("{lbl} {{ {body_expr} }}");
                                            }
                                        }
                                    }
                                    part_def.owned_features.push(lbl);
                                }
                            }
                            UsageKind::Connection
                            | UsageKind::Interface
                            | UsageKind::Flow
                            | UsageKind::SuccessionFlow
                            | UsageKind::Allocation
                            | UsageKind::Binding
                            | UsageKind::Extended => {
                                let edges = build_connection_edges(&def_id, usage, mspan.clone());
                                if edges.is_empty() && usage.kind == UsageKind::Extended {
                                    if let Some(lbl) = format_owned_part_feature(usage) {
                                        part_def.owned_features.push(lbl);
                                    }
                                } else {
                                    for edge in &edges {
                                        extract_prefix_metadata(
                                            &usage.prefix.metadata,
                                            &edge.id,
                                            &mspan,
                                            graph,
                                        );
                                    }
                                    graph.connections.extend(edges);
                                }
                            }
                            UsageKind::Satisfy => {
                                extract_satisfy_usage(&def_id, usage, mspan, graph);
                            }
                            UsageKind::Exhibit | UsageKind::State => {
                                if let Some(lbl) = format_owned_part_feature(usage) {
                                    part_def.owned_features.push(lbl);
                                }
                                let state_target = usage_name(usage).or_else(|| {
                                    first_type_ref(usage)
                                        .map(|(id, _)| id.short_name().to_string())
                                        .or_else(|| {
                                            extract_usage_ref_target(usage)
                                                .map(|id| id.short_name().to_string())
                                        })
                                });
                                if let Some(sname) = state_target {
                                    let sid = def_id.child(&sname);
                                    extract_prefix_metadata(
                                        &usage.prefix.metadata,
                                        &sid,
                                        &mspan,
                                        graph,
                                    );
                                    extract_nested_metadata_from_body(
                                        &sid,
                                        usage.body.as_deref(),
                                        file,
                                        graph,
                                    );
                                    let doc = extract_doc_from_members(usage.body.as_deref());
                                    let type_def = first_type_ref(usage)
                                        .map(|(id, _)| id)
                                        .or_else(|| extract_usage_ref_target(usage));
                                    let st_body = extract_state_body(
                                        file,
                                        &sid,
                                        usage.body.as_deref(),
                                        graph,
                                    );
                                    graph.states.insert(
                                        sid.clone(),
                                        StateNode {
                                            id: sid,
                                            name: sname,
                                            is_def: false,
                                            type_def,
                                            specializes: extract_usage_specializes(usage),
                                            is_parallel: usage.is_parallel,
                                            entry_action: st_body.entry_action,
                                            do_action: st_body.do_action,
                                            exit_action: st_body.exit_action,
                                            owned_features: st_body.owned_features,
                                            doc,
                                            children: st_body.children,
                                            span: mspan,
                                        },
                                    );
                                }
                            }
                            UsageKind::Perform | UsageKind::Action => {
                                if let Some(lbl) = format_owned_part_feature(usage) {
                                    part_def.owned_features.push(lbl);
                                }
                                if usage.body.as_ref().is_some_and(|b| !b.is_empty()) {
                                    if let Some(aname) = usage_name(usage) {
                                        let aid = def_id.child(&aname);
                                        extract_prefix_metadata(
                                            &usage.prefix.metadata,
                                            &aid,
                                            &mspan,
                                            graph,
                                        );
                                        extract_nested_metadata_from_body(
                                            &aid,
                                            usage.body.as_deref(),
                                            file,
                                            graph,
                                        );
                                        let doc = extract_doc_from_members(usage.body.as_deref());
                                        let type_def = first_type_ref(usage).map(|(id, _)| id);
                                        let (children, params, return_param) = extract_action_body(
                                            file,
                                            &aid,
                                            usage.body.as_deref(),
                                            graph,
                                        );
                                        graph.actions.insert(
                                            aid.clone(),
                                            ActionNode {
                                                id: aid,
                                                name: aname,
                                                kind: if usage.kind == UsageKind::Perform {
                                                    ActionNodeKind::Perform
                                                } else {
                                                    ActionNodeKind::Action
                                                },
                                                is_def: false,
                                                type_def,
                                                specializes: vec![],
                                                params,
                                                detail: None,
                                                return_param,
                                                doc,
                                                children,
                                                span: mspan,
                                            },
                                        );
                                    }
                                }
                            }
                            UsageKind::Requirement
                            | UsageKind::Include
                            | UsageKind::Calc
                            | UsageKind::Analysis
                            | UsageKind::Verification
                            | UsageKind::UseCase => {
                                if let Some(lbl) = format_owned_part_feature(usage) {
                                    part_def.owned_features.push(lbl);
                                }
                                extract_top_level_usage(
                                    file,
                                    Some(&def_id),
                                    member.visibility,
                                    usage,
                                    mspan,
                                    graph,
                                );
                            }
                            _ => {}
                        },
                        MemberKind::Definition(nested_def) => {
                            extract_definition(
                                file,
                                Some(&def_id),
                                member.visibility,
                                nested_def,
                                mspan,
                                graph,
                            );
                        }
                        MemberKind::RequirementVerification(u) => {
                            extract_verify_usage(Some(&def_id), u, mspan, graph);
                        }
                        MemberKind::Comment(_)
                        | MemberKind::Alias(_)
                        | MemberKind::TextualRep(_)
                        | MemberKind::Dependency(_)
                        | MemberKind::Package(_) => {
                            extract_members(
                                file,
                                Some(&def_id),
                                Some(&def_id),
                                std::slice::from_ref(member),
                                graph,
                            );
                        }
                        MemberKind::Import(_)
                        | MemberKind::Doc(_)
                        | MemberKind::Filter(_)
                        | MemberKind::InitialNode(_)
                        | MemberKind::Subject(_)
                        | MemberKind::Actor(_)
                        | MemberKind::Stakeholder(_)
                        | MemberKind::Objective(_)
                        | MemberKind::RequirementConstraint { .. }
                        | MemberKind::FramedConcern(_)
                        | MemberKind::StateSubaction { .. }
                        | MemberKind::Expose(_)
                        | MemberKind::Render(_)
                        | MemberKind::Return(_)
                        | MemberKind::Result(_)
                        | MemberKind::Relationship(_)
                        | MemberKind::MultiplicityDecl(_) => {
                            // Handled separately (doc/metadata) or non-graphical inside part def.
                        }
                    }
                }
                let seq = extract_sequence_body(file, &def_id, body);
                let has_sequence = !seq.messages.is_empty()
                    || !seq.orders.is_empty()
                    || !seq.gates.is_empty()
                    || seq.lifelines.iter().any(|l| !l.events.is_empty());
                if has_sequence {
                    graph.sequences.insert(
                        def_id.clone(),
                        SequenceNode {
                            id: def_id.clone(),
                            name: part_def.name.clone(),
                            is_def: true,
                            doc: extract_doc_from_members(Some(body)),
                            lifelines: seq.lifelines,
                            messages: seq.messages,
                            orders: seq.orders,
                            gates: seq.gates,
                            span: part_def.span.clone(),
                        },
                    );
                }
            }
            graph.part_defs.insert(def_id, part_def);
        }
        DefKind::Port => {
            let mut direction = PortDirection::InOut;
            let mut item_type = None;
            let mut has_dir = false;
            let mut features = Vec::new();
            let mut nested_ports = Vec::new();
            if let Some(body) = &def.body {
                for member in body {
                    let mspan =
                        Span::new(file, member.span.start as usize, member.span.end as usize);
                    if let MemberKind::Usage(usage) = &member.kind {
                        if usage.kind == UsageKind::Port {
                            if let Some(np) = build_port_usage(&def_id, usage, mspan.clone(), graph)
                            {
                                extract_prefix_metadata(
                                    &usage.prefix.metadata,
                                    &np.id,
                                    &mspan,
                                    graph,
                                );
                                let conj = if np.is_conjugated { "~" } else { "" };
                                let ty = np
                                    .port_def
                                    .as_ref()
                                    .map(|t| format!(" : {conj}{}", t.short_name()))
                                    .unwrap_or_default();
                                features.push(format!("port {}{ty}", np.name));
                                nested_ports.push(np);
                                continue;
                            }
                        }
                        let dir_prefix = usage
                            .prefix
                            .direction
                            .map(|d| match map_direction(d) {
                                PortDirection::In => "in ",
                                PortDirection::Out => "out ",
                                PortDirection::InOut => "inout ",
                            })
                            .unwrap_or("");
                        if let Some(dir) = usage.prefix.direction {
                            let mapped = map_direction(dir);
                            if !has_dir {
                                direction = mapped;
                                has_dir = true;
                            } else if direction != mapped {
                                direction = PortDirection::InOut;
                            }
                        }
                        let ty_ref = first_type_ref(usage);
                        if item_type.is_none() {
                            item_type = ty_ref.as_ref().map(|(id, _)| id.0.clone());
                        }
                        let kw = match usage.kind {
                            UsageKind::Attribute => "attribute ",
                            UsageKind::Ref => "ref ",
                            UsageKind::Item => "item ",
                            _ => "",
                        };
                        let name = usage_name(usage).unwrap_or_else(|| "item".to_string());
                        let ty_lbl = ty_ref
                            .as_ref()
                            .map(|(id, conj)| {
                                format!(" : {}{}", if *conj { "~" } else { "" }, id.short_name())
                            })
                            .unwrap_or_default();
                        features.push(format!("{dir_prefix}{kw}{name}{ty_lbl}"));
                        if usage.kind == UsageKind::Ref {
                            if let Some(sub_body) = usage.body.as_deref() {
                                if !sub_body.is_empty() {
                                    extract_generic_body_members(
                                        file,
                                        &def_id.child(&name),
                                        sub_body,
                                        graph,
                                    );
                                }
                            }
                        }
                    }
                }
            }
            extract_nested_metadata_from_body(&def_id, def.body.as_deref(), file, graph);
            let specializes: Vec<ElementId> = def
                .specializes
                .iter()
                .filter_map(target_ref_to_element_id)
                .collect();
            graph.port_defs.insert(
                def_id.clone(),
                PortDef {
                    id: def_id,
                    name,
                    specializes,
                    direction,
                    item_type,
                    features,
                    nested_ports,
                    span,
                },
            );
        }
        DefKind::Requirement => {
            let short_id = def.id.short_name.as_ref().map(|n| n.value.clone());
            let doc = extract_doc_from_members(def.body.as_deref());
            let req_body = extract_requirement_body(file, &def_id, def.body.as_deref(), graph);
            graph.requirements.insert(
                def_id.clone(),
                RequirementNode {
                    id: def_id,
                    short_id,
                    name,
                    type_def: None,
                    subject: req_body.subject,
                    attributes: req_body.attributes,
                    assume_constraints: req_body.assume_constraints,
                    require_constraints: req_body.require_constraints,
                    actors: req_body.actors,
                    stakeholders: req_body.stakeholders,
                    framed_concerns: req_body.framed_concerns,
                    children: req_body.children,
                    doc,
                    is_usage: false,
                    span,
                },
            );
        }
        DefKind::Action => {
            let doc = extract_doc_from_members(def.body.as_deref());
            let amods = def_modifiers(None, def);
            if amods.is_individual || amods.is_abstract || amods.is_variation || amods.is_variant {
                graph.element_modifiers.insert(def_id.clone(), amods);
            }
            extract_nested_metadata_from_body(&def_id, def.body.as_deref(), file, graph);
            let (children, params, return_param) =
                extract_action_body(file, &def_id, def.body.as_deref(), graph);
            let specializes: Vec<ElementId> = def
                .specializes
                .iter()
                .filter_map(target_ref_to_element_id)
                .collect();
            graph.actions.insert(
                def_id.clone(),
                ActionNode {
                    id: def_id,
                    name,
                    kind: ActionNodeKind::Action,
                    is_def: true,
                    type_def: None,
                    specializes,
                    params,
                    detail: None,
                    return_param,
                    doc,
                    children,
                    span,
                },
            );
        }
        DefKind::State => {
            let doc = extract_doc_from_members(def.body.as_deref());
            extract_nested_metadata_from_body(&def_id, def.body.as_deref(), file, graph);
            let st_body = extract_state_body(file, &def_id, def.body.as_deref(), graph);
            let specializes: Vec<ElementId> = def
                .specializes
                .iter()
                .filter_map(target_ref_to_element_id)
                .collect();
            graph.states.insert(
                def_id.clone(),
                StateNode {
                    id: def_id,
                    name,
                    is_def: true,
                    type_def: None,
                    specializes,
                    is_parallel: def.is_parallel,
                    entry_action: st_body.entry_action,
                    do_action: st_body.do_action,
                    exit_action: st_body.exit_action,
                    owned_features: st_body.owned_features,
                    doc,
                    children: st_body.children,
                    span,
                },
            );
        }
        DefKind::View => {
            extract_nested_metadata_from_body(&def_id, def.body.as_deref(), file, graph);
            let base_views: Vec<ElementId> = def
                .specializes
                .iter()
                .filter_map(target_ref_to_element_id)
                .collect();
            insert_view_def(
                ViewDefInsert {
                    file,
                    view_id: def_id,
                    name,
                    is_usage: false,
                    base_views,
                    body: def.body.as_deref(),
                    span,
                },
                graph,
            );
        }
        DefKind::Extended => {
            let short_id = def.id.short_name.as_ref().map(|n| n.value.clone());
            let specializes: Vec<ElementId> = def
                .specializes
                .iter()
                .filter_map(target_ref_to_element_id)
                .collect();
            let doc = extract_doc_from_members(def.body.as_deref());
            let custom_keywords = all_custom_keywords(&def.prefix.metadata);
            let custom_keyword = custom_keywords.first().cloned();
            extract_nested_metadata_from_body(&def_id, def.body.as_deref(), file, graph);
            if let Some(body) = &def.body {
                extract_body_verifications(file, &def_id, body, graph);
            }
            let (members, result_expr) =
                extract_element_body_summary(SysmlElementKind::Occurrence, def.body.as_deref());
            graph.generic_elements.insert(
                def_id.clone(),
                SysmlElement {
                    id: def_id,
                    name,
                    kind: SysmlElementKind::Occurrence,
                    is_def: true,
                    short_id,
                    type_ref: None,
                    specializes,
                    doc,
                    is_anonymous: false,
                    annotated_elements: vec![],
                    locale: None,
                    language: None,
                    custom_keyword,
                    custom_keywords,
                    members,
                    result_expr,
                    span,
                },
            );
        }
        other_kind => {
            if let Some(elem_kind) = map_def_kind(other_kind) {
                let short_id = def.id.short_name.as_ref().map(|n| n.value.clone());
                let specializes: Vec<ElementId> = def
                    .specializes
                    .iter()
                    .filter_map(target_ref_to_element_id)
                    .collect();
                let doc = extract_doc_from_members(def.body.as_deref());
                let custom_keywords = all_custom_keywords(&def.prefix.metadata);
                let custom_keyword = custom_keywords.first().cloned();
                if other_kind == DefKind::Metadata {
                    extract_semantic_metadata_def(
                        &def_id,
                        &name,
                        short_id.clone(),
                        &specializes,
                        def.body.as_deref(),
                        span.clone(),
                        graph,
                    );
                }
                extract_nested_metadata_from_body(&def_id, def.body.as_deref(), file, graph);
                if let Some(body) = &def.body {
                    extract_body_verifications(file, &def_id, body, graph);
                    if matches!(other_kind, DefKind::Occurrence | DefKind::Individual) {
                        let seq = extract_sequence_body(file, &def_id, body);
                        let has_sequence = !seq.messages.is_empty()
                            || !seq.orders.is_empty()
                            || !seq.gates.is_empty()
                            || seq.lifelines.iter().any(|l| !l.events.is_empty());
                        if has_sequence {
                            graph.sequences.insert(
                                def_id.clone(),
                                SequenceNode {
                                    id: def_id.clone(),
                                    name: name.clone(),
                                    is_def: true,
                                    doc: doc.clone(),
                                    lifelines: seq.lifelines,
                                    messages: seq.messages,
                                    orders: seq.orders,
                                    gates: seq.gates,
                                    span: span.clone(),
                                },
                            );
                        }
                    }
                    if elem_kind == SysmlElementKind::AnalysisCase {
                        extract_trade_study(
                            file,
                            &def_id,
                            &name,
                            def.specializes
                                .first()
                                .and_then(target_ref_to_element_id)
                                .as_ref(),
                            Some(body),
                            span.clone(),
                            graph,
                        );
                    }
                    if matches!(
                        elem_kind,
                        SysmlElementKind::UseCase
                            | SysmlElementKind::Case
                            | SysmlElementKind::AnalysisCase
                            | SysmlElementKind::VerificationCase
                            | SysmlElementKind::Concern
                            | SysmlElementKind::Viewpoint
                            | SysmlElementKind::Occurrence
                            | SysmlElementKind::Item
                            | SysmlElementKind::Timeslice
                            | SysmlElementKind::Snapshot
                    ) {
                        extract_generic_body_members(file, &def_id, body, graph);
                    }
                }
                let (members, result_expr) =
                    extract_element_body_summary(elem_kind, def.body.as_deref());
                graph.generic_elements.insert(
                    def_id.clone(),
                    SysmlElement {
                        id: def_id,
                        name,
                        kind: elem_kind,
                        is_def: true,
                        short_id,
                        type_ref: None,
                        specializes,
                        doc,
                        is_anonymous: false,
                        annotated_elements: vec![],
                        locale: None,
                        language: None,
                        custom_keyword,
                        custom_keywords,
                        members,
                        result_expr,
                        span,
                    },
                );
            }
        }
    }
}

pub(crate) fn attach_usage_to_part_def(
    file: &str,
    _scope: Option<&ElementId>,
    parent_def_id: &ElementId,
    usage: &Usage,
    span: Span,
    graph: &mut DefinitionGraph,
) {
    if usage.kind == UsageKind::Part {
        if let Some(pu) = build_part_usage(file, parent_def_id, usage, span, graph) {
            if let Some(part_def) = graph.part_defs.get_mut(parent_def_id) {
                part_def.parts.push(pu);
            }
        }
    }
}

pub(crate) fn extract_top_level_usage(
    file: &str,
    scope: Option<&ElementId>,
    vis: Option<Visibility>,
    usage: &Usage,
    span: Span,
    graph: &mut DefinitionGraph,
) {
    let owner = scope.cloned().unwrap_or_else(|| ElementId::new(""));
    if let Some(name) = usage_name(usage) {
        let uid = if owner.as_str().is_empty() {
            ElementId::new(&name)
        } else {
            owner.child(&name)
        };
        graph
            .element_modifiers
            .insert(uid.clone(), usage_modifiers(vis, usage));
        extract_prefix_metadata(&usage.prefix.metadata, &uid, &span, graph);
    }

    match usage.kind {
        UsageKind::Part => {
            if let Some(pu) = build_part_usage(file, &owner, usage, span.clone(), graph) {
                extract_prefix_metadata(&usage.prefix.metadata, &pu.id, &span, graph);
                collect_nested_part_satisfies(file, &pu.id, usage.body.as_deref(), graph);
                if let Some(body) = &usage.body {
                    let seq = extract_sequence_body(file, &pu.id, body);
                    let has_sequence = !seq.messages.is_empty()
                        || !seq.orders.is_empty()
                        || !seq.gates.is_empty()
                        || seq.lifelines.iter().any(|l| !l.events.is_empty());
                    if has_sequence {
                        graph.sequences.insert(
                            pu.id.clone(),
                            SequenceNode {
                                id: pu.id.clone(),
                                name: pu.name.clone(),
                                is_def: false,
                                doc: extract_doc_from_members(Some(body)),
                                lifelines: seq.lifelines,
                                messages: seq.messages,
                                orders: seq.orders,
                                gates: seq.gates,
                                span: span.clone(),
                            },
                        );
                    }
                }
                graph.top_level_parts.insert(pu.id.clone(), pu);
            }
        }
        UsageKind::Requirement => {
            if let Some(name) = usage_name(usage) {
                let req_id = if owner.as_str().is_empty() {
                    ElementId::new(&name)
                } else {
                    owner.child(&name)
                };
                let short_id = usage
                    .declaration
                    .id
                    .short_name
                    .as_ref()
                    .map(|n| n.value.clone());
                let doc = extract_doc_from_members(usage.body.as_deref());
                let type_def = first_type_ref(usage).map(|(id, _)| id);
                let req_body =
                    extract_requirement_body(file, &req_id, usage.body.as_deref(), graph);
                graph.requirements.insert(
                    req_id.clone(),
                    RequirementNode {
                        id: req_id,
                        short_id,
                        name,
                        type_def,
                        subject: req_body.subject,
                        attributes: req_body.attributes,
                        assume_constraints: req_body.assume_constraints,
                        require_constraints: req_body.require_constraints,
                        actors: req_body.actors,
                        stakeholders: req_body.stakeholders,
                        framed_concerns: req_body.framed_concerns,
                        children: req_body.children,
                        doc,
                        is_usage: true,
                        span,
                    },
                );
            }
        }
        UsageKind::Action => {
            let synth_name = usage_name(usage).or_else(|| {
                if usage.body.as_ref().is_some_and(|b| !b.is_empty()) {
                    Some(format!("action_{}", span.start))
                } else {
                    None
                }
            });
            if let Some(name) = synth_name {
                let act_id = if owner.as_str().is_empty() {
                    ElementId::new(&name)
                } else {
                    owner.child(&name)
                };
                extract_nested_metadata_from_body(&act_id, usage.body.as_deref(), file, graph);
                let doc = extract_doc_from_members(usage.body.as_deref());
                let type_def = first_type_ref(usage).map(|(id, _)| id);
                let (children, params, return_param) =
                    extract_action_body(file, &act_id, usage.body.as_deref(), graph);
                graph.actions.insert(
                    act_id.clone(),
                    ActionNode {
                        id: act_id,
                        name,
                        kind: ActionNodeKind::Action,
                        is_def: false,
                        type_def,
                        specializes: vec![],
                        params,
                        detail: None,
                        return_param,
                        doc,
                        children,
                        span,
                    },
                );
            }
        }
        UsageKind::State | UsageKind::Exhibit => {
            let state_name = usage_name(usage).or_else(|| {
                first_type_ref(usage)
                    .map(|(id, _)| id.short_name().to_string())
                    .or_else(|| {
                        extract_usage_ref_target(usage).map(|id| id.short_name().to_string())
                    })
            });
            if let Some(name) = state_name {
                let state_id = if owner.as_str().is_empty() {
                    ElementId::new(&name)
                } else {
                    owner.child(&name)
                };
                extract_nested_metadata_from_body(&state_id, usage.body.as_deref(), file, graph);
                let doc = extract_doc_from_members(usage.body.as_deref());
                let type_def = first_type_ref(usage)
                    .map(|(id, _)| id)
                    .or_else(|| extract_usage_ref_target(usage));
                let st_body = extract_state_body(file, &state_id, usage.body.as_deref(), graph);
                graph.states.insert(
                    state_id.clone(),
                    StateNode {
                        id: state_id,
                        name,
                        is_def: false,
                        type_def,
                        specializes: extract_usage_specializes(usage),
                        is_parallel: usage.is_parallel,
                        entry_action: st_body.entry_action,
                        do_action: st_body.do_action,
                        exit_action: st_body.exit_action,
                        owned_features: st_body.owned_features,
                        doc,
                        children: st_body.children,
                        span,
                    },
                );
            }
        }
        UsageKind::View => {
            if let Some(name) = usage_name(usage) {
                let view_id = if owner.as_str().is_empty() {
                    ElementId::new(&name)
                } else {
                    owner.child(&name)
                };
                extract_nested_metadata_from_body(&view_id, usage.body.as_deref(), file, graph);
                let base_views = extract_view_base_views(usage);
                insert_view_def(
                    ViewDefInsert {
                        file,
                        view_id,
                        name,
                        is_usage: true,
                        base_views,
                        body: usage.body.as_deref(),
                        span,
                    },
                    graph,
                );
            }
        }
        UsageKind::Satisfy => {
            extract_satisfy_usage(&owner, usage, span, graph);
        }
        UsageKind::Metadata => {
            extract_metadata_usage(&owner, usage, span.clone(), graph);
            insert_metadata_element_if_anchored(&owner, usage, span, graph);
        }
        UsageKind::Extended => {
            let edges = build_connection_edges(&owner, usage, span.clone());
            if !edges.is_empty() {
                graph.connections.extend(edges);
            } else if let Some(name) = usage_name(usage) {
                let elem_id = if owner.as_str().is_empty() {
                    ElementId::new(&name)
                } else {
                    owner.child(&name)
                };
                let specializes = extract_usage_specializes(usage);
                let custom_keywords = all_custom_keywords(&usage.prefix.metadata);
                let custom_keyword = custom_keywords.first().cloned();
                extract_nested_metadata_from_body(&elem_id, usage.body.as_deref(), file, graph);
                if let Some(body) = &usage.body {
                    extract_body_verifications(file, &elem_id, body, graph);
                    extract_generic_body_members(file, &elem_id, body, graph);
                }
                let (members, result_expr) = extract_element_body_summary(
                    SysmlElementKind::Occurrence,
                    usage.body.as_deref(),
                );
                graph.generic_elements.insert(
                    elem_id.clone(),
                    SysmlElement {
                        id: elem_id,
                        name,
                        kind: SysmlElementKind::Occurrence,
                        is_def: false,
                        short_id: usage
                            .declaration
                            .id
                            .short_name
                            .as_ref()
                            .map(|n| n.value.clone()),
                        type_ref: first_type_ref(usage).map(|(t, _)| t),
                        specializes,
                        doc: extract_doc_from_members(usage.body.as_deref()),
                        is_anonymous: false,
                        annotated_elements: vec![],
                        locale: None,
                        language: None,
                        custom_keyword,
                        custom_keywords,
                        members,
                        result_expr,
                        span,
                    },
                );
            }
        }
        UsageKind::Connection
        | UsageKind::Interface
        | UsageKind::Flow
        | UsageKind::SuccessionFlow
        | UsageKind::Allocation
        | UsageKind::Binding => {
            graph
                .connections
                .extend(build_connection_edges(&owner, usage, span.clone()));
            if let Some(name) = usage_name(usage) {
                if let Some(elem_kind) =
                    map_usage_kind(usage.kind, usage.prefix.portion, usage.prefix.is_individual)
                {
                    let elem_id = if owner.as_str().is_empty() {
                        ElementId::new(&name)
                    } else {
                        owner.child(&name)
                    };
                    extract_nested_metadata_from_body(&elem_id, usage.body.as_deref(), file, graph);
                    let (members, result_expr) =
                        extract_element_body_summary(elem_kind, usage.body.as_deref());
                    graph.generic_elements.insert(
                        elem_id.clone(),
                        SysmlElement {
                            id: elem_id,
                            name,
                            kind: elem_kind,
                            is_def: false,
                            short_id: usage
                                .declaration
                                .id
                                .short_name
                                .as_ref()
                                .map(|n| n.value.clone()),
                            type_ref: first_type_ref(usage).map(|(t, _)| t),
                            specializes: vec![],
                            doc: extract_doc_from_members(usage.body.as_deref()),
                            is_anonymous: false,
                            annotated_elements: vec![],
                            locale: None,
                            language: None,
                            custom_keyword: None,
                            custom_keywords: vec![],
                            members,
                            result_expr,
                            span,
                        },
                    );
                }
            } else if let Some(body) = usage.body.as_deref() {
                if !body.is_empty() {
                    extract_generic_body_members(file, &owner, body, graph);
                }
            }
        }
        other_kind => {
            if matches!(
                other_kind,
                UsageKind::Item | UsageKind::Occurrence | UsageKind::Default
            ) {
                extract_geometry_from_usage(&owner, usage, span.clone(), false, graph);
            }
            if let Some(elem_kind) =
                map_usage_kind(other_kind, usage.prefix.portion, usage.prefix.is_individual)
            {
                let fallback_name = if elem_kind == SysmlElementKind::AssertConstraint {
                    usage_name(usage)
                        .or_else(|| first_type_ref(usage).map(|(t, _)| t.short_name().to_string()))
                        .or_else(|| {
                            extract_usage_ref_target(usage).map(|t| t.short_name().to_string())
                        })
                        .or_else(|| Some(format!("assert_{}", span.start)))
                } else if elem_kind == SysmlElementKind::Calc {
                    usage_name(usage).or_else(|| {
                        usage
                            .declaration
                            .specializations
                            .iter()
                            .find_map(|spec| match spec {
                                FeatureSpecialization::Redefines(ts)
                                | FeatureSpecialization::Subsets(ts) => ts
                                    .first()
                                    .and_then(target_ref_to_element_id)
                                    .map(|id| id.short_name().to_string()),
                                _ => None,
                            })
                    })
                } else if elem_kind == SysmlElementKind::Occurrence
                    && usage.body.as_ref().is_some_and(|b| !b.is_empty())
                {
                    usage_name(usage).or_else(|| {
                        first_type_ref(usage)
                            .map(|(t, _)| format!("{}_{}", t.short_name(), span.start))
                            .or_else(|| Some(format!("occurrence_{}", span.start)))
                    })
                } else {
                    usage_name(usage)
                };
                if let Some(name) = fallback_name {
                    let elem_id = if owner.as_str().is_empty() {
                        ElementId::new(&name)
                    } else {
                        owner.child(&name)
                    };
                    let short_id = usage
                        .declaration
                        .id
                        .short_name
                        .as_ref()
                        .map(|n| n.value.clone());
                    let type_ref = first_type_ref(usage).map(|(t, _)| t);
                    let doc = extract_doc_from_members(usage.body.as_deref());
                    if let Some(body) = &usage.body {
                        extract_body_verifications(file, &elem_id, body, graph);
                        if other_kind == UsageKind::Analysis {
                            extract_trade_study(
                                file,
                                &elem_id,
                                &name,
                                type_ref.as_ref(),
                                Some(body),
                                span.clone(),
                                graph,
                            );
                        }
                        if other_kind == UsageKind::UseCase {
                            let has_ctrl = body.iter().any(|bm| {
                                matches!(
                                    &bm.kind,
                                    MemberKind::Usage(bu)
                                        if matches!(
                                            bu.kind,
                                            UsageKind::Fork
                                                | UsageKind::Join
                                                | UsageKind::Decide
                                                | UsageKind::Merge
                                                | UsageKind::Action
                                        )
                                )
                            });
                            if has_ctrl {
                                let (children, params, return_param) =
                                    extract_action_body(file, &elem_id, Some(body), graph);
                                graph.actions.insert(
                                    elem_id.clone(),
                                    ActionNode {
                                        id: elem_id.clone(),
                                        name: name.clone(),
                                        kind: ActionNodeKind::Action,
                                        is_def: false,
                                        type_def: type_ref.clone(),
                                        specializes: extract_usage_specializes(usage),
                                        params,
                                        detail: None,
                                        return_param,
                                        doc: doc.clone(),
                                        children,
                                        span: span.clone(),
                                    },
                                );
                            }
                        }
                        if other_kind == UsageKind::Occurrence {
                            let seq = extract_sequence_body(file, &elem_id, body);
                            let has_sequence = !seq.messages.is_empty()
                                || !seq.orders.is_empty()
                                || !seq.gates.is_empty()
                                || seq.lifelines.iter().any(|l| !l.events.is_empty());
                            if has_sequence {
                                graph.sequences.insert(
                                    elem_id.clone(),
                                    SequenceNode {
                                        id: elem_id.clone(),
                                        name: name.clone(),
                                        is_def: false,
                                        doc: doc.clone(),
                                        lifelines: seq.lifelines,
                                        messages: seq.messages,
                                        orders: seq.orders,
                                        gates: seq.gates,
                                        span: span.clone(),
                                    },
                                );
                            }
                        }
                        if matches!(
                            elem_kind,
                            SysmlElementKind::UseCase
                                | SysmlElementKind::IncludeUseCase
                                | SysmlElementKind::Case
                                | SysmlElementKind::AnalysisCase
                                | SysmlElementKind::VerificationCase
                                | SysmlElementKind::Calc
                                | SysmlElementKind::Concern
                                | SysmlElementKind::Viewpoint
                                | SysmlElementKind::Occurrence
                                | SysmlElementKind::Item
                                | SysmlElementKind::Timeslice
                                | SysmlElementKind::Snapshot
                        ) {
                            extract_generic_body_members(file, &elem_id, body, graph);
                        }
                    }
                    extract_nested_metadata_from_body(&elem_id, usage.body.as_deref(), file, graph);
                    let (members, mut result_expr) =
                        extract_element_body_summary(elem_kind, usage.body.as_deref());
                    if elem_kind == SysmlElementKind::AssertConstraint && result_expr.is_none() {
                        result_expr = format_owned_part_feature(usage);
                    }
                    let custom_keywords = all_custom_keywords(&usage.prefix.metadata);
                    let custom_keyword = custom_keywords.first().cloned();
                    let specializes = extract_usage_specializes(usage);
                    graph.generic_elements.insert(
                        elem_id.clone(),
                        SysmlElement {
                            id: elem_id,
                            name,
                            kind: elem_kind,
                            is_def: false,
                            short_id,
                            type_ref,
                            specializes,
                            doc,
                            is_anonymous: false,
                            annotated_elements: vec![],
                            locale: None,
                            language: None,
                            custom_keyword,
                            custom_keywords,
                            members,
                            result_expr,
                            span,
                        },
                    );
                }
            }
        }
    }
}

pub(crate) fn extract_generic_body_members(
    file: &str,
    owner: &ElementId,
    body: &[Member],
    graph: &mut DefinitionGraph,
) {
    let insert_member = |graph: &mut DefinitionGraph,
                         m: &Member,
                         u: &Usage,
                         kind: SysmlElementKind,
                         name: String,
                         type_ref: Option<ElementId>,
                         mspan: Span|
     -> ElementId {
        let child_id = owner.child(&name);
        graph
            .element_modifiers
            .insert(child_id.clone(), usage_modifiers(m.visibility, u));
        extract_nested_metadata_from_body(&child_id, u.body.as_deref(), file, graph);
        let (members, result_expr) = extract_element_body_summary(kind, u.body.as_deref());
        let custom_keywords = all_custom_keywords(&u.prefix.metadata);
        let custom_keyword = custom_keywords.first().cloned();
        graph.generic_elements.insert(
            child_id.clone(),
            SysmlElement {
                id: child_id.clone(),
                name,
                kind,
                is_def: false,
                short_id: u
                    .declaration
                    .id
                    .short_name
                    .as_ref()
                    .map(|n| n.value.clone()),
                type_ref,
                specializes: extract_usage_specializes(u),
                doc: extract_doc_from_members(u.body.as_deref()),
                is_anonymous: false,
                annotated_elements: vec![],
                locale: None,
                language: None,
                custom_keyword,
                custom_keywords,
                members,
                result_expr,
                span: mspan,
            },
        );
        child_id
    };

    for m in body {
        let mspan = Span::new(file, m.span.start as usize, m.span.end as usize);
        match &m.kind {
            MemberKind::Subject(u) => {
                if let Some(name) = usage_name(u) {
                    insert_member(
                        graph,
                        m,
                        u,
                        SysmlElementKind::Subject,
                        name,
                        first_type_ref(u).map(|(t, _)| t),
                        mspan,
                    );
                }
            }
            MemberKind::Actor(u) => {
                if let Some(name) = usage_name(u) {
                    insert_member(
                        graph,
                        m,
                        u,
                        SysmlElementKind::Actor,
                        name,
                        first_type_ref(u).map(|(t, _)| t),
                        mspan,
                    );
                }
            }
            MemberKind::Stakeholder(u) => {
                if let Some(name) = usage_name(u) {
                    insert_member(
                        graph,
                        m,
                        u,
                        SysmlElementKind::Stakeholder,
                        name,
                        first_type_ref(u).map(|(t, _)| t),
                        mspan,
                    );
                }
            }
            MemberKind::FramedConcern(u) => {
                let type_ref = first_type_ref(u).map(|(t, _)| t).or_else(|| {
                    u.declaration
                        .specializations
                        .iter()
                        .find_map(|spec| match spec {
                            FeatureSpecialization::References(t) => target_ref_to_element_id(t),
                            FeatureSpecialization::Subsets(targets) => {
                                targets.first().and_then(target_ref_to_element_id)
                            }
                            _ => None,
                        })
                });
                if let Some(name) =
                    usage_name(u).or_else(|| type_ref.as_ref().map(|t| t.short_name().to_string()))
                {
                    insert_member(
                        graph,
                        m,
                        u,
                        SysmlElementKind::Concern,
                        name,
                        type_ref,
                        mspan,
                    );
                }
            }
            MemberKind::Usage(u)
                if matches!(
                    u.kind,
                    UsageKind::Include
                        | UsageKind::UseCase
                        | UsageKind::Case
                        | UsageKind::Analysis
                        | UsageKind::Verification
                        | UsageKind::Occurrence
                        | UsageKind::Event
                ) || u.prefix.portion.is_some()
                    || (u.prefix.is_individual && u.kind == UsageKind::Default) =>
            {
                if let Some(elem_kind) =
                    map_usage_kind(u.kind, u.prefix.portion, u.prefix.is_individual)
                {
                    let type_ref = first_type_ref(u).map(|(t, _)| t).or_else(|| {
                        if u.kind == UsageKind::Include {
                            u.declaration
                                .specializations
                                .iter()
                                .find_map(|spec| match spec {
                                    FeatureSpecialization::References(t) => {
                                        target_ref_to_element_id(t)
                                    }
                                    FeatureSpecialization::Subsets(targets) => {
                                        targets.first().and_then(target_ref_to_element_id)
                                    }
                                    _ => None,
                                })
                        } else {
                            None
                        }
                    });
                    let redef_or_sub_name =
                        u.declaration
                            .specializations
                            .iter()
                            .find_map(|spec| match spec {
                                FeatureSpecialization::Redefines(targets)
                                | FeatureSpecialization::Subsets(targets) => targets
                                    .first()
                                    .and_then(target_ref_to_element_id)
                                    .map(|t| t.short_name().to_string()),
                                FeatureSpecialization::References(t) => {
                                    target_ref_to_element_id(t).map(|t| t.short_name().to_string())
                                }
                                _ => None,
                            });
                    if let Some(name) = usage_name(u)
                        .or(redef_or_sub_name)
                        .or_else(|| type_ref.as_ref().map(|t| t.short_name().to_string()))
                    {
                        let child_id = insert_member(graph, m, u, elem_kind, name, type_ref, mspan);
                        if let Some(sub_body) = &u.body {
                            extract_body_verifications(file, &child_id, sub_body, graph);
                            extract_generic_body_members(file, &child_id, sub_body, graph);
                        }
                    }
                }
            }
            MemberKind::Usage(u)
                if matches!(
                    u.kind,
                    UsageKind::State
                        | UsageKind::Exhibit
                        | UsageKind::Action
                        | UsageKind::Perform
                        | UsageKind::Part
                        | UsageKind::Calc
                        | UsageKind::Rendering
                        | UsageKind::Viewpoint
                        | UsageKind::Concern
                        | UsageKind::View
                        | UsageKind::Extended
                        | UsageKind::Connection
                        | UsageKind::Interface
                        | UsageKind::Flow
                        | UsageKind::SuccessionFlow
                        | UsageKind::Allocation
                        | UsageKind::Binding
                ) =>
            {
                extract_top_level_usage(file, Some(owner), m.visibility, u, mspan, graph);
            }
            MemberKind::Render(u) if usage_name(u).is_some() => {
                extract_top_level_usage(file, Some(owner), m.visibility, u, mspan, graph);
            }
            MemberKind::Definition(def) => {
                extract_definition(file, Some(owner), m.visibility, def, mspan, graph);
            }
            _ => {}
        }
    }
}

pub(crate) fn extract_element_body_summary(
    elem_kind: SysmlElementKind,
    body: Option<&[Member]>,
) -> (Vec<String>, Option<String>) {
    let Some(members) = body else {
        return (Vec::new(), None);
    };
    let mut items = Vec::new();
    let mut result_expr = None;
    for m in members {
        match &m.kind {
            MemberKind::Result(e) => {
                result_expr = Some(format_expr(e));
            }
            MemberKind::Return(r) => {
                if let Some(lbl) = format_param_usage(r) {
                    items.push(format!("return {lbl}"));
                }
            }
            MemberKind::Objective(obj) => {
                let obj_name = usage_name(obj);
                let obj_ty = first_type_ref(obj).map(|(t, _)| t.short_name().to_string());
                let header = match (obj_name.as_deref(), obj_ty.as_deref()) {
                    (Some(n), Some(t)) => format!("objective {n} : {t}"),
                    (Some(n), None) => format!("objective {n}"),
                    (None, Some(t)) => format!("objective : {t}"),
                    (None, None) => "objective".to_string(),
                };
                items.push(header);
                if let Some(obj_members) = &obj.body {
                    for om in obj_members {
                        match &om.kind {
                            MemberKind::RequirementConstraint { kind, usage } => {
                                let kw = match kind {
                                    RequirementConstraintKind::Assumption => "assume",
                                    RequirementConstraintKind::Requirement => "require",
                                };
                                items.push(format_req_constraint_line(kw, usage));
                            }
                            MemberKind::Result(e) => {
                                result_expr.get_or_insert_with(|| format_expr(e));
                            }
                            MemberKind::Usage(u) if u.kind == UsageKind::Attribute => {
                                if let Some(lbl) = format_param_usage(u) {
                                    items.push(format!("objective {lbl}"));
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            MemberKind::Subject(u) => {
                let name = usage_name(u);
                let ty = first_type_ref(u).map(|(t, _)| t.short_name().to_string());
                let line = match (name.as_deref(), ty.as_deref()) {
                    (Some(n), Some(t)) => format!("subject {n} : {t}"),
                    (Some(n), None) => format!("subject {n}"),
                    (None, Some(t)) => format!("subject : {t}"),
                    (None, None) => "subject".to_string(),
                };
                items.push(line);
            }
            MemberKind::Actor(u) => {
                if let Some(n) = usage_name(u) {
                    let ty = first_type_ref(u)
                        .map(|(t, _)| format!(" : {}", t.short_name()))
                        .unwrap_or_default();
                    items.push(format!("actor {n}{ty}"));
                }
            }
            MemberKind::Stakeholder(u) => {
                if let Some(n) = usage_name(u) {
                    let ty = first_type_ref(u)
                        .map(|(t, _)| format!(" : {}", t.short_name()))
                        .unwrap_or_default();
                    items.push(format!("stakeholder {n}{ty}"));
                }
            }
            MemberKind::FramedConcern(u) => {
                let name = usage_name(u);
                let ty = first_type_ref(u).map(|(t, _)| t.short_name().to_string());
                let line = match (name.as_deref(), ty.as_deref()) {
                    (Some(n), Some(t)) => format!("frame {n} : {t}"),
                    (Some(n), None) => format!("frame {n}"),
                    (None, Some(t)) => format!("frame : {t}"),
                    (None, None) => "frame".to_string(),
                };
                items.push(line);
            }
            MemberKind::Usage(u) => match elem_kind {
                SysmlElementKind::Enum => {
                    if let Some(n) = usage_name(u) {
                        let val = u
                            .value
                            .as_ref()
                            .map(|v| format!(" = {}", format_expr(&v.expr)))
                            .unwrap_or_default();
                        items.push(format!("{n}{val}"));
                    }
                }
                SysmlElementKind::Calc | SysmlElementKind::Constraint => {
                    if u.prefix.direction.is_some()
                        || matches!(
                            u.kind,
                            UsageKind::Attribute
                                | UsageKind::Default
                                | UsageKind::Ref
                                | UsageKind::Constraint
                                | UsageKind::AssertConstraint
                                | UsageKind::Calc
                        )
                    {
                        if let Some(lbl) = format_param_usage(u) {
                            let prefix = match u.kind {
                                UsageKind::Constraint => "constraint ",
                                UsageKind::AssertConstraint => "assert constraint ",
                                UsageKind::Calc => "calc ",
                                _ => "",
                            };
                            items.push(format!("{prefix}{lbl}"));
                        }
                    }
                }
                SysmlElementKind::Connection
                | SysmlElementKind::Interface
                | SysmlElementKind::Allocation
                | SysmlElementKind::Flow => {
                    if u.prefix.is_end {
                        if let Some(n) = usage_name(u).or_else(|| end_target_display(u)) {
                            let ty = first_type_ref(u)
                                .map(|(t, conj)| {
                                    format!(" : {}{}", if conj { "~" } else { "" }, t.short_name())
                                })
                                .unwrap_or_default();
                            items.push(format!("end {n}{ty}"));
                        }
                    }
                }
                SysmlElementKind::Case
                | SysmlElementKind::AnalysisCase
                | SysmlElementKind::VerificationCase
                | SysmlElementKind::UseCase => {
                    if u.prefix.direction.is_some()
                        || matches!(
                            u.kind,
                            UsageKind::Attribute
                                | UsageKind::Constraint
                                | UsageKind::Calc
                                | UsageKind::Action
                                | UsageKind::Analysis
                                | UsageKind::Verification
                                | UsageKind::UseCase
                                | UsageKind::Include
                                | UsageKind::Perform
                        )
                    {
                        if let Some(lbl) = format_param_usage(u) {
                            let prefix = match u.kind {
                                UsageKind::Constraint => "constraint ",
                                UsageKind::Calc => "calc ",
                                UsageKind::Action => "action ",
                                UsageKind::Analysis => "analysis ",
                                UsageKind::Verification => "verification ",
                                UsageKind::UseCase => "use case ",
                                UsageKind::Include => "include ",
                                UsageKind::Perform => "perform ",
                                _ => "",
                            };
                            items.push(format!("{prefix}{lbl}"));
                        }
                    }
                }
                SysmlElementKind::Attribute
                | SysmlElementKind::Item
                | SysmlElementKind::Occurrence
                | SysmlElementKind::Timeslice
                | SysmlElementKind::Snapshot
                | SysmlElementKind::Metadata
                    if u.prefix.portion.is_none()
                        && matches!(
                            u.kind,
                            UsageKind::Attribute
                                | UsageKind::Ref
                                | UsageKind::Default
                                | UsageKind::Item
                                | UsageKind::Part
                                | UsageKind::Constraint
                                | UsageKind::AssertConstraint
                        ) =>
                {
                    if let Some(lbl) = format_param_usage(u) {
                        let prefix = match u.kind {
                            UsageKind::Part => "part ",
                            UsageKind::Item => "item ",
                            UsageKind::Constraint | UsageKind::AssertConstraint => "constraint ",
                            _ => "",
                        };
                        items.push(format!("{prefix}{lbl}"));
                    } else if let Some(redef) =
                        u.declaration.specializations.iter().find_map(|s| match s {
                            FeatureSpecialization::Redefines(t) => {
                                t.first().and_then(target_ref_to_element_id).map(|id| id.0)
                            }
                            _ => None,
                        })
                    {
                        let ty = first_type_ref(u)
                            .map(|(t, _)| format!(" : {}", t.short_name()))
                            .unwrap_or_default();
                        let val = u
                            .value
                            .as_ref()
                            .map(|v| format!(" = {}", format_expr(&v.expr)))
                            .unwrap_or_default();
                        items.push(format!(":>> {redef}{ty}{val}"));
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
    if !items.is_empty()
        && matches!(
            elem_kind,
            SysmlElementKind::Item
                | SysmlElementKind::Occurrence
                | SysmlElementKind::Timeslice
                | SysmlElementKind::Snapshot
        )
    {
        items.insert(0, "## attributes".to_string());
    }
    (items, result_expr)
}
