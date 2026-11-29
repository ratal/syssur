use super::requirements::{
    push_requirement_node_recursive, resolve_trace_target_context,
    resolve_visible_requirement_path,
};
use super::sizing::{
    fit_actor_stick_figure_size, fit_comment_note_size, fit_generic_element_size,
    fit_labeled_box_size, fit_package_folder_size, fit_part_block_size, fit_requirement_card_size,
    part_block_container_top_inset, PACKAGE_CONTAINER_HEADER_H,
};
use super::ViewScope;
use crate::canvas::NodeMeta;
use std::collections::{BTreeMap, BTreeSet};
use syssur_layout::{LayoutEdgeSpec, LayoutInput, LayoutNodeSpec, LayoutPortSpec, NodeShape};
use syssur_model::{
    DefinitionGraph, ElementId, FeatureOrigin, InstanceNode, InstancePath, RelationshipKind,
    SysmlElementKind, ViewFilter, ViewKind,
};

fn collect_instantiated_part_defs(
    graph: &DefinitionGraph,
    filter: &ViewFilter,
) -> BTreeSet<ElementId> {
    fn visit_usage(
        graph: &DefinitionGraph,
        u: &syssur_model::PartUsage,
        out: &mut BTreeSet<ElementId>,
    ) {
        if let Some(ref td) = u.type_def {
            out.insert(td.clone());
            if let Some(pd) = graph.resolve_part_def(td) {
                out.insert(pd.id.clone());
            }
        }
        for child in &u.nested_parts {
            visit_usage(graph, child, out);
        }
    }

    let mut out = BTreeSet::new();
    for pd in graph.part_defs.values() {
        if !filter.matches_element(&pd.id) {
            continue;
        }
        for u in &pd.parts {
            visit_usage(graph, u, &mut out);
        }
    }
    for u in graph.top_level_parts.values() {
        if !filter.matches_element(&u.id) {
            continue;
        }
        visit_usage(graph, u, &mut out);
    }
    out
}

fn push_generic_element_node(
    graph: &DefinitionGraph,
    elem: &syssur_model::SysmlElement,
    expanded_keys: &mut BTreeSet<String>,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) -> bool {
    let path = InstancePath::root(elem.id.clone());
    if !expanded_keys.insert(path.canonical_key()) {
        return false;
    }
    if matches!(elem.kind, SysmlElementKind::Comment | SysmlElementKind::TextualRep)
        || (elem.kind == SysmlElementKind::Metadata && !elem.is_def)
    {
        let (stereo, display_label, attributes) = match elem.kind {
            SysmlElementKind::Comment => {
                if elem.is_anonymous && elem.annotated_elements.is_empty() && elem.locale.is_none()
                {
                    ("", String::new(), Vec::new())
                } else {
                    let hdr = match (elem.is_anonymous, elem.locale.as_deref()) {
                        (true, Some(loc)) => format!("locale \"{loc}\""),
                        (true, None) => String::new(),
                        (false, Some(loc)) => format!("{} locale \"{loc}\"", elem.name),
                        (false, None) => elem.name.clone(),
                    };
                    ("«comment»", hdr, Vec::new())
                }
            }
            SysmlElementKind::TextualRep => {
                let hdr = if elem.is_anonymous {
                    String::new()
                } else {
                    elem.name.clone()
                };
                let attrs = elem
                    .language
                    .as_ref()
                    .map(|l| vec![format!("language=\"{l}\"")])
                    .unwrap_or_default();
                ("«rep»", hdr, attrs)
            }
            SysmlElementKind::Metadata => {
                let hdr = match (elem.is_anonymous, &elem.type_ref) {
                    (true, Some(tr)) => format!(": {}", tr.short_name()),
                    (true, None) => String::new(),
                    (false, Some(tr)) => format!("{} : {}", elem.name, tr.short_name()),
                    (false, None) => elem.name.clone(),
                };
                ("«metadata»", hdr, elem.members.clone())
            }
            _ => unreachable!(),
        };
        let (width, height) = fit_comment_note_size(
            stereo,
            (!display_label.is_empty()).then_some(display_label.as_str()),
            &attributes,
            elem.doc.as_deref(),
        );
        input.nodes.push(LayoutNodeSpec {
            path: path.clone(),
            parent: None,
            label: display_label,
            shape: NodeShape::CommentNote,
            width,
            height,
            header_height: 0.0,
            ports: vec![],
            span: elem.span.clone(),
        });
        meta.insert(
            path.canonical_key(),
            NodeMeta {
                is_def: elem.is_def,
                type_name: None,
                type_def: Some(elem.id.clone()),
                specializes: None,
                multiplicity: None,
                source_file: elem.span.file.clone(),
                origin: FeatureOrigin::Owned,
                attributes,
                short_id: elem.short_id.clone(),
                doc: elem.doc.clone(),
                stereotype: stereo.to_string(),
                badges: super::badges_for_element(graph, &elem.id),
            },
        );
        return true;
    }

    let is_individual = graph
        .element_modifiers
        .get(&elem.id)
        .is_some_and(|m| m.is_individual);
    let (shape, stereo): (NodeShape, &str) = match elem.kind {
        SysmlElementKind::Constraint => (
            NodeShape::ConstraintCard,
            if elem.is_def {
                "«constraint def»"
            } else {
                "«constraint»"
            },
        ),
        SysmlElementKind::AssertConstraint => (NodeShape::ConstraintCard, "«assert constraint»"),
        SysmlElementKind::Concern => (
            NodeShape::ConstraintCard,
            if elem.is_def {
                "«concern def»"
            } else {
                "«concern»"
            },
        ),
        SysmlElementKind::Actor => (NodeShape::ActorStickFigure, "«actor»"),
        SysmlElementKind::TerminateAction => (NodeShape::TerminateCross, "«terminate»"),
        SysmlElementKind::UseCase
        | SysmlElementKind::IncludeUseCase
        | SysmlElementKind::AnalysisCase
        | SysmlElementKind::VerificationCase
        | SysmlElementKind::Case => (
            NodeShape::CaseOval,
            match elem.kind {
                SysmlElementKind::UseCase => {
                    if elem.is_def {
                        "«use case def»"
                    } else {
                        "«use case»"
                    }
                }
                SysmlElementKind::IncludeUseCase => "«use case»",
                SysmlElementKind::AnalysisCase => {
                    if elem.is_def {
                        "«analysis def»"
                    } else {
                        "«analysis»"
                    }
                }
                SysmlElementKind::VerificationCase => {
                    if elem.is_def {
                        "«verification def»"
                    } else {
                        "«verification»"
                    }
                }
                _ => {
                    if elem.is_def {
                        "«case def»"
                    } else {
                        "«case»"
                    }
                }
            },
        ),
        _ => (
            NodeShape::GenericElement,
            match elem.kind {
                SysmlElementKind::Item => {
                    if elem.is_def { "«item def»" } else { "«item»" }
                }
                SysmlElementKind::Attribute => {
                    if elem.is_def { "«attribute def»" } else { "«attribute»" }
                }
                SysmlElementKind::Enum => {
                    if elem.is_def { "«enumeration def»" } else { "«enum»" }
                }
                SysmlElementKind::Occurrence => match (elem.is_def, is_individual) {
                    (true, true) => "«individual occurrence def»",
                    (true, false) => "«occurrence def»",
                    (false, true) => "«individual occurrence»",
                    (false, false) => "«occurrence»",
                },
                SysmlElementKind::Timeslice => "«timeslice»",
                SysmlElementKind::Snapshot => "«snapshot»",
                SysmlElementKind::EventOccurrence => "«event occurrence»",
                SysmlElementKind::Calc => {
                    if elem.is_def { "«calc def»" } else { "«calc»" }
                }
                SysmlElementKind::Connection => {
                    if elem.is_def { "«connection def»" } else { "«connection»" }
                }
                SysmlElementKind::Interface => {
                    if elem.is_def { "«interface def»" } else { "«interface»" }
                }
                SysmlElementKind::Allocation => {
                    if elem.is_def { "«allocation def»" } else { "«allocation»" }
                }
                SysmlElementKind::Flow => {
                    if elem.is_def { "«flow def»" } else { "«flow»" }
                }
                SysmlElementKind::Viewpoint => {
                    if elem.is_def { "«viewpoint def»" } else { "«viewpoint»" }
                }
                SysmlElementKind::Rendering => {
                    if elem.is_def { "«rendering def»" } else { "«rendering»" }
                }
                SysmlElementKind::Metadata => "«metadata def»",
                SysmlElementKind::PerformAction => "«perform action»",
                SysmlElementKind::SendAction => "«send action»",
                SysmlElementKind::AcceptAction => "«accept action»",
                SysmlElementKind::AssignAction => "«assign»",
                SysmlElementKind::LoopAction => "«loop»",
                SysmlElementKind::IfAction => "«if»",
                SysmlElementKind::ExhibitState => "«exhibit state»",
                SysmlElementKind::Subject => "«subject»",
                SysmlElementKind::Stakeholder => "«stakeholder»",
                SysmlElementKind::Comment => "«comment»",
                _ => "«element»",
            },
        ),
    };
    let is_abstract = graph
        .element_modifiers
        .get(&elem.id)
        .is_some_and(|m| m.is_abstract);
    let keywords: Vec<&str> = if !elem.custom_keywords.is_empty() {
        elem.custom_keywords.iter().map(String::as_str).collect()
    } else if let Some(kw) = elem.custom_keyword.as_deref() {
        vec![kw]
    } else {
        Vec::new()
    };
    let stereo_owned = if elem.kind == SysmlElementKind::Metadata && elem.is_def {
        let mut parts: Vec<String> = Vec::new();
        if is_abstract {
            parts.push("abstract".to_string());
        }
        for kw in &keywords {
            parts.push(format!("#{kw}"));
        }
        parts.push("metadata def".to_string());
        format!("«{}»", parts.join(" "))
    } else if !keywords.is_empty() {
        let kw_prefix = keywords
            .iter()
            .map(|k| format!("#{k}"))
            .collect::<Vec<_>>()
            .join(" ");
        if elem.is_def {
            format!("«{kw_prefix} def»")
        } else {
            format!("«{kw_prefix}»")
        }
    } else {
        stereo.to_string()
    };
    let stereo = stereo_owned.as_str();
    let type_name = elem.type_ref.as_ref().map(|t| t.short_name().to_string());
    let specializes = (!elem.specializes.is_empty()).then(|| {
        elem.specializes
            .iter()
            .map(|s| s.short_name())
            .collect::<Vec<_>>()
            .join(", ")
    });
    let mut display_attrs = elem.members.clone();
    if let Some(ref res) = elem.result_expr {
        display_attrs.push(format!("= {res}"));
    }
    let (width, height) = if shape == NodeShape::ConstraintCard {
        fit_requirement_card_size(
            stereo,
            elem.short_id.as_deref(),
            &elem.name,
            type_name.as_deref(),
            &display_attrs,
            elem.doc.as_deref(),
        )
    } else if shape == NodeShape::CaseOval && (elem.doc.is_some() || !display_attrs.is_empty()) {
        let (w, h) = fit_requirement_card_size(
            stereo,
            elem.short_id.as_deref(),
            &elem.name,
            type_name.as_deref(),
            &display_attrs,
            elem.doc.as_deref(),
        );
        (w, h + 16.0)
    } else if shape == NodeShape::ActorStickFigure {
        fit_actor_stick_figure_size(&elem.name, type_name.as_deref())
    } else if shape == NodeShape::TerminateCross {
        (28.0, 28.0)
    } else {
        let (mut w, mut h) = fit_generic_element_size(
            stereo,
            &elem.name,
            type_name.as_deref(),
            shape,
            elem.doc.is_some(),
        );
        if !display_attrs.is_empty() {
            let attr_w = display_attrs
                .iter()
                .take(8)
                .map(|a| a.chars().count() as f32 * 6.8 + 20.0)
                .fold(0.0f32, f32::max);
            w = w.max(attr_w).min(420.0);
            let shown = display_attrs.len().min(8) + usize::from(display_attrs.len() > 8);
            h = h.max(44.0 + shown as f32 * 14.5 + 8.0);
        }
        (w, h)
    };
    input.nodes.push(LayoutNodeSpec {
        path: path.clone(),
        parent: None,
        label: elem.name.clone(),
        shape,
        width,
        height,
        header_height: 0.0,
        ports: vec![],
        span: elem.span.clone(),
    });
    meta.insert(
        path.canonical_key(),
        NodeMeta {
            is_def: elem.is_def,
            type_name,
            type_def: Some(elem.id.clone()),
            specializes,
            multiplicity: None,
            source_file: elem.span.file.clone(),
            origin: FeatureOrigin::Owned,
            attributes: display_attrs,
            short_id: elem.short_id.clone(),
            doc: elem.doc.clone(),
            stereotype: stereo_owned,
            badges: super::badges_for_element(graph, &elem.id),
        },
    );
    true
}

