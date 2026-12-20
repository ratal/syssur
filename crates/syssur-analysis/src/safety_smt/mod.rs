//! ISO 26262-9 ASIL decomposition algebraic SMT verification and architectural
//! Freedom From Interference (FFI) checks.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use syssur_model::{
    ConnectionEdge, DefinitionGraph, ElementId, PartDef, PartUsage, PortDirection,
    RelationshipKind, RequirementNode,
};

use crate::safety::{
    asil_from_annotations, clean_value_token, is_fsr, is_safety_goal, is_tsr, req_attr_value,
    AsilLevel,
};

mod arch_index;
mod eval_proof;
mod specs;

pub(crate) use self::arch_index::ArchIndex;
pub use self::eval_proof::evaluate_asil_decompositions_pure;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use self::eval_proof::finalize_spec_with_solver;
pub(crate) use self::eval_proof::{
    decomposed_from_annotation, direct_child_requirements, format_formula, leaf_allocated_elements,
    make_branch_info, requirement_asil,
};
pub(crate) use self::specs::extract_asil_decomposition_specs;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use self::specs::synthesize_asil_smt_unit;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use self::specs::AsilDecompositionSpec;
pub use self::specs::{AsilBranchInfo, AsilDecompositionProof, StructuralIndependenceReport};
#[cfg(not(target_arch = "wasm32"))]
pub use self::specs::{ASIL_SMT_PACKAGE, ASIL_SMT_VIRTUAL_FILE};
