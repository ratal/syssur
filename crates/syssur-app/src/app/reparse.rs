use std::collections::BTreeMap;

use syssur_lang::LivePreviewMode;
use syssur_model::ElementId;

use super::live_sync::{ElementIdentity, ExplicitRenameHint};

/// State owned by the parse/analyze and lazy-relayout coordinator.
pub(crate) struct ReparseState {
    pub(crate) pending_at: Option<f64>,
    pub(crate) pending_rename_hint: Option<ExplicitRenameHint>,
    pub(crate) last_preview_mode: LivePreviewMode,
    pub(crate) analysis: syssur_analysis::ParseAnalyzeCoordinator,
    pub(crate) applied_generation: Option<u64>,
    pub(crate) element_index: Option<BTreeMap<ElementId, ElementIdentity>>,
}

impl Default for ReparseState {
    fn default() -> Self {
        Self {
            pending_at: None,
            pending_rename_hint: None,
            last_preview_mode: LivePreviewMode::Exact,
            analysis: syssur_analysis::ParseAnalyzeCoordinator::default(),
            applied_generation: None,
            element_index: None,
        }
    }
}
