use super::sizing::fit_requirement_card_size;
use super::NodeMeta;
use std::collections::{BTreeMap, BTreeSet};
use syssur_layout::{LayoutEdgeSpec, LayoutInput, LayoutNodeSpec, NodeShape};
use syssur_model::{DefinitionGraph, ElementId, FeatureOrigin, InstancePath, RelationshipKind};

pub(super) struct ResolvedTraceContext {
    pub(super) element_id: ElementId,
    pub(super) label: String,
    pub(super) type_name: Option<String>,
    pub(super) type_def: Option<ElementId>,
    pub(super) attributes: Vec<String>,
    pub(super) is_def: bool,
    pub(super) shape: NodeShape,
    pub(super) stereotype: String,
    pub(super) source_file: String,
    pub(super) span: syssur_model::Span,
}

pub(super) fn resolve_trace_target_context(
    graph: &DefinitionGraph,
    raw_target: &str,
    kind: RelationshipKind,
    fallback_file: &str,
) -> ResolvedTraceContext {
    let raw_trimmed = raw_target.trim();
    let segments: Vec<&str> = raw_trimmed.split('.').filter(|s| !s.is_empty()).collect();
    let head = segments.first().copied().unwrap_or(raw_trimmed);
    let head_short = head.rsplit("::").next().unwrap_or(head);

    let default_shape = if kind == RelationshipKind::Verify {
        NodeShape::GenericElement
    } else {
        NodeShape::PartBlock
    };
    let default_stereo = if kind == RelationshipKind::Verify {
        "«verification»".to_string()
    } else {
        "«part»".to_string()
    };

    if kind == RelationshipKind::Verify {
        let elem_opt = graph
            .generic_elements
            .get(&ElementId::new(raw_trimmed))
            .or_else(|| {
                graph
                    .generic_elements
                    .values()
                    .find(|e| e.name == head_short || e.id.short_name() == head_short)
            });
        if let Some(elem) = elem_opt {
            return ResolvedTraceContext {
                element_id: elem.id.clone(),
                label: elem.name.clone(),
                type_name: elem.type_ref.as_ref().map(|t| t.short_name().to_string()),
                type_def: elem.type_ref.clone(),
                attributes: vec![],
                is_def: elem.is_def,
                shape: NodeShape::GenericElement,
                stereotype: if elem.is_def {
                    "«verification def»"
                } else {
                    "«verification»"
                }
                .to_string(),
                source_file: elem.span.file.clone(),
                span: elem.span.clone(),
            };
        }
    }

    if let Some(view) = graph.views.get(&ElementId::new(raw_trimmed)).or_else(|| {
        graph
            .views
            .values()
            .find(|v| v.name == head_short || v.id.short_name() == head_short)
    }) {
        let is_abs = graph
            .element_modifiers
            .get(&view.id)
            .is_some_and(|m| m.is_abstract);
        let stereo = match (view.is_usage, is_abs) {
            (true, true) => "«abstract view»",
            (true, false) => "«view»",
            (false, true) => "«abstract view def»",
            (false, false) => "«view def»",
        };
        return ResolvedTraceContext {
            element_id: view.id.clone(),
            label: view.name.clone(),
            type_name: view
                .is_usage
                .then(|| view.base_views.first().map(|b| b.short_name().to_string()))
                .flatten(),
            type_def: view.base_views.first().cloned(),
            attributes: Vec::new(),
            is_def: !view.is_usage,
            shape: NodeShape::GenericElement,
            stereotype: stereo.to_string(),
            source_file: view.span.file.clone(),
            span: view.span.clone(),
        };
    }

    let head_usage = graph
        .top_level_parts
        .get(&ElementId::new(head))
        .or_else(|| {
            graph
                .top_level_parts
                .values()
                .find(|u| u.name == head_short || u.id.short_name() == head_short)
        });

    let mut cur_usage = head_usage.cloned();
    let mut cur_def = head_usage
        .and_then(|u| u.type_def.as_ref())
        .and_then(|td| graph.resolve_part_def(td))
        .or_else(|| graph.resolve_part_def(&ElementId::new(head)));

    if segments.len() > 1 {
        for seg in &segments[1..] {
            let next = cur_usage
                .as_ref()
                .and_then(|u| u.nested_parts.iter().find(|c| c.name == *seg))
                .cloned()
                .or_else(|| {
                    cur_def.as_ref().and_then(|pd| {
                        graph
                            .effective_parts_for_def(&pd.id)
                            .into_iter()
                            .find(|c| c.name == *seg)
                    })
                });
            if let Some(found) = next {
                cur_def = found
                    .type_def
                    .as_ref()
                    .and_then(|td| graph.resolve_part_def(td));
                cur_usage = Some(found);
            } else {
                cur_usage = None;
                cur_def = None;
                break;
            }
        }
    }

    let label = if segments.len() >= 3 {
        segments[1..].join(".")
    } else if segments.len() == 2 {
        segments.join(".")
    } else if let Some((pkg_and_parent, leaf)) = head.rsplit_once("::") {
        if let Some((_, parent_pkg)) = pkg_and_parent.rsplit_once("::") {
            format!("{parent_pkg}::{leaf}")
        } else {
            head_short.to_string()
        }
    } else {
        head_short.to_string()
    };

    if let Some(u) = cur_usage {
        let resolved_def = u
            .type_def
            .as_ref()
            .and_then(|td| graph.resolve_part_def(td));
        let type_name = u.type_def.as_ref().map(|d| d.short_name().to_string());
        let type_def = resolved_def
            .map(|pd| pd.id.clone())
            .or_else(|| u.type_def.clone());
        let mut attrs: Vec<String> = Vec::new();
        if let Some(ref td) = type_def {
            for a in graph.effective_attributes_for_def(td) {
                attrs.push(a.display_label());
            }
        }
        for a in &u.attributes {
            let lbl = a.display_label();
            if !attrs.contains(&lbl) {
                attrs.push(lbl);
            }
        }
        let source_file = resolved_def
            .map(|pd| pd.span.file.clone())
            .unwrap_or_else(|| u.span.file.clone());
        let span = u.span.clone();
        return ResolvedTraceContext {
            element_id: u.id,
            label,
            type_name,
            type_def,
            attributes: attrs,
            is_def: false,
            shape: default_shape,
            stereotype: default_stereo,
            source_file,
            span,
        };
    }

    if let Some(pd) = cur_def {
        let attrs = graph
            .effective_attributes_for_def(&pd.id)
            .into_iter()
            .map(|a| a.display_label())
            .collect();
        return ResolvedTraceContext {
            element_id: pd.id.clone(),
            label: pd.name.clone(),
            type_name: None,
            type_def: Some(pd.id.clone()),
            attributes: attrs,
            is_def: kind != RelationshipKind::Verify,
            shape: default_shape,
            stereotype: if kind == RelationshipKind::Verify {
                default_stereo
            } else {
                "«part def»".to_string()
            },
            source_file: pd.span.file.clone(),
            span: pd.span.clone(),
        };
    }

    ResolvedTraceContext {
        element_id: ElementId::new(raw_trimmed),
        label,
        type_name: None,
        type_def: None,
        attributes: vec![],
        is_def: false,
        shape: default_shape,
        stereotype: default_stereo,
        source_file: fallback_file.to_string(),
        span: syssur_model::Span::new(fallback_file, 0, 0),
    }
}

