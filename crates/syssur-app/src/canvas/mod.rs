//! Scalable `egui::Painter` diagram canvas with `rstar::RTree` frustum culling,
//! 3-tier LOD rendering, full SysML v2 Clause 7 shapes & relationships,
//! free interactive node dragging with soft alignment guides & live orthogonal routing,
//! 4-way selection handles, searchable Clause 7 right-click context menu,
//! optional toggleable palette, and Explorer drag-to-expose support.

mod context_menu;
mod edges;
mod interaction;
mod render;
mod shape_palette;
mod shapes;
mod spatial;
#[cfg(test)]
mod tests;
pub(crate) mod types;

pub use types::{CanvasAction, NodeMeta, PortEndpoint, RenderLod};

use self::context_menu::ContextMenuCtx;
use self::interaction::InteractionCtx;
use self::render::RenderFrameCtx;
use self::spatial::{IndexedEdge, IndexedNode};
use self::types::{InteractionMode, RelationshipPickState};
use crate::catalog::{show_optional_palette, SysmlCatalogItem};
use crate::i18n::{tr, Locale, TextKey};
use crate::ui::theme::ThemePalette;
use egui::{CornerRadius, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};
use rstar::{RTree, AABB};
use std::collections::{BTreeMap, BTreeSet};
use syssur_layout::{LayoutDirection, LayoutOutput, PositionedNode, RoutedEdge};
use syssur_model::{check_port_direction_and_type, PortCompatibility, ViewKind};

pub struct CanvasViewInput<'a> {
    pub layout: &'a LayoutOutput,
    pub meta_by_key: &'a BTreeMap<String, NodeMeta>,
    pub package_names: &'a [String],
    pub view_kind: ViewKind,
    pub direction: LayoutDirection,
    pub active_file: &'a str,
    pub remote_presences: &'a [syssur_collab::UserPresence],
    pub view_title: &'a str,
    pub locale: Locale,
    pub sim_animation: Option<&'a syssur_sim::behavior::CanvasAnimationState>,
    pub preview_banner: Option<&'a str>,
}

pub struct DiagramCanvas {
    pub pan: Vec2,
    pub zoom: f32,
    pub focus_mode: bool,
    pub show_port_labels: bool,
    pub selected: Option<syssur_model::InstancePath>,
    pub selected_nodes: BTreeSet<String>,
    pub selected_port: Option<(String, String)>,
    pub selected_edge: Option<usize>,
    pub(super) context_node: Option<syssur_model::InstancePath>,
    pub(super) context_port: Option<(String, String, String)>,
    pub(super) context_edge: Option<usize>,
    pub(super) context_world_pos: Option<Pos2>,
    pub(super) wire_armed_port: Option<(PortEndpoint, Option<&'static str>)>,
    pub(super) context_search: String,
    pub(super) rel_pick: Option<RelationshipPickState>,
    pub(super) mode: InteractionMode,
    node_tree: RTree<IndexedNode>,
    edge_tree: RTree<IndexedEdge>,
    pub(super) container_keys: BTreeSet<String>,
    pub(super) container_depths: BTreeMap<String, usize>,
    pub last_visible_nodes: usize,
    pub last_visible_edges: usize,
    pub last_hover_world: Option<Pos2>,
    pub(super) hud_help_open: bool,
    pub(super) last_hud_rect: Option<Rect>,
}

impl Default for DiagramCanvas {
    fn default() -> Self {
        Self {
            pan: Vec2::new(60.0, 60.0),
            zoom: 1.0,
            focus_mode: true,
            show_port_labels: true,
            selected: None,
            selected_nodes: BTreeSet::new(),
            selected_port: None,
            selected_edge: None,
            context_node: None,
            context_port: None,
            context_edge: None,
            context_world_pos: None,
            wire_armed_port: None,
            context_search: String::new(),
            rel_pick: None,
            mode: InteractionMode::Idle,
            node_tree: RTree::new(),
            edge_tree: RTree::new(),
            container_keys: BTreeSet::new(),
            container_depths: BTreeMap::new(),
            last_visible_nodes: 0,
            last_visible_edges: 0,
            last_hover_world: None,
            hud_help_open: false,
            last_hud_rect: None,
        }
    }
}

impl DiagramCanvas {
    pub fn cancel_interactions(&mut self) {
        self.mode = InteractionMode::Idle;
        self.wire_armed_port = None;
        self.rel_pick = None;
    }

