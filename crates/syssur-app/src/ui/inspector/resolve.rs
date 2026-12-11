use std::collections::BTreeMap;
use syssur_layout::LayoutOutput;
use syssur_model::{
    ActionNode, ActionNodeKind, AttributeUsage, DefinitionGraph, ElementId, ElementModifiers,
    FeatureOrigin, InstancePath, PortDirection, StateNode,
};

pub(super) struct BlockPortSummary {
    pub(super) name: String,
    pub(super) type_name: Option<String>,
    pub(super) is_conjugated: bool,
    pub(super) direction: PortDirection,
    pub(super) explicit_direction: Option<PortDirection>,
    pub(super) decl_file: String,
    pub(super) decl_owner: Option<String>,
}

pub(super) struct BlockEditContext {
    pub(super) owner_name: String,
    pub(super) is_part_def: bool,
    pub(super) specializes: String,
    pub(super) attributes: Vec<(AttributeUsage, bool)>,
    pub(super) ports: Vec<BlockPortSummary>,
    pub(super) node_key: Option<String>,
}

pub(super) struct ResolvedDetails {
    pub(super) key: String,
    pub(super) kind_label: String,
    pub(super) kind_hint: Option<String>,
    pub(super) qualified_name: String,
    pub(super) short_name: String,
    pub(super) source_file: String,
    pub(super) source_span: Option<(usize, usize)>,
    pub(super) origin_label: Option<String>,
    pub(super) short_id: Option<String>,
    pub(super) doc: Option<String>,
    pub(super) type_name: Option<String>,
    pub(super) multiplicity: Option<u32>,
    pub(super) modifiers: ElementModifiers,
    pub(super) supports_doc: bool,
    pub(super) supports_short_id: bool,
    pub(super) supports_type: bool,
    pub(super) supports_value: bool,
    pub(super) supports_def_usage: bool,
    pub(super) supports_modifiers: bool,
    pub(super) block_editor: Option<BlockEditContext>,
}

pub(super) fn resolve_details(
    graph: &DefinitionGraph,
    active_layout: Option<&LayoutOutput>,
    element_id: &ElementId,
    path: Option<&InstancePath>,
) -> Option<ResolvedDetails> {
    let short = element_id.short_name().to_string();
    let mods = graph
        .element_modifiers
        .get(element_id)
        .cloned()
        .unwrap_or_default();
    let resolved_node_key = path
        .map(InstancePath::canonical_key)
        .or_else(|| {
            active_layout.and_then(|layout| {
                layout
                    .nodes
                    .values()
                    .find(|n| n.path.leaf() == Some(element_id))
                    .map(|n| n.path.canonical_key())
            })
        });

    // Pass 1: exact ElementId matches across every collection (no short-name shadowing).
    if let Some(pkg) = graph.packages.get(element_id) {
        return Some(details_for_package(pkg, mods));
    }
    if let Some(view) = graph.views.get(element_id) {
        return Some(details_for_view(view, mods));
    }
    if let Some(pd) = graph.part_defs.get(element_id) {
        return Some(details_for_part_def(graph, pd, mods, resolved_node_key));
    }
    if let Some(pdef) = graph.port_defs.get(element_id) {
        return Some(details_for_port_def(pdef, mods));
    }
    if let Some(req) = graph.requirements.get(element_id) {
        return Some(details_for_requirement(req, graph, mods));
    }
    if let Some(st) = find_state_recursive(graph, element_id, true) {
        return Some(details_for_state(st, graph, mods));
    }
    if let Some(act) = crate::views::find_action_recursive(graph, element_id, true) {
        return Some(details_for_action(act, graph, mods));
    }
    if let Some(elem) = graph.generic_elements.get(element_id) {
        return Some(details_for_generic(elem, graph, mods));
    }
    if let Some(pu) = crate::views::find_part_usage(graph, element_id, true) {
        return Some(details_for_part_usage(
            graph,
            pu,
            path,
            mods,
            resolved_node_key,
        ));
    }

    // Pass 2: short-name fallback resolution when an unqualified ElementId was supplied.
    if let Some(pd) = graph.resolve_part_def(element_id) {
        return Some(details_for_part_def(graph, pd, mods, resolved_node_key));
    }
    if let Some(pu) = crate::views::find_part_usage(graph, element_id, false) {
        return Some(details_for_part_usage(
            graph,
            pu,
            path,
            mods,
            resolved_node_key,
        ));
    }
    if let Some(pdef) = graph.port_defs.values().find(|p| p.name == short) {
        return Some(details_for_port_def(pdef, mods));
    }
    if let Some(req) = graph.requirements.values().find(|r| r.name == short) {
        return Some(details_for_requirement(req, graph, mods));
    }
    if let Some(st) = find_state_recursive(graph, element_id, false) {
        return Some(details_for_state(st, graph, mods));
    }
    if let Some(act) = crate::views::find_action_recursive(graph, element_id, false) {
        return Some(details_for_action(act, graph, mods));
    }
    if let Some(elem) = graph.generic_elements.values().find(|e| e.name == short) {
        return Some(details_for_generic(elem, graph, mods));
    }
    if let Some(pkg) = graph.packages.values().find(|p| p.name == short) {
        return Some(details_for_package(pkg, mods));
    }
    if let Some(view) = graph.views.values().find(|v| v.name == short) {
        return Some(details_for_view(view, mods));
    }

    None
}

