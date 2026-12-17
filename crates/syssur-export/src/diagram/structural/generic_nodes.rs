use super::super::sizing::{
    fit_actor_stick_figure_size, fit_comment_note_size, fit_generic_element_size,
    fit_requirement_card_size,
};
use super::super::NodeMeta;
use std::collections::{BTreeMap, BTreeSet};
use syssur_layout::{LayoutEdgeSpec, LayoutInput, LayoutNodeSpec, NodeShape};
use syssur_model::{
    DefinitionGraph, ElementId, FeatureOrigin, InstancePath, RelationshipKind, SysmlElementKind,
    ViewFilter,
};

pub(super) fn collect_instantiated_part_defs(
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

pub(super) fn push_generic_element_node(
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
    if matches!(
        elem.kind,
        SysmlElementKind::Comment | SysmlElementKind::TextualRep
    ) || (elem.kind == SysmlElementKind::Metadata && !elem.is_def)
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
                badges: super::super::badges_for_element(graph, &elem.id),
            },
        );
        return true;
    }

    let mods = graph.element_modifiers.get(&elem.id);
    let is_individual = mods.is_some_and(|m| m.is_individual);
    let is_ref = mods.is_some_and(|m| m.is_ref);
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
                SysmlElementKind::Item => match (elem.is_def, is_individual) {
                    (true, true) => "«individual item def»",
                    (true, false) => "«item def»",
                    (false, true) => "«individual item»",
                    (false, false) => "«item»",
                },
                SysmlElementKind::Attribute => {
                    if elem.is_def {
                        "«attribute def»"
                    } else {
                        "«attribute»"
                    }
                }
                SysmlElementKind::Enum => {
                    if elem.is_def {
                        "«enumeration def»"
                    } else {
                        "«enum»"
                    }
                }
                SysmlElementKind::Occurrence => match (elem.is_def, is_individual, is_ref) {
                    (true, true, _) => "«individual occurrence def»",
                    (true, false, _) => "«occurrence def»",
                    (false, true, true) => "«ref individual occurrence»",
                    (false, true, false) => "«individual occurrence»",
                    (false, false, true) => "«ref occurrence»",
                    (false, false, false) => "«occurrence»",
                },
                SysmlElementKind::Timeslice => {
                    if is_individual {
                        "«individual timeslice»"
                    } else {
                        "«timeslice»"
                    }
                }
                SysmlElementKind::Snapshot => {
                    if is_individual {
                        "«individual snapshot»"
                    } else {
                        "«snapshot»"
                    }
                }
                SysmlElementKind::EventOccurrence => "«event occurrence»",
                SysmlElementKind::Calc => {
                    if elem.is_def {
                        "«calc def»"
                    } else {
                        "«calc»"
                    }
                }
                SysmlElementKind::Connection => {
                    if elem.is_def {
                        "«connection def»"
                    } else {
                        "«connection»"
                    }
                }
                SysmlElementKind::Interface => {
                    if elem.is_def {
                        "«interface def»"
                    } else {
                        "«interface»"
                    }
                }
                SysmlElementKind::Allocation => {
                    if elem.is_def {
                        "«allocation def»"
                    } else {
                        "«allocation»"
                    }
                }
                SysmlElementKind::Flow => {
                    if elem.is_def {
                        "«flow def»"
                    } else {
                        "«flow»"
                    }
                }
                SysmlElementKind::Viewpoint => {
                    if elem.is_def {
                        "«viewpoint def»"
                    } else {
                        "«viewpoint»"
                    }
                }
                SysmlElementKind::Rendering => {
                    if elem.is_def {
                        "«rendering def»"
                    } else {
                        "«rendering»"
                    }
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
            badges: super::super::badges_for_element(graph, &elem.id),
        },
    );
    true
}

pub(super) fn is_case_element_kind(kind: SysmlElementKind) -> bool {
    matches!(
        kind,
        SysmlElementKind::UseCase
            | SysmlElementKind::Case
            | SysmlElementKind::AnalysisCase
            | SysmlElementKind::VerificationCase
    )
}

pub(super) fn expand_case_element_children(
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
                owner_actors.insert(
                    format!("{}::{}", owner.name, child.name),
                    actor_path.clone(),
                );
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

pub(super) fn push_view_node(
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
            badges: super::super::badges_for_element(graph, &view.id),
        },
    );
    true
}
