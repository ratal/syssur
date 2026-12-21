//! Single-row clickable Scope Pill and categorized View Selector popover
//! for the diagram tab toolbar (zero extra vertical space, zero redundancy with the Left Rail).

use crate::i18n::{tr, Locale, TextKey};
use crate::ui::icons::{paint_icon, UiIcon};
use crate::ui::theme::ThemePalette;
use crate::views::{TabViewMode, ViewScope};
use egui::{
    vec2, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, ScrollArea, Sense, Stroke,
    StrokeKind, Ui,
};
use syssur_model::{DefinitionGraph, ElementId, ViewKind};

#[derive(Clone, Debug)]
pub(crate) struct ViewSelectorUiState {
    pub(crate) structural_open: bool,
    pub(crate) behavioural_open: bool,
    pub(crate) insight_open: bool,
}

impl Default for ViewSelectorUiState {
    fn default() -> Self {
        Self {
            structural_open: true,
            behavioural_open: true,
            insight_open: true,
        }
    }
}

struct ViewOption {
    mode: TabViewMode,
    icon: UiIcon,
    title_key: TextKey,
    desc_key: TextKey,
}

const STRUCTURAL_OPTIONS: &[ViewOption] = &[
    ViewOption {
        mode: TabViewMode::General,
        icon: UiIcon::ViewGeneral,
        title_key: TextKey::General,
        desc_key: TextKey::ViewDescGeneral,
    },
    ViewOption {
        mode: TabViewMode::Interconnection,
        icon: UiIcon::ViewInterconnection,
        title_key: TextKey::Interconnection,
        desc_key: TextKey::ViewDescInterconnection,
    },
    ViewOption {
        mode: TabViewMode::Geometry,
        icon: UiIcon::ViewGeometry,
        title_key: TextKey::Geometry,
        desc_key: TextKey::ViewDescGeometry,
    },
];

const BEHAVIOURAL_OPTIONS: &[ViewOption] = &[
    ViewOption {
        mode: TabViewMode::ActionFlow,
        icon: UiIcon::ViewActionFlow,
        title_key: TextKey::ActionFlow,
        desc_key: TextKey::ViewDescActionFlow,
    },
    ViewOption {
        mode: TabViewMode::StateTransition,
        icon: UiIcon::ViewState,
        title_key: TextKey::StateTransition,
        desc_key: TextKey::ViewDescStateTransition,
    },
    ViewOption {
        mode: TabViewMode::Sequence,
        icon: UiIcon::ViewSequence,
        title_key: TextKey::Sequence,
        desc_key: TextKey::ViewDescSequence,
    },
    ViewOption {
        mode: TabViewMode::UseCase,
        icon: UiIcon::ViewUseCase,
        title_key: TextKey::UseCase,
        desc_key: TextKey::ViewDescUseCase,
    },
];

const INSIGHT_OPTIONS: &[ViewOption] = &[
    ViewOption {
        mode: TabViewMode::Grid,
        icon: UiIcon::ViewGrid,
        title_key: TextKey::Grid,
        desc_key: TextKey::ViewDescGrid,
    },
    ViewOption {
        mode: TabViewMode::Heatmap,
        icon: UiIcon::ViewHeatmap,
        title_key: TextKey::Heatmap,
        desc_key: TextKey::ViewDescHeatmap,
    },
    ViewOption {
        mode: TabViewMode::Flow,
        icon: UiIcon::ViewFlow,
        title_key: TextKey::Flow,
        desc_key: TextKey::ViewDescFlow,
    },
    ViewOption {
        mode: TabViewMode::Analytics,
        icon: UiIcon::ViewAnalytics,
        title_key: TextKey::Analytics,
        desc_key: TextKey::ViewDescAnalytics,
    },
];

pub(crate) fn view_mode_meta(mode: TabViewMode) -> (UiIcon, TextKey) {
    for opt in STRUCTURAL_OPTIONS
        .iter()
        .chain(BEHAVIOURAL_OPTIONS.iter())
        .chain(INSIGHT_OPTIONS.iter())
    {
        if opt.mode == mode {
            return (opt.icon, opt.title_key);
        }
    }
    (UiIcon::Explorer, TextKey::Browser)
}