    pub fn has_focus_selection(&self) -> bool {
        self.selected.is_some()
            || !self.selected_nodes.is_empty()
            || self.selected_port.is_some()
            || self.selected_edge.is_some()
    }

    pub fn is_edge_incident_to_selection(
        &self,
        edge_idx: usize,
        edge: &RoutedEdge,
        layout: &LayoutOutput,
    ) -> bool {
        if self.selected_edge == Some(edge_idx) {
            return true;
        }
        let Some(first) = edge.waypoints.first() else {
            return false;
        };
        let last = edge.waypoints.last().unwrap_or(first);
        let hits_rect = |rect: &syssur_layout::Rect2, pt: &syssur_layout::Point2| {
            let pad = 14.0;
            pt.x >= rect.x - pad
                && pt.x <= rect.x + rect.w + pad
                && pt.y >= rect.y - pad
                && pt.y <= rect.y + rect.h + pad
        };
        let hits_selected_key = |key: &str| {
            layout
                .nodes
                .get(key)
                .is_some_and(|node| hits_rect(&node.rect, first) || hits_rect(&node.rect, last))
        };
        if let Some(ref sel) = self.selected {
            if hits_selected_key(&sel.canonical_key()) {
                return true;
            }
        }
        for key in &self.selected_nodes {
            if hits_selected_key(key) {
                return true;
            }
        }
        if let Some((ref nk, ref pn)) = self.selected_port {
            if let Some(node) = layout.nodes.get(nk) {
                if let Some(port) = node.ports.iter().find(|p| &p.name == pn) {
                    let dx1 = first.x - port.anchor.x;
                    let dy1 = first.y - port.anchor.y;
                    let dx2 = last.x - port.anchor.x;
                    let dy2 = last.y - port.anchor.y;
                    if (dx1 * dx1 + dy1 * dy1) <= 144.0 || (dx2 * dx2 + dy2 * dy2) <= 144.0 {
                        return true;
                    }
                } else if hits_rect(&node.rect, first) || hits_rect(&node.rect, last) {
                    return true;
                }
            }
        }
        false
    }

    pub fn is_node_selected(&self, path: &syssur_model::InstancePath) -> bool {
        self.selected_nodes.contains(&path.canonical_key()) || self.selected.as_ref() == Some(path)
    }

    pub fn multi_selection_count(&self) -> usize {
        let mut count = self.selected_nodes.len();
        if let Some(ref sel) = self.selected {
            if !self.selected_nodes.contains(&sel.canonical_key()) {
                count += 1;
            }
        }
        count
    }

    pub fn select_single_node(&mut self, path: syssur_model::InstancePath) {
        self.selected_nodes.clear();
        self.selected_nodes.insert(path.canonical_key());
        self.selected = Some(path);
        self.selected_port = None;
        self.selected_edge = None;
    }

    pub fn toggle_node_selection(
        &mut self,
        path: syssur_model::InstancePath,
        layout: &LayoutOutput,
    ) {
        if let Some(ref sel) = self.selected {
            self.selected_nodes.insert(sel.canonical_key());
        }
        let key = path.canonical_key();
        if self.selected_nodes.remove(&key) {
            if self
                .selected
                .as_ref()
                .map(syssur_model::InstancePath::canonical_key)
                .as_deref()
                == Some(key.as_str())
            {
                self.selected = self
                    .selected_nodes
                    .iter()
                    .find_map(|k| layout.nodes.get(k).map(|n| n.path.clone()));
            }
        } else {
            self.selected_nodes.insert(key);
            self.selected = Some(path);
        }
        self.selected_port = None;
        self.selected_edge = None;
    }

    pub fn clear_selection(&mut self) {
        self.selected = None;
        self.selected_nodes.clear();
        self.selected_port = None;
        self.selected_edge = None;
    }

