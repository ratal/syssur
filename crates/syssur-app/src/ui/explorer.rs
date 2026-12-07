use crate::app::{ExplorerClipboard, ExplorerClipboardMode, RenameDialog, SyssurApp};
use crate::catalog::{
    paint_kind_icon, show_create_submenus, CatalogCategory, CreateContext, SysmlCatalogItem,
};
use crate::i18n::{tr, tr_args, FluentValue, Locale, TextKey};
use crate::io::IoModalKind;
use crate::ui::inspector::{InspectorTab, SelectedTarget};
use crate::ui::theme::ThemePalette;
use egui::{Color32, RichText, ScrollArea, Stroke, StrokeKind, TextEdit, Ui};
use syssur_cmd::{SyssurCommand, TransferMode};
use syssur_lang::{parse_library_symbols, stdlib_catalog, LibraryCategory, LibrarySymbol};
use syssur_model::{
    ActionNode, ActionNodeKind, DefinitionGraph, ElementId, FeatureOrigin, InstanceNode,
    InstancePath, PackageNode, StateNode, SysmlElementKind, ViewKind,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum ExplorerTab {
    #[default]
    Model,
    Instances,
    Libraries,
}

struct ExplorerActions<'a> {
    clipboard: Option<&'a ExplorerClipboard>,
    select_elem: Option<ElementId>,
    open_view_id: Option<ElementId>,
    open_root_id: Option<(ElementId, ViewKind)>,
    rename_req: Option<(ElementId, String)>,
    pending_catalog: Option<(&'static SysmlCatalogItem, Option<String>, String)>,
    pending_cmd: Option<SyssurCommand>,
    pending_clipboard: Option<(ElementId, ExplorerClipboardMode)>,
    pending_transfer: Option<(ElementId, ElementId, TransferMode)>,
    split_pkg_req: Option<ElementId>,
    pending_status: Option<String>,
    hover_drag_hint: Option<(String, bool)>,
    locale: Locale,
}

fn cut_tag_for(
    locale: Locale,
    clipboard: Option<&ExplorerClipboard>,
    id: &ElementId,
) -> Option<&'static str> {
    clipboard
        .is_some_and(|cb| cb.mode == ExplorerClipboardMode::Cut && &cb.element_id == id)
        .then(|| tr(locale, TextKey::ExplorerCutTag))
}