/// Builds the clickable containment chain for the active scope:
/// `(display_label, kind_tag, target_scope)`.
pub(crate) fn scope_ancestor_chain(
    graph: &DefinitionGraph,
    scope: &ViewScope,
) -> Vec<(String, String, ViewScope)> {
    let mut chain = vec![(
        "Workspace".to_string(),
        "all".to_string(),
        ViewScope::Workspace,
    )];
    let target_id = match scope {
        ViewScope::Workspace => return chain,
        ViewScope::AdHocRoot(id) | ViewScope::SysmlView(id) => id,
    };
    let parts: Vec<&str> = target_id.as_str().split("::").collect();
    let mut acc = String::new();
    for (idx, part) in parts.iter().enumerate() {
        if idx > 0 {
            acc.push_str("::");
        }
        acc.push_str(part);
        let eid = ElementId::new(&acc);
        let is_last = idx + 1 == parts.len();
        let (tag, node_scope) = if is_last && matches!(scope, ViewScope::SysmlView(_)) {
            ("view".to_string(), ViewScope::SysmlView(eid))
        } else if graph.packages.contains_key(&eid) {
            ("pkg".to_string(), ViewScope::AdHocRoot(eid))
        } else if graph.views.contains_key(&eid) {
            ("view".to_string(), ViewScope::SysmlView(eid))
        } else if graph.part_defs.contains_key(&eid) {
            ("part def".to_string(), ViewScope::AdHocRoot(eid))
        } else if graph.actions.contains_key(&eid) {
            ("action".to_string(), ViewScope::AdHocRoot(eid))
        } else if graph.states.contains_key(&eid) {
            ("state".to_string(), ViewScope::AdHocRoot(eid))
        } else if graph.sequences.contains_key(&eid) {
            ("seq".to_string(), ViewScope::AdHocRoot(eid))
        } else {
            ("elem".to_string(), ViewScope::AdHocRoot(eid))
        };
        chain.push(((*part).to_string(), tag, node_scope));
    }
    chain
}

fn kind_short_label(kind: ViewKind) -> &'static str {
    match kind {
        ViewKind::General => "General",
        ViewKind::Interconnection => "Interconn.",
        ViewKind::ActionFlow => "Action",
        ViewKind::StateTransition => "State",
        ViewKind::Sequence => "Sequence",
        ViewKind::Geometry => "Geometry",
        ViewKind::Grid => "Grid",
        ViewKind::Browser => "Browser",
    }
}

fn pill_button(
    ui: &mut Ui,
    id: egui::Id,
    icon: UiIcon,
    label: &str,
    is_open: bool,
    accent_style: bool,
    palette: &ThemePalette,
) -> egui::Response {
    let font = FontId::proportional(12.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), palette.text_primary);
    let w = (galley.size().x + 48.0).clamp(96.0, 220.0);
    let h = 24.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let _ = id;

    if ui.is_rect_visible(rect) {
        let fill = if accent_style || is_open {
            palette.accent_soft
        } else if resp.hovered() {
            palette.elevated_bg
        } else {
            palette.input_bg
        };
        let border = if accent_style || is_open {
            palette.accent
        } else if resp.hovered() {
            palette.text_muted.gamma_multiply(0.6)
        } else {
            palette.border_hairline
        };
        ui.painter().rect(
            rect,
            CornerRadius::same(5),
            fill,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        let icon_color = if accent_style || is_open {
            palette.accent
        } else {
            palette.text_muted
        };
        let icon_rect = Rect::from_min_size(
            Pos2::new(rect.left() + 6.0, rect.center().y - 7.0),
            vec2(14.0, 14.0),
        );
        paint_icon(ui.painter(), icon_rect, icon, icon_color);
        let text_max = (w - 46.0).max(36.0);
        let text_rect = Rect::from_min_max(
            Pos2::new(icon_rect.right() + 5.0, rect.top()),
            Pos2::new(icon_rect.right() + 5.0 + text_max, rect.bottom()),
        );
        ui.painter().with_clip_rect(text_rect).text(
            Pos2::new(text_rect.left(), rect.center().y),
            Align2::LEFT_CENTER,
            label,
            font,
            palette.text_primary,
        );
        let chev = if is_open { "▴" } else { "▾" };
        ui.painter().text(
            Pos2::new(rect.right() - 10.0, rect.center().y),
            Align2::CENTER_CENTER,
            chev,
            FontId::proportional(11.0),
            palette.text_muted,
        );
    }
    resp
}