    pub(super) fn collect_dragged_keys(
        &self,
        primary_key: &str,
        layout: &LayoutOutput,
    ) -> Vec<String> {
        let mut roots: BTreeSet<String> = BTreeSet::new();
        let primary_in_multi = (self.selected_nodes.contains(primary_key)
            || self
                .selected
                .as_ref()
                .map(syssur_model::InstancePath::canonical_key)
                .as_deref()
                == Some(primary_key))
            && self.multi_selection_count() > 1;
        if primary_in_multi {
            roots.extend(self.selected_nodes.iter().cloned());
            if let Some(ref sel) = self.selected {
                roots.insert(sel.canonical_key());
            }
        } else {
            roots.insert(primary_key.to_string());
        }

        let mut all_keys: BTreeSet<String> = BTreeSet::new();
        for rk in roots {
            let prefix = format!("{rk}/");
            all_keys.insert(rk);
            for k in layout.nodes.keys() {
                if k.starts_with(&prefix) {
                    all_keys.insert(k.clone());
                }
            }
        }
        // Also collect descendants linked via explicit `PositionedNode::parent` (e.g. nested packages).
        let mut changed = true;
        while changed {
            changed = false;
            for (k, node) in &layout.nodes {
                if all_keys.contains(k) {
                    continue;
                }
                if node
                    .parent
                    .as_ref()
                    .is_some_and(|p| all_keys.contains(&p.canonical_key()))
                {
                    all_keys.insert(k.clone());
                    changed = true;
                }
            }
        }
        all_keys.into_iter().collect()
    }

    pub fn arm_port_wire(&mut self, layout: &LayoutOutput, node_key: &str, port_name: &str) {
        if let Some(pnode) = layout.nodes.get(node_key) {
            if let Some(pp) = pnode.ports.iter().find(|p| p.name == port_name) {
                self.wire_armed_port = Some((
                    PortEndpoint {
                        node_path: pnode.path.clone(),
                        node_label: pnode.label.clone(),
                        port_name: pp.name.clone(),
                        port_type: pp.type_label.clone(),
                        direction: pp.direction,
                        is_conjugated: pp.is_conjugated,
                        world_pos: Pos2::new(pp.anchor.x, pp.anchor.y),
                    },
                    None,
                ));
            }
        }
    }

    pub(super) fn port_wire_compatibility(
        rel_keyword: Option<&str>,
        source: &PortEndpoint,
        target: &PortEndpoint,
    ) -> PortCompatibility {
        if matches!(rel_keyword, Some("allocate" | "dependency" | "binding")) {
            return PortCompatibility::Compatible;
        }
        check_port_direction_and_type(
            source.port_type.as_deref(),
            source.direction.effective_direction(source.is_conjugated),
            target.port_type.as_deref(),
            target.direction.effective_direction(target.is_conjugated),
        )
    }

    pub fn fit_to_bounds(&mut self, layout: &LayoutOutput, viewport_size: Vec2) {
        if layout.bounds.w <= 1.0 || layout.bounds.h <= 1.0 {
            self.pan = Vec2::new(40.0, 40.0);
            self.zoom = 1.0;
            return;
        }
        let zx = (viewport_size.x * 0.88) / layout.bounds.w;
        let zy = (viewport_size.y * 0.88) / layout.bounds.h;
        self.zoom = zx.min(zy).clamp(0.2, 2.2);
        self.pan = Vec2::new(
            (viewport_size.x - layout.bounds.w * self.zoom) * 0.5 - layout.bounds.x * self.zoom,
            (viewport_size.y - layout.bounds.h * self.zoom) * 0.5 - layout.bounds.y * self.zoom,
        );
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        input: &CanvasViewInput<'_>,
        palette_open: bool,
        palette_search: &mut String,
        active_tool: &mut Option<&'static SysmlCatalogItem>,
    ) -> Option<CanvasAction> {
        let mut action = None;

        let palette = ThemePalette::from_visuals(ui.visuals());
        if palette_open {
            ui.horizontal_top(|ui| {
                egui::Frame::NONE
                    .fill(palette.panel_bg)
                    .inner_margin(egui::Margin::same(6))
                    .show(ui, |ui| {
                        ui.set_min_height(ui.available_height());
                        show_optional_palette(ui, palette_search, active_tool);
                    });

                action = self.paint_canvas_area(ui, input, active_tool);
            });
        } else {
            action = self.paint_canvas_area(ui, input, active_tool);
        }

        self.show_pending_choice_popup(ui, input.locale, &mut action);
        action
    }

