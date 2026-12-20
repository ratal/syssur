//! Model-Based Product Line Engineering (MBPLE) variability extraction,
//! real-time CSP/SAT inter-variation solving, Z3 integration, SysML v2
//! configuration materialization, and CSV/Markdown exports.

use crate::safety::{asil_from_annotations, clean_value_token};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use syssur_model::{
    ActionNode, AttributeUsage, DefinitionGraph, ElementId, FeatureOrigin, MetadataAnnotation,
    PartUsage, Span, StateNode, SysmlElementKind,
};

mod extract;
mod solver;
mod types;
mod z3_materialize;

pub(crate) use self::extract::match_variant_name;
pub use self::extract::{extract_variability_model, workspace_has_variability};
pub(crate) use self::solver::normalize_selections;
pub use self::solver::{autocomplete_configuration, evaluate_configuration};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use self::solver::{tokenize_expr, Token};
pub use self::types::{
    BlockedChoice, ConfigurationEvalResult, ConstraintEvalOutcome, ConstraintEvalStatus,
    NamedConfiguration, VariabilityConstraint, VariabilityConstraintKind, VariabilityModel,
    VariantOption, VariationDiscipline, VariationPoint, Z3VariabilityCheckResult,
};
#[cfg(not(target_arch = "wasm32"))]
pub use self::z3_materialize::verify_configuration_with_z3;
pub use self::z3_materialize::{
    format_variability_csv, format_variability_markdown, materialize_configuration_sysml,
};
