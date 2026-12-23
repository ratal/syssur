use super::{SyssurApp, ViewTabState};
use crate::io::{ProjectPreset, SaveTarget};
use crate::ui::dock::CenterTab;
use crate::ui::inspector::SelectedTarget;
use crate::views::{
    build_layout_input_for_view, build_use_case_layout_input, default_direction_for_view,
    TabViewMode, ViewScope,
};
use egui_dock::DockState;
use std::collections::{BTreeMap, BTreeSet};
use syssur_cmd::{format_sysml_name, CommandHistory, HistoryEntry, SyssurCommand};
use syssur_collab::{ProjectCollab, SyncMessage};
use syssur_model::{ElementId, InstanceNode, ViewKind};

mod editor;
mod load;
mod storage;
mod views;
