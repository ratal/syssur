//! ISO 26262 Functional Safety analysis, HARA extraction, and normative lint rules.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use syssur_model::{
    DefinitionGraph, DiagnosticItem, DiagnosticSeverity, ElementId, RequirementNode, Span,
    SysmlElement,
};

/// Automotive Safety Integrity Level (ISO 26262-1 / 26262-3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum AsilLevel {
    Qm,
    A,
    B,
    C,
    D,
}

impl AsilLevel {
    /// Parses ASIL literals such as `QM`, `ASIL::ASIL_D`, `ASIL_D`, `ASIL D`, or `D`.
    pub fn parse_str(raw: &str) -> Option<Self> {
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
        match compact.as_str() {
            "QM" => Some(Self::Qm),
            "ASILA" | "A" => Some(Self::A),
            "ASILB" | "B" => Some(Self::B),
            "ASILC" | "C" => Some(Self::C),
            "ASILD" | "D" => Some(Self::D),
            _ => None,
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Qm => "QM",
            Self::A => "ASIL A",
            Self::B => "ASIL B",
            Self::C => "ASIL C",
            Self::D => "ASIL D",
        }
    }

    pub const fn letter(self) -> &'static str {
        match self {
            Self::Qm => "QM",
            Self::A => "A",
            Self::B => "B",
            Self::C => "C",
            Self::D => "D",
        }
    }

    /// Standard ISO 26262 badge RGB color used on canvas diagrams and SVG/PNG exports.
    pub const fn badge_rgb(self) -> [u8; 3] {
        match self {
            Self::D => [230, 75, 75],
            Self::C => [235, 135, 65],
            Self::B => [235, 185, 65],
            Self::A => [165, 205, 95],
            Self::Qm => [135, 165, 195],
        }
    }

    pub const fn rank(self) -> u8 {
        match self {
            Self::Qm => 0,
            Self::A => 1,
            Self::B => 2,
            Self::C => 3,
            Self::D => 4,
        }
    }
}

/// Severity classification S0..S3 (ISO 26262-3 Table 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Severity {
    S0,
    S1,
    S2,
    S3,
}

impl Severity {
    pub fn parse_str(raw: &str) -> Option<Self> {
        let tail = raw.trim().rsplit("::").next().unwrap_or(raw).trim();
        match tail.to_ascii_uppercase().as_str() {
            "S0" => Some(Self::S0),
            "S1" => Some(Self::S1),
            "S2" => Some(Self::S2),
            "S3" => Some(Self::S3),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::S0 => "S0",
            Self::S1 => "S1",
            Self::S2 => "S2",
            Self::S3 => "S3",
        }
    }

    const fn rank(self) -> u8 {
        match self {
            Self::S0 => 0,
            Self::S1 => 1,
            Self::S2 => 2,
            Self::S3 => 3,
        }
    }
}

/// Probability of exposure E0..E4 (ISO 26262-3 Table 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Exposure {
    E0,
    E1,
    E2,
    E3,
    E4,
}

impl Exposure {
    pub fn parse_str(raw: &str) -> Option<Self> {
        let tail = raw.trim().rsplit("::").next().unwrap_or(raw).trim();
        match tail.to_ascii_uppercase().as_str() {
            "E0" => Some(Self::E0),
            "E1" => Some(Self::E1),
            "E2" => Some(Self::E2),
            "E3" => Some(Self::E3),
            "E4" => Some(Self::E4),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::E0 => "E0",
            Self::E1 => "E1",
            Self::E2 => "E2",
            Self::E3 => "E3",
            Self::E4 => "E4",
        }
    }

    const fn rank(self) -> u8 {
        match self {
            Self::E0 => 0,
            Self::E1 => 1,
            Self::E2 => 2,
            Self::E3 => 3,
            Self::E4 => 4,
        }
    }
}

/// Controllability classification C0..C3 (ISO 26262-3 Table 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Controllability {
    C0,
    C1,
    C2,
    C3,
}

