//! Dedicated SysML v2 Use Case diagram builder (`CaseOval`, `ActorStickFigure`,
//! `Subject`, `«include»`, typing & specialization links).

use super::structural::generic_nodes::{
    expand_case_element_children, is_case_element_kind, push_generic_element_node,
};
use super::{
    filter_allows_element, generic_element_metaclass, icon_data_uri_for_element,
    view_filter_for_scope, NodeMeta, ViewScope,
};
use std::collections::{BTreeMap, BTreeSet};
use syssur_layout::{LayoutDirection, LayoutEdgeSpec, LayoutInput};
use syssur_model::{
    DefinitionGraph, ElementId, InstancePath, RelationshipKind, SysmlElement, SysmlElementKind,
    ViewFilter,
};

fn is_use_case_scope_member(
    elem: &SysmlElement,
    scope: &ViewScope,
    filter: Option<&ViewFilter>,
    stdlib_pkgs: &BTreeSet<&str>,
) -> bool {
    let id_str = elem.id.as_str();
    if stdlib_pkgs
        .iter()
        .any(|pkg| id_str == *pkg || id_str.starts_with(&format!("{pkg}::")))
    {
        return false;
    }
    match scope {
        ViewScope::Workspace => true,
        ViewScope::AdHocRoot(root) => {
            let root_s = root.as_str();
            id_str == root_s || id_str.starts_with(&format!("{root_s}::"))
        }
        ViewScope::SysmlView(_) => {
            if let Some(f) = filter {
                f.matches_element(&elem.id)
                    || f.expose_patterns.iter().any(|p| {
                        let base = p
                            .strip_suffix("::**")
                            .or_else(|| p.strip_suffix("::*"))
                            .unwrap_or(p.as_str());
                        id_str == base || id_str.starts_with(&format!("{base}::"))
                    })
            } else {
                true
            }
        }
    }
}

fn is_owned_child_of_case(elem: &SysmlElement, case_ids: &BTreeSet<ElementId>) -> bool {
    let id_str = elem.id.as_str();
    case_ids.iter().any(|cid| {
        cid != &elem.id
            && id_str
                .strip_prefix(&format!("{}::", cid.as_str()))
                .is_some()
    })
}