/// Renders the compact clickable Scope Pill opening ancestor path + declared SysML `view`s.
pub(crate) fn show_scope_pill(
    ui: &mut Ui,
    tab_id: usize,
    graph: &DefinitionGraph,
    current_scope: &ViewScope,
    locale: Locale,
    palette: &ThemePalette,
) -> Option<(ViewScope, Option<TabViewMode>, String)> {
    let scope_label = match current_scope {
        ViewScope::SysmlView(id) | ViewScope::AdHocRoot(id) => id.short_name().to_string(),
        ViewScope::Workspace => "Workspace".to_string(),
    };
    let popup_id = ui.scope_id().with(("scope_pill_popup", tab_id));
    let is_open = egui::Popup::is_id_open(ui.ctx(), popup_id);
    let btn = pill_button(
        ui,
        popup_id,
        UiIcon::ScopePin,
        &scope_label,
        is_open,
        false,
        palette,
    );
    let mut picked = None;

    egui::Popup::from_toggle_button_response(&btn)
        .id(popup_id)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .width(285.0)
        .show(|ui| {
            ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                ui.label(
                    RichText::new(tr(locale, TextKey::ScopePathHeader))
                        .small()
                        .strong()
                        .color(palette.text_muted),
                );
                ui.add_space(2.0);
                let chain = scope_ancestor_chain(graph, current_scope);
                for (depth, (label, tag, scope_target)) in chain.into_iter().enumerate() {
                    let is_active = &scope_target == current_scope;
                    let disp = if depth == 0 {
                        tr(locale, TextKey::ScopeWorkspaceAll).to_string()
                    } else {
                        let indent = "  ".repeat(depth.saturating_sub(1));
                        format!("{indent}› {label}")
                    };
                    let (rect, resp) = ui.allocate_exact_size(
                        vec2(ui.available_width().max(220.0), 22.0),
                        Sense::click(),
                    );
                    if ui.is_rect_visible(rect) {
                        if is_active {
                            ui.painter().rect_filled(rect, 4.0, palette.accent_soft);
                        } else if resp.hovered() {
                            ui.painter().rect_filled(rect, 4.0, palette.elevated_bg);
                        }
                        if is_active {
                            ui.painter().circle_filled(
                                Pos2::new(rect.left() + 8.0, rect.center().y),
                                3.0,
                                palette.accent,
                            );
                        }
                        ui.painter().text(
                            Pos2::new(rect.left() + 18.0, rect.center().y),
                            Align2::LEFT_CENTER,
                            &disp,
                            FontId::proportional(12.0),
                            if is_active {
                                palette.accent
                            } else {
                                palette.text_primary
                            },
                        );
                        ui.painter().text(
                            Pos2::new(rect.right() - 8.0, rect.center().y),
                            Align2::RIGHT_CENTER,
                            tag,
                            FontId::proportional(10.5),
                            palette.text_muted,
                        );
                    }
                    if resp.clicked() {
                        picked = Some((scope_target, None, label));
                        ui.close();
                    }
                }

                let mut views: Vec<_> = graph.views.values().filter(|v| v.is_usage).collect();
                views.sort_by(|a, b| a.id.cmp(&b.id));
                if !views.is_empty() {
                    ui.add_space(4.0);
                    ui.separator();
                    ui.label(
                        RichText::new(format!(
                            "{} ({})",
                            tr(locale, TextKey::ScopeDeclaredViews),
                            views.len()
                        ))
                        .small()
                        .strong()
                        .color(palette.text_muted),
                    );
                    ui.add_space(2.0);
                    for v in views {
                        let target_scope = ViewScope::SysmlView(v.id.clone());
                        let is_active = &target_scope == current_scope;
                        let pkg =
                            v.id.as_str()
                                .rsplit_once("::")
                                .map(|(p, _)| p.rsplit("::").next().unwrap_or(p))
                                .unwrap_or("");
                        let (rect, resp) = ui.allocate_exact_size(
                            vec2(ui.available_width().max(220.0), 23.0),
                            Sense::click(),
                        );
                        if ui.is_rect_visible(rect) {
                            if is_active {
                                ui.painter().rect_filled(rect, 4.0, palette.accent_soft);
                            } else if resp.hovered() {
                                ui.painter().rect_filled(rect, 4.0, palette.elevated_bg);
                            }
                            let label = if pkg.is_empty() {
                                v.name.clone()
                            } else {
                                format!("{} · {pkg}", v.name)
                            };
                            ui.painter().text(
                                Pos2::new(rect.left() + 10.0, rect.center().y),
                                Align2::LEFT_CENTER,
                                label,
                                FontId::proportional(11.5),
                                if is_active {
                                    palette.accent
                                } else {
                                    palette.text_primary
                                },
                            );
                            ui.painter().text(
                                Pos2::new(rect.right() - 8.0, rect.center().y),
                                Align2::RIGHT_CENTER,
                                kind_short_label(v.kind),
                                FontId::proportional(10.5),
                                palette.text_muted,
                            );
                        }
                        if resp.clicked() {
                            picked = Some((
                                target_scope,
                                Some(TabViewMode::from_view_kind(v.kind)),
                                v.name.clone(),
                            ));
                            ui.close();
                        }
                    }
                }
            });
        });

    picked
}

