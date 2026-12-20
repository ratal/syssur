//! Semantic Suspect Links detection, transitive impact propagation,
//! in-source `@SuspectBaseline` / `@LinkReview` persistence, and CI/lint reporting.

use crate::safety::clean_value_token;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use syssur_model::{
    ActionNode, DefinitionGraph, DiagnosticItem, DiagnosticSeverity, ElementId, MetadataAnnotation,
    PartUsage, RelationshipKind, Span, StateNode, SysmlElementKind,
};

mod edits;
mod export;
mod propagation;
mod snapshot;
mod types;

pub use self::edits::{plan_acknowledge_edits, plan_baseline_edits, plan_reflag_edits};
pub use self::export::{format_suspect_csv, format_suspect_markdown, utc_timestamp_now};
pub use self::propagation::{analyze_suspect_links, element_suspect_status, run_suspect_lint};
pub(crate) use self::propagation::{collect_trace_edges, extract_link_reviews};
pub use self::snapshot::compute_element_snapshot;
pub(crate) use self::snapshot::{
    decode_snapshot_summary, find_action_by_id, find_part_usage_by_id, find_state_by_id,
    resolve_existing_element_id,
};
pub use self::types::{
    BaselineRecord, FieldDiff, LinkReviewRecord, SemanticSnapshot, SuspectLinkItem,
    SuspectLinkKind, SuspectReport, SuspectStatus,
};
