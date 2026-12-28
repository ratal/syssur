use super::super::sizing::{fit_part_block_size, part_block_container_top_inset, PartBlockSizing};
use super::super::NodeMeta;
use std::collections::{BTreeMap, BTreeSet};
use syssur_layout::{LayoutInput, LayoutNodeSpec, LayoutPortSpec, NodeShape};
use syssur_model::{
    DefinitionGraph, ElementId, FeatureOrigin, InstanceNode, InstancePath, SemanticRelationship,
    SysmlElementKind, ViewFilter,
};

pub(super) fn semantic_membership_relationships_by_source(
    graph: &DefinitionGraph,
) -> BTreeMap<String, Vec<&SemanticRelationship>> {
    graph
        .semantic
        .relationships
        .iter()
        .filter(|relationship| {
            relationship.kind == syssur_model::RelationshipKind::Membership
                && matches!(
                    relationship.metaclass.as_str(),
                    "ReturnParameterMembership"
                        | "SubjectMembership"
                        | "FeatureMembership"
                        | "VariantMembership"
                        | "EndFeatureMembership"
                        | "ViewRenderingMembership"
                )
        })
        .fold(BTreeMap::new(), |mut out, relationship| {
            let source = relationship
                .source
                .split("::")
                .map(|segment| segment.trim().trim_matches(['\'', '"']))
                .collect::<Vec<_>>()
                .join("::");
            out.entry(source).or_default().push(relationship);
            out
        })
}

struct MembershipCompartmentContext<'a> {
    graph: &'a DefinitionGraph,
    relationships_by_source: &'a BTreeMap<String, Vec<&'a SemanticRelationship>>,
    rendered_ports: &'a BTreeSet<String>,
    visible_semantic_ids: &'a BTreeSet<String>,
}

pub(super) fn append_semantic_membership_compartments<'a>(
    graph: &'a DefinitionGraph,
    relationships_by_source: &'a BTreeMap<String, Vec<&'a SemanticRelationship>>,
    rendered_ports: &'a BTreeSet<String>,
    visible_semantic_ids: &'a BTreeSet<String>,
    owner: &ElementId,
    path: Option<&str>,
    attributes: &mut Vec<String>,
) {
    fn append_owned_features(
        context: &MembershipCompartmentContext<'_>,
        owner: &ElementId,
        path: Option<&str>,
        attributes: &mut Vec<String>,
        visited: &mut BTreeSet<String>,
        depth: usize,
    ) {
        if depth >= 8 || !visited.insert(owner.as_str().to_string()) {
            return;
        }
        let normalize_id = |raw: &str| {
            raw.split("::")
                .map(|segment| segment.trim().trim_matches(['\'', '"']))
                .collect::<Vec<_>>()
                .join("::")
        };
        let normalized_owner = normalize_id(owner.as_str());
        for relationship in context
            .relationships_by_source
            .get(&normalized_owner)
            .into_iter()
            .flatten()
        {
            let Some(target) = context
                .graph
                .semantic
                .elements
                .get(&ElementId::new(&relationship.target))
            else {
                continue;
            };
            let name = target.name.clone().unwrap_or_else(|| {
                relationship
                    .target
                    .rsplit("::")
                    .next()
                    .unwrap_or("")
                    .to_string()
            });
            let display_name = path
                .filter(|_| !name.is_empty())
                .map_or_else(|| name.clone(), |path| format!("{path}.{name}"));
            let type_name = target
                .type_refs
                .first()
                .map(|type_ref| type_ref.short_name())
                .filter(|type_name| !type_name.is_empty());
            let prefix = if relationship.metaclass == "ReturnParameterMembership" {
                "return"
            } else if relationship.metaclass == "SubjectMembership" {
                "subject"
            } else {
                ""
            };
            let is_compartment_only = !context.visible_semantic_ids.contains(target.id.as_str());
            let rendering_already_represented = relationship.metaclass == "ViewRenderingMembership"
                && context
                    .graph
                    .semantic
                    .relationships
                    .iter()
                    .any(|reference| {
                        reference.kind == syssur_model::RelationshipKind::ReferenceSubsetting
                            && reference.source == relationship.target
                            && attributes.iter().any(|existing| {
                                let name = reference
                                    .target
                                    .rsplit("::")
                                    .next()
                                    .unwrap_or(&reference.target)
                                    .trim_matches(['\'', '"']);
                                existing
                                    .split(|character: char| {
                                        character.is_whitespace()
                                            || matches!(
                                                character,
                                                ':' | '='
                                                    | ','
                                                    | ';'
                                                    | '['
                                                    | ']'
                                                    | '('
                                                    | ')'
                                                    | '{'
                                                    | '}'
                                            )
                                    })
                                    .map(|token| token.trim_matches(['\'', '"']))
                                    .any(|token| token == name)
                            })
                    });
            let entry = match (display_name.is_empty(), type_name) {
                (true, Some(type_name)) if !prefix.is_empty() => format!("{prefix} : {type_name}"),
                (false, Some(type_name)) if !prefix.is_empty() => {
                    format!("{prefix} {display_name} : {type_name}")
                }
                (false, None) if !prefix.is_empty() => format!("{prefix} {display_name}"),
                (true, None) if !prefix.is_empty() => prefix.to_string(),
                (_, Some(type_name)) => format!("{display_name} : {type_name}"),
                (_, None) => display_name.clone(),
            };
            if (is_compartment_only || !prefix.is_empty())
                && !(path.is_none() && context.rendered_ports.contains(&name))
                && !rendering_already_represented
                && !entry.is_empty()
                && !attributes.iter().any(|existing| {
                    existing
                        .split(|character: char| {
                            character.is_whitespace()
                                || matches!(
                                    character,
                                    ':' | '=' | ',' | ';' | '[' | ']' | '(' | ')' | '{' | '}'
                                )
                        })
                        .map(|token| token.trim_matches(['\'', '"']))
                        .any(|token| {
                            if path.is_none() {
                                token == name
                            } else {
                                token == display_name
                            }
                        })
                })
            {
                attributes.push(entry);
            }
            if is_compartment_only && !display_name.is_empty() {
                append_owned_features(
                    context,
                    &target.id,
                    Some(&display_name),
                    attributes,
                    visited,
                    depth + 1,
                );
            }
        }
    }

    let context = MembershipCompartmentContext {
        graph,
        relationships_by_source,
        rendered_ports,
        visible_semantic_ids,
    };
    append_owned_features(&context, owner, path, attributes, &mut BTreeSet::new(), 0);
}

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
    pub compact_leaf_parts: bool,
}

