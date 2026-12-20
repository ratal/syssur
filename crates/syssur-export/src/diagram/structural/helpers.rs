use super::super::sizing::{fit_part_block_size, part_block_container_top_inset, PartBlockSizing};
use super::super::NodeMeta;
use std::collections::{BTreeMap, BTreeSet};
use syssur_layout::{LayoutInput, LayoutNodeSpec, LayoutPortSpec, NodeShape};
use syssur_model::{
    DefinitionGraph, ElementId, FeatureOrigin, InstanceNode, InstancePath, SysmlElementKind,
    ViewFilter,
};

pub(super) fn find_part_multiplicity(graph: &DefinitionGraph, id: &ElementId) -> Option<u32> {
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

pub(super) fn find_part_owned_features<'a>(
    graph: &'a DefinitionGraph,
    id: &ElementId,
) -> &'a [String] {
    let base = id.as_str().split('#').next().unwrap_or(id.as_str());
    let base_id = ElementId::new(base);
    fn search<'a>(u: &'a syssur_model::PartUsage, id: &ElementId) -> Option<&'a [String]> {
        if &u.id == id {
            return Some(u.owned_features.as_slice());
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
        .unwrap_or(&[])
}

pub(super) fn format_part_stereotype(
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

pub(super) fn sysml_metaclass_for_generic(kind: SysmlElementKind, is_def: bool) -> &'static str {
    super::super::metaclass_spec::metaclass_for_generic(kind, is_def)
}

#[derive(Clone, Copy)]
pub(super) struct FilteredLayoutCollect<'a> {
    pub is_compound_root: bool,
    pub filter: Option<&'a ViewFilter>,
    pub expand_matched_descendants: bool,
}

pub(super) struct LayoutAccumulator<'a> {
    pub seen_keys: &'a mut BTreeSet<String>,
    pub input: &'a mut LayoutInput,
    pub meta: &'a mut BTreeMap<String, NodeMeta>,
}

