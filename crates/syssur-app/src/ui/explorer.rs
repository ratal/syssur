use crate::catalog::{
    paint_kind_icon, show_create_submenus, CatalogCategory, CreateContext, SysmlCatalogItem,
};
use crate::i18n::{tr, Locale, TextKey};
use crate::ui::inspector::{InspectorTab, SelectedTarget};
use crate::app::{RenameDialog, SyssurApp};
use egui::{Color32, FontId, RichText, ScrollArea, TextEdit, Ui};
use syssur_cmd::SyssurCommand;
use syssur_model::{
    ActionNode, ActionNodeKind, DefinitionGraph, ElementId, FeatureOrigin, InstanceNode,
    InstancePath, PackageNode, StateNode, SysmlElementKind, ViewKind,
};

impl SyssurApp {
    pub(crate) fn show_left_explorer(&mut self, ui: &mut Ui) {
        if !self.explorer_open {
            return;
        }
        let locale = self.settings.locale;
        egui::Panel::left("syssur_model_explorer")
            .resizable(true)
            .default_size(255.0)
            .size_range(180.0..=440.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr(locale, TextKey::TabExplorer)).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button("+")
                            .on_hover_text(tr(locale, TextKey::NewPackage))
                            .clicked()
                        {
                            let idx = self.graph.packages.len() + 1;
                            self.execute_command(SyssurCommand::CreatePackage {
                                file: self.active_file.clone(),
                                name: format!("Package{idx}"),
                            });
                        }
                    });
                });
                ui.separator();

                let mut pending_cmd: Option<SyssurCommand> = None;
                let mut pending_catalog: Option<(&'static SysmlCatalogItem, Option<String>, String)> =
                    None;
                let mut open_view_id: Option<ElementId> = None;
                let mut open_root_id: Option<(ElementId, ViewKind)> = None;
                let mut select_elem: Option<ElementId> = None;
                let mut rename_req: Option<(ElementId, String)> = None;

                ScrollArea::vertical().show(ui, |ui| {
                    let mut root_packages: Vec<_> = self
                        .graph
                        .packages
                        .values()
                        .filter(|p| {
                            !self.graph.packages.keys().any(|other| {
                                other != &p.id
                                    && p.id
                                        .as_str()
                                        .starts_with(&format!("{}::", other.as_str()))
                            })
                        })
                        .cloned()
                        .collect();
                    root_packages.sort_by(|a, b| a.span.cmp(&b.span).then_with(|| a.id.cmp(&b.id)));
                    for pkg in root_packages {
                        render_explorer_package(
                            ui,
                            &self.graph,
                            &pkg,
                            &self.selected_target,
                            &mut self.explorer_search,
                            &mut select_elem,
                            &mut open_view_id,
                            &mut open_root_id,
                            &mut rename_req,
                            &mut pending_catalog,
                            &mut pending_cmd,
                            locale,
                        );
                    }

                    ui.separator();
                    ui.collapsing("Contextual Instance Tree", |ui| {
                        if let Some(tree) =
                            InstanceNode::expand_from_graph(&self.graph, &self.active_root, 4)
                        {
                            let mut sel_path = match &self.selected_target {
                                SelectedTarget::Node { path, .. } => Some(path.clone()),
                                _ => None,
                            };
                            render_instance_tree_ui(ui, &tree, &mut sel_path);
                            if let Some(p) = sel_path {
                                if let Some(leaf) = p.leaf().cloned() {
                                    self.selected_target = SelectedTarget::Node {
                                        path: p,
                                        element_id: leaf,
                                    };
                                }
                            }
                        }
                    });
                });

                if let Some(elem) = select_elem {
                    self.selected_target = SelectedTarget::Element(elem);
                    self.inspector_tab = InspectorTab::Details;
                }
                if let Some(vid) = open_view_id {
                    self.open_or_focus_view(&vid);
                }
                if let Some((rid, rkind)) = open_root_id {
                    self.open_or_focus_root(&rid, rkind);
                }
                if let Some((eid, file)) = rename_req {
                    let old_name = eid.short_name().to_string();
                    self.rename_dialog = Some(RenameDialog {
                        new_name: old_name.clone(),
                        old_name,
                        file,
                    });
                }
                if let Some((item, cname, file)) = pending_catalog {
                    self.place_catalog_item(item, cname, file);
                }
                if let Some(cmd) = pending_cmd {
                    self.execute_command(cmd);
                }
            });
    }

}

