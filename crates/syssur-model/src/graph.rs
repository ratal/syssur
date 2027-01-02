use crate::elements::{
    ActionNode, AttributeUsage, ConnectionEdge, ConstraintVerdictItem, DiagnosticItem,
    ElementModifiers, FeatureOrigin, GeometryItem, MetadataAnnotation, PackageNode, PartDef,
    PartUsage, PortDef, PortDirection, PortUsage, RequirementNode, SemanticMetadataDef,
    SequenceNode, StateNode, SuccessionEdge, SuspectImpact, SysmlElement, SysmlElementKind,
    TraceLink, TradeStudyNode, TransitionEdge, ViewDef,
};
use crate::ids::ElementId;
use crate::semantic::SemanticGraph;
use crate::{DefinitionGraphIndex, IndexedDefinitionGraph};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

fn unique_match<'a, T>(mut matches: impl Iterator<Item = &'a T>) -> Option<&'a T> {
    let found = matches.next()?;
    matches.next().is_none().then_some(found)
}

pub(crate) trait DefinitionResolver {
    fn resolve_part_def(&self, target: &ElementId) -> Option<&PartDef>;
    fn resolve_port_def(&self, target: &ElementId) -> Option<&PortDef>;
}

/// Derived SysML v2 diagram/analysis projection of a metamodel-faithful
/// canonical model. It intentionally omits unnamed and synthetic abstract-
/// syntax elements and is not the authoritative ownership or interchange
/// representation.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefinitionGraph {
    pub packages: BTreeMap<ElementId, PackageNode>,
    pub part_defs: BTreeMap<ElementId, PartDef>,
    pub port_defs: BTreeMap<ElementId, PortDef>,
    pub top_level_parts: BTreeMap<ElementId, PartUsage>,
    pub connections: Vec<ConnectionEdge>,
    pub actions: BTreeMap<ElementId, ActionNode>,
    pub successions: Vec<SuccessionEdge>,
    pub states: BTreeMap<ElementId, StateNode>,
    pub transitions: Vec<TransitionEdge>,
    #[serde(default)]
    pub sequences: BTreeMap<ElementId, SequenceNode>,
    pub generic_elements: BTreeMap<ElementId, SysmlElement>,
    pub requirements: BTreeMap<ElementId, RequirementNode>,
    pub trace_links: Vec<TraceLink>,
    pub views: BTreeMap<ElementId, ViewDef>,
    pub element_modifiers: BTreeMap<ElementId, ElementModifiers>,
    pub diagnostics: Vec<DiagnosticItem>,
    pub verdicts: Vec<ConstraintVerdictItem>,
    #[serde(default)]
    pub metadata_annotations: Vec<MetadataAnnotation>,
    #[serde(default)]
    pub trade_studies: BTreeMap<ElementId, TradeStudyNode>,
    #[serde(default)]
    pub geometry_items: BTreeMap<ElementId, GeometryItem>,
    #[serde(default)]
    pub element_uuids: BTreeMap<ElementId, String>,
    #[serde(default)]
    pub semantic_metadata_defs: BTreeMap<ElementId, SemanticMetadataDef>,
    #[serde(default)]
    pub suspect_elements: BTreeMap<ElementId, SuspectImpact>,
    #[serde(default)]
    pub semantic: SemanticGraph,
}

impl DefinitionGraph {
    /// Builds an immutable index after the graph has been fully populated.
    ///
    /// Rebuild the index after mutating any public collection on this graph.
    #[must_use]
    pub fn query_index(&self) -> DefinitionGraphIndex {
        DefinitionGraphIndex::new(self)
    }

