mod filter;
mod libraries;
mod tree;

use crate::app::{ExplorerClipboard, ExplorerClipboardMode, RenameDialog, SyssurApp};
use crate::i18n::{tr, tr_args, FluentValue, Locale, TextKey};
use crate::io::IoModalKind;
use crate::ui::icons::{icon_button, UiIcon};
use crate::ui::inspector::{InspectorTab, SelectedTarget};
use crate::ui::theme::ThemePalette;
use egui::{Key, Modifiers, RichText, ScrollArea, TextEdit, Ui};
use syssur_cmd::{SyssurCommand, TransferMode};
use syssur_model::{DefinitionGraph, ElementId, InstanceNode, ViewKind};
use tree::{
    render_explorer_namespace_members, render_explorer_package, render_instance_tree_ui,
    short_kind_tag, ExplorerNavigation, ExplorerTreeView, ExplorerVisibleRow,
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
    navigation: ExplorerNavigation,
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

fn selected_element_id(target: &SelectedTarget) -> Option<&ElementId> {
    match target {
        SelectedTarget::Element(id) => Some(id),
        SelectedTarget::Node { element_id, .. } => Some(element_id),
        _ => None,
    }
}

fn nearest_package_id(graph: &DefinitionGraph, target: &ElementId) -> Option<ElementId> {
    nearest_package_id_from(graph.packages.keys(), target).cloned()
}

fn nearest_package_id_from<'a>(
    package_ids: impl IntoIterator<Item = &'a ElementId>,
    target: &ElementId,
) -> Option<&'a ElementId> {
    package_ids
        .into_iter()
        .filter(|pkg| target == *pkg || target.as_str().starts_with(&format!("{}::", pkg)))
        .max_by_key(|pkg| pkg.as_str().len())
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ExplorerSearchResult {
    id: ElementId,
    label: String,
}

fn explorer_search_results(graph: &DefinitionGraph, query: &str) -> Vec<ExplorerSearchResult> {
    fn push_if_matching(
        out: &mut Vec<ExplorerSearchResult>,
        query: &str,
        id: &ElementId,
        name: &str,
        kind: &str,
        extra: Option<&str>,
    ) {
        if filter::matches_filter_fields(query, name, id, extra, kind) {
            out.push(ExplorerSearchResult {
                id: id.clone(),
                label: format!("{kind} {name}  ·  {}", id.as_str()),
            });
        }
    }

    fn collect_parts(
        out: &mut Vec<ExplorerSearchResult>,
        query: &str,
        part: &syssur_model::PartUsage,
    ) {
        push_if_matching(
            out,
            query,
            &part.id,
            &part.name,
            "part",
            part.type_def.as_ref().map(|id| id.as_str()),
        );
        for child in &part.nested_parts {
            collect_parts(out, query, child);
        }
    }

    fn collect_actions(
        out: &mut Vec<ExplorerSearchResult>,
        query: &str,
        action: &syssur_model::ActionNode,
    ) {
        push_if_matching(out, query, &action.id, &action.name, "action", None);
        for child in &action.children {
            collect_actions(out, query, child);
        }
    }

    fn collect_states(
        out: &mut Vec<ExplorerSearchResult>,
        query: &str,
        state: &syssur_model::StateNode,
    ) {
        push_if_matching(
            out,
            query,
            &state.id,
            &state.name,
            if state.is_def { "state def" } else { "state" },
            None,
        );
        for child in &state.children {
            collect_states(out, query, child);
        }
    }

    if query.is_empty() {
        return Vec::new();
    }
    let mut results = Vec::new();
    for package in graph.packages.values() {
        push_if_matching(&mut results, query, &package.id, &package.name, "pkg", None);
    }
    for view in graph.views.values() {
        push_if_matching(
            &mut results,
            query,
            &view.id,
            &view.name,
            if view.is_usage { "view" } else { "view def" },
            None,
        );
    }
    for part in graph.part_defs.values() {
        push_if_matching(&mut results, query, &part.id, &part.name, "part def", None);
    }
    for part in graph.top_level_parts.values() {
        collect_parts(&mut results, query, part);
    }
    for port in graph.port_defs.values() {
        push_if_matching(
            &mut results,
            query,
            &port.id,
            &port.name,
            "port def",
            None,
        );
    }
    for action in graph.actions.values() {
        collect_actions(&mut results, query, action);
    }
    for state in graph.states.values() {
        collect_states(&mut results, query, state);
    }
    for requirement in graph.requirements.values() {
        push_if_matching(
            &mut results,
            query,
            &requirement.id,
            &requirement.name,
            "requirement",
            requirement.short_id.as_deref(),
        );
    }
    for element in graph.generic_elements.values() {
        push_if_matching(
            &mut results,
            query,
            &element.id,
            &element.name,
            short_kind_tag(element.kind, element.is_def),
            element.type_ref.as_ref().map(|id| id.as_str()),
        );
    }
    results.sort_by(|a, b| {
        a.id.as_str()
            .cmp(b.id.as_str())
            .then_with(|| a.label.cmp(&b.label))
    });
    results
}

