use super::filter::{
    action_matches_filter, is_direct_namespace_child, is_direct_pkg_child, matches_filter_fields,
    package_matches_filter, part_matches_filter, state_matches_filter,
};
use super::{can_transfer_in_explorer, cut_tag_for, ExplorerActions};
use crate::app::ExplorerClipboardMode;
use crate::catalog::{paint_kind_icon, show_create_submenus, CatalogCategory, CreateContext};
use crate::i18n::{tr, tr_args, FluentValue, TextKey};
use crate::ui::inspector::SelectedTarget;
use crate::ui::theme::ThemePalette;
use egui::{Color32, RichText, Stroke, StrokeKind, TextEdit, Ui};
use std::cell::RefCell;
use std::rc::Rc;
use syssur_cmd::{SyssurCommand, TransferMode};
use syssur_model::{
    ActionNode, ActionNodeKind, DefinitionGraph, ElementId, FeatureOrigin, InstanceNode,
    InstancePath, PackageNode, StateNode, SysmlElementKind, ViewKind,
};

pub(super) struct ExplorerTreeView<'a> {
    pub graph: &'a DefinitionGraph,
    pub selected_target: &'a SelectedTarget,
    pub filter_q: &'a str,
}

#[derive(Clone, Debug)]
pub(super) struct ExplorerVisibleRow {
    pub id: ElementId,
    pub depth: usize,
    pub can_expand: bool,
    pub expanded: bool,
    pub has_focus: bool,
}

#[derive(Clone, Debug)]
pub(super) struct ExplorerNavigation {
    pub open_override: Option<bool>,
    pub node_open: Option<(ElementId, bool)>,
    pub reveal_target: Option<ElementId>,
    pub scroll_target: Option<ElementId>,
    pub focused_id: Option<ElementId>,
    pub pending_focus: Option<ElementId>,
    pub filter_active: bool,
    pub visible_rows: Rc<RefCell<Vec<ExplorerVisibleRow>>>,
    pub row_focus_request: Rc<RefCell<Option<ElementId>>>,
}

struct ExplorerRowSpec<'a> {
    selected: bool,
    category: CatalogCategory,
    keyword: &'a str,
    is_def: bool,
    label: String,
    payload: Option<ElementId>,
    cut_tag: Option<&'a str>,
}

