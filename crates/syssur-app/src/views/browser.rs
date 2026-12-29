//! Standard `BrowserView` (`<bv>` — Chapter 9 §9.2.20):
//! Presents the hierarchical membership structure of exposed model elements
//! as an interactive collapsible tree with search, stereotypes, and metadata badges.

use super::{
    annotations_for_element, badges_for_element, filter_allows_element, generic_element_metaclass,
    view_filter_for_scope, ViewScope,
};
use crate::i18n::{tr, Locale, TextKey};
use egui::{Color32, RichText, ScrollArea, TextEdit, Ui};
use std::collections::{BTreeMap, BTreeSet};
use syssur_model::{DefinitionGraph, ElementId, PackageNode, ViewFilter};

#[derive(Clone, Debug, Default)]
pub(crate) struct BrowserViewState {
    pub(crate) search: String,
    pub(crate) expand_override: Option<bool>,
}

fn matches_scope_or_filter(
    graph: &DefinitionGraph,
    scope: &ViewScope,
    filter: Option<&ViewFilter>,
    id: &ElementId,
    metaclass: &str,
) -> bool {
    match scope {
        ViewScope::SysmlView(_) | ViewScope::Workspace => filter.is_none_or(|f| {
            f.matches_element(id) && filter_allows_element(graph, f, id, metaclass)
        }),
        ViewScope::AdHocRoot(root_id) => {
            if id == root_id {
                return true;
            }
            let prefix = format!("{}::", root_id.as_str());
            if id.as_str().starts_with(&prefix) {
                return true;
            }
            if let Some(pkg) = graph.packages.get(root_id) {
                if pkg.filtered_members.contains(id) {
                    return true;
                }
            }
            if let Some(pd) = graph.resolve_part_def(root_id) {
                if id == &pd.id || id.as_str().starts_with(&format!("{}::", pd.id.as_str())) {
                    return true;
                }
            }
            false
        }
    }
}

/// Iterates over the elements nested at any depth below `parent`.
///
/// Qualified names sort descendants next to each other, so this visits only them.
fn descendants<'a, T>(
    elements: &'a BTreeMap<ElementId, T>,
    parent: &ElementId,
) -> impl Iterator<Item = (&'a ElementId, &'a T)> {
    let prefix = format!("{}::", parent.as_str());
    elements
        .range(ElementId::new(prefix.as_str())..)
        .take_while(move |(id, _)| id.as_str().starts_with(&prefix))
}

/// Iterates over the elements directly contained in `parent`.
fn direct_members<'a, T>(
    elements: &'a BTreeMap<ElementId, T>,
    parent: &ElementId,
) -> impl Iterator<Item = &'a T> {
    let prefix_len = parent.as_str().len() + 2;
    descendants(elements, parent)
        .filter(move |(id, _)| !id.as_str()[prefix_len..].contains("::"))
        .map(|(_, element)| element)
}

fn is_root_package(graph: &DefinitionGraph, id: &ElementId) -> bool {
    !id.as_str().match_indices("::").any(|(end, _)| {
        graph
            .packages
            .contains_key(&ElementId::new(&id.as_str()[..end]))
    })
}

fn matches_query(query_lower: &str, name: &str, extra: &str) -> bool {
    if query_lower.is_empty() {
        return true;
    }
    name.to_ascii_lowercase().contains(query_lower)
        || extra.to_ascii_lowercase().contains(query_lower)
}

fn render_leaf_row(
    ui: &mut Ui,
    graph: &DefinitionGraph,
    id: &ElementId,
    kind_tag: &str,
    label: &str,
    type_hint: Option<&str>,
    selected_element: &mut Option<ElementId>,
) {
    let badges = badges_for_element(graph, id);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(kind_tag)
                .small()
                .monospace()
                .color(Color32::from_rgb(135, 185, 225)),
        );
        if ui.selectable_label(false, label).clicked() {
            *selected_element = Some(id.clone());
        }
        if let Some(ty) = type_hint {
            ui.label(
                RichText::new(format!(": {ty}"))
                    .small()
                    .color(Color32::from_gray(165)),
            );
        }
        for (b_lbl, [r, g, b]) in badges.iter().take(2) {
            ui.label(
                RichText::new(format!("[{b_lbl}]"))
                    .small()
                    .color(Color32::from_rgb(*r, *g, *b)),
            );
        }
    });
}