impl Controllability {
    pub fn parse_str(raw: &str) -> Option<Self> {
        let tail = raw.trim().rsplit("::").next().unwrap_or(raw).trim();
        match tail.to_ascii_uppercase().as_str() {
            "C0" => Some(Self::C0),
            "C1" => Some(Self::C1),
            "C2" => Some(Self::C2),
            "C3" => Some(Self::C3),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::C0 => "C0",
            Self::C1 => "C1",
            Self::C2 => "C2",
            Self::C3 => "C3",
        }
    }

    const fn rank(self) -> u8 {
        match self {
            Self::C0 => 0,
            Self::C1 => 1,
            Self::C2 => 2,
            Self::C3 => 3,
        }
    }
}

/// Normative ASIL determination per ISO 26262-3:2018 Table 4.
pub fn compute_asil(s: Severity, e: Exposure, c: Controllability) -> AsilLevel {
    if matches!(s, Severity::S0) || matches!(e, Exposure::E0) || matches!(c, Controllability::C0) {
        return AsilLevel::Qm;
    }
    match s.rank() + e.rank() + c.rank() {
        0..=6 => AsilLevel::Qm,
        7 => AsilLevel::A,
        8 => AsilLevel::B,
        9 => AsilLevel::C,
        _ => AsilLevel::D,
    }
}

/// Normative ASIL decomposition check per ISO 26262-9:2018 Clause 5 Table 1.
pub fn is_valid_asil_decomposition(original: AsilLevel, a: AsilLevel, b: AsilLevel) -> bool {
    let (hi, lo) = if a.rank() >= b.rank() { (a, b) } else { (b, a) };
    match original {
        AsilLevel::D => matches!(
            (hi, lo),
            (AsilLevel::D, AsilLevel::Qm)
                | (AsilLevel::C, AsilLevel::A)
                | (AsilLevel::B, AsilLevel::B)
        ),
        AsilLevel::C => matches!(
            (hi, lo),
            (AsilLevel::C, AsilLevel::Qm) | (AsilLevel::B, AsilLevel::A)
        ),
        AsilLevel::B => matches!(
            (hi, lo),
            (AsilLevel::B, AsilLevel::Qm) | (AsilLevel::A, AsilLevel::A)
        ),
        AsilLevel::A => matches!((hi, lo), (AsilLevel::A, AsilLevel::Qm)),
        AsilLevel::Qm => matches!((hi, lo), (AsilLevel::Qm, AsilLevel::Qm)),
    }
}

/// Single extracted row in the HARA traceability table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HaraRow {
    pub event_id: ElementId,
    pub event_name: String,
    pub event_short_id: Option<String>,
    pub malfunction: Option<String>,
    pub situation: Option<String>,
    pub severity: Option<Severity>,
    pub exposure: Option<Exposure>,
    pub controllability: Option<Controllability>,
    pub declared_asil: Option<AsilLevel>,
    pub computed_asil: Option<AsilLevel>,
    pub safety_goal_id: Option<ElementId>,
    pub safety_goal_name: Option<String>,
    pub ftti: Option<String>,
    pub safe_state: Option<String>,
    pub derived_fsrs: Vec<String>,
    pub derived_tsrs: Vec<String>,
    pub span: Span,
}

impl HaraRow {
    pub fn effective_asil(&self) -> Option<AsilLevel> {
        self.computed_asil.or(self.declared_asil)
    }

    pub fn has_asil_mismatch(&self) -> bool {
        matches!(
            (self.declared_asil, self.computed_asil),
            (Some(decl), Some(comp)) if decl != comp
        )
    }
}

fn has_annotation(graph: &DefinitionGraph, id: &ElementId, expected: &str) -> bool {
    graph.metadata_annotations.iter().any(|a| {
        a.target == *id
            && a.metaclass
                .rsplit("::")
                .next()
                .unwrap_or(&a.metaclass)
                .eq_ignore_ascii_case(expected)
    })
}

fn is_hazardous_event(graph: &DefinitionGraph, elem: &SysmlElement) -> bool {
    !elem.is_def
        && (elem
            .type_ref
            .as_ref()
            .is_some_and(|t| t.short_name().eq_ignore_ascii_case("HazardousEvent"))
            || elem
                .custom_keywords
                .iter()
                .any(|k| k.eq_ignore_ascii_case("hazardousEvent"))
            || has_annotation(graph, &elem.id, "hazardousEvent"))
}