pub(super) fn render_explorer_package(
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

pub(super) fn render_explorer_namespace_members(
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

fn explorer_element_context_menu(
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

pub(super) fn short_kind_tag(kind: SysmlElementKind, is_def: bool) -> &'static str {
    match (kind, is_def) {
        (SysmlElementKind::Attribute, true) => "attr def",
        (SysmlElementKind::Attribute, false) => "attr",
        (SysmlElementKind::Enum, _) => "enum def",
        (SysmlElementKind::Item, true) => "item def",
        (SysmlElementKind::Item, false) => "item",
        (SysmlElementKind::Occurrence, true) => "occ def",
        (SysmlElementKind::Occurrence, false) => "occ",
        (SysmlElementKind::Interface, true) => "iface def",
        (SysmlElementKind::Interface, false) => "iface",
        (SysmlElementKind::Allocation, true) => "alloc def",
        (SysmlElementKind::Allocation, false) => "alloc",
        (SysmlElementKind::Connection, true) => "conn def",
        (SysmlElementKind::Connection, false) => "conn",
        (SysmlElementKind::Flow, true) => "flow def",
        (SysmlElementKind::Flow, false) => "flow",
        (SysmlElementKind::Constraint, true) => "constr def",
        (SysmlElementKind::Constraint, false) => "constr",
        (SysmlElementKind::Concern, _) => "concern",
        (SysmlElementKind::Calc, true) => "calc def",
        (SysmlElementKind::Calc, false) => "calc",
        (SysmlElementKind::UseCase, true) => "use case def",
        (SysmlElementKind::UseCase, false) => "use case",
        (SysmlElementKind::AnalysisCase, _) => "analysis",
        (SysmlElementKind::VerificationCase, _) => "verif",
        (SysmlElementKind::Case, _) => "case",
        (SysmlElementKind::Viewpoint, _) => "viewpoint",
        (SysmlElementKind::Rendering, _) => "rendering",
        (SysmlElementKind::Metadata, _) => "metadata",
        (SysmlElementKind::Comment, _) => "comment",
        (SysmlElementKind::Alias, _) => "alias",
        _ => "elem",
    }
}

fn generic_element_icon_spec(kind: SysmlElementKind) -> (CatalogCategory, &'static str) {
    match kind {
        SysmlElementKind::Attribute => (CatalogCategory::Structure, "attribute"),
        SysmlElementKind::Enum => (CatalogCategory::Structure, "enum"),
        SysmlElementKind::Item => (CatalogCategory::Structure, "item"),
        SysmlElementKind::Occurrence
        | SysmlElementKind::EventOccurrence
        | SysmlElementKind::Timeslice
        | SysmlElementKind::Snapshot
        | SysmlElementKind::RefUsage => (CatalogCategory::Structure, "occurrence"),
        SysmlElementKind::Interface
        | SysmlElementKind::Connection
        | SysmlElementKind::Allocation
        | SysmlElementKind::Flow => (CatalogCategory::PortsAndInterfaces, "interface"),
        SysmlElementKind::Constraint | SysmlElementKind::AssertConstraint => {
            (CatalogCategory::CalcConstraintsRequirements, "constraint")
        }
        SysmlElementKind::Concern => (CatalogCategory::CalcConstraintsRequirements, "concern"),
        SysmlElementKind::Calc => (CatalogCategory::CalcConstraintsRequirements, "calc"),
        SysmlElementKind::UseCase | SysmlElementKind::IncludeUseCase => {
            (CatalogCategory::CasesAndVerification, "use case")
        }
        SysmlElementKind::AnalysisCase => (CatalogCategory::CasesAndVerification, "analysis"),
        SysmlElementKind::VerificationCase => {
            (CatalogCategory::CasesAndVerification, "verification")
        }
        SysmlElementKind::Actor => (CatalogCategory::CasesAndVerification, "actor"),
        SysmlElementKind::Case | SysmlElementKind::Subject | SysmlElementKind::Stakeholder => {
            (CatalogCategory::CasesAndVerification, "case")
        }
        SysmlElementKind::TerminateAction => (CatalogCategory::ActionsAndControl, "terminate"),
        SysmlElementKind::PerformAction
        | SysmlElementKind::AcceptAction
        | SysmlElementKind::SendAction
        | SysmlElementKind::AssignAction
        | SysmlElementKind::IfAction
        | SysmlElementKind::LoopAction => (CatalogCategory::ActionsAndControl, "action"),
        SysmlElementKind::ExhibitState => (CatalogCategory::StatesAndTransitions, "state"),
        SysmlElementKind::Viewpoint => (CatalogCategory::ViewsAndMetadata, "viewpoint"),
        SysmlElementKind::Rendering => (CatalogCategory::ViewsAndMetadata, "rendering"),
        SysmlElementKind::Metadata | SysmlElementKind::TextualRep => {
            (CatalogCategory::ViewsAndMetadata, "metadata")
        }
        SysmlElementKind::Comment => (CatalogCategory::NamespacesAndAnnotations, "comment"),
        SysmlElementKind::Alias => (CatalogCategory::NamespacesAndAnnotations, "alias"),
        SysmlElementKind::Filter => (CatalogCategory::NamespacesAndAnnotations, "filter"),
    }
}

pub(super) const EXPLORER_INDENT_STEP: f32 = 14.0;
pub(super) const EXPLORER_TOGGLE_W: f32 = 14.0;

fn explorer_row_height(ui: &Ui) -> f32 {
    let font_id = egui::TextStyle::Body.resolve(ui.style());
    (font_id.size * 1.45).max(19.0)
}

pub(super) fn explorer_gutter_width(depth: usize, has_toggle: bool) -> f32 {
    let base = (depth as f32) * EXPLORER_INDENT_STEP;
    if has_toggle {
        base
    } else {
        base + EXPLORER_TOGGLE_W
    }
}

fn paint_tree_indent(ui: &mut Ui, depth: usize, row_height: f32, has_toggle: bool) {
    let gutter_w = explorer_gutter_width(depth, has_toggle);
    if gutter_w <= 0.0 {
        return;
    }
    let (rect, _) = ui.allocate_exact_size(egui::vec2(gutter_w, row_height), egui::Sense::hover());
    if depth > 0 && ui.is_rect_visible(rect) {
        let guide_color = ui
            .visuals()
            .widgets
            .noninteractive
            .bg_stroke
            .color
            .gamma_multiply(0.55);
        for lvl in 0..depth {
            let x = rect.left() + (lvl as f32) * EXPLORER_INDENT_STEP + EXPLORER_TOGGLE_W * 0.5;
            ui.painter().line_segment(
                [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
                Stroke::new(1.0, guide_color),
            );
        }
    }
}

fn paint_tree_chevron(ui: &Ui, rect: egui::Rect, openness: f32, hovered: bool) {
    let color = if hovered {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().text_color().gamma_multiply(0.75)
    };
    let center = rect.center();
    let r = (rect.width().min(rect.height()) * 0.24).clamp(2.5, 4.5);
    let angle = std::f32::consts::FRAC_PI_2 * openness;
    let cos_a = angle.cos();
    let sin_a = angle.sin();
    let rot = |dx: f32, dy: f32| {
        egui::pos2(
            center.x + dx * cos_a - dy * sin_a,
            center.y + dx * sin_a + dy * cos_a,
        )
    };
    let pts = vec![rot(-r * 0.6, -r), rot(r * 0.85, 0.0), rot(-r * 0.6, r)];
    ui.painter()
        .add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

fn explorer_icon_row_inner(
    ui: &mut Ui,
    spec: ExplorerRowSpec<'_>,
    depth: usize,
    can_expand: bool,
    expanded: bool,
    navigation: &ExplorerNavigation,
) -> egui::Response {
    let ExplorerRowSpec {
        selected,
        category,
        keyword,
        is_def,
        label,
        payload,
        cut_tag,
    } = spec;
    let dimmed = cut_tag.is_some();
    let palette = ThemePalette::from_visuals(ui.visuals());
    let sense = if payload.is_some() {
        egui::Sense::click_and_drag()
    } else {
        egui::Sense::click()
    };
    let font_id = egui::TextStyle::Body.resolve(ui.style());
    let row_height = (font_id.size * 1.45).max(19.0);
    let icon_size = (font_id.size * 0.95).clamp(11.0, 22.0);
    let width = ui.available_width().max(40.0);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, row_height), sense);

    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact_selectable(&resp, selected);
        if selected || resp.hovered() || resp.is_pointer_button_down_on() {
            ui.painter().rect_filled(rect, 3.0, visuals.bg_fill);
        }
        let icon_rect = egui::Rect::from_min_size(
            egui::pos2(rect.left() + 3.0, rect.center().y - icon_size * 0.5),
            egui::vec2(icon_size, icon_size),
        );
        paint_kind_icon(ui.painter(), icon_rect, category, keyword, is_def, false);
        let text_color = if dimmed {
            palette.text_muted.gamma_multiply(0.75)
        } else {
            visuals.text_color()
        };
        let muted_color = palette.text_muted;
        let mut job = egui::text::LayoutJob::default();
        if let Some((head, type_suffix)) = label.split_once(" : ") {
            job.append(
                head,
                0.0,
                egui::TextFormat {
                    font_id: font_id.clone(),
                    color: text_color,
                    ..Default::default()
                },
            );
            job.append(
                &format!(" : {type_suffix}"),
                0.0,
                egui::TextFormat {
                    font_id,
                    color: muted_color,
                    ..Default::default()
                },
            );
        } else {
            job.append(
                &label,
                0.0,
                egui::TextFormat {
                    font_id: font_id.clone(),
                    color: text_color,
                    ..Default::default()
                },
            );
        }
        if let Some(tag) = cut_tag {
            job.append(
                &format!(" {tag}"),
                0.0,
                egui::TextFormat {
                    font_id: egui::FontId::proportional(11.0),
                    color: muted_color,
                    ..Default::default()
                },
            );
        }
        let galley = ui.fonts_mut(|f| f.layout_job(job));
        let galley_pos = egui::pos2(
            icon_rect.right() + 4.0,
            rect.center().y - galley.size().y * 0.5,
        );
        ui.painter().galley(galley_pos, galley, text_color);
    }

    record_visible_row(
        &resp,
        payload.clone(),
        depth,
        can_expand,
        expanded,
        ui,
        navigation,
    );
    if let Some(p) = payload {
        let tip = p.as_str().to_string();
        resp.dnd_set_drag_payload(p);
        return resp.on_hover_text(tip);
    }
    resp
}

fn explorer_icon_row(
    ui: &mut Ui,
    depth: usize,
    spec: ExplorerRowSpec<'_>,
    navigation: &ExplorerNavigation,
) -> egui::Response {
    let row_height = explorer_row_height(ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        paint_tree_indent(ui, depth, row_height, false);
        explorer_icon_row_inner(ui, spec, depth, false, false, navigation)
    })
    .inner
}

