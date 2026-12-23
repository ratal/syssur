use crate::command::{CommandError, TextEdit};
use crate::format::format_sysml_name;
use crate::history::FileTextDelta;
use crate::planner::apply_text_edit;
use crate::scanner::{
    find_body_span, find_element_block_span, find_header_index, header_line_bounds,
    header_line_bounds_in_owner, leading_indent, line_bounds_at, plan_insert_into_container,
    BodySpan, ALL_CONTAINER_PREFIXES,
};

mod elements;
mod package_extract;
mod package_transfer;

pub(crate) use elements::{
    add_specialization_clause, change_element_kind_edit, extract_definition_edit,
    set_direction_edit, set_visibility_edit, toggle_def_usage_edit, toggle_modifier_edit,
    toggle_port_conjugation_edit,
};
pub(crate) use package_extract::move_element_to_package_edit;
pub use package_extract::{
    plan_extract_package_to_file, suggest_package_filename, SplitPackageOptions,
};
pub use package_transfer::{plan_transfer_span_to_package, TransferMode};
