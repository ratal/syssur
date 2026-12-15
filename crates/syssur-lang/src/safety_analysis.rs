//! Automated ISO 26262 FMEA/FMECA and Fault Tree Analysis (FTA) derivation
//! from SysML v2 instance trees, action graphs, connections, and safety annotations.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use syssur_model::{
    AttributeUsage, DefinitionGraph, ElementId, InstanceNode, PartDef, PortDirection,
};

use crate::safety::{
    asil_from_annotations, clean_value_token, extract_hara_rows, AsilLevel, HaraRow,
};
use crate::safety_smt::extract_asil_decomposition_specs;

pub const DEFAULT_MISSION_HOURS: f64 = 10_000.0;
const MAX_INSTANCE_DEPTH: usize = 6;
const MAX_MCS_ORDER: usize = 4;
const MAX_MCS_COUNT: usize = 256;

/// AIAG-VDA FMEA Action Priority level.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ActionPriority {
    Low,
    Medium,
    High,
}

impl ActionPriority {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
        }
    }
}

/// Computes AIAG-VDA 2019 Action Priority from Severity (1..10), Occurrence (1..10), Detection (1..10).
pub fn compute_action_priority(s: u8, o: u8, d: u8) -> ActionPriority {
    if (s >= 9 && (o >= 4 || d >= 5))
        || ((7..=8).contains(&s) && (o >= 6 || (o >= 4 && d >= 5)))
        || ((5..=6).contains(&s) && o >= 8 && d >= 5)
    {
        ActionPriority::High
    } else if (s >= 9 && o >= 2)
        || ((7..=8).contains(&s) && (o >= 4 || d >= 7))
        || ((4..=6).contains(&s) && (o >= 6 || (o >= 4 && d >= 5)))
        || ((2..=3).contains(&s) && o >= 8)
    {
        ActionPriority::Medium
    } else {
        ActionPriority::Low
    }
}

/// Returns ISO 26262-5 PMHF random hardware failure rate target (FIT) when normatively defined.
pub const fn pmhf_target_fit_for_asil(asil: AsilLevel) -> Option<f64> {
    match asil {
        AsilLevel::D => Some(10.0),
        AsilLevel::C | AsilLevel::B => Some(100.0),
        AsilLevel::A | AsilLevel::Qm => None,
    }
}

/// One row of a derived FMEA / FMECA grid.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FmeaRow {
    pub id: String,
    pub instance_path: String,
    pub element_id: ElementId,
    pub element_name: String,
    pub element_type: Option<String>,
    pub function_or_action: String,
    pub asil: Option<AsilLevel>,
    pub failure_mode: String,
    pub category: Option<String>,
    pub cause: Option<String>,
    pub local_effect: Option<String>,
    pub system_effect: Option<String>,
    pub detection_mechanism: Option<String>,
    pub severity: Option<u8>,
    pub occurrence: Option<u8>,
    pub detection: Option<u8>,
    pub rpn: Option<u16>,
    pub action_priority: Option<ActionPriority>,
    pub fit_rate: Option<f64>,
    pub diagnostic_coverage: Option<f64>,
    pub residual_fit: Option<f64>,
    pub related_hazard: Option<String>,
    pub inferred: bool,
}

/// Complete FMEA / FMECA workspace report.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FmeaReport {
    pub rows: Vec<FmeaRow>,
    pub high_ap_count: usize,
    pub medium_ap_count: usize,
    pub low_ap_count: usize,
    pub max_rpn: Option<u16>,
    pub total_residual_fit: Option<f64>,
}

/// Boolean logic gate kind for FTA (IEC 61025).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FtaGateKind {
    Or,
    And,
}

impl FtaGateKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Or => "OR",
            Self::And => "AND",
        }
    }
}

/// Node discriminator inside a Fault Tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FtaNodeKind {
    TopEvent,
    Gate(FtaGateKind),
    BasicEvent,
}

/// Recursive Fault Tree node.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FtaNode {
    pub id: String,
    pub label: String,
    pub kind: FtaNodeKind,
    pub element_id: Option<ElementId>,
    pub instance_path: Option<String>,
    pub asil: Option<AsilLevel>,
    pub fit_rate: Option<f64>,
    pub diagnostic_coverage: Option<f64>,
    pub residual_fit: Option<f64>,
    pub probability: Option<f64>,
    pub children: Vec<FtaNode>,
    pub note: Option<String>,
}

/// One Minimal Cut Set (MCS) of a Fault Tree.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MinimalCutSet {
    pub events: Vec<String>,
    pub event_ids: Vec<String>,
    pub order: usize,
    pub is_single_point_fault: bool,
    pub probability: Option<f64>,
    pub equivalent_fit: Option<f64>,
}

/// Fault Tree for a single Top Event (`HazardousEvent` or system root).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FtaTree {
    pub top_event_id: ElementId,
    pub top_event_name: String,
    pub target_asil: Option<AsilLevel>,
    pub pmhf_target_fit: Option<f64>,
    pub computed_pmhf_fit: Option<f64>,
    pub pmhf_meets_target: Option<bool>,
    pub mission_hours: f64,
    pub root: FtaNode,
    pub minimal_cut_sets: Vec<MinimalCutSet>,
    pub spf_count: usize,
    pub dpf_count: usize,
}

/// Collection of Fault Trees generated across the workspace.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FtaReport {
    pub trees: Vec<FtaTree>,
    pub mission_hours: f64,
}

#[derive(Clone, Debug)]
struct FailureModeSpec {
    target: ElementId,
    mode: String,
    category: Option<String>,
    cause: Option<String>,
    local_effect: Option<String>,
    system_effect: Option<String>,
    detection: Option<String>,
    severity: Option<u8>,
    occurrence: Option<u8>,
    detection_rating: Option<u8>,
    fit_rate: Option<f64>,
    diagnostic_coverage: Option<f64>,
    residual_fit: Option<f64>,
    related_hazard: Option<String>,
}

#[derive(Clone, Debug)]
struct AssocAction {
    name: String,
    action_id: Option<ElementId>,
    type_def: Option<ElementId>,
}

struct DownstreamMap {
    outgoing: BTreeMap<String, Vec<String>>,
    incoming: BTreeMap<String, Vec<String>>,
}

impl DownstreamMap {
    fn build(graph: &DefinitionGraph) -> Self {
        let mut outgoing: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut incoming: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for conn in &graph.connections {
            let src_name = conn
                .source_path
                .split('.')
                .next()
                .map(str::trim)
                .unwrap_or("")
                .to_ascii_lowercase();
            let dst_name = conn
                .target_path
                .split('.')
                .next()
                .map(str::trim)
                .unwrap_or("")
                .to_ascii_lowercase();
            if src_name.is_empty() || dst_name.is_empty() {
                continue;
            }
            let src_inward = port_is_inward(graph, &conn.owner_scope, &conn.source_path);
            let dst_inward = port_is_inward(graph, &conn.owner_scope, &conn.target_path);
            let (from, to) = if src_inward && !dst_inward {
                (dst_name, src_name)
            } else {
                (src_name, dst_name)
            };
            outgoing.entry(from.clone()).or_default().push(to.clone());
            incoming.entry(to).or_default().push(from);
        }
        Self { outgoing, incoming }
    }

    fn downstream_targets(&self, name: &str) -> Vec<String> {
        let mut seen = BTreeSet::new();
        let mut stack = vec![name.to_ascii_lowercase()];
        let mut out = Vec::new();
        while let Some(cur) = stack.pop() {
            if let Some(nexts) = self.outgoing.get(&cur) {
                for n in nexts {
                    if seen.insert(n.clone()) {
                        out.push(n.clone());
                        stack.push(n.clone());
                    }
                }
            }
        }
        out
    }

    fn is_connected(&self, name: &str) -> bool {
        let key = name.to_ascii_lowercase();
        self.outgoing.contains_key(&key) || self.incoming.contains_key(&key)
    }
}