fn explorer_collapsing_with_icon(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    default_open: bool,
    depth: usize,
    spec: ExplorerRowSpec<'_>,
    navigation: ExplorerNavigation,
    add_body: impl FnOnce(&mut Ui),
) -> egui::Response {
    let id = ui.make_persistent_id(id_salt);
    let row_height = explorer_row_height(ui);
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
        ui.ctx(),
        id,
        default_open,
    );
    let row_id = spec.payload.as_ref();
    let mut requested_open = navigation.open_override;
    if let (Some(row_id), Some((target, open))) = (row_id, navigation.node_open.as_ref()) {
        if row_id == target {
            requested_open = Some(*open);
        }
    }
    if navigation.filter_active
        || row_id.is_some_and(|row_id| {
            navigation.reveal_target.as_ref().is_some_and(|target| {
                target == row_id
                    || target
                        .as_str()
                        .starts_with(&format!("{}::", row_id.as_str()))
            })
        })
    {
        requested_open = Some(true);
    }
    if let Some(open) = requested_open {
        state.set_open(open);
    }
    let expanded = state.is_open();
    let header_resp = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            paint_tree_indent(ui, depth, row_height, true);
            let (toggle_rect, toggle_resp) = ui.allocate_exact_size(
                egui::vec2(EXPLORER_TOGGLE_W, row_height),
                egui::Sense::click(),
            );
            if toggle_resp.clicked() {
                state.toggle(ui);
            }
            paint_tree_chevron(
                ui,
                toggle_rect,
                state.openness(ui.ctx()),
                toggle_resp.hovered(),
            );
            explorer_icon_row_inner(ui, spec, depth, true, expanded, &navigation)
        })
        .inner;
    state.show_body_unindented(ui, add_body);
    state.store(ui.ctx());
    header_resp
}

