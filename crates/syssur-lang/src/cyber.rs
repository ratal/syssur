//! ISO/SAE 21434 Cybersecurity engineering: TARA risk calculation, STRIDE &
//! UNECE R155 mapping, MITRE CWE attack paths, Safety-Security bridge, and lint rules.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use syssur_model::{
    DefinitionGraph, DiagnosticItem, DiagnosticSeverity, ElementId, Span, SysmlElement,
};

use crate::safety::{
    asil_from_annotations, clean_value_token, extract_hara_rows, req_attr_value, AsilLevel, HaraRow,
};

/// STRIDE threat classification category.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum StrideCategory {
    Spoofing,
    Tampering,
    Repudiation,
    InformationDisclosure,
    DenialOfService,
    ElevationOfPrivilege,
}

impl StrideCategory {
    pub fn parse_str(raw: &str) -> Option<Self> {
        let tail = clean_value_token(raw)
            .rsplit("::")
            .next()
            .unwrap_or(raw)
            .trim()
            .to_ascii_lowercase();
        match tail.as_str() {
            "spoofing" => Some(Self::Spoofing),
            "tampering" => Some(Self::Tampering),
            "repudiation" => Some(Self::Repudiation),
            "informationdisclosure" | "information_disclosure" | "disclosure" => {
                Some(Self::InformationDisclosure)
            }
            "denialofservice" | "denial_of_service" | "dos" => Some(Self::DenialOfService),
            "elevationofprivilege" | "elevation_of_privilege" | "eop" => {
                Some(Self::ElevationOfPrivilege)
            }
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Spoofing => "Spoofing",
            Self::Tampering => "Tampering",
            Self::Repudiation => "Repudiation",
            Self::InformationDisclosure => "Information Disclosure",
            Self::DenialOfService => "Denial of Service",
            Self::ElevationOfPrivilege => "Elevation of Privilege",
        }
    }

    pub const fn short_code(self) -> &'static str {
        match self {
            Self::Spoofing => "S",
            Self::Tampering => "T",
            Self::Repudiation => "R",
            Self::InformationDisclosure => "I",
            Self::DenialOfService => "D",
            Self::ElevationOfPrivilege => "E",
        }
    }

    pub const fn default_cwe(self) -> &'static str {
        match self {
            Self::Spoofing => "CWE-287",
            Self::Tampering => "CWE-345",
            Self::Repudiation => "CWE-778",
            Self::InformationDisclosure => "CWE-319",
            Self::DenialOfService => "CWE-400",
            Self::ElevationOfPrivilege => "CWE-269",
        }
    }

    pub const fn badge_rgb(self) -> [u8; 3] {
        match self {
            Self::Spoofing => [216, 132, 48],
            Self::Tampering => [212, 68, 60],
            Self::Repudiation => [152, 118, 214],
            Self::InformationDisclosure => [66, 152, 224],
            Self::DenialOfService => [210, 174, 48],
            Self::ElevationOfPrivilege => [224, 88, 148],
        }
    }
}

/// ISO/SAE 21434 Clause 15 impact severity scale (S/F/O/P).
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub enum ImpactLevel {
    #[default]
    Negligible,
    Moderate,
    Major,
    Severe,
}

impl ImpactLevel {
    pub fn parse_str(raw: &str) -> Option<Self> {
        let tail = clean_value_token(raw)
            .rsplit("::")
            .next()
            .unwrap_or(raw)
            .trim()
            .to_ascii_lowercase();
        match tail.as_str() {
            "negligible" | "0" => Some(Self::Negligible),
            "moderate" | "1" => Some(Self::Moderate),
            "major" | "2" => Some(Self::Major),
            "severe" | "critical" | "3" => Some(Self::Severe),
            _ => None,
        }
    }

    pub const fn from_asil(asil: AsilLevel) -> Self {
        match asil {
            AsilLevel::D | AsilLevel::C => Self::Severe,
            AsilLevel::B => Self::Major,
            AsilLevel::A => Self::Moderate,
            AsilLevel::Qm => Self::Negligible,
        }
    }

    pub const fn rank(self) -> u8 {
        match self {
            Self::Negligible => 0,
            Self::Moderate => 1,
            Self::Major => 2,
            Self::Severe => 3,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Negligible => "Negligible",
            Self::Moderate => "Moderate",
            Self::Major => "Major",
            Self::Severe => "Severe",
        }
    }
}

/// Multi-dimensional ISO/SAE 21434 S/F/O/P impact rating.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImpactRating {
    pub safety: ImpactLevel,
    pub financial: ImpactLevel,
    pub operational: ImpactLevel,
    pub privacy: ImpactLevel,
}

impl ImpactRating {
    pub fn overall(self) -> ImpactLevel {
        self.safety
            .max(self.financial)
            .max(self.operational)
            .max(self.privacy)
    }

    pub fn compact_label(self) -> String {
        let c = |lvl: ImpactLevel| match lvl {
            ImpactLevel::Negligible => 'N',
            ImpactLevel::Moderate => 'm',
            ImpactLevel::Major => 'M',
            ImpactLevel::Severe => 'S',
        };
        format!(
            "S:{} F:{} O:{} P:{}",
            c(self.safety),
            c(self.financial),
            c(self.operational),
            c(self.privacy)
        )
    }
}

/// ISO/SAE 21434 Annex G Attack Feasibility Rating.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub enum FeasibilityLevel {
    VeryLow,
    Low,
    #[default]
    Medium,
    High,
}

impl FeasibilityLevel {
    pub fn parse_str(raw: &str) -> Option<Self> {
        let tail = clean_value_token(raw)
            .rsplit("::")
            .next()
            .unwrap_or(raw)
            .trim()
            .to_ascii_lowercase();
        match tail.as_str() {
            "verylow" | "very_low" | "very low" | "0" => Some(Self::VeryLow),
            "low" | "1" => Some(Self::Low),
            "medium" | "2" => Some(Self::Medium),
            "high" | "3" => Some(Self::High),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::VeryLow => "Very Low",
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
        }
    }

    pub const fn default_potential(self) -> u8 {
        match self {
            Self::High => 8,
            Self::Medium => 16,
            Self::Low => 22,
            Self::VeryLow => 28,
        }
    }

    pub const fn from_potential(score: u8) -> Self {
        if score <= 13 {
            Self::High
        } else if score <= 19 {
            Self::Medium
        } else if score <= 24 {
            Self::Low
        } else {
            Self::VeryLow
        }
    }

    pub const fn badge_rgb(self) -> [u8; 3] {
        match self {
            Self::VeryLow => [72, 176, 104],
            Self::Low => [110, 185, 92],
            Self::Medium => [232, 158, 52],
            Self::High => [222, 68, 60],
        }
    }
}

/// ISO/SAE 21434 Annex G 5-factor Attack Potential breakdown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttackPotential {
    pub elapsed_time: u8,
    pub expertise: u8,
    pub knowledge: u8,
    pub window: u8,
    pub equipment: u8,
}

impl AttackPotential {
    pub const fn total(self) -> u8 {
        self.elapsed_time
            .saturating_add(self.expertise)
            .saturating_add(self.knowledge)
            .saturating_add(self.window)
            .saturating_add(self.equipment)
    }

    pub const fn feasibility(self) -> FeasibilityLevel {
        FeasibilityLevel::from_potential(self.total())
    }
}

pub fn parse_elapsed_time_score(raw: &str) -> Option<u8> {
    match clean_value_token(raw)
        .rsplit("::")
        .next()
        .unwrap_or(raw)
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "lessthanoneday" | "<=1d" => Some(0),
        "lessthanoneweek" | "<=1w" => Some(1),
        "lessthanonemonth" | "<=1m" => Some(4),
        "lessthansixmonths" | "<=6m" => Some(17),
        "morethansixmonths" | ">6m" => Some(19),
        other => other.parse::<u8>().ok(),
    }
}

pub fn parse_expertise_score(raw: &str) -> Option<u8> {
    match clean_value_token(raw)
        .rsplit("::")
        .next()
        .unwrap_or(raw)
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "layman" => Some(0),
        "proficient" => Some(3),
        "expert" => Some(6),
        "multipleexperts" => Some(8),
        other => other.parse::<u8>().ok(),
    }
}

pub fn parse_knowledge_score(raw: &str) -> Option<u8> {
    match clean_value_token(raw)
        .rsplit("::")
        .next()
        .unwrap_or(raw)
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "public" => Some(0),
        "restricted" => Some(3),
        "confidential" => Some(7),
        "strictlyconfidential" => Some(11),
        other => other.parse::<u8>().ok(),
    }
}

pub fn parse_window_score(raw: &str) -> Option<u8> {
    match clean_value_token(raw)
        .rsplit("::")
        .next()
        .unwrap_or(raw)
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "unlimited" => Some(0),
        "easy" => Some(1),
        "moderate" => Some(4),
        "difficult" => Some(10),
        other => other.parse::<u8>().ok(),
    }
}

pub fn parse_equipment_score(raw: &str) -> Option<u8> {
    match clean_value_token(raw)
        .rsplit("::")
        .next()
        .unwrap_or(raw)
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "standard" => Some(0),
        "specialized" => Some(4),
        "bespoke" => Some(7),
        "multiplebespoke" => Some(9),
        other => other.parse::<u8>().ok(),
    }
}

/// Computes ISO/SAE 21434 Clause 15 / Table H.8 Risk Value (1..=5).
pub const fn compute_risk_value(impact: ImpactLevel, feasibility: FeasibilityLevel) -> u8 {
    match impact {
        ImpactLevel::Negligible => 1,
        ImpactLevel::Moderate => match feasibility {
            FeasibilityLevel::VeryLow => 1,
            FeasibilityLevel::Low | FeasibilityLevel::Medium => 2,
            FeasibilityLevel::High => 3,
        },
        ImpactLevel::Major => match feasibility {
            FeasibilityLevel::VeryLow => 1,
            FeasibilityLevel::Low => 2,
            FeasibilityLevel::Medium => 3,
            FeasibilityLevel::High => 4,
        },
        ImpactLevel::Severe => match feasibility {
            FeasibilityLevel::VeryLow => 1,
            FeasibilityLevel::Low => 3,
            FeasibilityLevel::Medium => 4,
            FeasibilityLevel::High => 5,
        },
    }
}