fn is_part_referenced_in_connections(graph: &DefinitionGraph, child: &InstanceNode) -> bool {
    let short = child.label.as_str();
    let leaf_str = child.path.leaf().map(|id| id.as_str());
    graph.connections.iter().any(|conn| {
        let matches_endpoint = |ep: &str| {
            ep == short
                || leaf_str.is_some_and(|l| ep == l)
                || ep.split(['.', ':']).any(|seg| seg == short)
        };
        matches_endpoint(&conn.source_path) || matches_endpoint(&conn.target_path)
    })
}

fn has_owned_table7_occurrence(graph: &DefinitionGraph, leaf: &ElementId) -> bool {
    let prefix = format!("{}::", leaf.as_str());
    graph.generic_elements.iter().any(|(id, elem)| {
        id.as_str().starts_with(&prefix)
            && matches!(
                elem.kind,
                SysmlElementKind::Occurrence
                    | SysmlElementKind::Timeslice
                    | SysmlElementKind::Snapshot
                    | SysmlElementKind::EventOccurrence
            )
    })
}

fn classify_compartment_section(entry: &str) -> &'static str {
    let trimmed = entry.trim_start().trim_start_matches('^').trim_start();
    let rest = trimmed
        .strip_prefix("in ")
        .or_else(|| trimmed.strip_prefix("out "))
        .or_else(|| trimmed.strip_prefix("inout "))
        .or_else(|| trimmed.strip_prefix("ref "))
        .unwrap_or(trimmed);
    if rest.starts_with("item ") {
        "items"
    } else if rest.starts_with("part ") {
        "parts"
    } else if rest.starts_with("constraint ") || rest.starts_with("assert ") {
        "constraints"
    } else if rest.starts_with("requirement ")
        || rest.starts_with("satisfy ")
        || rest.starts_with("verify ")
    {
        "requirements"
    } else if rest.starts_with("action ") || rest.starts_with("perform ") {
        "actions"
    } else if rest.starts_with("state ") || rest.starts_with("exhibit ") {
        "states"
    } else {
        "attributes"
    }
}

pub(crate) fn format_single_line_doc(doc: &str) -> String {
    let normalized = doc.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.chars().count() > 56 {
        let mut s: String = normalized.chars().take(53).collect();
        s.push('…');
        s
    } else {
        normalized
    }
}

