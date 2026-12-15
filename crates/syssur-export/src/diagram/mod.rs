mod action_flow;
mod requirements;
mod sequence;
pub mod sizing;
mod state_machine;
pub mod structural;

pub use structural::split_port_ref;

use std::collections::BTreeMap;
use syssur_layout::{LayoutDirection, LayoutInput};
use syssur_model::{
    ActionNode, DefinitionGraph, ElementId, FeatureOrigin, MetadataAnnotation, PartUsage,
    PortUsage, SysmlElement, SysmlElementKind, ViewFilter, ViewKind,
};

#[derive(Clone, Debug)]
pub struct NodeMeta {
    pub is_def: bool,
    pub type_name: Option<String>,
    pub type_def: Option<ElementId>,
    pub specializes: Option<String>,
    pub multiplicity: Option<u32>,
    pub source_file: String,
    pub origin: FeatureOrigin,
    pub attributes: Vec<String>,
    pub short_id: Option<String>,
    pub doc: Option<String>,
    pub stereotype: String,
    pub badges: Vec<(String, [u8; 3])>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ViewScope {
    SysmlView(ElementId),
    AdHocRoot(ElementId),
}

pub fn view_filter_for_scope(graph: &DefinitionGraph, scope: &ViewScope) -> Option<ViewFilter> {
    fn collect_view_patterns(
        graph: &DefinitionGraph,
        vid: &ElementId,
        out_expose: &mut Vec<String>,
        visited: &mut std::collections::BTreeSet<ElementId>,
    ) {
        if !visited.insert(vid.clone()) {
            return;
        }
        let Some(v) = graph.views.get(vid) else {
            return;
        };
        for pat in &v.expose_patterns {
            let (base, suffix) = if let Some(p) = pat.strip_suffix("::**") {
                (p, "::**")
            } else if let Some(p) = pat.strip_suffix("::*") {
                (p, "::*")
            } else {
                (pat.as_str(), "")
            };
            if !out_expose.contains(pat) {
                out_expose.push(pat.clone());
            }
            let resolved = graph.resolve_alias(&ElementId::new(base));
            if resolved.as_str() != base {
                let aliased = format!("{resolved}{suffix}");
                if !out_expose.contains(&aliased) {
                    out_expose.push(aliased);
                }
            }
        }
        if v.expose_patterns.is_empty() && !v.child_views.is_empty() {
            for cv in &v.child_views {
                collect_view_patterns(graph, cv, out_expose, visited);
            }
        }
    }

    match scope {
        ViewScope::SysmlView(vid) => graph.views.get(vid).map(|v| {
            let mut expose_patterns = Vec::new();
            let mut visited = std::collections::BTreeSet::new();
            collect_view_patterns(graph, vid, &mut expose_patterns, &mut visited);
            ViewFilter {
                expose_patterns,
                element_filters: v.element_filters.clone(),
                filter_exprs: v.filter_exprs.clone(),
                include_relationships: v.include_relationships.clone(),
            }
        }),
        ViewScope::AdHocRoot(_) => None,
    }
}

pub fn annotations_for_element<'a>(
    graph: &'a DefinitionGraph,
    id: &ElementId,
) -> Vec<&'a MetadataAnnotation> {
    let qn = id.as_str();
    let base_qn = qn.split('#').next().unwrap_or(qn);
    graph
        .metadata_annotations
        .iter()
        .filter(|ann| {
            let t = ann.target.as_str();
            ann.target == *id
                || t == base_qn
                || (!t.is_empty() && base_qn.ends_with(&format!("::{t}")))
        })
        .collect()
}

pub fn filter_allows_element(
    graph: &DefinitionGraph,
    filter: &ViewFilter,
    id: &ElementId,
    metaclass: &str,
) -> bool {
    if !filter.allows_metaclass(metaclass) {
        return false;
    }
    if filter.filter_exprs.is_empty() {
        return true;
    }
    let anns = annotations_for_element(graph, id);
    filter.matches_filter_exprs_in_graph(graph, Some(metaclass), &anns)
}