/// Cybersecurity Assurance Level (ISO/SAE 21434 Annex E).
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub enum CalLevel {
    #[default]
    Qm,
    Cal1,
    Cal2,
    Cal3,
    Cal4,
}

impl CalLevel {
    pub fn parse_str(raw: &str) -> Option<Self> {
        let tail = clean_value_token(raw)
            .rsplit("::")
            .next()
            .unwrap_or(raw)
            .trim()
            .to_ascii_uppercase();
        match tail.as_str() {
            "QM" => Some(Self::Qm),
            "CAL_1" | "CAL1" | "1" => Some(Self::Cal1),
            "CAL_2" | "CAL2" | "2" => Some(Self::Cal2),
            "CAL_3" | "CAL3" | "3" => Some(Self::Cal3),
            "CAL_4" | "CAL4" | "4" => Some(Self::Cal4),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Qm => "QM",
            Self::Cal1 => "CAL 1",
            Self::Cal2 => "CAL 2",
            Self::Cal3 => "CAL 3",
            Self::Cal4 => "CAL 4",
        }
    }
}

/// Derives CAL 1..4 from overall Impact and Attack Feasibility.
pub const fn compute_cal(impact: ImpactLevel, feasibility: FeasibilityLevel) -> CalLevel {
    match (impact, feasibility) {
        (ImpactLevel::Severe, FeasibilityLevel::High | FeasibilityLevel::Medium) => CalLevel::Cal4,
        (ImpactLevel::Severe, FeasibilityLevel::Low)
        | (ImpactLevel::Major, FeasibilityLevel::High) => CalLevel::Cal3,
        (ImpactLevel::Severe, FeasibilityLevel::VeryLow)
        | (ImpactLevel::Major, FeasibilityLevel::Medium)
        | (ImpactLevel::Moderate, FeasibilityLevel::High) => CalLevel::Cal2,
        (ImpactLevel::Major, FeasibilityLevel::Low)
        | (ImpactLevel::Moderate, FeasibilityLevel::Medium | FeasibilityLevel::Low) => {
            CalLevel::Cal1
        }
        _ => CalLevel::Qm,
    }
}

/// ISO/SAE 21434 Risk Treatment decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RiskTreatment {
    Avoid,
    Reduce,
    Share,
    Retain,
}

impl RiskTreatment {
    pub fn parse_str(raw: &str) -> Option<Self> {
        let tail = clean_value_token(raw)
            .rsplit("::")
            .next()
            .unwrap_or(raw)
            .trim()
            .to_ascii_lowercase();
        match tail.as_str() {
            "avoid" => Some(Self::Avoid),
            "reduce" | "mitigate" => Some(Self::Reduce),
            "share" | "transfer" => Some(Self::Share),
            "retain" | "accept" => Some(Self::Retain),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Avoid => "Avoid",
            Self::Reduce => "Reduce",
            Self::Share => "Share",
            Self::Retain => "Retain",
        }
    }
}

/// UNECE Regulation No. 155 Annex 5 Part A threat categories (4.3.1 .. 4.3.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum UneceR155Category {
    BackendServers431,
    CommunicationChannels432,
    UpdateProcedures433,
    HumanActions434,
    ExternalConnectivity435,
    VehicleDataCode436,
    PotentialVulnerabilities437,
}

impl UneceR155Category {
    pub const ALL: [Self; 7] = [
        Self::BackendServers431,
        Self::CommunicationChannels432,
        Self::UpdateProcedures433,
        Self::HumanActions434,
        Self::ExternalConnectivity435,
        Self::VehicleDataCode436,
        Self::PotentialVulnerabilities437,
    ];

    pub fn parse_str(raw: &str) -> Option<Self> {
        let tail = clean_value_token(raw)
            .rsplit("::")
            .next()
            .unwrap_or(raw)
            .trim()
            .to_ascii_lowercase();
        match tail.as_str() {
            "backendservers_4_3_1" | "4.3.1" | "4_3_1" => Some(Self::BackendServers431),
            "communicationchannels_4_3_2" | "4.3.2" | "4_3_2" => {
                Some(Self::CommunicationChannels432)
            }
            "updateprocedures_4_3_3" | "4.3.3" | "4_3_3" => Some(Self::UpdateProcedures433),
            "humanactions_4_3_4" | "4.3.4" | "4_3_4" => Some(Self::HumanActions434),
            "externalconnectivity_4_3_5" | "4.3.5" | "4_3_5" => Some(Self::ExternalConnectivity435),
            "vehicledatacode_4_3_6" | "4.3.6" | "4_3_6" => Some(Self::VehicleDataCode436),
            "potentialvulnerabilities_4_3_7" | "4.3.7" | "4_3_7" => {
                Some(Self::PotentialVulnerabilities437)
            }
            _ => None,
        }
    }

    pub const fn code(self) -> &'static str {
        match self {
            Self::BackendServers431 => "4.3.1",
            Self::CommunicationChannels432 => "4.3.2",
            Self::UpdateProcedures433 => "4.3.3",
            Self::HumanActions434 => "4.3.4",
            Self::ExternalConnectivity435 => "4.3.5",
            Self::VehicleDataCode436 => "4.3.6",
            Self::PotentialVulnerabilities437 => "4.3.7",
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::BackendServers431 => "Backend servers related to field vehicles",
            Self::CommunicationChannels432 => "Threats to vehicle communication channels",
            Self::UpdateProcedures433 => "Threats regarding update procedures",
            Self::HumanActions434 => "Unintended human actions facilitating attacks",
            Self::ExternalConnectivity435 => "External connectivity & connections",
            Self::VehicleDataCode436 => "Potential vulnerabilities of vehicle data / code",
            Self::PotentialVulnerabilities437 => "Potential vulnerabilities if unprotected",
        }
    }
}

/// Identified cybersecurity asset entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CyberAssetEntry {
    pub id: String,
    pub element_id: ElementId,
    pub name: String,
    pub asset_type: Option<String>,
    pub properties: Vec<String>,
    pub entry_point: bool,
    pub linked_safety_asil: Option<AsilLevel>,
    pub inferred: bool,
}

/// One row of the ISO/SAE 21434 TARA matrix.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreatScenarioRow {
    pub id: String,
    pub element_id: ElementId,
    pub name: String,
    pub target_asset: String,
    pub stride: StrideCategory,
    pub unece_r155: Option<UneceR155Category>,
    pub cwe_id: Option<String>,
    pub impact: ImpactRating,
    pub overall_impact: ImpactLevel,
    pub attack_potential: Option<u8>,
    pub feasibility: FeasibilityLevel,
    pub risk_value: u8,
    pub residual_risk: u8,
    pub cal: CalLevel,
    pub treatment: Option<RiskTreatment>,
    pub controls: Vec<String>,
    pub cyber_goal: Option<String>,
    pub linked_hazard: Option<String>,
    pub safety_asil: Option<AsilLevel>,
    pub inferred: bool,
    pub span: Span,
}

/// Full TARA report across assets & threats.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaraReport {
    pub assets: Vec<CyberAssetEntry>,
    pub threats: Vec<ThreatScenarioRow>,
    pub max_risk: u8,
    pub critical_high_count: usize,
    pub unmitigated_high_count: usize,
    pub safety_linked_count: usize,
}

/// Logic gate kind in an attack tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AttackTreeGateKind {
    Or,
    And,
}

impl AttackTreeGateKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Or => "OR",
            Self::And => "AND",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AttackTreeNodeKind {
    Goal,
    Gate(AttackTreeGateKind),
    Step,
}

/// Recursive attack tree node.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttackTreeNode {
    pub id: String,
    pub label: String,
    pub kind: AttackTreeNodeKind,
    pub element_id: Option<ElementId>,
    pub cwe_id: Option<String>,
    pub attack_potential: Option<u8>,
    pub feasibility: Option<FeasibilityLevel>,
    pub mitigated_by: Option<String>,
    pub children: Vec<AttackTreeNode>,
}

/// Multi-hop architectural attack path discovered over `ConnectionEdge`s.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredMultiHopPath {
    pub id: String,
    pub entry_asset: String,
    pub target_asset: String,
    pub hops: Vec<String>,
    pub cwe_hints: Vec<String>,
    pub estimated_feasibility: FeasibilityLevel,
    pub mitigated_by: Vec<String>,
}

/// Complete Attack Tree for one threat goal / target asset.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttackTree {
    pub id: ElementId,
    pub title: String,
    pub target_asset: String,
    pub root: AttackTreeNode,
    pub best_attack_potential: Option<u8>,
    pub overall_feasibility: FeasibilityLevel,
    pub step_count: usize,
    pub unmitigated_steps: usize,
}

/// Attack Paths & Trees workspace report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttackPathReport {
    pub trees: Vec<AttackTree>,
    pub multi_hop_paths: Vec<DiscoveredMultiHopPath>,
}

/// Coverage row for one UNECE R155 Annex 5 threat category.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UneceR155CoverageRow {
    pub category: UneceR155Category,
    pub code: String,
    pub title: String,
    pub threat_count: usize,
    pub mitigated_count: usize,
    pub max_risk: u8,
    pub status: String,
}

/// Normative compliance finding under ISO/SAE 21434.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Iso21434Finding {
    pub rule: String,
    pub severity: String,
    pub message: String,
    pub element_id: Option<ElementId>,
    pub file: String,
    pub line: usize,
}

/// UNECE R155 & ISO/SAE 21434 compliance posture report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Iso21434ComplianceReport {
    pub uses_iso21434: bool,
    pub unece_coverage: Vec<UneceR155CoverageRow>,
    pub categories_addressed: usize,
    pub categories_mitigated: usize,
    pub compliance_pct: u8,
    pub findings: Vec<Iso21434Finding>,
}

