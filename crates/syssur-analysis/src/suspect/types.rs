use super::*;

/// Native SysML v2 traceability relationship covered by Suspect Links analysis.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SuspectLinkKind {
    Satisfy,
    Verify,
    Refine,
    Derive,
}

impl SuspectLinkKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Satisfy => "Satisfy",
            Self::Verify => "Verify",
            Self::Refine => "Refine",
            Self::Derive => "Derive",
        }
    }

    pub fn parse_str(raw: &str) -> Option<Self> {
        match clean_value_token(raw).to_ascii_lowercase().as_str() {
            "satisfy" => Some(Self::Satisfy),
            "verify" => Some(Self::Verify),
            "refine" | "refinement" => Some(Self::Refine),
            "derive" | "derivation" => Some(Self::Derive),
            _ => None,
        }
    }
}

/// Review and drift state of a traceability link.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SuspectStatus {
    Clean,
    Unbaselined,
    DirectSuspect,
    TransitiveSuspect,
}

impl SuspectStatus {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Clean => "Clean",
            Self::Unbaselined => "Unbaselined",
            Self::DirectSuspect => "Direct Suspect",
            Self::TransitiveSuspect => "Transitive Suspect",
        }
    }

    pub const fn is_suspect(self) -> bool {
        matches!(self, Self::DirectSuspect | Self::TransitiveSuspect)
    }

    pub(super) fn severity_rank(self) -> u8 {
        match self {
            Self::DirectSuspect => 3,
            Self::TransitiveSuspect => 2,
            Self::Unbaselined => 1,
            Self::Clean => 0,
        }
    }
}

/// Deterministic semantic snapshot + SHA-256 fingerprint of a SysML v2 element.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SemanticSnapshot {
    pub fingerprint: String,
    pub summary: String,
    pub fields: BTreeMap<String, String>,
}

/// Semantic Before/After change detected on an upstream element.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldDiff {
    pub field: String,
    pub before: String,
    pub after: String,
}

/// Parsed `@LinkReview` metadata attached to a downstream element.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkReviewRecord {
    pub source: String,
    pub kind: String,
    pub verified_fingerprint: String,
    pub reviewer: String,
    pub reviewed_at: String,
    pub rationale: String,
    pub target: ElementId,
    pub span: Span,
}

/// Parsed `@SuspectBaseline` metadata attached to an upstream element.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BaselineRecord {
    pub target: ElementId,
    pub fingerprint: String,
    pub snapshot: String,
    pub baselined_at: String,
    pub baselined_by: String,
    pub span: Span,
}

/// Single traceability link evaluated for direct or transitive upstream drift.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuspectLinkItem {
    pub id: String,
    pub kind: SuspectLinkKind,
    pub upstream_id: ElementId,
    pub upstream_name: String,
    pub downstream_id: ElementId,
    pub downstream_name: String,
    pub status: SuspectStatus,
    pub hops: usize,
    pub root_cause_id: Option<ElementId>,
    pub propagation_path: Vec<String>,
    pub baseline_fingerprint: Option<String>,
    pub current_fingerprint: String,
    pub diffs: Vec<FieldDiff>,
    pub last_review: Option<LinkReviewRecord>,
    pub file: String,
    pub span: Span,
}

/// Full Suspect Links report across the SysML v2 workspace.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuspectReport {
    pub links: Vec<SuspectLinkItem>,
    pub direct_suspect_count: usize,
    pub transitive_suspect_count: usize,
    pub unbaselined_count: usize,
    pub clean_count: usize,
    pub impacted_elements: BTreeMap<ElementId, SuspectStatus>,
}

impl SuspectReport {
    pub fn total_suspect_count(&self) -> usize {
        self.direct_suspect_count + self.transitive_suspect_count
    }
}
