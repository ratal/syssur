mod action_flow;
pub mod metaclass_spec;
pub mod notation;
mod requirements;
mod sequence;
pub mod sizing;
mod state_machine;
pub mod structural;
mod use_case;

pub use notation::{
    build_graphical_scene, production_for_metaclass, standard_view_allows_metaclass,
    standard_view_allows_relationship, GraphicalCompartment, GraphicalEdge, GraphicalLabel,
    GraphicalLabelRole, GraphicalLine, GraphicalNode, GraphicalScene,
};
pub use structural::split_port_ref;
pub use use_case::build_use_case_layout_input;

use std::collections::BTreeMap;
use syssur_layout::{LayoutDirection, LayoutInput};
use syssur_model::{
    ActionNode, DefinitionGraph, ElementId, FeatureOrigin, MetadataAnnotation, PartUsage,
    PortUsage, SysmlElement, ViewFilter, ViewKind,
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
    pub icon_uri: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ViewScope {
    SysmlView(ElementId),
    AdHocRoot(ElementId),
    Workspace,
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
        ViewScope::AdHocRoot(_) | ViewScope::Workspace => None,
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
    metaclass_spec::metaclass_for_generic(elem.kind, elem.is_def)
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
            let raw_level = ann
                .properties
                .get("totalRisk")
                .or_else(|| ann.properties.get("technicalRisk"))
                .or_else(|| ann.properties.get("scheduleRisk"))
                .or_else(|| ann.properties.get("costRisk"))
                .map(|s| s.trim().trim_matches('"').to_ascii_lowercase())
                .unwrap_or_default();
            if raw_level.is_empty() {
                ("@Risk".to_string(), [240, 185, 85])
            } else if raw_level.contains("high") {
                ("RISK:HIGH".to_string(), [220, 38, 38])
            } else if raw_level.contains("medium") || raw_level.contains("med") {
                ("RISK:MED".to_string(), [217, 119, 6])
            } else if raw_level.contains("low") {
                ("RISK:LOW".to_string(), [22, 163, 74])
            } else if let Ok(v) = raw_level.parse::<f64>() {
                if v >= 0.7 {
                    ("RISK:HIGH".to_string(), [220, 38, 38])
                } else if v >= 0.4 {
                    ("RISK:MED".to_string(), [217, 119, 6])
                } else {
                    ("RISK:LOW".to_string(), [22, 163, 74])
                }
            } else {
                ("@Risk".to_string(), [240, 185, 85])
            }
        } else if lower == "statusinfo" {
            let st = ann
                .properties
                .get("status")
                .map(|s| s.rsplit("::").next().unwrap_or(s).to_string())
                .unwrap_or_else(|| "Info".to_string());
            (format!("Status:{st}"), [135, 190, 240])
        } else if lower == "mop" || lower == "measureofperformance" {
            ("MOP".to_string(), [13, 148, 136])
        } else if lower == "moe" || lower == "measureofeffectiveness" {
            ("MOE".to_string(), [37, 99, 235])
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

    for (key, m) in &mut meta {
        if m.icon_uri.is_none() {
            m.icon_uri = icon_data_uri_for_element(graph, &ElementId::new(key));
        }
    }

    if view_kind != ViewKind::General {
        input
            .edges
            .retain(|edge| standard_view_allows_relationship(view_kind, edge.kind));
    }

    (input, meta)
}

/// Extracts a renderable `data:` or URI string from OMG `ImageMetadata::Icon` annotations.
pub fn icon_data_uri_for_element(graph: &DefinitionGraph, id: &ElementId) -> Option<String> {
    for ann in annotations_for_element(graph, id) {
        let short = ann.metaclass.rsplit("::").next().unwrap_or(&ann.metaclass);
        if !short.eq_ignore_ascii_case("icon") {
            continue;
        }
        let clean = |k: &str| {
            ann.properties
                .get(k)
                .map(|s| s.trim().trim_matches('"').to_string())
                .filter(|s| !s.is_empty())
        };
        if let Some(loc) = clean("smallImage.location")
            .or_else(|| clean("fullImage.location"))
            .or_else(|| clean("location"))
        {
            return Some(loc);
        }
        if let Some(content) = clean("smallImage.content")
            .or_else(|| clean("fullImage.content"))
            .or_else(|| clean("content"))
        {
            let mime = clean("smallImage.type")
                .or_else(|| clean("fullImage.type"))
                .or_else(|| clean("type"))
                .unwrap_or_else(|| "image/png".to_string());
            let encoding = clean("smallImage.encoding")
                .or_else(|| clean("fullImage.encoding"))
                .or_else(|| clean("encoding"))
                .unwrap_or_else(|| "base64".to_string());
            if encoding.eq_ignore_ascii_case("base64") {
                return Some(format!("data:{mime};base64,{content}"));
            }
            return Some(format!("data:{mime},{content}"));
        }
    }
    None
}

/// Formats a node display title for SVG rendering (uses `:>>` when self-redefining).
pub(crate) fn format_node_title(
    node: &syssur_layout::PositionedNode,
    meta: Option<&NodeMeta>,
) -> String {
    let base = match (
        meta.and_then(|m| m.type_name.as_deref()),
        meta.and_then(|m| m.specializes.as_deref()),
    ) {
        (Some(tn), _) => format!("{} : {tn}", node.label),
        (None, Some(sp)) if sp == node.label => format!(":>> {}", node.label),
        (None, Some(sp)) => format!("{} :> {sp}", node.label),
        (None, None) => node.label.clone(),
    };
    match meta.and_then(|m| m.multiplicity) {
        Some(mult) => format!("{base} [{mult}]"),
        None => base,
    }
}

/// Formats a node display title with optional multiplicity suffix for text exporters (Mermaid/PlantUML).
pub(crate) fn format_node_title_with_mult(
    node: &syssur_layout::PositionedNode,
    meta: Option<&NodeMeta>,
) -> String {
    let mut title = match (
        meta.and_then(|m| m.type_name.as_deref()),
        meta.and_then(|m| m.specializes.as_deref()),
    ) {
        (Some(tn), _) => format!("{} : {tn}", node.label),
        (None, Some(sp)) => format!("{} :> {sp}", node.label),
        (None, None) => node.label.clone(),
    };
    if let Some(mult) = meta.and_then(|m| m.multiplicity) {
        title.push_str(&format!(" [{mult}]"));
    }
    title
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

    #[test]
    fn badges_for_omg_domain_metadata_mop_moe_risk_and_icon() {
        let mut graph = DefinitionGraph::default();
        let el = ElementId::new("Domain::thruster");

        let mk_ann = |metaclass: &str, pairs: &[(&str, &str)]| {
            let mut properties = BTreeMap::new();
            for (k, v) in pairs {
                properties.insert((*k).to_string(), (*v).to_string());
            }
            MetadataAnnotation {
                metaclass: metaclass.to_string(),
                target: el.clone(),
                is_prefix: false,
                properties,
                span: Span::new("d.sysml", 0, 1),
            }
        };

        graph
            .metadata_annotations
            .push(mk_ann("MeasureOfEffectiveness", &[]));
        graph.metadata_annotations.push(mk_ann("mop", &[]));
        graph
            .metadata_annotations
            .push(mk_ann("Risk", &[("totalRisk", "high")]));
        graph
            .metadata_annotations
            .push(mk_ann("Risk", &[("totalRisk", "0.5")]));
        graph
            .metadata_annotations
            .push(mk_ann("Risk", &[("totalRisk", "low")]));
        graph.metadata_annotations.push(mk_ann(
            "ImageMetadata::Icon",
            &[
                ("smallImage.content", "iVBORw0KGgo="),
                ("smallImage.encoding", "base64"),
                ("smallImage.type", "image/png"),
            ],
        ));

        let badges = badges_for_element(&graph, &el);
        assert!(badges.contains(&("MOE".to_string(), [37, 99, 235])));
        assert!(badges.contains(&("MOP".to_string(), [13, 148, 136])));
        assert!(badges.contains(&("RISK:HIGH".to_string(), [220, 38, 38])));
        assert!(badges.contains(&("RISK:MED".to_string(), [217, 119, 6])));
        assert!(badges.contains(&("RISK:LOW".to_string(), [22, 163, 74])));
        assert_eq!(
            super::icon_data_uri_for_element(&graph, &el).as_deref(),
            Some("data:image/png;base64,iVBORw0KGgo=")
        );
    }
}