fn port_is_inward(graph: &DefinitionGraph, owner: &ElementId, path: &str) -> bool {
    let mut segs = path.split('.').map(str::trim).filter(|s| !s.is_empty());
    let Some(part_seg) = segs.next() else {
        return false;
    };
    let Some(port_seg) = segs.next_back() else {
        return false;
    };
    let owner_def = graph.resolve_part_def(owner);
    let usage = owner_def
        .and_then(|d| {
            d.parts
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(part_seg))
        })
        .or_else(|| {
            graph
                .top_level_parts
                .values()
                .find(|p| p.name.eq_ignore_ascii_case(part_seg))
        });
    let Some(u) = usage else {
        return false;
    };
    if let Some(p) = u
        .ports
        .iter()
        .find(|p| p.name.eq_ignore_ascii_case(port_seg))
    {
        return p.is_conjugated || p.direction == PortDirection::In;
    }
    if let Some(td) = &u.type_def {
        if let Some(pdef) = graph.resolve_part_def(td) {
            if let Some(p) = pdef
                .ports
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(port_seg))
            {
                return p.is_conjugated || p.direction == PortDirection::In;
            }
        }
    }
    false
}

/// Derives an FMEA / FMECA report from the expanded SysML v2 instance tree, actions, and `@FailureMode` metadata.
pub fn generate_fmea(graph: &DefinitionGraph) -> FmeaReport {
    let fm_specs = collect_failure_modes(graph);
    let hara_rows = extract_hara_rows(graph);
    let root_nodes = expand_workspace_roots(graph);
    let conn_map = DownstreamMap::build(graph);

    struct FmeaWalkCtx<'a> {
        graph: &'a DefinitionGraph,
        fm_specs: &'a [FailureModeSpec],
        hara_rows: &'a [HaraRow],
        conn_map: &'a DownstreamMap,
        visited_actions: BTreeSet<ElementId>,
        rows: Vec<FmeaRow>,
    }

    fn walk_inst(ctx: &mut FmeaWalkCtx<'_>, inst: &InstanceNode) {
        let inst_elem_id = inst
            .path
            .0
            .last()
            .cloned()
            .unwrap_or_else(|| ElementId::new(&inst.label));
        let resolved_def = inst
            .type_def
            .as_ref()
            .and_then(|td| ctx.graph.resolve_part_def(td));
        let def_id = resolved_def.map(|d| &d.id).or(inst.type_def.as_ref());
        let inst_path = inst.path.to_string();
        let inst_type = resolved_def
            .map(|d| d.name.clone())
            .or_else(|| inst.type_def.as_ref().map(|t| t.short_name().to_string()));
        let inst_asil = resolve_element_asil(ctx.graph, &inst_elem_id, def_id, &inst.attributes);

        let assoc_actions = collect_actions_for_instance(ctx.graph, &inst_elem_id, resolved_def);
        let direct_specs = matching_failure_modes(ctx.fm_specs, &inst_elem_id, def_id);

        for act in &assoc_actions {
            if let Some(ref aid) = act.action_id {
                ctx.visited_actions.insert(aid.clone());
            }
            let mut act_specs = Vec::new();
            if let Some(ref aid) = act.action_id {
                act_specs.extend(matching_failure_modes(
                    ctx.fm_specs,
                    aid,
                    act.type_def.as_ref(),
                ));
            } else if let Some(ref td) = act.type_def {
                act_specs.extend(matching_failure_modes(ctx.fm_specs, td, None));
            }
            let target_elem = act
                .action_id
                .clone()
                .unwrap_or_else(|| inst_elem_id.clone());
            let act_asil = act
                .action_id
                .as_ref()
                .and_then(|id| asil_from_annotations(ctx.graph, id))
                .or_else(|| {
                    act.type_def
                        .as_ref()
                        .and_then(|td| asil_from_annotations(ctx.graph, td))
                })
                .or(inst_asil);

            let should_infer = inst.children.is_empty()
                && direct_specs.is_empty()
                && is_safety_relevant(act_asil, ctx.conn_map, &inst_elem_id);
            if !act_specs.is_empty() || should_infer {
                let entry_meta = FmeaEntryMeta {
                    instance_path: format!("{inst_path}::{}", act.name),
                    element_id: target_elem,
                    element_name: inst.label.clone(),
                    element_type: inst_type.clone(),
                    function_or_action: format!("Action: {}", act.name),
                    asil: act_asil,
                };
                push_rows_for_entry(
                    &mut ctx.rows,
                    &entry_meta,
                    &act_specs,
                    ctx.hara_rows,
                    ctx.conn_map,
                );
            }
        }

        let should_emit_part = !direct_specs.is_empty()
            || (assoc_actions.is_empty()
                && inst.children.is_empty()
                && is_safety_relevant(inst_asil, ctx.conn_map, &inst_elem_id));
        if should_emit_part {
            let fn_label = match &inst_type {
                Some(ty) => format!("Component role ({ty})"),
                None => format!("Component {}", inst.label),
            };
            let entry_meta = FmeaEntryMeta {
                instance_path: inst_path,
                element_id: inst_elem_id,
                element_name: inst.label.clone(),
                element_type: inst_type,
                function_or_action: fn_label,
                asil: inst_asil,
            };
            push_rows_for_entry(
                &mut ctx.rows,
                &entry_meta,
                &direct_specs,
                ctx.hara_rows,
                ctx.conn_map,
            );
        }

        for child in &inst.children {
            walk_inst(ctx, child);
        }
    }

    let mut ctx = FmeaWalkCtx {
        graph,
        fm_specs: &fm_specs,
        hara_rows: &hara_rows,
        conn_map: &conn_map,
        visited_actions: BTreeSet::new(),
        rows: Vec::new(),
    };

    for root in &root_nodes {
        walk_inst(&mut ctx, root);
    }

    // Standalone safety actions with explicit @FailureMode or non-QM @Asil.
    let mut action_ids: Vec<ElementId> = graph.actions.keys().cloned().collect();
    action_ids.sort();
    for aid in action_ids {
        if ctx.visited_actions.contains(&aid) {
            continue;
        }
        let Some(act) = graph.actions.get(&aid) else {
            continue;
        };
        if act.is_def {
            continue;
        }
        let specs = matching_failure_modes(&fm_specs, &aid, act.type_def.as_ref());
        let act_asil = asil_from_annotations(graph, &aid).or_else(|| {
            act.type_def
                .as_ref()
                .and_then(|td| asil_from_annotations(graph, td))
        });
        if specs.is_empty() && act_asil.is_none_or(|a| a == AsilLevel::Qm) {
            continue;
        }
        let entry_meta = FmeaEntryMeta {
            instance_path: aid.as_str().to_string(),
            element_id: aid.clone(),
            element_name: act.name.clone(),
            element_type: act.type_def.as_ref().map(|t| t.short_name().to_string()),
            function_or_action: format!("Action: {}", act.name),
            asil: act_asil,
        };
        push_rows_for_entry(&mut ctx.rows, &entry_meta, &specs, &hara_rows, &conn_map);
    }

    summarize_fmea_rows(ctx.rows)
}

struct FmeaEntryMeta {
    instance_path: String,
    element_id: ElementId,
    element_name: String,
    element_type: Option<String>,
    function_or_action: String,
    asil: Option<AsilLevel>,
}

fn is_safety_relevant(
    asil: Option<AsilLevel>,
    conn_map: &DownstreamMap,
    elem_id: &ElementId,
) -> bool {
    asil.is_some_and(|a| a != AsilLevel::Qm) || conn_map.is_connected(elem_id.short_name())
}

