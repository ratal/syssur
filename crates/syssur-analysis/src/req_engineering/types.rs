use super::*;
/// Active requirement numbering scheme resolved from `@IdScheme` or package domain context.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdSchemeConfig {
    pub prefix: String,
    pub pad_width: usize,
    pub separator: String,
    pub hierarchical: bool,
}

impl Default for IdSchemeConfig {
    fn default() -> Self {
        Self {
            prefix: "REQ".to_string(),
            pad_width: 3,
            separator: "-".to_string(),
            hierarchical: true,
        }
    }
}

/// Uniqueness state of a requirement's `short_id`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IdUniquenessStatus {
    Unique,
    Duplicate,
    Missing,
}

impl IdUniquenessStatus {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Unique => "Unique",
            Self::Duplicate => "Duplicate",
            Self::Missing => "Missing",
        }
    }
}

/// Group of requirements sharing the same duplicate `short_id`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DuplicateIdGroup {
    pub short_id: String,
    pub requirement_ids: Vec<ElementId>,
}

/// Origin of a glossary entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GlossarySource {
    Metadata,
    ModelElement,
}

impl GlossarySource {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Metadata => "@GlossaryTerm",
            Self::ModelElement => "Model Index",
        }
    }
}

/// Canonical domain glossary entry extracted from `@GlossaryTerm` or auto-indexed from the model.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlossaryEntry {
    pub term: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub definition: String,
    #[serde(default)]
    pub binds_to: String,
    #[serde(default)]
    pub unit: String,
    #[serde(default)]
    pub category: String,
    pub source: GlossarySource,
    pub element_id: Option<ElementId>,
}

/// INCOSE / EARS textual quality finding category.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum QualityFindingKind {
    MissingDoc,
    MissingModalVerb,
    AmbiguousTerm,
    NonAtomic,
    UnformalizedThreshold,
}

impl QualityFindingKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::MissingDoc => "Missing doc",
            Self::MissingModalVerb => "Missing modal verb",
            Self::AmbiguousTerm => "Ambiguous term",
            Self::NonAtomic => "Non-atomic",
            Self::UnformalizedThreshold => "Unformalized threshold",
        }
    }
}

/// Single quality finding detected on a requirement's textual specification.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QualityFinding {
    pub kind: QualityFindingKind,
    pub message: String,
    pub matched_text: Option<String>,
}

/// Candidate SysML v2 `require constraint` synthesized from textual analysis + glossary.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormalizationSuggestion {
    pub summary: String,
    pub lhs: String,
    pub operator: String,
    pub value_expr: String,
    pub unit: Option<String>,
    pub sysml_snippet: String,
    pub matched_term: Option<String>,
    pub confidence_pct: u8,
}

/// Full per-requirement analysis record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequirementAnalysisItem {
    pub id: ElementId,
    pub name: String,
    pub short_id: Option<String>,
    pub id_status: IdUniquenessStatus,
    pub suggested_id: Option<String>,
    pub quality_score: u8,
    pub findings: Vec<QualityFinding>,
    pub matched_glossary_terms: Vec<String>,
    pub suggestions: Vec<FormalizationSuggestion>,
    pub has_formal_constraint: bool,
    pub doc: Option<String>,
    pub file: String,
    pub span: Span,
}

/// Workspace-wide Requirements Engineering & Glossary analysis report.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequirementsEngineeringReport {
    pub items: Vec<RequirementAnalysisItem>,
    pub duplicates: Vec<DuplicateIdGroup>,
    pub missing_id_count: usize,
    pub duplicate_id_count: usize,
    pub avg_quality_score: u8,
    pub formalizable_count: usize,
    pub glossary: Vec<GlossaryEntry>,
}

// ---------------------------------------------------------------------------
// Bilingual EN + FR Textual Quality Analysis & Quantitative Formalization
// ---------------------------------------------------------------------------