    /// Pairs this graph with an index that can be reused within an operation.
    #[must_use]
    pub fn indexed(&self) -> IndexedDefinitionGraph<'_> {
        IndexedDefinitionGraph::new(self)
    }

    /// Follows `SysmlElementKind::Alias` (`type_ref`) chains with cycle detection (§7.5.2).
    pub fn resolve_alias(&self, target: &ElementId) -> ElementId {
        let mut cur = target.clone();
        let mut visited = BTreeSet::new();
        while visited.insert(cur.clone()) {
            let short = cur.short_name();
            let next_alias = self
                .generic_elements
                .get(&cur)
                .filter(|e| e.kind == SysmlElementKind::Alias)
                .or_else(|| {
                    unique_match(self.generic_elements.values().filter(|e| {
                        e.kind == SysmlElementKind::Alias
                            && (e.name == short || e.id.as_str().ends_with(&format!("::{short}")))
                    }))
                })
                .and_then(|e| e.type_ref.as_ref())
                .cloned();
            match next_alias {
                Some(next) if next != cur => cur = next,
                _ => break,
            }
        }
        cur
    }

    /// Looks up a `PartDef` by exact `ElementId`, unique short name, or alias.
    pub fn resolve_part_def(&self, target: &ElementId) -> Option<&PartDef> {
        let resolved = self.resolve_alias(target);
        if let Some(found) = self.part_defs.get(&resolved) {
            return Some(found);
        }
        let short = resolved.short_name();
        unique_match(
            self.part_defs.values().filter(|def| {
                def.name == short || def.id.as_str().ends_with(&format!("::{short}"))
            }),
        )
    }

    /// Looks up a top-level `ActionNode` by exact `ElementId`, unique short name, or alias.
    pub fn resolve_action(&self, target: &ElementId) -> Option<&ActionNode> {
        let resolved = self.resolve_alias(target);
        if let Some(found) = self.actions.get(&resolved) {
            return Some(found);
        }
        let short = resolved.short_name();
        unique_match(
            self.actions.values().filter(|act| {
                act.name == short || act.id.as_str().ends_with(&format!("::{short}"))
            }),
        )
    }

    /// Looks up a top-level `StateNode` by exact `ElementId`, unique short name, or alias.
    pub fn resolve_state(&self, target: &ElementId) -> Option<&StateNode> {
        let resolved = self.resolve_alias(target);
        if let Some(found) = self.states.get(&resolved) {
            return Some(found);
        }
        let short = resolved.short_name();
        unique_match(
            self.states
                .values()
                .filter(|st| st.name == short || st.id.as_str().ends_with(&format!("::{short}"))),
        )
    }

    /// Looks up a top-level `SequenceNode` by exact `ElementId`, unique short name, or alias.
    pub fn resolve_sequence(&self, target: &ElementId) -> Option<&SequenceNode> {
        let resolved = self.resolve_alias(target);
        if let Some(found) = self.sequences.get(&resolved) {
            return Some(found);
        }
        let short = resolved.short_name();
        unique_match(
            self.sequences.values().filter(|seq| {
                seq.name == short || seq.id.as_str().ends_with(&format!("::{short}"))
            }),
        )
    }

    /// Looks up a `RequirementNode` by exact `ElementId`, unique short name, or alias.
    pub fn resolve_requirement(&self, target: &ElementId) -> Option<&RequirementNode> {
        let resolved = self.resolve_alias(target);
        if let Some(found) = self.requirements.get(&resolved) {
            return Some(found);
        }
        let short = resolved.short_name();
        unique_match(
            self.requirements.values().filter(|req| {
                req.name == short || req.id.as_str().ends_with(&format!("::{short}"))
            }),
        )
    }

    /// Looks up a `PortDef` by exact `ElementId`, unique short name, or alias.
    pub fn resolve_port_def(&self, target: &ElementId) -> Option<&PortDef> {
        let resolved = self.resolve_alias(target);
        if let Some(found) = self.port_defs.get(&resolved) {
            return Some(found);
        }
        let short = resolved.short_name();
        unique_match(
            self.port_defs.values().filter(|def| {
                def.name == short || def.id.as_str().ends_with(&format!("::{short}"))
            }),
        )
    }

    /// Collects effective parts (inherited from base `specializes` + local overrides/redefinitions).
    pub fn effective_parts_for_def(&self, def_id: &ElementId) -> Vec<PartUsage> {
        let mut visited = BTreeSet::new();
        collect_parts_recursive(self, def_id, &mut visited)
    }

    /// Collects effective attributes (inherited + locally defined/redefined).
    pub fn effective_attributes_for_def(&self, def_id: &ElementId) -> Vec<AttributeUsage> {
        let mut visited = BTreeSet::new();
        collect_attributes_recursive(self, def_id, &mut visited)
    }

    /// Collects effective ports (inherited + locally defined/redefined) with direction resolved.
    pub fn effective_ports_for_def(&self, def_id: &ElementId) -> Vec<PortUsage> {
        let mut visited = BTreeSet::new();
        collect_ports_recursive(self, def_id, &mut visited)
    }

    /// Checks `PortDef` type and effective conjugated direction compatibility between two ports.
    pub fn check_port_compatibility(&self, src: &PortUsage, dst: &PortUsage) -> PortCompatibility {
        let src_type = src.port_def.as_ref().map(|id| id.short_name());
        let dst_type = dst.port_def.as_ref().map(|id| id.short_name());

        let resolve_dir = |p: &PortUsage| -> PortDirection {
            if let Some(explicit) = p.explicit_direction {
                explicit
            } else if p.direction != PortDirection::InOut {
                p.direction
            } else {
                p.port_def
                    .as_ref()
                    .and_then(|id| self.resolve_port_def(id))
                    .map(|pd| pd.direction.effective_direction(p.is_conjugated))
                    .unwrap_or_else(|| p.direction.effective_direction(p.is_conjugated))
            }
        };

        let src_dir = resolve_dir(src);
        let dst_dir = resolve_dir(dst);

        check_port_direction_and_type(src_type, src_dir, dst_type, dst_dir)
    }
}