pub fn generic_element_metaclass(elem: &SysmlElement) -> &'static str {
    match (elem.kind, elem.is_def) {
        (SysmlElementKind::Attribute, true) => "AttributeDefinition",
        (SysmlElementKind::Attribute, false) => "AttributeUsage",
        (SysmlElementKind::Enum, true) => "EnumerationDefinition",
        (SysmlElementKind::Enum, false) => "EnumerationUsage",
        (SysmlElementKind::Item, true) => "ItemDefinition",
        (SysmlElementKind::Item, false) => "ItemUsage",
        (SysmlElementKind::Occurrence, true) => "OccurrenceDefinition",
        (SysmlElementKind::Occurrence, false) => "OccurrenceUsage",
        (SysmlElementKind::Connection, true) => "ConnectionDefinition",
        (SysmlElementKind::Connection, false) => "ConnectionUsage",
        (SysmlElementKind::Interface, true) => "InterfaceDefinition",
        (SysmlElementKind::Interface, false) => "InterfaceUsage",
        (SysmlElementKind::Allocation, true) => "AllocationDefinition",
        (SysmlElementKind::Allocation, false) => "AllocationUsage",
        (SysmlElementKind::Flow, true) => "FlowConnectionDefinition",
        (SysmlElementKind::Flow, false) => "FlowConnectionUsage",
        (SysmlElementKind::Constraint, true) => "ConstraintDefinition",
        (SysmlElementKind::Constraint, false) => "ConstraintUsage",
        (SysmlElementKind::Concern, true) => "ConcernDefinition",
        (SysmlElementKind::Concern, false) => "ConcernUsage",
        (SysmlElementKind::Calc, true) => "CalculationDefinition",
        (SysmlElementKind::Calc, false) => "CalculationUsage",
        (SysmlElementKind::Case, true) => "CaseDefinition",
        (SysmlElementKind::Case, false) => "CaseUsage",
        (SysmlElementKind::UseCase, true) => "UseCaseDefinition",
        (SysmlElementKind::UseCase, false) => "UseCaseUsage",
        (SysmlElementKind::AnalysisCase, true) => "AnalysisCaseDefinition",
        (SysmlElementKind::AnalysisCase, false) => "AnalysisCaseUsage",
        (SysmlElementKind::VerificationCase, true) => "VerificationCaseDefinition",
        (SysmlElementKind::VerificationCase, false) => "VerificationCaseUsage",
        (SysmlElementKind::Viewpoint, true) => "ViewpointDefinition",
        (SysmlElementKind::Viewpoint, false) => "ViewpointUsage",
        (SysmlElementKind::Rendering, true) => "RenderingDefinition",
        (SysmlElementKind::Rendering, false) => "RenderingUsage",
        (SysmlElementKind::Metadata, true) => "MetadataDefinition",
        (SysmlElementKind::Metadata, false) => "MetadataUsage",
        _ => "Usage",
    }
}

fn parse_asil_badge(raw: &str) -> Option<(&'static str, &'static str, [u8; 3])> {
    let tail = raw
        .trim()
        .trim_matches('"')
        .rsplit("::")
        .next()
        .unwrap_or(raw)
        .trim()
        .to_ascii_uppercase();
    let compact: String = tail
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '_' && *c != '-')
        .collect();
    Some(match compact.as_str() {
        "ASILD" | "D" => ("ASIL D", "D", [230, 75, 75]),
        "ASILC" | "C" => ("ASIL C", "C", [235, 135, 65]),
        "ASILB" | "B" => ("ASIL B", "B", [235, 185, 65]),
        "ASILA" | "A" => ("ASIL A", "A", [165, 205, 95]),
        "QM" => ("QM", "QM", [135, 165, 195]),
        _ => return None,
    })
}