fn record_visible_row(
    response: &egui::Response,
    payload: Option<ElementId>,
    depth: usize,
    can_expand: bool,
    expanded: bool,
    ui: &mut Ui,
    navigation: &ExplorerNavigation,
) {
    let Some(id) = payload else {
        return;
    };
    if response.clicked() {
        response.request_focus();
        *navigation.row_focus_request.borrow_mut() = Some(id.clone());
    }
    if navigation.pending_focus.as_ref() == Some(&id) {
        response.request_focus();
    }
    let keyboard_focused = navigation.focused_id.as_ref() == Some(&id)
        || navigation.row_focus_request.borrow().as_ref() == Some(&id);
    if keyboard_focused {
        ui.painter().rect_stroke(
            response.rect.shrink(1.0),
            3.0,
            Stroke::new(1.0, ui.visuals().strong_text_color().gamma_multiply(0.9)),
            StrokeKind::Inside,
        );
    }
    if navigation.scroll_target.as_ref() == Some(&id) {
        response.scroll_to_me(Some(egui::Align::Center));
    }
    navigation
        .visible_rows
        .borrow_mut()
        .push(ExplorerVisibleRow {
            id,
            depth,
            can_expand,
            expanded,
            has_focus: response.has_focus(),
        });
}

fn render_explorer_part(
    ui: &mut Ui,
    part: &syssur_model::PartUsage,
    depth: usize,
    is_top_level: bool,
    selected_target: &SelectedTarget,
    actions: &mut ExplorerActions<'_>,
) {
    let selected = matches!(selected_target, SelectedTarget::Element(id) if id == &part.id);
    let cut_tag = cut_tag_for(actions.locale, actions.clipboard, &part.id);
    let label = match &part.type_def {
        Some(td) => format!("part {} : {}", part.name, td.short_name()),
        None => format!("part {}", part.name),
    };
    let inspect_kind = is_top_level.then_some(ViewKind::General);
    if part.nested_parts.is_empty() {
        let resp = explorer_icon_row(
            ui,
            depth,
            ExplorerRowSpec {
                selected,
                category: CatalogCategory::Structure,
                keyword: "part",
                is_def: false,
                label,
                payload: Some(part.id.clone()),
                cut_tag,
            },
            &actions.navigation,
        );
        if resp.clicked() {
            actions.select_elem = Some(part.id.clone());
            if is_top_level {
                actions.open_root_id = Some((part.id.clone(), ViewKind::General));
            }
        }
        explorer_element_context_menu(
            &resp,
            &part.id,
            &part.name,
            "part",
            &part.span.file,
            inspect_kind,
            actions,
        );
    } else {
        let header_resp = explorer_collapsing_with_icon(
            ui,
            ("exp_part", part.id.as_str()),
            false,
            depth,
            ExplorerRowSpec {
                selected,
                category: CatalogCategory::Structure,
                keyword: "part",
                is_def: false,
                label,
                payload: Some(part.id.clone()),
                cut_tag,
            },
            actions.navigation.clone(),
            |ui| {
                for child in &part.nested_parts {
                    render_explorer_part(ui, child, depth + 1, false, selected_target, actions);
                }
            },
        );
        if header_resp.clicked() {
            actions.select_elem = Some(part.id.clone());
            if is_top_level {
                actions.open_root_id = Some((part.id.clone(), ViewKind::General));
            }
        }
        explorer_element_context_menu(
            &header_resp,
            &part.id,
            &part.name,
            "part",
            &part.span.file,
            inspect_kind,
            actions,
        );
    }
}