pub(crate) fn is_safety_goal(graph: &DefinitionGraph, req: &RequirementNode) -> bool {
    req.is_usage
        && (req
            .type_def
            .as_ref()
            .is_some_and(|t| t.short_name().eq_ignore_ascii_case("SafetyGoal"))
            || has_annotation(graph, &req.id, "safetyGoal"))
}

pub(crate) fn is_fsr(graph: &DefinitionGraph, req: &RequirementNode) -> bool {
    req.is_usage
        && (req.type_def.as_ref().is_some_and(|t| {
            t.short_name()
                .eq_ignore_ascii_case("FunctionalSafetyRequirement")
        }) || has_annotation(graph, &req.id, "fsr"))
}

pub(crate) fn is_tsr(graph: &DefinitionGraph, req: &RequirementNode) -> bool {
    req.is_usage
        && (req.type_def.as_ref().is_some_and(|t| {
            t.short_name()
                .eq_ignore_ascii_case("TechnicalSafetyRequirement")
        }) || has_annotation(graph, &req.id, "tsr"))
}

pub(crate) fn clean_value_token(raw: &str) -> String {
    raw.trim()
        .trim_end_matches(';')
        .trim()
        .trim_matches('"')
        .to_string()
}

fn parse_elem_members_kv(members: &[String]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for line in members {
        let trimmed = line.trim();
        if let Some((lhs, rhs)) = trimmed.split_once('=') {
            let lhs_after_spec = lhs
                .trim()
                .trim_start_matches(":>>")
                .trim_start_matches(":>")
                .trim();
            let lhs_clean = lhs_after_spec
                .split(':')
                .next()
                .unwrap_or(lhs_after_spec)
                .trim();
            let key = lhs_clean
                .split_whitespace()
                .last()
                .unwrap_or(lhs_clean)
                .trim()
                .to_ascii_lowercase();
            let val = clean_value_token(rhs);
            if !key.is_empty() && !val.is_empty() {
                out.insert(key, val);
            }
        }
    }
    out
}

pub(crate) fn req_attr_value(req: &RequirementNode, key: &str) -> Option<String> {
    let target = key.to_ascii_lowercase();
    req.attributes.iter().find_map(|a| {
        let name = a.name.trim().trim_start_matches(":>>").trim();
        if name.to_ascii_lowercase() == target {
            a.value_expr
                .as_deref()
                .map(clean_value_token)
                .filter(|s| !s.is_empty())
        } else {
            None
        }
    })
}

pub(crate) fn asil_from_annotations(graph: &DefinitionGraph, id: &ElementId) -> Option<AsilLevel> {
    for a in &graph.metadata_annotations {
        if a.target != *id {
            continue;
        }
        let short = a.metaclass.rsplit("::").next().unwrap_or(&a.metaclass);
        if short.eq_ignore_ascii_case("Asil") {
            if let Some(level) = a.properties.get("level") {
                if let Some(parsed) = AsilLevel::parse_str(level) {
                    return Some(parsed);
                }
            }
        }
    }
    None
}

fn find_safety_goal_for_event<'a>(
    graph: &'a DefinitionGraph,
    ev: &SysmlElement,
) -> Option<&'a RequirementNode> {
    let ev_short = ev.name.as_str();
    let ev_id = ev.id.as_str();
    let ev_sid = ev.short_id.as_deref();

    let matches_ev = |candidate: &str| -> bool {
        let c = clean_value_token(candidate);
        let c_short = c.rsplit("::").next().unwrap_or(&c);
        c == ev_id
            || c == ev_short
            || c_short == ev_short
            || ev_sid.is_some_and(|s| c == s || c_short == s)
    };

    // 1. Direct `mitigatedHazard` attribute on a SafetyGoal requirement
    for req in graph.requirements.values() {
        if !is_safety_goal(graph, req) {
            continue;
        }
        if let Some(mh) = req_attr_value(req, "mitigatedHazard") {
            if matches_ev(&mh) {
                return Some(req);
            }
        }
    }

    // 2. Trace links or connections associating event <-> safety goal
    for link in &graph.trace_links {
        if matches_ev(&link.target) {
            if let Some(req) = graph.requirements.values().find(|r| {
                is_safety_goal(graph, r)
                    && (r.id == link.requirement
                        || r.name == link.requirement.short_name()
                        || r.short_id.as_deref() == Some(link.requirement.short_name()))
            }) {
                return Some(req);
            }
        }
    }
    for conn in &graph.connections {
        if matches_ev(&conn.source_path) {
            if let Some(req) = graph.requirements.values().find(|r| {
                is_safety_goal(graph, r)
                    && (r.id.as_str() == conn.target_path
                        || r.name
                            == conn
                                .target_path
                                .rsplit('.')
                                .next()
                                .unwrap_or(&conn.target_path))
            }) {
                return Some(req);
            }
        }
        if matches_ev(&conn.target_path) {
            if let Some(req) = graph.requirements.values().find(|r| {
                is_safety_goal(graph, r)
                    && (r.id.as_str() == conn.source_path
                        || r.name
                            == conn
                                .source_path
                                .rsplit('.')
                                .next()
                                .unwrap_or(&conn.source_path))
            }) {
                return Some(req);
            }
        }
    }

    None
}

