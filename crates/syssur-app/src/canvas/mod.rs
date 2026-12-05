//! Scalable `egui::Painter` diagram canvas with `rstar::RTree` frustum culling,
//! 3-tier LOD rendering, full SysML v2 Clause 7 shapes & relationships,
//! free interactive node dragging with soft alignment guides & live orthogonal routing,
//! 4-way selection handles, searchable Clause 7 right-click context menu,
//! optional toggleable palette, and Explorer drag-to-expose support.

mod context_menu;
mod edges;
mod interaction;
mod render;
mod shapes;
mod spatial;
#[cfg(test)]
mod tests;
pub(crate) mod types;

pub use types::{CanvasAction, NodeMeta, PortEndpoint, RenderLod};

use self::spatial::{IndexedEdge, IndexedNode};
use self::types::{InteractionMode, RelationshipPickState};
use crate::catalog::{show_optional_palette, SysmlCatalogItem};
use crate::i18n::Locale;
use egui::{Color32, Pos2, Sense, Ui, Vec2};
use rstar::{RTree, AABB};
use std::collections::{BTreeMap, BTreeSet};
use syssur_layout::{LayoutDirection, LayoutOutput, PositionedNode};
use syssur_model::{check_port_direction_and_type, PortCompatibility, ViewKind};

pub struct DiagramCanvas {
    pub pan: Vec2,
    pub zoom: f32,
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
    pub last_visible_nodes: usize,
    pub last_visible_edges: usize,
    pub last_hover_world: Option<Pos2>,
}

impl Default for DiagramCanvas {
    fn default() -> Self {
        Self {
            pan: Vec2::new(60.0, 60.0),
            zoom: 1.0,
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
            last_visible_nodes: 0,
            last_visible_edges: 0,
            last_hover_world: None,
        }
    }
}

impl DiagramCanvas {
    pub fn cancel_interactions(&mut self) {
        self.mode = InteractionMode::Idle;
        self.wire_armed_port = None;
        self.rel_pick = None;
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

    pub fn toggle_node_selection(&mut self, path: syssur_model::InstancePath, layout: &LayoutOutput) {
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

    pub(super) fn collect_dragged_keys(&self, primary_key: &str, layout: &LayoutOutput) -> Vec<String> {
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

    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        layout: &LayoutOutput,
        meta_by_key: &BTreeMap<String, NodeMeta>,
        package_names: &[String],
        view_kind: ViewKind,
        direction: LayoutDirection,
        palette_open: bool,
        palette_search: &mut String,
        active_tool: &mut Option<&'static SysmlCatalogItem>,
        active_file: &str,
        remote_presences: &[syssur_collab::UserPresence],
        view_title: &str,
        locale: Locale,
    ) -> Option<CanvasAction> {
        let mut action = None;

        if palette_open {
            ui.horizontal_top(|ui| {
                egui::Frame::NONE
                    .fill(Color32::from_rgb(26, 31, 39))
                    .inner_margin(egui::Margin::same(6))
                    .show(ui, |ui| {
                        ui.set_min_height(ui.available_height());
                        show_optional_palette(ui, palette_search, active_tool);
                    });

                action = self.paint_canvas_area(
                    ui,
                    layout,
                    meta_by_key,
                    package_names,
                    view_kind,
                    direction,
                    active_tool,
                    active_file,
                    remote_presences,
                    view_title,
                    locale,
                );
            });
        } else {
            action = self.paint_canvas_area(
                ui,
                layout,
                meta_by_key,
                package_names,
                view_kind,
                direction,
                active_tool,
                active_file,
                remote_presences,
                view_title,
                locale,
            );
        }

        self.show_pending_choice_popup(ui, locale, &mut action);
        action
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_canvas_area(
        &mut self,
        ui: &mut Ui,
        layout: &LayoutOutput,
        meta_by_key: &BTreeMap<String, NodeMeta>,
        package_names: &[String],
        view_kind: ViewKind,
        direction: LayoutDirection,
        active_tool: &mut Option<&'static SysmlCatalogItem>,
        active_file: &str,
        remote_presences: &[syssur_collab::UserPresence],
        view_title: &str,
        locale: Locale,
    ) -> Option<CanvasAction> {
        let mut action = None;
        let avail = ui.available_rect_before_wrap();
        let (response, painter) = ui.allocate_painter(avail.size(), Sense::click_and_drag());
        painter.rect_filled(avail, 0.0, Color32::from_rgb(20, 24, 30));

        let origin = avail.min;
        let hover_screen = ui.input(|i| i.pointer.hover_pos());
        self.last_hover_world = hover_screen
            .filter(|pos| avail.contains(*pos))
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

        self.handle_drag_and_drop(
            ui,
            &painter,
            &response,
            avail,
            origin,
            &visible_nodes,
            meta_by_key,
            active_tool,
            active_file,
            &mut action,
        );

        let (pointer_interact, pointer_world) = self.handle_pointer_drag_and_zoom(
            ui,
            &response,
            layout,
            &visible_nodes,
            avail,
            origin,
            view_kind,
            active_tool,
            &mut action,
        );

        let click_pos = self.handle_clicks_and_context_target(
            &response,
            layout,
            &visible_nodes,
            view_aabb,
            origin,
            meta_by_key,
            active_tool,
            active_file,
            &mut action,
        );

        let clipped = painter.with_clip_rect(avail);
        let hits = self.paint_layers(
            &clipped,
            layout,
            &visible_nodes,
            meta_by_key,
            view_aabb,
            origin,
            lod,
            direction,
            click_pos,
            action.is_some(),
            active_tool,
        );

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
            hits.port,
            hits.leaf,
            hits.edge,
            hits.container,
            active_tool,
            &mut action,
        );

        self.paint_overlays_and_hud(
            &clipped,
            layout,
            &visible_nodes,
            avail,
            origin,
            lod,
            pointer_interact,
            pointer_world,
            hover_screen,
            active_tool,
            remote_presences,
            view_title,
        );

        self.show_context_menu(
            &response,
            layout,
            meta_by_key,
            package_names,
            active_file,
            locale,
            &mut action,
        );

        action
    }

    pub(crate) fn world_to_screen(&self, p: Pos2, origin: Pos2) -> Pos2 {
        origin + self.pan + p.to_vec2() * self.zoom
    }

    pub(crate) fn screen_to_world(&self, p: Pos2, origin: Pos2) -> Pos2 {
        (((p - origin) - self.pan) / self.zoom).to_pos2()
    }
}