impl DefinitionResolver for DefinitionGraph {
    fn resolve_part_def(&self, target: &ElementId) -> Option<&PartDef> {
        DefinitionGraph::resolve_part_def(self, target)
    }

    fn resolve_port_def(&self, target: &ElementId) -> Option<&PortDef> {
        DefinitionGraph::resolve_port_def(self, target)
    }
}

pub(crate) fn collect_parts_recursive<R: DefinitionResolver + ?Sized>(
    resolver: &R,
    def_id: &ElementId,
    visited: &mut BTreeSet<ElementId>,
) -> Vec<PartUsage> {
    let Some(def) = resolver.resolve_part_def(def_id) else {
        return Vec::new();
    };
    if !visited.insert(def.id.clone()) {
        return Vec::new();
    }

    let mut by_name: BTreeMap<String, PartUsage> = BTreeMap::new();
    for base in &def.specializes {
        for inherited in collect_parts_recursive(resolver, base, visited) {
            let mut marked = inherited;
            if matches!(marked.origin, FeatureOrigin::Owned) {
                marked.origin = FeatureOrigin::Inherited(def.id.clone());
            }
            by_name.insert(marked.name.clone(), marked);
        }
    }

    for local in &def.parts {
        let mut item = local.clone();
        if matches!(item.origin, FeatureOrigin::Redefined(_)) {
            if let Some(prev) = by_name.get(&item.name) {
                if item.type_def.is_none() {
                    item.type_def = prev.type_def.clone();
                }
                if item.nested_parts.is_empty() {
                    item.nested_parts = prev.nested_parts.clone();
                }
            }
        }
        by_name.insert(item.name.clone(), item);
    }

    let mut result: Vec<PartUsage> = by_name.into_values().collect();
    result.sort_by(|a, b| a.span.cmp(&b.span).then_with(|| a.name.cmp(&b.name)));
    result
}