fn non_empty_span(sp: &syssur_model::Span) -> Option<(usize, usize)> {
    (!sp.file.is_empty()).then_some((sp.start, sp.end))
}

fn details_for_requirement(
    req: &syssur_model::RequirementNode,
    graph: &DefinitionGraph,
    mods: ElementModifiers,
) -> ResolvedDetails {
    let eff_mods = graph
        .element_modifiers
        .get(&req.id)
        .cloned()
        .unwrap_or(mods);
    let supports_value = eff_mods.value_expr.is_some();
    ResolvedDetails {
        key: format!("req:{}:{:?}:{:?}", req.id, req.short_id, req.doc),
        kind_label: if req.is_usage {
            "Requirement Usage".to_string()
        } else {
            "Requirement Definition".to_string()
        },
        kind_hint: Some(if req.is_usage { "requirement" } else { "requirement def" }.into()),
        qualified_name: req.id.as_str().to_string(),
        short_name: req.name.clone(),
        source_file: req.span.file.clone(),
        source_span: non_empty_span(&req.span),
        origin_label: None,
        short_id: req.short_id.clone(),
        doc: req.doc.clone(),
        type_name: req.type_def.as_ref().map(|d| d.short_name().to_string()),
        multiplicity: None,
        modifiers: eff_mods,
        supports_doc: true,
        supports_short_id: true,
        supports_type: false,
        supports_value,
        supports_def_usage: true,
        supports_modifiers: true,
        block_editor: None,
    }
}

fn details_for_state(
    st: &StateNode,
    graph: &DefinitionGraph,
    mods: ElementModifiers,
) -> ResolvedDetails {
    let eff_mods = graph.element_modifiers.get(&st.id).cloned().unwrap_or(mods);
    let supports_value = eff_mods.value_expr.is_some();
    ResolvedDetails {
        key: format!("state:{}:{:?}", st.id, st.doc),
        kind_label: if st.is_def {
            "State Definition".to_string()
        } else {
            "State Usage".to_string()
        },
        kind_hint: Some(if st.is_def { "state def" } else { "state" }.into()),
        qualified_name: st.id.as_str().to_string(),
        short_name: st.name.clone(),
        source_file: st.span.file.clone(),
        source_span: non_empty_span(&st.span),
        origin_label: None,
        short_id: None,
        doc: st.doc.clone(),
        type_name: None,
        multiplicity: None,
        modifiers: eff_mods,
        supports_doc: true,
        supports_short_id: false,
        supports_type: false,
        supports_value,
        supports_def_usage: true,
        supports_modifiers: true,
        block_editor: None,
    }
}

