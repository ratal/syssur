use crate::ast_util::{
    detect_feature_origin, end_target_display, extract_doc_from_members, extract_usage_ref_target,
    extract_usage_specializes, first_type_ref, format_expr, format_param_usage,
    format_payload_part, target_ref_display, target_ref_to_element_id, unwrap_paren_expr,
    usage_name,
};
use crate::extract::metadata::{extract_nested_metadata_from_body, extract_prefix_metadata};
use crate::extract::structure::{build_connection_edges, build_port_usage};
use std::collections::BTreeMap;
use sysmlv2_syntax::ast::{
    Expr, ExprKind, FeatureSpecialization, Member, MemberKind, StateSubactionKind, TriggerKind,
    Usage, UsageDetail, UsageKind,
};
use syssur_model::{
    ActionNode, ActionNodeKind, ConnectionEdge, DefinitionGraph, ElementId, FeatureOrigin,
    PortDirection, PortUsage, RelationshipKind, SequenceEvent, SequenceLifeline, SequenceMessage,
    SequenceOrder, Span, StateNode, SuccessionEdge, TransitionEdge,
};

mod action;
mod sequence;
mod state;

pub(crate) struct ExtractedStateBody {
    pub(crate) children: Vec<StateNode>,
    pub(crate) entry_action: Option<String>,
    pub(crate) do_action: Option<String>,
    pub(crate) exit_action: Option<String>,
    pub(crate) owned_features: Vec<String>,
}

pub(crate) struct ExtractedSequenceBody {
    pub(crate) lifelines: Vec<SequenceLifeline>,
    pub(crate) messages: Vec<SequenceMessage>,
    pub(crate) orders: Vec<SequenceOrder>,
    pub(crate) gates: Vec<SequenceEvent>,
}

pub(crate) use action::{extract_action_body, format_action_usage_detail};
pub(crate) use sequence::extract_sequence_body;
pub(crate) use state::extract_state_body;
use state::format_trigger_detail;
