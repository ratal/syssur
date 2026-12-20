use super::*;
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