fn details_for_action(
    act: &ActionNode,
    graph: &DefinitionGraph,
    mods: ElementModifiers,
) -> ResolvedDetails {
    let kind_label = match act.kind {
        ActionNodeKind::Action => {
            if act.is_def {
                "Action Definition"
            } else {
                "Action"
            }
        }
        ActionNodeKind::Perform => "Perform Action",
        ActionNodeKind::Accept => "Accept Action",
        ActionNodeKind::Send => "Send Action",
        ActionNodeKind::Assign => "Assignment Action",
        ActionNodeKind::If => "If Action",
        ActionNodeKind::WhileLoop => "While / Loop Action",
        ActionNodeKind::ForLoop => "For Loop Action",
        ActionNodeKind::Start => "Start Node",
        ActionNodeKind::Done => "Done Node",
        ActionNodeKind::Fork => "Fork Node",
        ActionNodeKind::Join => "Join Node",
        ActionNodeKind::Decide => "Decide Node",
        ActionNodeKind::Merge => "Merge Node",
        ActionNodeKind::Terminate => "Terminate Node",
    };
    let eff_mods = graph
        .element_modifiers
        .get(&act.id)
        .cloned()
        .unwrap_or(mods);
    let supports_value = eff_mods.value_expr.is_some();
    ResolvedDetails {
        key: format!(
            "act:{}:{}:{:?}:{:?}",
            act.id, act.is_def, act.type_def, act.doc
        ),
        kind_label: kind_label.to_string(),
        kind_hint: None,
        qualified_name: act.id.as_str().to_string(),
        short_name: act.name.clone(),
        source_file: act.span.file.clone(),
        source_span: non_empty_span(&act.span),
        origin_label: None,
        short_id: None,
        doc: act.doc.clone(),
        type_name: act.type_def.as_ref().map(|t| t.as_str().to_string()),
        multiplicity: None,
        modifiers: eff_mods,
        supports_doc: act.kind == ActionNodeKind::Action,
        supports_short_id: false,
        supports_type: act.kind == ActionNodeKind::Action && !act.is_def,
        supports_value,
        supports_def_usage: act.kind == ActionNodeKind::Action,
        supports_modifiers: act.kind == ActionNodeKind::Action,
        block_editor: None,
    }
}

fn details_for_generic(
    elem: &syssur_model::SysmlElement,
    graph: &DefinitionGraph,
    mods: ElementModifiers,
) -> ResolvedDetails {
    let eff_mods = graph
        .element_modifiers
        .get(&elem.id)
        .cloned()
        .unwrap_or(mods);
    let supports_value = eff_mods.value_expr.is_some()
        || (!elem.is_def
            && matches!(
                elem.kind,
                syssur_model::SysmlElementKind::Attribute
                    | syssur_model::SysmlElementKind::Item
                    | syssur_model::SysmlElementKind::Constraint
                    | syssur_model::SysmlElementKind::Calc
            ));
    ResolvedDetails {
        key: format!("elem:{}:{:?}:{:?}", elem.id, elem.doc, elem.short_id),
        kind_label: if !elem.custom_keywords.is_empty() {
            let kws = elem
                .custom_keywords
                .iter()
                .map(|k| format!("#{k}"))
                .collect::<Vec<_>>()
                .join(" ");
            if elem.kind == syssur_model::SysmlElementKind::Metadata && elem.is_def {
                format!("{kws} Metadata Def")
            } else {
                format!("{kws}{}", if elem.is_def { " Def" } else { "" })
            }
        } else if let Some(ref kw) = elem.custom_keyword {
            format!("#{kw}{}", if elem.is_def { " Def" } else { "" })
        } else {
            format!(
                "{:?}{}",
                elem.kind,
                if elem.is_def { " Def" } else { "" }
            )
        },
        kind_hint: None,
        qualified_name: elem.id.as_str().to_string(),
        short_name: elem.name.clone(),
        source_file: elem.span.file.clone(),
        source_span: non_empty_span(&elem.span),
        origin_label: elem
            .type_ref
            .as_ref()
            .map(|t| format!(": {}", t.short_name())),
        short_id: elem.short_id.clone(),
        doc: elem.doc.clone(),
        type_name: elem.type_ref.as_ref().map(|t| t.short_name().to_string()),
        multiplicity: None,
        modifiers: eff_mods,
        supports_doc: true,
        supports_short_id: true,
        supports_type: false,
        supports_value,
        supports_def_usage: true,
        supports_modifiers: true,
        block_editor: None,
    }
}

