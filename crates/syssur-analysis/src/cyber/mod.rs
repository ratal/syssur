//! ISO/SAE 21434 Cybersecurity engineering: TARA risk calculation, STRIDE &
//! UNECE R155 mapping, MITRE CWE attack paths, Safety-Security bridge, and lint rules.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use syssur_model::{
    DefinitionGraph, DiagnosticItem, DiagnosticSeverity, ElementId, Span, SysmlElement,
};

use crate::safety::{
    asil_from_annotations, clean_value_token, extract_hara_rows, req_attr_value, AsilLevel, HaraRow,
};

mod attack_paths;
mod compliance;
mod export;
mod extract;
mod tara;
mod types;

pub use self::extract::workspace_uses_iso21434;
pub(crate) use self::extract::{
    collect_controls, collect_cyber_goals, collect_damage_scenarios, elem_member_kv,
    extract_assets, format_cwe, has_ann, lower_keys, parse_attack_potential_props, ControlRecord,
};
pub use self::tara::generate_tara;
pub use self::types::{
    compute_cal, compute_risk_value, parse_elapsed_time_score, parse_equipment_score,
    parse_expertise_score, parse_knowledge_score, parse_window_score, AttackPathReport,
    AttackPotential, AttackTree, AttackTreeGateKind, AttackTreeNode, AttackTreeNodeKind, CalLevel,
    CyberAssetEntry, DiscoveredMultiHopPath, FeasibilityLevel, ImpactLevel, ImpactRating,
    Iso21434ComplianceReport, Iso21434Finding, RiskTreatment, StrideCategory, TaraReport,
    ThreatScenarioRow, UneceR155Category, UneceR155CoverageRow,
};

pub use self::attack_paths::generate_attack_paths;

pub use self::compliance::{generate_compliance_report, run_iso21434_lint};
pub use self::export::{
    format_attack_tree_mermaid, format_attack_tree_svg, format_compliance_markdown,
    format_tara_csv, format_tara_markdown,
};