fn render_explorer_action(
    ui: &mut Ui,
    act: &ActionNode,
    depth: usize,
    selected_target: &SelectedTarget,
    actions: &mut ExplorerActions<'_>,
) {
    let selected = matches!(selected_target, SelectedTarget::Element(id) if id == &act.id);
    let cut_tag = cut_tag_for(actions.locale, actions.clipboard, &act.id);
    let prefix = match act.kind {
        ActionNodeKind::Action => "action",
        ActionNodeKind::Perform => "perform",
        ActionNodeKind::Accept => "accept",
        ActionNodeKind::Send => "send",
        ActionNodeKind::Assign => "assign",
        ActionNodeKind::If => "if",
        ActionNodeKind::WhileLoop => "while",
        ActionNodeKind::ForLoop => "for",
        ActionNodeKind::Start => "start",
        ActionNodeKind::Done => "done",
        ActionNodeKind::Fork => "fork",
        ActionNodeKind::Join => "join",
        ActionNodeKind::Decide => "decide",
        ActionNodeKind::Merge => "merge",
        ActionNodeKind::Terminate => "terminate",
    };
    let label = format!("{prefix} {}", act.name);
    let inspect_kind = (!act.children.is_empty()).then_some(ViewKind::ActionFlow);
    if act.children.is_empty() {
        let resp = explorer_icon_row(
            ui,
            depth,
            ExplorerRowSpec {
                selected,
                category: CatalogCategory::ActionsAndControl,
                keyword: prefix,
                is_def: false,
                label,
                payload: Some(act.id.clone()),
                cut_tag,
            },
            &actions.navigation,
        );
        if resp.clicked() {
            actions.select_elem = Some(act.id.clone());
        }
        explorer_element_context_menu(
            &resp,
            &act.id,
            &act.name,
            prefix,
            &act.span.file,
            inspect_kind,
            actions,
        );
    } else {
        let header_resp = explorer_collapsing_with_icon(
            ui,
            ("exp_act", act.id.as_str()),
            false,
            depth,
            ExplorerRowSpec {
                selected,
                category: CatalogCategory::ActionsAndControl,
                keyword: prefix,
                is_def: false,
                label,
                payload: Some(act.id.clone()),
                cut_tag,
            },
            actions.navigation.clone(),
            |ui| {
                for child in &act.children {
                    render_explorer_action(ui, child, depth + 1, selected_target, actions);
                }
            },
        );
        if header_resp.clicked() {
            actions.select_elem = Some(act.id.clone());
            actions.open_root_id = Some((act.id.clone(), ViewKind::ActionFlow));
        }
        explorer_element_context_menu(
            &header_resp,
            &act.id,
            &act.name,
            prefix,
            &act.span.file,
            inspect_kind,
            actions,
        );
    }
}