fn collect_derived_requirements(
    graph: &DefinitionGraph,
    goal: &RequirementNode,
) -> (Vec<String>, Vec<String>) {
    let mut fsrs = Vec::new();
    let mut tsrs = Vec::new();
    let mut fsr_ids = BTreeSet::new();

    let matches_goal = |val: &str| -> bool {
        let c = clean_value_token(val);
        let c_short = c.rsplit("::").next().unwrap_or(&c);
        c == goal.id.as_str()
            || c == goal.name
            || c_short == goal.name
            || goal
                .short_id
                .as_deref()
                .is_some_and(|sid| c == sid || c_short == sid)
    };

    for req in graph.requirements.values() {
        if !is_fsr(graph, req) {
            continue;
        }
        let is_child = goal.children.contains(&req.id)
            || req_attr_value(req, "parentGoal").is_some_and(|v| matches_goal(&v))
            || req_attr_value(req, "allocatedFrom").is_some_and(|v| matches_goal(&v))
            || graph.trace_links.iter().any(|l| {
                (l.requirement == goal.id
                    || l.requirement.short_name() == goal.name
                    || goal
                        .short_id
                        .as_deref()
                        .is_some_and(|s| l.requirement.short_name() == s))
                    && (l.target == req.name || l.target == req.id.as_str())
            })
            || graph.trace_links.iter().any(|l| {
                (l.requirement == req.id || l.requirement.short_name() == req.name)
                    && matches_goal(&l.target)
            });
        if is_child {
            let lbl = match &req.short_id {
                Some(sid) => format!("[{sid}] {}", req.name),
                None => req.name.clone(),
            };
            fsrs.push(lbl);
            fsr_ids.insert(req.id.clone());
        }
    }

    for req in graph.requirements.values() {
        if !is_tsr(graph, req) {
            continue;
        }
        let matches_fsr = |val: &str| -> bool {
            let c = clean_value_token(val);
            let c_short = c.rsplit("::").next().unwrap_or(&c);
            fsr_ids.iter().any(|fid| {
                fid.as_str() == c
                    || fid.short_name() == c_short
                    || graph
                        .requirements
                        .get(fid)
                        .and_then(|r| r.short_id.as_deref())
                        .is_some_and(|s| s == c_short)
            })
        };
        let is_child = fsr_ids.iter().any(|fid| {
            graph
                .requirements
                .get(fid)
                .is_some_and(|f| f.children.contains(&req.id))
        }) || req_attr_value(req, "parentFsr").is_some_and(|v| matches_fsr(&v))
            || req_attr_value(req, "allocatedFrom")
                .is_some_and(|v| matches_fsr(&v) || matches_goal(&v))
            || graph.trace_links.iter().any(|l| {
                fsr_ids.contains(&l.requirement)
                    && (l.target == req.name || l.target == req.id.as_str())
            })
            || graph.trace_links.iter().any(|l| {
                (l.requirement == req.id || l.requirement.short_name() == req.name)
                    && (matches_fsr(&l.target) || matches_goal(&l.target))
            });
        if is_child {
            let lbl = match &req.short_id {
                Some(sid) => format!("[{sid}] {}", req.name),
                None => req.name.clone(),
            };
            tsrs.push(lbl);
        }
    }

    (fsrs, tsrs)
}

