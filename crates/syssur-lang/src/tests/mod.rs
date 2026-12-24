use super::*;
use std::collections::BTreeMap;
use syssur_model::*;

mod lint_visibility;
mod parsing;
mod stdlib_interchange;
mod views_geometry;

fn optional_ptc_25_04_31_fixture() -> Option<String> {
    std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/ptc-25-04-31.sysml"),
    )
    .ok()
}