/// Returns `true` when the workspace imports `AutomotiveCybersecurity::ISO21434` or uses its stereotypes.
pub fn workspace_uses_iso21434(graph: &DefinitionGraph) -> bool {
    for pkg in graph.packages.values() {
        if pkg
            .imports
            .iter()
            .any(|imp| imp.contains("AutomotiveCybersecurity") || imp.contains("ISO21434"))
        {
            return true;
        }
    }
    graph.metadata_annotations.iter().any(|a| {
        let s = a.metaclass.rsplit("::").next().unwrap_or(&a.metaclass);
        matches!(
            s.to_ascii_lowercase().as_str(),
            "asset" | "threat" | "attackvector" | "cybercontrol" | "cal"
        )
    })
}

fn has_ann(graph: &DefinitionGraph, id: &ElementId, short_name: &str) -> bool {
    graph.metadata_annotations.iter().any(|a| {
        a.target == *id
            && a.metaclass
                .rsplit("::")
                .next()
                .unwrap_or(&a.metaclass)
                .eq_ignore_ascii_case(short_name)
    })
}

fn elem_member_kv(elem: &SysmlElement) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for line in &elem.members {
        if let Some((lhs, rhs)) = line.trim().split_once('=') {
            let lhs_clean = lhs
                .trim()
                .trim_start_matches(":>>")
                .trim_start_matches(":>")
                .split(':')
                .next()
                .unwrap_or(lhs)
                .split_whitespace()
                .last()
                .unwrap_or("")
                .to_ascii_lowercase();
            let val = clean_value_token(rhs);
            if !lhs_clean.is_empty() && !val.is_empty() {
                map.insert(lhs_clean, val);
            }
        }
    }
    map
}

fn parse_attack_potential_props(props: &BTreeMap<String, String>) -> Option<AttackPotential> {
    let et = props
        .get("elapsedtime")
        .and_then(|s| parse_elapsed_time_score(s));
    let se = props
        .get("expertise")
        .and_then(|s| parse_expertise_score(s));
    let ko = props
        .get("knowledge")
        .and_then(|s| parse_knowledge_score(s));
    let wo = props
        .get("windowofopportunity")
        .or_else(|| props.get("window"))
        .and_then(|s| parse_window_score(s));
    let eq = props
        .get("equipment")
        .and_then(|s| parse_equipment_score(s));

    if et.is_none() && se.is_none() && ko.is_none() && wo.is_none() && eq.is_none() {
        return None;
    }
    Some(AttackPotential {
        elapsed_time: et.unwrap_or(1),
        expertise: se.unwrap_or(3),
        knowledge: ko.unwrap_or(3),
        window: wo.unwrap_or(1),
        equipment: eq.unwrap_or(0),
    })
}

fn lower_keys(props: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    props
        .iter()
        .map(|(k, v)| (k.to_ascii_lowercase(), clean_value_token(v)))
        .collect()
}

fn format_cwe(raw: &str) -> String {
    let up = raw.trim().to_ascii_uppercase();
    if up.starts_with("CWE-") {
        up
    } else if up.chars().all(|c| c.is_ascii_digit()) {
        format!("CWE-{up}")
    } else {
        up
    }
}

#[derive(Clone, Debug)]
struct ControlRecord {
    target_elem: Option<ElementId>,
    mechanism: String,
    mitigated_threat: Option<String>,
    mitigated_cwe: Option<String>,
    unece: Option<UneceR155Category>,
    risk_reduction: u8,
}

fn collect_controls(graph: &DefinitionGraph) -> Vec<ControlRecord> {
    let mut out = Vec::new();
    for ann in &graph.metadata_annotations {
        let short = ann.metaclass.rsplit("::").next().unwrap_or(&ann.metaclass);
        if !short.eq_ignore_ascii_case("CyberControl") {
            continue;
        }
        let kv = lower_keys(&ann.properties);
        let mech = kv
            .get("mechanism")
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| ann.target.short_name().to_string());
        out.push(ControlRecord {
            target_elem: Some(ann.target.clone()),
            mechanism: mech,
            mitigated_threat: kv.get("mitigatedthreat").cloned().filter(|s| !s.is_empty()),
            mitigated_cwe: kv
                .get("mitigatedcwe")
                .map(|s| format_cwe(s))
                .filter(|s| !s.is_empty()),
            unece: kv
                .get("unecer155")
                .and_then(|s| UneceR155Category::parse_str(s)),
            risk_reduction: kv
                .get("riskreduction")
                .and_then(|s| s.parse::<u8>().ok())
                .unwrap_or(2)
                .clamp(1, 4),
        });
    }

    for elem in graph.generic_elements.values() {
        let is_ctrl = elem
            .type_ref
            .as_ref()
            .is_some_and(|t| t.short_name().eq_ignore_ascii_case("CybersecurityControl"))
            || has_ann(graph, &elem.id, "cyberControl")
            || elem
                .custom_keywords
                .iter()
                .any(|k| k.eq_ignore_ascii_case("cyberControl"));
        if !is_ctrl {
            continue;
        }
        let kv = elem_member_kv(elem);
        let mech = kv
            .get("mechanism")
            .cloned()
            .unwrap_or_else(|| elem.name.clone());
        out.push(ControlRecord {
            target_elem: Some(elem.id.clone()),
            mechanism: mech,
            mitigated_threat: kv.get("mitigatedthreat").cloned(),
            mitigated_cwe: kv.get("mitigatedcwe").map(|s| format_cwe(s)),
            unece: kv
                .get("unecer155")
                .and_then(|s| UneceR155Category::parse_str(s)),
            risk_reduction: kv
                .get("riskreduction")
                .and_then(|s| s.parse::<u8>().ok())
                .unwrap_or(2)
                .clamp(1, 4),
        });
    }

    for p in graph.top_level_parts.values() {
        let is_ctrl = p
            .type_def
            .as_ref()
            .is_some_and(|t| t.short_name().eq_ignore_ascii_case("CybersecurityControl"))
            || has_ann(graph, &p.id, "cyberControl");
        if !is_ctrl {
            continue;
        }
        let kv: BTreeMap<String, String> = p
            .attributes
            .iter()
            .filter_map(|a| {
                let k = a
                    .name
                    .trim()
                    .trim_start_matches(":>>")
                    .trim()
                    .to_ascii_lowercase();
                a.value_expr
                    .as_deref()
                    .map(clean_value_token)
                    .map(|v| (k, v))
            })
            .collect();
        let mech = kv
            .get("mechanism")
            .cloned()
            .unwrap_or_else(|| p.name.clone());
        out.push(ControlRecord {
            target_elem: Some(p.id.clone()),
            mechanism: mech,
            mitigated_threat: kv.get("mitigatedthreat").cloned(),
            mitigated_cwe: kv.get("mitigatedcwe").map(|s| format_cwe(s)),
            unece: kv
                .get("unecer155")
                .and_then(|s| UneceR155Category::parse_str(s)),
            risk_reduction: kv
                .get("riskreduction")
                .and_then(|s| s.parse::<u8>().ok())
                .unwrap_or(2)
                .clamp(1, 4),
        });
    }

    out
}

#[derive(Clone, Debug)]
struct DamageRecord {
    name: String,
    short_id: Option<String>,
    target_asset: Option<String>,
    impact: ImpactRating,
    linked_hazard: Option<String>,
    safety_asil: Option<AsilLevel>,
}

fn collect_damage_scenarios(graph: &DefinitionGraph, hara_rows: &[HaraRow]) -> Vec<DamageRecord> {
    let mut out = Vec::new();
    for elem in graph.generic_elements.values() {
        let is_dmg = elem
            .type_ref
            .as_ref()
            .is_some_and(|t| t.short_name().eq_ignore_ascii_case("DamageScenario"))
            || has_ann(graph, &elem.id, "damageScenario")
            || elem
                .custom_keywords
                .iter()
                .any(|k| k.eq_ignore_ascii_case("damageScenario"));
        if !is_dmg {
            continue;
        }
        let kv = elem_member_kv(elem);
        let linked_hazard = kv.get("linkedhazard").cloned();
        let linked_asil = linked_hazard.as_deref().and_then(|lh| {
            hara_rows
                .iter()
                .find(|h| {
                    h.event_name.eq_ignore_ascii_case(lh)
                        || h.event_short_id
                            .as_deref()
                            .is_some_and(|s| s.eq_ignore_ascii_case(lh))
                })
                .and_then(HaraRow::effective_asil)
        });
        let mut safety = kv
            .get("safetyimpact")
            .and_then(|s| ImpactLevel::parse_str(s))
            .unwrap_or(ImpactLevel::Negligible);
        if let Some(a) = linked_asil {
            safety = safety.max(ImpactLevel::from_asil(a));
        }
        let impact = ImpactRating {
            safety,
            financial: kv
                .get("financialimpact")
                .and_then(|s| ImpactLevel::parse_str(s))
                .unwrap_or(ImpactLevel::Negligible),
            operational: kv
                .get("operationalimpact")
                .and_then(|s| ImpactLevel::parse_str(s))
                .unwrap_or(ImpactLevel::Negligible),
            privacy: kv
                .get("privacyimpact")
                .and_then(|s| ImpactLevel::parse_str(s))
                .unwrap_or(ImpactLevel::Negligible),
        };
        out.push(DamageRecord {
            name: elem.name.clone(),
            short_id: elem.short_id.clone(),
            target_asset: kv.get("targetasset").cloned(),
            impact,
            linked_hazard,
            safety_asil: linked_asil,
        });
    }
    out
}

fn collect_cyber_goals(graph: &DefinitionGraph) -> Vec<(String, Option<String>, Option<CalLevel>)> {
    let mut out = Vec::new();
    for req in graph.requirements.values() {
        let is_cg = req
            .type_def
            .as_ref()
            .is_some_and(|t| t.short_name().eq_ignore_ascii_case("CybersecurityGoal"))
            || has_ann(graph, &req.id, "cyberGoal");
        if !is_cg {
            continue;
        }
        let mitigated_threat = req_attr_value(req, "mitigatedThreat");
        let cal = req_attr_value(req, "cal").and_then(|c| CalLevel::parse_str(&c));
        let lbl = match &req.short_id {
            Some(s) => format!("[{s}] {}", req.name),
            None => req.name.clone(),
        };
        out.push((lbl, mitigated_threat, cal));
    }
    out
}

