use super::super::{
    pill_badge, property_row, section_card, segmented_tabs, singleline_commit_field, wrapped_label,
};
use super::super::{InspectorAction, InspectorDraft, SelectedTarget};
use crate::i18n::{tr, Locale, TextKey};
use crate::ui::icons::{header_icon_button, mini_icon_button, UiIcon};
use crate::ui::theme::ThemePalette;
use egui::{CornerRadius, Margin, RichText, ScrollArea, Stroke, Ui};
use syssur_cmd::SyssurCommand;
use syssur_layout::{LayoutOutput, PortPlacement, PortSide};
use syssur_model::{DefinitionGraph, PortDirection};

pub(super) fn show(
    ui: &mut Ui,
    selected: &SelectedTarget,
    draft: &mut InspectorDraft,
    graph: &DefinitionGraph,
    active_layout: Option<&LayoutOutput>,
    locale: Locale,
) -> Option<InspectorAction> {
    let SelectedTarget::Port {
        node_key,
        owner_label,
        port_name,
        port_type,
        direction,
        is_conjugated,
        side,
        file,
    } = selected
    else {
        unreachable!()
    };
    let mut action = None;
    let panel_w = ui.available_width().max(200.0);
    let palette = ThemePalette::from_visuals(ui.visuals());

    let live_port = active_layout
        .and_then(|l| l.nodes.get(node_key))
        .and_then(|n| n.ports.iter().find(|p| p.name == *port_name));
    let live_usage = crate::views::resolve_port_usage(graph, node_key, None, port_name);
    let eff_conj = live_usage.as_ref().map_or_else(
        || live_port.map_or(*is_conjugated, |p| p.is_conjugated),
        |(u, _)| u.is_conjugated,
    );
    let explicit_dir = live_usage.as_ref().and_then(|(u, _)| u.explicit_direction);
    let eff_base_dir = live_port.map_or(*direction, |p| p.direction);
    let eff_type = live_port
        .and_then(|p| p.type_label.clone())
        .or_else(|| {
            live_usage
                .as_ref()
                .and_then(|(u, _)| u.port_def.as_ref().map(|d| d.short_name().to_string()))
        })
        .or_else(|| port_type.clone());
    let eff_side = live_port.map(|p| p.side).or(*side);
    let eff_dir = live_usage
        .as_ref()
        .map(|(u, _)| u.direction)
        .unwrap_or_else(|| eff_base_dir.effective_direction(eff_conj));
    let decl_file = live_usage
        .as_ref()
        .map(|(u, _)| u.span.file.as_str())
        .filter(|f| !f.is_empty())
        .unwrap_or(file.as_str())
        .to_string();
    let decl_span = live_usage
        .as_ref()
        .filter(|(u, _)| !u.span.file.is_empty() || u.span.end > u.span.start)
        .map(|(u, _)| (u.span.start, u.span.end));
    let decl_owner = live_usage.as_ref().and_then(|(_, o)| o.clone());

    let key = format!(
        "port:{node_key}:{port_name}:{eff_conj}:{:?}:{:?}:{:?}:{:?}",
        eff_type, eff_dir, explicit_dir, eff_side
    );
    if draft.synced_key != key {
        draft.synced_key = key;
        draft.name = port_name.clone();
    }

    let port_col = if eff_conj {
        palette.port_conjugated
    } else {
        palette.port_normal
    };

    // Pinned Port Header Card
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
                    if eff_conj { "~PORT" } else { "PORT" },
                    port_col,
                    port_col.gamma_multiply(0.16),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if header_icon_button(
                        ui,
                        UiIcon::Trash,
                        Some(palette.danger),
                        tr(locale, TextKey::CanvasPortDelete),
                        &palette,
                    )
                    .clicked()
                    {
                        action = Some(InspectorAction::ApplyCommand(
                            SyssurCommand::DeleteElement {
                                file: decl_file.clone(),
                                kind_hint: Some("port".to_string()),
                                name: port_name.clone(),
                            },
                        ));
                    }
                    if header_icon_button(
                        ui,
                        UiIcon::Code,
                        None,
                        tr(locale, TextKey::OpenInCode),
                        &palette,
                    )
                    .clicked()
                    {
                        action = Some(match decl_span {
                            Some((start, end)) if end > start => InspectorAction::JumpToSpan {
                                file: decl_file.clone(),
                                start,
                                end,
                            },
                            _ => InspectorAction::JumpToCode(decl_file.clone()),
                        });
                    }
                });
            });
            ui.add_space(3.0);
            let sig = match eff_type.as_deref() {
                Some(pt) if eff_conj => format!("{port_name} : ~{pt}"),
                Some(pt) => format!("{port_name} : {pt}"),
                None => port_name.clone(),
            };
            ui.label(
                RichText::new(sig)
                    .size(14.5)
                    .strong()
                    .color(palette.text_primary),
            );
            wrapped_label(
                ui,
                RichText::new(format!("{owner_label} › {port_name}"))
                    .small()
                    .monospace()
                    .color(palette.text_muted),
            );
        });
    ui.add_space(6.0);

    ScrollArea::vertical()
        .id_salt("inspector_port_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            section_card(
                ui,
                &palette,
                tr(locale, TextKey::InspSectionIdentity),
                None,
                |_| {},
                |ui| {
                    property_row(ui, 82.0, tr(locale, TextKey::FieldName), &palette, |ui| {
                        if let Some(new_name) = singleline_commit_field(
                            ui,
                            &mut draft.name,
                            port_name,
                            "portName",
                            &palette,
                        ) {
                            if !new_name.is_empty() && new_name != *port_name {
                                action = Some(InspectorAction::ApplyCommand(
                                    SyssurCommand::RenameElement {
                                        file: decl_file.clone(),
                                        old_name: port_name.clone(),
                                        new_name,
                                    },
                                ));
                            }
                        }
                    });
                    property_row(ui, 82.0, tr(locale, TextKey::InspOwner), &palette, |ui| {
                        wrapped_label(ui, RichText::new(owner_label).small());
                    });
                    if let Some(ref pt) = eff_type {
                        property_row(ui, 82.0, tr(locale, TextKey::InspPortDef), &palette, |ui| {
                            let label = if eff_conj {
                                format!("~{pt}")
                            } else {
                                pt.clone()
                            };
                            wrapped_label(ui, RichText::new(label).monospace().small());
                        });
                    }
                    let declared_label = match explicit_dir {
                        Some(d) => format!("{d:?}"),
                        None if eff_type.is_some() => format!("{eff_base_dir:?} (PortDef)"),
                        None => "InOut".to_string(),
                    };
                    property_row(
                        ui,
                        82.0,
                        tr(locale, TextKey::InspDeclaredDir),
                        &palette,
                        |ui| {
                            wrapped_label(ui, RichText::new(declared_label).small());
                        },
                    );
                },
            );
            ui.add_space(6.0);

            let wire_clicked = section_card(
                ui,
                &palette,
                "Direction & Placement",
                None,
                |ui| {
                    ui.small_button(tr(locale, TextKey::CanvasPortWire))
                        .clicked()
                },
                |ui| {
                    property_row(
                        ui,
                        82.0,
                        tr(locale, TextKey::InspEffectiveDir),
                        &palette,
                        |ui| {
                            ui.horizontal(|ui| {
                                let mut cur_dir = eff_dir;
                                if let Some(d) = segmented_tabs(
                                    ui,
                                    &mut cur_dir,
                                    &[
                                        (PortDirection::In, "in", None),
                                        (PortDirection::Out, "out", None),
                                        (PortDirection::InOut, "inout", None),
                                    ],
                                    &palette,
                                ) {
                                    let kw = match d {
                                        PortDirection::In => "in",
                                        PortDirection::Out => "out",
                                        PortDirection::InOut => "inout",
                                    };
                                    action = Some(InspectorAction::ApplyCommand(
                                        SyssurCommand::SetDirection {
                                            file: decl_file.clone(),
                                            owner_name: decl_owner.clone(),
                                            element_name: port_name.clone(),
                                            direction: Some(kw.to_string()),
                                        },
                                    ));
                                }
                                if explicit_dir.is_some()
                                    && eff_type.is_some()
                                    && mini_icon_button(
                                        ui,
                                        UiIcon::Reset,
                                        None,
                                        tr(locale, TextKey::CanvasPortInherit),
                                        &palette,
                                    )
                                    .clicked()
                                {
                                    action = Some(InspectorAction::ApplyCommand(
                                        SyssurCommand::SetDirection {
                                            file: decl_file.clone(),
                                            owner_name: decl_owner.clone(),
                                            element_name: port_name.clone(),
                                            direction: None,
                                        },
                                    ));
                                }
                            });
                        },
                    );
                    property_row(ui, 82.0, "Conjugation", &palette, |ui| {
                        if ui
                            .selectable_label(eff_conj, "~")
                            .on_hover_text(tr(locale, TextKey::CanvasPortToggleConj))
                            .clicked()
                        {
                            action = Some(InspectorAction::ApplyCommand(
                                SyssurCommand::TogglePortConjugation {
                                    file: decl_file.clone(),
                                    owner_name: decl_owner.clone(),
                                    port_name: port_name.clone(),
                                },
                            ));
                        }
                    });
                    let cur_offset = live_port.map_or(0.5, |p| p.offset);
                    let mut cur_side = eff_side;
                    let tip_t = tr(locale, TextKey::CanvasPortTop);
                    let tip_r = tr(locale, TextKey::CanvasPortRight);
                    let tip_b = tr(locale, TextKey::CanvasPortBottom);
                    let tip_l = tr(locale, TextKey::CanvasPortLeft);
                    let tip_a = tr(locale, TextKey::CanvasPortReset);
                    property_row(
                        ui,
                        82.0,
                        tr(locale, TextKey::InspBorderSide),
                        &palette,
                        |ui| {
                            if let Some(chosen) = segmented_tabs(
                                ui,
                                &mut cur_side,
                                &[
                                    (Some(PortSide::Top), "T", Some(tip_t)),
                                    (Some(PortSide::Right), "R", Some(tip_r)),
                                    (Some(PortSide::Bottom), "B", Some(tip_b)),
                                    (Some(PortSide::Left), "L", Some(tip_l)),
                                    (None, "Auto", Some(tip_a)),
                                ],
                                &palette,
                            ) {
                                action = Some(InspectorAction::MovePort {
                                    node_key: node_key.clone(),
                                    port_name: port_name.clone(),
                                    placement: chosen.map(|s| PortPlacement {
                                        side: s,
                                        offset: cur_offset,
                                    }),
                                });
                            }
                        },
                    );
                },
            );
            if wire_clicked {
                action = Some(InspectorAction::ArmPortWire {
                    node_key: node_key.clone(),
                    port_name: port_name.clone(),
                });
            }
        });
    action
}