fn can_transfer_in_explorer(
    graph: &DefinitionGraph,
    source_id: &ElementId,
    target_pkg_id: &ElementId,
    mode: TransferMode,
) -> Result<(), TextKey> {
    let Some(target_pkg) = graph.packages.get(target_pkg_id) else {
        return Err(TextKey::ExplorerErrNotPackage);
    };
    if target_pkg.is_library && target_pkg.is_standard {
        return Err(TextKey::ExplorerErrModifyStdlib);
    }
    if let Some(src_pkg) = graph.packages.get(source_id) {
        if src_pkg.is_library && src_pkg.is_standard {
            return Err(TextKey::ExplorerErrMoveStdlib);
        }
    }
    if source_id == target_pkg_id
        || target_pkg_id
            .as_str()
            .starts_with(&format!("{}::", source_id.as_str()))
    {
        return Err(TextKey::ExplorerErrMoveIntoSelf);
    }
    if mode == TransferMode::Move
        && source_id
            .as_str()
            .rsplit_once("::")
            .map(|(parent, _)| parent)
            == Some(target_pkg_id.as_str())
    {
        return Err(TextKey::ExplorerErrAlreadyInPkg);
    }
    Ok(())
}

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
                let palette = ThemePalette::from_visuals(ui.visuals());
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

                ui.horizontal(|ui| {
                    ui.selectable_value(
                        &mut self.explorer_tab,
                        ExplorerTab::Model,
                        tr(locale, TextKey::ExpTabModel),
                    );
                    ui.selectable_value(
                        &mut self.explorer_tab,
                        ExplorerTab::Instances,
                        tr(locale, TextKey::ExpTabInstances),
                    );
                    ui.selectable_value(
                        &mut self.explorer_tab,
                        ExplorerTab::Libraries,
                        tr(locale, TextKey::ExpTabLibs),
                    );
                });
                ui.separator();

                if self.explorer_tab == ExplorerTab::Model {
                    ui.horizontal(|ui| {
                        let clear_w = if self.explorer_filter.is_empty() {
                            0.0
                        } else {
                            22.0
                        };
                        ui.add(
                            TextEdit::singleline(&mut self.explorer_filter)
                                .desired_width((ui.available_width() - clear_w).max(80.0))
                                .hint_text(tr(locale, TextKey::ExpFilterHint)),
                        );
                        if !self.explorer_filter.is_empty() && ui.small_button("×").clicked() {
                            self.explorer_filter.clear();
                        }
                    });
                    ui.separator();
                }

                let mut clear_clipboard = false;
                if let Some(cb) = &self.explorer_clipboard {
                    let banner_id = match cb.mode {
                        ExplorerClipboardMode::Cut => "explorer-cut-banner",
                        ExplorerClipboardMode::Copy => "explorer-copied-banner",
                    };
                    let banner_text = tr_args(
                        locale,
                        banner_id,
                        &[("name", FluentValue::from(cb.element_id.short_name()))],
                    );
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(banner_text)
                                .small()
                                .color(palette.info),
                        );
                        if ui
                            .small_button("×")
                            .on_hover_text(tr(locale, TextKey::ExplorerClearClipboardTip))
                            .clicked()
                        {
                            clear_clipboard = true;
                        }
                    });
                    ui.separator();
                }
                if clear_clipboard {
                    self.explorer_clipboard = None;
                }

                let clipboard_snapshot = self.explorer_clipboard.clone();
                let mut actions = ExplorerActions {
                    clipboard: clipboard_snapshot.as_ref(),
                    select_elem: None,
                    open_view_id: None,
                    open_root_id: None,
                    rename_req: None,
                    pending_catalog: None,
                    pending_cmd: None,
                    pending_clipboard: None,
                    pending_transfer: None,
                    split_pkg_req: None,
                    pending_status: None,
                    hover_drag_hint: None,
                    locale,
                };
                let mut select_target: Option<SelectedTarget> = None;
                let mut select_target_tab: Option<InspectorTab> = None;
                let mut unmount_lib: Option<String> = None;
                #[allow(unused_mut)]
                let mut mount_req_files: Option<Vec<(String, String)>> = None;
                #[allow(unused_mut)]
                let mut open_mount_modal = false;

                let filter_q = self.explorer_filter.trim().to_ascii_lowercase();
                ScrollArea::vertical().show(ui, |ui| match self.explorer_tab {
                    ExplorerTab::Model => {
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
                        root_packages
                            .sort_by(|a, b| a.span.cmp(&b.span).then_with(|| a.id.cmp(&b.id)));
                        let mut rendered_any = false;
                        for pkg in root_packages {
                            if !filter_q.is_empty()
                                && !package_matches_filter(&self.graph, &pkg, &filter_q)
                            {
                                continue;
                            }
                            rendered_any = true;
                            render_explorer_package(
                                ui,
                                &self.graph,
                                &pkg,
                                0,
                                &self.selected_target,
                                &mut self.explorer_search,
                                &filter_q,
                                &mut actions,
                            );
                        }
                        if !rendered_any && !filter_q.is_empty() {
                            ui.add_space(12.0);
                            ui.label(
                                RichText::new(tr(locale, TextKey::ExpNoMatches))
                                    .color(palette.text_muted),
                            );
                        }
                    }
                    ExplorerTab::Instances => {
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
                        } else {
                            ui.label(
                                RichText::new(tr(locale, TextKey::ExpNoMatches))
                                    .color(palette.text_muted),
                            );
                        }
                    }
                    ExplorerTab::Libraries => {
                        let catalog = stdlib_catalog();
                        egui::CollapsingHeader::new(format!(
                            "{} ({})",
                            tr(locale, TextKey::StandardLibraries),
                            catalog.len()
                        ))
                        .default_open(true)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.add(
                                    TextEdit::singleline(&mut self.lib_browser_search)
                                        .desired_width(175.0)
                                        .hint_text(tr(locale, TextKey::ExplorerSearchStdlibHint)),
                                );
                                if !self.lib_browser_search.is_empty()
                                    && ui.small_button("×").clicked()
                                {
                                    self.lib_browser_search.clear();
                                }
                            });
                            let lib_q = self.lib_browser_search.trim().to_ascii_lowercase();
                            let default_pkg_target = self
                                .graph
                                .packages
                                .values()
                                .find(|p| p.span.file == self.active_file)
                                .or_else(|| self.graph.packages.values().next())
                                .map(|p| (p.name.clone(), p.span.file.clone()));

                            for cat in [
                                LibraryCategory::Systems,
                                LibraryCategory::Domain,
                                LibraryCategory::Kernel,
                            ] {
                                let entries: Vec<_> = catalog
                                    .iter()
                                    .filter(|e| e.category == cat)
                                    .filter(|e| {
                                        lib_q.is_empty()
                                            || e.package_name.to_ascii_lowercase().contains(&lib_q)
                                            || e.rel_path.to_ascii_lowercase().contains(&lib_q)
                                    })
                                    .collect();
                                if entries.is_empty() {
                                    continue;
                                }
                                egui::CollapsingHeader::new(format!(
                                    "{} ({})",
                                    cat.label(),
                                    entries.len()
                                ))
                                .id_salt(("stdlib_cat", cat))
                                .default_open(!lib_q.is_empty())
                                .show(ui, |ui| {
                                    for entry in entries {
                                        let is_pkg_sel = matches!(
                                            &self.selected_target,
                                            SelectedTarget::LibraryItem { rel_path, symbol_name: None, .. }
                                            if rel_path == &entry.rel_path
                                        );
                                        let resp = egui::CollapsingHeader::new(
                                            RichText::new(&entry.package_name)
                                                .strong()
                                                .color(palette.info),
                                        )
                                        .id_salt(("stdlib_pkg", &entry.rel_path))
                                        .default_open(false)
                                        .show(ui, |ui| {
                                            if let Some((ref pkg_name, ref pkg_file)) =
                                                default_pkg_target
                                            {
                                                let import_tip = tr_args(
                                                    locale,
                                                    "explorer-insert-import-tip",
                                                    &[
                                                        (
                                                            "target",
                                                            FluentValue::from(
                                                                entry.package_name.as_str(),
                                                            ),
                                                        ),
                                                        ("pkg", FluentValue::from(pkg_name.as_str())),
                                                    ],
                                                );
                                                if ui
                                                    .small_button(format!(
                                                        "+ import {}::*",
                                                        entry.package_name
                                                    ))
                                                    .on_hover_text(import_tip)
                                                    .clicked()
                                                {
                                                    actions.pending_cmd =
                                                        Some(SyssurCommand::AddPackageImport {
                                                            file: pkg_file.clone(),
                                                            package_name: pkg_name.clone(),
                                                            target: format!(
                                                                "{}::*",
                                                                entry.package_name
                                                            ),
                                                            is_private: true,
                                                        });
                                                }
                                            }
                                            let symbols: &Vec<LibrarySymbol> = self
                                                .cached_lib_symbols
                                                .entry(entry.rel_path.clone())
                                                .or_insert_with(|| {
                                                    syssur_lang::stdlib_source(&entry.rel_path)
                                                        .map(|src| {
                                                            parse_library_symbols(
                                                                &entry.rel_path,
                                                                src,
                                                                entry.category,
                                                            )
                                                        })
                                                        .unwrap_or_default()
                                                });
                                            for sym in symbols
                                                .iter()
                                                .filter(|s| s.kind != "standard library package")
                                                .take(80)
                                            {
                                                let sym_sel = matches!(
                                                    &self.selected_target,
                                                    SelectedTarget::LibraryItem { rel_path, symbol_name: Some(sn), .. }
                                                    if rel_path == &entry.rel_path && sn == &sym.name
                                                );
                                                if ui
                                                    .selectable_label(
                                                        sym_sel,
                                                        format!("{} {}", sym.kind, sym.name),
                                                    )
                                                    .clicked()
                                                {
                                                    select_target =
                                                        Some(SelectedTarget::LibraryItem {
                                                            rel_path: entry.rel_path.clone(),
                                                            package_name: entry
                                                                .package_name
                                                                .clone(),
                                                            symbol_name: Some(sym.name.clone()),
                                                            category: entry.category,
                                                        });
                                                    select_target_tab = Some(InspectorTab::Details);
                                                }
                                            }
                                        });
                                        if is_pkg_sel || resp.header_response.clicked() {
                                            if resp.header_response.clicked() {
                                                select_target = Some(SelectedTarget::LibraryItem {
                                                    rel_path: entry.rel_path.clone(),
                                                    package_name: entry.package_name.clone(),
                                                    symbol_name: None,
                                                    category: entry.category,
                                                });
                                                select_target_tab = Some(InspectorTab::Details);
                                            }
                                        }
                                    }
                                });
                            }
                        });

                        ui.separator();
                        egui::CollapsingHeader::new(format!(
                            "{} ({})",
                            tr(locale, TextKey::ExternalLibraries),
                            self.external_libraries.len()
                        ))
                        .default_open(true)
                        .show(ui, |ui| {
                            if ui.button(tr(locale, TextKey::MountLibrary)).clicked() {
                                #[cfg(not(target_arch = "wasm32"))]
                                {
                                    let picked = crate::io::pick_library_files_native();
                                    if !picked.is_empty() {
                                        mount_req_files = Some(picked);
                                    }
                                }
                                #[cfg(target_arch = "wasm32")]
                                {
                                    open_mount_modal = true;
                                }
                            }
                            for (lib_name, lib_src) in &self.external_libraries {
                                let pkg_name = std::path::Path::new(lib_name)
                                    .file_stem()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or(lib_name)
                                    .to_string();
                                ui.horizontal(|ui| {
                                    let sel = matches!(
                                        &self.selected_target,
                                        SelectedTarget::LibraryItem { rel_path, .. } if rel_path == lib_name
                                    );
                                    if ui.selectable_label(sel, lib_name).clicked() {
                                        select_target = Some(SelectedTarget::LibraryItem {
                                            rel_path: lib_name.clone(),
                                            package_name: pkg_name.clone(),
                                            symbol_name: None,
                                            category: LibraryCategory::External,
                                        });
                                        select_target_tab = Some(InspectorTab::Details);
                                    }
                                    if ui
                                        .small_button(RichText::new("×").color(palette.danger))
                                        .on_hover_text(tr(locale, TextKey::ExplorerUnmountLibTip))
                                        .clicked()
                                    {
                                        unmount_lib = Some(lib_name.clone());
                                    }
                                });
                                let symbols: &Vec<LibrarySymbol> = self
                                    .cached_lib_symbols
                                    .entry(lib_name.clone())
                                    .or_insert_with(|| {
                                        parse_library_symbols(
                                            lib_name,
                                            lib_src,
                                            LibraryCategory::External,
                                        )
                                    });
                                for sym in symbols.iter().take(12) {
                                    ui.label(
                                        RichText::new(format!("  {} {}", sym.kind, sym.name))
                                            .small()
                                            .color(palette.text_muted),
                                    );
                                }
                            }
                        });
                    }
                });

                if let Some((hint, valid)) = actions.hover_drag_hint.take() {
                    if let Some(pos) = ui.ctx().pointer_latest_pos() {
                        let color = if valid {
                            palette.accent
                        } else {
                            palette.danger
                        };
                        egui::Area::new(ui.make_persistent_id("explorer_dnd_hint"))
                            .order(egui::Order::Tooltip)
                            .interactable(false)
                            .fixed_pos(pos + egui::vec2(14.0, 14.0))
                            .show(ui.ctx(), |ui| {
                                egui::Frame::popup(ui.style()).show(ui, |ui| {
                                    ui.label(RichText::new(hint).small().color(color));
                                });
                            });
                    }
                }

                if let Some(target) = select_target {
                    self.selected_target = target;
                    if let Some(tab) = select_target_tab {
                        self.inspector_tab = tab;
                    }
                }
                if let Some(elem) = actions.select_elem {
                    self.selected_target = SelectedTarget::Element(elem);
                    self.inspector_tab = InspectorTab::Details;
                }
                if let Some(name) = unmount_lib {
                    self.unmount_external_library(&name);
                }
                if let Some(files) = mount_req_files {
                    self.mount_external_libraries(files);
                }
                if open_mount_modal {
                    self.io_modal.kind = IoModalKind::Import;
                    self.io_modal.mount_as_library = true;
                    self.io_modal.open = true;
                }
                if let Some(vid) = actions.open_view_id {
                    self.open_or_focus_view(&vid);
                }
                if let Some((rid, rkind)) = actions.open_root_id {
                    self.open_or_focus_root(&rid, rkind);
                }
                if let Some((eid, file)) = actions.rename_req {
                    let old_name = eid.short_name().to_string();
                    self.rename_dialog = Some(RenameDialog {
                        new_name: old_name.clone(),
                        old_name,
                        file,
                    });
                }
                if let Some((item, cname, file)) = actions.pending_catalog {
                    self.place_catalog_item(item, cname, file);
                }
                if let Some(cmd) = actions.pending_cmd {
                    self.execute_command(cmd);
                }
                if let Some((id, mode)) = actions.pending_clipboard {
                    match mode {
                        ExplorerClipboardMode::Cut => self.cut_explorer_element(id),
                        ExplorerClipboardMode::Copy => self.copy_explorer_element(id),
                    }
                }
                if let Some((source_id, target_pkg_id, mode)) = actions.pending_transfer {
                    self.transfer_element_to_package(&source_id, &target_pkg_id, mode);
                } else if let Some(pid) = actions.split_pkg_req {
                    self.open_split_package_dialog(pid);
                } else if let Some(msg) = actions.pending_status {
                    self.status_line = msg;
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

fn matches_filter_fields(
    q: &str,
    name: &str,
    id: &ElementId,
    extra: Option<&str>,
    kind: &str,
) -> bool {
    if q.is_empty() {
        return true;
    }
    name.to_ascii_lowercase().contains(q)
        || id.as_str().to_ascii_lowercase().contains(q)
        || kind.to_ascii_lowercase().contains(q)
        || extra.is_some_and(|e| e.to_ascii_lowercase().contains(q))
}

fn part_matches_filter(part: &syssur_model::PartUsage, q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    let ty = part.type_def.as_ref().map(|t| t.as_str());
    matches_filter_fields(q, &part.name, &part.id, ty, "part")
        || part
            .nested_parts
            .iter()
            .any(|c| part_matches_filter(c, q))
}

fn action_matches_filter(act: &ActionNode, q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    matches_filter_fields(q, &act.name, &act.id, None, "action")
        || act.children.iter().any(|c| action_matches_filter(c, q))
}

fn state_matches_filter(st: &StateNode, q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    matches_filter_fields(q, &st.name, &st.id, None, "state")
        || st.children.iter().any(|c| state_matches_filter(c, q))
}

fn package_matches_filter(graph: &DefinitionGraph, pkg: &PackageNode, q: &str) -> bool {
    if matches_filter_fields(q, &pkg.name, &pkg.id, None, "pkg") {
        return true;
    }
    graph
        .packages
        .values()
        .filter(|p| is_direct_pkg_child(&pkg.id, &p.id))
        .any(|c| package_matches_filter(graph, c, q))
        || graph
            .views
            .values()
            .filter(|v| is_direct_pkg_child(&pkg.id, &v.id))
            .any(|v| matches_filter_fields(q, &v.name, &v.id, None, "view"))
        || graph
            .part_defs
            .values()
            .filter(|d| is_direct_pkg_child(&pkg.id, &d.id))
            .any(|d| matches_filter_fields(q, &d.name, &d.id, None, "part def"))
        || graph
            .top_level_parts
            .values()
            .filter(|p| is_direct_pkg_child(&pkg.id, &p.id))
            .any(|p| part_matches_filter(p, q))
        || graph
            .port_defs
            .values()
            .filter(|p| is_direct_pkg_child(&pkg.id, &p.id))
            .any(|p| matches_filter_fields(q, &p.name, &p.id, None, "port def"))
        || graph
            .actions
            .values()
            .filter(|a| is_direct_pkg_child(&pkg.id, &a.id))
            .any(|a| action_matches_filter(a, q))
        || graph
            .states
            .values()
            .filter(|s| is_direct_pkg_child(&pkg.id, &s.id))
            .any(|s| state_matches_filter(s, q))
        || graph
            .requirements
            .values()
            .filter(|r| is_direct_pkg_child(&pkg.id, &r.id))
            .any(|r| {
                matches_filter_fields(q, &r.name, &r.id, r.short_id.as_deref(), "requirement")
            })
        || graph
            .generic_elements
            .values()
            .filter(|g| is_direct_pkg_child(&pkg.id, &g.id))
            .any(|g| {
                matches_filter_fields(
                    q,
                    &g.name,
                    &g.id,
                    g.type_ref.as_ref().map(|t| t.as_str()),
                    short_kind_tag(g.kind, g.is_def),
                )
            })
}

#[allow(clippy::too_many_arguments)]
fn render_explorer_package(
    ui: &mut Ui,
    graph: &DefinitionGraph,
    pkg: &PackageNode,
    depth: usize,
    selected_target: &SelectedTarget,
    explorer_search: &mut String,
    filter_q: &str,
    actions: &mut ExplorerActions<'_>,
) {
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
        true,
        depth,
        pkg_selected,
        CatalogCategory::NamespacesAndAnnotations,
        "package",
        false,
        pkg_prefix_lbl,
        draggable_pkg,
        cut_tag_for(locale, clipboard, &pkg.id),
        |ui| {
        let child_depth = depth + 1;
        // Direct child sub-packages first
        let mut child_pkgs: Vec<_> = graph
            .packages
            .values()
            .filter(|p| is_direct_pkg_child(&pkg.id, &p.id))
            .filter(|p| child_filter.is_empty() || package_matches_filter(graph, p, child_filter))
            .cloned()
            .collect();
        child_pkgs.sort_by(|a, b| a.span.cmp(&b.span).then_with(|| a.id.cmp(&b.id)));
        for child_pkg in child_pkgs {
            render_explorer_package(
                ui,
                graph,
                &child_pkg,
                child_depth,
                selected_target,
                explorer_search,
                child_filter,
                actions,
            );
        }

        // Views
        let mut pkg_views: Vec<&syssur_model::ViewDef> = graph
            .views
            .values()
            .filter(|v| is_direct_pkg_child(&pkg.id, &v.id))
            .filter(|v| matches_filter_fields(child_filter, &v.name, &v.id, None, "view"))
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
                child_depth,
                selected,
                CatalogCategory::ViewsAndMetadata,
                "view",
                !v.is_usage,
                view_label,
                Some(v.id.clone()),
                cut_tag_for(locale, clipboard, &v.id),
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
            .filter(|d| is_direct_pkg_child(&pkg.id, &d.id))
            .filter(|d| matches_filter_fields(child_filter, &d.name, &d.id, None, "part def"))
        {
            let selected = matches!(selected_target, SelectedTarget::Element(id) if id == &pd.id);
            let resp = explorer_icon_row(
                ui,
                child_depth,
                selected,
                CatalogCategory::Structure,
                "part",
                true,
                format!("part def {}", pd.name),
                Some(pd.id.clone()),
                cut_tag_for(locale, clipboard, &pd.id),
            );
            if resp.clicked() {
                actions.select_elem = Some(pd.id.clone());
                actions.open_root_id = Some((pd.id.clone(), ViewKind::General));
            }
            explorer_element_context_menu(
                &resp,
                &pd.id,
                &pd.name,
                "part def",
                &pd.span.file,
                Some(ViewKind::General),
                actions,
            );
        }

        // Top-level part usages
        for pu in graph
            .top_level_parts
            .values()
            .filter(|p| is_direct_pkg_child(&pkg.id, &p.id))
            .filter(|p| part_matches_filter(p, child_filter))
        {
            render_explorer_part(
                ui,
                pu,
                child_depth,
                true,
                selected_target,
                actions,
            );
        }

        // Port definitions
        for pdef in graph
            .port_defs
            .values()
            .filter(|p| is_direct_pkg_child(&pkg.id, &p.id))
            .filter(|p| matches_filter_fields(child_filter, &p.name, &p.id, None, "port def"))
        {
            let selected = matches!(selected_target, SelectedTarget::Element(id) if id == &pdef.id);
            let resp = explorer_icon_row(
                ui,
                child_depth,
                selected,
                CatalogCategory::PortsAndInterfaces,
                "port",
                true,
                format!("port def {}", pdef.name),
                Some(pdef.id.clone()),
                cut_tag_for(locale, clipboard, &pdef.id),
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
            .filter(|a| is_direct_pkg_child(&pkg.id, &a.id))
            .filter(|a| action_matches_filter(a, child_filter))
        {
            render_explorer_action(
                ui,
                act,
                child_depth,
                selected_target,
                actions,
            );
        }

        // States
        for st in graph
            .states
            .values()
            .filter(|s| is_direct_pkg_child(&pkg.id, &s.id))
            .filter(|s| state_matches_filter(s, child_filter))
        {
            render_explorer_state(
                ui,
                st,
                child_depth,
                selected_target,
                actions,
            );
        }

        // Requirements
        for req in graph
            .requirements
            .values()
            .filter(|r| is_direct_pkg_child(&pkg.id, &r.id))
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
            let selected = matches!(selected_target, SelectedTarget::Element(id) if id == &req.id);
            let badge = req
                .short_id
                .as_deref()
                .map(|s| format!("[{s}] "))
                .unwrap_or_default();
            let resp = explorer_icon_row(
                ui,
                child_depth,
                selected,
                CatalogCategory::CalcConstraintsRequirements,
                "requirement",
                !req.is_usage,
                format!("req {badge}{}", req.name),
                Some(req.id.clone()),
                cut_tag_for(locale, clipboard, &req.id),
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
            .filter(|g| is_direct_pkg_child(&pkg.id, &g.id))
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
                selected,
                cat,
                kw,
                elem.is_def,
                display_label,
                Some(elem.id.clone()),
                cut_tag_for(locale, clipboard, &elem.id),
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
                false,
                CatalogCategory::NamespacesAndAnnotations,
                "filter",
                false,
                filtered_lbl,
                None,
                None,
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
    });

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
        if ui.button(tr(locale, TextKey::ExplorerOpenPkgDiagram)).clicked() {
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
                actions.pending_catalog = Some((item, Some(pkg.name.clone()), pkg.span.file.clone()));
                ui.close();
            }
        } else {
            ui.menu_button(tr(locale, TextKey::ExplorerCreateInPkg), |ui| {
                if let Some(item) = show_create_submenus(ui, "", CreateContext::PackageExplorer) {
                    actions.pending_catalog = Some((item, Some(pkg.name.clone()), pkg.span.file.clone()));
                    ui.close();
                }
            });
            ui.menu_button(tr(locale, TextKey::ExplorerTransformPkg), |ui| {
                if ui.button(tr(locale, TextKey::ExplorerToggleLibPkg)).clicked() {
                    actions.pending_cmd = Some(SyssurCommand::ToggleModifier {
                        file: pkg.span.file.clone(),
                        element_name: pkg.name.clone(),
                        modifier: "library".to_string(),
                    });
                    ui.close();
                }
                if ui.button(tr(locale, TextKey::ExplorerToggleStdlibPkg)).clicked() {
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
            && ui.button(tr(locale, TextKey::CtxMovePackageToFile)).clicked()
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

fn explorer_element_context_menu(
    resp: &egui::Response,
    id: &ElementId,
    name: &str,
    kind_hint: &str,
    file: &str,
    inspect_kind: Option<ViewKind>,
    actions: &mut ExplorerActions<'_>,
) {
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

const EXPLORER_INDENT_STEP: f32 = 14.0;
const EXPLORER_TOGGLE_W: f32 = 14.0;

fn explorer_row_height(ui: &Ui) -> f32 {
    let font_id = egui::TextStyle::Body.resolve(ui.style());
    (font_id.size * 1.45).max(19.0)
}

fn explorer_gutter_width(depth: usize, has_toggle: bool) -> f32 {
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

#[allow(clippy::too_many_arguments)]
fn explorer_icon_row_inner(
    ui: &mut Ui,
    selected: bool,
    category: CatalogCategory,
    keyword: &str,
    is_def: bool,
    label: impl Into<String>,
    payload: Option<ElementId>,
    cut_tag: Option<&str>,
) -> egui::Response {
    let label = label.into();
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

    if let Some(p) = payload {
        let tip = p.as_str().to_string();
        resp.dnd_set_drag_payload(p);
        return resp.on_hover_text(tip);
    }
    resp
}

#[allow(clippy::too_many_arguments)]
fn explorer_icon_row(
    ui: &mut Ui,
    depth: usize,
    selected: bool,
    category: CatalogCategory,
    keyword: &str,
    is_def: bool,
    label: impl Into<String>,
    payload: Option<ElementId>,
    cut_tag: Option<&str>,
) -> egui::Response {
    let row_height = explorer_row_height(ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        paint_tree_indent(ui, depth, row_height, false);
        explorer_icon_row_inner(
            ui,
            selected,
            category,
            keyword,
            is_def,
            label,
            payload,
            cut_tag,
        )
    })
    .inner
}

#[allow(clippy::too_many_arguments)]
fn explorer_collapsing_with_icon(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    default_open: bool,
    depth: usize,
    selected: bool,
    category: CatalogCategory,
    keyword: &str,
    is_def: bool,
    label: impl Into<String>,
    drag_payload: Option<ElementId>,
    cut_tag: Option<&str>,
    add_body: impl FnOnce(&mut Ui),
) -> egui::Response {
    let label = label.into();
    let id = ui.make_persistent_id(id_salt);
    let row_height = explorer_row_height(ui);
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
        ui.ctx(),
        id,
        default_open,
    );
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
            paint_tree_chevron(ui, toggle_rect, state.openness(ui.ctx()), toggle_resp.hovered());
            explorer_icon_row_inner(
                ui,
                selected,
                category,
                keyword,
                is_def,
                label,
                drag_payload,
                cut_tag,
            )
        })
        .inner;
    state.show_body_unindented(ui, add_body);
    state.store(ui.ctx());
    header_resp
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
            selected,
            CatalogCategory::Structure,
            "part",
            false,
            label,
            Some(part.id.clone()),
            cut_tag,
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
            selected,
            CatalogCategory::Structure,
            "part",
            false,
            label,
            Some(part.id.clone()),
            cut_tag,
            |ui| {
                for child in &part.nested_parts {
                    render_explorer_part(
                        ui,
                        child,
                        depth + 1,
                        false,
                        selected_target,
                        actions,
                    );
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
            selected,
            CatalogCategory::ActionsAndControl,
            prefix,
            false,
            label,
            Some(act.id.clone()),
            cut_tag,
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
            selected,
            CatalogCategory::ActionsAndControl,
            prefix,
            false,
            label,
            Some(act.id.clone()),
            cut_tag,
            |ui| {
                for child in &act.children {
                    render_explorer_action(
                        ui,
                        child,
                        depth + 1,
                        selected_target,
                        actions,
                    );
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
            selected,
            CatalogCategory::StatesAndTransitions,
            "state",
            st.is_def,
            label,
            Some(st.id.clone()),
            cut_tag,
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
            selected,
            CatalogCategory::StatesAndTransitions,
            "state",
            st.is_def,
            label,
            Some(st.id.clone()),
            cut_tag,
            |ui| {
                for child in &st.children {
                    render_explorer_state(
                        ui,
                        child,
                        depth + 1,
                        selected_target,
                        actions,
                    );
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explorer_indentation_scales_monotonically_and_aligns_leaf_and_collapsible_siblings() {
        for depth in 0..=4 {
            assert_eq!(
                explorer_gutter_width(depth, true) + EXPLORER_TOGGLE_W,
                explorer_gutter_width(depth, false),
                "sibling leaf and collapsible icons must align at depth {depth}"
            );
            assert_eq!(
                explorer_gutter_width(depth + 1, false) - explorer_gutter_width(depth, false),
                EXPLORER_INDENT_STEP
            );
        }
    }
}