/// Extracts structured HARA rows (ISO 26262-3/4) from the parsed workspace graph.
pub fn extract_hara_rows(graph: &DefinitionGraph) -> Vec<HaraRow> {
    let mut rows = Vec::new();
    for elem in graph.generic_elements.values() {
        if !is_hazardous_event(graph, elem) {
            continue;
        }
        let kv = parse_elem_members_kv(&elem.members);
        let severity = kv.get("severity").and_then(|v| Severity::parse_str(v));
        let exposure = kv.get("exposure").and_then(|v| Exposure::parse_str(v));
        let controllability = kv
            .get("controllability")
            .and_then(|v| Controllability::parse_str(v));
        let declared_asil = kv
            .get("asil")
            .and_then(|v| AsilLevel::parse_str(v))
            .or_else(|| asil_from_annotations(graph, &elem.id));
        let computed_asil = match (severity, exposure, controllability) {
            (Some(s), Some(e), Some(c)) => Some(compute_asil(s, e, c)),
            _ => None,
        };
        let malfunction = kv
            .get("malfunction")
            .map(|s| s.rsplit("::").next().unwrap_or(s).to_string());
        let situation = kv
            .get("situation")
            .map(|s| s.rsplit("::").next().unwrap_or(s).to_string());

        let goal = find_safety_goal_for_event(graph, elem);
        let (safety_goal_id, safety_goal_name, ftti, safe_state, derived_fsrs, derived_tsrs) =
            if let Some(g) = goal {
                let lbl = match &g.short_id {
                    Some(sid) => format!("[{sid}] {}", g.name),
                    None => g.name.clone(),
                };
                let (fsrs, tsrs) = collect_derived_requirements(graph, g);
                (
                    Some(g.id.clone()),
                    Some(lbl),
                    req_attr_value(g, "ftti"),
                    req_attr_value(g, "safeState"),
                    fsrs,
                    tsrs,
                )
            } else {
                (None, None, None, None, Vec::new(), Vec::new())
            };

        rows.push(HaraRow {
            event_id: elem.id.clone(),
            event_name: elem.name.clone(),
            event_short_id: elem.short_id.clone(),
            malfunction,
            situation,
            severity,
            exposure,
            controllability,
            declared_asil,
            computed_asil,
            safety_goal_id,
            safety_goal_name,
            ftti,
            safe_state,
            derived_fsrs,
            derived_tsrs,
            span: elem.span.clone(),
        });
    }
    rows.sort_by(|a, b| {
        b.effective_asil()
            .map(AsilLevel::rank)
            .cmp(&a.effective_asil().map(AsilLevel::rank))
            .then_with(|| a.event_name.cmp(&b.event_name))
    });
    rows
}

/// Returns `true` when any file in the workspace imports `AutomotiveSafety` / `ISO26262`
/// or uses ISO 26262 safety stereotypes/annotations.
pub fn workspace_uses_iso26262(graph: &DefinitionGraph) -> bool {
    if graph.packages.values().any(|p| {
        !p.is_library
            && p.import_entries.iter().any(|imp| {
                imp.target.contains("AutomotiveSafety") || imp.target.contains("ISO26262")
            })
    }) {
        return true;
    }
    if graph
        .generic_elements
        .values()
        .any(|e| is_hazardous_event(graph, e))
    {
        return true;
    }
    if graph
        .requirements
        .values()
        .any(|r| is_safety_goal(graph, r) || is_fsr(graph, r) || is_tsr(graph, r))
    {
        return true;
    }
    graph.metadata_annotations.iter().any(|a| {
        let s = a.metaclass.rsplit("::").next().unwrap_or(&a.metaclass);
        s.eq_ignore_ascii_case("Asil") || s.eq_ignore_ascii_case("AsilDecomposition")
    })
}