    fn paint_canvas_area(
        &mut self,
        ui: &mut Ui,
        input: &CanvasViewInput<'_>,
        active_tool: &mut Option<&'static SysmlCatalogItem>,
    ) -> Option<CanvasAction> {
        let CanvasViewInput {
            layout,
            meta_by_key,
            package_names,
            view_kind,
            direction,
            active_file,
            remote_presences,
            view_title,
            locale,
            sim_animation,
            preview_banner,
        } = *input;
        let mut action = None;
        let palette = ThemePalette::from_visuals(ui.visuals());
        let avail = ui.available_rect_before_wrap();
        let (response, painter) = ui.allocate_painter(avail.size(), Sense::click_and_drag());
        painter.rect_filled(avail, 0.0, palette.canvas_bg);

        let origin = avail.min;
        self.paint_dot_grid(&painter, avail, origin, &palette);
        let hover_screen = ui.input(|i| i.pointer.hover_pos());
        let pointer_in_hud = self
            .last_hud_rect
            .is_some_and(|r| hover_screen.is_some_and(|p| r.contains(p)));
        self.last_hover_world = hover_screen
            .filter(|pos| avail.contains(*pos) && !pointer_in_hud)
            .map(|pos| self.screen_to_world(pos, origin));
        let world_tl = self.screen_to_world(avail.min, origin);
        let world_br = self.screen_to_world(avail.max, origin);
        let view_aabb = AABB::from_corners([world_tl.x, world_tl.y], [world_br.x, world_br.y]);
        let lod = RenderLod::from_zoom(self.zoom);

        let mut visible_nodes: Vec<&PositionedNode> = self
            .node_tree
            .locate_in_envelope_intersecting(view_aabb)
            .filter_map(|in_| layout.nodes.get(&in_.key))
            .collect();
        visible_nodes.sort_by(|a, b| {
            (b.rect.w * b.rect.h)
                .total_cmp(&(a.rect.w * a.rect.h))
                .then_with(|| a.path.canonical_key().cmp(&b.path.canonical_key()))
        });
        self.last_visible_nodes = visible_nodes.len();

        let ictx = InteractionCtx {
            layout,
            visible_nodes: &visible_nodes,
            meta_by_key,
            avail,
            origin,
            view_aabb,
            view_kind,
            active_file,
        };

        self.handle_drag_and_drop(ui, &painter, &response, &ictx, active_tool, &mut action);

        let (pointer_interact, pointer_world) = if pointer_in_hud {
            (None, None)
        } else {
            self.handle_pointer_drag_and_zoom(ui, &response, &ictx, active_tool, &mut action)
        };

        let click_pos = if pointer_in_hud {
            None
        } else {
            self.handle_clicks_and_context_target(&response, &ictx, active_tool, &mut action)
        };

        let clipped = painter.with_clip_rect(avail);
        let frame = RenderFrameCtx {
            clipped: &clipped,
            layout,
            visible_nodes: &visible_nodes,
            meta_by_key,
            view_aabb,
            avail,
            origin,
            lod,
            direction,
            active_tool,
            remote_presences,
            view_title,
            locale,
            palette: &palette,
            sim_animation,
        };
        let hits = self.paint_layers(&frame, click_pos, action.is_some());

        if matches!(self.mode, InteractionMode::Idle)
            && !ui.ctx().egui_wants_keyboard_input()
            && self.multi_selection_count() > 1
            && ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.clear_selection();
        }

        let multi_mod = ui.input(|i| i.modifiers.ctrl || i.modifiers.command || i.modifiers.shift);
        self.apply_left_click_selection(
            click_pos,
            multi_mod,
            layout,
            hits,
            active_tool,
            &mut action,
        );