fn build_grouped_compartments(
    raw_attrs: Vec<String>,
    leaf_parts: Vec<String>,
    doc_line: Option<String>,
) -> Vec<String> {
    let mut attrs = Vec::new();
    let mut items = Vec::new();
    let mut parts = Vec::new();
    let mut constraints = Vec::new();
    let mut requirements = Vec::new();
    let mut actions = Vec::new();
    let mut states = Vec::new();
    for entry in raw_attrs {
        match classify_compartment_section(&entry) {
            "items" => items.push(entry),
            "parts" => parts.push(entry),
            "constraints" => constraints.push(entry),
            "requirements" => requirements.push(entry),
            "actions" => actions.push(entry),
            "states" => states.push(entry),
            _ => attrs.push(entry),
        }
    }
    parts.extend(leaf_parts);
    let has_extra_sections = !items.is_empty()
        || !parts.is_empty()
        || !constraints.is_empty()
        || !requirements.is_empty()
        || !actions.is_empty()
        || !states.is_empty()
        || doc_line.is_some();
    if !has_extra_sections {
        return attrs;
    }
    let mut out = Vec::new();
    let push_sec = |out: &mut Vec<String>, title: &str, entries: Vec<String>| {
        if !entries.is_empty() {
            out.push(format!("## {title}"));
            out.extend(entries);
        }
    };
    push_sec(&mut out, "attributes", attrs);
    push_sec(&mut out, "items", items);
    push_sec(&mut out, "parts", parts);
    push_sec(&mut out, "constraints", constraints);
    push_sec(&mut out, "requirements", requirements);
    push_sec(&mut out, "actions", actions);
    push_sec(&mut out, "states", states);
    if let Some(d) = doc_line {
        out.push("## doc".to_string());
        out.push(d);
    }
    out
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
        compact_leaf_parts,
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

    let mut collapsed_child_indices = BTreeSet::new();
    let mut leaf_parts = Vec::new();
    if self_matches && compact_leaf_parts {
        for (idx, child) in node.children.iter().enumerate() {
            if !child.children.is_empty() || !child.ports.is_empty() {
                continue;
            }
            if is_part_referenced_in_connections(graph, child) {
                continue;
            }
            if let Some(cleaf) = child.path.leaf() {
                if has_owned_table7_occurrence(graph, cleaf) {
                    continue;
                }
            }
            let mult = child
                .path
                .leaf()
                .and_then(|l| find_part_multiplicity(graph, l))
                .map(|m| format!("[{m}]"))
                .unwrap_or_default();
            let ty = child
                .type_def
                .as_ref()
                .map(|d| format!(" : {}", d.short_name()))
                .unwrap_or_default();
            leaf_parts.push(format!("{}{ty}{mult}", child.label));
            collapsed_child_indices.insert(idx);
        }
    }

    if self_matches {
        let key = node.path.canonical_key();
        if acc.seen_keys.insert(key.clone()) {
            let leaf_id = node.path.leaf();
            let base_leaf = leaf_id.map(|leaf| {
                ElementId::new(leaf.as_str().split('#').next().unwrap_or(leaf.as_str()))
            });
            let is_def = node.path.0.len() == 1
                && leaf_id.is_some_and(|leaf| graph.part_defs.contains_key(leaf));

            let mut raw_attributes: Vec<String> = node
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
                if !raw_attributes.contains(feat) {
                    raw_attributes.push(feat.clone());
                }
            }

            let doc = if is_def {
                node.doc.clone().or_else(|| {
                    node.type_def
                        .as_ref()
                        .and_then(|td| graph.resolve_part_def(td))
                        .and_then(|pd| pd.doc.clone())
                })
            } else {
                node.doc.clone()
            };
            let doc_line = doc
                .as_deref()
                .map(format_single_line_doc)
                .filter(|s| !s.is_empty());
            let attributes = build_grouped_compartments(raw_attributes, leaf_parts, doc_line);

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
        compact_leaf_parts,
    };
    for (idx, child) in node.children.iter().enumerate() {
        if collapsed_child_indices.contains(&idx) {
            continue;
        }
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
) -> Option<(InstancePath, Option<String>, bool)> {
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
                return Some((found.path.clone(), None, true));
            }
        }
        if let Some(found) = nodes
            .iter()
            .find(|n| path_matches_segments(&n.path, &full_segments))
        {
            return Some((
                found.path.clone(),
                None,
                raw_path.contains("::") || full_segments.len() > 1,
            ));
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
                        return Some((found.path.clone(), Some(port_name.to_string()), true));
                    }
                }
                if let Some(found) = nodes.iter().find(|n| {
                    path_matches_segments(&n.path, prefix)
                        && n.ports.iter().any(|p| p.name == port_name)
                }) {
                    return Some((
                        found.path.clone(),
                        Some(port_name.to_string()),
                        raw_path.contains("::") || full_segments.len() > 1,
                    ));
                }
            }
        }
    }
    let (part_ref, port_opt) = split_port_ref(raw_path);
    let node_path = resolve_connection_node_path(part_ref, owner_scope, nodes, visible_by_short)?;
    Some((node_path, port_opt.map(str::to_string), false))
}

pub(super) fn path_belongs_to_scope(
    graph: &DefinitionGraph,
    path: &InstancePath,
    scope: &ElementId,
) -> bool {
    let id_in_scope = |id: &ElementId| {
        if id == scope {
            return true;
        }
        id.as_str()
            .strip_prefix(scope.as_str())
            .is_some_and(|suffix| suffix.starts_with("::") || suffix.starts_with('.'))
    };
    if path.0.iter().any(id_in_scope) {
        return true;
    }
    let mut current = path.leaf();
    while let Some(id) = current {
        if id_in_scope(id) {
            return true;
        }
        current = graph
            .semantic
            .elements
            .get(id)
            .and_then(|element| element.owner.as_ref());
    }
    false
}

pub fn split_port_ref(path: &str) -> (&str, Option<&str>) {
    match path.rsplit_once('.') {
        Some((part, port)) => (part, Some(port)),
        None => (path, None),
    }
}