fn extract_assets(graph: &DefinitionGraph) -> Vec<CyberAssetEntry> {
    let mut assets: BTreeMap<ElementId, CyberAssetEntry> = BTreeMap::new();

    // 1. Explicit `@Asset` annotations
    for ann in &graph.metadata_annotations {
        let short = ann.metaclass.rsplit("::").next().unwrap_or(&ann.metaclass);
        if !short.eq_ignore_ascii_case("Asset") {
            continue;
        }
        let kv = lower_keys(&ann.properties);
        let name = kv
            .get("assetname")
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| ann.target.short_name().to_string());
        let entry_point = kv
            .get("entrypoint")
            .is_some_and(|v| v.eq_ignore_ascii_case("true"));
        let props: Vec<String> = kv
            .get("properties")
            .map(|p| {
                p.split([',', ';'])
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string)
                    .collect()
            })
            .unwrap_or_else(|| vec!["Integrity".to_string(), "Authenticity".to_string()]);
        let asil = asil_from_annotations(graph, &ann.target);
        assets.insert(
            ann.target.clone(),
            CyberAssetEntry {
                id: format!("ASSET-{}", assets.len() + 1),
                element_id: ann.target.clone(),
                name,
                asset_type: None,
                properties: props,
                entry_point,
                linked_safety_asil: asil,
                inferred: false,
            },
        );
    }

    // 2. `#asset` / `CyberAsset` parts or usages + auto-detected safety/boundary parts
    let mut consider_part = |id: &ElementId,
                             name: &str,
                             type_def: Option<&ElementId>,
                             is_explicit_asset: bool,
                             attrs: &[syssur_model::AttributeUsage]| {
        if assets.contains_key(id) {
            return;
        }
        let asil = asil_from_annotations(graph, id)
            .or_else(|| type_def.and_then(|td| asil_from_annotations(graph, td)));
        if !is_explicit_asset && asil.is_none_or(|a| a == AsilLevel::Qm) {
            return;
        }
        let entry_point = attrs.iter().any(|a| {
            a.name
                .trim()
                .trim_start_matches(":>>")
                .trim()
                .eq_ignore_ascii_case("entryPoint")
                && a.value_expr
                    .as_deref()
                    .is_some_and(|v| v.trim().eq_ignore_ascii_case("true"))
        });
        let props = attrs
            .iter()
            .find(|a| {
                a.name
                    .trim()
                    .trim_start_matches(":>>")
                    .trim()
                    .eq_ignore_ascii_case("protectedProperties")
            })
            .and_then(|a| a.value_expr.as_deref())
            .map(|v| {
                clean_value_token(v)
                    .split([',', ';'])
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string)
                    .collect()
            })
            .unwrap_or_else(|| vec!["Integrity".to_string(), "Availability".to_string()]);

        assets.insert(
            id.clone(),
            CyberAssetEntry {
                id: format!("ASSET-{}", assets.len() + 1),
                element_id: id.clone(),
                name: name.to_string(),
                asset_type: type_def.map(|t| t.short_name().to_string()),
                properties: props,
                entry_point,
                linked_safety_asil: asil,
                inferred: !is_explicit_asset,
            },
        );
    };

    for pd in graph.part_defs.values() {
        for ch in &pd.parts {
            let is_exp = ch
                .type_def
                .as_ref()
                .is_some_and(|t| t.short_name().eq_ignore_ascii_case("CyberAsset"))
                || has_ann(graph, &ch.id, "asset")
                || has_ann(graph, &ch.id, "Asset");
            consider_part(
                &ch.id,
                &ch.name,
                ch.type_def.as_ref(),
                is_exp,
                &ch.attributes,
            );
        }
    }
    for top in graph.top_level_parts.values() {
        let is_exp = top
            .type_def
            .as_ref()
            .is_some_and(|t| t.short_name().eq_ignore_ascii_case("CyberAsset"))
            || has_ann(graph, &top.id, "asset")
            || has_ann(graph, &top.id, "Asset");
        consider_part(
            &top.id,
            &top.name,
            top.type_def.as_ref(),
            is_exp,
            &top.attributes,
        );
    }

    assets.into_values().collect()
}

