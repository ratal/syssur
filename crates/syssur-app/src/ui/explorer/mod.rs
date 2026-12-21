mod filter;
mod libraries;
mod tree;

use crate::app::{ExplorerClipboard, ExplorerClipboardMode, RenameDialog, SyssurApp};
use crate::i18n::{tr, tr_args, FluentValue, Locale, TextKey};
use crate::io::IoModalKind;
use crate::ui::inspector::{InspectorTab, SelectedTarget};
use crate::ui::theme::ThemePalette;
use egui::{RichText, ScrollArea, TextEdit, Ui};
use filter::package_matches_filter;
use syssur_cmd::{SyssurCommand, TransferMode};
use syssur_model::{DefinitionGraph, ElementId, InstanceNode, ViewKind};
use tree::{
    render_explorer_namespace_members, render_explorer_package, render_instance_tree_ui,
    ExplorerTreeView,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum ExplorerTab {
    #[default]
    Model,
    Instances,
    Libraries,
}

pub(super) struct ExplorerActions<'a> {
    pub(super) clipboard: Option<&'a ExplorerClipboard>,
    pub(super) suspect_elements:
        &'a std::collections::BTreeMap<ElementId, syssur_model::SuspectImpact>,
    pub(super) select_elem: Option<ElementId>,
    pub(super) open_view_id: Option<ElementId>,
    pub(super) open_root_id: Option<(ElementId, ViewKind)>,
    pub(super) rename_req: Option<(ElementId, String)>,
    pub(super) pending_catalog: Option<(
        &'static crate::catalog::SysmlCatalogItem,
        Option<String>,
        String,
    )>,
    pub(super) pending_cmd: Option<SyssurCommand>,
    pub(super) pending_clipboard: Option<(ElementId, ExplorerClipboardMode)>,
    pub(super) pending_transfer: Option<(ElementId, ElementId, TransferMode)>,
    pub(super) split_pkg_req: Option<ElementId>,
    pub(super) pending_status: Option<String>,
    pub(super) hover_drag_hint: Option<(String, bool)>,
    pub(super) locale: Locale,
}

pub(super) fn cut_tag_for(
    locale: Locale,
    clipboard: Option<&ExplorerClipboard>,
    id: &ElementId,
) -> Option<&'static str> {
    clipboard
        .is_some_and(|cb| cb.mode == ExplorerClipboardMode::Cut && &cb.element_id == id)
        .then(|| tr(locale, TextKey::ExplorerCutTag))
}