/// Builds a layout input focused exclusively on Use Case / Case elements, their actors,
/// subjects, `«include»` relationships, and typing/specialization links.
pub fn build_use_case_layout_input(
    graph: &DefinitionGraph,
    scope: &ViewScope,
    direction: LayoutDirection,
) -> (LayoutInput, BTreeMap<String, NodeMeta>) {
    let filter = view_filter_for_scope(graph, scope);
    let stdlib_pkgs: BTreeSet<&str> = graph
        .packages
        .values()
        .filter(|p| p.is_library && p.is_standard)
        .map(|p| p.id.as_str())
        .collect();

    let mut input = LayoutInput {
        direction,
        target_aspect_ratio: 0.0,
        nodes: Vec::new(),
        edges: Vec::new(),
    };
    let mut meta = BTreeMap::new();
    let mut expanded_keys = BTreeSet::new();

    let mut candidates: Vec<&SysmlElement> = graph
        .generic_elements
        .values()
        .filter(|g| {
            matches!(
                g.kind,
                SysmlElementKind::UseCase
                    | SysmlElementKind::IncludeUseCase
                    | SysmlElementKind::Case
                    | SysmlElementKind::AnalysisCase
                    | SysmlElementKind::VerificationCase
                    | SysmlElementKind::Actor
                    | SysmlElementKind::Stakeholder
                    | SysmlElementKind::Subject
            )
        })
        .filter(|g| is_use_case_scope_member(g, scope, filter.as_ref(), &stdlib_pkgs))
        .filter(|g| match filter.as_ref() {
            Some(f) if !f.element_filters.is_empty() || !f.filter_exprs.is_empty() => {
                filter_allows_element(graph, f, &g.id, generic_element_metaclass(g))
            }
            _ => true,
        })
        .collect();
    candidates.sort_by(|a, b| a.span.cmp(&b.span).then_with(|| a.id.cmp(&b.id)));

    let case_ids: BTreeSet<ElementId> = candidates
        .iter()
        .filter(|g| is_case_element_kind(g.kind))
        .map(|g| g.id.clone())
        .collect();

    let mut rendered_cases: Vec<&SysmlElement> = Vec::new();
    for elem in &candidates {
        if is_case_element_kind(elem.kind) && !is_owned_child_of_case(elem, &case_ids) {
            push_generic_element_node(graph, elem, &mut expanded_keys, &mut input, &mut meta);
            expand_case_element_children(graph, elem, &mut expanded_keys, &mut input, &mut meta);
            rendered_cases.push(elem);
        }
    }

    // Include standalone actors/stakeholders not yet rendered via any case element.
    for elem in &candidates {
        if matches!(
            elem.kind,
            SysmlElementKind::Actor | SysmlElementKind::Stakeholder
        ) {
            push_generic_element_node(graph, elem, &mut expanded_keys, &mut input, &mut meta);
        }
    }

    // Emit typing and specialization links between rendered case/use-case nodes.
    let present_keys: BTreeSet<String> =
        input.nodes.iter().map(|n| n.path.canonical_key()).collect();
    for (idx, elem) in rendered_cases.iter().enumerate() {
        let src_path = InstancePath::root(elem.id.clone());
        if let Some(ref tr) = elem.type_ref {
            let resolved = graph.resolve_alias(tr);
            let target_id = if present_keys.contains(resolved.as_str()) {
                Some(resolved)
            } else {
                candidates
                    .iter()
                    .find(|c| c.is_def && c.name == tr.short_name())
                    .map(|c| c.id.clone())
            };
            if let Some(tid) = target_id {
                let dst_path = InstancePath::root(tid);
                if dst_path != src_path && present_keys.contains(&dst_path.canonical_key()) {
                    input.edges.push(LayoutEdgeSpec {
                        id: format!("uc_type#{idx}#{}", elem.id),
                        source_node: src_path.clone(),
                        source_port: None,
                        target_node: dst_path,
                        target_port: None,
                        kind: RelationshipKind::FeatureTyping,
                        label: Some(":".to_string()),
                        guard: None,
                        end_labels: None,
                        span: elem.span.clone(),
                    });
                }
            }
        }
        for (s_idx, sp) in elem.specializes.iter().enumerate() {
            let resolved = graph.resolve_alias(sp);
            let target_id = if present_keys.contains(resolved.as_str()) {
                Some(resolved)
            } else {
                candidates
                    .iter()
                    .find(|c| c.is_def && c.name == sp.short_name())
                    .map(|c| c.id.clone())
            };
            if let Some(tid) = target_id {
                let dst_path = InstancePath::root(tid);
                if dst_path != src_path && present_keys.contains(&dst_path.canonical_key()) {
                    input.edges.push(LayoutEdgeSpec {
                        id: format!("uc_spec#{idx}#{s_idx}#{}", elem.id),
                        source_node: src_path.clone(),
                        source_port: None,
                        target_node: dst_path,
                        target_port: None,
                        kind: RelationshipKind::Specialization,
                        label: None,
                        guard: None,
                        end_labels: None,
                        span: elem.span.clone(),
                    });
                }
            }
        }
    }

    for (key, m) in &mut meta {
        if m.icon_uri.is_none() {
            m.icon_uri = icon_data_uri_for_element(graph, &ElementId::new(key));
        }
    }

    (input, meta)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{export_svg, DiagramScene, SvgOptions};
    use syssur_lang::SysmlEngine;
    use syssur_layout::{compute_layout_with_full_overrides, LayoutOverrides, NodeShape};
    use syssur_model::ViewKind;

    fn load_optional_upstream_examples(
        entries: &[(&str, &str)],
    ) -> Option<BTreeMap<String, String>> {
        let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/sysml_view_editor");
        let mut files = BTreeMap::new();
        for &(virtual_name, rel_path) in entries {
            let full_path = base.join(rel_path);
            match std::fs::read_to_string(&full_path) {
                Ok(content) => {
                    files.insert((*virtual_name).into(), content);
                }
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => return None,
                Err(err) => panic!("failed to read {}: {err}", full_path.display()),
            }
        }
        Some(files)
    }

    #[test]
    fn builds_use_case_diagram_from_inline_sysml() {
        let src = r#"package UseCaseDemo {
    part def System;
    part def Operator;
    use case def InspectSystem {
        subject system : System;
        actor inspector : Operator;
    }
    use case OperateSystem {
        subject system : System;
        actor operator : Operator;
        objective {
            doc /* Deliver the requested service safely. */
        }
        include use case inspect : InspectSystem {
            subject system;
            actor inspector = operator;
        }
    }
}"#;
        let mut files = BTreeMap::new();
        files.insert("demo.sysml".into(), src.into());

        let parsed = SysmlEngine::parse_workspace(&files);
        let (input, meta) = build_use_case_layout_input(
            &parsed.graph,
            &ViewScope::Workspace,
            LayoutDirection::LeftToRight,
        );

        assert!(
            input
                .nodes
                .iter()
                .filter(|n| n.shape == NodeShape::CaseOval)
                .count()
                >= 2,
            "expected at least 2 CaseOval nodes, got {:?}",
            input
                .nodes
                .iter()
                .map(|n| (&n.label, n.shape))
                .collect::<Vec<_>>()
        );
        assert!(
            input
                .nodes
                .iter()
                .any(|n| n.shape == NodeShape::ActorStickFigure),
            "expected at least one ActorStickFigure node"
        );
        assert!(
            input
                .edges
                .iter()
                .any(|e| e.kind == RelationshipKind::Include),
            "expected at least one Include edge"
        );

        let layout = compute_layout_with_full_overrides(&input, &LayoutOverrides::default());
        let scene = DiagramScene {
            title: "Use Cases".into(),
            view_kind: ViewKind::General,
            direction: LayoutDirection::LeftToRight,
            input,
            layout,
            meta,
            notation: Default::default(),
        };
        let svg = export_svg(&scene, &SvgOptions::default());
        assert!(svg.starts_with("<svg") && svg.contains("</svg>"));
    }

    #[test]
    fn builds_use_case_diagram_with_actors_ovals_include_and_valid_svg() {
        let Some(files) = load_optional_upstream_examples(&[
            ("model.sysml", "use-cases/model.sysml"),
            ("views.sysml", "use-cases/views.sysml"),
        ]) else {
            return;
        };

        let parsed = SysmlEngine::parse_workspace(&files);
        let (input, meta) = build_use_case_layout_input(
            &parsed.graph,
            &ViewScope::Workspace,
            LayoutDirection::LeftToRight,
        );

        assert!(
            input.nodes.iter().any(|n| n.shape == NodeShape::CaseOval),
            "expected at least one CaseOval node, got {:?}",
            input
                .nodes
                .iter()
                .map(|n| (&n.label, n.shape))
                .collect::<Vec<_>>()
        );
        assert!(
            input
                .nodes
                .iter()
                .any(|n| n.shape == NodeShape::ActorStickFigure),
            "expected at least one ActorStickFigure node"
        );
        assert!(
            input
                .edges
                .iter()
                .any(|e| e.kind == RelationshipKind::Include),
            "expected at least one Include edge"
        );

        let layout = compute_layout_with_full_overrides(&input, &LayoutOverrides::default());
        let scene = DiagramScene {
            title: "Use Cases".into(),
            view_kind: ViewKind::General,
            direction: LayoutDirection::LeftToRight,
            input,
            layout,
            meta,
            notation: Default::default(),
        };
        let svg = export_svg(&scene, &SvgOptions::default());
        assert!(svg.starts_with("<svg") && svg.contains("</svg>"));
    }

    #[test]
    fn builds_use_case_diagram_for_air_compressor_use_cases() {
        let Some(files) = load_optional_upstream_examples(&[
            ("types.sysml", "air-compressor/types.sysml"),
            ("components.sysml", "air-compressor/components.sysml"),
            ("system.sysml", "air-compressor/system.sysml"),
            ("use-cases.sysml", "air-compressor/use-cases.sysml"),
        ]) else {
            return;
        };

        let parsed = SysmlEngine::parse_workspace(&files);
        let (input, _meta) = build_use_case_layout_input(
            &parsed.graph,
            &ViewScope::Workspace,
            LayoutDirection::LeftToRight,
        );
        assert!(
            input
                .nodes
                .iter()
                .filter(|n| n.shape == NodeShape::CaseOval)
                .count()
                >= 2
        );
        assert!(input
            .nodes
            .iter()
            .any(|n| n.shape == NodeShape::ActorStickFigure));
    }
}
