//! Automated ISO 26262 FMEA/FMECA and Fault Tree Analysis (FTA) derivation
//! from SysML v2 instance trees, action graphs, connections, and safety annotations.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use syssur_model::{
    AttributeUsage, DefinitionGraph, ElementId, InstanceNode, PartDef, PortDirection,
};

use crate::safety::{
    asil_from_annotations, clean_value_token, extract_hara_rows, AsilLevel, HaraRow,
};
use crate::safety_smt::extract_asil_decomposition_specs;

mod export;
mod fmea;
mod fta;
mod types;

pub use self::fmea::generate_fmea;
pub(crate) use self::fta::{
    collect_actions_for_instance, collect_failure_modes, expand_workspace_roots,
    matching_failure_modes, resolve_element_asil, FailureModeSpec,
};
pub use self::fta::{generate_fta, FtaGateKind, FtaNode, FtaNodeKind, FtaReport, FtaTree};
pub use self::types::{
    compute_action_priority, pmhf_target_fit_for_asil, ActionPriority, FmeaReport, FmeaRow,
    MinimalCutSet, DEFAULT_MISSION_HOURS,
};
pub(crate) use self::types::{
    AssocAction, DownstreamMap, MAX_INSTANCE_DEPTH, MAX_MCS_COUNT, MAX_MCS_ORDER,
};

pub use self::export::{
    format_fmea_csv, format_fmea_markdown, format_fta_mermaid, format_fta_open_psa_xml,
    format_fta_svg,
};