/// Derives the complete ISO/SAE 21434 TARA report (assets, threats, Risk Value 1..5, CAL, Safety bridge).
pub fn generate_tara(graph: &DefinitionGraph) -> TaraReport {
    let hara_rows = extract_hara_rows(graph);
    let assets = extract_assets(graph);
    let controls = collect_controls(graph);
    let damages = collect_damage_scenarios(graph, &hara_rows);
    let goals = collect_cyber_goals(graph);

    let find_asset_asil = |asset_name: &str| -> Option<AsilLevel> {
        let q = asset_name.trim().rsplit("::").next().unwrap_or(asset_name);
        assets
            .iter()
            .find(|a| {
                a.name.eq_ignore_ascii_case(q)
                    || a.element_id.as_str() == asset_name
                    || a.asset_type
                        .as_deref()
                        .is_some_and(|t| t.eq_ignore_ascii_case(q))
            })
            .and_then(|a| a.linked_safety_asil)
    };

    let mut threats = Vec::new();
    let mut covered_assets: BTreeSet<String> = BTreeSet::new();

    // 1. Explicit `#threatScenario` occurrence elements.
    let mut elem_ids: Vec<ElementId> = graph.generic_elements.keys().cloned().collect();
    elem_ids.sort();
    for eid in elem_ids {
        let Some(elem) = graph.generic_elements.get(&eid) else {
            continue;
        };
        let is_threat = elem
            .type_ref
            .as_ref()
            .is_some_and(|t| t.short_name().eq_ignore_ascii_case("ThreatScenario"))
            || has_ann(graph, &elem.id, "threatScenario")
            || elem
                .custom_keywords
                .iter()
                .any(|k| k.eq_ignore_ascii_case("threatScenario"));
        if !is_threat {
            continue;
        }
        let kv = elem_member_kv(elem);
        let stride = kv
            .get("stride")
            .and_then(|s| StrideCategory::parse_str(s))
            .unwrap_or(StrideCategory::Tampering);
        let target_asset = kv
            .get("targetasset")
            .cloned()
            .unwrap_or_else(|| "VehicleSystem".to_string());
        let damage_ref = kv.get("targetdamage").cloned();
        let dmg_match = damage_ref
            .as_deref()
            .and_then(|dr| {
                damages.iter().find(|d| {
                    d.name.eq_ignore_ascii_case(dr)
                        || d.short_id
                            .as_deref()
                            .is_some_and(|s| s.eq_ignore_ascii_case(dr))
                })
            })
            .or_else(|| {
                damages.iter().find(|d| {
                    d.target_asset
                        .as_deref()
                        .is_some_and(|ta| ta.eq_ignore_ascii_case(&target_asset))
                })
            });

        let linked_hazard = kv
            .get("linkedhazard")
            .cloned()
            .or_else(|| dmg_match.and_then(|d| d.linked_hazard.clone()));
        let safety_asil = find_asset_asil(&target_asset)
            .or_else(|| dmg_match.and_then(|d| d.safety_asil))
            .or_else(|| {
                linked_hazard.as_deref().and_then(|lh| {
                    hara_rows
                        .iter()
                        .find(|h| {
                            h.event_name.eq_ignore_ascii_case(lh)
                                || h.event_short_id
                                    .as_deref()
                                    .is_some_and(|s| s.eq_ignore_ascii_case(lh))
                        })
                        .and_then(HaraRow::effective_asil)
                })
            });

        let mut impact = dmg_match.map(|d| d.impact).unwrap_or_default();
        if let Some(a) = safety_asil {
            impact.safety = impact.safety.max(ImpactLevel::from_asil(a));
        }
        if let Some(s) = kv
            .get("safetyimpact")
            .and_then(|v| ImpactLevel::parse_str(v))
        {
            impact.safety = impact.safety.max(s);
        }
        if let Some(f) = kv
            .get("financialimpact")
            .and_then(|v| ImpactLevel::parse_str(v))
        {
            impact.financial = impact.financial.max(f);
        }
        if let Some(o) = kv
            .get("operationalimpact")
            .and_then(|v| ImpactLevel::parse_str(v))
        {
            impact.operational = impact.operational.max(o);
        }
        if let Some(p) = kv
            .get("privacyimpact")
            .and_then(|v| ImpactLevel::parse_str(v))
        {
            impact.privacy = impact.privacy.max(p);
        }
        let overall_impact = impact.overall();

        let ap = parse_attack_potential_props(&kv).map(|p| p.total());
        let feasibility = ap
            .map(FeasibilityLevel::from_potential)
            .or_else(|| {
                kv.get("feasibility")
                    .and_then(|s| FeasibilityLevel::parse_str(s))
            })
            .unwrap_or(FeasibilityLevel::Medium);
        let risk_value = compute_risk_value(overall_impact, feasibility);
        let cal = kv
            .get("cal")
            .and_then(|s| CalLevel::parse_str(s))
            .unwrap_or_else(|| compute_cal(overall_impact, feasibility));
        let treatment = kv
            .get("treatment")
            .and_then(|s| RiskTreatment::parse_str(s));
        let unece_r155 = kv
            .get("unecer155")
            .and_then(|s| UneceR155Category::parse_str(s));
        let cwe_id = kv
            .get("cweid")
            .map(|s| format_cwe(s))
            .filter(|s| !s.is_empty());

        let (matched_controls, matched_goal, reduction) = match_controls_and_goals(
            &ThreatControlQuery {
                threat_name: &elem.name,
                threat_short: elem.short_id.as_deref(),
                target_asset: &target_asset,
                cwe: cwe_id.as_deref(),
                unece: unece_r155,
                explicit_ctrl: kv.get("controlname").map(String::as_str),
            },
            &controls,
            &goals,
        );
        let residual_risk = if !matched_controls.is_empty() || matched_goal.is_some() {
            risk_value.saturating_sub(reduction.max(1)).max(1)
        } else {
            risk_value
        };

        let label = match &elem.short_id {
            Some(s) => format!("[{s}] {}", elem.name),
            None => elem.name.clone(),
        };
        covered_assets.insert(target_asset.to_ascii_lowercase());
        threats.push(ThreatScenarioRow {
            id: format!("TS-{:03}", threats.len() + 1),
            element_id: elem.id.clone(),
            name: label,
            target_asset,
            stride,
            unece_r155,
            cwe_id,
            impact,
            overall_impact,
            attack_potential: ap,
            feasibility,
            risk_value,
            residual_risk,
            cal,
            treatment,
            controls: matched_controls,
            cyber_goal: matched_goal,
            linked_hazard,
            safety_asil,
            inferred: false,
            span: elem.span.clone(),
        });
    }

    // 2. `@Threat` metadata annotations on parts, ports, or actions.
    for ann in &graph.metadata_annotations {
        let short = ann.metaclass.rsplit("::").next().unwrap_or(&ann.metaclass);
        if !short.eq_ignore_ascii_case("Threat") {
            continue;
        }
        let kv = lower_keys(&ann.properties);
        let stride = kv
            .get("stride")
            .and_then(|s| StrideCategory::parse_str(s))
            .unwrap_or(StrideCategory::Tampering);
        let target_asset = kv
            .get("targetasset")
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| ann.target.short_name().to_string());
        let linked_hazard = kv.get("linkedhazard").cloned().filter(|s| !s.is_empty());
        let safety_asil = find_asset_asil(&target_asset).or_else(|| {
            linked_hazard.as_deref().and_then(|lh| {
                hara_rows
                    .iter()
                    .find(|h| {
                        h.event_name.eq_ignore_ascii_case(lh)
                            || h.event_short_id
                                .as_deref()
                                .is_some_and(|s| s.eq_ignore_ascii_case(lh))
                    })
                    .and_then(HaraRow::effective_asil)
            })
        });
        let mut safety = kv
            .get("safetyimpact")
            .and_then(|s| ImpactLevel::parse_str(s))
            .unwrap_or(ImpactLevel::Negligible);
        if let Some(a) = safety_asil {
            safety = safety.max(ImpactLevel::from_asil(a));
        }
        let impact = ImpactRating {
            safety,
            financial: kv
                .get("financialimpact")
                .and_then(|s| ImpactLevel::parse_str(s))
                .unwrap_or(ImpactLevel::Negligible),
            operational: kv
                .get("operationalimpact")
                .and_then(|s| ImpactLevel::parse_str(s))
                .unwrap_or(ImpactLevel::Negligible),
            privacy: kv
                .get("privacyimpact")
                .and_then(|s| ImpactLevel::parse_str(s))
                .unwrap_or(ImpactLevel::Negligible),
        };
        let overall_impact = impact.overall();
        let ap = parse_attack_potential_props(&kv).map(|p| p.total());
        let feasibility = ap
            .map(FeasibilityLevel::from_potential)
            .or_else(|| {
                kv.get("feasibility")
                    .and_then(|s| FeasibilityLevel::parse_str(s))
            })
            .unwrap_or(FeasibilityLevel::Medium);
        let risk_value = compute_risk_value(overall_impact, feasibility);
        let cal = compute_cal(overall_impact, feasibility);
        let treatment = kv
            .get("treatment")
            .and_then(|s| RiskTreatment::parse_str(s));
        let unece_r155 = kv
            .get("unecer155")
            .and_then(|s| UneceR155Category::parse_str(s));
        let cwe_id = kv
            .get("cweid")
            .map(|s| format_cwe(s))
            .filter(|s| !s.is_empty());

        let (matched_controls, matched_goal, reduction) = match_controls_and_goals(
            &ThreatControlQuery {
                threat_name: ann.target.short_name(),
                threat_short: None,
                target_asset: &target_asset,
                cwe: cwe_id.as_deref(),
                unece: unece_r155,
                explicit_ctrl: kv.get("controlname").map(String::as_str),
            },
            &controls,
            &goals,
        );
        let residual_risk = if !matched_controls.is_empty() || matched_goal.is_some() {
            risk_value.saturating_sub(reduction.max(1)).max(1)
        } else {
            risk_value
        };

        covered_assets.insert(target_asset.to_ascii_lowercase());
        threats.push(ThreatScenarioRow {
            id: format!("TS-{:03}", threats.len() + 1),
            element_id: ann.target.clone(),
            name: format!("{} @Threat({})", ann.target.short_name(), stride.label()),
            target_asset,
            stride,
            unece_r155,
            cwe_id,
            impact,
            overall_impact,
            attack_potential: ap,
            feasibility,
            risk_value,
            residual_risk,
            cal,
            treatment,
            controls: matched_controls,
            cyber_goal: matched_goal,
            linked_hazard,
            safety_asil,
            inferred: false,
            span: ann.span.clone(),
        });
    }

    // 3. Auto-infer baseline threats for uncovered entry-point / ASIL assets.
    for asset in &assets {
        let key = asset.name.to_ascii_lowercase();
        if covered_assets.contains(&key) {
            continue;
        }
        if !asset.entry_point && asset.linked_safety_asil.is_none_or(|a| a == AsilLevel::Qm) {
            continue;
        }
        let stride = if asset.entry_point {
            StrideCategory::Spoofing
        } else {
            StrideCategory::Tampering
        };
        let unece = if asset.entry_point {
            UneceR155Category::ExternalConnectivity435
        } else {
            UneceR155Category::VehicleDataCode436
        };
        let cwe = stride.default_cwe().to_string();
        let safety_impact = asset
            .linked_safety_asil
            .map(ImpactLevel::from_asil)
            .unwrap_or(ImpactLevel::Negligible);
        let impact = ImpactRating {
            safety: safety_impact,
            financial: ImpactLevel::Moderate,
            operational: ImpactLevel::Moderate,
            privacy: ImpactLevel::Negligible,
        };
        let overall = impact.overall();
        let feas = if asset.entry_point {
            FeasibilityLevel::High
        } else {
            FeasibilityLevel::Medium
        };
        let risk = compute_risk_value(overall, feas);
        let cal = compute_cal(overall, feas);
        threats.push(ThreatScenarioRow {
            id: format!("TS-{:03}", threats.len() + 1),
            element_id: asset.element_id.clone(),
            name: format!("Inferred {} on {}", stride.label(), asset.name),
            target_asset: asset.name.clone(),
            stride,
            unece_r155: Some(unece),
            cwe_id: Some(cwe),
            impact,
            overall_impact: overall,
            attack_potential: None,
            feasibility: feas,
            risk_value: risk,
            residual_risk: risk,
            cal,
            treatment: None,
            controls: Vec::new(),
            cyber_goal: None,
            linked_hazard: None,
            safety_asil: asset.linked_safety_asil,
            inferred: true,
            span: Span::default(),
        });
    }

    let max_risk = threats.iter().map(|t| t.risk_value).max().unwrap_or(0);
    let critical_high_count = threats.iter().filter(|t| t.risk_value >= 4).count();
    let unmitigated_high_count = threats
        .iter()
        .filter(|t| {
            t.residual_risk >= 4
                && !matches!(
                    t.treatment,
                    Some(RiskTreatment::Retain | RiskTreatment::Share)
                )
        })
        .count();
    let safety_linked_count = threats.iter().filter(|t| t.safety_asil.is_some()).count();

    TaraReport {
        assets,
        threats,
        max_risk,
        critical_high_count,
        unmitigated_high_count,
        safety_linked_count,
    }
}

struct ThreatControlQuery<'a> {
    threat_name: &'a str,
    threat_short: Option<&'a str>,
    target_asset: &'a str,
    cwe: Option<&'a str>,
    unece: Option<UneceR155Category>,
    explicit_ctrl: Option<&'a str>,
}

fn match_controls_and_goals(
    q: &ThreatControlQuery<'_>,
    controls: &[ControlRecord],
    goals: &[(String, Option<String>, Option<CalLevel>)],
) -> (Vec<String>, Option<String>, u8) {
    let mut matched = Vec::new();
    let mut max_red = 0u8;

    let eq_any = |cand: &str, needle: &str| {
        cand.eq_ignore_ascii_case(needle)
            || cand
                .rsplit("::")
                .next()
                .is_some_and(|s| s.eq_ignore_ascii_case(needle))
    };

    if let Some(ec) = q
        .explicit_ctrl
        .map(clean_value_token)
        .filter(|s| !s.is_empty())
    {
        matched.push(ec);
        max_red = max_red.max(2);
    }

    for c in controls {
        let by_threat = c.mitigated_threat.as_deref().is_some_and(|mt| {
            eq_any(mt, q.threat_name) || q.threat_short.is_some_and(|s| eq_any(mt, s))
        });
        let by_cwe = c
            .mitigated_cwe
            .as_deref()
            .is_some_and(|mc| q.cwe.is_some_and(|cw| mc.eq_ignore_ascii_case(cw)));
        let by_elem = c
            .target_elem
            .as_ref()
            .is_some_and(|id| eq_any(id.short_name(), q.target_asset));
        let by_unece = c.unece.is_some() && c.unece == q.unece;
        if by_threat || by_cwe || by_elem || by_unece {
            if !matched.contains(&c.mechanism) {
                matched.push(c.mechanism.clone());
            }
            max_red = max_red.max(c.risk_reduction);
        }
    }

    let matched_goal = goals
        .iter()
        .find(|(_, mt, _)| {
            mt.as_deref().is_some_and(|m| {
                eq_any(m, q.threat_name) || q.threat_short.is_some_and(|s| eq_any(m, s))
            })
        })
        .map(|(lbl, _, _)| lbl.clone());

    (matched, matched_goal, max_red)
}

