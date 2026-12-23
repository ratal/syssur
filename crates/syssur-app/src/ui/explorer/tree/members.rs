use super::*;

pub(in crate::ui::explorer) fn render_explorer_namespace_members(
    ui: &mut Ui,
    tree_view: &ExplorerTreeView<'_>,
    parent_pkg_id: Option<&ElementId>,
    child_depth: usize,
    actions: &mut ExplorerActions<'_>,
) -> bool {
    let ExplorerTreeView {
        graph,
        selected_target,
        filter_q: child_filter,
    } = *tree_view;
    let locale = actions.locale;
    let clipboard = actions.clipboard;
    let mut rendered_any = false;

    // Views
    let mut pkg_views: Vec<&syssur_model::ViewDef> = graph
        .views
        .values()
        .filter(|v| is_direct_namespace_child(parent_pkg_id, &v.id))
        .filter(|v| matches_filter_fields(child_filter, &v.name, &v.id, None, "view"))
        .collect();
    pkg_views.sort_by_key(|v| (!v.is_usage, v.name.clone()));
    for v in pkg_views {
        rendered_any = true;
        let selected = matches!(selected_target, SelectedTarget::Element(id) if id == &v.id);
        let view_label = if v.is_usage {
            format!("view {}", v.name)
        } else {
            format!("view def {}", v.name)
        };
        let resp = explorer_icon_row(
            ui,
            child_depth,
            ExplorerRowSpec {
                selected,
                category: CatalogCategory::ViewsAndMetadata,
                keyword: "view",
                is_def: !v.is_usage,
                label: view_label,
                payload: Some(v.id.clone()),
                cut_tag: cut_tag_for(locale, clipboard, &v.id),
            },
            &actions.navigation,
        );
        if resp.clicked() {
            actions.open_view_id = Some(v.id.clone());
            actions.select_elem = Some(v.id.clone());
        }
        resp.context_menu(|ui| {
            if ui.button(tr(locale, TextKey::CtxCut)).clicked() {
                actions.pending_clipboard = Some((v.id.clone(), ExplorerClipboardMode::Cut));
                ui.close();
            }
            if ui.button(tr(locale, TextKey::CtxCopy)).clicked() {
                actions.pending_clipboard = Some((v.id.clone(), ExplorerClipboardMode::Copy));
                ui.close();
            }
            ui.separator();
            if ui.button(tr(locale, TextKey::CtxRenameElement)).clicked() {
                actions.rename_req = Some((v.id.clone(), v.span.file.clone()));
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
                    file: v.span.file.clone(),
                    kind_hint: Some(if v.is_usage { "view" } else { "view def" }.into()),
                    name: v.name.clone(),
                });
                ui.close();
            }
        });
    }

    // Part definitions
    for pd in graph
        .part_defs
        .values()
        .filter(|d| is_direct_namespace_child(parent_pkg_id, &d.id))
        .filter(|d| matches_filter_fields(child_filter, &d.name, &d.id, None, "part def"))
    {
        rendered_any = true;
        let selected = matches!(selected_target, SelectedTarget::Element(id) if id == &pd.id);
        let resp = explorer_icon_row(
            ui,
            child_depth,
            ExplorerRowSpec {
                selected,
                category: CatalogCategory::Structure,
                keyword: "part",
                is_def: true,
                label: format!("part def {}", pd.name),
                payload: Some(pd.id.clone()),
                cut_tag: cut_tag_for(locale, clipboard, &pd.id),
            },
            &actions.navigation,
        );
        let default_view = if graph.sequences.contains_key(&pd.id) {
            ViewKind::Sequence
        } else {
            ViewKind::General
        };
        if resp.clicked() {
            actions.select_elem = Some(pd.id.clone());
            actions.open_root_id = Some((pd.id.clone(), default_view));
        }
        explorer_element_context_menu(
            &resp,
            &pd.id,
            &pd.name,
            "part def",
            &pd.span.file,
            Some(default_view),
            actions,
        );
    }

    // Top-level part usages
    for pu in graph
        .top_level_parts
        .values()
        .filter(|p| is_direct_namespace_child(parent_pkg_id, &p.id))
        .filter(|p| part_matches_filter(p, child_filter))
    {
        rendered_any = true;
        render_explorer_part(ui, pu, child_depth, true, selected_target, actions);
    }

    // Port definitions
    for pdef in graph
        .port_defs
        .values()
        .filter(|p| is_direct_namespace_child(parent_pkg_id, &p.id))
        .filter(|p| matches_filter_fields(child_filter, &p.name, &p.id, None, "port def"))
    {
        rendered_any = true;
        let selected = matches!(selected_target, SelectedTarget::Element(id) if id == &pdef.id);
        let resp = explorer_icon_row(
            ui,
            child_depth,
            ExplorerRowSpec {
                selected,
                category: CatalogCategory::PortsAndInterfaces,
                keyword: "port",
                is_def: true,
                label: format!("port def {}", pdef.name),
                payload: Some(pdef.id.clone()),
                cut_tag: cut_tag_for(locale, clipboard, &pdef.id),
            },
            &actions.navigation,
        );
        if resp.clicked() {
            actions.select_elem = Some(pdef.id.clone());
        }
        explorer_element_context_menu(
            &resp,
            &pdef.id,
            &pdef.name,
            "port def",
            &pdef.span.file,
            None,
            actions,
        );
    }

    // Actions
    for act in graph
        .actions
        .values()
        .filter(|a| is_direct_namespace_child(parent_pkg_id, &a.id))
        .filter(|a| action_matches_filter(a, child_filter))
    {
        rendered_any = true;
        render_explorer_action(ui, act, child_depth, selected_target, actions);
    }

    // States
    for st in graph
        .states
        .values()
        .filter(|s| is_direct_namespace_child(parent_pkg_id, &s.id))
        .filter(|s| state_matches_filter(s, child_filter))
    {
        rendered_any = true;
        render_explorer_state(ui, st, child_depth, selected_target, actions);
    }

    // Requirements
    for req in graph
        .requirements
        .values()
        .filter(|r| is_direct_namespace_child(parent_pkg_id, &r.id))
        .filter(|r| {
            matches_filter_fields(
                child_filter,
                &r.name,
                &r.id,
                r.short_id.as_deref(),
                "requirement",
            )
        })
    {
        rendered_any = true;
        let selected = matches!(selected_target, SelectedTarget::Element(id) if id == &req.id);
        let badge = req
            .short_id
            .as_deref()
            .map(|s| format!("[{s}] "))
            .unwrap_or_default();
        let resp = explorer_icon_row(
            ui,
            child_depth,
            ExplorerRowSpec {
                selected,
                category: CatalogCategory::CalcConstraintsRequirements,
                keyword: "requirement",
                is_def: !req.is_usage,
                label: format!("req {badge}{}", req.name),
                payload: Some(req.id.clone()),
                cut_tag: cut_tag_for(locale, clipboard, &req.id),
            },
            &actions.navigation,
        );
        if resp.clicked() {
            actions.select_elem = Some(req.id.clone());
        }
        explorer_element_context_menu(
            &resp,
            &req.id,
            &req.name,
            if req.is_usage {
                "requirement"
            } else {
                "requirement def"
            },
            &req.span.file,
            None,
            actions,
        );
    }

    // Generic SysML v2 Clause 7 elements
    for elem in graph
        .generic_elements
        .values()
        .filter(|g| is_direct_namespace_child(parent_pkg_id, &g.id))
        .filter(|g| {
            matches_filter_fields(
                child_filter,
                &g.name,
                &g.id,
                g.type_ref.as_ref().map(|t| t.as_str()),
                short_kind_tag(g.kind, g.is_def),
            )
        })
    {
        rendered_any = true;
        let selected = matches!(selected_target, SelectedTarget::Element(id) if id == &elem.id);
        let tag = short_kind_tag(elem.kind, elem.is_def);
        let (cat, kw) = generic_element_icon_spec(elem.kind);
        let display_label = if elem.kind == SysmlElementKind::Comment && elem.is_anonymous {
            let preview = elem
                .doc
                .as_deref()
                .map(|d| d.lines().next().unwrap_or("").trim())
                .filter(|s| !s.is_empty())
                .map(|s| {
                    let short: String = s.chars().take(28).collect();
                    if s.chars().count() > 28 {
                        format!("{tag} \"{short}…\"")
                    } else {
                        format!("{tag} \"{short}\"")
                    }
                });
            preview.unwrap_or_else(|| format!("{tag} {}", elem.name))
        } else {
            format!("{tag} {}", elem.name)
        };
        let resp = explorer_icon_row(
            ui,
            child_depth,
            ExplorerRowSpec {
                selected,
                category: cat,
                keyword: kw,
                is_def: elem.is_def,
                label: display_label,
                payload: Some(elem.id.clone()),
                cut_tag: cut_tag_for(locale, clipboard, &elem.id),
            },
            &actions.navigation,
        );
        let inspect_kind = if graph.sequences.contains_key(&elem.id) {
            Some(ViewKind::Sequence)
        } else if matches!(
            elem.kind,
            SysmlElementKind::Viewpoint
                | SysmlElementKind::UseCase
                | SysmlElementKind::Case
                | SysmlElementKind::AnalysisCase
                | SysmlElementKind::VerificationCase
                | SysmlElementKind::Occurrence
                | SysmlElementKind::Timeslice
                | SysmlElementKind::Snapshot
                | SysmlElementKind::EventOccurrence
                | SysmlElementKind::Item
                | SysmlElementKind::Allocation
        ) {
            Some(ViewKind::General)
        } else {
            None
        };
        if resp.clicked() {
            actions.select_elem = Some(elem.id.clone());
            if let Some(kind) = inspect_kind {
                actions.open_root_id = Some((elem.id.clone(), kind));
            }
        }
        explorer_element_context_menu(
            &resp,
            &elem.id,
            &elem.name,
            tag,
            &elem.span.file,
            inspect_kind,
            actions,
        );
    }

    rendered_any
}
