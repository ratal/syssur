use super::filter::{
    action_matches_filter, is_direct_namespace_child, is_direct_pkg_child, matches_filter_fields,
    package_matches_filter, part_matches_filter, state_matches_filter,
};
use super::{can_transfer_in_explorer, cut_tag_for, ExplorerActions};
use crate::app::ExplorerClipboardMode;
use crate::catalog::{paint_kind_icon, show_create_submenus, CatalogCategory, CreateContext};
use crate::i18n::{tr, tr_args, FluentValue, TextKey};
use crate::ui::inspector::SelectedTarget;
use crate::ui::theme::ThemePalette;
use egui::{Color32, RichText, Stroke, StrokeKind, TextEdit, Ui};
use std::cell::RefCell;
use std::rc::Rc;
use syssur_cmd::{SyssurCommand, TransferMode};
use syssur_model::{
    ActionNode, ActionNodeKind, DefinitionGraph, ElementId, FeatureOrigin, InstanceNode,
    InstancePath, PackageNode, StateNode, SysmlElementKind, ViewKind,
};

pub(super) struct ExplorerTreeView<'a> {
    pub graph: &'a DefinitionGraph,
    pub selected_target: &'a SelectedTarget,
    pub filter_q: &'a str,
}

#[derive(Clone, Debug)]
pub(super) struct ExplorerVisibleRow {
    pub id: ElementId,
    pub depth: usize,
    pub can_expand: bool,
    pub expanded: bool,
    pub has_focus: bool,
}

#[derive(Clone, Debug)]
pub(super) struct ExplorerNavigation {
    pub open_override: Option<bool>,
    pub node_open: Option<(ElementId, bool)>,
    pub reveal_target: Option<ElementId>,
    pub scroll_target: Option<ElementId>,
    pub focused_id: Option<ElementId>,
    pub pending_focus: Option<ElementId>,
    pub filter_active: bool,
    pub visible_rows: Rc<RefCell<Vec<ExplorerVisibleRow>>>,
    pub row_focus_request: Rc<RefCell<Option<ElementId>>>,
}

struct ExplorerRowSpec<'a> {
    selected: bool,
    category: CatalogCategory,
    keyword: &'a str,
    is_def: bool,
    label: String,
    payload: Option<ElementId>,
    cut_tag: Option<&'a str>,
}

mod context_menu;
mod elements;
mod members;
mod package;
mod row;

use context_menu::explorer_element_context_menu;
use elements::{render_explorer_action, render_explorer_part, render_explorer_state};
use row::{
    explorer_collapsing_with_icon, explorer_icon_row, explorer_row_height,
    generic_element_icon_spec, paint_tree_indent,
};

pub(super) use elements::render_instance_tree_ui;
pub(super) use members::render_explorer_namespace_members;
pub(super) use package::render_explorer_package;
pub(super) use row::short_kind_tag;

#[cfg(test)]
pub(super) const EXPLORER_INDENT_STEP: f32 = row::EXPLORER_INDENT_STEP;
#[cfg(test)]
pub(super) const EXPLORER_TOGGLE_W: f32 = row::EXPLORER_TOGGLE_W;

#[cfg(test)]
pub(super) fn explorer_gutter_width(depth: usize, has_toggle: bool) -> f32 {
    row::explorer_gutter_width(depth, has_toggle)
}
