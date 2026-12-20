use super::*;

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
pub(crate) struct FailureModeSpec {
    pub(super) target: ElementId,
    pub(super) mode: String,
    pub(super) category: Option<String>,
    pub(super) cause: Option<String>,
    pub(super) local_effect: Option<String>,
    pub(super) system_effect: Option<String>,
    pub(super) detection: Option<String>,
    pub(super) severity: Option<u8>,
    pub(super) occurrence: Option<u8>,
    pub(super) detection_rating: Option<u8>,
    pub(super) fit_rate: Option<f64>,
    pub(super) diagnostic_coverage: Option<f64>,
    pub(super) residual_fit: Option<f64>,
    pub(super) related_hazard: Option<String>,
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

pub(crate) struct FtaBuildCtx<'a> {
    pub(super) graph: &'a DefinitionGraph,
    pub(super) fm_specs: &'a [FailureModeSpec],
    pub(super) gate_overrides: &'a BTreeMap<ElementId, FtaGateKind>,
    pub(super) redundant_groups: &'a [Vec<String>],
    pub(super) hazard_name: &'a str,
    pub(super) hazard_short: Option<&'a str>,
    pub(super) seq_gen: usize,
}

impl FtaBuildCtx<'_> {
    fn next_id(&mut self, prefix: &str) -> String {
        self.seq_gen += 1;
        format!("{prefix}_{}", self.seq_gen)
    }
}

pub(crate) fn build_instance_fta_children(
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

pub(crate) fn collect_leaf_events_for_instance(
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

pub(crate) fn filter_specs_for_hazard(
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

pub(crate) fn basic_event_from_spec(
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
pub(crate) fn propagate_fta_metrics(node: &mut FtaNode, mission_hours: f64) -> Option<f64> {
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
pub(crate) fn compute_minimal_cut_sets(root: &FtaNode, mission_hours: f64) -> Vec<MinimalCutSet> {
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

pub(crate) fn collect_failure_modes(graph: &DefinitionGraph) -> Vec<FailureModeSpec> {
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

pub(crate) fn collect_gate_overrides(graph: &DefinitionGraph) -> BTreeMap<ElementId, FtaGateKind> {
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

pub(crate) fn parse_opt_u8(raw: Option<&String>) -> Option<u8> {
    let s = raw?.trim();
    s.parse::<u8>().ok()
}

pub(crate) fn parse_opt_f64(raw: Option<&String>) -> Option<f64> {
    let s = clean_value_token(raw?);
    let num_tok = s.split_whitespace().next()?;
    num_tok.parse::<f64>().ok()
}

pub(crate) fn matching_failure_modes(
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

pub(crate) fn expand_workspace_roots(graph: &DefinitionGraph) -> Vec<InstanceNode> {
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

pub(crate) fn resolve_element_asil(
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

pub(crate) fn collect_actions_for_instance(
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

pub(crate) fn resolve_action_def_id(graph: &DefinitionGraph, raw: &ElementId) -> Option<ElementId> {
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