struct CategorySection<'a> {
    header_key: TextKey,
    cat_icon: UiIcon,
    accent: Color32,
    options: &'a [ViewOption],
}

fn render_category_section(
    ui: &mut Ui,
    section: &CategorySection<'_>,
    is_open: &mut bool,
    current_mode: TabViewMode,
    locale: Locale,
    palette: &ThemePalette,
) -> Option<TabViewMode> {
    let header_key = section.header_key;
    let cat_icon = section.cat_icon;
    let accent = section.accent;
    let options = section.options;
    let mut picked = None;
    let w = ui.available_width().max(280.0);
    let (hrect, hresp) = ui.allocate_exact_size(vec2(w, 22.0), Sense::click());
    if ui.is_rect_visible(hrect) {
        if hresp.hovered() {
            ui.painter().rect_filled(hrect, 4.0, palette.elevated_bg);
        }
        let arrow = if *is_open { "▾" } else { "▸" };
        ui.painter().text(
            Pos2::new(hrect.left() + 8.0, hrect.center().y),
            Align2::LEFT_CENTER,
            arrow,
            FontId::proportional(10.5),
            palette.text_muted,
        );
        let ir = Rect::from_min_size(
            Pos2::new(hrect.left() + 20.0, hrect.center().y - 6.0),
            vec2(12.0, 12.0),
        );
        paint_icon(ui.painter(), ir, cat_icon, accent);
        ui.painter().text(
            Pos2::new(ir.right() + 6.0, hrect.center().y),
            Align2::LEFT_CENTER,
            tr(locale, header_key).to_ascii_uppercase(),
            FontId::proportional(10.5),
            palette.text_muted,
        );
        ui.painter().text(
            Pos2::new(hrect.right() - 10.0, hrect.center().y),
            Align2::RIGHT_CENTER,
            options.len().to_string(),
            FontId::proportional(10.5),
            palette.text_muted,
        );
    }
    if hresp.clicked() {
        *is_open = !*is_open;
    }

    if *is_open {
        for opt in options {
            let active = opt.mode == current_mode;
            let (rect, resp) = ui.allocate_exact_size(vec2(w, 38.0), Sense::click());
            if ui.is_rect_visible(rect) {
                if active {
                    ui.painter().rect_filled(rect, 5.0, palette.accent_soft);
                } else if resp.hovered() {
                    ui.painter().rect_filled(rect, 5.0, palette.elevated_bg);
                }
                let ir = Rect::from_min_size(
                    Pos2::new(rect.left() + 14.0, rect.center().y - 8.0),
                    vec2(16.0, 16.0),
                );
                paint_icon(
                    ui.painter(),
                    ir,
                    opt.icon,
                    if active {
                        palette.accent
                    } else {
                        palette.text_muted
                    },
                );
                ui.painter().text(
                    Pos2::new(ir.right() + 9.0, rect.top() + 12.0),
                    Align2::LEFT_CENTER,
                    tr(locale, opt.title_key),
                    FontId::proportional(12.5),
                    if active {
                        palette.accent
                    } else {
                        palette.text_primary
                    },
                );
                ui.painter().text(
                    Pos2::new(ir.right() + 9.0, rect.top() + 27.0),
                    Align2::LEFT_CENTER,
                    tr(locale, opt.desc_key),
                    FontId::proportional(10.5),
                    palette.text_muted,
                );
                if active {
                    ui.painter().circle_filled(
                        Pos2::new(rect.right() - 12.0, rect.center().y),
                        3.2,
                        palette.accent,
                    );
                }
            }
            if resp.clicked() {
                picked = Some(opt.mode);
                ui.close();
            }
        }
    }
    picked
}

