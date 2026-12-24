use crate::ast_util::{
    detect_feature_origin, first_type_ref, format_expr, target_ref_display,
    target_ref_to_element_id, usage_name,
};
use crate::units::{
    length_unit_factor_um, parse_angle_degrees, parse_length_to_micrometers,
    parse_length_with_default_unit_um,
};
use std::collections::{BTreeMap, BTreeSet};
use sysmlv2_syntax::ast::{
    Arg, BinaryOp, DefKind, Definition, Expr, ExprKind, FeatureSpecialization, Literal, Member,
    MemberKind, SourceUnit, UnaryOp, Usage, UsageDetail, UsageKind,
};
use syssur_model::{
    identity_rotation_micro, CsgRole, DefinitionGraph, ElementId, FeatureOrigin, GeometryItem,
    GeometryParameters, GeometryTopology, GeometryTopologyRelation, ShapeKind, Span,
};

mod assembly;
mod eval;
mod primitive;
mod scope;

pub(crate) use assembly::resolve_spatial_assemblies;
pub(super) use eval::{
    collect_csg_roles, eval_scalar_expr, eval_transform_from_body, eval_vec3_expr,
    resolve_shape_dimensions_with_scope,
};
pub(super) use primitive::{
    apply_geometry_dim_kv, dim_usage_key, shape_copy_source_from_value, shape_ctor_from_value,
    GeometryDimensionMutation,
};
pub(crate) use primitive::{
    extract_geometry_from_definition, extract_geometry_from_usage, infer_shape_kind_with_graph,
};
pub(super) use scope::{usage_matches_feature, SpatialScope};
