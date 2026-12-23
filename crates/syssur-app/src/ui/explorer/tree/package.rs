use super::*;

pub(in crate::ui::explorer) fn render_explorer_package(
    ui: &mut Ui,
    tree_view: &ExplorerTreeView<'_>,
    pkg: &PackageNode,
    depth: usize,
    explorer_search: &mut String,
    actions: &mut ExplorerActions<'_>,
) {
    let ExplorerTreeView {
        graph,
        selected_target,
        filter_q,
    } = *tree_view;
    let locale = actions.locale;
    let clipboard = actions.clipboard;
    let pkg_selected = matches!(selected_target, SelectedTarget::Element(id) if id == &pkg.id);
    let pkg_direct_match =
        !filter_q.is_empty() && matches_filter_fields(filter_q, &pkg.name, &pkg.id, None, "pkg");
    let child_filter = if pkg_direct_match { "" } else { filter_q };
    let pkg_prefix_lbl = if pkg.is_library && pkg.is_standard {
        format!("std lib {}", pkg.name)
    } else if pkg.is_library {
        format!("lib {}", pkg.name)
    } else {
        format!("pkg {}", pkg.name)
    };
    let draggable_pkg = (!pkg.is_library || !pkg.is_standard).then(|| pkg.id.clone());
    let header_resp = explorer_collapsing_with_icon(
        ui,
        ("exp_pkg", pkg.id.as_str()),
        depth == 0,
        depth,
        ExplorerRowSpec {
            selected: pkg_selected,
            category: CatalogCategory::NamespacesAndAnnotations,
            keyword: "package",
            is_def: false,
            label: pkg_prefix_lbl,
            payload: draggable_pkg,
            cut_tag: cut_tag_for(locale, clipboard, &pkg.id),
        },
        actions.navigation.clone(),
        |ui| {
            let child_depth = depth + 1;
            let mut child_pkgs: Vec<_> = graph
                .packages
                .values()
                .filter(|p| is_direct_pkg_child(&pkg.id, &p.id))
                .filter(|p| {
                    child_filter.is_empty() || package_matches_filter(graph, p, child_filter)
                })
                .collect();
            child_pkgs.sort_by(|a, b| a.span.cmp(&b.span).then_with(|| a.id.cmp(&b.id)));
            let child_view = ExplorerTreeView {
                graph,
                selected_target,
                filter_q: child_filter,
            };
            for child_pkg in child_pkgs {
                render_explorer_package(
                    ui,
                    &child_view,
                    child_pkg,
                    child_depth,
                    explorer_search,
                    actions,
                );
            }
            render_explorer_namespace_members(ui, &child_view, Some(&pkg.id), child_depth, actions);
            if !pkg.filtered_members.is_empty() {
                let filtered_lbl = tr_args(
                    locale,
                    "explorer-filtered-imports",
                    &[("count", FluentValue::from(pkg.filtered_members.len()))],
                );
                explorer_collapsing_with_icon(
                    ui,
                    ("pkg_filtered", &pkg.id.0),
                    true,
                    child_depth,
                    ExplorerRowSpec {
                        selected: false,
                        category: CatalogCategory::NamespacesAndAnnotations,
                        keyword: "filter",
                        is_def: false,
                        label: filtered_lbl,
                        payload: None,
                        cut_tag: None,
                    },
                    actions.navigation.clone(),
                    |ui| {
                        let row_h = explorer_row_height(ui);
                        for mid in &pkg.filtered_members {
                            let selected =
                                matches!(selected_target, SelectedTarget::Element(id) if id == mid);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 0.0;
                                paint_tree_indent(ui, child_depth + 1, row_h, false);
                                if ui.selectable_label(selected, mid.short_name()).clicked() {
                                    actions.select_elem = Some(mid.clone());
                                }
                            });
                        }
                    },
                );
            }
        },
    );

    if let Some(dragged) = header_resp.dnd_hover_payload::<ElementId>() {
        let check = can_transfer_in_explorer(graph, &dragged, &pkg.id, TransferMode::Move);
        let valid = check.is_ok();
        if ui.is_rect_visible(header_resp.rect) {
            if valid {
                ui.painter().rect_filled(
                    header_resp.rect,
                    3.0,
                    Color32::from_rgba_unmultiplied(66, 150, 250, 45),
                );
                ui.painter().rect_stroke(
                    header_resp.rect,
                    3.0,
                    Stroke::new(1.5, Color32::from_rgb(96, 175, 255)),
                    StrokeKind::Inside,
                );
            } else {
                ui.painter().rect_stroke(
                    header_resp.rect,
                    3.0,
                    Stroke::new(1.5, Color32::from_rgb(235, 95, 95)),
                    StrokeKind::Inside,
                );
            }
        }
        let hint = match check {
            Ok(()) => tr_args(
                locale,
                "explorer-dnd-move",
                &[
                    ("src", FluentValue::from(dragged.short_name())),
                    ("dst", FluentValue::from(pkg.name.as_str())),
                ],
            ),
            Err(reason_key) => tr(locale, reason_key).to_string(),
        };
        actions.hover_drag_hint = Some((hint, valid));
    }

    if let Some(dropped) = header_resp.dnd_release_payload::<ElementId>() {
        match can_transfer_in_explorer(graph, &dropped, &pkg.id, TransferMode::Move) {
            Ok(()) => {
                actions.pending_transfer =
                    Some(((*dropped).clone(), pkg.id.clone(), TransferMode::Move));
            }
            Err(reason_key) => {
                let reason = tr(locale, reason_key);
                actions.pending_status = Some(tr_args(
                    locale,
                    "explorer-dnd-blocked",
                    &[("reason", FluentValue::from(reason))],
                ));
            }
        }
    }

    if header_resp.clicked() {
        actions.select_elem = Some(pkg.id.clone());
    }
    egui::Popup::context_menu(&header_resp)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_min_width(240.0);
            if ui
                .button(tr(locale, TextKey::ExplorerOpenPkgDiagram))
                .clicked()
            {
                actions.open_root_id = Some((pkg.id.clone(), ViewKind::General));
                ui.close();
            }
            ui.separator();
            ui.add(
                TextEdit::singleline(explorer_search)
                    .hint_text(tr(locale, TextKey::ExplorerSearchCreateHint)),
            );
            let q = explorer_search.trim().to_string();
            ui.separator();

            if !q.is_empty() {
                if let Some(item) = show_create_submenus(ui, &q, CreateContext::PackageExplorer) {
                    actions.pending_catalog =
                        Some((item, Some(pkg.name.clone()), pkg.span.file.clone()));
                    ui.close();
                }
            } else {
                ui.menu_button(tr(locale, TextKey::ExplorerCreateInPkg), |ui| {
                    if let Some(item) = show_create_submenus(ui, "", CreateContext::PackageExplorer)
                    {
                        actions.pending_catalog =
                            Some((item, Some(pkg.name.clone()), pkg.span.file.clone()));
                        ui.close();
                    }
                });
                ui.menu_button(tr(locale, TextKey::ExplorerTransformPkg), |ui| {
                    if ui
                        .button(tr(locale, TextKey::ExplorerToggleLibPkg))
                        .clicked()
                    {
                        actions.pending_cmd = Some(SyssurCommand::ToggleModifier {
                            file: pkg.span.file.clone(),
                            element_name: pkg.name.clone(),
                            modifier: "library".to_string(),
                        });
                        ui.close();
                    }
                    if ui
                        .button(tr(locale, TextKey::ExplorerToggleStdlibPkg))
                        .clicked()
                    {
                        actions.pending_cmd = Some(SyssurCommand::ToggleModifier {
                            file: pkg.span.file.clone(),
                            element_name: pkg.name.clone(),
                            modifier: "standard".to_string(),
                        });
                        ui.close();
                    }
                });
            }

            ui.separator();
            if ui.button(tr(locale, TextKey::CtxCut)).clicked() {
                actions.pending_clipboard = Some((pkg.id.clone(), ExplorerClipboardMode::Cut));
                ui.close();
            }
            if ui.button(tr(locale, TextKey::CtxCopy)).clicked() {
                actions.pending_clipboard = Some((pkg.id.clone(), ExplorerClipboardMode::Copy));
                ui.close();
            }
            if let Some(cb) = clipboard {
                let mode = match cb.mode {
                    ExplorerClipboardMode::Cut => TransferMode::Move,
                    ExplorerClipboardMode::Copy => TransferMode::Copy,
                };
                let can_paste =
                    can_transfer_in_explorer(graph, &cb.element_id, &pkg.id, mode).is_ok();
                let paste_lbl = format!(
                    "{} '{}'",
                    tr(locale, TextKey::CtxPaste),
                    cb.element_id.short_name()
                );
                if ui
                    .add_enabled(can_paste, egui::Button::new(paste_lbl))
                    .clicked()
                {
                    actions.pending_transfer = Some((cb.element_id.clone(), pkg.id.clone(), mode));
                    ui.close();
                }
            }

            ui.separator();
            if ui.button(tr(locale, TextKey::CtxRenameElement)).clicked() {
                actions.rename_req = Some((pkg.id.clone(), pkg.span.file.clone()));
                ui.close();
            }
            if !(pkg.is_library && pkg.is_standard)
                && ui
                    .button(tr(locale, TextKey::CtxMovePackageToFile))
                    .clicked()
            {
                actions.split_pkg_req = Some(pkg.id.clone());
                ui.close();
            }
            if ui
                .button(
                    RichText::new(tr(locale, TextKey::DeletePackage))
                        .color(Color32::from_rgb(245, 115, 115)),
                )
                .clicked()
            {
                actions.pending_cmd = Some(SyssurCommand::DeleteElement {
                    file: pkg.span.file.clone(),
                    kind_hint: Some("package".to_string()),
                    name: pkg.name.clone(),
                });
                ui.close();
            }
        });
}