fn push_rows_for_entry(
    out: &mut Vec<FmeaRow>,
    meta: &FmeaEntryMeta,
    specs: &[FailureModeSpec],
    hara_rows: &[HaraRow],
    conn_map: &DownstreamMap,
) {
    let inferred_local = {
        let down = conn_map.downstream_targets(&meta.element_name);
        if down.is_empty() {
            None
        } else {
            Some(format!("Corrupted output to {}", down.join(" -> ")))
        }
    };
    let matching_hara = hara_rows
        .iter()
        .find(|h| {
            h.safety_goal_name.is_some() && meta.asil.is_some_and(|a| h.effective_asil() == Some(a))
        })
        .or_else(|| hara_rows.first());

    if specs.is_empty() {
        let seq = out.len() + 1;
        let system_effect = matching_hara.map(|h| {
            let sg = h.safety_goal_name.as_deref().unwrap_or(&h.event_name);
            format!("Potential violation of {sg} ({})", h.event_name)
        });
        let related_hazard = matching_hara.map(|h| {
            h.event_short_id
                .clone()
                .unwrap_or_else(|| h.event_name.clone())
        });
        out.push(FmeaRow {
            id: format!("FMEA-{seq:03}"),
            instance_path: meta.instance_path.clone(),
            element_id: meta.element_id.clone(),
            element_name: meta.element_name.clone(),
            element_type: meta.element_type.clone(),
            function_or_action: meta.function_or_action.clone(),
            asil: meta.asil,
            failure_mode: "Loss of intended function".to_string(),
            category: Some("LossOfFunction".to_string()),
            cause: Some(format!("Internal fault in {}", meta.element_name)),
            local_effect: inferred_local,
            system_effect,
            detection_mechanism: None,
            severity: None,
            occurrence: None,
            detection: None,
            rpn: None,
            action_priority: None,
            fit_rate: None,
            diagnostic_coverage: None,
            residual_fit: None,
            related_hazard,
            inferred: true,
        });
        return;
    }

    for spec in specs {
        let seq = out.len() + 1;
        let rpn = match (spec.severity, spec.occurrence, spec.detection_rating) {
            (Some(s), Some(o), Some(d)) => Some(u16::from(s) * u16::from(o) * u16::from(d)),
            _ => None,
        };
        let action_priority = match (spec.severity, spec.occurrence, spec.detection_rating) {
            (Some(s), Some(o), Some(d)) => Some(compute_action_priority(s, o, d)),
            _ => None,
        };
        let system_effect = spec.system_effect.clone().or_else(|| {
            spec.related_hazard.as_ref().and_then(|rh| {
                hara_rows
                    .iter()
                    .find(|h| {
                        h.event_name.eq_ignore_ascii_case(rh)
                            || h.event_short_id
                                .as_deref()
                                .is_some_and(|s| s.eq_ignore_ascii_case(rh))
                    })
                    .map(|h| format!("Hazard {}: {}", rh, h.event_name))
            })
        });
        out.push(FmeaRow {
            id: format!("FMEA-{seq:03}"),
            instance_path: meta.instance_path.clone(),
            element_id: meta.element_id.clone(),
            element_name: meta.element_name.clone(),
            element_type: meta.element_type.clone(),
            function_or_action: meta.function_or_action.clone(),
            asil: meta.asil,
            failure_mode: spec.mode.clone(),
            category: spec.category.clone(),
            cause: spec.cause.clone(),
            local_effect: spec.local_effect.clone().or_else(|| inferred_local.clone()),
            system_effect,
            detection_mechanism: spec.detection.clone(),
            severity: spec.severity,
            occurrence: spec.occurrence,
            detection: spec.detection_rating,
            rpn,
            action_priority,
            fit_rate: spec.fit_rate,
            diagnostic_coverage: spec.diagnostic_coverage,
            residual_fit: spec.residual_fit,
            related_hazard: spec.related_hazard.clone(),
            inferred: false,
        });
    }
}

fn summarize_fmea_rows(rows: Vec<FmeaRow>) -> FmeaReport {
    let mut high_ap_count = 0usize;
    let mut medium_ap_count = 0usize;
    let mut low_ap_count = 0usize;
    let mut max_rpn: Option<u16> = None;
    let mut fit_sum = 0.0f64;
    let mut has_fit = false;

    for r in &rows {
        match r.action_priority {
            Some(ActionPriority::High) => high_ap_count += 1,
            Some(ActionPriority::Medium) => medium_ap_count += 1,
            Some(ActionPriority::Low) => low_ap_count += 1,
            None => {}
        }
        if let Some(rpn) = r.rpn {
            max_rpn = Some(max_rpn.map_or(rpn, |m| m.max(rpn)));
        }
        if let Some(rf) = r.residual_fit {
            fit_sum += rf;
            has_fit = true;
        }
    }

    FmeaReport {
        rows,
        high_ap_count,
        medium_ap_count,
        low_ap_count,
        max_rpn,
        total_residual_fit: has_fit.then_some(fit_sum),
    }
}

/// Derives Fault Trees (FTA), Minimal Cut Sets (MCS), and ISO 26262-5 PMHF metrics.
pub fn generate_fta(graph: &DefinitionGraph, mission_hours: f64) -> FtaReport {
    let mission_hours = if mission_hours > 0.0 {
        mission_hours
    } else {
        DEFAULT_MISSION_HOURS
    };
    let fm_specs = collect_failure_modes(graph);
    let gate_overrides = collect_gate_overrides(graph);
    let hara_rows = extract_hara_rows(graph);
    let root_nodes = expand_workspace_roots(graph);
    let decomp_specs = extract_asil_decomposition_specs(graph);

    // Build independent redundant branch groups from `@AsilDecomposition` and requirement decompositions.
    let mut redundant_groups: Vec<Vec<String>> = Vec::new();
    for spec in &decomp_specs {
        if !spec.declared_independent {
            continue;
        }
        let mut group = Vec::new();
        for b in &spec.branches {
            if let Some(ref raw) = b.allocated_element {
                for tok in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    let short = tok.rsplit("::").next().unwrap_or(tok).to_ascii_lowercase();
                    if !group.contains(&short) {
                        group.push(short);
                    }
                }
            }
        }
        if group.len() >= 2 && !redundant_groups.contains(&group) {
            redundant_groups.push(group);
        }
    }

    let mut top_candidates: Vec<(ElementId, String, Option<AsilLevel>, Option<String>)> =
        Vec::new();
    let non_qm: Vec<&HaraRow> = hara_rows
        .iter()
        .filter(|h| h.effective_asil().is_some_and(|a| a != AsilLevel::Qm))
        .collect();
    let selected_hara: Vec<&HaraRow> = if non_qm.is_empty() {
        hara_rows.iter().collect()
    } else {
        non_qm
    };

    for h in selected_hara {
        let lbl = match &h.event_short_id {
            Some(sid) => format!("[{sid}] {}", h.event_name),
            None => h.event_name.clone(),
        };
        top_candidates.push((
            h.event_id.clone(),
            lbl,
            h.effective_asil(),
            h.event_short_id.clone(),
        ));
    }

    if top_candidates.is_empty() {
        for r in &root_nodes {
            let root_id = r
                .path
                .0
                .last()
                .cloned()
                .unwrap_or_else(|| ElementId::new(&r.label));
            let resolved_def = r
                .type_def
                .as_ref()
                .and_then(|td| graph.resolve_part_def(td));
            let def_id = resolved_def.map(|d| &d.id).or(r.type_def.as_ref());
            let asil = resolve_element_asil(graph, &root_id, def_id, &r.attributes);
            top_candidates.push((root_id, format!("Top Failure: {}", r.label), asil, None));
        }
    }

    let mut trees = Vec::new();

    for (tree_idx, (top_id, top_name, target_asil, short_id)) in
        top_candidates.into_iter().enumerate()
    {
        let mut ctx = FtaBuildCtx {
            graph,
            fm_specs: &fm_specs,
            gate_overrides: &gate_overrides,
            redundant_groups: &redundant_groups,
            hazard_name: &top_name,
            hazard_short: short_id.as_deref(),
            seq_gen: tree_idx * 100,
        };

        let mut children = Vec::new();
        for root in &root_nodes {
            build_instance_fta_children(&mut ctx, root, &mut children);
        }

        // Fallback if there are no instances/parts, only safety actions.
        if children.is_empty() {
            let mut action_ids: Vec<ElementId> = graph.actions.keys().cloned().collect();
            action_ids.sort();
            for aid in action_ids {
                let Some(act) = graph.actions.get(&aid) else {
                    continue;
                };
                if act.is_def {
                    continue;
                }
                let specs = matching_failure_modes(&fm_specs, &aid, act.type_def.as_ref());
                let relevant_specs =
                    filter_specs_for_hazard(&specs, &top_name, short_id.as_deref());
                for s in relevant_specs {
                    children.push(basic_event_from_spec(
                        ctx.next_id("BE"),
                        &act.name,
                        None,
                        asil_from_annotations(graph, &aid),
                        &s,
                    ));
                }
            }
        }

        let top_gate = gate_overrides
            .get(&top_id)
            .copied()
            .unwrap_or(FtaGateKind::Or);
        let gate_id = ctx.next_id("GATE");
        let mut root_node = if children.len() == 1
            && matches!(children[0].kind, FtaNodeKind::Gate(_))
            && !gate_overrides.contains_key(&top_id)
        {
            let mut single = children.remove(0);
            single.kind = FtaNodeKind::TopEvent;
            single.id = ctx.next_id("TOP");
            single.label = top_name.clone();
            single.element_id = Some(top_id.clone());
            single.asil = target_asil;
            single
        } else {
            let gate_node = FtaNode {
                id: gate_id,
                label: format!("{} ({})", top_name, top_gate.label()),
                kind: FtaNodeKind::Gate(top_gate),
                element_id: Some(top_id.clone()),
                instance_path: None,
                asil: target_asil,
                fit_rate: None,
                diagnostic_coverage: None,
                residual_fit: None,
                probability: None,
                children,
                note: None,
            };
            FtaNode {
                id: ctx.next_id("TOP"),
                label: top_name.clone(),
                kind: FtaNodeKind::TopEvent,
                element_id: Some(top_id.clone()),
                instance_path: None,
                asil: target_asil,
                fit_rate: None,
                diagnostic_coverage: None,
                residual_fit: None,
                probability: None,
                children: vec![gate_node],
                note: None,
            }
        };
        let computed_pmhf_fit = propagate_fta_metrics(&mut root_node, mission_hours);
        let minimal_cut_sets = compute_minimal_cut_sets(&root_node, mission_hours);
        let spf_count = minimal_cut_sets
            .iter()
            .filter(|m| m.is_single_point_fault)
            .count();
        let dpf_count = minimal_cut_sets.iter().filter(|m| m.order == 2).count();
        let pmhf_target_fit = target_asil.and_then(pmhf_target_fit_for_asil);
        let pmhf_meets_target = match (computed_pmhf_fit, pmhf_target_fit) {
            (Some(c), Some(t)) => Some(c <= t),
            _ => None,
        };

        trees.push(FtaTree {
            top_event_id: top_id,
            top_event_name: top_name,
            target_asil,
            pmhf_target_fit,
            computed_pmhf_fit,
            pmhf_meets_target,
            mission_hours,
            root: root_node,
            minimal_cut_sets,
            spf_count,
            dpf_count,
        });
    }

    FtaReport {
        trees,
        mission_hours,
    }
}