        self.paint_overlays_and_hud(&frame, pointer_interact, pointer_world, hover_screen);

        if let Some(banner_text) = preview_banner {
            paint_preview_banner(ui, avail, &palette, banner_text);
        }

        self.paint_floating_hud(ui, avail, layout, locale, &palette, view_title);

        if !pointer_in_hud {
            let menu_ctx = ContextMenuCtx {
                layout,
                meta_by_key,
                package_names,
                active_file,
                locale,
            };
            self.show_context_menu(&response, &menu_ctx, &mut action);
        }

        action
    }

    fn zoom_centered(&mut self, new_zoom: f32, avail: Rect) {
        let clamped = new_zoom.clamp(0.18, 3.0);
        let center = avail.center();
        let origin = avail.min;
        let world_center = self.screen_to_world(center, origin);
        self.zoom = clamped;
        self.pan = (center - origin) - world_center.to_vec2() * self.zoom;
    }

    fn paint_dot_grid(
        &self,
        painter: &egui::Painter,
        avail: Rect,
        origin: Pos2,
        palette: &ThemePalette,
    ) {
        let mut step = 28.0f32;
        while step * self.zoom < 14.0 && step < 448.0 {
            step *= 2.0;
        }
        if step * self.zoom < 8.0 {
            return;
        }
        let world_tl = self.screen_to_world(avail.min, origin);
        let world_br = self.screen_to_world(avail.max, origin);
        let start_x = (world_tl.x / step).floor() * step;
        let start_y = (world_tl.y / step).floor() * step;
        let cols = (((world_br.x - start_x) / step).ceil() as i32).max(0);
        let rows = (((world_br.y - start_y) / step).ceil() as i32).max(0);
        if cols * rows > 4500 {
            return;
        }
        let dot_r = (1.15 * self.zoom.sqrt()).clamp(0.9, 1.8);
        let clipped = painter.with_clip_rect(avail);
        let mut wy = start_y;
        while wy <= world_br.y {
            let sy = self.world_to_screen(Pos2::new(0.0, wy), origin).y;
            let mut wx = start_x;
            while wx <= world_br.x {
                let sx = self.world_to_screen(Pos2::new(wx, 0.0), origin).x;
                clipped.circle_filled(Pos2::new(sx, sy), dot_r, palette.canvas_dot);
                wx += step;
            }
            wy += step;
        }
    }

