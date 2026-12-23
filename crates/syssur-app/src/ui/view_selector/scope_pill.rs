use super::scope::{scope_direct_children_raw, scope_key, MAX_SCOPE_DRILL_DEPTH};
use super::widgets::{dynamic_popup_max_height, kind_short_label, pill_button};
use super::{scope_ancestor_chain, scope_direct_children, ViewSelectorUiState};
use crate::i18n::{tr, tr_args, FluentValue, Locale, TextKey};
use crate::ui::icons::UiIcon;
use crate::ui::theme::ThemePalette;
use crate::views::{TabViewMode, ViewScope};
use egui::{vec2, Align2, CursorIcon, FontId, Pos2, Rect, RichText, ScrollArea, Sense, Ui};
use std::collections::BTreeSet;
use syssur_model::DefinitionGraph;

struct ScopeRowParams<'a> {
    depth: usize,
    label: &'a str,
    tag: &'a str,
    is_active: bool,
    in_chain: bool,
    has_children: bool,
    is_expanded: bool,
    child_count: usize,
}

enum ScopeRowOutcome {
    None,
    ToggleExpand,
    Select,
}

fn render_scope_row(
    ui: &mut Ui,
    params: &ScopeRowParams<'_>,
    locale: Locale,
    palette: &ThemePalette,
) -> ScopeRowOutcome {
    let row_w = ui.available_width().max(240.0);
    let row_h = 22.0;
    let indent_px = (params.depth as f32 * 12.0).min(72.0);
    let (row_rect, _) = ui.allocate_exact_size(vec2(row_w, row_h), Sense::hover());

    let chev_w = 18.0;
    let chev_rect = Rect::from_min_size(
        Pos2::new(row_rect.left() + indent_px, row_rect.top() + 1.0),
        vec2(chev_w, row_h - 2.0),
    );
    let body_rect = Rect::from_min_max(Pos2::new(chev_rect.right(), row_rect.top()), row_rect.max);

    let mut outcome = ScopeRowOutcome::None;
    let body_resp = ui.interact(
        body_rect,
        ui.scope_id()
            .with(("scope_row_body", params.depth, params.label, params.tag)),
        Sense::click(),
    );
    let chev_resp = if params.has_children {
        let r = ui.interact(
            chev_rect,
            ui.scope_id()
                .with(("scope_row_chev", params.depth, params.label, params.tag)),
            Sense::click(),
        );
        if r.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let tip = tr_args(
            locale,
            "scope-drill-down-tip",
            &[
                ("name", FluentValue::from(params.label)),
                ("count", FluentValue::from(params.child_count)),
            ],
        );
        Some(r.on_hover_text(tip))
    } else {
        None
    };

    if body_resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    if ui.is_rect_visible(row_rect) {
        if params.is_active {
            ui.painter().rect_filled(row_rect, 4.0, palette.accent_soft);
        } else if body_resp.hovered() {
            ui.painter().rect_filled(row_rect, 4.0, palette.elevated_bg);
        }

        if let Some(ref cr) = chev_resp {
            if cr.hovered() {
                ui.painter()
                    .rect_filled(chev_rect, 3.0, palette.accent_soft);
            }
            let chev_glyph = if params.is_expanded { "▾" } else { ">" };
            let chev_color = if params.is_expanded || cr.hovered() {
                palette.accent
            } else {
                palette.text_muted
            };
            ui.painter().text(
                chev_rect.center(),
                Align2::CENTER_CENTER,
                chev_glyph,
                FontId::proportional(11.5),
                chev_color,
            );
        }

        if params.is_active {
            ui.painter().circle_filled(
                Pos2::new(body_rect.left() + 6.0, body_rect.center().y),
                3.0,
                palette.accent,
            );
        }

        let tag_galley = ui.painter().layout_no_wrap(
            params.tag.to_string(),
            FontId::proportional(10.5),
            palette.text_muted,
        );
        let text_left = body_rect.left() + if params.is_active { 14.0 } else { 4.0 };
        let text_right = (body_rect.right() - tag_galley.size().x - 14.0).max(text_left + 20.0);
        let text_clip = Rect::from_min_max(
            Pos2::new(text_left, body_rect.top()),
            Pos2::new(text_right, body_rect.bottom()),
        );
        let text_color = if params.is_active || params.in_chain {
            palette.accent
        } else {
            palette.text_primary
        };
        ui.painter().with_clip_rect(text_clip).text(
            Pos2::new(text_left, body_rect.center().y),
            Align2::LEFT_CENTER,
            params.label,
            FontId::proportional(12.0),
            text_color,
        );
        ui.painter().galley(
            Pos2::new(
                body_rect.right() - tag_galley.size().x - 8.0,
                body_rect.center().y - tag_galley.size().y * 0.5,
            ),
            tag_galley,
            palette.text_muted,
        );
    }

    if chev_resp.is_some_and(|r| r.clicked()) {
        outcome = ScopeRowOutcome::ToggleExpand;
    } else if body_resp.clicked() {
        outcome = ScopeRowOutcome::Select;
    }
    outcome
}

struct ScopeTreeCtx<'a> {
    graph: &'a DefinitionGraph,
    current_scope: &'a ViewScope,
    chain_keys: &'a BTreeSet<String>,
    locale: Locale,
    palette: &'a ThemePalette,
}