struct FtaBuildCtx<'a> {
    graph: &'a DefinitionGraph,
    fm_specs: &'a [FailureModeSpec],
    gate_overrides: &'a BTreeMap<ElementId, FtaGateKind>,
    redundant_groups: &'a [Vec<String>],
    hazard_name: &'a str,
    hazard_short: Option<&'a str>,
    seq_gen: usize,
}

impl FtaBuildCtx<'_> {
    fn next_id(&mut self, prefix: &str) -> String {
        self.seq_gen += 1;
        format!("{prefix}_{}", self.seq_gen)
    }
}

fn build_instance_fta_children(
    ctx: &mut FtaBuildCtx<'_>,
    inst: &InstanceNode,
    out: &mut Vec<FtaNode>,
) {
    let inst_elem_id = inst
        .path
        .0
        .last()
        .cloned()
        .unwrap_or_else(|| ElementId::new(&inst.label));
    let resolved_def = inst
        .type_def
        .as_ref()
        .and_then(|td| ctx.graph.resolve_part_def(td));
    let def_id = resolved_def.map(|d| &d.id).or(inst.type_def.as_ref());
    let inst_asil = resolve_element_asil(ctx.graph, &inst_elem_id, def_id, &inst.attributes);
    let inst_path = inst.path.to_string();

    if !inst.children.is_empty() {
        let mut child_map: BTreeMap<String, Vec<FtaNode>> = BTreeMap::new();
        let mut child_order: Vec<String> = Vec::new();
        for ch in &inst.children {
            let mut branch_nodes = Vec::new();
            build_instance_fta_children(ctx, ch, &mut branch_nodes);
            if branch_nodes.is_empty() {
                continue;
            }
            let key = ch.label.to_ascii_lowercase();
            let branch_node = if branch_nodes.len() == 1 {
                branch_nodes.remove(0)
            } else {
                let gid = ctx.next_id("GATE");
                let gate_kind = ch
                    .path
                    .0
                    .last()
                    .and_then(|id| ctx.gate_overrides.get(id).copied())
                    .or_else(|| {
                        ch.type_def
                            .as_ref()
                            .and_then(|td| ctx.gate_overrides.get(td).copied())
                    })
                    .unwrap_or(FtaGateKind::Or);
                FtaNode {
                    id: gid,
                    label: format!("{} failure ({})", ch.label, gate_kind.label()),
                    kind: FtaNodeKind::Gate(gate_kind),
                    element_id: ch.path.0.last().cloned(),
                    instance_path: Some(ch.path.to_string()),
                    asil: None,
                    fit_rate: None,
                    diagnostic_coverage: None,
                    residual_fit: None,
                    probability: None,
                    children: branch_nodes,
                    note: None,
                }
            };
            child_order.push(key.clone());
            child_map.entry(key).or_default().push(branch_node);
        }

        let own_leaves = collect_leaf_events_for_instance(
            ctx,
            inst,
            &inst_elem_id,
            resolved_def,
            inst_asil,
            &inst_path,
            false,
        );

        let explicit_gate = ctx
            .gate_overrides
            .get(&inst_elem_id)
            .copied()
            .or_else(|| def_id.and_then(|td| ctx.gate_overrides.get(td).copied()));

        if let Some(forced_gate) = explicit_gate {
            let mut all_children: Vec<FtaNode> = child_order
                .into_iter()
                .filter_map(|k| child_map.remove(&k))
                .flatten()
                .collect();
            all_children.extend(own_leaves);
            if !all_children.is_empty() {
                out.push(FtaNode {
                    id: ctx.next_id("GATE"),
                    label: format!("{} ({})", inst.label, forced_gate.label()),
                    kind: FtaNodeKind::Gate(forced_gate),
                    element_id: Some(inst_elem_id),
                    instance_path: Some(inst_path),
                    asil: inst_asil,
                    fit_rate: None,
                    diagnostic_coverage: None,
                    residual_fit: None,
                    probability: None,
                    children: all_children,
                    note: Some("Explicit @FaultTreeGate".to_string()),
                });
            }
            return;
        }

        let mut emitted_keys: BTreeSet<String> = BTreeSet::new();
        for group in ctx.redundant_groups {
            let matching_keys: Vec<String> = group
                .iter()
                .filter(|g| child_map.contains_key(*g) && !emitted_keys.contains(*g))
                .cloned()
                .collect();
            if matching_keys.len() >= 2 {
                let mut and_children = Vec::new();
                for k in &matching_keys {
                    emitted_keys.insert(k.clone());
                    if let Some(nodes) = child_map.remove(k) {
                        and_children.extend(nodes);
                    }
                }
                let lbl = format!("Dual-Channel Redundancy ({})", matching_keys.join(" + "));
                out.push(FtaNode {
                    id: ctx.next_id("GATE"),
                    label: lbl,
                    kind: FtaNodeKind::Gate(FtaGateKind::And),
                    element_id: Some(inst_elem_id.clone()),
                    instance_path: Some(inst_path.clone()),
                    asil: inst_asil,
                    fit_rate: None,
                    diagnostic_coverage: None,
                    residual_fit: None,
                    probability: None,
                    children: and_children,
                    note: Some("ISO 26262-9 @AsilDecomposition (independent)".to_string()),
                });
            }
        }

        for k in child_order {
            if let Some(nodes) = child_map.remove(&k) {
                out.extend(nodes);
            }
        }
        out.extend(own_leaves);
        return;
    }

    let leaves = collect_leaf_events_for_instance(
        ctx,
        inst,
        &inst_elem_id,
        resolved_def,
        inst_asil,
        &inst_path,
        true,
    );
    if leaves.len() > 1 {
        let gate_kind = ctx
            .gate_overrides
            .get(&inst_elem_id)
            .copied()
            .or_else(|| def_id.and_then(|td| ctx.gate_overrides.get(td).copied()))
            .unwrap_or(FtaGateKind::Or);
        out.push(FtaNode {
            id: ctx.next_id("GATE"),
            label: format!("{} ({})", inst.label, gate_kind.label()),
            kind: FtaNodeKind::Gate(gate_kind),
            element_id: Some(inst_elem_id),
            instance_path: Some(inst_path),
            asil: inst_asil,
            fit_rate: None,
            diagnostic_coverage: None,
            residual_fit: None,
            probability: None,
            children: leaves,
            note: None,
        });
    } else {
        out.extend(leaves);
    }
}