pub fn badges_for_element(graph: &DefinitionGraph, id: &ElementId) -> Vec<(String, [u8; 3])> {
    let mut out = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    if let Some(impact) = graph.suspect_elements.get(id) {
        let (lbl, col) = match impact {
            syssur_model::SuspectImpact::Direct => ("SUSPECT".to_string(), [235, 130, 45]),
            syssur_model::SuspectImpact::Transitive => ("SUSPECT (T)".to_string(), [230, 185, 65]),
        };
        if seen.insert(lbl.clone()) {
            out.push((lbl, col));
        }
    }
    for ann in annotations_for_element(graph, id) {
        let short = ann.metaclass.rsplit("::").next().unwrap_or(&ann.metaclass);
        let lower = short.to_ascii_lowercase();
        if lower == "suspectbaseline" || lower == "linkreview" {
            continue;
        }
        let (lbl, col) = if lower == "asil" {
            let level = ann
                .properties
                .get("level")
                .and_then(|s| parse_asil_badge(s));
            let decomp = ann
                .properties
                .get("decomposedFrom")
                .and_then(|s| parse_asil_badge(s));
            match (level, decomp) {
                (Some((lvl_lbl, _, rgb)), Some((_, from_letter, _))) => {
                    (format!("{lvl_lbl}({from_letter})"), rgb)
                }
                (Some((lvl_lbl, _, rgb)), None) => (lvl_lbl.to_string(), rgb),
                _ => ("@Asil".to_string(), [235, 185, 65]),
            }
        } else if lower == "asildecomposition" {
            let orig = ann
                .properties
                .get("original")
                .and_then(|s| parse_asil_badge(s));
            let pa = ann
                .properties
                .get("partA")
                .and_then(|s| parse_asil_badge(s));
            let pb = ann
                .properties
                .get("partB")
                .and_then(|s| parse_asil_badge(s));
            match (orig, pa, pb) {
                (Some((_, o_l, rgb)), Some((_, a_l, _)), Some((_, b_l, _))) => {
                    (format!("{o_l}→{a_l}+{b_l}"), rgb)
                }
                _ => ("@AsilDecomp".to_string(), [235, 135, 65]),
            }
        } else if lower == "risk" {
            let level = ann
                .properties
                .get("totalRisk")
                .or_else(|| ann.properties.get("technicalRisk"))
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            let c = if level.contains("high") {
                [240, 105, 105]
            } else if level.contains("medium") {
                [240, 185, 85]
            } else {
                [120, 215, 145]
            };
            ("@Risk".to_string(), c)
        } else if lower == "statusinfo" {
            let st = ann
                .properties
                .get("status")
                .map(|s| s.rsplit("::").next().unwrap_or(s).to_string())
                .unwrap_or_else(|| "Info".to_string());
            (format!("Status:{st}"), [135, 190, 240])
        } else if lower == "mop" {
            ("#mop".to_string(), [125, 220, 195])
        } else if lower == "moe" {
            ("#moe".to_string(), [135, 210, 245])
        } else if lower == "safety" {
            ("@Safety".to_string(), [240, 185, 85])
        } else if lower == "hazardousevent" {
            ("#hazardousEvent".to_string(), [235, 125, 95])
        } else if lower == "malfunction" {
            ("#malfunction".to_string(), [235, 155, 85])
        } else if lower == "safetygoal" {
            ("#safetyGoal".to_string(), [235, 185, 75])
        } else if lower == "fsr" {
            ("#fsr".to_string(), [145, 200, 235])
        } else if lower == "tsr" {
            ("#tsr".to_string(), [145, 215, 175])
        } else if lower == "security" {
            ("@Security".to_string(), [185, 145, 245])
        } else if lower == "icon" {
            ("@Icon".to_string(), [220, 195, 130])
        } else if lower == "rationale" {
            ("@Rationale".to_string(), [185, 215, 145])
        } else if ann.is_prefix {
            (format!("#{short}"), [165, 195, 225])
        } else {
            (format!("@{short}"), [195, 185, 225])
        };
        if seen.insert(lbl.clone()) {
            out.push((lbl, col));
        }
    }
    out
}

pub fn find_part_usage<'a>(
    graph: &'a DefinitionGraph,
    target: &ElementId,
    exact_only: bool,
) -> Option<&'a PartUsage> {
    fn search_usage<'a>(
        u: &'a PartUsage,
        target: &ElementId,
        short: &str,
        exact_only: bool,
    ) -> Option<&'a PartUsage> {
        if &u.id == target || (!exact_only && u.name == short) {
            return Some(u);
        }
        for child in &u.nested_parts {
            if let Some(found) = search_usage(child, target, short, exact_only) {
                return Some(found);
            }
        }
        None
    }

    let short = target.short_name();
    for u in graph.top_level_parts.values() {
        if let Some(found) = search_usage(u, target, short, exact_only) {
            return Some(found);
        }
    }
    for pd in graph.part_defs.values() {
        for u in &pd.parts {
            if let Some(found) = search_usage(u, target, short, exact_only) {
                return Some(found);
            }
        }
    }
    None
}

