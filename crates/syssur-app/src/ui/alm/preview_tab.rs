use super::*;

pub(super) fn render_preview_tab(
    ctx: &egui::Context,
    ui: &mut Ui,
    state: &mut AlmModalState,
    modal_ctx: &AlmModalContext<'_>,
    palette: &ThemePalette,
) {
    let AlmModalContext {
        files,
        graph,
        ws_url,
        locale,
        ..
    } = *modal_ctx;
    let mut trigger_diff = false;
    let mut trigger_sync = false;

    ui.horizontal(|ui| {
        ui.label(tr(locale, TextKey::AlmDirection));
        egui::ComboBox::from_id_salt("alm_direction_combo")
            .selected_text(state.direction.display_name())
            .show_ui(ui, |ui| {
                for dir in [
                    SyncDirection::Bidirectional,
                    SyncDirection::Pull,
                    SyncDirection::Push,
                ] {
                    ui.selectable_value(&mut state.direction, dir, dir.display_name());
                }
            });
        if ui
            .add_enabled(
                !state.busy,
                egui::Button::new(tr(locale, TextKey::AlmPreviewDiff)),
            )
            .clicked()
        {
            trigger_diff = true;
        }
        let has_selected = state.plan.as_ref().is_some_and(|p| {
            p.items
                .iter()
                .any(|i| i.selected && i.action != SyncActionKind::Unchanged)
        });
        if ui
            .add_enabled(
                !state.busy && has_selected,
                egui::Button::new(tr(locale, TextKey::AlmApplySync)),
            )
            .clicked()
        {
            trigger_sync = true;
        }
    });
    ui.separator();

    if let Some(ref mut plan) = state.plan {
        ScrollArea::vertical()
            .id_salt("alm_diff_items_scroll")
            .show(ui, |ui| {
                for (idx, item) in plan.items.iter_mut().enumerate() {
                    let badge_color = match item.action {
                        SyncActionKind::PullCreate | SyncActionKind::PushCreate => palette.success,
                        SyncActionKind::PullUpdate | SyncActionKind::PushUpdate => palette.info,
                        SyncActionKind::Conflict => palette.danger,
                        SyncActionKind::Unchanged => palette.text_muted,
                    };
                    ui.horizontal(|ui| {
                        let enabled = item.action != SyncActionKind::Unchanged;
                        ui.add_enabled(enabled, egui::Checkbox::without_text(&mut item.selected));
                        ui.label(
                            RichText::new(format!("[{}]", item.action.display_name()))
                                .small()
                                .strong()
                                .color(badge_color),
                        );
                        ui.label(&item.summary);
                        if item.action == SyncActionKind::Conflict {
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    egui::ComboBox::from_id_salt(("alm_conflict_res", idx))
                                        .selected_text(item.resolution.display_name())
                                        .width(170.0)
                                        .show_ui(ui, |ui| {
                                            for r in [
                                                ConflictResolution::Skip,
                                                ConflictResolution::KeepLocal,
                                                ConflictResolution::TakeRemote,
                                            ] {
                                                ui.selectable_value(
                                                    &mut item.resolution,
                                                    r,
                                                    r.display_name(),
                                                );
                                            }
                                        });
                                },
                            );
                        }
                    });
                }
            });
    } else {
        ui.label(
            RichText::new(
                "Run Preview Diff to inspect local vs remote requirements and constraints.",
            )
            .weak(),
        );
    }

    if trigger_diff {
        state.spawn_preview_diff(ctx, files, graph, ws_url);
    }
    if trigger_sync {
        state.spawn_execute_sync(ctx, files, graph, ws_url);
    }
}