fn collect_leaf_events_for_instance(
    ctx: &mut FtaBuildCtx<'_>,
    inst: &InstanceNode,
    inst_elem_id: &ElementId,
    resolved_def: Option<&PartDef>,
    inst_asil: Option<AsilLevel>,
    inst_path: &str,
    allow_inferred: bool,
) -> Vec<FtaNode> {
    let mut leaves = Vec::new();
    let def_id = resolved_def.map(|d| &d.id).or(inst.type_def.as_ref());

    for act in collect_actions_for_instance(ctx.graph, inst_elem_id, resolved_def) {
        let mut raw_specs = Vec::new();
        if let Some(ref aid) = act.action_id {
            raw_specs.extend(matching_failure_modes(
                ctx.fm_specs,
                aid,
                act.type_def.as_ref(),
            ));
        } else if let Some(ref td) = act.type_def {
            raw_specs.extend(matching_failure_modes(ctx.fm_specs, td, None));
        }
        let filtered = filter_specs_for_hazard(&raw_specs, ctx.hazard_name, ctx.hazard_short);
        let act_asil = act
            .action_id
            .as_ref()
            .and_then(|id| asil_from_annotations(ctx.graph, id))
            .or(inst_asil);
        for spec in filtered {
            let be_id = ctx.next_id("BE");
            leaves.push(basic_event_from_spec(
                be_id,
                &format!("{}.{}", inst.label, act.name),
                Some(format!("{inst_path}::{}", act.name)),
                act_asil,
                &spec,
            ));
        }
    }

    let direct_specs = filter_specs_for_hazard(
        &matching_failure_modes(ctx.fm_specs, inst_elem_id, def_id),
        ctx.hazard_name,
        ctx.hazard_short,
    );
    for spec in direct_specs {
        let be_id = ctx.next_id("BE");
        leaves.push(basic_event_from_spec(
            be_id,
            &inst.label,
            Some(inst_path.to_string()),
            inst_asil,
            &spec,
        ));
    }

    if leaves.is_empty() && allow_inferred && inst_asil.is_some_and(|a| a != AsilLevel::Qm) {
        let be_id = ctx.next_id("BE");
        leaves.push(FtaNode {
            id: be_id,
            label: format!("{} failure", inst.label),
            kind: FtaNodeKind::BasicEvent,
            element_id: Some(inst_elem_id.clone()),
            instance_path: Some(inst_path.to_string()),
            asil: inst_asil,
            fit_rate: None,
            diagnostic_coverage: None,
            residual_fit: None,
            probability: None,
            children: Vec::new(),
            note: Some("Inferred basic event".to_string()),
        });
    }

    leaves
}

fn filter_specs_for_hazard(
    specs: &[FailureModeSpec],
    hazard_name: &str,
    hazard_short: Option<&str>,
) -> Vec<FailureModeSpec> {
    let matches_this_hazard = |rh: &str| {
        let r = rh.trim();
        hazard_name.eq_ignore_ascii_case(r)
            || hazard_name
                .to_ascii_lowercase()
                .contains(&r.to_ascii_lowercase())
            || hazard_short.is_some_and(|s| s.eq_ignore_ascii_case(r))
    };
    specs
        .iter()
        .filter(|s| s.related_hazard.as_deref().is_none_or(matches_this_hazard))
        .cloned()
        .collect()
}

fn basic_event_from_spec(
    id: String,
    owner_label: &str,
    inst_path: Option<String>,
    asil: Option<AsilLevel>,
    spec: &FailureModeSpec,
) -> FtaNode {
    FtaNode {
        id,
        label: format!("{owner_label}: {}", spec.mode),
        kind: FtaNodeKind::BasicEvent,
        element_id: Some(spec.target.clone()),
        instance_path: inst_path,
        asil,
        fit_rate: spec.fit_rate,
        diagnostic_coverage: spec.diagnostic_coverage,
        residual_fit: spec.residual_fit,
        probability: None,
        children: Vec::new(),
        note: spec.detection.clone(),
    }
}

/// Propagates residual FIT rates and mission probabilities bottom-up (`OR` sum / `AND` product).
fn propagate_fta_metrics(node: &mut FtaNode, mission_hours: f64) -> Option<f64> {
    match node.kind {
        FtaNodeKind::BasicEvent => {
            if let Some(rf) = node.residual_fit {
                let lambda_per_h = rf * 1e-9;
                let prob = (1.0 - (-lambda_per_h * mission_hours).exp()).clamp(0.0, 1.0);
                node.probability = Some(prob);
                Some(rf)
            } else {
                None
            }
        }
        FtaNodeKind::Gate(FtaGateKind::Or) | FtaNodeKind::TopEvent => {
            for ch in &mut node.children {
                propagate_fta_metrics(ch, mission_hours);
            }
            let fits: Vec<f64> = node
                .children
                .iter()
                .filter_map(|c| c.residual_fit)
                .collect();
            let probs: Vec<f64> = node.children.iter().filter_map(|c| c.probability).collect();
            if fits.is_empty() && probs.is_empty() {
                return None;
            }
            let sum_fit: f64 = fits.iter().sum();
            let p_or = 1.0 - probs.iter().fold(1.0f64, |acc, p| acc * (1.0 - p));
            node.residual_fit = Some(sum_fit);
            node.probability = Some(p_or.clamp(0.0, 1.0));
            Some(sum_fit)
        }
        FtaNodeKind::Gate(FtaGateKind::And) => {
            for ch in &mut node.children {
                propagate_fta_metrics(ch, mission_hours);
            }
            if node.children.is_empty() || node.children.iter().any(|c| c.probability.is_none()) {
                return None;
            }
            let p_and = node
                .children
                .iter()
                .filter_map(|c| c.probability)
                .fold(1.0f64, |acc, p| acc * p);
            let eq_fit = (p_and / mission_hours.max(1.0)) * 1e9;
            node.probability = Some(p_and.clamp(0.0, 1.0));
            node.residual_fit = Some(eq_fit);
            Some(eq_fit)
        }
    }
}

/// Computes Minimal Cut Sets (MCS) up to `MAX_MCS_ORDER`, classified by SPF (order 1) / DPF (order 2).
fn compute_minimal_cut_sets(root: &FtaNode, mission_hours: f64) -> Vec<MinimalCutSet> {
    struct IndexedEvent {
        id: String,
        label: String,
        prob: Option<f64>,
    }

    fn expand(
        node: &FtaNode,
        events: &mut Vec<IndexedEvent>,
        id_map: &mut BTreeMap<String, usize>,
    ) -> Vec<BTreeSet<usize>> {
        match node.kind {
            FtaNodeKind::BasicEvent => {
                let idx = *id_map.entry(node.id.clone()).or_insert_with(|| {
                    let i = events.len();
                    events.push(IndexedEvent {
                        id: node.id.clone(),
                        label: node.label.clone(),
                        prob: node.probability,
                    });
                    i
                });
                vec![BTreeSet::from([idx])]
            }
            FtaNodeKind::Gate(FtaGateKind::Or) | FtaNodeKind::TopEvent => {
                let mut combined = Vec::new();
                for ch in &node.children {
                    combined.extend(expand(ch, events, id_map));
                }
                minimize_sets(combined)
            }
            FtaNodeKind::Gate(FtaGateKind::And) => {
                if node.children.is_empty() {
                    return Vec::new();
                }
                let mut acc = vec![BTreeSet::new()];
                for ch in &node.children {
                    let rhs = expand(ch, events, id_map);
                    if rhs.is_empty() {
                        return Vec::new();
                    }
                    let mut next = Vec::new();
                    for a in &acc {
                        for b in &rhs {
                            let merged: BTreeSet<usize> = a.union(b).copied().collect();
                            if merged.len() <= MAX_MCS_ORDER {
                                next.push(merged);
                            }
                        }
                    }
                    acc = minimize_sets(next);
                }
                acc
            }
        }
    }

    fn minimize_sets(mut sets: Vec<BTreeSet<usize>>) -> Vec<BTreeSet<usize>> {
        sets.sort_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
        let mut minimal: Vec<BTreeSet<usize>> = Vec::new();
        for s in sets {
            if minimal.len() >= MAX_MCS_COUNT {
                break;
            }
            if !minimal.iter().any(|existing| existing.is_subset(&s)) {
                minimal.push(s);
            }
        }
        minimal
    }

    let mut events = Vec::new();
    let mut id_map = BTreeMap::new();
    let raw_sets = expand(root, &mut events, &mut id_map);

    raw_sets
        .into_iter()
        .map(|s| {
            let order = s.len();
            let ev_labels: Vec<String> = s.iter().map(|i| events[*i].label.clone()).collect();
            let ev_ids: Vec<String> = s.iter().map(|i| events[*i].id.clone()).collect();
            let all_probs = s.iter().all(|i| events[*i].prob.is_some());
            let probability = all_probs.then(|| {
                s.iter()
                    .filter_map(|i| events[*i].prob)
                    .fold(1.0f64, |acc, p| acc * p)
            });
            let equivalent_fit = probability.map(|p| (p / mission_hours.max(1.0)) * 1e9);
            MinimalCutSet {
                events: ev_labels,
                event_ids: ev_ids,
                order,
                is_single_point_fault: order == 1,
                probability,
                equivalent_fit,
            }
        })
        .collect()
}

