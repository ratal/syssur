//! ISO 26262 Functional Safety analysis, HARA extraction, and normative lint rules.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use syssur_model::{
    DefinitionGraph, DiagnosticItem, DiagnosticSeverity, ElementId, RequirementNode, Span,
    SysmlElement,
};

mod hara;
mod lint_export;
mod types;

pub use self::hara::extract_hara_rows;
pub(crate) use self::hara::{
    asil_from_annotations, clean_value_token, is_fsr, is_hazardous_event, is_safety_goal, is_tsr,
    req_attr_value,
};
pub use self::lint_export::{
    format_hara_csv, format_hara_markdown, run_iso26262_lint, workspace_uses_iso26262,
};
pub use self::types::{
    compute_asil, is_valid_asil_decomposition, AsilLevel, Controllability, Exposure, HaraRow,
    Severity,
};