/// Runs normative ISO 26262 functional safety lint checks over a parsed workspace graph.
pub fn run_iso26262_lint(graph: &DefinitionGraph) -> Vec<DiagnosticItem> {
    if !workspace_uses_iso26262(graph) {
        return Vec::new();
    }
    let mut diags = Vec::new();
    let rows = extract_hara_rows(graph);

    for row in &rows {
        if let (Some(decl), Some(comp)) = (row.declared_asil, row.computed_asil) {
            if decl != comp {
                let s = row.severity.map(Severity::label).unwrap_or("?");
                let e = row.exposure.map(Exposure::label).unwrap_or("?");
                let c = row
                    .controllability
                    .map(Controllability::label)
                    .unwrap_or("?");
                diags.push(DiagnosticItem {
                    severity: DiagnosticSeverity::Error,
                    message: format!(
                        "ISO 26262-3 ASIL mismatch on HazardousEvent `{}`: ({s}, {e}, {c}) computes {} (declared {})",
                        row.event_name,
                        comp.short_label(),
                        decl.short_label()
                    ),
                    span: row.span.clone(),
                    rule: Some("iso26262-asil-mismatch".to_string()),
                    is_lint: true,
                    fixes: Vec::new(),
                });
            }
        }

        if row.effective_asil().is_some_and(|lvl| lvl != AsilLevel::Qm)
            && row.safety_goal_id.is_none()
        {
            let eff = row
                .effective_asil()
                .map(AsilLevel::short_label)
                .unwrap_or("ASIL");
            diags.push(DiagnosticItem {
                severity: DiagnosticSeverity::Warning,
                message: format!(
                    "ISO 26262-3: HazardousEvent `{}` ({eff}) has no linked SafetyGoal (mitigatedHazard or trace link)",
                    row.event_name
                ),
                span: row.span.clone(),
                rule: Some("iso26262-missing-safety-goal".to_string()),
                is_lint: true,
                fixes: Vec::new(),
            });
        }
    }

    for req in graph.requirements.values() {
        if !is_safety_goal(graph, req) {
            continue;
        }
        let lvl = req_attr_value(req, "asil")
            .and_then(|v| AsilLevel::parse_str(&v))
            .or_else(|| asil_from_annotations(graph, &req.id));
        if lvl.is_none_or(|l| l == AsilLevel::Qm) {
            continue;
        }
        let missing_ftti = req_attr_value(req, "ftti").is_none();
        let missing_safe = req_attr_value(req, "safeState").is_none();
        if missing_ftti || missing_safe {
            let mut missing = Vec::new();
            if missing_ftti {
                missing.push("ftti");
            }
            if missing_safe {
                missing.push("safeState");
            }
            diags.push(DiagnosticItem {
                severity: DiagnosticSeverity::Warning,
                message: format!(
                    "ISO 26262-3: SafetyGoal `{}` ({}) is missing {}",
                    req.name,
                    lvl.unwrap().short_label(),
                    missing.join(" and ")
                ),
                span: req.span.clone(),
                rule: Some("iso26262-safety-goal-incomplete".to_string()),
                is_lint: true,
                fixes: Vec::new(),
            });
        }
    }

    for ann in &graph.metadata_annotations {
        let elem_id = &ann.target;
        let short = ann.metaclass.rsplit("::").next().unwrap_or(&ann.metaclass);
        if !short.eq_ignore_ascii_case("AsilDecomposition") {
            continue;
        }
        let orig = ann
            .properties
            .get("original")
            .and_then(|s| AsilLevel::parse_str(s));
        let part_a = ann
            .properties
            .get("partA")
            .and_then(|s| AsilLevel::parse_str(s));
        let part_b = ann
            .properties
            .get("partB")
            .and_then(|s| AsilLevel::parse_str(s));
        let independent = ann
            .properties
            .get("independent")
            .is_none_or(|v| !v.trim().eq_ignore_ascii_case("false"));
        if !independent {
            diags.push(DiagnosticItem {
                severity: DiagnosticSeverity::Error,
                message: format!(
                    "ISO 26262-9 ASIL decomposition on `{}` requires sufficient independence (`independent = true`)",
                    elem_id.short_name()
                ),
                span: ann.span.clone(),
                rule: Some("iso26262-invalid-decomposition".to_string()),
                is_lint: true,
                fixes: Vec::new(),
            });
        } else if let (Some(o), Some(a), Some(b)) = (orig, part_a, part_b) {
            if !is_valid_asil_decomposition(o, a, b) {
                diags.push(DiagnosticItem {
                    severity: DiagnosticSeverity::Error,
                    message: format!(
                        "ISO 26262-9 invalid ASIL decomposition on `{}`: {} cannot decompose to {} + {}",
                        elem_id.short_name(),
                        o.short_label(),
                        a.short_label(),
                        b.short_label()
                    ),
                    span: ann.span.clone(),
                    rule: Some("iso26262-invalid-decomposition".to_string()),
                    is_lint: true,
                    fixes: Vec::new(),
                });
            }
        }
    }

    diags
}

