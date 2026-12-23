use super::super::{
    kind_badge_color, pill_badge, property_row, relationship_kind_info, section_card,
    singleline_commit_field, wrapped_label,
};
use super::super::{InspectorAction, InspectorDraft, SelectedTarget};
use crate::i18n::{tr, Locale, TextKey};
use crate::ui::icons::{header_icon_button, mini_icon_button, UiIcon};
use crate::ui::theme::ThemePalette;
use egui::{CornerRadius, Margin, RichText, ScrollArea, Stroke, Ui};
use syssur_cmd::SyssurCommand;
use syssur_model::RelationshipKind;

pub(super) fn show(
    ui: &mut Ui,
    selected: &SelectedTarget,
    draft: &mut InspectorDraft,
    locale: Locale,
) -> Option<InspectorAction> {
    let SelectedTarget::Edge {
        name,
        source,
        target,
        source_port,
        target_port,
        kind,
        type_name,
        owner_scope,
        trigger,
        guard,
        effect,
        span,
        file,
    } = selected
    else {
        unreachable!()
    };
    let mut action = None;
    let panel_w = ui.available_width().max(200.0);
    let palette = ThemePalette::from_visuals(ui.visuals());

    let key = format!(
        "edge:{:?}:{source}->{target}:{kind:?}:{:?}:{:?}:{:?}:{:?}",
        name, type_name, trigger, guard, effect
    );
    if draft.synced_key != key {
        draft.synced_key = key;
        draft.trigger = trigger.clone().unwrap_or_default();
        draft.guard = guard.clone().unwrap_or_default();
        draft.effect = effect.clone().unwrap_or_default();
    }

    let (disp_name, sysml_kw, summary) = relationship_kind_info(*kind);
    let badge_col = kind_badge_color(disp_name, Some(sysml_kw), &palette);

    // Pinned Edge Header Card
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
                    &format!("{disp_name} [{sysml_kw}]"),
                    badge_col,
                    badge_col.gamma_multiply(0.16),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if let Some(sp) = span {
                        if header_icon_button(
                            ui,
                            UiIcon::Trash,
                            Some(palette.danger),
                            tr(locale, TextKey::CanvasEdgeDelete),
                            &palette,
                        )
                        .clicked()
                        {
                            action =
                                Some(InspectorAction::ApplyCommand(SyssurCommand::DeleteSpan {
                                    file: file.clone(),
                                    start: sp.start,
                                    end: sp.end,
                                    label: format!("{disp_name} {source} -> {target}"),
                                }));
                        }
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
                        action = Some(match span {
                            Some(sp) if !sp.file.is_empty() => InspectorAction::JumpToSpan {
                                file: sp.file.clone(),
                                start: sp.start,
                                end: sp.end,
                            },
                            _ => InspectorAction::JumpToCode(file.clone()),
                        });
                    }
                });
            });
            ui.add_space(3.0);
            let heading = name
                .as_deref()
                .filter(|n| !n.is_empty())
                .map(|n| n.to_string())
                .unwrap_or_else(|| format!("{source} -> {target}"));
            ui.label(
                RichText::new(heading)
                    .size(14.5)
                    .strong()
                    .color(palette.text_primary),
            );
            wrapped_label(ui, RichText::new(summary).small().color(palette.text_muted));
        });
    ui.add_space(6.0);

    ScrollArea::vertical()
        .id_salt("inspector_edge_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            section_card(
                ui,
                &palette,
                tr(locale, TextKey::InspSectionIdentity),
                None,
                |_| {},
                |ui| {
                    let from_str = match source_port {
                        Some(sp) => format!("{source}.{sp}"),
                        None => source.clone(),
                    };
                    let to_str = match target_port {
                        Some(tp) => format!("{target}.{tp}"),
                        None => target.clone(),
                    };
                    property_row(ui, 82.0, "From", &palette, |ui| {
                        wrapped_label(ui, RichText::new(&from_str).monospace().small());
                    });
                    property_row(ui, 82.0, "To", &palette, |ui| {
                        wrapped_label(ui, RichText::new(&to_str).monospace().small());
                    });
                    if let Some(tn) = type_name {
                        property_row(ui, 82.0, "Interface", &palette, |ui| {
                            wrapped_label(ui, RichText::new(tn).small());
                        });
                    }
                    if let Some(owner) = owner_scope {
                        property_row(ui, 82.0, "Owner", &palette, |ui| {
                            wrapped_label(ui, RichText::new(owner).small());
                        });
                    }
                    if !file.is_empty() {
                        property_row(
                            ui,
                            82.0,
                            tr(locale, TextKey::FieldSourceFile),
                            &palette,
                            |ui| {
                                wrapped_label(ui, RichText::new(file).small().weak());
                            },
                        );
                    }
                },
            );

            if *kind == RelationshipKind::Succession {
                ui.add_space(6.0);
                let cur_guard = guard.as_deref().unwrap_or("");
                let clear_clicked = section_card(
                    ui,
                    &palette,
                    tr(locale, TextKey::FieldGuard),
                    None,
                    |ui| {
                        !cur_guard.is_empty()
                            && mini_icon_button(
                                ui,
                                UiIcon::Trash,
                                Some(palette.danger),
                                tr(locale, TextKey::ClearGuard),
                                &palette,
                            )
                            .clicked()
                    },
                    |ui| {
                        if let Some(new_g) = singleline_commit_field(
                            ui,
                            &mut draft.guard,
                            cur_guard,
                            "condition...",
                            &palette,
                        ) {
                            action = Some(InspectorAction::ApplyCommand(
                                SyssurCommand::UpdateSuccessionGuard {
                                    file: file.clone(),
                                    source: source.clone(),
                                    target: target.clone(),
                                    new_guard: new_g,
                                },
                            ));
                        }
                    },
                );
                if clear_clicked {
                    draft.guard.clear();
                    action = Some(InspectorAction::ApplyCommand(
                        SyssurCommand::UpdateSuccessionGuard {
                            file: file.clone(),
                            source: source.clone(),
                            target: target.clone(),
                            new_guard: String::new(),
                        },
                    ));
                }
            } else if *kind == RelationshipKind::Transition {
                ui.add_space(6.0);
                let cur_t = trigger.as_deref().unwrap_or("");
                let cur_g = guard.as_deref().unwrap_or("");
                let cur_e = effect.as_deref().unwrap_or("");
                section_card(
                    ui,
                    &palette,
                    "Transition",
                    None,
                    |_| {},
                    |ui| {
                        let mut committed = false;
                        property_row(ui, 82.0, "accept", &palette, |ui| {
                            if singleline_commit_field(
                                ui,
                                &mut draft.trigger,
                                cur_t,
                                "signal / event",
                                &palette,
                            )
                            .is_some()
                            {
                                committed = true;
                            }
                        });
                        property_row(ui, 82.0, "if (guard)", &palette, |ui| {
                            if singleline_commit_field(
                                ui,
                                &mut draft.guard,
                                cur_g,
                                "boolean expr",
                                &palette,
                            )
                            .is_some()
                            {
                                committed = true;
                            }
                        });
                        property_row(ui, 82.0, "do (effect)", &palette, |ui| {
                            if singleline_commit_field(
                                ui,
                                &mut draft.effect,
                                cur_e,
                                "action",
                                &palette,
                            )
                            .is_some()
                            {
                                committed = true;
                            }
                        });
                        if committed {
                            action = Some(InspectorAction::ApplyCommand(
                                SyssurCommand::UpdateTransition {
                                    file: file.clone(),
                                    source: source.clone(),
                                    target: target.clone(),
                                    trigger: draft.trigger.trim().to_string(),
                                    guard: draft.guard.trim().to_string(),
                                    effect: draft.effect.trim().to_string(),
                                },
                            ));
                        }
                    },
                );
            }
        });
    action
}