struct BrowserTreeCtx<'a> {
    graph: &'a DefinitionGraph,
    scope: &'a ViewScope,
    filter: Option<&'a ViewFilter>,
    query_lower: &'a str,
    expand_override: Option<bool>,
}

fn render_package_subtree(
    ui: &mut Ui,
    tree_ctx: &BrowserTreeCtx<'_>,
    pkg: &PackageNode,
    selected_element: &mut Option<ElementId>,
    visited_pkgs: &mut BTreeSet<ElementId>,
) {
    let BrowserTreeCtx {
        graph,
        scope,
        filter,
        query_lower,
        expand_override,
    } = *tree_ctx;
    if !visited_pkgs.insert(pkg.id.clone()) {
        return;
    }
    let mut child_pkgs: Vec<&PackageNode> = direct_members(&graph.packages, &pkg.id).collect();
    child_pkgs.sort_by(|a, b| a.span.cmp(&b.span).then_with(|| a.name.cmp(&b.name)));

    let part_defs: Vec<_> = direct_members(&graph.part_defs, &pkg.id)
        .filter(|d| matches_scope_or_filter(graph, scope, filter, &d.id, "PartDefinition"))
        .filter(|d| matches_query(query_lower, &d.name, "part def"))
        .collect();
    let parts: Vec<_> = direct_members(&graph.top_level_parts, &pkg.id)
        .filter(|p| matches_scope_or_filter(graph, scope, filter, &p.id, "PartUsage"))
        .filter(|p| matches_query(query_lower, &p.name, "part"))
        .collect();
    let reqs: Vec<_> = direct_members(&graph.requirements, &pkg.id)
        .filter(|r| {
            let mc = if r.is_usage {
                "RequirementUsage"
            } else {
                "RequirementDefinition"
            };
            matches_scope_or_filter(graph, scope, filter, &r.id, mc)
        })
        .filter(|r| matches_query(query_lower, &r.name, "requirement"))
        .collect();
    let actions: Vec<_> = direct_members(&graph.actions, &pkg.id)
        .filter(|a| {
            let mc = if a.is_def {
                "ActionDefinition"
            } else {
                "ActionUsage"
            };
            matches_scope_or_filter(graph, scope, filter, &a.id, mc)
        })
        .filter(|a| matches_query(query_lower, &a.name, "action"))
        .collect();
    let states: Vec<_> = direct_members(&graph.states, &pkg.id)
        .filter(|s| {
            let mc = if s.is_def {
                "StateDefinition"
            } else {
                "StateUsage"
            };
            matches_scope_or_filter(graph, scope, filter, &s.id, mc)
        })
        .filter(|s| matches_query(query_lower, &s.name, "state"))
        .collect();
    let views: Vec<_> = direct_members(&graph.views, &pkg.id)
        .filter(|v| {
            let mc = if v.is_usage {
                "ViewUsage"
            } else {
                "ViewDefinition"
            };
            matches_scope_or_filter(graph, scope, filter, &v.id, mc)
        })
        .filter(|v| matches_query(query_lower, &v.name, "view"))
        .collect();
    let generics: Vec<_> = direct_members(&graph.generic_elements, &pkg.id)
        .filter(|g| {
            matches_scope_or_filter(graph, scope, filter, &g.id, generic_element_metaclass(g))
        })
        .filter(|g| {
            matches_query(
                query_lower,
                &g.name,
                g.type_ref.as_ref().map(|t| t.as_str()).unwrap_or(""),
            )
        })
        .collect();

    let mut header = egui::CollapsingHeader::new(
        RichText::new(format!("{} {}", pkg.stereotype(), pkg.name)).strong(),
    )
    .id_salt(("browser_pkg", &pkg.id.0))
    .default_open(true);
    if let Some(open) = expand_override {
        header = header.open(Some(open));
    }
    let resp = header.show(ui, |ui| {
        for sub in child_pkgs {
            render_package_subtree(ui, tree_ctx, sub, selected_element, visited_pkgs);
        }
        for pd in part_defs {
            let mut sub_h = egui::CollapsingHeader::new(format!("«part def» {}", pd.name))
                .id_salt(("browser_pd", &pd.id.0))
                .default_open(!query_lower.is_empty());
            if let Some(open) = expand_override {
                sub_h = sub_h.open(Some(open));
            }
            let r = sub_h.show(ui, |ui| {
                for attr in &pd.attribute_usages {
                    let lbl = attr.display_label();
                    if matches_query(query_lower, &attr.name, &lbl) {
                        ui.label(
                            RichText::new(format!("attr {lbl}"))
                                .small()
                                .monospace()
                                .color(Color32::from_rgb(180, 210, 240)),
                        );
                    }
                }
                for port in &pd.ports {
                    render_leaf_row(
                        ui,
                        graph,
                        &port.id,
                        "port",
                        &port.name,
                        port.port_def.as_ref().map(|t| t.short_name()),
                        selected_element,
                    );
                }
                for part in &pd.parts {
                    render_leaf_row(
                        ui,
                        graph,
                        &part.id,
                        "part",
                        &part.name,
                        part.type_def.as_ref().map(|t| t.short_name()),
                        selected_element,
                    );
                }
            });
            if r.header_response.clicked() {
                *selected_element = Some(pd.id.clone());
            }
        }
        for pu in parts {
            render_leaf_row(
                ui,
                graph,
                &pu.id,
                "part",
                &pu.name,
                pu.type_def.as_ref().map(|t| t.short_name()),
                selected_element,
            );
        }
        for req in reqs {
            let tag = if req.is_usage { "req" } else { "req def" };
            render_leaf_row(
                ui,
                graph,
                &req.id,
                tag,
                &req.name,
                req.type_def.as_ref().map(|t| t.short_name()),
                selected_element,
            );
        }
        for act in actions {
            let tag = if act.is_def { "action def" } else { "action" };
            render_leaf_row(
                ui,
                graph,
                &act.id,
                tag,
                &act.name,
                act.type_def.as_ref().map(|t| t.short_name()),
                selected_element,
            );
        }
        for st in states {
            let tag = if st.is_def { "state def" } else { "state" };
            render_leaf_row(ui, graph, &st.id, tag, &st.name, None, selected_element);
        }
        for v in views {
            let tag = if v.is_usage { "view" } else { "view def" };
            render_leaf_row(
                ui,
                graph,
                &v.id,
                tag,
                &v.name,
                Some(&format!("{:?}", v.kind)),
                selected_element,
            );
        }
        for g in generics {
            let tag = if let Some(kw) = &g.custom_keyword {
                if g.is_def {
                    format!("#{kw} def")
                } else {
                    format!("#{kw}")
                }
            } else {
                format!("{:?}", g.kind).to_ascii_lowercase()
            };
            render_leaf_row(
                ui,
                graph,
                &g.id,
                &tag,
                &g.name,
                g.type_ref.as_ref().map(|t| t.short_name()),
                selected_element,
            );
        }
        for imp in &pkg.import_entries {
            let vis = if imp.is_private { "private " } else { "" };
            let suffix = if imp.is_recursive {
                "::**"
            } else if imp.is_namespace {
                "::*"
            } else {
                ""
            };
            ui.label(
                RichText::new(format!("{vis}import {}{suffix}", imp.target))
                    .small()
                    .color(Color32::from_rgb(145, 195, 235)),
            );
        }
        let pkg_anns = annotations_for_element(graph, &pkg.id);
        for ann in pkg_anns {
            ui.label(
                RichText::new(format!("@{} metadata", ann.metaclass))
                    .small()
                    .color(Color32::from_rgb(225, 195, 120)),
            );
        }
    });
    if resp.header_response.clicked() {
        *selected_element = Some(pkg.id.clone());
    }
}

