use super::super::{render_element_details, resolve_details};
use super::super::{InspectorAction, InspectorDraft, SelectedTarget};
use crate::i18n::Locale;
use egui::Ui;
use syssur_layout::LayoutOutput;
use syssur_model::DefinitionGraph;

pub(super) fn show(
    ui: &mut Ui,
    selected: &SelectedTarget,
    draft: &mut InspectorDraft,
    graph: &DefinitionGraph,
    active_layout: Option<&LayoutOutput>,
    locale: Locale,
) -> Option<InspectorAction> {
    let panel_w = ui.available_width().max(200.0);
    match selected {
        SelectedTarget::Node { path, element_id } => {
            let resolved = resolve_details(graph, active_layout, element_id, Some(path));
            render_element_details(ui, resolved, draft, graph, active_layout, panel_w, locale)
        }
        SelectedTarget::Element(element_id) => {
            let resolved = resolve_details(graph, active_layout, element_id, None);
            render_element_details(ui, resolved, draft, graph, active_layout, panel_w, locale)
        }
        _ => unreachable!(),
    }
}