// --- Workspace Extraction Helpers ---

fn collect_failure_modes(graph: &DefinitionGraph) -> Vec<FailureModeSpec> {
    let mut out = Vec::new();
    for ann in &graph.metadata_annotations {
        let short = ann.metaclass.rsplit("::").next().unwrap_or(&ann.metaclass);
        if !short.eq_ignore_ascii_case("FailureMode") {
            continue;
        }
        let mode = ann
            .properties
            .get("mode")
            .map(|s| clean_value_token(s))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Unspecified failure".to_string());
        let category = ann
            .properties
            .get("category")
            .map(|s| clean_value_token(s))
            .filter(|s| !s.is_empty());
        let cause = ann
            .properties
            .get("cause")
            .map(|s| clean_value_token(s))
            .filter(|s| !s.is_empty());
        let local_effect = ann
            .properties
            .get("localEffect")
            .map(|s| clean_value_token(s))
            .filter(|s| !s.is_empty());
        let system_effect = ann
            .properties
            .get("systemEffect")
            .map(|s| clean_value_token(s))
            .filter(|s| !s.is_empty());
        let detection = ann
            .properties
            .get("detection")
            .map(|s| clean_value_token(s))
            .filter(|s| !s.is_empty());
        let severity = parse_opt_u8(ann.properties.get("severity"));
        let occurrence = parse_opt_u8(
            ann.properties
                .get("occurrenceRating")
                .or_else(|| ann.properties.get("occurrence")),
        );
        let detection_rating = parse_opt_u8(ann.properties.get("detectionRating"));
        let fit_rate = parse_opt_f64(ann.properties.get("fitRate")).map(|f| f.max(0.0));
        let diagnostic_coverage =
            parse_opt_f64(ann.properties.get("diagnosticCoverage")).map(|dc| {
                let norm = if dc > 1.0 { dc / 100.0 } else { dc };
                norm.clamp(0.0, 1.0)
            });
        let residual_fit =
            fit_rate.map(|f| (f * (1.0 - diagnostic_coverage.unwrap_or(0.0))).max(0.0));
        let related_hazard = ann
            .properties
            .get("relatedHazard")
            .map(|s| clean_value_token(s))
            .filter(|s| !s.is_empty());

        out.push(FailureModeSpec {
            target: ann.target.clone(),
            mode,
            category,
            cause,
            local_effect,
            system_effect,
            detection,
            severity,
            occurrence,
            detection_rating,
            fit_rate,
            diagnostic_coverage,
            residual_fit,
            related_hazard,
        });
    }
    out
}

fn collect_gate_overrides(graph: &DefinitionGraph) -> BTreeMap<ElementId, FtaGateKind> {
    let mut map = BTreeMap::new();
    for ann in &graph.metadata_annotations {
        let short = ann.metaclass.rsplit("::").next().unwrap_or(&ann.metaclass);
        if !short.eq_ignore_ascii_case("FaultTreeGate") {
            continue;
        }
        let kind = ann
            .properties
            .get("gate")
            .map(|v| {
                let tail = clean_value_token(v);
                let g = tail.rsplit("::").next().unwrap_or(&tail).trim();
                if g.eq_ignore_ascii_case("AND") {
                    FtaGateKind::And
                } else {
                    FtaGateKind::Or
                }
            })
            .unwrap_or(FtaGateKind::Or);
        map.insert(ann.target.clone(), kind);
    }
    map
}

fn parse_opt_u8(raw: Option<&String>) -> Option<u8> {
    let s = raw?.trim();
    s.parse::<u8>().ok()
}

fn parse_opt_f64(raw: Option<&String>) -> Option<f64> {
    let s = clean_value_token(raw?);
    let num_tok = s.split_whitespace().next()?;
    num_tok.parse::<f64>().ok()
}

fn matching_failure_modes(
    specs: &[FailureModeSpec],
    primary: &ElementId,
    secondary: Option<&ElementId>,
) -> Vec<FailureModeSpec> {
    let mut matched = Vec::new();
    for s in specs {
        let hit_primary = s.target == *primary;
        let hit_secondary = secondary.is_some_and(|sec| s.target == *sec);
        if hit_primary || hit_secondary {
            matched.push(s.clone());
        }
    }
    matched
}

fn expand_workspace_roots(graph: &DefinitionGraph) -> Vec<InstanceNode> {
    let mut roots = Vec::new();
    let mut top_keys: Vec<ElementId> = graph.top_level_parts.keys().cloned().collect();
    top_keys.sort();
    for id in top_keys {
        if let Some(inst) = InstanceNode::expand_from_graph(graph, &id, MAX_INSTANCE_DEPTH) {
            roots.push(inst);
        }
    }
    if roots.is_empty() {
        let mut child_part_defs: BTreeSet<String> = BTreeSet::new();
        for pd in graph.part_defs.values() {
            for p in &pd.parts {
                if let Some(ref td) = p.type_def {
                    child_part_defs.insert(td.short_name().to_string());
                }
            }
        }
        let mut pd_keys: Vec<ElementId> = graph.part_defs.keys().cloned().collect();
        pd_keys.sort();
        for id in pd_keys {
            if let Some(pd) = graph.part_defs.get(&id) {
                if child_part_defs.contains(&pd.name) && pd.parts.is_empty() {
                    continue;
                }
                if let Some(inst) = InstanceNode::expand_from_graph(graph, &id, MAX_INSTANCE_DEPTH)
                {
                    roots.push(inst);
                }
            }
        }
    }
    roots
}

fn resolve_element_asil(
    graph: &DefinitionGraph,
    elem_id: &ElementId,
    def_id: Option<&ElementId>,
    attrs: &[AttributeUsage],
) -> Option<AsilLevel> {
    if let Some(a) = asil_from_annotations(graph, elem_id) {
        return Some(a);
    }
    for attr in attrs {
        let key = attr.name.trim().trim_start_matches(":>>").trim();
        if key.eq_ignore_ascii_case("asil") {
            if let Some(val) = attr.value_expr.as_deref() {
                if let Some(a) = AsilLevel::parse_str(val) {
                    return Some(a);
                }
            }
        }
    }
    def_id.and_then(|td| asil_from_annotations(graph, td))
}