pub(crate) fn show_browser_view(
    ui: &mut Ui,
    graph: &DefinitionGraph,
    scope: &ViewScope,
    state: &mut BrowserViewState,
    locale: Locale,
) -> Option<ElementId> {
    let mut selected_element = None;
    let filter = view_filter_for_scope(graph, scope);
    let mut expand_click = None;

    ui.horizontal(|ui| {
        ui.label(RichText::new("BrowserView <bv>").strong());
        ui.separator();
        ui.add(
            TextEdit::singleline(&mut state.search)
                .desired_width(220.0)
                .hint_text(tr(locale, TextKey::ExpFilterHint)),
        );
        if !state.search.is_empty() && ui.small_button("×").clicked() {
            state.search.clear();
        }
        if ui.button(tr(locale, TextKey::ExplorerExpandAll)).clicked() {
            expand_click = Some(true);
        }
        if ui
            .button(tr(locale, TextKey::ExplorerCollapseAll))
            .clicked()
        {
            expand_click = Some(false);
        }
    });
    ui.separator();

    let override_this_frame = expand_click.or(state.expand_override.take());
    let query_lower = state.search.trim().to_ascii_lowercase();

    let mut root_pkgs: Vec<&PackageNode> = graph
        .packages
        .values()
        .filter(|pkg| is_root_package(graph, &pkg.id))
        .collect();
    root_pkgs.sort_by(|a, b| a.span.cmp(&b.span).then_with(|| a.name.cmp(&b.name)));

    ScrollArea::vertical().show(ui, |ui| {
        let mut visited_pkgs = BTreeSet::new();
        let tree_ctx = BrowserTreeCtx {
            graph,
            scope,
            filter: filter.as_ref(),
            query_lower: &query_lower,
            expand_override: override_this_frame,
        };
        for pkg in root_pkgs {
            let matches = |id: &ElementId, metaclass: &str| {
                matches_scope_or_filter(graph, scope, filter.as_ref(), id, metaclass)
            };
            let matches_subtree = matches(&pkg.id, "Package")
                || descendants(&graph.part_defs, &pkg.id)
                    .any(|(id, _)| matches(id, "PartDefinition"))
                || descendants(&graph.top_level_parts, &pkg.id)
                    .any(|(id, _)| matches(id, "PartUsage"))
                || descendants(&graph.packages, &pkg.id).any(|(id, _)| matches(id, "Package"));
            if matches_subtree {
                render_package_subtree(
                    ui,
                    &tree_ctx,
                    pkg,
                    &mut selected_element,
                    &mut visited_pkgs,
                );
            }
        }
    });

    selected_element
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descendant_ranges_match_a_linear_scan() {
        let ids = [
            "A", "A::B", "A::B::C", "A::D", "A-x", "A:", "AB", "AB::C", "Z",
        ];
        let elements: BTreeMap<ElementId, &str> =
            ids.iter().map(|id| (ElementId::new(*id), *id)).collect();
        for parent in ids {
            let prefix = format!("{parent}::");
            let nested: Vec<&str> = elements
                .values()
                .copied()
                .filter(|id| id.starts_with(&prefix))
                .collect();
            let direct: Vec<&str> = nested
                .iter()
                .copied()
                .filter(|id| !id[prefix.len()..].contains("::"))
                .collect();

            let parent = ElementId::new(parent);
            let found: Vec<&str> = descendants(&elements, &parent).map(|(_, id)| *id).collect();
            assert_eq!(found, nested, "{parent}");
            let found: Vec<&str> = direct_members(&elements, &parent).copied().collect();
            assert_eq!(found, direct, "{parent}");
        }
    }
}
