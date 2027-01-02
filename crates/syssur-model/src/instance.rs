use crate::elements::{AttributeUsage, FeatureOrigin, PartUsage, PortUsage};
use crate::graph::DefinitionGraph;
use crate::ids::{ElementId, InstancePath, Span};
use crate::IndexedDefinitionGraph;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Contextual occurrence node resolved dynamically from a `DefinitionGraph`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstanceNode {
    pub path: InstancePath,
    pub label: String,
    pub type_def: Option<ElementId>,
    pub origin: FeatureOrigin,
    pub ports: Vec<PortUsage>,
    #[serde(default)]
    pub attributes: Vec<AttributeUsage>,
    #[serde(default)]
    pub doc: Option<String>,
    pub children: Vec<InstanceNode>,
    pub span: Span,
}

impl InstanceNode {
    /// Expands a `PartDef` or top-level `PartUsage` into a contextual occurrence tree.
    pub fn expand_from_graph(
        graph: &DefinitionGraph,
        root: &ElementId,
        max_depth: usize,
    ) -> Option<Self> {
        let indexed = graph.indexed();
        if let Some(def) = indexed.resolve_part_def(root) {
            let path = InstancePath::root(def.id.clone());
            return Some(Self::build_from_def(
                &indexed,
                &path,
                &def.name,
                &def.id,
                FeatureOrigin::Owned,
                def.span.clone(),
                max_depth,
            ));
        }

        let usage = indexed.graph().top_level_parts.get(root)?;
        let path = InstancePath::root(usage.id.clone());
        Some(Self::build_from_usage(&indexed, &path, usage, max_depth))
    }

    fn build_from_def(
        graph: &IndexedDefinitionGraph<'_>,
        path: &InstancePath,
        label: &str,
        def_id: &ElementId,
        origin: FeatureOrigin,
        span: Span,
        depth_left: usize,
    ) -> Self {
        let ports = graph.effective_ports_for_def(def_id);
        let attributes = graph.effective_attributes_for_def(def_id);
        let children = if depth_left == 0 {
            Vec::new()
        } else {
            let usages = graph.effective_parts_for_def(def_id);
            Self::expand_usages(graph, path, &usages, depth_left - 1)
        };
        let doc = graph.resolve_part_def(def_id).and_then(|d| d.doc.clone());
        Self {
            path: path.clone(),
            label: label.to_string(),
            type_def: Some(def_id.clone()),
            origin,
            ports,
            attributes,
            doc,
            children,
            span,
        }
    }

    fn build_from_usage(
        graph: &IndexedDefinitionGraph<'_>,
        path: &InstancePath,
        usage: &PartUsage,
        depth_left: usize,
    ) -> Self {
        let mut ports = usage.ports.clone();
        let mut by_attr: BTreeMap<String, AttributeUsage> = BTreeMap::new();
        let mut merged_parts: Vec<PartUsage> = Vec::new();
        if let Some(ref td) = usage.type_def {
            if ports.is_empty() {
                ports = graph.effective_ports_for_def(td);
            }
            for attr in graph.effective_attributes_for_def(td) {
                by_attr.insert(attr.name.clone(), attr);
            }
            if depth_left > 0 {
                merged_parts = graph.effective_parts_for_def(td);
            }
        }
        for local in &usage.attributes {
            let mut merged = local.clone();
            if let Some(prev) = by_attr.get(&merged.name) {
                if merged.type_name.is_none() {
                    merged.type_name = prev.type_name.clone();
                }
                if merged.value_expr.is_none() {
                    merged.value_expr = prev.value_expr.clone();
                }
            }
            by_attr.insert(merged.name.clone(), merged);
        }
        let mut attributes: Vec<AttributeUsage> = by_attr.into_values().collect();
        attributes.sort_by(|a, b| a.span.cmp(&b.span).then_with(|| a.name.cmp(&b.name)));
        let children = if depth_left > 0 {
            let effective_children = merge_part_usages(&merged_parts, &usage.nested_parts);
            if effective_children.is_empty() {
                Vec::new()
            } else {
                Self::expand_usages(graph, path, &effective_children, depth_left - 1)
            }
        } else {
            Vec::new()
        };
        Self {
            path: path.clone(),
            label: usage.name.clone(),
            type_def: usage.type_def.clone(),
            origin: usage.origin.clone(),
            ports,
            attributes,
            doc: usage.doc.clone(),
            children,
            span: usage.span.clone(),
        }
    }