pub(super) fn push_requirement_node_recursive(
    graph: &DefinitionGraph,
    req: &syssur_model::RequirementNode,
    expanded_keys: &mut BTreeSet<String>,
    extra_count: &mut usize,
    max_extras: usize,
    input: &mut LayoutInput,
    meta: &mut BTreeMap<String, NodeMeta>,
) -> InstancePath {
    let path = InstancePath::root(req.id.clone());
    if *extra_count >= max_extras {
        return path;
    }
    if expanded_keys.insert(path.canonical_key()) {
        *extra_count += 1;
        let stereo = if req.is_usage {
            "«requirement»"
        } else {
            "«requirement def»"
        };
        let type_def_node = req
            .type_def
            .as_ref()
            .and_then(|td| graph.resolve_requirement(td));
        let type_name = req.type_def.as_ref().map(|d| d.short_name().to_string());
        let eff_short_id = req
            .short_id
            .clone()
            .or_else(|| type_def_node.and_then(|d| d.short_id.clone()));
        let eff_doc = req
            .doc
            .clone()
            .or_else(|| type_def_node.and_then(|d| d.doc.clone()))
            .filter(|d| !d.trim().is_empty());

        let mut display_attrs = Vec::new();
        let subj_name =
            req.subject.as_ref().map(|s| s.name.as_str()).or_else(|| {
                type_def_node.and_then(|d| d.subject.as_ref().map(|s| s.name.as_str()))
            });
        let subj_type = req
            .subject
            .as_ref()
            .and_then(|s| s.type_def.as_ref())
            .or_else(|| {
                type_def_node.and_then(|d| d.subject.as_ref().and_then(|s| s.type_def.as_ref()))
            });
        let subj_val = req
            .subject
            .as_ref()
            .and_then(|s| s.value_expr.as_deref())
            .or_else(|| {
                type_def_node.and_then(|d| d.subject.as_ref().and_then(|s| s.value_expr.as_deref()))
            });
        if let Some(sname) = subj_name {
            display_attrs.push("## subject".to_string());
            if let Some(st) = subj_type {
                display_attrs.push(format!("{sname} : {}", st.short_name()));
            } else if let Some(sv) = subj_val {
                display_attrs.push(format!("{sname} = {sv}"));
            } else {
                display_attrs.push(sname.to_string());
            }
        }
        let mut eff_attrs = type_def_node
            .map(|d| d.attributes.clone())
            .unwrap_or_default();
        for local in &req.attributes {
            if let Some(slot) = eff_attrs.iter_mut().find(|a| a.name == local.name) {
                *slot = local.clone();
            } else {
                eff_attrs.push(local.clone());
            }
        }
        if !eff_attrs.is_empty() {
            display_attrs.push("## attributes".to_string());
            for attr in eff_attrs {
                display_attrs.push(attr.display_label());
            }
        }
        let eff_assumes = if req.assume_constraints.is_empty() {
            type_def_node
                .map(|d| d.assume_constraints.as_slice())
                .unwrap_or(&[])
        } else {
            &req.assume_constraints
        };
        let eff_requires = if req.require_constraints.is_empty() {
            type_def_node
                .map(|d| d.require_constraints.as_slice())
                .unwrap_or(&[])
        } else {
            &req.require_constraints
        };
        let eff_actors = if req.actors.is_empty() {
            type_def_node.map(|d| d.actors.as_slice()).unwrap_or(&[])
        } else {
            &req.actors
        };
        let eff_stakeholders = if req.stakeholders.is_empty() {
            type_def_node
                .map(|d| d.stakeholders.as_slice())
                .unwrap_or(&[])
        } else {
            &req.stakeholders
        };
        let eff_frames = if req.framed_concerns.is_empty() {
            type_def_node
                .map(|d| d.framed_concerns.as_slice())
                .unwrap_or(&[])
        } else {
            &req.framed_concerns
        };
        if !eff_requires.is_empty() {
            display_attrs.push("## require constraints".to_string());
            display_attrs.extend(eff_requires.iter().cloned());
        }
        if !eff_assumes.is_empty() {
            display_attrs.push("## assume constraints".to_string());
            display_attrs.extend(eff_assumes.iter().cloned());
        }
        if !eff_actors.is_empty() {
            display_attrs.push("## actors".to_string());
            display_attrs.extend(eff_actors.iter().cloned());
        }
        if !eff_stakeholders.is_empty() {
            display_attrs.push("## stakeholders".to_string());
            display_attrs.extend(eff_stakeholders.iter().cloned());
        }
        if !eff_frames.is_empty() {
            display_attrs.push("## framed concerns".to_string());
            for fc in eff_frames {
                display_attrs.push(format!("frame {}", fc.short_name()));
                let inline_id = req.id.child(fc.short_name());
                if let Some(doc_line) = graph
                    .generic_elements
                    .get(&inline_id)
                    .and_then(|e| e.doc.as_deref())
                    .map(super::structural::helpers::format_single_line_doc)
                    .filter(|s| !s.is_empty())
                {
                    display_attrs.push(format!("  {doc_line}"));
                }
            }
        }

        let (width, height) = fit_requirement_card_size(
            stereo,
            eff_short_id.as_deref(),
            &req.name,
            type_name.as_deref(),
            &display_attrs,
            eff_doc.as_deref(),
        );
        input.nodes.push(LayoutNodeSpec {
            path: path.clone(),
            parent: None,
            label: req.name.clone(),
            shape: NodeShape::RequirementCard,
            width,
            height,
            header_height: height,
            ports: vec![],
            span: req.span.clone(),
        });
        meta.insert(
            path.canonical_key(),
            NodeMeta {
                is_def: !req.is_usage,
                type_name,
                type_def: req.type_def.clone().or_else(|| Some(req.id.clone())),
                specializes: None,
                multiplicity: None,
                source_file: req.span.file.clone(),
                origin: FeatureOrigin::Owned,
                attributes: display_attrs,
                short_id: eff_short_id,
                doc: eff_doc,
                stereotype: stereo.to_string(),
                badges: super::badges_for_element(graph, &req.id),
                icon_uri: None,
            },
        );

        for (idx, child_id) in req.children.iter().enumerate() {
            if *extra_count >= max_extras {
                break;
            }
            if let Some(child_req) = graph.requirements.get(child_id) {
                let child_path = push_requirement_node_recursive(
                    graph,
                    child_req,
                    expanded_keys,
                    extra_count,
                    max_extras,
                    input,
                    meta,
                );
                input.edges.push(LayoutEdgeSpec {
                    id: format!("req_comp#{}#{idx}", child_id),
                    source_node: path.clone(),
                    source_port: None,
                    target_node: child_path,
                    target_port: None,
                    kind: RelationshipKind::Composition,
                    label: None,
                    guard: None,
                    end_labels: None,
                    span: child_req.span.clone(),
                });
            }
        }
    }
    path
}

pub(super) fn resolve_visible_requirement_path(
    req_ref: &ElementId,
    nodes: &[LayoutNodeSpec],
) -> Option<InstancePath> {
    let normalized = req_ref.as_str().replace('.', "::");
    let short = normalized.rsplit("::").next().unwrap_or(&normalized);
    if let Some(n) = nodes.iter().find(|n| {
        n.shape == NodeShape::RequirementCard
            && n.path.0.last().is_some_and(|id| id.as_str() == normalized)
    }) {
        return Some(n.path.clone());
    }
    if let Some(n) = nodes.iter().find(|n| {
        n.shape == NodeShape::RequirementCard
            && n.path
                .0
                .last()
                .is_some_and(|id| id.as_str().ends_with(&format!("::{normalized}")))
    }) {
        return Some(n.path.clone());
    }
    let mut matches = nodes.iter().filter(|n| {
        n.shape == NodeShape::RequirementCard
            && (n.label == short || n.path.0.last().is_some_and(|id| id.short_name() == short))
    });
    let first = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    Some(first.path.clone())
}
