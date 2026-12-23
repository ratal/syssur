use super::super::{pill_badge, property_row, section_card, wrapped_label};
use super::super::{InspectorAction, InspectorDraft, SelectedTarget};
use crate::i18n::{tr, Locale, TextKey};
use crate::ui::icons::{header_icon_button, UiIcon};
use crate::ui::theme::ThemePalette;
use egui::{CornerRadius, Margin, RichText, ScrollArea, Stroke, Ui};
use std::collections::BTreeMap;
use syssur_cmd::SyssurCommand;
use syssur_lang::interchange::normative_library_uuid;
use syssur_lang::{parse_library_symbols, stdlib_source};
use syssur_model::DefinitionGraph;

pub(super) fn show(
    ui: &mut Ui,
    selected: &SelectedTarget,
    draft: &mut InspectorDraft,
    graph: &DefinitionGraph,
    external_libraries: &BTreeMap<String, String>,
    locale: Locale,
) -> Option<InspectorAction> {
    let SelectedTarget::LibraryItem {
        rel_path,
        package_name,
        symbol_name,
        category,
    } = selected
    else {
        unreachable!()
    };
    let mut action = None;
    let panel_w = ui.available_width().max(200.0);
    let palette = ThemePalette::from_visuals(ui.visuals());

    let src_opt = stdlib_source(rel_path)
        .map(|s| s.to_string())
        .or_else(|| external_libraries.get(rel_path).cloned());
    let is_kerml = category.is_kerml() || rel_path.ends_with(".kerml");
    let symbols = src_opt
        .as_deref()
        .map(|src| parse_library_symbols(rel_path, src, *category))
        .unwrap_or_default();
    let sym = symbol_name
        .as_deref()
        .and_then(|sn| symbols.iter().find(|s| s.name == sn))
        .or_else(|| symbols.first());

    let qn = sym
        .map(|s| s.qualified_name.clone())
        .unwrap_or_else(|| package_name.clone());
    let uuid_str = sym
        .map(|s| s.normative_uuid.clone())
        .unwrap_or_else(|| normative_library_uuid(&qn, is_kerml));

    egui::Frame::NONE
        .fill(palette.elevated_bg)
        .stroke(Stroke::new(1.0, palette.border_hairline))
        .corner_radius(CornerRadius::same(7))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_min_width((panel_w - 22.0).max(160.0));
            ui.horizontal(|ui| {
                pill_badge(
                    ui,
                    category.label(),
                    palette.info,
                    palette.info.gamma_multiply(0.16),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if header_icon_button(
                        ui,
                        UiIcon::Copy,
                        None,
                        tr(locale, TextKey::InspCopyId),
                        &palette,
                    )
                    .clicked()
                    {
                        ui.ctx().copy_text(uuid_str.clone());
                    }
                    if header_icon_button(ui, UiIcon::Code, None, "Open Library Source", &palette)
                        .clicked()
                    {
                        if let Some(s) = sym {
                            draft.code_editor.pending_jump =
                                Some((rel_path.clone(), s.span_start, s.span_end));
                        } else if let Some(sn) = symbol_name {
                            draft.code_search = sn.clone();
                            draft.code_search_index = 0;
                            draft.code_search_scroll_pending = true;
                        }
                        action = Some(InspectorAction::OpenCodeTab);
                    }
                });
            });
            ui.add_space(3.0);
            let title = sym
                .map(|s| s.name.as_str())
                .unwrap_or(package_name.as_str());
            ui.label(
                RichText::new(title)
                    .size(14.5)
                    .strong()
                    .color(palette.text_primary),
            );
            wrapped_label(
                ui,
                RichText::new(qn.replace("::", " › "))
                    .small()
                    .monospace()
                    .color(palette.text_muted),
            );
        });
    ui.add_space(6.0);

    ScrollArea::vertical()
        .id_salt("inspector_lib_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let import_pkg_target = section_card(
                ui,
                &palette,
                tr(locale, TextKey::InspSectionIdentity),
                None,
                |ui| {
                    graph.packages.values().next().and_then(|pkg| {
                        ui.small_button(format!("+ import {package_name}::*"))
                            .clicked()
                            .then(|| (pkg.span.file.clone(), pkg.name.clone()))
                    })
                },
                |ui| {
                    property_row(
                        ui,
                        82.0,
                        tr(locale, TextKey::InspLibPackage),
                        &palette,
                        |ui| wrapped_label(ui, package_name),
                    );
                    if let Some(s) = sym {
                        property_row(
                            ui,
                            82.0,
                            tr(locale, TextKey::InspLibSymbol),
                            &palette,
                            |ui| wrapped_label(ui, format!("{} {}", s.kind, s.name)),
                        );
                    }
                    property_row(ui, 82.0, tr(locale, TextKey::InspLibFile), &palette, |ui| {
                        wrapped_label(ui, RichText::new(rel_path).small().weak())
                    });
                    property_row(ui, 82.0, tr(locale, TextKey::InspLibUuid), &palette, |ui| {
                        wrapped_label(ui, RichText::new(&uuid_str).monospace().small().weak());
                    });
                },
            );
            if let Some((pkg_file, pkg_name)) = import_pkg_target {
                action = Some(InspectorAction::ApplyCommand(
                    SyssurCommand::AddPackageImport {
                        file: pkg_file,
                        package_name: pkg_name,
                        target: format!("{package_name}::*"),
                        is_private: true,
                    },
                ));
            }

            if let Some(doc) = sym.and_then(|s| s.doc.as_deref()) {
                ui.add_space(6.0);
                section_card(
                    ui,
                    &palette,
                    "Documentation",
                    None,
                    |_| {},
                    |ui| wrapped_label(ui, doc),
                );
            }
        });
    action
}