fn render_explorer_state(
    ui: &mut Ui,
    st: &StateNode,
    depth: usize,
    selected_target: &SelectedTarget,
    actions: &mut ExplorerActions<'_>,
) {
    let selected = matches!(selected_target, SelectedTarget::Element(id) if id == &st.id);
    let cut_tag = cut_tag_for(actions.locale, actions.clipboard, &st.id);
    let kw = if st.is_def { "state def" } else { "state" };
    let label = format!("{kw} {}", st.name);
    let inspect_kind = (!st.children.is_empty()).then_some(ViewKind::StateTransition);
    if st.children.is_empty() {
        let resp = explorer_icon_row(
            ui,
            depth,
            ExplorerRowSpec {
                selected,
                category: CatalogCategory::StatesAndTransitions,
                keyword: "state",
                is_def: st.is_def,
                label,
                payload: Some(st.id.clone()),
                cut_tag,
            },
            &actions.navigation,
        );
        if resp.clicked() {
            actions.select_elem = Some(st.id.clone());
        }
        explorer_element_context_menu(
            &resp,
            &st.id,
            &st.name,
            kw,
            &st.span.file,
            inspect_kind,
            actions,
        );
    } else {
        let header_resp = explorer_collapsing_with_icon(
            ui,
            ("exp_st", st.id.as_str()),
            false,
            depth,
            ExplorerRowSpec {
                selected,
                category: CatalogCategory::StatesAndTransitions,
                keyword: "state",
                is_def: st.is_def,
                label,
                payload: Some(st.id.clone()),
                cut_tag,
            },
            actions.navigation.clone(),
            |ui| {
                for child in &st.children {
                    render_explorer_state(ui, child, depth + 1, selected_target, actions);
                }
            },
        );
        if header_resp.clicked() {
            actions.select_elem = Some(st.id.clone());
            actions.open_root_id = Some((st.id.clone(), ViewKind::StateTransition));
        }
        explorer_element_context_menu(
            &header_resp,
            &st.id,
            &st.name,
            kw,
            &st.span.file,
            inspect_kind,
            actions,
        );
    }
}

pub(super) fn render_instance_tree_ui(
    ui: &mut Ui,
    node: &InstanceNode,
    selected: &mut Option<InstancePath>,
) {
    let badge = match &node.origin {
        FeatureOrigin::Inherited(_) => "^ ",
        FeatureOrigin::Subsetted(_) => ":> ",
        FeatureOrigin::Redefined(_) => ":>> ",
        FeatureOrigin::Owned => "",
    };
    let text = match &node.type_def {
        Some(td) => format!("{badge}{} : {}", node.label, td.short_name()),
        None => format!("{badge}{}", node.label),
    };

    if node.children.is_empty() {
        let is_sel = selected.as_ref() == Some(&node.path);
        if ui.selectable_label(is_sel, text).clicked() {
            *selected = Some(node.path.clone());
        }
    } else {
        ui.collapsing(text, |ui| {
            for child in &node.children {
                render_instance_tree_ui(ui, child, selected);
            }
        });
    }
}
