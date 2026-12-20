use super::*;

pub(super) fn render_header_card(ui: &mut Ui, ctx: &mut DetailsCtx<'_>) {
    let DetailsCtx {
        info,
        badge_col,
        panel_w,
        palette,
        locale,
        action,
        ..
    } = ctx;
    let locale = *locale;
    let action: &mut Option<InspectorAction> = action;
    let badge_col = *badge_col;
    let panel_w = *panel_w;
    let palette: &ThemePalette = palette;
    let info: &ResolvedDetails = info;
    // 1. Pinned Full-Width Header Card (fixed above vertical scroll)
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
                    &info.kind_label.to_uppercase(),
                    badge_col,
                    badge_col.gamma_multiply(0.16),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if header_icon_button(
                        ui,
                        UiIcon::Trash,
                        Some(palette.danger),
                        tr(locale, TextKey::DeleteElement),
                        palette,
                    )
                    .clicked()
                    {
                        *action = Some(InspectorAction::ApplyCommand(
                            SyssurCommand::DeleteElement {
                                file: info.source_file.clone(),
                                kind_hint: info.kind_hint.clone(),
                                name: info.short_name.clone(),
                            },
                        ));
                    }
                    if header_icon_button(
                        ui,
                        UiIcon::Copy,
                        None,
                        tr(locale, TextKey::InspCopyId),
                        palette,
                    )
                    .clicked()
                    {
                        ui.ctx().copy_text(info.qualified_name.clone());
                    }
                    if !info.source_file.is_empty()
                        && header_icon_button(
                            ui,
                            UiIcon::Code,
                            None,
                            tr(locale, TextKey::OpenInCode),
                            palette,
                        )
                        .clicked()
                    {
                        *action = Some(match info.source_span {
                            Some((start, end)) => InspectorAction::JumpToSpan {
                                file: info.source_file.clone(),
                                start,
                                end,
                            },
                            None => InspectorAction::JumpToCode(info.source_file.clone()),
                        });
                    }
                    if info.supports_def_usage
                        && header_icon_button(
                            ui,
                            UiIcon::Swap,
                            Some(palette.accent),
                            "Def <-> Usage",
                            palette,
                        )
                        .clicked()
                    {
                        *action = Some(InspectorAction::ApplyCommand(
                            SyssurCommand::ToggleDefUsage {
                                file: info.source_file.clone(),
                                element_name: info.short_name.clone(),
                            },
                        ));
                    }
                });
            });

            ui.add_space(5.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(&info.short_name)
                        .size(15.5)
                        .strong()
                        .color(palette.text_primary),
                );
                if let Some(ref sid) = info.short_id {
                    pill_badge(ui, &format!("<{sid}>"), palette.info, palette.panel_bg);
                }
            });
            ui.add_space(2.0);
            wrapped_label(
                ui,
                RichText::new(info.qualified_name.replace("::", " › "))
                    .small()
                    .monospace()
                    .color(palette.text_muted),
            );
            if !info.source_file.is_empty() {
                ui.add_space(2.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(&info.source_file)
                            .small()
                            .color(palette.text_muted.gamma_multiply(0.85)),
                    )
                    .truncate(),
                )
                .on_hover_text(&info.source_file);
            }
            if let Some(ref origin) = info.origin_label {
                ui.add_space(3.0);
                pill_badge(ui, origin, palette.info, palette.info.gamma_multiply(0.14));
            }
        });
    ui.add_space(6.0);
}