pub fn find_action_recursive<'a>(
    graph: &'a DefinitionGraph,
    target: &ElementId,
    exact_only: bool,
) -> Option<&'a ActionNode> {
    fn search<'a>(
        node: &'a ActionNode,
        target: &ElementId,
        short: &str,
        exact_only: bool,
    ) -> Option<&'a ActionNode> {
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
        .actions
        .values()
        .find_map(|root| search(root, target, short, exact_only))
}

pub fn owner_short_from_port_id(id: &ElementId) -> Option<String> {
    let (owner_full, _) = id.as_str().rsplit_once("::")?;
    let owner_short = owner_full.rsplit("::").next().unwrap_or(owner_full);
    (!owner_short.is_empty()).then(|| owner_short.to_string())
}

pub fn resolve_port_usage(
    graph: &DefinitionGraph,
    node_key: &str,
    type_def: Option<&ElementId>,
    port_name: &str,
) -> Option<(PortUsage, Option<String>)> {
    let leaf_raw = node_key.rsplit('/').next().unwrap_or(node_key);
    let leaf_base = leaf_raw.split('#').next().unwrap_or(leaf_raw);
    let leaf_id = ElementId::new(leaf_base);

    if let Some(pu) =
        find_part_usage(graph, &leaf_id, true).or_else(|| find_part_usage(graph, &leaf_id, false))
    {
        if let Some(p) = pu.ports.iter().find(|p| p.name == port_name) {
            return Some((p.clone(), owner_short_from_port_id(&p.id)));
        }
        if let Some(ref td) = pu.type_def {
            if let Some(p) = graph
                .effective_ports_for_def(td)
                .into_iter()
                .find(|p| p.name == port_name)
            {
                return Some((p.clone(), owner_short_from_port_id(&p.id)));
            }
        }
    }

    if let Some(td) = type_def {
        if let Some(p) = graph
            .effective_ports_for_def(td)
            .into_iter()
            .find(|p| p.name == port_name)
        {
            return Some((p.clone(), owner_short_from_port_id(&p.id)));
        }
    }

    if let Some(p) = graph
        .effective_ports_for_def(&leaf_id)
        .into_iter()
        .find(|p| p.name == port_name)
    {
        return Some((p.clone(), owner_short_from_port_id(&p.id)));
    }

    if let Some(pd) = graph.resolve_port_def(&leaf_id) {
        if let Some(p) = pd.nested_ports.iter().find(|p| p.name == port_name) {
            return Some((p.clone(), owner_short_from_port_id(&p.id)));
        }
    }

    if let Some(act) = find_action_recursive(graph, &leaf_id, true)
        .or_else(|| find_action_recursive(graph, &leaf_id, false))
    {
        let params = if !act.params.is_empty() {
            Some(&act.params)
        } else {
            act.type_def
                .as_ref()
                .and_then(|td| graph.resolve_action(td))
                .map(|def| &def.params)
        };
        if let Some(p) = params.and_then(|ps| ps.iter().find(|p| p.name == port_name)) {
            return Some((p.clone(), owner_short_from_port_id(&p.id)));
        }
    }

    None
}

pub fn default_direction_for_view(kind: ViewKind) -> LayoutDirection {
    match kind {
        ViewKind::General | ViewKind::ActionFlow | ViewKind::StateTransition => {
            LayoutDirection::TopToBottom
        }
        ViewKind::Interconnection
        | ViewKind::Sequence
        | ViewKind::Geometry
        | ViewKind::Grid
        | ViewKind::Browser => LayoutDirection::LeftToRight,
    }
}