/// Derives MITRE CWE Attack Trees and discovers multi-hop architectural attack paths.
pub fn generate_attack_paths(graph: &DefinitionGraph) -> AttackPathReport {
    let tara = generate_tara(graph);
    let controls = collect_controls(graph);
    let mut trees = Vec::new();
    let mut seq = 0usize;

    // 1. Collect `@AttackVector` annotations keyed by parent element.
    let mut vectors_by_parent: BTreeMap<String, Vec<AttackTreeNode>> = BTreeMap::new();
    for ann in &graph.metadata_annotations {
        let short = ann.metaclass.rsplit("::").next().unwrap_or(&ann.metaclass);
        if !short.eq_ignore_ascii_case("AttackVector") {
            continue;
        }
        let kv = lower_keys(&ann.properties);
        let cwe = kv
            .get("cweid")
            .map(|s| format_cwe(s))
            .filter(|s| !s.is_empty());
        let ap = parse_attack_potential_props(&kv).map(|p| p.total());
        let feas = ap.map(FeasibilityLevel::from_potential);
        let mitigated_by = kv
            .get("mitigatedby")
            .cloned()
            .filter(|s| !s.is_empty())
            .or_else(|| {
                cwe.as_deref().and_then(|cw| {
                    controls
                        .iter()
                        .find(|c| c.mitigated_cwe.as_deref() == Some(cw))
                        .map(|c| c.mechanism.clone())
                })
            });
        let desc = kv
            .get("description")
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| ann.target.short_name().to_string());

        seq += 1;
        let step_node = AttackTreeNode {
            id: format!("STEP_{seq}"),
            label: desc,
            kind: AttackTreeNodeKind::Step,
            element_id: Some(ann.target.clone()),
            cwe_id: cwe,
            attack_potential: ap,
            feasibility: feas,
            mitigated_by,
            children: Vec::new(),
        };
        let parent_key = ann.target.short_name().to_ascii_lowercase();
        vectors_by_parent
            .entry(parent_key)
            .or_default()
            .push(step_node);
    }

    // 2. Discover multi-hop paths across `ConnectionEdge`s from entry points to critical assets.
    let multi_hop_paths = discover_multi_hop_paths(graph, &tara, &controls, &vectors_by_parent);

    // 3. Build an `AttackTree` per non-inferred (or critical) threat scenario.
    for th in &tara.threats {
        let mut children = Vec::new();

        // Include explicit `#attackPath` elements referencing this threat.
        for elem in graph.generic_elements.values() {
            let is_ap = elem
                .type_ref
                .as_ref()
                .is_some_and(|t| t.short_name().eq_ignore_ascii_case("AttackPath"))
                || has_ann(graph, &elem.id, "attackPath")
                || elem
                    .custom_keywords
                    .iter()
                    .any(|k| k.eq_ignore_ascii_case("attackPath"));
            if !is_ap {
                continue;
            }
            let kv = elem_member_kv(elem);
            let matches_th = kv.get("targetthreat").is_some_and(|tt| {
                let c = tt.rsplit("::").next().unwrap_or(tt);
                th.name.eq_ignore_ascii_case(c)
                    || th.name.contains(c)
                    || th.id.eq_ignore_ascii_case(c)
            });
            if !matches_th {
                continue;
            }
            let gate = if kv.get("gate").is_some_and(|g| {
                g.rsplit("::")
                    .next()
                    .unwrap_or(g)
                    .eq_ignore_ascii_case("AND")
            }) {
                AttackTreeGateKind::And
            } else {
                AttackTreeGateKind::Or
            };
            let cwe = kv
                .get("cweid")
                .map(|s| format_cwe(s))
                .or_else(|| th.cwe_id.clone());
            let mit = kv.get("mitigatedby").cloned();
            let mut ap_steps = vectors_by_parent
                .get(&elem.name.to_ascii_lowercase())
                .cloned()
                .unwrap_or_default();
            if ap_steps.is_empty() {
                seq += 1;
                ap_steps.push(AttackTreeNode {
                    id: format!("STEP_{seq}"),
                    label: kv
                        .get("stepssummary")
                        .cloned()
                        .unwrap_or_else(|| elem.name.clone()),
                    kind: AttackTreeNodeKind::Step,
                    element_id: Some(elem.id.clone()),
                    cwe_id: cwe.clone(),
                    attack_potential: th.attack_potential,
                    feasibility: Some(th.feasibility),
                    mitigated_by: mit.clone().or_else(|| th.controls.first().cloned()),
                    children: Vec::new(),
                });
            }
            if ap_steps.len() == 1 {
                children.push(ap_steps.remove(0));
            } else {
                seq += 1;
                children.push(AttackTreeNode {
                    id: format!("AGATE_{seq}"),
                    label: format!("{} ({})", elem.name, gate.label()),
                    kind: AttackTreeNodeKind::Gate(gate),
                    element_id: Some(elem.id.clone()),
                    cwe_id: cwe,
                    attack_potential: None,
                    feasibility: None,
                    mitigated_by: mit,
                    children: ap_steps,
                });
            }
        }

        // Attach multi-hop architectural paths targeting this asset as `AND` chains.
        for path in &multi_hop_paths {
            if !path.target_asset.eq_ignore_ascii_case(&th.target_asset) {
                continue;
            }
            seq += 1;
            let hop_nodes: Vec<AttackTreeNode> = path
                .hops
                .iter()
                .enumerate()
                .map(|(hi, hop)| {
                    seq += 1;
                    let cwe = path
                        .cwe_hints
                        .get(hi)
                        .cloned()
                        .or_else(|| th.cwe_id.clone());
                    let mit = controls
                        .iter()
                        .find(|c| {
                            c.target_elem
                                .as_ref()
                                .is_some_and(|e| e.short_name().eq_ignore_ascii_case(hop))
                        })
                        .map(|c| c.mechanism.clone());
                    AttackTreeNode {
                        id: format!("HOP_{seq}"),
                        label: format!("Compromise {hop}"),
                        kind: AttackTreeNodeKind::Step,
                        element_id: Some(ElementId::new(hop)),
                        cwe_id: cwe,
                        attack_potential: Some(
                            path.estimated_feasibility.default_potential()
                                / (path.hops.len().max(1) as u8),
                        ),
                        feasibility: Some(path.estimated_feasibility),
                        mitigated_by: mit,
                        children: Vec::new(),
                    }
                })
                .collect();
            children.push(AttackTreeNode {
                id: format!("PATH_{seq}"),
                label: format!("{} -> {} (AND)", path.entry_asset, path.target_asset),
                kind: AttackTreeNodeKind::Gate(AttackTreeGateKind::And),
                element_id: None,
                cwe_id: path.cwe_hints.first().cloned(),
                attack_potential: None,
                feasibility: Some(path.estimated_feasibility),
                mitigated_by: (!path.mitigated_by.is_empty()).then(|| path.mitigated_by.join(", ")),
                children: hop_nodes,
            });
        }

        // Attach `@AttackVector` annotations targeting this threat's asset directly.
        if let Some(asset_steps) = vectors_by_parent.get(&th.target_asset.to_ascii_lowercase()) {
            children.extend(asset_steps.clone());
        }

        if children.is_empty() {
            seq += 1;
            children.push(AttackTreeNode {
                id: format!("STEP_{seq}"),
                label: format!("Exploit {} on {}", th.stride.label(), th.target_asset),
                kind: AttackTreeNodeKind::Step,
                element_id: Some(th.element_id.clone()),
                cwe_id: th
                    .cwe_id
                    .clone()
                    .or_else(|| Some(th.stride.default_cwe().to_string())),
                attack_potential: th.attack_potential,
                feasibility: Some(th.feasibility),
                mitigated_by: th.controls.first().cloned(),
                children: Vec::new(),
            });
        }

        seq += 1;
        let top_gate =
            if children.len() == 1 && matches!(children[0].kind, AttackTreeNodeKind::Gate(_)) {
                let mut single = children.remove(0);
                single.kind = AttackTreeNodeKind::Goal;
                single.label = th.name.clone();
                single.element_id = Some(th.element_id.clone());
                single
            } else {
                seq += 1;
                let or_gate = AttackTreeNode {
                    id: format!("AGATE_{seq}"),
                    label: "OR".to_string(),
                    kind: AttackTreeNodeKind::Gate(AttackTreeGateKind::Or),
                    element_id: Some(th.element_id.clone()),
                    cwe_id: th.cwe_id.clone(),
                    attack_potential: None,
                    feasibility: None,
                    mitigated_by: None,
                    children,
                };
                AttackTreeNode {
                    id: format!("GOAL_{seq}"),
                    label: th.name.clone(),
                    kind: AttackTreeNodeKind::Goal,
                    element_id: Some(th.element_id.clone()),
                    cwe_id: th.cwe_id.clone(),
                    attack_potential: th.attack_potential,
                    feasibility: Some(th.feasibility),
                    mitigated_by: (!th.controls.is_empty()).then(|| th.controls.join(", ")),
                    children: vec![or_gate],
                }
            };

        let mut root = top_gate;
        let best_ap = propagate_attack_potential(&mut root).or(th.attack_potential);
        let overall_feas = best_ap
            .map(FeasibilityLevel::from_potential)
            .unwrap_or(th.feasibility);
        let (step_count, unmitigated_steps) = count_steps(&root);

        trees.push(AttackTree {
            id: th.element_id.clone(),
            title: th.name.clone(),
            target_asset: th.target_asset.clone(),
            root,
            best_attack_potential: best_ap,
            overall_feasibility: overall_feas,
            step_count,
            unmitigated_steps,
        });
    }

    AttackPathReport {
        trees,
        multi_hop_paths,
    }
}

