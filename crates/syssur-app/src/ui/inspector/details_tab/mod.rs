mod edge;
mod element;
mod library;
mod none;
mod port;

use super::{InspectorAction, InspectorDraft, SelectedTarget};
use crate::i18n::Locale;
use egui::Ui;
use std::collections::BTreeMap;
use syssur_layout::LayoutOutput;
use syssur_model::DefinitionGraph;

pub(super) fn show(
    ui: &mut Ui,
    selected: &SelectedTarget,
    draft: &mut InspectorDraft,
    graph: &DefinitionGraph,
    active_layout: Option<&LayoutOutput>,
    external_libraries: &BTreeMap<String, String>,
    locale: Locale,
) -> Option<InspectorAction> {
    match selected {
        SelectedTarget::None => none::show(ui, locale),
        SelectedTarget::Edge { .. } => edge::show(ui, selected, draft, locale),
        SelectedTarget::Port { .. } => {
            port::show(ui, selected, draft, graph, active_layout, locale)
        }
        SelectedTarget::Node { .. } | SelectedTarget::Element(_) => {
            element::show(ui, selected, draft, graph, active_layout, locale)
        }
        SelectedTarget::LibraryItem { .. } => {
            library::show(ui, selected, draft, graph, external_libraries, locale)
        }
    }
}