pub(crate) const MODAL_VERBS: &[&str] = &[
    "shall", "must", "will", "doit", "devra", "doivent", "devront",
];

pub(crate) const AMBIGUOUS_TERMS: &[(&str, &str)] = &[
    (
        "as much as possible",
        "Quantify the target limit instead of 'as much as possible'.",
    ),
    (
        "autant que possible",
        "Quantifiez la limite au lieu de 'autant que possible'.",
    ),
    (
        "if possible",
        "Avoid conditional vagueness ('if possible').",
    ),
    (
        "si possible",
        "Évitez l'ambiguïté conditionnelle ('si possible').",
    ),
    (
        "to be determined",
        "Replace 'to be determined' with a concrete value.",
    ),
    (
        "à déterminer",
        "Remplacez 'à déterminer' par une valeur mesurable.",
    ),
    (
        "user-friendly",
        "Replace 'user-friendly' with measurable usability criteria.",
    ),
    (
        "convivial",
        "Remplacez 'convivial' par un critère d'ergonomie mesurable.",
    ),
    (
        "and/or",
        "Split 'and/or' into explicit, unambiguous conditions.",
    ),
    ("fast", "Quantify response time/speed instead of 'fast'."),
    (
        "quickly",
        "Quantify latency/time bound instead of 'quickly'.",
    ),
    (
        "rapide",
        "Quantifiez le temps de réponse ou la vitesse au lieu de 'rapide'.",
    ),
    (
        "rapidement",
        "Quantifiez le délai maximal au lieu de 'rapidement'.",
    ),
    (
        "sufficient",
        "Define an explicit threshold instead of 'sufficient'.",
    ),
    (
        "sufficiently",
        "Define an explicit threshold instead of 'sufficiently'.",
    ),
    (
        "suffisant",
        "Définissez un seuil explicite au lieu de 'suffisant'.",
    ),
    (
        "suffisamment",
        "Définissez un seuil explicite au lieu de 'suffisamment'.",
    ),
    (
        "adequate",
        "Define measurable acceptance criteria instead of 'adequate'.",
    ),
    (
        "adéquat",
        "Définissez un critère d'acceptation mesurable au lieu de 'adéquat'.",
    ),
    (
        "approximately",
        "Replace 'approximately' with an explicit tolerance range.",
    ),
    (
        "environ",
        "Remplacez 'environ' par une tolérance explicite (min/max).",
    ),
    (
        "roughly",
        "Replace 'roughly' with an explicit tolerance range.",
    ),
    (
        "should",
        "Use mandatory 'shall'/'must' instead of non-binding 'should'.",
    ),
    (
        "devrait",
        "Utilisez l'impératif 'doit' au lieu de 'devrait'.",
    ),
    (
        "could",
        "Avoid optional 'could' in verifiable requirements.",
    ),
    (
        "pourrait",
        "Évitez le conditionnel 'pourrait' dans une exigence vérifiable.",
    ),
    (
        "optimal",
        "Specify the optimization objective or bound instead of 'optimal'.",
    ),
    (
        "flexible",
        "Specify explicit configurability/extension bounds instead of 'flexible'.",
    ),
    ("easy", "Specify measurable effort/time instead of 'easy'."),
    (
        "facile",
        "Spécifiez un effort ou temps mesurable au lieu de 'facile'.",
    ),
    ("etc.", "Enumerate all items explicitly instead of 'etc.'."),
    ("tbd", "Replace 'TBD' with a verified requirement value."),
];

pub(crate) const KNOWN_UNITS: &[&str] = &[
    "kWh", "kW", "MW", "W", "kHz", "MHz", "Hz", "ms", "km/h", "m/s", "km", "mm", "cm", "m", "kg",
    "g", "Nm", "N", "bar", "Pa", "kPa", "MPa", "°C", "C", "K", "V", "mV", "A", "mA", "%", "s", "h",
    "min",
];