fn discover_multi_hop_paths(
    graph: &DefinitionGraph,
    tara: &TaraReport,
    controls: &[ControlRecord],
    vectors: &BTreeMap<String, Vec<AttackTreeNode>>,
) -> Vec<DiscoveredMultiHopPath> {
    let mut adj: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut display_names: BTreeMap<String, String> = BTreeMap::new();

    for a in &tara.assets {
        display_names.insert(a.name.to_ascii_lowercase(), a.name.clone());
    }

    for conn in &graph.connections {
        let src = conn
            .source_path
            .split('.')
            .next()
            .map(str::trim)
            .unwrap_or("");
        let dst = conn
            .target_path
            .split('.')
            .next()
            .map(str::trim)
            .unwrap_or("");
        if src.is_empty() || dst.is_empty() || src.eq_ignore_ascii_case(dst) {
            continue;
        }
        let s_low = src.to_ascii_lowercase();
        let d_low = dst.to_ascii_lowercase();
        display_names
            .entry(s_low.clone())
            .or_insert_with(|| src.to_string());
        display_names
            .entry(d_low.clone())
            .or_insert_with(|| dst.to_string());
        adj.entry(s_low.clone()).or_default().push(d_low.clone());
        adj.entry(d_low).or_default().push(s_low);
    }

    let entries: Vec<String> = tara
        .assets
        .iter()
        .filter(|a| a.entry_point)
        .map(|a| a.name.to_ascii_lowercase())
        .collect();
    let targets: Vec<String> = tara
        .assets
        .iter()
        .filter(|a| !a.entry_point && (a.linked_safety_asil.is_some() || !a.inferred))
        .map(|a| a.name.to_ascii_lowercase())
        .collect();

    let mut out = Vec::new();
    for entry in &entries {
        for tgt in &targets {
            if entry == tgt {
                continue;
            }
            if let Some(raw_path) = bfs_shortest_path(&adj, entry, tgt, 6) {
                let hops: Vec<String> = raw_path
                    .iter()
                    .map(|k| display_names.get(k).cloned().unwrap_or_else(|| k.clone()))
                    .collect();
                let mut cwe_hints = Vec::new();
                let mut mit = Vec::new();
                for k in &raw_path {
                    if let Some(vs) = vectors.get(k) {
                        for v in vs {
                            if let Some(ref c) = v.cwe_id {
                                cwe_hints.push(c.clone());
                            }
                        }
                    }
                    for c in controls {
                        if c.target_elem
                            .as_ref()
                            .is_some_and(|e| e.short_name().eq_ignore_ascii_case(k))
                            && !mit.contains(&c.mechanism)
                        {
                            mit.push(c.mechanism.clone());
                        }
                    }
                }
                let base_ap = (raw_path.len() as u8) * 5 + if mit.is_empty() { 0 } else { 10 };
                out.push(DiscoveredMultiHopPath {
                    id: format!("PATH-{:02}", out.len() + 1),
                    entry_asset: hops.first().cloned().unwrap_or_default(),
                    target_asset: hops.last().cloned().unwrap_or_default(),
                    hops,
                    cwe_hints,
                    estimated_feasibility: FeasibilityLevel::from_potential(base_ap),
                    mitigated_by: mit,
                });
            }
        }
    }
    out
}

fn bfs_shortest_path(
    adj: &BTreeMap<String, Vec<String>>,
    start: &str,
    goal: &str,
    max_hops: usize,
) -> Option<Vec<String>> {
    let mut queue = VecDeque::new();
    let mut visited = BTreeSet::new();
    queue.push_back(vec![start.to_string()]);
    visited.insert(start.to_string());

    while let Some(path) = queue.pop_front() {
        let cur = path.last()?;
        if cur == goal {
            return Some(path);
        }
        if path.len() >= max_hops {
            continue;
        }
        if let Some(nexts) = adj.get(cur) {
            for nx in nexts {
                if visited.insert(nx.clone()) {
                    let mut np = path.clone();
                    np.push(nx.clone());
                    queue.push_back(np);
                }
            }
        }
    }
    None
}

fn propagate_attack_potential(node: &mut AttackTreeNode) -> Option<u8> {
    match node.kind {
        AttackTreeNodeKind::Step => node
            .attack_potential
            .or_else(|| node.feasibility.map(FeasibilityLevel::default_potential)),
        AttackTreeNodeKind::Gate(AttackTreeGateKind::Or) | AttackTreeNodeKind::Goal => {
            let child_aps: Vec<u8> = node
                .children
                .iter_mut()
                .filter_map(propagate_attack_potential)
                .collect();
            let best = child_aps.into_iter().min();
            if let Some(b) = best {
                node.attack_potential = Some(b);
                node.feasibility = Some(FeasibilityLevel::from_potential(b));
            }
            best
        }
        AttackTreeNodeKind::Gate(AttackTreeGateKind::And) => {
            let child_aps: Vec<Option<u8>> = node
                .children
                .iter_mut()
                .map(propagate_attack_potential)
                .collect();
            if child_aps.is_empty() || child_aps.iter().any(Option::is_none) {
                return None;
            }
            let sum: u8 = child_aps
                .into_iter()
                .flatten()
                .fold(0u8, u8::saturating_add);
            node.attack_potential = Some(sum);
            node.feasibility = Some(FeasibilityLevel::from_potential(sum));
            Some(sum)
        }
    }
}

fn count_steps(node: &AttackTreeNode) -> (usize, usize) {
    match node.kind {
        AttackTreeNodeKind::Step => {
            let unmit = usize::from(node.mitigated_by.is_none());
            (1, unmit)
        }
        _ => node.children.iter().fold((0, 0), |(t, u), ch| {
            let (ct, cu) = count_steps(ch);
            (t + ct, u + cu)
        }),
    }
}

/// Runs normative ISO/SAE 21434 cybersecurity lint rules over the parsed workspace graph.
pub fn run_iso21434_lint(graph: &DefinitionGraph) -> Vec<DiagnosticItem> {
    if !workspace_uses_iso21434(graph) {
        return Vec::new();
    }
    let tara = generate_tara(graph);
    let mut diags = Vec::new();

    for th in &tara.threats {
        if th.inferred {
            continue;
        }
        if th.risk_value >= 4
            && !matches!(
                th.treatment,
                Some(RiskTreatment::Retain | RiskTreatment::Share)
            )
            && th.controls.is_empty()
            && th.cyber_goal.is_none()
        {
            diags.push(DiagnosticItem {
                severity: DiagnosticSeverity::Error,
                message: format!(
                    "ISO 21434 Clause 15: High-risk threat `{}` (Risk {}/5 on `{}`) has no mitigating @CyberControl or CybersecurityGoal",
                    th.name, th.risk_value, th.target_asset
                ),
                span: th.span.clone(),
                rule: Some("iso21434-unmitigated-high-risk".to_string()),
                is_lint: true,
                fixes: Vec::new(),
            });
        }
        if th.treatment.is_none() {
            diags.push(DiagnosticItem {
                severity: DiagnosticSeverity::Warning,
                message: format!(
                    "ISO 21434 §15.8: Threat `{}` is missing a risk treatment decision (Avoid/Reduce/Share/Retain)",
                    th.name
                ),
                span: th.span.clone(),
                rule: Some("iso21434-missing-treatment".to_string()),
                is_lint: true,
                fixes: Vec::new(),
            });
        }
        if th.unece_r155.is_none() && th.cwe_id.is_none() {
            diags.push(DiagnosticItem {
                severity: DiagnosticSeverity::Warning,
                message: format!(
                    "ISO 21434 / UNECE R155: Threat `{}` lacks both UNECE R155 Annex 5 category and MITRE CWE identifier",
                    th.name
                ),
                span: th.span.clone(),
                rule: Some("iso21434-missing-cwe-or-r155".to_string()),
                is_lint: true,
                fixes: Vec::new(),
            });
        }
    }

    for asset in &tara.assets {
        if asset.linked_safety_asil.is_some_and(|a| a >= AsilLevel::B) {
            let asset_threats: Vec<&ThreatScenarioRow> = tara
                .threats
                .iter()
                .filter(|t| {
                    !t.inferred
                        && (t.target_asset.eq_ignore_ascii_case(&asset.name)
                            || t.element_id == asset.element_id)
                })
                .collect();
            if !asset_threats.is_empty()
                && asset_threats
                    .iter()
                    .all(|t| t.impact.safety == ImpactLevel::Negligible)
            {
                diags.push(DiagnosticItem {
                    severity: DiagnosticSeverity::Warning,
                    message: format!(
                        "ISO 21434 / ISO 26262 bridge: Safety-critical asset `{}` ({}) has cybersecurity threats with Negligible safety impact",
                        asset.name,
                        asset.linked_safety_asil.unwrap().short_label()
                    ),
                    span: Span::default(),
                    rule: Some("iso21434-unlinked-safety-damage".to_string()),
                    is_lint: true,
                    fixes: Vec::new(),
                });
            }
        }
    }

    diags
}

/// Builds the combined UNECE R155 Annex 5 coverage + ISO 21434 compliance report.
pub fn generate_compliance_report(graph: &DefinitionGraph) -> Iso21434ComplianceReport {
    let uses = workspace_uses_iso21434(graph);
    let tara = generate_tara(graph);
    let lint_diags = run_iso21434_lint(graph);

    let mut unece_coverage = Vec::new();
    let mut categories_addressed = 0usize;
    let mut categories_mitigated = 0usize;

    for cat in UneceR155Category::ALL {
        let matching: Vec<&ThreatScenarioRow> = tara
            .threats
            .iter()
            .filter(|t| t.unece_r155 == Some(cat))
            .collect();
        let threat_count = matching.len();
        let mitigated_count = matching
            .iter()
            .filter(|t| {
                !t.controls.is_empty()
                    || t.cyber_goal.is_some()
                    || matches!(
                        t.treatment,
                        Some(RiskTreatment::Retain | RiskTreatment::Share)
                    )
            })
            .count();
        let max_risk = matching.iter().map(|t| t.risk_value).max().unwrap_or(0);
        let status = if threat_count == 0 {
            "Not Addressed"
        } else if mitigated_count == threat_count {
            "Mitigated"
        } else {
            "Exposed"
        };
        if threat_count > 0 {
            categories_addressed += 1;
        }
        if threat_count > 0 && mitigated_count == threat_count {
            categories_mitigated += 1;
        }
        unece_coverage.push(UneceR155CoverageRow {
            category: cat,
            code: cat.code().to_string(),
            title: cat.title().to_string(),
            threat_count,
            mitigated_count,
            max_risk,
            status: status.to_string(),
        });
    }

    let compliance_pct = if tara.threats.is_empty() {
        0
    } else {
        let error_penalty = lint_diags
            .iter()
            .filter(|d| matches!(d.severity, DiagnosticSeverity::Error))
            .count()
            * 20;
        let warn_penalty = lint_diags
            .iter()
            .filter(|d| matches!(d.severity, DiagnosticSeverity::Warning))
            .count()
            * 5;
        let base = ((categories_addressed * 100) / UneceR155Category::ALL.len()).min(100);
        base.saturating_sub(error_penalty + warn_penalty) as u8
    };

    let findings = lint_diags
        .into_iter()
        .map(|d| Iso21434Finding {
            rule: d.rule.unwrap_or_else(|| "iso21434".to_string()),
            severity: format!("{:?}", d.severity),
            message: d.message,
            element_id: None,
            file: d.span.file,
            line: d.span.start,
        })
        .collect();

    Iso21434ComplianceReport {
        uses_iso21434: uses,
        unece_coverage,
        categories_addressed,
        categories_mitigated,
        compliance_pct,
        findings,
    }
}

