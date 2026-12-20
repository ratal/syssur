use super::resolve::ResolvedDetails;
use super::view_editor::render_view_editor;
use super::widgets::{
    collapsible_section_card, kind_badge_color, pill_badge, property_row, section_card,
    segmented_tabs, singleline_commit_field, sub_card, subtle_action_pill, SectionCardHeader,
};
use super::{wrapped_label, InspectorAction, InspectorDraft};
use crate::i18n::{tr, tr_args, Locale, TextKey};
use crate::ui::icons::{header_icon_button, mini_icon_button, UiIcon};
use crate::ui::theme::ThemePalette;
use crate::views::annotations_for_element;
use egui::{Color32, CornerRadius, Key, Margin, RichText, ScrollArea, Stroke, TextEdit, Ui};
use syssur_cmd::SyssurCommand;
use syssur_lang::units::parse_quantity_to_si_hint;
use syssur_layout::{LayoutOutput, PortPlacement, PortSide};
use syssur_model::{DefinitionGraph, ElementId, PortDirection};

mod attributes_ports;
mod element_sections;
mod header;
mod identity_doc;
mod modifiers_tech;

pub(super) struct DetailsCtx<'a> {
    pub(super) info: &'a ResolvedDetails,
    pub(super) draft: &'a mut InspectorDraft,
    pub(super) graph: &'a DefinitionGraph,
    pub(super) active_layout: Option<&'a LayoutOutput>,
    pub(super) elem_id: &'a ElementId,
    pub(super) badge_col: Color32,
    pub(super) panel_w: f32,
    pub(super) palette: &'a ThemePalette,
    pub(super) locale: Locale,
    pub(super) action: &'a mut Option<InspectorAction>,
}

fn sync_draft_if_needed(
    draft: &mut InspectorDraft,
    info: &ResolvedDetails,
    graph: &DefinitionGraph,
) {
    if draft.synced_key == info.key {
        return;
    }
    draft.synced_key = info.key.clone();
    draft.name = info.short_name.clone();
    draft.short_id = info.short_id.clone().unwrap_or_default();
    draft.doc = info.doc.clone().unwrap_or_default();
    draft.doc_expanded = !draft.doc.is_empty();
    draft.type_name = info.type_name.clone().unwrap_or_default();
    draft.multiplicity = info.multiplicity.map(|m| m.to_string()).unwrap_or_default();
    draft.value_expr = info.modifiers.value_expr.clone().unwrap_or_default();
    draft.attr_drafts.clear();
    draft.editing_attr = None;
    draft.adding_attr = false;
    draft.adding_port = false;
    if let Some(ref blk) = info.block_editor {
        draft.specializes = blk.specializes.clone();
        for (attr, _) in &blk.attributes {
            draft.attr_drafts.insert(
                attr.name.clone(),
                (
                    attr.name.clone(),
                    attr.type_name.clone().unwrap_or_default(),
                    attr.value_expr.clone().unwrap_or_default(),
                ),
            );
        }
    } else {
        draft.specializes.clear();
    }
    if let Some(view) = graph.views.get(&ElementId::new(&info.qualified_name)) {
        draft.view_base = view
            .base_views
            .first()
            .map(|b| b.as_str().to_string())
            .unwrap_or_default();
        draft.view_rendering = view.rendering.clone().unwrap_or_default();
    } else {
        draft.view_base.clear();
        draft.view_rendering.clear();
    }
    draft.new_expose.clear();
    draft.new_filter.clear();
    draft.new_viewpoint.clear();
}

pub(super) fn render_element_details(
    ui: &mut Ui,
    resolved: Option<ResolvedDetails>,
    draft: &mut InspectorDraft,
    graph: &DefinitionGraph,
    active_layout: Option<&LayoutOutput>,
    panel_w: f32,
    locale: Locale,
) -> Option<InspectorAction> {
    let palette = ThemePalette::from_visuals(ui.visuals());
    let Some(info) = resolved else {
        ui.add_space(16.0);
        egui::Frame::NONE
            .fill(palette.elevated_bg)
            .stroke(Stroke::new(1.0, palette.border_hairline))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.set_min_width((panel_w - 30.0).max(160.0));
                wrapped_label(
                    ui,
                    RichText::new(tr(locale, TextKey::DetailsSelectHint)).weak(),
                );
            });
        return None;
    };

    sync_draft_if_needed(draft, &info, graph);

    let mut action: Option<InspectorAction> = None;
    let badge_col = kind_badge_color(&info.kind_label, info.kind_hint.as_deref(), &palette);
    let elem_id = ElementId::new(&info.qualified_name);

    let mut ctx = DetailsCtx {
        info: &info,
        draft,
        graph,
        active_layout,
        elem_id: &elem_id,
        badge_col,
        panel_w,
        palette: &palette,
        locale,
        action: &mut action,
    };
    header::render_header_card(ui, &mut ctx);

    ScrollArea::vertical()
        .id_salt("inspector_element_body_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            identity_doc::render_identity_doc_and_view_cards(ui, &mut ctx);
            attributes_ports::render_attributes_and_ports_cards(ui, &mut ctx);
            element_sections::render_element_specific_cards(ui, &mut ctx);
            modifiers_tech::render_modifiers_and_tech_cards(ui, &mut ctx);
            ui.add_space(8.0);
        });

    action
}