fn details_for_port_def(pdef: &syssur_model::PortDef, mods: ElementModifiers) -> ResolvedDetails {
    let dir_str = match pdef.direction {
        PortDirection::In => "in",
        PortDirection::Out => "out",
        PortDirection::InOut => "inout",
    };
    let origin_label = Some(match &pdef.item_type {
        Some(item) => format!("{dir_str} {item}"),
        None => dir_str.to_string(),
    });
    ResolvedDetails {
        key: format!("portdef:{}:{:?}:{:?}", pdef.id, pdef.direction, pdef.item_type),
        kind_label: "Port Definition".to_string(),
        kind_hint: Some("port def".into()),
        qualified_name: pdef.id.as_str().to_string(),
        short_name: pdef.name.clone(),
        source_file: pdef.span.file.clone(),
        source_span: non_empty_span(&pdef.span),
        origin_label,
        short_id: None,
        doc: None,
        type_name: pdef.item_type.clone(),
        multiplicity: None,
        modifiers: mods,
        supports_doc: true,
        supports_short_id: false,
        supports_type: false,
        supports_value: false,
        supports_def_usage: true,
        supports_modifiers: true,
        block_editor: None,
    }
}

fn details_for_part_def(
    graph: &DefinitionGraph,
    pd: &syssur_model::PartDef,
    mods: ElementModifiers,
    resolved_node_key: Option<String>,
) -> ResolvedDetails {
    let eff_attrs: Vec<(AttributeUsage, bool)> = graph
        .effective_attributes_for_def(&pd.id)
        .into_iter()
        .map(|a| {
            let inherited = matches!(a.origin, FeatureOrigin::Inherited(_));
            (a, inherited)
        })
        .collect();
    let eff_ports: Vec<BlockPortSummary> = graph
        .effective_ports_for_def(&pd.id)
        .into_iter()
        .map(|p| BlockPortSummary {
            decl_file: if p.span.file.is_empty() {
                pd.span.file.clone()
            } else {
                p.span.file.clone()
            },
            decl_owner: crate::views::owner_short_from_port_id(&p.id)
                .or_else(|| Some(pd.name.clone())),
            name: p.name,
            type_name: p.port_def.as_ref().map(|d| d.short_name().to_string()),
            is_conjugated: p.is_conjugated,
            direction: p.direction,
            explicit_direction: p.explicit_direction,
        })
        .collect();
    let specializes_str = pd
        .specializes
        .iter()
        .map(|s| s.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let attr_sig: Vec<String> = eff_attrs.iter().map(|(a, _)| a.display_label()).collect();
    let port_sig: Vec<String> = eff_ports
        .iter()
        .map(|p| {
            format!(
                "{}:{}:{:?}:{:?}",
                p.name, p.is_conjugated, p.direction, p.explicit_direction
            )
        })
        .collect();
    let eff_mods = graph
        .element_modifiers
        .get(&pd.id)
        .cloned()
        .unwrap_or(mods);
    let supports_value = eff_mods.value_expr.is_some();
    ResolvedDetails {
        key: format!(
            "partdef:{}:{}:{:?}:{:?}",
            pd.id, specializes_str, attr_sig, port_sig
        ),
        kind_label: "Part Definition".to_string(),
        kind_hint: Some("part def".into()),
        qualified_name: pd.id.as_str().to_string(),
        short_name: pd.name.clone(),
        source_file: pd.span.file.clone(),
        source_span: non_empty_span(&pd.span),
        origin_label: if pd.specializes.is_empty() {
            None
        } else {
            Some(format!(":> {specializes_str}"))
        },
        short_id: None,
        doc: None,
        type_name: None,
        multiplicity: None,
        modifiers: eff_mods,
        supports_doc: true,
        supports_short_id: false,
        supports_type: false,
        supports_value,
        supports_def_usage: true,
        supports_modifiers: true,
        block_editor: Some(BlockEditContext {
            owner_name: pd.name.clone(),
            is_part_def: true,
            specializes: specializes_str,
            attributes: eff_attrs,
            ports: eff_ports,
            node_key: resolved_node_key,
        }),
    }
}

fn details_for_part_usage(
    graph: &DefinitionGraph,
    pu: &syssur_model::PartUsage,
    path: Option<&InstancePath>,
    mods: ElementModifiers,
    resolved_node_key: Option<String>,
) -> ResolvedDetails {
    let origin_label = match &pu.origin {
        FeatureOrigin::Owned => None,
        FeatureOrigin::Inherited(b) => Some(format!("^ Inherited from {}", b.short_name())),
        FeatureOrigin::Subsetted(t) => Some(format!(":> Subsets {}", t.short_name())),
        FeatureOrigin::Redefined(t) => Some(format!(":>> Redefines {}", t.short_name())),
    };
    let mut by_attr: BTreeMap<String, (AttributeUsage, bool)> = BTreeMap::new();
    if let Some(ref td) = pu.type_def {
        for attr in graph.effective_attributes_for_def(td) {
            by_attr.insert(attr.name.clone(), (attr, true));
        }
    }
    for local in &pu.attributes {
        let mut merged = local.clone();
        if let Some((prev, _)) = by_attr.get(&merged.name) {
            if merged.type_name.is_none() {
                merged.type_name = prev.type_name.clone();
            }
            if merged.value_expr.is_none() {
                merged.value_expr = prev.value_expr.clone();
            }
        }
        by_attr.insert(merged.name.clone(), (merged, false));
    }
    let merged_attrs: Vec<(AttributeUsage, bool)> = by_attr.into_values().collect();
    let eff_ports_raw = if pu.ports.is_empty() {
        pu.type_def
            .as_ref()
            .map(|td| graph.effective_ports_for_def(td))
            .unwrap_or_default()
    } else {
        pu.ports.clone()
    };
    let eff_ports: Vec<BlockPortSummary> = eff_ports_raw
        .into_iter()
        .map(|p| BlockPortSummary {
            decl_file: if p.span.file.is_empty() {
                pu.span.file.clone()
            } else {
                p.span.file.clone()
            },
            decl_owner: crate::views::owner_short_from_port_id(&p.id)
                .or_else(|| Some(pu.name.clone())),
            name: p.name,
            type_name: p.port_def.as_ref().map(|d| d.short_name().to_string()),
            is_conjugated: p.is_conjugated,
            direction: p.direction,
            explicit_direction: p.explicit_direction,
        })
        .collect();
    let attr_sig: Vec<String> = merged_attrs
        .iter()
        .map(|(a, inh)| format!("{}({})", a.display_label(), inh))
        .collect();
    let port_sig: Vec<String> = eff_ports
        .iter()
        .map(|p| {
            format!(
                "{}:{}:{:?}:{:?}",
                p.name, p.is_conjugated, p.direction, p.explicit_direction
            )
        })
        .collect();
    ResolvedDetails {
        key: format!(
            "part:{}:{:?}:{:?}:{:?}:{:?}",
            pu.id,
            pu.type_def.as_ref().map(|t| t.as_str()),
            pu.multiplicity,
            attr_sig,
            port_sig
        ),
        kind_label: "Part Usage".to_string(),
        kind_hint: Some("part".into()),
        qualified_name: path
            .map(ToString::to_string)
            .unwrap_or_else(|| pu.id.as_str().to_string()),
        short_name: pu.name.clone(),
        source_file: pu.span.file.clone(),
        source_span: non_empty_span(&pu.span),
        origin_label,
        short_id: None,
        doc: None,
        type_name: pu.type_def.as_ref().map(|t| t.short_name().to_string()),
        multiplicity: pu.multiplicity,
        modifiers: graph
            .element_modifiers
            .get(&pu.id)
            .cloned()
            .unwrap_or(mods),
        supports_doc: true,
        supports_short_id: false,
        supports_type: true,
        supports_value: true,
        supports_def_usage: true,
        supports_modifiers: true,
        block_editor: Some(BlockEditContext {
            owner_name: pu.name.clone(),
            is_part_def: false,
            specializes: String::new(),
            attributes: merged_attrs,
            ports: eff_ports,
            node_key: resolved_node_key,
        }),
    }
}

fn details_for_package(pkg: &syssur_model::PackageNode, mods: ElementModifiers) -> ResolvedDetails {
    ResolvedDetails {
        key: format!("pkg:{}", pkg.id),
        kind_label: "Package".to_string(),
        kind_hint: Some("package".into()),
        qualified_name: pkg.id.as_str().to_string(),
        short_name: pkg.name.clone(),
        source_file: pkg.span.file.clone(),
        source_span: non_empty_span(&pkg.span),
        origin_label: None,
        short_id: None,
        doc: None,
        type_name: None,
        multiplicity: None,
        modifiers: mods,
        supports_doc: true,
        supports_short_id: false,
        supports_type: false,
        supports_value: false,
        supports_def_usage: false,
        supports_modifiers: false,
        block_editor: None,
    }
}

fn details_for_view(view: &syssur_model::ViewDef, mods: ElementModifiers) -> ResolvedDetails {
    ResolvedDetails {
        key: format!("view:{}", view.id),
        kind_label: format!("{:?} View", view.kind),
        kind_hint: Some(if view.is_usage { "view" } else { "view def" }.into()),
        qualified_name: view.id.as_str().to_string(),
        short_name: view.name.clone(),
        source_file: view.span.file.clone(),
        source_span: non_empty_span(&view.span),
        origin_label: None,
        short_id: None,
        doc: view.doc.clone(),
        type_name: view
            .base_views
            .first()
            .map(|b| b.short_name().to_string()),
        multiplicity: None,
        modifiers: mods,
        supports_doc: true,
        supports_short_id: false,
        supports_type: false,
        supports_value: false,
        supports_def_usage: true,
        supports_modifiers: true,
        block_editor: None,
    }
}

fn find_state_recursive<'a>(
    graph: &'a DefinitionGraph,
    target: &ElementId,
    exact_only: bool,
) -> Option<&'a StateNode> {
    fn search<'a>(
        node: &'a StateNode,
        target: &ElementId,
        short: &str,
        exact_only: bool,
    ) -> Option<&'a StateNode> {
        if &node.id == target || (!exact_only && node.name == short) {
            return Some(node);
        }
        for child in &node.children {
            if let Some(found) = search(child, target, short, exact_only) {
                return Some(found);
            }
        }
        None
    }
    let short = target.short_name();
    graph
        .states
        .values()
        .find_map(|root| search(root, target, short, exact_only))
}

pub(crate) fn element_source_span(
    graph: &DefinitionGraph,
    element_id: &ElementId,
) -> Option<(String, usize, usize)> {
    let resolved = resolve_details(graph, None, element_id, None)?;
    let (start, end) = resolved.source_span?;
    Some((resolved.source_file, start, end))
}