// --- Formatters & Exporters ---

fn csv_escape(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// Formats TARA threats as RFC 4180 CSV.
pub fn format_tara_csv(report: &TaraReport) -> String {
    let mut out = String::from(
        "ID,Threat,Asset,STRIDE,UNECE_R155,CWE,Safety,Financial,Operational,Privacy,OverallImpact,AttackPotential,Feasibility,RiskValue,ResidualRisk,CAL,Treatment,Controls,CyberGoal,SafetyASIL,Inferred\n",
    );
    for t in &report.threats {
        let cols = [
            t.id.clone(),
            t.name.clone(),
            t.target_asset.clone(),
            t.stride.label().to_string(),
            t.unece_r155.map_or(String::new(), |u| u.code().to_string()),
            t.cwe_id.clone().unwrap_or_default(),
            t.impact.safety.label().to_string(),
            t.impact.financial.label().to_string(),
            t.impact.operational.label().to_string(),
            t.impact.privacy.label().to_string(),
            t.overall_impact.label().to_string(),
            t.attack_potential.map_or(String::new(), |a| a.to_string()),
            t.feasibility.label().to_string(),
            t.risk_value.to_string(),
            t.residual_risk.to_string(),
            t.cal.label().to_string(),
            t.treatment
                .map_or(String::new(), |tr| tr.label().to_string()),
            t.controls.join("; "),
            t.cyber_goal.clone().unwrap_or_default(),
            t.safety_asil
                .map_or(String::new(), |a| a.short_label().to_string()),
            if t.inferred { "yes" } else { "no" }.to_string(),
        ];
        let esc: Vec<String> = cols.iter().map(|c| csv_escape(c)).collect();
        out.push_str(&esc.join(","));
        out.push('\n');
    }
    out
}

/// Formats TARA matrix as Markdown table.
pub fn format_tara_markdown(report: &TaraReport) -> String {
    let mut out = String::from(
        "| ID | Threat | Asset | STRIDE | R155 | CWE | S/F/O/P | AP | Feasibility | Risk | Res. Risk | CAL | Treatment | Controls |\n\
         |---|---|---|---|---|---|---|---:|---|---:|---:|---|---|---|\n",
    );
    let esc = |s: &str| s.replace('|', "\\|").replace('\n', " ");
    for t in &report.threats {
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |\n",
            t.id,
            esc(&t.name),
            esc(&t.target_asset),
            t.stride.short_code(),
            t.unece_r155.map_or("—", |u| u.code()),
            t.cwe_id.as_deref().unwrap_or("—"),
            t.impact.compact_label(),
            t.attack_potential
                .map_or("—".to_string(), |a| a.to_string()),
            t.feasibility.label(),
            t.risk_value,
            t.residual_risk,
            t.cal.label(),
            t.treatment.map_or("—", |tr| tr.label()),
            if t.controls.is_empty() {
                "—".to_string()
            } else {
                esc(&t.controls.join(", "))
            }
        ));
    }
    out
}

/// Formats one Attack Tree as Mermaid `flowchart TD`.
pub fn format_attack_tree_mermaid(tree: &AttackTree) -> String {
    let mut out = String::from("flowchart TD\n");
    fn walk(n: &AttackTreeNode, out: &mut String) {
        let safe = |s: &str| s.replace('"', "'");
        let suffix = match (&n.cwe_id, n.feasibility) {
            (Some(c), Some(f)) => format!(" [{c} · {}]", f.label()),
            (Some(c), None) => format!(" [{c}]"),
            (None, Some(f)) => format!(" [{}]", f.label()),
            (None, None) => String::new(),
        };
        match n.kind {
            AttackTreeNodeKind::Goal => {
                out.push_str(&format!("    {}[[\"{}{suffix}\"]]\n", n.id, safe(&n.label)));
            }
            AttackTreeNodeKind::Gate(AttackTreeGateKind::And) => {
                out.push_str(&format!("    {}{{\"{} (AND)\"}}\n", n.id, safe(&n.label)));
            }
            AttackTreeNodeKind::Gate(AttackTreeGateKind::Or) => {
                out.push_str(&format!("    {}((\"{} (OR)\"))\n", n.id, safe(&n.label)));
            }
            AttackTreeNodeKind::Step => {
                out.push_str(&format!("    {}(\"{}{suffix}\")\n", n.id, safe(&n.label)));
            }
        }
        for ch in &n.children {
            out.push_str(&format!("    {} --> {}\n", ch.id, n.id));
            walk(ch, out);
        }
    }
    walk(&tree.root, &mut out);
    out
}

/// Formats one Attack Tree as a vector SVG diagram.
pub fn format_attack_tree_svg(tree: &AttackTree) -> String {
    struct Placed<'a> {
        node: &'a AttackTreeNode,
        x: f64,
        y: f64,
        parent: Option<(f64, f64)>,
    }
    const LEAF_W: f64 = 186.0;
    const LEVEL_H: f64 = 108.0;

    fn sub_w(n: &AttackTreeNode) -> f64 {
        if n.children.is_empty() {
            LEAF_W
        } else {
            n.children.iter().map(sub_w).sum::<f64>().max(LEAF_W)
        }
    }

    fn place<'a>(
        n: &'a AttackTreeNode,
        left: f64,
        depth: usize,
        parent: Option<(f64, f64)>,
        out: &mut Vec<Placed<'a>>,
    ) {
        let w = sub_w(n);
        let cx = left + w * 0.5;
        let cy = 84.0 + (depth as f64) * LEVEL_H;
        out.push(Placed {
            node: n,
            x: cx,
            y: cy,
            parent,
        });
        let cw_sum: f64 = n.children.iter().map(sub_w).sum();
        let mut cursor = left + (w - cw_sum) * 0.5;
        for ch in &n.children {
            let cw = sub_w(ch);
            place(ch, cursor, depth + 1, Some((cx, cy)), out);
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
    let total_w = sub_w(&tree.root).max(520.0) + 80.0;
    place(&tree.root, 40.0, 0, None, &mut placed);
    let max_y = placed.iter().map(|p| p.y).fold(200.0f64, f64::max) + 90.0;

    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{total_w:.0}\" height=\"{max_y:.0}\" viewBox=\"0 0 {total_w:.0} {max_y:.0}\">\n\
         <rect width=\"100%\" height=\"100%\" fill=\"#0f141e\"/>\n\
         <text x=\"24\" y=\"28\" fill=\"#f0f6fc\" font-family=\"sans-serif\" font-size=\"14\" font-weight=\"bold\">Attack Tree: {}</text>\n\
         <text x=\"24\" y=\"48\" fill=\"#9fb0c7\" font-family=\"sans-serif\" font-size=\"11\">Target: {} | Overall Feasibility: {} | Steps: {} | Unmitigated: {}</text>\n",
        xml_esc(&tree.title),
        xml_esc(&tree.target_asset),
        tree.overall_feasibility.label(),
        tree.step_count,
        tree.unmitigated_steps,
    );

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
        let lbl: String = p.node.label.chars().take(26).collect();
        let stroke = match p.node.kind {
            AttackTreeNodeKind::Goal => "#e8544c",
            AttackTreeNodeKind::Gate(AttackTreeGateKind::And) => "#58a6ff",
            AttackTreeNodeKind::Gate(AttackTreeGateKind::Or) => "#d2a8ff",
            AttackTreeNodeKind::Step => {
                if p.node.mitigated_by.is_some() {
                    "#48b068"
                } else {
                    "#e89e34"
                }
            }
        };
        out.push_str(&format!(
            "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"168\" height=\"44\" rx=\"6\" fill=\"#1b2536\" stroke=\"{stroke}\" stroke-width=\"2\"/>\n\
             <text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" fill=\"#f0f6fc\" font-family=\"sans-serif\" font-size=\"10.5\" font-weight=\"bold\">{}</text>\n",
            p.x - 84.0,
            p.y - 22.0,
            p.x,
            p.y - 3.0,
            xml_esc(&lbl),
        ));
        let sub = match (&p.node.cwe_id, p.node.feasibility, &p.node.mitigated_by) {
            (Some(c), _, Some(m)) => format!("{c} · Mitigated: {m}"),
            (Some(c), Some(f), None) => format!("{c} · {}", f.label()),
            (None, Some(f), _) => f.label().to_string(),
            _ => String::new(),
        };
        if !sub.is_empty() {
            let s_short: String = sub.chars().take(28).collect();
            out.push_str(&format!(
                "<text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" fill=\"#9fb0c7\" font-family=\"sans-serif\" font-size=\"9\">{}</text>\n",
                p.x,
                p.y + 13.0,
                xml_esc(&s_short),
            ));
        }
    }

    out.push_str("</svg>\n");
    out
}

/// Formats UNECE R155 / ISO 21434 compliance summary as Markdown.
pub fn format_compliance_markdown(rep: &Iso21434ComplianceReport) -> String {
    let mut out = format!(
        "## ISO/SAE 21434 & UNECE R155 Compliance Summary\n\n\
         - **UNECE R155 Categories Addressed:** {}/7 ({} mitigated)\n\
         - **Compliance Score:** {}%\n\
         - **Findings:** {}\n\n\
         | Code | UNECE R155 Annex 5 Category | Threats | Mitigated | Max Risk | Status |\n\
         |---|---|---:|---:|---:|---|\n",
        rep.categories_addressed,
        rep.categories_mitigated,
        rep.compliance_pct,
        rep.findings.len(),
    );
    for c in &rep.unece_coverage {
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} |\n",
            c.code, c.title, c.threat_count, c.mitigated_count, c.max_risk, c.status
        ));
    }
    if !rep.findings.is_empty() {
        out.push_str("\n### Normative Findings\n\n");
        for f in &rep.findings {
            out.push_str(&format!(
                "- **[{}] `{}`:** {}\n",
                f.severity, f.rule, f.message
            ));
        }
    }
    out
}