pub fn build_layout_input_for_view(
    graph: &DefinitionGraph,
    scope: &ViewScope,
    view_kind: ViewKind,
    direction: LayoutDirection,
) -> (LayoutInput, BTreeMap<String, NodeMeta>) {
    let filter = view_filter_for_scope(graph, scope);

    let mut input = LayoutInput {
        direction,
        target_aspect_ratio: 0.0,
        nodes: Vec::new(),
        edges: Vec::new(),
    };
    let mut meta = BTreeMap::new();

    match view_kind {
        ViewKind::ActionFlow => {
            action_flow::build_action_flow_layout(
                graph,
                scope,
                filter.as_ref(),
                &mut input,
                &mut meta,
            );
        }
        ViewKind::StateTransition => {
            state_machine::build_state_transition_layout(
                graph,
                scope,
                filter.as_ref(),
                &mut input,
                &mut meta,
            );
        }
        ViewKind::Sequence => {
            sequence::build_sequence_layout(graph, scope, filter.as_ref(), &mut input, &mut meta);
        }
        ViewKind::General
        | ViewKind::Interconnection
        | ViewKind::Geometry
        | ViewKind::Grid
        | ViewKind::Browser => {
            let structural_kind = if view_kind == ViewKind::Interconnection {
                ViewKind::Interconnection
            } else {
                ViewKind::General
            };
            structural::build_structural_layout(
                graph,
                scope,
                structural_kind,
                filter.as_ref(),
                &mut input,
                &mut meta,
            );
        }
    }

    (input, meta)
}

#[cfg(test)]
mod tests {
    use super::badges_for_element;
    use std::collections::BTreeMap;
    use syssur_model::{DefinitionGraph, ElementId, MetadataAnnotation, Span};

    #[test]
    fn badges_for_iso26262_asil_and_decomposition_render_expected_labels_and_colors() {
        let mut graph = DefinitionGraph::default();
        let target = ElementId::new("Aeb::radar");
        let mut asil_props = BTreeMap::new();
        asil_props.insert("level".into(), "ASIL::ASIL_B".into());
        asil_props.insert("decomposedFrom".into(), "ASIL::ASIL_D".into());
        graph.metadata_annotations.push(MetadataAnnotation {
            metaclass: "Asil".into(),
            target: target.clone(),
            is_prefix: false,
            properties: asil_props,
            span: Span::new("test.sysml", 0, 1),
        });

        let mut dec_props = BTreeMap::new();
        dec_props.insert("original".into(), "ASIL::ASIL_D".into());
        dec_props.insert("partA".into(), "ASIL::ASIL_B".into());
        dec_props.insert("partB".into(), "ASIL::ASIL_B".into());
        graph.metadata_annotations.push(MetadataAnnotation {
            metaclass: "AsilDecomposition".into(),
            target: target.clone(),
            is_prefix: false,
            properties: dec_props,
            span: Span::new("test.sysml", 2, 3),
        });

        let badges = badges_for_element(&graph, &target);
        assert_eq!(
            badges,
            vec![
                ("ASIL B(D)".to_string(), [235, 185, 65]),
                ("D→B+B".to_string(), [230, 75, 75]),
            ]
        );
    }

    #[test]
    fn badges_for_suspect_elements_render_expected_labels_and_clear_on_clean() {
        let mut graph = DefinitionGraph::default();
        let direct_el = ElementId::new("Pkg::powertrain");
        let trans_el = ElementId::new("Pkg::verifyTest");
        graph
            .suspect_elements
            .insert(direct_el.clone(), syssur_model::SuspectImpact::Direct);
        graph
            .suspect_elements
            .insert(trans_el.clone(), syssur_model::SuspectImpact::Transitive);
        // Internal @SuspectBaseline / @LinkReview metadata should not render raw @-badges
        graph.metadata_annotations.push(MetadataAnnotation {
            metaclass: "SuspectBaseline".into(),
            target: direct_el.clone(),
            is_prefix: false,
            properties: BTreeMap::new(),
            span: Span::new("test.sysml", 0, 1),
        });

        assert_eq!(
            badges_for_element(&graph, &direct_el),
            vec![("SUSPECT".to_string(), [235, 130, 45])]
        );
        assert_eq!(
            badges_for_element(&graph, &trans_el),
            vec![("SUSPECT (T)".to_string(), [230, 185, 65])]
        );
    }
}