fn is_direct_pkg_child(parent_id: &ElementId, child_id: &ElementId) -> bool {
    let prefix = format!("{}::", parent_id.as_str());
    child_id
        .as_str()
        .strip_prefix(&prefix)
        .is_some_and(|rest| !rest.contains("::"))
}

#[allow(clippy::too_many_arguments)]
fn render_explorer_package(
    ui: &mut Ui,
    graph: &DefinitionGraph,
    pkg: &PackageNode,
    selected_target: &SelectedTarget,
    explorer_search: &mut String,
    select_elem: &mut Option<ElementId>,
    open_view_id: &mut Option<ElementId>,
    open_root_id: &mut Option<(ElementId, ViewKind)>,
    rename_req: &mut Option<(ElementId, String)>,
    pending_catalog: &mut Option<(&'static SysmlCatalogItem, Option<String>, String)>,
    pending_cmd: &mut Option<SyssurCommand>,
    locale: Locale,
) {
    let pkg_selected = matches!(selected_target, SelectedTarget::Element(id) if id == &pkg.id);
    let header_resp = explorer_collapsing_with_icon(
        ui,
        ("exp_pkg", pkg.id.as_str()),
        true,
        pkg_selected,
        CatalogCategory::NamespacesAndAnnotations,
        "package",
        false,
        format!("pkg {}", pkg.name),
        |ui| {
        // Direct child sub-packages first
        let mut child_pkgs: Vec<_> = graph
            .packages
            .values()
            .filter(|p| is_direct_pkg_child(&pkg.id, &p.id))
            .cloned()
            .collect();
        child_pkgs.sort_by(|a, b| a.span.cmp(&b.span).then_with(|| a.id.cmp(&b.id)));
        for child_pkg in child_pkgs {
            render_explorer_package(
                ui,
                graph,
                &child_pkg,
                selected_target,
                explorer_search,
                select_elem,
                open_view_id,
                open_root_id,
                rename_req,
                pending_catalog,
                pending_cmd,
                locale,
            );
        }

        // Views
        let mut pkg_views: Vec<&syssur_model::ViewDef> = graph
            .views
            .values()
            .filter(|v| is_direct_pkg_child(&pkg.id, &v.id))
            .collect();
        pkg_views.sort_by_key(|v| (!v.is_usage, v.name.clone()));
        for v in pkg_views {
            let selected = matches!(selected_target, SelectedTarget::Element(id) if id == &v.id);
            let view_label = if v.is_usage {
                format!("view {}", v.name)
            } else {
                format!("view def {}", v.name)
            };
            let resp = explorer_icon_row(
                ui,
                selected,
                CatalogCategory::ViewsAndMetadata,
                "view",
                !v.is_usage,
                view_label,
                None,
            );
            if resp.clicked() {
                *open_view_id = Some(v.id.clone());
                *select_elem = Some(v.id.clone());
            }
            resp.context_menu(|ui| {
                if ui.button(tr(locale, TextKey::CtxRenameElement)).clicked() {
                    *rename_req = Some((v.id.clone(), v.span.file.clone()));
                    ui.close();
                }
                if ui
                    .button(
                        RichText::new(tr(locale, TextKey::DeleteElement))
                            .color(Color32::from_rgb(245, 115, 115)),
                    )
                    .clicked()
                {
                    *pending_cmd = Some(SyssurCommand::DeleteElement {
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
            .filter(|d| is_direct_pkg_child(&pkg.id, &d.id))
        {
            let selected = matches!(selected_target, SelectedTarget::Element(id) if id == &pd.id);
            let resp = explorer_icon_row(
                ui,
                selected,
                CatalogCategory::Structure,
                "part",
                true,
                format!("part def {}", pd.name),
                Some(pd.id.clone()),
            );
            if resp.clicked() {
                *select_elem = Some(pd.id.clone());
                *open_root_id = Some((pd.id.clone(), ViewKind::General));
            }
            explorer_element_context_menu(
                &resp,
                &pd.id,
                &pd.name,
                "part def",
                &pd.span.file,
                Some(ViewKind::General),
                pending_cmd,
                rename_req,
                open_root_id,
                locale,
            );
        }

        // Top-level part usages
        for pu in graph
            .top_level_parts
            .values()
            .filter(|p| is_direct_pkg_child(&pkg.id, &p.id))
        {
            render_explorer_part(
                ui,
                pu,
                true,
                selected_target,
                select_elem,
                rename_req,
                open_root_id,
                pending_cmd,
                locale,
            );
        }

        // Port definitions
        for pdef in graph
            .port_defs
            .values()
            .filter(|p| is_direct_pkg_child(&pkg.id, &p.id))
        {
            let selected = matches!(selected_target, SelectedTarget::Element(id) if id == &pdef.id);
            let resp = explorer_icon_row(
                ui,
                selected,
                CatalogCategory::PortsAndInterfaces,
                "port",
                true,
                format!("port def {}", pdef.name),
                Some(pdef.id.clone()),
            );
            if resp.clicked() {
                *select_elem = Some(pdef.id.clone());
            }
            explorer_element_context_menu(
                &resp,
                &pdef.id,
                &pdef.name,
                "port def",
                &pdef.span.file,
                None,
                pending_cmd,
                rename_req,
                open_root_id,
                locale,
            );
        }

        // Actions
        for act in graph
            .actions
            .values()
            .filter(|a| is_direct_pkg_child(&pkg.id, &a.id))
        {
            render_explorer_action(
                ui,
                act,
                selected_target,
                select_elem,
                rename_req,
                open_root_id,
                pending_cmd,
                locale,
            );
        }

        // States
        for st in graph
            .states
            .values()
            .filter(|s| is_direct_pkg_child(&pkg.id, &s.id))
        {
            render_explorer_state(
                ui,
                st,
                selected_target,
                select_elem,
                rename_req,
                open_root_id,
                pending_cmd,
                locale,
            );
        }

        // Requirements
        for req in graph
            .requirements
            .values()
            .filter(|r| is_direct_pkg_child(&pkg.id, &r.id))
        {
            let selected = matches!(selected_target, SelectedTarget::Element(id) if id == &req.id);
            let badge = req
                .short_id
                .as_deref()
                .map(|s| format!("[{s}] "))
                .unwrap_or_default();
            let resp = explorer_icon_row(
                ui,
                selected,
                CatalogCategory::CalcConstraintsRequirements,
                "requirement",
                !req.is_usage,
                format!("req {badge}{}", req.name),
                Some(req.id.clone()),
            );
            if resp.clicked() {
                *select_elem = Some(req.id.clone());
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
                pending_cmd,
                rename_req,
                open_root_id,
                locale,
            );
        }

        // Generic SysML v2 Clause 7 elements
        for elem in graph
            .generic_elements
            .values()
            .filter(|g| is_direct_pkg_child(&pkg.id, &g.id))
        {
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
                selected,
                cat,
                kw,
                elem.is_def,
                display_label,
                Some(elem.id.clone()),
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
            ) {
                Some(ViewKind::General)
            } else {
                None
            };
            if resp.clicked() {
                *select_elem = Some(elem.id.clone());
                if let Some(kind) = inspect_kind {
                    *open_root_id = Some((elem.id.clone(), kind));
                }
            }
            explorer_element_context_menu(
                &resp,
                &elem.id,
                &elem.name,
                tag,
                &elem.span.file,
                inspect_kind,
                pending_cmd,
                rename_req,
                open_root_id,
                locale,
            );
        }
    });

    if header_resp.clicked() {
        *select_elem = Some(pkg.id.clone());
    }
    egui::Popup::context_menu(&header_resp)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
        ui.set_min_width(240.0);
        if ui.button("Open Package Diagram").clicked() {
            *open_root_id = Some((pkg.id.clone(), ViewKind::General));
            ui.close();
        }
        ui.separator();
        ui.add(
            TextEdit::singleline(explorer_search).hint_text("Search SysML v2 to create..."),
        );
        let q = explorer_search.trim().to_string();
        ui.separator();

        if !q.is_empty() {
            if let Some(item) = show_create_submenus(ui, &q, CreateContext::PackageExplorer) {
                *pending_catalog = Some((item, Some(pkg.name.clone()), pkg.span.file.clone()));
                ui.close();
            }
        } else {
            ui.menu_button("Create in Package...", |ui| {
                if let Some(item) = show_create_submenus(ui, "", CreateContext::PackageExplorer) {
                    *pending_catalog = Some((item, Some(pkg.name.clone()), pkg.span.file.clone()));
                    ui.close();
                }
            });
            ui.menu_button("Transform Package...", |ui| {
                if ui.button("Toggle library package").clicked() {
                    *pending_cmd = Some(SyssurCommand::ToggleModifier {
                        file: pkg.span.file.clone(),
                        element_name: pkg.name.clone(),
                        modifier: "library".to_string(),
                    });
                    ui.close();
                }
            });
        }

        ui.separator();
        if ui.button(tr(locale, TextKey::CtxRenameElement)).clicked() {
            *rename_req = Some((pkg.id.clone(), pkg.span.file.clone()));
            ui.close();
        }
        if ui
            .button(
                RichText::new(tr(locale, TextKey::DeletePackage))
                    .color(Color32::from_rgb(245, 115, 115)),
            )
            .clicked()
        {
            *pending_cmd = Some(SyssurCommand::DeleteElement {
                file: pkg.span.file.clone(),
                kind_hint: Some("package".to_string()),
                name: pkg.name.clone(),
            });
            ui.close();
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn explorer_element_context_menu(
    resp: &egui::Response,
    id: &ElementId,
    name: &str,
    kind_hint: &str,
    file: &str,
    inspect_kind: Option<ViewKind>,
    pending_cmd: &mut Option<SyssurCommand>,
    rename_req: &mut Option<(ElementId, String)>,
    open_root_id: &mut Option<(ElementId, ViewKind)>,
    locale: Locale,
) {
    resp.context_menu(|ui| {
        if let Some(vk) = inspect_kind {
            if ui.button(tr(locale, TextKey::CtxInspectAsRoot)).clicked() {
                *open_root_id = Some((id.clone(), vk));
                ui.close();
            }
        }
        ui.menu_button("Transform...", |ui| {
            if ui.button("Def <-> Usage").clicked() {
                *pending_cmd = Some(SyssurCommand::ToggleDefUsage {
                    file: file.to_string(),
                    element_name: name.to_string(),
                });
                ui.close();
            }
            for m in ["abstract", "variation", "variant", "individual", "ref"] {
                if ui.button(format!("Toggle {m}")).clicked() {
                    *pending_cmd = Some(SyssurCommand::ToggleModifier {
                        file: file.to_string(),
                        element_name: name.to_string(),
                        modifier: m.to_string(),
                    });
                    ui.close();
                }
            }
        });
        if ui.button(tr(locale, TextKey::CtxRenameElement)).clicked() {
            *rename_req = Some((id.clone(), file.to_string()));
            ui.close();
        }
        if ui
            .button(
                RichText::new(tr(locale, TextKey::DeleteElement))
                    .color(Color32::from_rgb(245, 115, 115)),
            )
            .clicked()
        {
            *pending_cmd = Some(SyssurCommand::DeleteElement {
                file: file.to_string(),
                kind_hint: Some(kind_hint.to_string()),
                name: name.to_string(),
            });
            ui.close();
        }
    });
}

fn short_kind_tag(kind: SysmlElementKind, is_def: bool) -> &'static str {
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

fn explorer_icon_row(
    ui: &mut Ui,
    selected: bool,
    category: CatalogCategory,
    keyword: &str,
    is_def: bool,
    label: impl Into<String>,
    payload: Option<ElementId>,
) -> egui::Response {
    let label = label.into();
    let sense = if payload.is_some() {
        egui::Sense::click_and_drag()
    } else {
        egui::Sense::click()
    };
    let width = ui.available_width().max(120.0);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 19.0), sense);

    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact_selectable(&resp, selected);
        if selected || resp.hovered() || resp.is_pointer_button_down_on() {
            ui.painter().rect_filled(rect, 3.0, visuals.bg_fill);
        }
        let icon_rect = egui::Rect::from_min_size(
            egui::pos2(rect.left() + 3.0, rect.center().y - 6.5),
            egui::vec2(13.0, 13.0),
        );
        paint_kind_icon(ui.painter(), icon_rect, category, keyword, is_def, false);
        ui.painter().text(
            egui::pos2(rect.left() + 20.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            FontId::proportional(12.5),
            visuals.text_color(),
        );
    }

    if let Some(p) = payload {
        resp.dnd_set_drag_payload(p);
    }
    resp
}

#[allow(clippy::too_many_arguments)]
fn explorer_collapsing_with_icon(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    default_open: bool,
    selected: bool,
    category: CatalogCategory,
    keyword: &str,
    is_def: bool,
    label: impl Into<String>,
    add_body: impl FnOnce(&mut Ui),
) -> egui::Response {
    let label = label.into();
    let id = ui.make_persistent_id(id_salt);
    let state = egui::collapsing_header::CollapsingState::load_with_default_open(
        ui.ctx(),
        id,
        default_open,
    );
    let (_, header_inner, _) = state
        .show_header(ui, |ui| {
            explorer_icon_row(ui, selected, category, keyword, is_def, label, None)
        })
        .body(add_body);
    header_inner.inner
}

#[allow(clippy::too_many_arguments)]
fn render_explorer_part(
    ui: &mut Ui,
    part: &syssur_model::PartUsage,
    is_top_level: bool,
    selected_target: &SelectedTarget,
    select_elem: &mut Option<ElementId>,
    rename_req: &mut Option<(ElementId, String)>,
    open_root_id: &mut Option<(ElementId, ViewKind)>,
    pending_cmd: &mut Option<SyssurCommand>,
    locale: Locale,
) {
    let selected = matches!(selected_target, SelectedTarget::Element(id) if id == &part.id);
    let label = match &part.type_def {
        Some(td) => format!("part {} : {}", part.name, td.short_name()),
        None => format!("part {}", part.name),
    };
    let inspect_kind = is_top_level.then_some(ViewKind::General);
    if part.nested_parts.is_empty() {
        let resp = explorer_icon_row(
            ui,
            selected,
            CatalogCategory::Structure,
            "part",
            false,
            label,
            Some(part.id.clone()),
        );
        if resp.clicked() {
            *select_elem = Some(part.id.clone());
            if is_top_level {
                *open_root_id = Some((part.id.clone(), ViewKind::General));
            }
        }
        explorer_element_context_menu(
            &resp,
            &part.id,
            &part.name,
            "part",
            &part.span.file,
            inspect_kind,
            pending_cmd,
            rename_req,
            open_root_id,
            locale,
        );
    } else {
        let header_resp = explorer_collapsing_with_icon(
            ui,
            ("exp_part", part.id.as_str()),
            false,
            selected,
            CatalogCategory::Structure,
            "part",
            false,
            label,
            |ui| {
                for child in &part.nested_parts {
                    render_explorer_part(
                        ui,
                        child,
                        false,
                        selected_target,
                        select_elem,
                        rename_req,
                        open_root_id,
                        pending_cmd,
                        locale,
                    );
                }
            },
        );
        if header_resp.clicked() {
            *select_elem = Some(part.id.clone());
            if is_top_level {
                *open_root_id = Some((part.id.clone(), ViewKind::General));
            }
        }
        explorer_element_context_menu(
            &header_resp,
            &part.id,
            &part.name,
            "part",
            &part.span.file,
            inspect_kind,
            pending_cmd,
            rename_req,
            open_root_id,
            locale,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn render_explorer_action(
    ui: &mut Ui,
    act: &ActionNode,
    selected_target: &SelectedTarget,
    select_elem: &mut Option<ElementId>,
    rename_req: &mut Option<(ElementId, String)>,
    open_root_id: &mut Option<(ElementId, ViewKind)>,
    pending_cmd: &mut Option<SyssurCommand>,
    locale: Locale,
) {
    let selected = matches!(selected_target, SelectedTarget::Element(id) if id == &act.id);
    let prefix = match act.kind {
        ActionNodeKind::Action => "action",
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
            selected,
            CatalogCategory::ActionsAndControl,
            prefix,
            false,
            label,
            Some(act.id.clone()),
        );
        if resp.clicked() {
            *select_elem = Some(act.id.clone());
        }
        explorer_element_context_menu(
            &resp,
            &act.id,
            &act.name,
            prefix,
            &act.span.file,
            inspect_kind,
            pending_cmd,
            rename_req,
            open_root_id,
            locale,
        );
    } else {
        let header_resp = explorer_collapsing_with_icon(
            ui,
            ("exp_act", act.id.as_str()),
            false,
            selected,
            CatalogCategory::ActionsAndControl,
            prefix,
            false,
            label,
            |ui| {
                for child in &act.children {
                    render_explorer_action(
                        ui,
                        child,
                        selected_target,
                        select_elem,
                        rename_req,
                        open_root_id,
                        pending_cmd,
                        locale,
                    );
                }
            },
        );
        if header_resp.clicked() {
            *select_elem = Some(act.id.clone());
            *open_root_id = Some((act.id.clone(), ViewKind::ActionFlow));
        }
        explorer_element_context_menu(
            &header_resp,
            &act.id,
            &act.name,
            prefix,
            &act.span.file,
            inspect_kind,
            pending_cmd,
            rename_req,
            open_root_id,
            locale,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn render_explorer_state(
    ui: &mut Ui,
    st: &StateNode,
    selected_target: &SelectedTarget,
    select_elem: &mut Option<ElementId>,
    rename_req: &mut Option<(ElementId, String)>,
    open_root_id: &mut Option<(ElementId, ViewKind)>,
    pending_cmd: &mut Option<SyssurCommand>,
    locale: Locale,
) {
    let selected = matches!(selected_target, SelectedTarget::Element(id) if id == &st.id);
    let kw = if st.is_def { "state def" } else { "state" };
    let label = format!("{kw} {}", st.name);
    let inspect_kind = (!st.children.is_empty()).then_some(ViewKind::StateTransition);
    if st.children.is_empty() {
        let resp = explorer_icon_row(
            ui,
            selected,
            CatalogCategory::StatesAndTransitions,
            "state",
            st.is_def,
            label,
            Some(st.id.clone()),
        );
        if resp.clicked() {
            *select_elem = Some(st.id.clone());
        }
        explorer_element_context_menu(
            &resp,
            &st.id,
            &st.name,
            kw,
            &st.span.file,
            inspect_kind,
            pending_cmd,
            rename_req,
            open_root_id,
            locale,
        );
    } else {
        let header_resp = explorer_collapsing_with_icon(
            ui,
            ("exp_st", st.id.as_str()),
            false,
            selected,
            CatalogCategory::StatesAndTransitions,
            "state",
            st.is_def,
            label,
            |ui| {
                for child in &st.children {
                    render_explorer_state(
                        ui,
                        child,
                        selected_target,
                        select_elem,
                        rename_req,
                        open_root_id,
                        pending_cmd,
                        locale,
                    );
                }
            },
        );
        if header_resp.clicked() {
            *select_elem = Some(st.id.clone());
            *open_root_id = Some((st.id.clone(), ViewKind::StateTransition));
        }
        explorer_element_context_menu(
            &header_resp,
            &st.id,
            &st.name,
            kw,
            &st.span.file,
            inspect_kind,
            pending_cmd,
            rename_req,
            open_root_id,
            locale,
        );
    }
}

fn render_instance_tree_ui(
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