/// Renders the categorized View Selector popover trigger (`[ icon View ▾ ]`).
pub(crate) fn show_view_selector_popover(
    ui: &mut Ui,
    tab_id: usize,
    current_mode: TabViewMode,
    selector_state: &mut ViewSelectorUiState,
    locale: Locale,
    palette: &ThemePalette,
) -> Option<TabViewMode> {
    let (active_icon, active_key) = view_mode_meta(current_mode);
    let popup_id = ui.scope_id().with(("view_selector_popup", tab_id));
    let is_open = egui::Popup::is_id_open(ui.ctx(), popup_id);
    let btn = pill_button(
        ui,
        popup_id,
        active_icon,
        tr(locale, active_key),
        is_open,
        true,
        palette,
    );
    let mut picked = None;

    egui::Popup::from_toggle_button_response(&btn)
        .id(popup_id)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .width(318.0)
        .show(|ui| {
            ScrollArea::vertical().max_height(480.0).show(ui, |ui| {
                if let Some(m) = render_category_section(
                    ui,
                    &CategorySection {
                        header_key: TextKey::ViewCatStructural,
                        cat_icon: UiIcon::ViewGeneral,
                        accent: palette.accent,
                        options: STRUCTURAL_OPTIONS,
                    },
                    &mut selector_state.structural_open,
                    current_mode,
                    locale,
                    palette,
                ) {
                    picked = Some(m);
                }
                ui.separator();
                if let Some(m) = render_category_section(
                    ui,
                    &CategorySection {
                        header_key: TextKey::ViewCatBehavioural,
                        cat_icon: UiIcon::ViewActionFlow,
                        accent: palette.success,
                        options: BEHAVIOURAL_OPTIONS,
                    },
                    &mut selector_state.behavioural_open,
                    current_mode,
                    locale,
                    palette,
                ) {
                    picked = Some(m);
                }
                ui.separator();
                if let Some(m) = render_category_section(
                    ui,
                    &CategorySection {
                        header_key: TextKey::ViewCatInsight,
                        cat_icon: UiIcon::ViewAnalytics,
                        accent: palette.warning,
                        options: INSIGHT_OPTIONS,
                    },
                    &mut selector_state.insight_open,
                    current_mode,
                    locale,
                    palette,
                ) {
                    picked = Some(m);
                }
            });
        });

    picked
}

#[cfg(test)]
mod tests {
    use super::*;
    use syssur_model::{PackageNode, Span, ViewDef};

    #[test]
    fn builds_scope_ancestor_chain_and_view_mode_round_trips() {
        let mut graph = DefinitionGraph::default();
        let pkg = ElementId::new("Pkg");
        graph.packages.insert(
            pkg.clone(),
            PackageNode {
                id: pkg.clone(),
                name: "Pkg".into(),
                imports: vec![],
                import_entries: vec![],
                is_library: false,
                is_standard: false,
                filter_exprs: vec![],
                filtered_members: vec![],
                span: Span::default(),
            },
        );
        let vid = ElementId::new("Pkg::overview");
        graph.views.insert(
            vid.clone(),
            ViewDef {
                id: vid.clone(),
                name: "overview".into(),
                kind: ViewKind::Interconnection,
                base_views: vec![],
                is_usage: true,
                doc: None,
                viewpoints: vec![],
                expose_patterns: vec![],
                element_filters: vec![],
                filter_expressions_raw: vec![],
                filter_exprs: vec![],
                rendering: None,
                layout_data: None,
                child_views: vec![],
                include_relationships: vec![],
                span: Span::default(),
            },
        );

        let chain = scope_ancestor_chain(&graph, &ViewScope::SysmlView(vid.clone()));
        assert_eq!(chain.len(), 3);
        assert_eq!(chain[0].2, ViewScope::Workspace);
        assert_eq!(chain[1].2, ViewScope::AdHocRoot(pkg));
        assert_eq!(chain[2].2, ViewScope::SysmlView(vid));
        assert_eq!(chain[2].1, "view");

        assert!(TabViewMode::UseCase.is_diagram_canvas());
        assert!(!TabViewMode::Heatmap.is_diagram_canvas());
        assert!(!TabViewMode::Flow.is_diagram_canvas());
        assert!(!TabViewMode::Analytics.is_diagram_canvas());
        assert_eq!(
            TabViewMode::from_view_kind(ViewKind::Interconnection).to_view_kind(),
            ViewKind::Interconnection
        );
    }
}