pub(super) fn can_transfer_in_explorer(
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
        if !self.explorer.open {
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
                        &mut self.explorer.tab,
                        ExplorerTab::Model,
                        tr(locale, TextKey::ExpTabModel),
                    );
                    ui.selectable_value(
                        &mut self.explorer.tab,
                        ExplorerTab::Instances,
                        tr(locale, TextKey::ExpTabInstances),
                    );
                    ui.selectable_value(
                        &mut self.explorer.tab,
                        ExplorerTab::Libraries,
                        tr(locale, TextKey::ExpTabLibs),
                    );
                });
                ui.separator();

                if self.explorer.tab == ExplorerTab::Model {
                    ui.horizontal(|ui| {
                        let clear_w = if self.explorer.filter.is_empty() {
                            0.0
                        } else {
                            22.0
                        };
                        ui.add(
                            TextEdit::singleline(&mut self.explorer.filter)
                                .desired_width((ui.available_width() - clear_w).max(80.0))
                                .hint_text(tr(locale, TextKey::ExpFilterHint)),
                        );
                        if !self.explorer.filter.is_empty() && ui.small_button("×").clicked() {
                            self.explorer.filter.clear();
                        }
                    });
                    ui.separator();
                }

                let mut clear_clipboard = false;
                if let Some(cb) = &self.explorer.clipboard {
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
                        ui.label(RichText::new(banner_text).small().color(palette.info));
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
                    self.explorer.clipboard = None;
                }

                let clipboard_snapshot = self.explorer.clipboard.clone();
                let suspect_snapshot = self.graph.suspect_elements.clone();
                let mut actions = ExplorerActions {
                    clipboard: clipboard_snapshot.as_ref(),
                    suspect_elements: &suspect_snapshot,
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

                let filter_q = self.explorer.filter.trim().to_ascii_lowercase();
                ScrollArea::vertical().show(ui, |ui| match self.explorer.tab {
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
                            .collect();
                        root_packages
                            .sort_by(|a, b| a.span.cmp(&b.span).then_with(|| a.id.cmp(&b.id)));
                        let mut rendered_any = false;
                        let tree_view = ExplorerTreeView {
                            graph: &self.graph,
                            selected_target: &self.inspector.selected_target,
                            filter_q: &filter_q,
                        };
                        for pkg in root_packages {
                            if !filter_q.is_empty()
                                && !package_matches_filter(&self.graph, pkg, &filter_q)
                            {
                                continue;
                            }
                            rendered_any = true;
                            render_explorer_package(
                                ui,
                                &tree_view,
                                pkg,
                                0,
                                &mut self.explorer.search,
                                &mut actions,
                            );
                        }
                        if render_explorer_namespace_members(ui, &tree_view, None, 0, &mut actions)
                        {
                            rendered_any = true;
                        }
                        if render_explorer_namespace_members(ui, &tree_view, None, 0, &mut actions)
                        {
                            rendered_any = true;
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
                            let mut sel_path = match &self.inspector.selected_target {
                                SelectedTarget::Node { path, .. } => Some(path.clone()),
                                _ => None,
                            };
                            render_instance_tree_ui(ui, &tree, &mut sel_path);
                            if let Some(p) = sel_path {
                                if let Some(leaf) = p.leaf().cloned() {
                                    self.inspector.selected_target = SelectedTarget::Node {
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
                        let lib_out = libraries::render_libraries_tab(
                            ui,
                            &libraries::LibrariesTabCtx {
                                graph: &self.graph,
                                active_file: &self.active_file,
                                selected_target: &self.inspector.selected_target,
                                external_libraries: &self.external_libraries,
                                palette: &palette,
                                locale,
                            },
                            &mut self.explorer.lib_browser_search,
                            &mut self.explorer.cached_lib_symbols,
                            &mut actions,
                        );
                        select_target = lib_out.select_target;
                        select_target_tab = lib_out.select_target_tab;
                        unmount_lib = lib_out.unmount_lib;
                        mount_req_files = lib_out.mount_req_files;
                        open_mount_modal = lib_out.open_mount_modal;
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
                    self.inspector.selected_target = target;
                    if let Some(tab) = select_target_tab {
                        self.inspector.tab = tab;
                    }
                }
                if let Some(elem) = actions.select_elem {
                    self.inspector.selected_target = SelectedTarget::Element(elem);
                    self.inspector.tab = InspectorTab::Details;
                }
                if let Some(name) = unmount_lib {
                    self.unmount_external_library(&name);
                }
                if let Some(files) = mount_req_files {
                    self.mount_external_libraries(files);
                }
                if open_mount_modal {
                    self.modals.io.kind = IoModalKind::Import;
                    self.modals.io.mount_as_library = true;
                    self.modals.io.open = true;
                }
                if let Some(vid) = actions.open_view_id {
                    self.open_or_focus_view(&vid);
                }
                if let Some((rid, rkind)) = actions.open_root_id {
                    self.open_or_focus_root(&rid, rkind);
                }
                if let Some((eid, file)) = actions.rename_req {
                    let old_name = eid.short_name().to_string();
                    self.modals.rename_dialog = Some(RenameDialog {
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

#[cfg(test)]
mod tests {
    use super::tree::{explorer_gutter_width, EXPLORER_INDENT_STEP, EXPLORER_TOGGLE_W};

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