    fn paint_floating_hud(
        &mut self,
        ui: &mut Ui,
        avail: Rect,
        layout: &LayoutOutput,
        locale: Locale,
        palette: &ThemePalette,
        view_title: &str,
    ) {
        if avail.width() < 220.0 || avail.height() < 90.0 {
            self.last_hud_rect = None;
            return;
        }
        let anchor = avail.right_bottom() - Vec2::new(12.0, 12.0);
        let hud_resp = egui::Area::new(ui.scope_id().with(("syssur_canvas_hud", view_title)))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::RIGHT_BOTTOM)
            .fixed_pos(anchor)
            .show(ui.ctx(), |ui| {
                egui::Frame::NONE
                    .fill(palette.modal_bg.gamma_multiply(0.96))
                    .stroke(Stroke::new(1.0, palette.border_hairline))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            if ui
                                .button("−")
                                .on_hover_text(tr(locale, TextKey::HudZoomOutTip))
                                .clicked()
                            {
                                self.zoom_centered(self.zoom * 0.85, avail);
                            }
                            if ui
                                .button(
                                    RichText::new(format!("{:.0}%", self.zoom * 100.0))
                                        .monospace()
                                        .small(),
                                )
                                .on_hover_text(tr(locale, TextKey::HudZoomResetTip))
                                .clicked()
                            {
                                self.zoom_centered(1.0, avail);
                            }
                            if ui
                                .button("+")
                                .on_hover_text(tr(locale, TextKey::HudZoomInTip))
                                .clicked()
                            {
                                self.zoom_centered(self.zoom * 1.18, avail);
                            }
                            ui.separator();
                            if ui
                                .button(tr(locale, TextKey::Fit))
                                .on_hover_text(tr(locale, TextKey::HudFitTip))
                                .clicked()
                            {
                                self.fit_to_bounds(layout, avail.size());
                            }
                            ui.toggle_value(&mut self.focus_mode, tr(locale, TextKey::HudFocus))
                                .on_hover_text(tr(locale, TextKey::HudFocusTip));
                            ui.toggle_value(
                                &mut self.show_port_labels,
                                tr(locale, TextKey::HudPorts),
                            )
                            .on_hover_text(tr(locale, TextKey::HudPortsTip));
                            if ui
                                .toggle_value(&mut self.hud_help_open, "?")
                                .on_hover_text(tr(locale, TextKey::HudHelpTip))
                                .clicked()
                            {}
                        });
                    });
            });

        let mut combined_rect = hud_resp.response.rect;
        if self.hud_help_open {
            let pop_anchor = Pos2::new(anchor.x, combined_rect.top() - 8.0);
            let help_resp =
                egui::Area::new(ui.scope_id().with(("syssur_canvas_hud_help", view_title)))
                    .order(egui::Order::Foreground)
                    .pivot(egui::Align2::RIGHT_BOTTOM)
                    .fixed_pos(pop_anchor)
                    .show(ui.ctx(), |ui| {
                        egui::Frame::NONE
                            .fill(palette.modal_bg)
                            .stroke(Stroke::new(1.0, palette.border_hairline))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(egui::Margin::same(10))
                            .show(ui, |ui| {
                                ui.set_min_width(240.0);
                                ui.label(
                                    RichText::new(tr(locale, TextKey::HudHelpTitle))
                                        .strong()
                                        .color(palette.text_primary),
                                );
                                ui.separator();
                                for key in [
                                    TextKey::HudHelpPan,
                                    TextKey::HudHelpZoom,
                                    TextKey::HudHelpMove,
                                    TextKey::HudHelpMultiselect,
                                    TextKey::HudHelpWire,
                                    TextKey::HudHelpPalette,
                                ] {
                                    ui.label(
                                        RichText::new(tr(locale, key))
                                            .small()
                                            .color(palette.text_muted),
                                    );
                                }
                            });
                    });
            combined_rect = combined_rect.union(help_resp.response.rect);
        }
        self.last_hud_rect = Some(combined_rect);
    }

    pub(crate) fn world_to_screen(&self, p: Pos2, origin: Pos2) -> Pos2 {
        origin + self.pan + p.to_vec2() * self.zoom
    }

    pub(crate) fn screen_to_world(&self, p: Pos2, origin: Pos2) -> Pos2 {
        (((p - origin) - self.pan) / self.zoom).to_pos2()
    }
}

fn paint_preview_banner(ui: &mut Ui, avail: Rect, palette: &ThemePalette, text: &str) {
    let (bg, border, fg) = if palette.is_dark {
        (
            egui::Color32::from_rgba_unmultiplied(58, 44, 18, 225),
            egui::Color32::from_rgb(180, 134, 48),
            egui::Color32::from_rgb(252, 224, 152),
        )
    } else {
        (
            egui::Color32::from_rgba_unmultiplied(254, 243, 199, 238),
            egui::Color32::from_rgb(217, 119, 6),
            egui::Color32::from_rgb(120, 53, 15),
        )
    };
    let font = egui::FontId::proportional(12.0);
    let painter = ui.painter().with_clip_rect(avail);
    let galley = painter.layout_no_wrap(text.to_string(), font, fg);
    let pad_x = 12.0;
    let pad_y = 5.0;
    let pill_size = egui::vec2(galley.size().x + pad_x * 2.0, galley.size().y + pad_y * 2.0);
    let pill_rect = Rect::from_center_size(
        egui::pos2(avail.center().x, avail.top() + 10.0 + pill_size.y * 0.5),
        pill_size,
    );
    painter.rect(
        pill_rect,
        CornerRadius::same(12),
        bg,
        Stroke::new(1.0, border),
        egui::StrokeKind::Middle,
    );
    painter.galley(
        egui::pos2(pill_rect.left() + pad_x, pill_rect.top() + pad_y),
        galley,
        fg,
    );
}