pub(crate) fn collect_attributes_recursive<R: DefinitionResolver + ?Sized>(
    resolver: &R,
    def_id: &ElementId,
    visited: &mut BTreeSet<ElementId>,
) -> Vec<AttributeUsage> {
    let Some(def) = resolver.resolve_part_def(def_id) else {
        return Vec::new();
    };
    if !visited.insert(def.id.clone()) {
        return Vec::new();
    }

    let mut by_name: BTreeMap<String, AttributeUsage> = BTreeMap::new();
    for base in &def.specializes {
        for mut inherited in collect_attributes_recursive(resolver, base, visited) {
            if matches!(inherited.origin, FeatureOrigin::Owned) {
                inherited.origin = FeatureOrigin::Inherited(def.id.clone());
            }
            by_name.insert(inherited.name.clone(), inherited);
        }
    }
    for local in &def.attribute_usages {
        let mut item = local.clone();
        if matches!(item.origin, FeatureOrigin::Redefined(_)) {
            if let Some(prev) = by_name.get(&item.name) {
                if item.type_name.is_none() {
                    item.type_name = prev.type_name.clone();
                }
                if item.value_expr.is_none() {
                    item.value_expr = prev.value_expr.clone();
                }
            }
        }
        by_name.insert(item.name.clone(), item);
    }
    let mut result: Vec<AttributeUsage> = by_name.into_values().collect();
    result.sort_by(|a, b| a.span.cmp(&b.span).then_with(|| a.name.cmp(&b.name)));
    result
}

pub(crate) fn collect_ports_recursive<R: DefinitionResolver + ?Sized>(
    resolver: &R,
    def_id: &ElementId,
    visited: &mut BTreeSet<ElementId>,
) -> Vec<PortUsage> {
    let Some(def) = resolver.resolve_part_def(def_id) else {
        return Vec::new();
    };
    if !visited.insert(def.id.clone()) {
        return Vec::new();
    }

    let mut by_name: BTreeMap<String, PortUsage> = BTreeMap::new();
    for base in &def.specializes {
        for mut inherited in collect_ports_recursive(resolver, base, visited) {
            if matches!(inherited.origin, FeatureOrigin::Owned) {
                inherited.origin = FeatureOrigin::Inherited(def.id.clone());
            }
            by_name.insert(inherited.name.clone(), inherited);
        }
    }
    for local in &def.ports {
        let mut resolved = local.clone();
        if resolved.explicit_direction.is_none() && resolved.direction == PortDirection::InOut {
            if let Some(ref pd_id) = resolved.port_def {
                if let Some(pd) = resolver.resolve_port_def(pd_id) {
                    resolved.direction = pd.direction.effective_direction(resolved.is_conjugated);
                }
            }
        }
        by_name.insert(resolved.name.clone(), resolved);
    }
    let mut result: Vec<PortUsage> = by_name.into_values().collect();
    result.sort_by(|a, b| a.span.cmp(&b.span).then_with(|| a.name.cmp(&b.name)));
    result
}

/// Result of checking whether two SysML v2 ports can be wired together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortCompatibility {
    Compatible,
    DirectionMismatch {
        source_dir: PortDirection,
        target_dir: PortDirection,
    },
    TypeMismatch {
        source_type: String,
        target_type: String,
    },
}

/// Shared compatibility rule for both AST `PortUsage`s and canvas `PositionedPort`s.
pub fn check_port_direction_and_type(
    src_type: Option<&str>,
    src_eff_dir: PortDirection,
    dst_type: Option<&str>,
    dst_eff_dir: PortDirection,
) -> PortCompatibility {
    if let (Some(st), Some(dt)) = (src_type, dst_type) {
        let s_clean = st.trim_start_matches('~');
        let d_clean = dt.trim_start_matches('~');
        if s_clean != d_clean {
            return PortCompatibility::TypeMismatch {
                source_type: s_clean.to_string(),
                target_type: d_clean.to_string(),
            };
        }
    }

    let dir_ok = matches!(
        (src_eff_dir, dst_eff_dir),
        (PortDirection::Out, PortDirection::In)
            | (PortDirection::In, PortDirection::Out)
            | (PortDirection::InOut, _)
            | (_, PortDirection::InOut)
    );
    if dir_ok {
        PortCompatibility::Compatible
    } else {
        PortCompatibility::DirectionMismatch {
            source_dir: src_eff_dir,
            target_dir: dst_eff_dir,
        }
    }
}