fn render_scope_children_tree(
    ui: &mut Ui,
    ctx: &ScopeTreeCtx<'_>,
    parent_scope: &ViewScope,
    depth: usize,
    expanded: &mut BTreeSet<String>,
) -> Option<(ViewScope, Option<TabViewMode>, String)> {
    if depth > MAX_SCOPE_DRILL_DEPTH {
        return None;
    }
    let children = scope_direct_children(ctx.graph, parent_scope);
    let mut picked = None;
    for child in children {
        let key = scope_key(&child.scope);
        let is_expanded = expanded.contains(&key);
        let child_count = if child.has_children {
            scope_direct_children_raw(ctx.graph, &child.scope).len()
        } else {
            0
        };
        ui.push_id(&key, |ui| {
            let outcome = render_scope_row(
                ui,
                &ScopeRowParams {
                    depth,
                    label: &child.label,
                    tag: &child.tag,
                    is_active: &child.scope == ctx.current_scope,
                    in_chain: ctx.chain_keys.contains(&key),
                    has_children: child.has_children,
                    is_expanded,
                    child_count,
                },
                ctx.locale,
                ctx.palette,
            );
            match outcome {
                ScopeRowOutcome::ToggleExpand => {
                    if !expanded.remove(&key) {
                        expanded.insert(key.clone());
                    }
                    ui.ctx().request_repaint();
                }
                ScopeRowOutcome::Select => {
                    picked = Some((
                        child.scope.clone(),
                        child.preferred_mode,
                        child.label.clone(),
                    ));
                }
                ScopeRowOutcome::None => {}
            }
            if expanded.contains(&key) && picked.is_none() {
                if let Some(sub) =
                    render_scope_children_tree(ui, ctx, &child.scope, depth + 1, expanded)
                {
                    picked = Some(sub);
                }
            }
        });
        if picked.is_some() {
            break;
        }
    }
    picked
}

/// Renders the compact clickable Scope Pill opening ancestor path with `>` drill-down
/// + declared SysML `view`s.
pub(crate) fn show_scope_pill(
    ui: &mut Ui,
    tab_id: usize,
    graph: &DefinitionGraph,
    current_scope: &ViewScope,
    selector_state: &mut ViewSelectorUiState,
    locale: Locale,
    palette: &ThemePalette,
) -> Option<(ViewScope, Option<TabViewMode>, String)> {
    let scope_label = match current_scope {
        ViewScope::SysmlView(id) | ViewScope::AdHocRoot(id) => id.short_name().to_string(),
        ViewScope::Workspace => "Workspace".to_string(),
    };
    let popup_id = ui.scope_id().with(("scope_pill_popup", tab_id));
    let is_open = egui::Popup::is_id_open(ui.ctx(), popup_id);
    let was_open = selector_state
        .scope_popup_open
        .insert(tab_id, is_open)
        .unwrap_or(false);
    if is_open && !was_open {
        selector_state.scope_expanded.clear();
    }

    let btn = pill_button(
        ui,
        popup_id,
        UiIcon::ScopePin,
        &scope_label,
        is_open,
        false,
        palette,
    );
    let max_popup_h = dynamic_popup_max_height(ui.ctx(), btn.rect);
    let mut picked = None;

    egui::Popup::from_toggle_button_response(&btn)
        .id(popup_id)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .width(310.0)
        .show(|ui| {
            ScrollArea::vertical()
                .min_scrolled_height(max_popup_h)
                .max_height(max_popup_h)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(tr(locale, TextKey::ScopePathHeader))
                            .small()
                            .strong()
                            .color(palette.text_muted),
                    );
                    ui.add_space(2.0);
                    let chain = scope_ancestor_chain(graph, current_scope);
                    let chain_keys: BTreeSet<String> =
                        chain.iter().map(|(_, _, sc)| scope_key(sc)).collect();
                    let tree_ctx = ScopeTreeCtx {
                        graph,
                        current_scope,
                        chain_keys: &chain_keys,
                        locale,
                        palette,
                    };
                    for (depth, (label, tag, scope_target)) in chain.into_iter().enumerate() {
                        let is_active = &scope_target == current_scope;
                        let key = scope_key(&scope_target);
                        let child_count = scope_direct_children_raw(graph, &scope_target).len();
                        let has_children = child_count > 0;
                        let is_expanded = selector_state.scope_expanded.contains(&key);
                        let disp = if depth == 0 {
                            tr(locale, TextKey::ScopeWorkspaceAll).to_string()
                        } else {
                            label.clone()
                        };
                        ui.push_id(("chain", &key), |ui| {
                            let outcome = render_scope_row(
                                ui,
                                &ScopeRowParams {
                                    depth,
                                    label: &disp,
                                    tag: &tag,
                                    is_active,
                                    in_chain: true,
                                    has_children,
                                    is_expanded,
                                    child_count,
                                },
                                locale,
                                palette,
                            );
                            match outcome {
                                ScopeRowOutcome::ToggleExpand => {
                                    if !selector_state.scope_expanded.remove(&key) {
                                        selector_state.scope_expanded.insert(key.clone());
                                    }
                                    ui.ctx().request_repaint();
                                }
                                ScopeRowOutcome::Select => {
                                    picked = Some((scope_target.clone(), None, label.clone()));
                                    selector_state.scope_expanded.clear();
                                    ui.close();
                                }
                                ScopeRowOutcome::None => {}
                            }
                            if selector_state.scope_expanded.contains(&key) && picked.is_none() {
                                if let Some(sub) = render_scope_children_tree(
                                    ui,
                                    &tree_ctx,
                                    &scope_target,
                                    depth + 1,
                                    &mut selector_state.scope_expanded,
                                ) {
                                    picked = Some(sub);
                                    selector_state.scope_expanded.clear();
                                    ui.close();
                                }
                            }
                        });
                        if picked.is_some() {
                            break;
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