pub(super) fn collect_layout_nodes_filtered(
    graph: &DefinitionGraph,
    node: &InstanceNode,
    parent_path: Option<&InstancePath>,
    opts: FilteredLayoutCollect<'_>,
    acc: &mut LayoutAccumulator<'_>,
) {
    let FilteredLayoutCollect {
        is_compound_root,
        filter,
        expand_matched_descendants,
    } = opts;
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
                || node
                    .type_def
                    .as_ref()
                    .is_some_and(|td| f.matches_element(td));
            id_ok && super::super::filter_allows_element(graph, f, leaf, mc)
        })
    });

    if self_matches {
        let key = node.path.canonical_key();
        if acc.seen_keys.insert(key.clone()) {
            let leaf_id = node.path.leaf();
            let base_leaf = leaf_id.map(|leaf| {
                ElementId::new(leaf.as_str().split('#').next().unwrap_or(leaf.as_str()))
            });
            let is_def = node.path.0.len() == 1
                && leaf_id.is_some_and(|leaf| graph.part_defs.contains_key(leaf));

            let mut attributes: Vec<String> = node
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

            let owned_features: &[String] = if is_def {
                leaf_id
                    .and_then(|leaf| graph.part_defs.get(leaf))
                    .map(|pd| pd.owned_features.as_slice())
                    .unwrap_or(&[])
            } else {
                base_leaf
                    .as_ref()
                    .map(|id| find_part_owned_features(graph, id))
                    .unwrap_or(&[])
            };
            for feat in owned_features {
                if !attributes.contains(feat) {
                    attributes.push(feat.clone());
                }
            }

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
            let (width, height) = fit_part_block_size(&PartBlockSizing {
                stereotype: &stereotype,
                label: &node.label,
                type_name: type_name.as_deref(),
                specializes: specializes.as_deref(),
                multiplicity,
                origin: &node.origin,
                attributes: &attributes,
                port_count: ports.len(),
            });
            let header_height = part_block_container_top_inset(&node.origin, &attributes);
            acc.input.nodes.push(LayoutNodeSpec {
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

            let doc = if is_def {
                node.type_def
                    .as_ref()
                    .and_then(|td| graph.resolve_part_def(td))
                    .and_then(|pd| pd.doc.clone())
            } else {
                None
            };

            acc.meta.insert(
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
                    doc,
                    stereotype,
                    badges: base_leaf
                        .as_ref()
                        .map(|id| super::super::badges_for_element(graph, id))
                        .unwrap_or_default(),
                    icon_uri: None,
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

    let child_opts = FilteredLayoutCollect {
        is_compound_root: false,
        filter: child_filter,
        expand_matched_descendants,
    };
    for child in &node.children {
        collect_layout_nodes_filtered(graph, child, next_parent, child_opts, acc);
    }
}

pub(super) fn path_matches_segments(path: &InstancePath, segments: &[&str]) -> bool {
    if segments.is_empty() || path.0.len() < segments.len() {
        return false;
    }
    path.0[path.0.len() - segments.len()..]
        .iter()
        .zip(segments.iter())
        .all(|(id, seg)| id.short_name().split('#').next().unwrap_or("") == *seg)
}

pub(super) fn resolve_connection_node_path(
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

pub(super) fn resolve_connection_endpoint(
    raw_path: &str,
    owner_scope: &ElementId,
    nodes: &[LayoutNodeSpec],
    visible_by_short: &BTreeMap<String, InstancePath>,
) -> Option<(InstancePath, Option<String>)> {
    let full_segments: Vec<&str> = raw_path.split('.').filter(|s| !s.is_empty()).collect();
    if !full_segments.is_empty() {
        let owner_key = owner_scope.as_str();
        let owner_short = owner_scope.short_name();
        if !owner_key.is_empty() {
            if let Some(found) = nodes.iter().find(|n| {
                path_matches_segments(&n.path, &full_segments)
                    && n.path
                        .0
                        .iter()
                        .any(|seg| seg.as_str() == owner_key || seg.short_name() == owner_short)
            }) {
                return Some((found.path.clone(), None));
            }
        }
        if let Some(found) = nodes
            .iter()
            .find(|n| path_matches_segments(&n.path, &full_segments))
        {
            return Some((found.path.clone(), None));
        }
        // Handle 3+ segment `part.port.feature` paths (e.g. `h.hallExit_to_Classroom.air`
        // in RoomModel.sysml) by anchoring to the owning visible node + its port.
        if full_segments.len() >= 3 {
            for split_idx in (1..full_segments.len()).rev() {
                let prefix = &full_segments[..split_idx];
                let port_name = full_segments[split_idx];
                if !owner_key.is_empty() {
                    if let Some(found) = nodes.iter().find(|n| {
                        path_matches_segments(&n.path, prefix)
                            && n.path.0.iter().any(|seg| {
                                seg.as_str() == owner_key || seg.short_name() == owner_short
                            })
                            && n.ports.iter().any(|p| p.name == port_name)
                    }) {
                        return Some((found.path.clone(), Some(port_name.to_string())));
                    }
                }
                if let Some(found) = nodes.iter().find(|n| {
                    path_matches_segments(&n.path, prefix)
                        && n.ports.iter().any(|p| p.name == port_name)
                }) {
                    return Some((found.path.clone(), Some(port_name.to_string())));
                }
            }
        }
    }
    let (part_ref, port_opt) = split_port_ref(raw_path);
    let node_path = resolve_connection_node_path(part_ref, owner_scope, nodes, visible_by_short)?;
    Some((node_path, port_opt.map(str::to_string)))
}

pub fn split_port_ref(path: &str) -> (&str, Option<&str>) {
    match path.rsplit_once('.') {
        Some((part, port)) => (part, Some(port)),
        None => (path, None),
    }
}