    fn expand_usages(
        graph: &IndexedDefinitionGraph<'_>,
        parent_path: &InstancePath,
        usages: &[PartUsage],
        depth_left: usize,
    ) -> Vec<Self> {
        let subsetted_targets: BTreeSet<String> = usages
            .iter()
            .filter_map(|u| match &u.origin {
                FeatureOrigin::Subsetted(target) => Some(target.short_name().to_string()),
                _ => None,
            })
            .collect();

        let mut out = Vec::new();
        for usage in usages {
            if let Some(count) = usage.multiplicity {
                if count > 1 && subsetted_targets.contains(&usage.name) {
                    // Explicit subsetting usages (e.g. frontLeftWheel :> wheel) represent the slots.
                    continue;
                }
                if count > 1 {
                    for idx in 1..=count {
                        let indexed_id = ElementId::new(format!("{}#{}", usage.id, idx));
                        let child_path = parent_path.push(indexed_id);
                        let mut node =
                            Self::build_from_usage(graph, &child_path, usage, depth_left);
                        node.label = format!("{}[{}]", usage.name, idx);
                        out.push(node);
                    }
                    continue;
                }
            }

            let child_path = parent_path.push(usage.id.clone());
            out.push(Self::build_from_usage(
                graph,
                &child_path,
                usage,
                depth_left,
            ));
        }
        out
    }
}

fn merge_part_usage_pair(base: &PartUsage, local: &PartUsage) -> PartUsage {
    let mut merged = local.clone();
    if merged.type_def.is_none() {
        merged.type_def = base.type_def.clone();
    }
    if merged.multiplicity.is_none() {
        merged.multiplicity = base.multiplicity;
    }
    if merged.doc.is_none() {
        merged.doc = base.doc.clone();
    }
    if merged.ports.is_empty() {
        merged.ports = base.ports.clone();
    } else if !base.ports.is_empty() {
        let mut ports = base.ports.clone();
        for p in &local.ports {
            if let Some(slot) = ports.iter_mut().find(|bp| bp.name == p.name) {
                *slot = p.clone();
            } else {
                ports.push(p.clone());
            }
        }
        merged.ports = ports;
    }
    if !base.attributes.is_empty() {
        let mut attrs = base.attributes.clone();
        for a in &local.attributes {
            if let Some(slot) = attrs.iter_mut().find(|ba| ba.name == a.name) {
                let mut next = a.clone();
                if next.type_name.is_none() {
                    next.type_name = slot.type_name.clone();
                }
                if next.value_expr.is_none() {
                    next.value_expr = slot.value_expr.clone();
                }
                *slot = next;
            } else {
                attrs.push(a.clone());
            }
        }
        merged.attributes = attrs;
    }
    merged.nested_parts = merge_part_usages(&base.nested_parts, &local.nested_parts);
    merged
}

fn merge_part_usages(base: &[PartUsage], locals: &[PartUsage]) -> Vec<PartUsage> {
    let mut out: Vec<PartUsage> = base.to_vec();
    for local in locals {
        if let Some(pos) = out.iter().position(|b| {
            b.name == local.name
                || matches!(
                    &local.origin,
                    FeatureOrigin::Redefined(t) if t.short_name() == b.name
                )
        }) {
            out[pos] = merge_part_usage_pair(&out[pos], local);
        } else {
            out.push(local.clone());
        }
    }
    out
}
