//! Requirements Engineering: automatic hierarchical numbering (`@IdScheme`),
//! active uniqueness enforcement (`req-duplicate-id`), hybrid SysML v2 glossary
//! (`@GlossaryTerm` + model index), bilingual EN/FR INCOSE quality analysis,
//! and one-click constraint formalization (`require constraint { ... }`).

use crate::safety::clean_value_token;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use syssur_model::{
    DefinitionGraph, DiagnosticFix, DiagnosticItem, DiagnosticSeverity, DiagnosticTextEdit,
    ElementId, RequirementNode, Span,
};

mod analyze;
mod export;
mod glossary;
mod lint_plans;
mod numbering;
mod types;

pub use self::analyze::analyze_requirements;
pub use self::glossary::extract_glossary;
pub(crate) use self::glossary::infer_unit_from_ident;
pub(crate) use self::numbering::{
    collect_used_ids_upper, next_requirement_id_with_reserved, owning_package_of,
    parent_requirement_of,
};
pub use self::numbering::{next_requirement_id, resolve_id_scheme};
pub use self::types::{
    DuplicateIdGroup, FormalizationSuggestion, GlossaryEntry, GlossarySource, IdSchemeConfig,
    IdUniquenessStatus, QualityFinding, QualityFindingKind, RequirementAnalysisItem,
    RequirementsEngineeringReport,
};
pub(crate) use self::types::{AMBIGUOUS_TERMS, KNOWN_UNITS, MODAL_VERBS};

pub use self::lint_plans::{
    plan_add_glossary_term, plan_assign_missing_ids, plan_fix_duplicate_ids,
    plan_insert_formalized_constraint, run_req_engineering_lint,
};

pub use self::export::{format_req_analysis_csv, format_req_analysis_markdown};