fn collect_actions_for_instance(
    graph: &DefinitionGraph,
    inst_elem_id: &ElementId,
    part_def: Option<&PartDef>,
) -> Vec<AssocAction> {
    let mut out = Vec::new();
    let mut seen_names: BTreeSet<String> = BTreeSet::new();

    let inst_prefix = format!("{}::", inst_elem_id.as_str());
    let def_prefix = part_def.map(|d| format!("{}::", d.id.as_str()));

    let mut action_ids: Vec<ElementId> = graph.actions.keys().cloned().collect();
    action_ids.sort();
    for aid in &action_ids {
        let Some(act) = graph.actions.get(aid) else {
            continue;
        };
        if act.is_def {
            continue;
        }
        let under_inst = aid.as_str().starts_with(&inst_prefix);
        let under_def = def_prefix
            .as_ref()
            .is_some_and(|p| aid.as_str().starts_with(p));
        if under_inst || under_def {
            let td = act
                .type_def
                .as_ref()
                .and_then(|raw| resolve_action_def_id(graph, raw));
            if seen_names.insert(act.name.to_ascii_lowercase()) {
                out.push(AssocAction {
                    name: act.name.clone(),
                    action_id: Some(aid.clone()),
                    type_def: td,
                });
            }
        }
    }

    if let Some(pdef) = part_def {
        for feat in &pdef.owned_features {
            let trimmed = feat.trim();
            if let Some(rest) = trimmed
                .strip_prefix("perform ")
                .or_else(|| trimmed.strip_prefix("action "))
            {
                let (name_part, type_part) = match rest.split_once(':') {
                    Some((lhs, rhs)) => (lhs.trim(), Some(rhs.trim())),
                    None => (rest.trim(), None),
                };
                if name_part.is_empty() || !seen_names.insert(name_part.to_ascii_lowercase()) {
                    continue;
                }
                let td = type_part.and_then(|t| resolve_action_def_id(graph, &ElementId::new(t)));
                let aid = pdef.id.child(name_part);
                let resolved_aid = graph.actions.contains_key(&aid).then_some(aid);
                out.push(AssocAction {
                    name: name_part.to_string(),
                    action_id: resolved_aid,
                    type_def: td,
                });
            }
        }
    }

    out
}

fn resolve_action_def_id(graph: &DefinitionGraph, raw: &ElementId) -> Option<ElementId> {
    if graph.actions.contains_key(raw) {
        return Some(raw.clone());
    }
    let short = raw.short_name();
    graph
        .actions
        .values()
        .find(|a| a.is_def && (a.id.as_str() == raw.as_str() || a.name.eq_ignore_ascii_case(short)))
        .map(|a| a.id.clone())
        .or_else(|| Some(raw.clone()))
}

// --- Formatters & Exporters ---

fn csv_escape(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// Formats an FMECA report as RFC 4180 CSV.
pub fn format_fmea_csv(report: &FmeaReport) -> String {
    let mut out = String::from(
        "ID,InstancePath,Element,Type,FunctionOrAction,ASIL,FailureMode,Category,Cause,LocalEffect,SystemEffect,DetectionMechanism,S,O,D,RPN,AP,FIT,DC_Pct,ResidualFIT,RelatedHazard,Inferred\n",
    );
    for r in &report.rows {
        let dc_pct = r
            .diagnostic_coverage
            .map(|dc| format!("{:.1}", dc * 100.0))
            .unwrap_or_default();
        let cols = [
            r.id.clone(),
            r.instance_path.clone(),
            r.element_name.clone(),
            r.element_type.clone().unwrap_or_default(),
            r.function_or_action.clone(),
            r.asil
                .map_or(String::new(), |a| a.short_label().to_string()),
            r.failure_mode.clone(),
            r.category.clone().unwrap_or_default(),
            r.cause.clone().unwrap_or_default(),
            r.local_effect.clone().unwrap_or_default(),
            r.system_effect.clone().unwrap_or_default(),
            r.detection_mechanism.clone().unwrap_or_default(),
            r.severity.map_or(String::new(), |v| v.to_string()),
            r.occurrence.map_or(String::new(), |v| v.to_string()),
            r.detection.map_or(String::new(), |v| v.to_string()),
            r.rpn.map_or(String::new(), |v| v.to_string()),
            r.action_priority
                .map_or(String::new(), |ap| ap.label().to_string()),
            r.fit_rate.map_or(String::new(), |v| format!("{v:.2}")),
            dc_pct,
            r.residual_fit.map_or(String::new(), |v| format!("{v:.3}")),
            r.related_hazard.clone().unwrap_or_default(),
            if r.inferred { "yes" } else { "no" }.to_string(),
        ];
        let escaped: Vec<String> = cols.iter().map(|c| csv_escape(c)).collect();
        out.push_str(&escaped.join(","));
        out.push('\n');
    }
    out
}

/// Formats an FMECA report as a GitHub-flavored Markdown table.
pub fn format_fmea_markdown(report: &FmeaReport) -> String {
    let mut out = String::from(
        "| ID | Element | Function / Action | ASIL | Failure Mode | Local Effect | System Effect | Detection | S | O | D | RPN | AP | FIT | DC | Residual FIT |\n\
         |---|---|---|---|---|---|---|---|---:|---:|---:|---:|---|---:|---:|---:|\n",
    );
    for r in &report.rows {
        let esc = |s: &str| s.replace('|', "\\|").replace('\n', " ");
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |\n",
            r.id,
            esc(&r.element_name),
            esc(&r.function_or_action),
            r.asil.map_or("—", AsilLevel::short_label),
            esc(&r.failure_mode),
            esc(r.local_effect.as_deref().unwrap_or("—")),
            esc(r.system_effect.as_deref().unwrap_or("—")),
            esc(r.detection_mechanism.as_deref().unwrap_or("—")),
            r.severity.map_or("—".to_string(), |v| v.to_string()),
            r.occurrence.map_or("—".to_string(), |v| v.to_string()),
            r.detection.map_or("—".to_string(), |v| v.to_string()),
            r.rpn.map_or("—".to_string(), |v| v.to_string()),
            r.action_priority.map_or("—", ActionPriority::label),
            r.fit_rate.map_or("—".to_string(), |v| format!("{v:.1}")),
            r.diagnostic_coverage
                .map_or("—".to_string(), |v| format!("{:.1}%", v * 100.0)),
            r.residual_fit
                .map_or("—".to_string(), |v| format!("{v:.2}")),
        ));
    }
    out
}

/// Formats a single Fault Tree as a Mermaid `flowchart TD` graph.
pub fn format_fta_mermaid(tree: &FtaTree) -> String {
    let mut out = String::from("flowchart TD\n");
    fn emit_node(node: &FtaNode, out: &mut String) {
        let safe = |s: &str| s.replace('"', "'");
        let lbl = match node.residual_fit {
            Some(f) => format!("{} ({:.2} FIT)", safe(&node.label), f),
            None => safe(&node.label),
        };
        match node.kind {
            FtaNodeKind::TopEvent => {
                out.push_str(&format!("    {}[[\"{}\"]]\n", node.id, lbl));
            }
            FtaNodeKind::Gate(FtaGateKind::And) => {
                out.push_str(&format!("    {}{{\"AND: {}\"}}\n", node.id, lbl));
            }
            FtaNodeKind::Gate(FtaGateKind::Or) => {
                out.push_str(&format!("    {}((\"OR: {}\"))\n", node.id, lbl));
            }
            FtaNodeKind::BasicEvent => {
                out.push_str(&format!("    {}([\"{}\"])\n", node.id, lbl));
            }
        }
        for ch in &node.children {
            out.push_str(&format!("    {} --> {}\n", ch.id, node.id));
            emit_node(ch, out);
        }
    }
    emit_node(&tree.root, &mut out);
    out
}

