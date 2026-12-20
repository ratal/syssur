use super::*;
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
