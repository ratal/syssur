use super::*;
/// Engineering discipline bucket displayed in the MBPLE Configuration Matrix.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum VariationDiscipline {
    Architecture,
    Behavior,
    Requirements,
    SafetyCyber,
    Parameters,
}

impl VariationDiscipline {
    pub const fn all() -> &'static [Self] {
        &[
            Self::Architecture,
            Self::Behavior,
            Self::Requirements,
            Self::SafetyCyber,
            Self::Parameters,
        ]
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Architecture => "architecture",
            Self::Behavior => "behavior",
            Self::Requirements => "requirements",
            Self::SafetyCyber => "safety_cyber",
            Self::Parameters => "parameters",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Architecture => "Architecture",
            Self::Behavior => "Behavior",
            Self::Requirements => "Requirements",
            Self::SafetyCyber => "Safety & Cyber",
            Self::Parameters => "Parameters",
        }
    }

    pub(super) fn from_metadata(raw: &str) -> Option<Self> {
        let low = clean_value_token(raw).to_ascii_lowercase();
        if low.contains("behav") || low.contains("action") || low.contains("state") {
            Some(Self::Behavior)
        } else if low.contains("req") {
            Some(Self::Requirements)
        } else if low.contains("safe")
            || low.contains("cyber")
            || low.contains("hara")
            || low.contains("tara")
            || low.contains("asil")
        {
            Some(Self::SafetyCyber)
        } else if low.contains("param") || low.contains("attr") {
            Some(Self::Parameters)
        } else if low.contains("arch") || low.contains("struct") || low.contains("part") {
            Some(Self::Architecture)
        } else {
            None
        }
    }
}

/// One selectable variant inside a `VariationPoint`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VariantOption {
    pub id: ElementId,
    pub name: String,
    pub type_name: Option<String>,
    pub value_expr: Option<String>,
    pub doc: Option<String>,
    #[serde(default)]
    pub attributes: BTreeMap<String, String>,
    #[serde(default)]
    pub safety_level: Option<String>,
    pub span: Span,
}

/// Extracted SysML v2 `variation` point with its candidate `variant` choices.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VariationPoint {
    pub id: ElementId,
    pub qualified_name: String,
    pub name: String,
    pub owner_context: String,
    pub discipline: VariationDiscipline,
    pub is_definition: bool,
    pub type_name: Option<String>,
    pub min_select: usize,
    pub max_select: Option<usize>,
    pub variants: Vec<VariantOption>,
    pub doc: Option<String>,
    pub span: Span,
}

/// Classification of an inter-variation constraint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VariabilityConstraintKind {
    Requires,
    Excludes,
    AssertExpression,
}

impl VariabilityConstraintKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Requires => "@Requires",
            Self::Excludes => "@Excludes",
            Self::AssertExpression => "assert constraint",
        }
    }
}

/// Cross-point variability rule extracted from `@Requires`, `@Excludes`, or `assert constraint`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VariabilityConstraint {
    pub id: String,
    pub name: String,
    pub kind: VariabilityConstraintKind,
    pub expression: String,
    pub source_element: ElementId,
    pub file: String,
    pub rationale: Option<String>,
    pub span: Span,
}

/// Named vehicle / system configuration found in the SysML v2 workspace.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamedConfiguration {
    pub id: ElementId,
    pub name: String,
    pub base_def: Option<String>,
    pub doc: Option<String>,
    pub selections: BTreeMap<String, String>,
    pub span: Span,
}

/// Complete extracted product line variability model.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VariabilityModel {
    pub points: Vec<VariationPoint>,
    pub constraints: Vec<VariabilityConstraint>,
    pub configurations: Vec<NamedConfiguration>,
}

/// Variant option blocked by one or more active selections/constraints.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockedChoice {
    pub point_name: String,
    pub variant_name: String,
    pub reasons: Vec<String>,
    pub conflicting_constraints: Vec<String>,
}

/// Evaluation verdict for one constraint under a (partial or complete) configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConstraintEvalStatus {
    Satisfied,
    Violated,
    Undecided,
}

impl ConstraintEvalStatus {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Satisfied => "Satisfied",
            Self::Violated => "Violated",
            Self::Undecided => "Undecided",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConstraintEvalOutcome {
    pub id: String,
    pub name: String,
    pub kind: VariabilityConstraintKind,
    pub expression: String,
    pub status: ConstraintEvalStatus,
    pub rationale: Option<String>,
}

/// Full real-time CSP/SAT evaluation report for the current selections.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigurationEvalResult {
    pub is_consistent: bool,
    pub is_complete: bool,
    pub outcomes: Vec<ConstraintEvalOutcome>,
    pub blocked_choices: Vec<BlockedChoice>,
    pub witness_completion: BTreeMap<String, String>,
    pub unsat_core: Vec<String>,
}

/// Native Z3 + interval verification report for a configuration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Z3VariabilityCheckResult {
    pub z3_available: bool,
    pub engine: String,
    pub z3_version: Option<String>,
    pub sat_status: String,
    pub witness: BTreeMap<String, String>,
    pub unsat_reasons: Vec<String>,
    pub smt_report: Option<crate::eval::SmtVerifyResponse>,
}
