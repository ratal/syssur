use super::*;

pub(super) fn explorer_element_context_menu(
    resp: &egui::Response,
    id: &ElementId,
    name: &str,
    kind_hint: &str,
    file: &str,
    inspect_kind: Option<ViewKind>,
    actions: &mut ExplorerActions<'_>,
) {
    if let Some(&impact) = actions.suspect_elements.get(id) {
        let color = match impact {
            syssur_model::SuspectImpact::Direct => Color32::from_rgb(235, 130, 45),
            syssur_model::SuspectImpact::Transitive => Color32::from_rgb(230, 185, 65),
        };
        let rect = resp.rect;
        let badge_pos = egui::pos2(
            (rect.right() - 10.0).max(rect.left() + 6.0),
            rect.center().y,
        );
        let painter = egui::Painter::new(resp.ctx.clone(), resp.layer_id, rect);
        painter.text(
            badge_pos,
            egui::Align2::CENTER_CENTER,
            "!",
            egui::FontId::proportional(11.0),
            color,
        );
    }
    let locale = actions.locale;
    resp.context_menu(|ui| {
        if let Some(vk) = inspect_kind {
            if ui.button(tr(locale, TextKey::CtxInspectAsRoot)).clicked() {
                actions.open_root_id = Some((id.clone(), vk));
                ui.close();
            }
        }
        if ui.button(tr(locale, TextKey::CtxCut)).clicked() {
            actions.pending_clipboard = Some((id.clone(), ExplorerClipboardMode::Cut));
            ui.close();
        }
        if ui.button(tr(locale, TextKey::CtxCopy)).clicked() {
            actions.pending_clipboard = Some((id.clone(), ExplorerClipboardMode::Copy));
            ui.close();
        }
        ui.separator();
        ui.menu_button(tr(locale, TextKey::ExplorerTransform), |ui| {
            if ui.button(tr(locale, TextKey::ExplorerDefUsage)).clicked() {
                actions.pending_cmd = Some(SyssurCommand::ToggleDefUsage {
                    file: file.to_string(),
                    element_name: name.to_string(),
                });
                ui.close();
            }
            for m in ["abstract", "variation", "variant", "individual", "ref"] {
                let lbl = tr_args(
                    locale,
                    "explorer-toggle-modifier",
                    &[("modifier", FluentValue::from(m))],
                );
                if ui.button(lbl).clicked() {
                    actions.pending_cmd = Some(SyssurCommand::ToggleModifier {
                        file: file.to_string(),
                        element_name: name.to_string(),
                        modifier: m.to_string(),
                    });
                    ui.close();
                }
            }
        });
        if ui.button(tr(locale, TextKey::CtxRenameElement)).clicked() {
            actions.rename_req = Some((id.clone(), file.to_string()));
            ui.close();
        }
        if ui
            .button(
                RichText::new(tr(locale, TextKey::DeleteElement))
                    .color(Color32::from_rgb(245, 115, 115)),
            )
            .clicked()
        {
            actions.pending_cmd = Some(SyssurCommand::DeleteElement {
                file: file.to_string(),
                kind_hint: Some(kind_hint.to_string()),
                name: name.to_string(),
            });
            ui.close();
        }
    });
}
