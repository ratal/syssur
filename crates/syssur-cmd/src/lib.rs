//! Unified typed command engine (SolidCraft pattern) translating GUI, CLI,
//! and MCP actions into span-anchored `.sysml` text edits with undo/redo history.

mod attributes;
mod command;
mod edits;
mod format;
mod history;
mod planner;
mod scanner;
mod transforms;
mod views;

#[cfg(test)]
mod tests;

pub use command::{CommandError, SyssurCommand, TextEdit};
pub use edits::{apply_text_edits, apply_workspace_edits};
pub use format::{format_sysml_name, format_sysml_path};
pub use history::{CommandHistory, FileTextDelta, HistoryEntry};
pub use planner::{apply_text_edit, plan_text_edit};
pub use transforms::{
    plan_extract_package_to_file, plan_transfer_span_to_package, suggest_package_filename,
    SplitPackageOptions, TransferMode,
};
