use super::*;
pub const DEFAULT_MISSION_HOURS: f64 = 10_000.0;
pub(crate) const MAX_INSTANCE_DEPTH: usize = 6;
pub(crate) const MAX_MCS_ORDER: usize = 4;
pub(crate) const MAX_MCS_COUNT: usize = 256;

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

#[derive(Clone, Debug)]
pub(crate) struct AssocAction {
    pub(super) name: String,
    pub(super) action_id: Option<ElementId>,
    pub(super) type_def: Option<ElementId>,
}

pub(crate) struct DownstreamMap {
    pub(super) outgoing: BTreeMap<String, Vec<String>>,
    pub(super) incoming: BTreeMap<String, Vec<String>>,
}

impl DownstreamMap {
    pub(super) fn build(graph: &DefinitionGraph) -> Self {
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

    pub(super) fn downstream_targets(&self, name: &str) -> Vec<String> {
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

    pub(super) fn is_connected(&self, name: &str) -> bool {
        let key = name.to_ascii_lowercase();
        self.outgoing.contains_key(&key) || self.incoming.contains_key(&key)
    }
}

pub(crate) fn port_is_inward(graph: &DefinitionGraph, owner: &ElementId, path: &str) -> bool {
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