/// Formats a Fault Tree as an IEC 61025 vector SVG with AND/OR gates, basic events, and PMHF summary.
pub fn format_fta_svg(tree: &FtaTree) -> String {
    struct Placed {
        id: String,
        label: String,
        kind: FtaNodeKind,
        fit: Option<f64>,
        asil: Option<AsilLevel>,
        x: f64,
        y: f64,
        parent: Option<(f64, f64)>,
    }

    const LEAF_W: f64 = 176.0;
    const LEVEL_H: f64 = 112.0;

    fn subtree_width(node: &FtaNode) -> f64 {
        if node.children.is_empty() {
            LEAF_W
        } else {
            let sum: f64 = node.children.iter().map(subtree_width).sum();
            sum.max(LEAF_W)
        }
    }

    fn place_nodes(
        node: &FtaNode,
        left: f64,
        depth: usize,
        parent_xy: Option<(f64, f64)>,
        out: &mut Vec<Placed>,
    ) {
        let w = subtree_width(node);
        let cx = left + w * 0.5;
        let cy = 86.0 + (depth as f64) * LEVEL_H;
        out.push(Placed {
            id: node.id.clone(),
            label: node.label.clone(),
            kind: node.kind,
            fit: node.residual_fit,
            asil: node.asil,
            x: cx,
            y: cy,
            parent: parent_xy,
        });
        let children_w: f64 = node.children.iter().map(subtree_width).sum();
        let mut cursor = left + (w - children_w) * 0.5;
        for ch in &node.children {
            let cw = subtree_width(ch);
            place_nodes(ch, cursor, depth + 1, Some((cx, cy)), out);
            cursor += cw;
        }
    }

    let xml_esc = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    };

    let mut placed = Vec::new();
    let total_w = subtree_width(&tree.root).max(520.0) + 80.0;
    place_nodes(&tree.root, 40.0, 0, None, &mut placed);
    let max_y = placed.iter().map(|p| p.y).fold(200.0f64, f64::max) + 96.0;

    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{total_w:.0}\" height=\"{max_y:.0}\" viewBox=\"0 0 {total_w:.0} {max_y:.0}\">\n\
         <rect width=\"100%\" height=\"100%\" fill=\"#0f141e\"/>\n"
    );

    let pmhf_str = tree
        .computed_pmhf_fit
        .map_or("N/A".to_string(), |v| format!("{v:.3} FIT"));
    let target_str = tree
        .pmhf_target_fit
        .map_or("N/A".to_string(), |v| format!("< {v:.0} FIT"));
    out.push_str(&format!(
        "<text x=\"24\" y=\"28\" fill=\"#e6edf3\" font-family=\"sans-serif\" font-size=\"14\" font-weight=\"bold\">FTA: {}</text>\n\
         <text x=\"24\" y=\"48\" fill=\"#9fb0c7\" font-family=\"sans-serif\" font-size=\"11\">PMHF: {pmhf_str} | Target: {target_str} | SPF (ord 1): {} | DPF (ord 2): {} | MCS: {}</text>\n",
        xml_esc(&tree.top_event_name),
        tree.spf_count,
        tree.dpf_count,
        tree.minimal_cut_sets.len(),
    ));

    // Orthogonal routing lines
    for p in &placed {
        if let Some((px, py)) = p.parent {
            let mid_y = (py + p.y) * 0.5;
            out.push_str(&format!(
                "<path d=\"M {px:.1} {:.1} L {px:.1} {mid_y:.1} L {:.1} {mid_y:.1} L {:.1} {:.1}\" stroke=\"#566882\" stroke-width=\"1.6\" fill=\"none\"/>\n",
                py + 22.0,
                p.x,
                p.x,
                p.y - 22.0
            ));
        }
    }

    for p in &placed {
        let short_lbl: String = p.label.chars().take(28).collect();
        let border = p.asil.map_or("#4a7bbd", |a| match a {
            AsilLevel::D => "#d94338",
            AsilLevel::C => "#e88533",
            AsilLevel::B => "#d9b830",
            AsilLevel::A => "#48b068",
            AsilLevel::Qm => "#6a7b91",
        });
        match p.kind {
            FtaNodeKind::TopEvent => {
                out.push_str(&format!(
                    "<rect id=\"{}\" x=\"{:.1}\" y=\"{:.1}\" width=\"164\" height=\"42\" rx=\"6\" fill=\"#1b2536\" stroke=\"{border}\" stroke-width=\"2\"/>\n\
                     <text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" fill=\"#f0f6fc\" font-family=\"sans-serif\" font-size=\"11\" font-weight=\"bold\">{}</text>\n",
                    xml_esc(&p.id),
                    p.x - 82.0,
                    p.y - 21.0,
                    p.x,
                    p.y + 4.0,
                    xml_esc(&short_lbl),
                ));
            }
            FtaNodeKind::Gate(FtaGateKind::And) => {
                out.push_str(&format!(
                    "<path id=\"{}\" d=\"M {:.1} {:.1} L {:.1} {:.1} A 24 22 0 0 1 {:.1} {:.1} Z\" fill=\"#1a2b3c\" stroke=\"#58a6ff\" stroke-width=\"2\"/>\n\
                     <text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" fill=\"#79c0ff\" font-family=\"sans-serif\" font-size=\"11\" font-weight=\"bold\">AND</text>\n",
                    xml_esc(&p.id),
                    p.x - 24.0,
                    p.y + 20.0,
                    p.x - 24.0,
                    p.y - 2.0,
                    p.x + 24.0,
                    p.y + 20.0,
                    p.x,
                    p.y + 10.0,
                ));
            }
            FtaNodeKind::Gate(FtaGateKind::Or) => {
                out.push_str(&format!(
                    "<path id=\"{}\" d=\"M {:.1} {:.1} Q {:.1} {:.1} {:.1} {:.1} Q {:.1} {:.1} {:.1} {:.1} Q {:.1} {:.1} {:.1} {:.1} Z\" fill=\"#2a1e2e\" stroke=\"#d2a8ff\" stroke-width=\"2\"/>\n\
                     <text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" fill=\"#e2c5ff\" font-family=\"sans-serif\" font-size=\"11\" font-weight=\"bold\">OR</text>\n",
                    xml_esc(&p.id),
                    p.x - 24.0,
                    p.y + 20.0,
                    p.x,
                    p.y + 10.0,
                    p.x + 24.0,
                    p.y + 20.0,
                    p.x + 22.0,
                    p.y - 10.0,
                    p.x,
                    p.y - 22.0,
                    p.x - 22.0,
                    p.y - 10.0,
                    p.x - 24.0,
                    p.y + 20.0,
                    p.x,
                    p.y + 5.0,
                ));
            }
            FtaNodeKind::BasicEvent => {
                out.push_str(&format!(
                    "<circle id=\"{}\" cx=\"{:.1}\" cy=\"{:.1}\" r=\"20\" fill=\"#162230\" stroke=\"{border}\" stroke-width=\"2\"/>\n\
                     <text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" fill=\"#e6edf3\" font-family=\"sans-serif\" font-size=\"10\">{}</text>\n",
                    xml_esc(&p.id),
                    p.x,
                    p.y,
                    p.x,
                    p.y + 34.0,
                    xml_esc(&short_lbl),
                ));
                if let Some(fit) = p.fit {
                    out.push_str(&format!(
                        "<text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" fill=\"#8b9bb4\" font-family=\"sans-serif\" font-size=\"9\">{fit:.2} FIT</text>\n",
                        p.x,
                        p.y + 46.0,
                    ));
                }
            }
        }
    }

    out.push_str("</svg>\n");
    out
}

/// Formats a Fault Tree in Open-PSA Model Exchange Format (MEF) XML.
pub fn format_fta_open_psa_xml(tree: &FtaTree) -> String {
    let esc = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    };
    let mut gates = String::new();
    let mut basics = String::new();

    fn walk(node: &FtaNode, gates: &mut String, basics: &mut String, esc: &dyn Fn(&str) -> String) {
        match node.kind {
            FtaNodeKind::TopEvent | FtaNodeKind::Gate(_) => {
                let op = match node.kind {
                    FtaNodeKind::Gate(FtaGateKind::And) => "and",
                    _ => "or",
                };
                gates.push_str(&format!(
                    "    <define-gate name=\"{}\">\n      <label>{}</label>\n      <{op}>\n",
                    esc(&node.id),
                    esc(&node.label)
                ));
                for ch in &node.children {
                    match ch.kind {
                        FtaNodeKind::BasicEvent => {
                            gates.push_str(&format!(
                                "        <basic-event name=\"{}\"/>\n",
                                esc(&ch.id)
                            ));
                        }
                        _ => {
                            gates.push_str(&format!("        <gate name=\"{}\"/>\n", esc(&ch.id)));
                        }
                    }
                }
                gates.push_str(&format!("      </{op}>\n    </define-gate>\n"));
                for ch in &node.children {
                    walk(ch, gates, basics, esc);
                }
            }
            FtaNodeKind::BasicEvent => {
                basics.push_str(&format!(
                    "    <define-basic-event name=\"{}\">\n      <label>{}</label>\n",
                    esc(&node.id),
                    esc(&node.label)
                ));
                if let Some(prob) = node.probability {
                    basics.push_str(&format!("      <float value=\"{prob:.6e}\"/>\n"));
                }
                basics.push_str("    </define-basic-event>\n");
            }
        }
    }

    walk(&tree.root, &mut gates, &mut basics, &esc);
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <opsa-mef>\n\
           <define-fault-tree name=\"{}\">\n\
         {gates}{basics}\
           </define-fault-tree>\n\
         </opsa-mef>\n",
        esc(&tree.top_event_id.as_str().replace("::", "_"))
    )
}
