//! Built-in project presets (Rover System, Doorbell System tutorial, Blank Project)
//! and cross-platform `.sysml` Import/Export workflows (native `rfd` file pickers on Desktop,
//! Blob download + paste/upload modal on Browser/WASM).

use crate::i18n::{tr, Locale, TextKey};
use egui::{RichText, ScrollArea, TextEdit};
use std::collections::BTreeMap;
#[cfg(not(target_arch = "wasm32"))]
use syssur_lang::interchange::import_kpar;
use syssur_lang::interchange::{
    export_compact_json, export_full_json, export_json_ld, export_kpar, export_rdf_turtle,
    export_xmi, import_interchange_json, import_interchange_xmi,
};

mod modal;
mod native;
mod presets;
mod wasm;

pub(crate) use self::modal::safe_diagram_stem;
pub use self::modal::{
    show_io_modal, IoAction, IoModalContext, IoModalKind, IoModalState, SaveTarget,
};
#[cfg(not(target_arch = "wasm32"))]
use self::native::{export_all_files, export_single_file};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use self::native::{
    export_binary_file, export_text_ext, load_workspace_from_path_native,
};
#[cfg(not(target_arch = "wasm32"))]
pub use self::native::{
    pick_folder_model_files_native, pick_library_files_native, pick_model_files_with_target_native,
    read_folder_model_files, save_workspace_as_native, write_workspace_to_target,
};
pub use self::presets::ProjectPreset;
#[cfg(target_arch = "wasm32")]
pub use self::wasm::save_workspace_wasm;
#[cfg(target_arch = "wasm32")]
use self::wasm::{export_all_files, export_single_file};
#[cfg(target_arch = "wasm32")]
pub(crate) use self::wasm::{
    export_binary_file, export_text_ext, trigger_browser_download_bytes,
    trigger_browser_file_upload_bytes,
};