/// Formats the HARA table as GitHub-flavored Markdown.
pub fn format_hara_markdown(rows: &[HaraRow]) -> String {
    let mut out = String::from(
        "| Event | Malfunctioning Behavior | Operational Situation | S | E | C | ASIL | Safety Goal | FTTI | Safe State | FSR / TSR |\n\
         |---|---|---|---|---|---|---|---|---|---|---|\n",
    );
    for r in rows {
        let mut reqs = Vec::new();
        reqs.extend(r.derived_fsrs.iter().cloned());
        reqs.extend(r.derived_tsrs.iter().cloned());
        let asil = match (r.computed_asil, r.declared_asil) {
            (Some(c), Some(d)) if c != d => {
                format!("{} (decl: {})", c.short_label(), d.short_label())
            }
            (Some(c), _) => c.short_label().to_string(),
            (None, Some(d)) => d.short_label().to_string(),
            (None, None) => "—".to_string(),
        };
        let event_lbl = match &r.event_short_id {
            Some(sid) => format!("[{sid}] {}", r.event_name),
            None => r.event_name.clone(),
        };
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |\n",
            event_lbl.replace('|', "\\|"),
            r.malfunction.as_deref().unwrap_or("—").replace('|', "\\|"),
            r.situation.as_deref().unwrap_or("—").replace('|', "\\|"),
            r.severity.map_or("—", Severity::label),
            r.exposure.map_or("—", Exposure::label),
            r.controllability.map_or("—", Controllability::label),
            asil.replace('|', "\\|"),
            r.safety_goal_name
                .as_deref()
                .unwrap_or("—")
                .replace('|', "\\|"),
            r.ftti.as_deref().unwrap_or("—").replace('|', "\\|"),
            r.safe_state.as_deref().unwrap_or("—").replace('|', "\\|"),
            if reqs.is_empty() {
                "—".to_string()
            } else {
                reqs.join(", ").replace('|', "\\|")
            },
        ));
    }
    out
}

fn csv_escape(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// Formats the HARA table as RFC-4180 CSV.
pub fn format_hara_csv(rows: &[HaraRow]) -> String {
    let mut out = String::from(
        "Event,MalfunctioningBehavior,OperationalSituation,Severity,Exposure,Controllability,ComputedASIL,DeclaredASIL,SafetyGoal,FTTI,SafeState,FSR_TSR\n",
    );
    for r in rows {
        let mut reqs = Vec::new();
        reqs.extend(r.derived_fsrs.iter().cloned());
        reqs.extend(r.derived_tsrs.iter().cloned());
        let event_lbl = match &r.event_short_id {
            Some(sid) => format!("[{sid}] {}", r.event_name),
            None => r.event_name.clone(),
        };
        let fields = [
            csv_escape(&event_lbl),
            csv_escape(r.malfunction.as_deref().unwrap_or("")),
            csv_escape(r.situation.as_deref().unwrap_or("")),
            csv_escape(r.severity.map_or("", Severity::label)),
            csv_escape(r.exposure.map_or("", Exposure::label)),
            csv_escape(r.controllability.map_or("", Controllability::label)),
            csv_escape(r.computed_asil.map_or("", AsilLevel::short_label)),
            csv_escape(r.declared_asil.map_or("", AsilLevel::short_label)),
            csv_escape(r.safety_goal_name.as_deref().unwrap_or("")),
            csv_escape(r.ftti.as_deref().unwrap_or("")),
            csv_escape(r.safe_state.as_deref().unwrap_or("")),
            csv_escape(&reqs.join("; ")),
        ];
        out.push_str(&fields.join(","));
        out.push('\n');
    }
    out
}