fn render_explorer_search_results(
    ui: &mut Ui,
    graph: &DefinitionGraph,
    query: &str,
    focus_root: Option<&ElementId>,
    selected_target: &SelectedTarget,
    actions: &mut ExplorerActions<'_>,
) -> bool {
    let mut rendered_any = false;
    for result in explorer_search_results(graph, query)
        .into_iter()
        .filter(|result| {
            focus_root.is_none_or(|root| {
                &result.id == root
                    || result
                        .id
                        .as_str()
                        .starts_with(&format!("{}::", root.as_str()))
            })
        })
    {
        rendered_any = true;
        let selected = selected_element_id(selected_target) == Some(&result.id);
        let response = ui.add_sized(
            [ui.available_width(), 22.0],
            egui::Button::new(result.label).frame(false).selected(selected),
        );
        if response.clicked() {
            response.request_focus();
            *actions.navigation.row_focus_request.borrow_mut() = Some(result.id.clone());
            actions.select_elem = Some(result.id.clone());
        }
        if actions.navigation.pending_focus.as_ref() == Some(&result.id) {
            response.request_focus();
        }
        let keyboard_focused = actions.navigation.focused_id.as_ref() == Some(&result.id)
            || actions.navigation.row_focus_request.borrow().as_ref() == Some(&result.id);
        if keyboard_focused {
            ui.painter().rect_stroke(
                response.rect.shrink(1.0),
                3.0,
                egui::Stroke::new(1.0, ui.visuals().strong_text_color().gamma_multiply(0.9)),
                egui::StrokeKind::Inside,
            );
        }
        if actions.navigation.scroll_target.as_ref() == Some(&result.id) {
            response.scroll_to_me(Some(egui::Align::Center));
        }
        actions
            .navigation
            .visible_rows
            .borrow_mut()
            .push(ExplorerVisibleRow {
                id: result.id,
                depth: 0,
                can_expand: false,
                expanded: false,
                has_focus: response.has_focus(),
            });
    }
    rendered_any
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExplorerNavKey {
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    Enter,
    Escape,
}

enum ExplorerNavAction {
    Focus(ElementId),
    Toggle(ElementId, bool),
    Select(ElementId),
    ExitFocus,
}

fn explorer_navigation_action(
    rows: &[ExplorerVisibleRow],
    focused_id: Option<&ElementId>,
    key: ExplorerNavKey,
) -> Option<ExplorerNavAction> {
    if rows.is_empty() {
        return None;
    }
    if key == ExplorerNavKey::Escape {
        return Some(ExplorerNavAction::ExitFocus);
    }
    let current = focused_id
        .and_then(|id| rows.iter().position(|row| &row.id == id))
        .unwrap_or(0);
    let row = &rows[current];
    let action = match key {
        ExplorerNavKey::Up => Some(ExplorerNavAction::Focus(
            rows[current.saturating_sub(1)].id.clone(),
        )),
        ExplorerNavKey::Down => Some(ExplorerNavAction::Focus(
            rows[(current + 1).min(rows.len() - 1)].id.clone(),
        )),
        ExplorerNavKey::Home => Some(ExplorerNavAction::Focus(rows[0].id.clone())),
        ExplorerNavKey::End => Some(ExplorerNavAction::Focus(rows[rows.len() - 1].id.clone())),
        ExplorerNavKey::Enter => Some(ExplorerNavAction::Select(row.id.clone())),
        ExplorerNavKey::Left => {
            if row.can_expand && row.expanded {
                Some(ExplorerNavAction::Toggle(row.id.clone(), false))
            } else {
                rows[..current]
                    .iter()
                    .rev()
                    .find(|candidate| candidate.depth < row.depth)
                    .map(|parent| ExplorerNavAction::Focus(parent.id.clone()))
            }
        }
        ExplorerNavKey::Right => {
            if row.can_expand && !row.expanded {
                Some(ExplorerNavAction::Toggle(row.id.clone(), true))
            } else {
                rows.get(current + 1)
                    .filter(|candidate| candidate.depth > row.depth)
                    .map(|child| ExplorerNavAction::Focus(child.id.clone()))
            }
        }
        ExplorerNavKey::Escape => None,
    };
    action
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
                    if self
                        .explorer
                        .tree_focus_root
                        .as_ref()
                        .is_some_and(|id| !self.graph.packages.contains_key(id))
                    {
                        self.explorer.tree_focus_root = None;
                    }
                    let selected_id = selected_element_id(&self.inspector.selected_target).cloned();
                    let selected_package = selected_id
                        .as_ref()
                        .and_then(|id| nearest_package_id(&self.graph, id));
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
                    ui.horizontal(|ui| {
                        let filter_active = !self.explorer.filter.is_empty();
                        if icon_button(
                            ui,
                            UiIcon::CollapseAll,
                            false,
                            !filter_active,
                            tr(locale, TextKey::ExplorerCollapseAll),
                            &palette,
                        )
                        .clicked()
                        {
                            self.explorer.tree_open_override = Some(false);
                            self.explorer.tree_node_open = None;
                        }
                        if icon_button(
                            ui,
                            UiIcon::ExpandAll,
                            false,
                            !filter_active,
                            tr(locale, TextKey::ExplorerExpandAll),
                            &palette,
                        )
                        .clicked()
                        {
                            self.explorer.tree_open_override = Some(true);
                            self.explorer.tree_node_open = None;
                        }
                        if icon_button(
                            ui,
                            UiIcon::Reveal,
                            false,
                            selected_id.is_some(),
                            tr(locale, TextKey::ExplorerRevealSelection),
                            &palette,
                        )
                        .clicked()
                        {
                            self.explorer.tree_reveal_target = selected_id.clone();
                            self.explorer.tree_scroll_target = selected_id.clone();
                            self.explorer.tree_pending_focus = selected_id.clone();
                            self.explorer.tree_focused_id = selected_id;
                        }
                        let focus_active = self.explorer.tree_focus_root.is_some();
                        let focus_tooltip = if focus_active {
                            TextKey::ExplorerExitFocus
                        } else {
                            TextKey::ExplorerFocusSubtree
                        };
                        if icon_button(
                            ui,
                            UiIcon::Focus,
                            focus_active,
                            focus_active || selected_package.is_some(),
                            tr(locale, focus_tooltip),
                            &palette,
                        )
                        .clicked()
                        {
                            if focus_active {
                                self.explorer.tree_focus_root = None;
                            } else {
                                self.explorer.tree_focus_root = selected_package;
                            }
                            if let Some(root) = self.explorer.tree_focus_root.clone() {
                                self.explorer.tree_reveal_target = Some(root.clone());
                                self.explorer.tree_scroll_target = Some(root);
                            }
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
                let tree_open_override = self.explorer.tree_open_override.take();
                let tree_node_open = self.explorer.tree_node_open.take();
                let tree_reveal_target = self.explorer.tree_reveal_target.take();
                let tree_scroll_target = self.explorer.tree_scroll_target.take();
                let tree_focused_id = self.explorer.tree_focused_id.clone();
                let tree_pending_focus = self.explorer.tree_pending_focus.take();
                let navigation = ExplorerNavigation {
                    open_override: tree_open_override,
                    node_open: tree_node_open,
                    reveal_target: tree_reveal_target,
                    scroll_target: tree_scroll_target,
                    focused_id: tree_focused_id,
                    pending_focus: tree_pending_focus,
                    filter_active: !self.explorer.filter.is_empty(),
                    visible_rows: std::rc::Rc::new(std::cell::RefCell::new(Vec::new())),
                    row_focus_request: std::rc::Rc::new(std::cell::RefCell::new(None)),
                };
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
                    navigation,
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
                        if !filter_q.is_empty() {
                            let rendered_any = render_explorer_search_results(
                                ui,
                                &self.graph,
                                &filter_q,
                                self.explorer.tree_focus_root.as_ref(),
                                &self.inspector.selected_target,
                                &mut actions,
                            );
                            if !rendered_any {
                                ui.add_space(12.0);
                                ui.label(
                                    RichText::new(tr(locale, TextKey::ExpNoMatches))
                                        .color(palette.text_muted),
                                );
                            }
                            return;
                        }
                        let mut root_packages: Vec<_> = self
                            .graph
                            .packages
                            .values()
                            .filter(|p| {
                                if let Some(root) = self.explorer.tree_focus_root.as_ref() {
                                    &p.id == root
                                } else {
                                    !self.graph.packages.keys().any(|other| {
                                        other != &p.id
                                            && p.id
                                                .as_str()
                                                .starts_with(&format!("{}::", other.as_str()))
                                    })
                                }
                            })
                            .collect();
                        root_packages
                            .sort_by(|a, b| a.span.cmp(&b.span).then_with(|| a.id.cmp(&b.id)));
                        let tree_view = ExplorerTreeView {
                            graph: &self.graph,
                            selected_target: &self.inspector.selected_target,
                            filter_q: "",
                        };
                        for pkg in root_packages {
                            render_explorer_package(
                                ui,
                                &tree_view,
                                pkg,
                                0,
                                &mut self.explorer.search,
                                &mut actions,
                            );
                        }
                        if self.explorer.tree_focus_root.is_none()
                            && render_explorer_namespace_members(
                                ui,
                                &tree_view,
                                None,
                                0,
                                &mut actions,
                            )
                        {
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

                if self.explorer.tab == ExplorerTab::Model {
                    let clicked_focus = actions.navigation.row_focus_request.borrow_mut().take();
                    if let Some(id) = clicked_focus.clone() {
                        self.explorer.tree_focused_id = Some(id);
                    }
                    let tree_has_focus = clicked_focus.is_some()
                        || actions
                            .navigation
                            .visible_rows
                            .borrow()
                            .iter()
                            .any(|row| row.has_focus);
                    if tree_has_focus {
                        let key = ui.input_mut(|input| {
                            if input.consume_key(Modifiers::NONE, Key::ArrowUp) {
                                Some(ExplorerNavKey::Up)
                            } else if input.consume_key(Modifiers::NONE, Key::ArrowDown) {
                                Some(ExplorerNavKey::Down)
                            } else if input.consume_key(Modifiers::NONE, Key::ArrowLeft) {
                                Some(ExplorerNavKey::Left)
                            } else if input.consume_key(Modifiers::NONE, Key::ArrowRight) {
                                Some(ExplorerNavKey::Right)
                            } else if input.consume_key(Modifiers::NONE, Key::Home) {
                                Some(ExplorerNavKey::Home)
                            } else if input.consume_key(Modifiers::NONE, Key::End) {
                                Some(ExplorerNavKey::End)
                            } else if input.consume_key(Modifiers::NONE, Key::Enter) {
                                Some(ExplorerNavKey::Enter)
                            } else if self.explorer.tree_focus_root.is_some()
                                && input.consume_key(Modifiers::NONE, Key::Escape)
                            {
                                Some(ExplorerNavKey::Escape)
                            } else {
                                None
                            }
                        });
                        if let Some(action) = key.and_then(|key| {
                            explorer_navigation_action(
                                &actions.navigation.visible_rows.borrow(),
                                self.explorer.tree_focused_id.as_ref(),
                                key,
                            )
                        }) {
                            match action {
                                ExplorerNavAction::Focus(id) => {
                                    self.explorer.tree_focused_id = Some(id.clone());
                                    self.explorer.tree_pending_focus = Some(id.clone());
                                    self.explorer.tree_scroll_target = Some(id);
                                }
                                ExplorerNavAction::Toggle(id, open) => {
                                    self.explorer.tree_node_open = Some((id.clone(), open));
                                    self.explorer.tree_pending_focus = Some(id);
                                }
                                ExplorerNavAction::Select(id) => {
                                    actions.select_elem = Some(id);
                                }
                                ExplorerNavAction::ExitFocus => {
                                    self.explorer.tree_focus_root = None;
                                }
                            }
                        }
                    }
                }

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
    use super::{
        explorer_navigation_action, nearest_package_id_from, ExplorerNavAction, ExplorerNavKey,
        ExplorerVisibleRow,
    };
    use syssur_model::ElementId;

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

    fn row(id: &str, depth: usize, can_expand: bool, expanded: bool) -> ExplorerVisibleRow {
        ExplorerVisibleRow {
            id: ElementId::new(id),
            depth,
            can_expand,
            expanded,
            has_focus: false,
        }
    }

    #[test]
    fn explorer_focus_uses_the_nearest_containing_package() {
        let root = ElementId::new("Vehicle");
        let nested = ElementId::new("Vehicle::Powertrain");
        let target = ElementId::new("Vehicle::Powertrain::Engine");
        let packages = [&root, &nested];

        assert_eq!(
            nearest_package_id_from(packages, &target),
            Some(&nested),
            "the deepest package ancestor should own focus mode"
        );
        assert_eq!(
            nearest_package_id_from([&root, &nested], &ElementId::new("Other::Part")),
            None
        );
    }

    #[test]
    fn explorer_keyboard_navigation_follows_visible_tree_rows() {
        let rows = [
            row("Root", 0, true, true),
            row("Root::Parent", 1, true, true),
            row("Root::Parent::Leaf", 2, false, false),
            row("Root::Sibling", 1, false, false),
        ];
        let parent = ElementId::new("Root::Parent");

        assert!(matches!(
            explorer_navigation_action(&rows, Some(&parent), ExplorerNavKey::Down),
            Some(ExplorerNavAction::Focus(id)) if id == ElementId::new("Root::Parent::Leaf")
        ));
        assert!(matches!(
            explorer_navigation_action(&rows, Some(&parent), ExplorerNavKey::Left),
            Some(ExplorerNavAction::Toggle(id, false)) if id == parent
        ));
        assert!(matches!(
            explorer_navigation_action(&rows, Some(&parent), ExplorerNavKey::End),
            Some(ExplorerNavAction::Focus(id)) if id == ElementId::new("Root::Sibling")
        ));
        assert!(matches!(
            explorer_navigation_action(&rows, Some(&parent), ExplorerNavKey::Enter),
            Some(ExplorerNavAction::Select(id)) if id == parent
        ));
    }

    #[test]
    fn explorer_keyboard_left_and_right_move_through_tree_hierarchy() {
        let rows = [
            row("Root", 0, true, true),
            row("Root::Collapsed", 1, true, false),
            row("Root::Visible", 1, false, false),
        ];
        let collapsed = ElementId::new("Root::Collapsed");
        let visible = ElementId::new("Root::Visible");

        assert!(matches!(
            explorer_navigation_action(&rows, Some(&collapsed), ExplorerNavKey::Right),
            Some(ExplorerNavAction::Toggle(id, true)) if id == collapsed
        ));
        assert!(matches!(
            explorer_navigation_action(&rows, Some(&visible), ExplorerNavKey::Left),
            Some(ExplorerNavAction::Focus(id)) if id == ElementId::new("Root")
        ));
    }
}