fn is_case_element_kind(kind: SysmlElementKind) -> bool {
    matches!(
        kind,
        SysmlElementKind::UseCase
            | SysmlElementKind::Case
            | SysmlElementKind::AnalysisCase
            | SysmlElementKind::VerificationCase
    )
}

fn expand_case_element_children(
    graph: &DefinitionGraph,
    owner: &syssur_model::SysmlElement,
    expanded_keys: &mut BTreeSet<String>,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) {
    let prefix = format!("{}::", owner.id.as_str());
    let mut direct_children: Vec<&syssur_model::SysmlElement> = graph
        .generic_elements
        .values()
        .filter(|g| {
            g.id.as_str()
                .strip_prefix(&prefix)
                .is_some_and(|rest| !rest.contains("::"))
        })
        .collect();
    direct_children.sort_by(|a, b| a.span.cmp(&b.span).then_with(|| a.id.cmp(&b.id)));

    let case_path = InstancePath::root(owner.id.clone());
    let mut owner_actors: BTreeMap<String, InstancePath> = BTreeMap::new();

    for (idx, child) in direct_children.iter().enumerate() {
        match child.kind {
            SysmlElementKind::Subject => {
                push_generic_element_node(graph, child, expanded_keys, input, meta);
                input.edges.push(LayoutEdgeSpec {
                    id: format!("case_subj#{}#{idx}", owner.id),
                    source_node: case_path.clone(),
                    source_port: None,
                    target_node: InstancePath::root(child.id.clone()),
                    target_port: None,
                    kind: RelationshipKind::Connection,
                    label: None,
                    guard: None,
                    span: child.span.clone(),
                });
            }
            SysmlElementKind::Actor | SysmlElementKind::Stakeholder => {
                push_generic_element_node(graph, child, expanded_keys, input, meta);
                let actor_path = InstancePath::root(child.id.clone());
                owner_actors.insert(child.name.clone(), actor_path.clone());
                owner_actors.insert(child.id.as_str().to_string(), actor_path.clone());
                owner_actors.insert(format!("{}::{}", owner.name, child.name), actor_path.clone());
                input.edges.push(LayoutEdgeSpec {
                    id: format!("case_actor#{}#{idx}", owner.id),
                    source_node: actor_path,
                    source_port: None,
                    target_node: case_path.clone(),
                    target_port: None,
                    kind: RelationshipKind::Connection,
                    label: None,
                    guard: None,
                    span: child.span.clone(),
                });
            }
            _ => {}
        }
    }

    let mut actor_inc_edges = BTreeSet::new();
    for (idx, child) in direct_children.iter().enumerate() {
        if !matches!(
            child.kind,
            SysmlElementKind::IncludeUseCase
                | SysmlElementKind::UseCase
                | SysmlElementKind::Case
                | SysmlElementKind::AnalysisCase
                | SysmlElementKind::VerificationCase
        ) {
            continue;
        }
        let mut effective_child = (*child).clone();
        if effective_child.doc.is_none() {
            if let Some(ref tr) = effective_child.type_ref {
                let def_elem = graph.generic_elements.get(tr).or_else(|| {
                    graph.generic_elements.values().find(|d| {
                        d.is_def
                            && (d.id.short_name() == tr.short_name() || d.name == tr.short_name())
                    })
                });
                if let Some(def_elem) = def_elem {
                    effective_child.doc = def_elem.doc.clone();
                }
            }
        }
        push_generic_element_node(graph, &effective_child, expanded_keys, input, meta);
        let inc_path = InstancePath::root(child.id.clone());
        let (edge_id, kind, label) = if child.kind == SysmlElementKind::IncludeUseCase {
            (
                format!("case_inc#{}#{idx}", owner.id),
                RelationshipKind::Include,
                Some("«include»".to_string()),
            )
        } else {
            (
                format!("case_sub#{}#{idx}", owner.id),
                RelationshipKind::Composition,
                None,
            )
        };
        input.edges.push(LayoutEdgeSpec {
            id: edge_id,
            source_node: case_path.clone(),
            source_port: None,
            target_node: inc_path.clone(),
            target_port: None,
            kind,
            label,
            guard: None,
            span: child.span.clone(),
        });

        let inc_prefix = format!("{}::", child.id.as_str());
        for (a_idx, sub_actor) in graph
            .generic_elements
            .values()
            .filter(|g| {
                g.kind == SysmlElementKind::Actor
                    && g.id
                        .as_str()
                        .strip_prefix(&inc_prefix)
                        .is_some_and(|rest| !rest.contains("::"))
            })
            .enumerate()
        {
            let bound_expr = graph
                .element_modifiers
                .get(&sub_actor.id)
                .and_then(|m| m.value_expr.as_deref());
            let bound_actor_path = bound_expr
                .and_then(|expr| {
                    owner_actors
                        .get(expr)
                        .or_else(|| expr.rsplit("::").next().and_then(|s| owner_actors.get(s)))
                })
                .or_else(|| owner_actors.get(&sub_actor.name));
            if let Some(actor_path) = bound_actor_path {
                if actor_inc_edges.insert((actor_path.canonical_key(), inc_path.canonical_key())) {
                    input.edges.push(LayoutEdgeSpec {
                        id: format!("case_inc_actor#{}#{idx}#{a_idx}", owner.id),
                        source_node: actor_path.clone(),
                        source_port: None,
                        target_node: inc_path.clone(),
                        target_port: None,
                        kind: RelationshipKind::Connection,
                        label: None,
                        guard: None,
                        span: sub_actor.span.clone(),
                    });
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn view_compartment_lines(view: &syssur_model::ViewDef) -> Vec<String> {
    let mut lines = Vec::new();
    if !view.viewpoints.is_empty() {
        lines.push("## viewpoints".to_string());
        for vp in &view.viewpoints {
            lines.push(vp.clone());
        }
    }
    if !view.expose_patterns.is_empty() {
        lines.push("## exposes".to_string());
        for pat in &view.expose_patterns {
            lines.push(pat.clone());
        }
    }
    let filters = if !view.filter_expressions_raw.is_empty() {
        &view.filter_expressions_raw
    } else {
        &view.element_filters
    };
    if !filters.is_empty() {
        lines.push("## filters".to_string());
        for flt in filters {
            lines.push(flt.clone());
        }
    }
    if let Some(ref rendering) = view.rendering {
        lines.push("## rendering".to_string());
        lines.push(rendering.clone());
    }
    if !view.child_views.is_empty() {
        lines.push("## views".to_string());
        for cv in &view.child_views {
            lines.push(cv.short_name().to_string());
        }
    }
    lines
}

fn push_view_node(
    graph: &DefinitionGraph,
    view: &syssur_model::ViewDef,
    expanded_keys: &mut BTreeSet<String>,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) -> bool {
    let path = InstancePath::root(view.id.clone());
    if !expanded_keys.insert(path.canonical_key()) {
        return false;
    }
    let is_abstract = graph
        .element_modifiers
        .get(&view.id)
        .is_some_and(|m| m.is_abstract);
    let stereo = match (view.is_usage, is_abstract) {
        (true, true) => "«abstract view»",
        (true, false) => "«view»",
        (false, true) => "«abstract view def»",
        (false, false) => "«view def»",
    };
    let type_name = view
        .is_usage
        .then(|| view.base_views.first().map(|b| b.short_name().to_string()))
        .flatten();
    let specializes = (!view.is_usage)
        .then(|| view.base_views.first().map(|b| b.short_name().to_string()))
        .flatten();
    let title_suffix = type_name.as_deref().or(specializes.as_deref());
    let display_attrs = view_compartment_lines(view);

    let (mut width, mut height) = fit_generic_element_size(
        stereo,
        &view.name,
        title_suffix,
        NodeShape::GenericElement,
        view.doc.is_some(),
    );
    if !display_attrs.is_empty() {
        let attr_w = display_attrs
            .iter()
            .take(18)
            .map(|a| {
                let s = a.strip_prefix("## ").unwrap_or(a.as_str());
                s.chars().count() as f32 * 6.8 + 24.0
            })
            .fold(0.0f32, f32::max);
        width = width.max(attr_w).min(440.0);
        let mut comp_h = 6.0f32;
        for (idx, item) in display_attrs.iter().take(18).enumerate() {
            if item.starts_with("## ") {
                if idx > 0 {
                    comp_h += 3.0;
                }
                comp_h += 12.5;
            } else {
                comp_h += 14.5;
            }
        }
        if display_attrs.len() > 18 {
            comp_h += 14.5;
        }
        height = height.max(44.0 + comp_h + 6.0);
    }

    input.nodes.push(LayoutNodeSpec {
        path: path.clone(),
        parent: None,
        label: view.name.clone(),
        shape: NodeShape::GenericElement,
        width,
        height,
        header_height: 0.0,
        ports: vec![],
        span: view.span.clone(),
    });
    meta.insert(
        path.canonical_key(),
        NodeMeta {
            is_def: !view.is_usage,
            type_name,
            type_def: Some(view.id.clone()),
            specializes,
            multiplicity: None,
            source_file: view.span.file.clone(),
            origin: FeatureOrigin::Owned,
            attributes: display_attrs,
            short_id: None,
            doc: view.doc.clone(),
            stereotype: stereo.to_string(),
            badges: super::badges_for_element(graph, &view.id),
        },
    );
    true
}

#[allow(clippy::too_many_arguments)]
fn populate_filtered_structural_nodes(
    graph: &DefinitionGraph,
    view_kind: ViewKind,
    include_root_parent: bool,
    filter: &ViewFilter,
    max_part_defs: usize,
    max_extras: usize,
    active_view_id: Option<&ElementId>,
    expanded_keys: &mut BTreeSet<String>,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) {
    let part_def_roots: Vec<ElementId> = graph
        .part_defs
        .keys()
        .filter(|id| filter.matches_element(id))
        .cloned()
        .collect();
    let instantiated_types = collect_instantiated_part_defs(graph, filter);

    let max_depth = if view_kind == ViewKind::Interconnection {
        4
    } else {
        2
    };
    let expand_matched_descendants = view_kind == ViewKind::Interconnection;

    let before_count = input.nodes.len();
    if view_kind == ViewKind::General
        && filter.allows_metaclass("Package")
        && !filter.expose_patterns.is_empty()
    {
        let explicit_pkg_filter = filter
            .element_filters
            .iter()
            .any(|f| f.contains("Package"));
        let mut matched_pkgs: Vec<&syssur_model::PackageNode> = graph
            .packages
            .values()
            .filter(|pkg| {
                if !filter.matches_element(&pkg.id) {
                    return false;
                }
                let is_exact = filter.expose_patterns.iter().any(|p| {
                    !p.ends_with("::*")
                        && !p.ends_with("::**")
                        && (p == pkg.id.as_str() || pkg.id.as_str().ends_with(&format!("::{p}")))
                });
                let is_recursive_root = filter.expose_patterns.iter().any(|p| {
                    p.strip_suffix("::**").is_some_and(|prefix| {
                        pkg.id.as_str() == prefix
                            || pkg.id.as_str().ends_with(&format!("::{prefix}"))
                    })
                });
                if is_recursive_root && !is_exact && !explicit_pkg_filter {
                    let has_child_pkgs = graph.packages.keys().any(|other| {
                        other != &pkg.id
                            && other.as_str().starts_with(&format!("{}::", pkg.id.as_str()))
                    });
                    let has_direct_parts = graph.part_defs.keys().any(|id| {
                        id.as_str()
                            .strip_prefix(&format!("{}::", pkg.id.as_str()))
                            .is_some_and(|r| !r.contains("::"))
                    });
                    return has_child_pkgs && !has_direct_parts;
                }
                true
            })
            .collect();
        matched_pkgs.sort_by(|a, b| {
            let depth_a = a.id.as_str().matches("::").count();
            let depth_b = b.id.as_str().matches("::").count();
            depth_a
                .cmp(&depth_b)
                .then_with(|| a.span.cmp(&b.span))
                .then_with(|| a.id.cmp(&b.id))
        });
        let matched_pkg_ids: BTreeSet<ElementId> =
            matched_pkgs.iter().map(|p| p.id.clone()).collect();
        for pkg in matched_pkgs {
            let path = InstancePath::root(pkg.id.clone());
            if !expanded_keys.insert(path.canonical_key()) {
                continue;
            }
            let parent_pkg = pkg
                .id
                .as_str()
                .rsplit_once("::")
                .map(|(p, _)| ElementId::new(p))
                .filter(|pid| matched_pkg_ids.contains(pid));
            let has_child_nodes = matched_pkg_ids.iter().any(|other| {
                other != &pkg.id
                    && other
                        .as_str()
                        .rsplit_once("::")
                        .is_some_and(|(p, _)| p == pkg.id.as_str())
            });
            let (width, height) = fit_package_folder_size(&pkg.name, &[], has_child_nodes);
            input.nodes.push(LayoutNodeSpec {
                path: path.clone(),
                parent: parent_pkg.map(InstancePath::root),
                label: pkg.name.clone(),
                shape: NodeShape::PackageFolder,
                width,
                height,
                header_height: if has_child_nodes {
                    PACKAGE_CONTAINER_HEADER_H
                } else {
                    0.0
                },
                ports: vec![],
                span: pkg.span.clone(),
            });
            meta.insert(
                path.canonical_key(),
                NodeMeta {
                    is_def: false,
                    type_name: None,
                    type_def: Some(pkg.id.clone()),
                    specializes: None,
                    multiplicity: None,
                    source_file: pkg.span.file.clone(),
                    origin: FeatureOrigin::Owned,
                    attributes: vec![],
                    short_id: None,
                    doc: None,
                    stereotype: pkg.stereotype().to_string(),
                    badges: super::badges_for_element(graph, &pkg.id),
                },
            );
        }
    }

    let mut shown_part_defs = 0usize;
    if filter.allows_metaclass("PartDefinition") {
        for root in &part_def_roots {
            if shown_part_defs >= max_part_defs {
                break;
            }
            if let Some(tree) = InstanceNode::expand_from_graph(graph, root, max_depth) {
                if !filter.expose_patterns.is_empty()
                    || !tree.children.is_empty()
                    || !instantiated_types.contains(root)
                    || graph.part_defs.len() <= 6
                {
                    shown_part_defs += 1;
                    collect_layout_nodes_filtered(
                        graph,
                        &tree,
                        None,
                        include_root_parent,
                        Some(filter),
                        expand_matched_descendants,
                        expanded_keys,
                        input,
                        meta,
                    );
                }
            }
        }
    }

    if filter.allows_metaclass("PartUsage") {
        for root_id in graph.top_level_parts.keys() {
            let root_prefix = format!("{}::", root_id.as_str());
            let root_relevant = filter.expose_patterns.is_empty()
                || filter.matches_element(root_id)
                || filter
                    .expose_patterns
                    .iter()
                    .any(|p| p.starts_with(&root_prefix));
            if !root_relevant {
                continue;
            }
            if let Some(tree) = InstanceNode::expand_from_graph(graph, root_id, max_depth.max(3)) {
                collect_layout_nodes_filtered(
                    graph,
                    &tree,
                    None,
                    include_root_parent,
                    Some(filter),
                    expand_matched_descendants,
                    expanded_keys,
                    input,
                    meta,
                );
            }
        }
    }

    if input.nodes.len() == before_count
        && filter.allows_metaclass("PartDefinition")
        && filter.filter_exprs.is_empty()
    {
        for root in part_def_roots.iter().take(max_part_defs) {
            if let Some(tree) = InstanceNode::expand_from_graph(graph, root, max_depth) {
                collect_layout_nodes_filtered(
                    graph,
                    &tree,
                    None,
                    include_root_parent,
                    Some(filter),
                    expand_matched_descendants,
                    expanded_keys,
                    input,
                    meta,
                );
            }
        }
    }

    if view_kind != ViewKind::General {
        return;
    }

    let mut extra_count = 0usize;
    for req in graph.requirements.values() {
        if extra_count >= max_extras {
            break;
        }
        let req_meta = if req.is_usage {
            "RequirementUsage"
        } else {
            "RequirementDefinition"
        };
        if super::filter_allows_element(graph, filter, &req.id, req_meta)
            && filter.matches_element(&req.id)
        {
            push_requirement_node_recursive(
                graph,
                req,
                expanded_keys,
                &mut extra_count,
                max_extras,
                input,
                meta,
            );
        }
    }

    for st in graph.states.values() {
        if extra_count >= max_extras {
            break;
        }
        let st_meta = if st.is_def {
            "StateDefinition"
        } else {
            "StateUsage"
        };
        if super::filter_allows_element(graph, filter, &st.id, st_meta)
            && filter.matches_element(&st.id)
        {
            let path = InstancePath::root(st.id.clone());
            if expanded_keys.insert(path.canonical_key()) {
                extra_count += 1;
                let st_stereo = match (st.is_def, st.is_parallel) {
                    (true, true) => "«parallel state def»".to_string(),
                    (true, false) => "«state def»".to_string(),
                    (false, true) => "«parallel state»".to_string(),
                    (false, false) => "«state»".to_string(),
                };
                let mut st_attrs = Vec::new();
                if let Some(ref e) = st.entry_action {
                    st_attrs.push(format!("entry / {e}"));
                }
                if let Some(ref d) = st.do_action {
                    st_attrs.push(format!("do / {d}"));
                }
                if let Some(ref x) = st.exit_action {
                    st_attrs.push(format!("exit / {x}"));
                }
                let (mut width, mut height) =
                    fit_labeled_box_size(&st_stereo, &st.name, false, 130.0);
                if !st_attrs.is_empty() {
                    let attr_w = st_attrs
                        .iter()
                        .map(|a| a.chars().count() as f32 * 6.8 + 20.0)
                        .fold(0.0f32, f32::max);
                    width = width.max(attr_w).min(420.0);
                    height = height.max(46.0 + st_attrs.len() as f32 * 14.5 + 8.0);
                }
                input.nodes.push(LayoutNodeSpec {
                    path: path.clone(),
                    parent: None,
                    label: st.name.clone(),
                    shape: NodeShape::StateBox,
                    width,
                    height,
                    header_height: 0.0,
                    ports: vec![],
                    span: st.span.clone(),
                });
                meta.insert(
                    path.canonical_key(),
                    NodeMeta {
                        is_def: st.is_def,
                        type_name: st.type_def.as_ref().map(|t| t.short_name().to_string()),
                        type_def: st.type_def.clone().or_else(|| Some(st.id.clone())),
                        specializes: None,
                        multiplicity: None,
                        source_file: st.span.file.clone(),
                        origin: FeatureOrigin::Owned,
                        attributes: st_attrs,
                        short_id: None,
                        doc: st.doc.clone(),
                        stereotype: st_stereo,
                        badges: super::badges_for_element(graph, &st.id),
                    },
                );
            }
        }
    }

    for elem in graph.generic_elements.values() {
        if extra_count >= max_extras {
            break;
        }
        if matches!(
            elem.kind,
            SysmlElementKind::Actor
                | SysmlElementKind::Subject
                | SysmlElementKind::Stakeholder
                | SysmlElementKind::IncludeUseCase
        ) {
            if let Some((parent_raw, _)) = elem.id.as_str().rsplit_once("::") {
                if graph.generic_elements.contains_key(&ElementId::new(parent_raw)) {
                    continue;
                }
            }
        }
        let elem_metaclass = sysml_metaclass_for_generic(elem.kind, elem.is_def);
        if !super::filter_allows_element(graph, filter, &elem.id, elem_metaclass) {
            continue;
        }
        if !filter.matches_element(&elem.id) {
            continue;
        }
        if push_generic_element_node(graph, elem, expanded_keys, input, meta) {
            extra_count += 1;
            if is_case_element_kind(elem.kind) {
                expand_case_element_children(graph, elem, expanded_keys, input, meta);
            }
        }
    }

    for view in graph.views.values() {
        if extra_count >= max_extras {
            break;
        }
        if active_view_id == Some(&view.id) {
            continue;
        }
        let vmeta = if view.is_usage {
            "ViewUsage"
        } else {
            "ViewDefinition"
        };
        if !super::filter_allows_element(graph, filter, &view.id, vmeta) {
            continue;
        }
        if !filter.matches_element(&view.id) {
            continue;
        }
        if push_view_node(graph, view, expanded_keys, input, meta) {
            extra_count += 1;
        }
    }
}

pub(super) fn build_structural_layout(
    graph: &DefinitionGraph,
    scope: &ViewScope,
    view_kind: ViewKind,
    filter: Option<&ViewFilter>,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) {
    let mut expanded_keys = BTreeSet::new();
    let include_root_parent = view_kind == ViewKind::Interconnection;

    match scope {
        ViewScope::SysmlView(active_vid) => {
            let f = filter.cloned().unwrap_or_default();
            populate_filtered_structural_nodes(
                graph,
                view_kind,
                include_root_parent,
                &f,
                48,
                usize::MAX,
                Some(active_vid),
                &mut expanded_keys,
                input,
                meta,
            );
        }
        ViewScope::AdHocRoot(root_id) => {
            if let Some(tree) = InstanceNode::expand_from_graph(graph, root_id, 4) {
                collect_layout_nodes_filtered(
                    graph,
                    &tree,
                    None,
                    include_root_parent,
                    None,
                    view_kind == ViewKind::Interconnection,
                    &mut expanded_keys,
                    input,
                    meta,
                );
            } else if let Some(pkg) = graph.packages.get(root_id) {
                let mut expose_patterns = vec![format!("{}::**", root_id.as_str())];
                for m in &pkg.filtered_members {
                    expose_patterns.push(m.as_str().to_string());
                }
                let pkg_filter = ViewFilter {
                    expose_patterns,
                    element_filters: Vec::new(),
                    filter_exprs: pkg.filter_exprs.clone(),
                    include_relationships: Vec::new(),
                };
                populate_filtered_structural_nodes(
                    graph,
                    view_kind,
                    include_root_parent,
                    &pkg_filter,
                    48,
                    48,
                    None,
                    &mut expanded_keys,
                    input,
                    meta,
                );
                if input.nodes.is_empty() {
                    if let Some(pkg) = graph.packages.get(root_id) {
                        let path = InstancePath::root(pkg.id.clone());
                        if expanded_keys.insert(path.canonical_key()) {
                            let (width, height) = fit_package_folder_size(&pkg.name, &[], false);
                            input.nodes.push(LayoutNodeSpec {
                                path: path.clone(),
                                parent: None,
                                label: pkg.name.clone(),
                                shape: NodeShape::PackageFolder,
                                width,
                                height,
                                header_height: 0.0,
                                ports: vec![],
                                span: pkg.span.clone(),
                            });
                            meta.insert(
                                path.canonical_key(),
                                NodeMeta {
                                    is_def: false,
                                    type_name: None,
                                    type_def: Some(pkg.id.clone()),
                                    specializes: None,
                                    multiplicity: None,
                                    source_file: pkg.span.file.clone(),
                                    origin: FeatureOrigin::Owned,
                                    attributes: vec![],
                                    short_id: None,
                                    doc: None,
                                    stereotype: pkg.stereotype().to_string(),
                                    badges: super::badges_for_element(graph, &pkg.id),
                                },
                            );
                        }
                    }
                }
            } else if let Some(elem) = graph.generic_elements.get(root_id) {
                push_generic_element_node(graph, elem, &mut expanded_keys, input, meta);
                if is_case_element_kind(elem.kind) {
                    expand_case_element_children(graph, elem, &mut expanded_keys, input, meta);
                }
                if elem.kind == SysmlElementKind::Viewpoint {
                    let vp_path = InstancePath::root(elem.id.clone());
                    let prefix = format!("{}::", root_id.as_str());
                    let nested: Vec<_> = graph
                        .generic_elements
                        .values()
                        .filter(|g| g.id.as_str().starts_with(&prefix))
                        .cloned()
                        .collect();
                    for (idx, g) in nested.iter().enumerate() {
                        push_generic_element_node(graph, g, &mut expanded_keys, input, meta);
                        let child_path = InstancePath::root(g.id.clone());
                        let (vp_kind, vp_lbl) = if g.kind == SysmlElementKind::Concern {
                            (RelationshipKind::Frame, Some("«frame»".to_string()))
                        } else {
                            (RelationshipKind::Composition, None)
                        };
                        input.edges.push(LayoutEdgeSpec {
                            id: format!("vp_comp#{idx}"),
                            source_node: vp_path.clone(),
                            source_port: None,
                            target_node: child_path.clone(),
                            target_port: None,
                            kind: vp_kind,
                            label: vp_lbl,
                            guard: None,
                            span: g.span.clone(),
                        });
                        if let Some(ref tr) = g.type_ref {
                            let def_elem = graph.generic_elements.get(tr).or_else(|| {
                                graph.generic_elements.values().find(|d| {
                                    d.is_def
                                        && (d.id.short_name() == tr.short_name()
                                            || d.name == tr.short_name())
                                })
                            });
                            if let Some(def_elem) = def_elem {
                                push_generic_element_node(
                                    graph,
                                    def_elem,
                                    &mut expanded_keys,
                                    input,
                                    meta,
                                );
                                input.edges.push(LayoutEdgeSpec {
                                    id: format!("vp_type#{idx}"),
                                    source_node: child_path,
                                    source_port: None,
                                    target_node: InstancePath::root(def_elem.id.clone()),
                                    target_port: None,
                                    kind: RelationshipKind::Specialization,
                                    label: Some("«type»".to_string()),
                                    guard: None,
                                    span: g.span.clone(),
                                });
                            }
                        }
                    }
                    for (idx, link) in graph.trace_links.iter().enumerate() {
                        if link.requirement == elem.id
                            || link.requirement.short_name() == elem.name
                        {
                            let resolved = resolve_trace_target_context(
                                graph,
                                &link.target,
                                link.kind,
                                &link.span.file,
                            );
                            let path = InstancePath::root(resolved.element_id.clone());
                            if expanded_keys.insert(path.canonical_key()) {
                                let (width, height) = if resolved.shape == NodeShape::PartBlock {
                                    fit_part_block_size(
                                        &resolved.stereotype,
                                        &resolved.label,
                                        resolved.type_name.as_deref(),
                                        None,
                                        None,
                                        &FeatureOrigin::Owned,
                                        &resolved.attributes,
                                        0,
                                    )
                                } else {
                                    fit_generic_element_size(
                                        &resolved.stereotype,
                                        &resolved.label,
                                        resolved.type_name.as_deref(),
                                        resolved.shape,
                                        false,
                                    )
                                };
                                let header_height = if resolved.shape == NodeShape::PartBlock {
                                    part_block_container_top_inset(
                                        &FeatureOrigin::Owned,
                                        &resolved.attributes,
                                    )
                                } else {
                                    0.0
                                };
                                input.nodes.push(LayoutNodeSpec {
                                    path: path.clone(),
                                    parent: None,
                                    label: resolved.label,
                                    shape: resolved.shape,
                                    width,
                                    height,
                                    header_height,
                                    ports: vec![],
                                    span: resolved.span,
                                });
                                meta.insert(
                                    path.canonical_key(),
                                    NodeMeta {
                                        is_def: resolved.is_def,
                                        type_name: resolved.type_name,
                                        type_def: resolved.type_def.or(Some(resolved.element_id)),
                                        specializes: None,
                                        multiplicity: None,
                                        source_file: resolved.source_file,
                                        origin: FeatureOrigin::Owned,
                                        attributes: resolved.attributes,
                                        short_id: None,
                                        doc: None,
                                        stereotype: resolved.stereotype,
                                        badges: Vec::new(),
                                    },
                                );
                            }
                            let lbl = if link.kind == RelationshipKind::Verify {
                                "«verify»"
                            } else {
                                "«satisfy»"
                            };
                            input.edges.push(LayoutEdgeSpec {
                                id: format!("vp_trace#{idx}"),
                                source_node: path,
                                source_port: None,
                                target_node: vp_path.clone(),
                                target_port: None,
                                kind: link.kind,
                                label: Some(lbl.to_string()),
                                guard: None,
                                span: link.span.clone(),
                            });
                        }
                    }
                }
            } else if let Some(req) = graph.requirements.get(root_id) {
                let mut extra_count = 0usize;
                push_requirement_node_recursive(
                    graph,
                    req,
                    &mut expanded_keys,
                    &mut extra_count,
                    48,
                    input,
                    meta,
                );
            } else if let Some(view) = graph.views.get(root_id) {
                push_view_node(graph, view, &mut expanded_keys, input, meta);
                for base_id in &view.base_views {
                    if let Some(base_view) = graph.views.get(base_id).or_else(|| {
                        let s = base_id.short_name();
                        graph.views.values().find(|v| v.name == s || v.id.short_name() == s)
                    }) {
                        push_view_node(graph, base_view, &mut expanded_keys, input, meta);
                    }
                }
                if let Some(ref rname) = view.rendering {
                    let rshort = rname.rsplit("::").next().unwrap_or(rname);
                    if let Some(rend) = graph.generic_elements.get(&ElementId::new(rname)).or_else(|| {
                        graph.generic_elements.values().find(|g| {
                            g.kind == SysmlElementKind::Rendering
                                && (g.name == rshort || g.id.short_name() == rshort)
                        })
                    }) {
                        push_generic_element_node(graph, rend, &mut expanded_keys, input, meta);
                    }
                }
                for vp in &view.viewpoints {
                    let vp_tok = vp.split(':').next().unwrap_or(vp).trim();
                    let vp_short = vp_tok.rsplit("::").next().unwrap_or(vp_tok);
                    if let Some(vpe) = graph
                        .generic_elements
                        .get(&ElementId::new(vp_tok))
                        .or_else(|| {
                            graph.generic_elements.values().find(|g| {
                                g.kind == SysmlElementKind::Viewpoint
                                    && (g.name == vp_short || g.id.short_name() == vp_short)
                            })
                        })
                    {
                        push_generic_element_node(graph, vpe, &mut expanded_keys, input, meta);
                    }
                }
                let mut pushed_exposed = 0usize;
                for pat in &view.expose_patterns {
                    if pushed_exposed >= 24 {
                        break;
                    }
                    let pat_base = pat
                        .trim_end_matches("::**")
                        .trim_end_matches("::*")
                        .trim();
                    let pat_short = pat_base.rsplit("::").next().unwrap_or(pat_base);
                    if let Some(pd) = graph.part_defs.get(&ElementId::new(pat_base)).or_else(|| {
                        graph.part_defs.values().find(|p| p.name == pat_short)
                    }) {
                        if let Some(tree) = InstanceNode::expand_from_graph(graph, &pd.id, 1) {
                            collect_layout_nodes_filtered(
                                graph,
                                &tree,
                                None,
                                include_root_parent,
                                None,
                                false,
                                &mut expanded_keys,
                                input,
                                meta,
                            );
                            pushed_exposed += 1;
                        }
                    } else if let Some(req) = graph.requirements.get(&ElementId::new(pat_base)).or_else(|| {
                        graph.requirements.values().find(|r| r.name == pat_short)
                    }) {
                        push_requirement_node_recursive(
                            graph,
                            req,
                            &mut expanded_keys,
                            &mut pushed_exposed,
                            24,
                            input,
                            meta,
                        );
                    } else if let Some(v) = graph.views.get(&ElementId::new(pat_base)).or_else(|| {
                        graph.views.values().find(|v| v.name == pat_short)
                    }) {
                        if push_view_node(graph, v, &mut expanded_keys, input, meta) {
                            pushed_exposed += 1;
                        }
                    } else if let Some(g) = graph.generic_elements.get(&ElementId::new(pat_base)).or_else(|| {
                        graph.generic_elements.values().find(|g| g.name == pat_short)
                    }) {
                        if push_generic_element_node(graph, g, &mut expanded_keys, input, meta) {
                            pushed_exposed += 1;
                        }
                    }
                }
            }
        }
    }

    let visible_by_short: BTreeMap<String, InstancePath> = input
        .nodes
        .iter()
        .map(|n| (n.label.clone(), n.path.clone()))
        .collect();

    for (idx, conn) in graph.connections.iter().enumerate() {
        if let Some(f) = filter {
            if !f.allows_relationship(conn.kind) {
                continue;
            }
        }
        let (src_part, src_port) = split_port_ref(&conn.source_path);
        let (dst_part, dst_port) = split_port_ref(&conn.target_path);
        if let (Some(src_node), Some(dst_node)) = (
            resolve_connection_node_path(src_part, &conn.owner_scope, &input.nodes, &visible_by_short),
            resolve_connection_node_path(dst_part, &conn.owner_scope, &input.nodes, &visible_by_short),
        ) {
            input.edges.push(LayoutEdgeSpec {
                id: format!("{}#{idx}", conn.id),
                source_node: src_node.clone(),
                source_port: src_port.map(str::to_string),
                target_node: dst_node.clone(),
                target_port: dst_port.map(str::to_string),
                kind: conn.kind,
                label: match (&conn.name, &conn.interface_def) {
                    (Some(n), Some(idef)) => Some(format!("{n} : {}", idef.short_name())),
                    (Some(n), None) => Some(n.clone()),
                    (None, Some(idef)) => Some(format!(": {}", idef.short_name())),
                    (None, None) => match conn.kind {
                        RelationshipKind::Flow => Some("«flow»".into()),
                        RelationshipKind::SuccessionFlow => Some("«succession flow»".into()),
                        RelationshipKind::Allocate => Some("«allocate»".into()),
                        RelationshipKind::Dependency => Some("«dependency»".into()),
                        RelationshipKind::Derivation => Some("«derivation»".into()),
                        RelationshipKind::Causation => Some("«causation»".into()),
                        RelationshipKind::Refinement => Some("«refine»".into()),
                        RelationshipKind::Binding => Some("=".into()),
                        _ => None,
                    },
                },
                guard: None,
                span: conn.span.clone(),
            });
        }
    }

    if view_kind == ViewKind::General {
        let mut related_by_target: BTreeMap<String, InstancePath> = BTreeMap::new();
        for (idx, link) in graph.trace_links.iter().enumerate() {
            if link.kind != RelationshipKind::Satisfy && link.kind != RelationshipKind::Verify {
                continue;
            }
            let target_leaf = link.target.rsplit('.').next().unwrap_or(&link.target);
            if let Some(req_node) = resolve_visible_requirement_path(&link.requirement, &input.nodes)
            {
                let target_is_simple = !link.target.contains("::") && !link.target.contains('.');
                let exact_target_id = ElementId::new(&link.target);
                let part_node = related_by_target
                    .get(&link.target)
                    .cloned()
                    .or_else(|| {
                        input
                            .nodes
                            .iter()
                            .find(|n| {
                                n.shape != NodeShape::RequirementCard
                                    && (n.path.leaf() == Some(&exact_target_id)
                                        || (target_is_simple && n.label == target_leaf))
                            })
                            .map(|n| n.path.clone())
                    })
                    .unwrap_or_else(|| {
                        let resolved = resolve_trace_target_context(
                            graph,
                            &link.target,
                            link.kind,
                            &link.span.file,
                        );
                        let path = InstancePath::root(resolved.element_id.clone());
                        if expanded_keys.insert(path.canonical_key()) {
                            let (width, height) = if resolved.shape == NodeShape::PartBlock {
                                fit_part_block_size(
                                    &resolved.stereotype,
                                    &resolved.label,
                                    resolved.type_name.as_deref(),
                                    None,
                                    None,
                                    &FeatureOrigin::Owned,
                                    &resolved.attributes,
                                    0,
                                )
                            } else {
                                fit_generic_element_size(
                                    &resolved.stereotype,
                                    &resolved.label,
                                    resolved.type_name.as_deref(),
                                    resolved.shape,
                                    false,
                                )
                            };
                            let header_height = if resolved.shape == NodeShape::PartBlock {
                                part_block_container_top_inset(
                                    &FeatureOrigin::Owned,
                                    &resolved.attributes,
                                )
                            } else {
                                0.0
                            };
                            input.nodes.push(LayoutNodeSpec {
                                path: path.clone(),
                                parent: None,
                                label: resolved.label,
                                shape: resolved.shape,
                                width,
                                height,
                                header_height,
                                ports: vec![],
                                span: resolved.span,
                            });
                            meta.insert(
                                path.canonical_key(),
                                NodeMeta {
                                    is_def: resolved.is_def,
                                    type_name: resolved.type_name,
                                    type_def: resolved.type_def.or(Some(resolved.element_id)),
                                    specializes: None,
                                    multiplicity: None,
                                    source_file: resolved.source_file,
                                    origin: FeatureOrigin::Owned,
                                    attributes: resolved.attributes,
                                    short_id: None,
                                    doc: None,
                                    stereotype: resolved.stereotype,
                                    badges: Vec::new(),
                                },
                            );
                        }
                        related_by_target.insert(link.target.clone(), path.clone());
                        path
                    });

                let lbl = if link.kind == RelationshipKind::Verify {
                    "«verify»"
                } else if link.is_asserted && link.is_negated {
                    "«assert not satisfy»"
                } else if link.is_negated {
                    "«not satisfy»"
                } else if link.is_asserted {
                    "«assert satisfy»"
                } else {
                    "«satisfy»"
                };
                input.edges.push(LayoutEdgeSpec {
                    id: format!("trace#{idx}"),
                    source_node: part_node,
                    source_port: None,
                    target_node: req_node,
                    target_port: None,
                    kind: link.kind,
                    label: Some(lbl.to_string()),
                    guard: None,
                    span: link.span.clone(),
                });
            }
        }

        for (idx, req) in graph.requirements.values().enumerate() {
            let src_path = InstancePath::root(req.id.clone());
            if !expanded_keys.contains(&src_path.canonical_key()) {
                continue;
            }
            if req.is_usage {
                if let Some(ref td) = req.type_def {
                    if let Some(def_req) = graph.resolve_requirement(td) {
                        if def_req.id != req.id {
                            let dst_path = InstancePath::root(def_req.id.clone());
                            if expanded_keys.contains(&dst_path.canonical_key()) {
                                input.edges.push(LayoutEdgeSpec {
                                    id: format!("req_type#{idx}"),
                                    source_node: src_path.clone(),
                                    source_port: None,
                                    target_node: dst_path,
                                    target_port: None,
                                    kind: RelationshipKind::Specialization,
                                    label: Some("typed by".to_string()),
                                    guard: None,
                                    span: req.span.clone(),
                                });
                            }
                        }
                    }
                }
            }
            for (fidx, fc) in req.framed_concerns.iter().enumerate() {
                let short = fc.short_name();
                if let Some(target_elem) = graph
                    .generic_elements
                    .get(fc)
                    .or_else(|| graph.generic_elements.values().find(|g| g.name == short))
                {
                    let concern_path = InstancePath::root(target_elem.id.clone());
                    if expanded_keys.contains(&concern_path.canonical_key()) {
                        input.edges.push(LayoutEdgeSpec {
                            id: format!("req_frame#{idx}#{fidx}"),
                            source_node: src_path.clone(),
                            source_port: None,
                            target_node: concern_path,
                            target_port: None,
                            kind: RelationshipKind::Frame,
                            label: Some("«frame»".to_string()),
                            guard: None,
                            span: req.span.clone(),
                        });
                    }
                }
            }
        }

        for (idx, pd) in graph.part_defs.values().enumerate() {
            let def_path = InstancePath::root(pd.id.clone());
            let sub_node = if expanded_keys.contains(&def_path.canonical_key()) {
                Some(def_path)
            } else {
                visible_by_short.get(&pd.name).cloned()
            };
            if let Some(sub_node) = sub_node {
                for sup in &pd.specializes {
                    let sup_resolved = graph
                        .resolve_part_def(sup)
                        .map(|s| InstancePath::root(s.id.clone()))
                        .filter(|p| expanded_keys.contains(&p.canonical_key()));
                    let sup_node =
                        sup_resolved.or_else(|| visible_by_short.get(sup.short_name()).cloned());
                    if let Some(sup_node) = sup_node {
                        input.edges.push(LayoutEdgeSpec {
                            id: format!("spec#{idx}#{}", sup.short_name()),
                            source_node: sub_node.clone(),
                            source_port: None,
                            target_node: sup_node,
                            target_port: None,
                            kind: RelationshipKind::Specialization,
                            label: Some(":>".to_string()),
                            guard: None,
                            span: pd.span.clone(),
                        });
                    }
                }
            }
        }

        for (idx, elem) in graph.generic_elements.values().enumerate() {
            let elem_path = InstancePath::root(elem.id.clone());
            let sub_node = if expanded_keys.contains(&elem_path.canonical_key()) {
                Some(elem_path)
            } else {
                visible_by_short.get(&elem.name).cloned()
            };
            let Some(sub_node) = sub_node else {
                continue;
            };
            let scope_prefix = elem.id.as_str().rsplit_once("::").map(|(p, _)| p);
            let resolve_target = |target: &ElementId| -> Option<InstancePath> {
                let exact = InstancePath::root(target.clone());
                if expanded_keys.contains(&exact.canonical_key()) {
                    return Some(exact);
                }
                if let Some(prefix) = scope_prefix {
                    let sibling = InstancePath::root(ElementId::new(format!(
                        "{prefix}::{}",
                        target.short_name()
                    )));
                    if expanded_keys.contains(&sibling.canonical_key()) {
                        return Some(sibling);
                    }
                }
                visible_by_short.get(target.short_name()).cloned()
            };
            if let Some(ref tr) = elem.type_ref {
                if let Some(target_node) = resolve_target(tr) {
                    if target_node != sub_node {
                        input.edges.push(LayoutEdgeSpec {
                            id: format!("gen_type#{idx}#{}", tr.short_name()),
                            source_node: sub_node.clone(),
                            source_port: None,
                            target_node,
                            target_port: None,
                            kind: RelationshipKind::Specialization,
                            label: Some("typed by".to_string()),
                            guard: None,
                            span: elem.span.clone(),
                        });
                    }
                }
            }
            for sup in &elem.specializes {
                if let Some(sup_node) = resolve_target(sup) {
                    if sup_node != sub_node {
                        input.edges.push(LayoutEdgeSpec {
                            id: format!("gen_spec#{idx}#{}", sup.short_name()),
                            source_node: sub_node.clone(),
                            source_port: None,
                            target_node: sup_node,
                            target_port: None,
                            kind: RelationshipKind::Specialization,
                            label: Some(":>".to_string()),
                            guard: None,
                            span: elem.span.clone(),
                        });
                    }
                }
            }
        }

        // Annotation links from CommentNote elements with `about ...` (Table 2 / 8.2.3.4)
        if filter.is_none_or(|f| f.allows_relationship(RelationshipKind::Annotation)) {
            let note_nodes: Vec<(InstancePath, ElementId, syssur_model::Span)> = input
                .nodes
                .iter()
                .filter(|n| n.shape == NodeShape::CommentNote)
                .filter_map(|n| {
                    let eid = n.path.leaf()?.clone();
                    let elem = graph.generic_elements.get(&eid)?;
                    if elem.annotated_elements.is_empty() {
                        None
                    } else {
                        Some((n.path.clone(), eid, elem.span.clone()))
                    }
                })
                .collect();
            let mut seen_anno = BTreeSet::new();
            for (note_path, elem_id, elem_span) in note_nodes {
                if let Some(elem) = graph.generic_elements.get(&elem_id) {
                    for target_ref in &elem.annotated_elements {
                        let target_raw = target_ref.as_str();
                        let target_short = target_ref.short_name();
                        let owner_seg = target_raw.split("::").next().unwrap_or(target_raw);
                        let resolved = input
                            .nodes
                            .iter()
                            .find(|n| {
                                n.path != note_path
                                    && (n.path.leaf() == Some(target_ref)
                                        || n.path.canonical_key() == target_raw)
                            })
                            .or_else(|| {
                                input.nodes.iter().find(|n| {
                                    n.path != note_path
                                        && n.path.leaf().is_some_and(|l| {
                                            l.as_str().ends_with(&format!("::{target_raw}"))
                                        })
                                })
                            })
                            .or_else(|| {
                                input.nodes.iter().find(|n| {
                                    n.path != note_path
                                        && (n.label == target_short
                                            || n.path
                                                .leaf()
                                                .is_some_and(|l| l.short_name() == target_short))
                                })
                            })
                            .or_else(|| {
                                target_raw.contains("::").then(|| {
                                    input.nodes.iter().find(|n| {
                                        n.path != note_path
                                            && (n.label == owner_seg
                                                || n.path
                                                    .leaf()
                                                    .is_some_and(|l| l.short_name() == owner_seg))
                                    })
                                })?
                            });
                        if let Some(target_node) = resolved {
                            if seen_anno
                                .insert((note_path.canonical_key(), target_node.path.canonical_key()))
                            {
                                input.edges.push(LayoutEdgeSpec {
                                    id: format!("anno#{elem_id}#{}", seen_anno.len()),
                                    source_node: note_path.clone(),
                                    source_port: None,
                                    target_node: target_node.path.clone(),
                                    target_port: None,
                                    kind: RelationshipKind::Annotation,
                                    label: None,
                                    guard: None,
                                    span: elem_span.clone(),
                                });
                            }
                        }
                    }
                }
            }
        }

        // Package import edges (Table 3 Row 9 / 8.2.3.5)
        if filter.is_none_or(|f| f.allows_relationship(RelationshipKind::Import)) {
            let visible_pkgs: Vec<(InstancePath, ElementId)> = input
                .nodes
                .iter()
                .filter(|n| n.shape == NodeShape::PackageFolder)
                .filter_map(|n| Some((n.path.clone(), n.path.leaf()?.clone())))
                .collect();
            let mut seen_imports = BTreeSet::new();
            for (pkg_path, pkg_id) in &visible_pkgs {
                if let Some(pkg) = graph.packages.get(pkg_id) {
                    for (idx, imp) in pkg.import_entries.iter().enumerate() {
                        let imp_short = imp.target.rsplit("::").next().unwrap_or(&imp.target);
                        let target_pkg = visible_pkgs
                            .iter()
                            .find(|(_, cand)| cand != pkg_id && cand.as_str() == imp.target)
                            .or_else(|| {
                                visible_pkgs.iter().find(|(_, cand)| {
                                    cand != pkg_id
                                        && cand.as_str().ends_with(&format!("::{}", imp.target))
                                })
                            })
                            .or_else(|| {
                                visible_pkgs.iter().find(|(_, cand)| {
                                    cand != pkg_id && cand.short_name() == imp_short
                                })
                            });
                        if let Some((target_path, _)) = target_pkg {
                            if seen_imports
                                .insert((pkg_path.canonical_key(), target_path.canonical_key()))
                            {
                                let prefix = if imp.is_private {
                                    "«private import»"
                                } else {
                                    "«import»"
                                };
                                let suffix = if imp.is_recursive {
                                    " **"
                                } else if imp.is_namespace {
                                    " *"
                                } else {
                                    ""
                                };
                                input.edges.push(LayoutEdgeSpec {
                                    id: format!("pkg_imp#{}#{idx}", pkg.id),
                                    source_node: pkg_path.clone(),
                                    source_port: None,
                                    target_node: target_path.clone(),
                                    target_port: None,
                                    kind: RelationshipKind::Import,
                                    label: Some(format!("{prefix}{suffix}")),
                                    guard: None,
                                    span: pkg.span.clone(),
                                });
                            }
                        }
                    }
                }
            }
        }

        // View definition / usage relationships (OMG SysML v2.0 Table 24 & Table 25)
        let mut seen_exposes = BTreeSet::new();
        for (vidx, view) in graph.views.values().enumerate() {
            let view_path = InstancePath::root(view.id.clone());
            if !expanded_keys.contains(&view_path.canonical_key()) {
                continue;
            }
            for (bidx, base_id) in view.base_views.iter().enumerate() {
                if filter.is_some_and(|f| !f.allows_relationship(RelationshipKind::Specialization)) {
                    break;
                }
                let base_short = base_id.short_name();
                if let Some(base_view) = graph
                    .views
                    .get(base_id)
                    .or_else(|| {
                        graph
                            .views
                            .values()
                            .find(|cand| cand.id != view.id && (cand.name == base_short || cand.id.short_name() == base_short))
                    })
                {
                    let base_path = InstancePath::root(base_view.id.clone());
                    if base_view.id != view.id && expanded_keys.contains(&base_path.canonical_key()) {
                        input.edges.push(LayoutEdgeSpec {
                            id: format!("view_base#{vidx}#{bidx}"),
                            source_node: view_path.clone(),
                            source_port: None,
                            target_node: base_path,
                            target_port: None,
                            kind: RelationshipKind::Specialization,
                            label: Some(if view.is_usage { "«type»" } else { ":>" }.to_string()),
                            guard: None,
                            span: view.span.clone(),
                        });
                    }
                }
            }

            if filter.is_none_or(|f| f.allows_relationship(RelationshipKind::Expose)) {
                for (eidx, pat) in view.expose_patterns.iter().enumerate() {
                    let (pat_base, suffix) = if let Some(b) = pat.strip_suffix("::**") {
                        (b, " **")
                    } else if let Some(b) = pat.strip_suffix("::*") {
                        (b, " *")
                    } else {
                        (pat.as_str(), "")
                    };
                    let pat_short = pat_base.rsplit("::").next().unwrap_or(pat_base);
                    let target_node = input
                        .nodes
                        .iter()
                        .find(|n| {
                            n.path != view_path
                                && n.path
                                    .leaf()
                                    .is_some_and(|leaf| leaf.as_str() == pat_base)
                        })
                        .or_else(|| {
                            input.nodes.iter().find(|n| {
                                n.path != view_path
                                    && n.path.leaf().is_some_and(|leaf| {
                                        leaf.as_str().ends_with(&format!("::{pat_base}"))
                                            || leaf.short_name() == pat_short
                                    })
                            })
                        });
                    if let Some(target) = target_node {
                        if seen_exposes
                            .insert((view_path.canonical_key(), target.path.canonical_key()))
                        {
                            input.edges.push(LayoutEdgeSpec {
                                id: format!("view_exp#{vidx}#{eidx}"),
                                source_node: view_path.clone(),
                                source_port: None,
                                target_node: target.path.clone(),
                                target_port: None,
                                kind: RelationshipKind::Expose,
                                label: Some(format!("«expose»{suffix}")),
                                guard: None,
                                span: view.span.clone(),
                            });
                        }
                    }
                }
            }

            if filter.is_none_or(|f| f.allows_relationship(RelationshipKind::Satisfy)) {
                for (sidx, vp) in view.viewpoints.iter().enumerate() {
                    let vp_tok = vp.split(':').next().unwrap_or(vp).trim();
                    let vp_short = vp_tok.rsplit("::").next().unwrap_or(vp_tok);
                    let vp_node = input.nodes.iter().find(|n| {
                        n.path != view_path
                            && n.path.leaf().is_some_and(|leaf| {
                                graph
                                    .generic_elements
                                    .get(leaf)
                                    .is_some_and(|g| g.kind == SysmlElementKind::Viewpoint)
                                    && (leaf.as_str() == vp_tok
                                        || leaf.as_str().ends_with(&format!("::{vp_tok}"))
                                        || leaf.short_name() == vp_short)
                            })
                    });
                    if let Some(target) = vp_node {
                        let already = input.edges.iter().any(|e| {
                            e.kind == RelationshipKind::Satisfy
                                && e.source_node == view_path
                                && e.target_node == target.path
                        });
                        if !already {
                            input.edges.push(LayoutEdgeSpec {
                                id: format!("view_sat#{vidx}#{sidx}"),
                                source_node: view_path.clone(),
                                source_port: None,
                                target_node: target.path.clone(),
                                target_port: None,
                                kind: RelationshipKind::Satisfy,
                                label: Some("«satisfy»".to_string()),
                                guard: None,
                                span: view.span.clone(),
                            });
                        }
                    }
                }
            }

            if let Some(ref rname) = view.rendering {
                if filter.is_none_or(|f| f.allows_relationship(RelationshipKind::Dependency)) {
                    let rshort = rname.rsplit("::").next().unwrap_or(rname);
                    let rnode = input.nodes.iter().find(|n| {
                        n.path != view_path
                            && n.path.leaf().is_some_and(|leaf| {
                                graph
                                    .generic_elements
                                    .get(leaf)
                                    .is_some_and(|g| g.kind == SysmlElementKind::Rendering)
                                    && (leaf.as_str() == rname
                                        || leaf.as_str().ends_with(&format!("::{rname}"))
                                        || leaf.short_name() == rshort)
                            })
                    });
                    if let Some(target) = rnode {
                        input.edges.push(LayoutEdgeSpec {
                            id: format!("view_ren#{vidx}"),
                            source_node: view_path.clone(),
                            source_port: None,
                            target_node: target.path.clone(),
                            target_port: None,
                            kind: RelationshipKind::Dependency,
                            label: Some("«render»".to_string()),
                            guard: None,
                            span: view.span.clone(),
                        });
                    }
                }
            }
        }
    }
}

fn find_part_multiplicity(graph: &DefinitionGraph, id: &ElementId) -> Option<u32> {
    let base = id.as_str().split('#').next().unwrap_or(id.as_str());
    let base_id = ElementId::new(base);
    fn search(u: &syssur_model::PartUsage, id: &ElementId) -> Option<u32> {
        if &u.id == id {
            return u.multiplicity;
        }
        u.nested_parts.iter().find_map(|c| search(c, id))
    }
    graph
        .top_level_parts
        .values()
        .find_map(|u| search(u, &base_id))
        .or_else(|| {
            graph
                .part_defs
                .values()
                .flat_map(|pd| pd.parts.iter())
                .find_map(|u| search(u, &base_id))
        })
}

fn format_part_stereotype(
    is_def: bool,
    mods: Option<&syssur_model::ElementModifiers>,
) -> String {
    let mut words = Vec::new();
    if let Some(m) = mods {
        if m.is_variation {
            words.push("variation");
        } else if m.is_variant {
            words.push("variant");
        }
        if m.is_abstract {
            words.push("abstract");
        }
        if m.is_individual {
            words.push("individual");
        }
        if m.is_ref {
            words.push("ref");
        }
    }
    words.push(if is_def { "part def" } else { "part" });
    format!("«{}»", words.join(" "))
}

fn sysml_metaclass_for_generic(kind: SysmlElementKind, is_def: bool) -> &'static str {
    match (kind, is_def) {
        (SysmlElementKind::Constraint, true) => "ConstraintDefinition",
        (SysmlElementKind::Constraint, false) => "ConstraintUsage",
        (SysmlElementKind::Concern, true) => "ConcernDefinition",
        (SysmlElementKind::Concern, false) => "ConcernUsage",
        (SysmlElementKind::UseCase, true) => "UseCaseDefinition",
        (SysmlElementKind::UseCase, false) => "UseCaseUsage",
        (SysmlElementKind::IncludeUseCase, _) => "IncludeUseCaseUsage",
        (SysmlElementKind::Actor, _) => "ActorMembership",
        (SysmlElementKind::Subject, _) => "SubjectMembership",
        (SysmlElementKind::Stakeholder, _) => "StakeholderMembership",
        (SysmlElementKind::AnalysisCase, true) => "AnalysisCaseDefinition",
        (SysmlElementKind::AnalysisCase, false) => "AnalysisCaseUsage",
        (SysmlElementKind::VerificationCase, true) => "VerificationCaseDefinition",
        (SysmlElementKind::VerificationCase, false) => "VerificationCaseUsage",
        (SysmlElementKind::Case, true) => "CaseDefinition",
        (SysmlElementKind::Case, false) => "CaseUsage",
        (SysmlElementKind::Item, true) => "ItemDefinition",
        (SysmlElementKind::Item, false) => "ItemUsage",
        (SysmlElementKind::Attribute, true) => "AttributeDefinition",
        (SysmlElementKind::Attribute, false) => "AttributeUsage",
        (SysmlElementKind::Enum, true) => "EnumerationDefinition",
        (SysmlElementKind::Enum, false) => "EnumerationUsage",
        (SysmlElementKind::Occurrence, true) => "OccurrenceDefinition",
        (SysmlElementKind::Occurrence, false) => "OccurrenceUsage",
        (SysmlElementKind::Calc, true) => "CalculationDefinition",
        (SysmlElementKind::Calc, false) => "CalculationUsage",
        (SysmlElementKind::Interface, true) => "InterfaceDefinition",
        (SysmlElementKind::Interface, false) => "InterfaceUsage",
        (SysmlElementKind::Viewpoint, true) => "ViewpointDefinition",
        (SysmlElementKind::Viewpoint, false) => "ViewpointUsage",
        (SysmlElementKind::Rendering, true) => "RenderingDefinition",
        (SysmlElementKind::Rendering, false) => "RenderingUsage",
        (SysmlElementKind::Metadata, true) => "MetadataDefinition",
        (SysmlElementKind::Metadata, false) => "MetadataUsage",
        (SysmlElementKind::Allocation, true) => "AllocationDefinition",
        (SysmlElementKind::Allocation, false) => "AllocationUsage",
        (SysmlElementKind::Connection, true) => "ConnectionDefinition",
        (SysmlElementKind::Connection, false) => "ConnectionUsage",
        (SysmlElementKind::Flow, true) => "FlowConnectionDefinition",
        (SysmlElementKind::Flow, false) => "FlowConnectionUsage",
        (SysmlElementKind::Comment, _) => "Comment",
        (SysmlElementKind::TextualRep, _) => "TextualRepresentation",
        (SysmlElementKind::Alias, _) => "Alias",
        (SysmlElementKind::Filter, _) => "Filter",
        _ => "Element",
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_layout_nodes_filtered(
    graph: &DefinitionGraph,
    node: &InstanceNode,
    parent_path: Option<&InstancePath>,
    is_compound_root: bool,
    filter: Option<&ViewFilter>,
    expand_matched_descendants: bool,
    seen_keys: &mut BTreeSet<String>,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) {
    let leaf_id = node.path.leaf();
    let is_def =
        node.path.0.len() == 1 && leaf_id.is_some_and(|leaf| graph.part_defs.contains_key(leaf));
    let mc = if is_def {
        "PartDefinition"
    } else {
        "PartUsage"
    };
    let self_matches = filter.is_none_or(|f| {
        leaf_id.is_some_and(|leaf| {
            let id_ok = f.matches_element(leaf)
                || node.type_def.as_ref().is_some_and(|td| f.matches_element(td));
            id_ok && super::filter_allows_element(graph, f, leaf, mc)
        })
    });

    if self_matches {
        let key = node.path.canonical_key();
        if seen_keys.insert(key.clone()) {
            let attributes: Vec<String> = node
                .attributes
                .iter()
                .map(|a| {
                    if matches!(a.origin, FeatureOrigin::Inherited(_)) {
                        format!("^{}", a.display_label())
                    } else {
                        a.display_label()
                    }
                })
                .collect();

            let ports: Vec<LayoutPortSpec> = node
                .ports
                .iter()
                .map(|p| LayoutPortSpec {
                    name: p.name.clone(),
                    direction: p.direction.effective_direction(p.is_conjugated),
                    is_conjugated: p.is_conjugated,
                    type_label: p.port_def.as_ref().map(|d| d.short_name().to_string()),
                    span: p.span.clone(),
                })
                .collect();

            let leaf_id = node.path.leaf();
            let base_leaf = leaf_id.map(|leaf| {
                ElementId::new(leaf.as_str().split('#').next().unwrap_or(leaf.as_str()))
            });
            let is_def = node.path.0.len() == 1
                && leaf_id.is_some_and(|leaf| graph.part_defs.contains_key(leaf));
            let mods = base_leaf
                .as_ref()
                .and_then(|id| graph.element_modifiers.get(id));
            let stereotype = format_part_stereotype(is_def, mods);
            let specializes = if is_def {
                leaf_id
                    .and_then(|leaf| graph.part_defs.get(leaf))
                    .filter(|pd| !pd.specializes.is_empty())
                    .map(|pd| {
                        pd.specializes
                            .iter()
                            .map(|s| s.short_name())
                            .collect::<Vec<_>>()
                            .join(", ")
                    })
            } else {
                None
            };
            let multiplicity = if is_def {
                None
            } else {
                leaf_id.and_then(|leaf| find_part_multiplicity(graph, leaf))
            };
            let type_name = node.type_def.as_ref().map(|d| d.short_name().to_string());
            let (width, height) = fit_part_block_size(
                &stereotype,
                &node.label,
                type_name.as_deref(),
                specializes.as_deref(),
                multiplicity,
                &node.origin,
                &attributes,
                ports.len(),
            );
            let header_height = part_block_container_top_inset(&node.origin, &attributes);
            input.nodes.push(LayoutNodeSpec {
                path: node.path.clone(),
                parent: if is_compound_root {
                    None
                } else {
                    parent_path.cloned()
                },
                label: node.label.clone(),
                shape: NodeShape::PartBlock,
                width,
                height,
                header_height,
                ports,
                span: node.span.clone(),
            });

            let source_file = node
                .type_def
                .as_ref()
                .and_then(|td| graph.resolve_part_def(td))
                .map(|pd| pd.span.file.clone())
                .unwrap_or_else(|| node.span.file.clone());

            meta.insert(
                key,
                NodeMeta {
                    is_def,
                    type_name,
                    type_def: node.type_def.clone(),
                    specializes,
                    multiplicity,
                    source_file,
                    origin: node.origin.clone(),
                    attributes,
                    short_id: None,
                    doc: None,
                    stereotype,
                    badges: base_leaf
                        .as_ref()
                        .map(|id| super::badges_for_element(graph, id))
                        .unwrap_or_default(),
                },
            );
        }
    }

    let next_parent = if self_matches {
        if is_compound_root || expand_matched_descendants || parent_path.is_none() {
            Some(&node.path)
        } else {
            parent_path
        }
    } else {
        parent_path
    };
    let child_filter = if self_matches && expand_matched_descendants {
        None
    } else {
        filter
    };

    for child in &node.children {
        collect_layout_nodes_filtered(
            graph,
            child,
            next_parent,
            false,
            child_filter,
            expand_matched_descendants,
            seen_keys,
            input,
            meta,
        );
    }
}

fn path_matches_segments(path: &InstancePath, segments: &[&str]) -> bool {
    if segments.is_empty() || path.0.len() < segments.len() {
        return false;
    }
    path.0[path.0.len() - segments.len()..]
        .iter()
        .zip(segments.iter())
        .all(|(id, seg)| id.short_name() == *seg)
}

fn resolve_connection_node_path(
    part_ref: &str,
    owner_scope: &ElementId,
    nodes: &[LayoutNodeSpec],
    visible_by_short: &BTreeMap<String, InstancePath>,
) -> Option<InstancePath> {
    let segments: Vec<&str> = part_ref.split('.').filter(|s| !s.is_empty()).collect();
    let owner_key = owner_scope.as_str();
    let owner_short = owner_scope.short_name();
    if !segments.is_empty() {
        if !owner_key.is_empty() {
            if let Some(found) = nodes.iter().find(|n| {
                path_matches_segments(&n.path, &segments)
                    && n.path
                        .0
                        .iter()
                        .any(|seg| seg.as_str() == owner_key || seg.short_name() == owner_short)
            }) {
                return Some(found.path.clone());
            }
        }
        if let Some(found) = nodes
            .iter()
            .find(|n| path_matches_segments(&n.path, &segments))
        {
            return Some(found.path.clone());
        }
    }
    let short = part_ref.rsplit('.').next().unwrap_or(part_ref);
    visible_by_short.get(short).cloned()
}

pub(crate) fn split_port_ref(path: &str) -> (&str, Option<&str>) {
    match path.rsplit_once('.') {
        Some((part, port)) => (part, Some(port)),
        None => (path, None),
    }
}
