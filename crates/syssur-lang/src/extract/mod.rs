pub(crate) mod behavior;
pub(crate) mod geometry;
pub(crate) mod metadata;
pub(crate) mod projection;
pub(crate) mod requirements;
pub(crate) mod resolve;
pub(crate) mod structure;
pub(crate) mod views;

use crate::ast_util::{
    def_modifiers, end_target_display, extract_doc_from_members, extract_usage_ref_target,
    extract_usage_specializes, first_type_ref, format_expr, format_owned_part_feature,
    format_param_usage, format_req_constraint_line, map_def_kind, map_direction, map_usage_kind,
    target_ref_to_element_id, usage_modifiers, usage_name,
};
use crate::extract::behavior::{extract_action_body, extract_sequence_body, extract_state_body};
use crate::extract::geometry::extract_geometry_from_usage;
use crate::extract::metadata::{
    all_custom_keywords, extract_metadata_usage, extract_nested_metadata_from_body,
    extract_prefix_metadata, extract_semantic_metadata_def, insert_metadata_element_if_anchored,
};
use crate::extract::requirements::{
    collect_nested_part_satisfies, extract_body_verifications, extract_requirement_body,
    extract_satisfy_usage, extract_verify_usage,
};
use crate::extract::structure::{
    build_attribute_usage, build_connection_edges, build_part_usage, build_port_usage,
    extract_trade_study,
};
use crate::extract::views::{
    expr_to_filter_expr, extract_view_base_views, insert_view_def, ViewDefInsert,
};
use sysmlv2_syntax::ast::{
    DefKind, Definition, FeatureSpecialization, Member, MemberKind, RequirementConstraintKind,
    Usage, UsageKind, Visibility,
};
use syssur_model::{
    ActionNode, ActionNodeKind, ConnectionEdge, DefinitionGraph, ElementId, FilterExpr,
    PackageImport, PackageNode, PartDef, PortDef, PortDirection, RelationshipKind, RequirementNode,
    SequenceNode, Span, StateNode, SysmlElement, SysmlElementKind,
};

mod definitions;
mod members;
mod usages;

pub(crate) use self::definitions::extract_definition;
pub(crate) use self::members::{
    extract_element_body_summary, extract_generic_body_members, extract_members,
};
pub(crate) use self::usages::{attach_usage_to_part_def, extract_top_level_usage};
