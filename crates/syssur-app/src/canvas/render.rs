use super::edges::{paint_arrowhead, paint_dashed_line};
use super::shapes::NodePaintCtx;
use super::types::{InteractionMode, NodeHandleDrag, NodeMeta, PortEndpoint, RenderLod, WireDraft};
use super::DiagramCanvas;
use crate::catalog::SysmlCatalogItem;
use crate::i18n::Locale;
use crate::ui::theme::ThemePalette;
use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Stroke, StrokeKind, Vec2};
use rstar::AABB;
use std::collections::{BTreeMap, BTreeSet};
use syssur_layout::{LayoutDirection, LayoutOutput, NodeShape, PositionedNode, RoutedEdge};
use syssur_model::{InstancePath, PortCompatibility};

fn container_children_compartment(
    parent_key: &str,
    layout: &LayoutOutput,
    meta_by_key: &BTreeMap<String, NodeMeta>,
) -> Option<&'static str> {
    let mut saw_any = false;
    let mut all_timeslices = true;
    let mut all_snapshots = true;
    let mut all_occurrences = true;
    let mut all_parts = true;

    for (k, node) in &layout.nodes {
        let pkey = node
            .parent
            .as_ref()
            .cloned()
            .or_else(|| node.path.parent())
            .map(|p| p.canonical_key());
        if pkey.as_deref() != Some(parent_key) {
            continue;
        }
        if node.shape == NodeShape::Lifeline {
            return None;
        }
        saw_any = true;
        let stereo = meta_by_key
            .get(k)
            .map(|m| m.stereotype.as_str())
            .unwrap_or("");
        let is_ts = stereo.contains("timeslice");
        let is_sn = stereo.contains("snapshot");
        let is_occ = is_ts || is_sn || stereo.contains("occurrence");
        let is_part = node.shape == NodeShape::PartBlock;
        all_timeslices &= is_ts;
        all_snapshots &= is_sn;
        all_occurrences &= is_occ;
        all_parts &= is_part;
    }

    if !saw_any {
        return None;
    }
    if all_timeslices {
        Some("timeslices")
    } else if all_snapshots {
        Some("snapshots")
    } else if all_occurrences {
        Some("occurrences")
    } else if all_parts {
        Some("parts")
    } else {
        None
    }
}

pub(super) struct ClickHits {
    pub(super) port: Option<PortEndpoint>,
    pub(super) leaf: Option<InstancePath>,
    pub(super) edge: Option<usize>,
    pub(super) container: Option<InstancePath>,
}

pub(super) struct RenderFrameCtx<'a> {
    pub clipped: &'a egui::Painter,
    pub layout: &'a LayoutOutput,
    pub visible_nodes: &'a [&'a PositionedNode],
    pub meta_by_key: &'a BTreeMap<String, NodeMeta>,
    pub view_aabb: AABB<[f32; 2]>,
    pub avail: Rect,
    pub origin: Pos2,
    pub lod: RenderLod,
    pub direction: LayoutDirection,
    pub active_tool: &'a Option<&'static SysmlCatalogItem>,
    pub remote_presences: &'a [syssur_collab::UserPresence],
    pub view_title: &'a str,
    pub locale: Locale,
    pub palette: &'a ThemePalette,
    pub sim_animation: Option<&'a syssur_sim::behavior::CanvasAnimationState>,
}

impl DiagramCanvas {
    pub(super) fn paint_layers(
        &mut self,
        frame: &RenderFrameCtx<'_>,
        click_pos: Option<Pos2>,
        has_active_action: bool,
    ) -> ClickHits {
        let RenderFrameCtx {
            clipped,
            layout,
            visible_nodes,
            meta_by_key,
            view_aabb,
            origin,
            lod,
            direction,
            active_tool,
            palette,
            ..
        } = *frame;
        let action_is_none = !has_active_action;
        // Partition visible nodes into compound containers vs leaf blocks so edges NEVER draw over leaf blocks.
        let mut container_nodes: Vec<&PositionedNode> = Vec::new();
        let mut lifeline_nodes: Vec<&PositionedNode> = Vec::new();
        let mut leaf_nodes: Vec<&PositionedNode> = Vec::new();
        let hit_port_this_click = click_pos.and_then(|cp| {
            if action_is_none && active_tool.is_none() && self.rel_pick.is_none() {
                self.hit_test_port(visible_nodes, cp, origin)
            } else {
                None
            }
        });
        let mut hit_leaf_this_click = None;
        let mut hit_container_this_click: Option<InstancePath> = None;
        for &node in visible_nodes {
            let is_container = self.is_container_node(node);
            let is_lifeline = !is_container && node.shape == NodeShape::Lifeline;
            let screen_rect = Rect::from_min_size(
                self.world_to_screen(Pos2::new(node.rect.x, node.rect.y), origin),
                Vec2::new(node.rect.w * self.zoom, node.rect.h * self.zoom),
            );
            let hit_rect = if is_lifeline {
                Rect::from_min_size(
                    screen_rect.min,
                    Vec2::new(
                        screen_rect.width(),
                        (46.0 * self.zoom).min(screen_rect.height()),
                    ),
                )
            } else {
                screen_rect
            };
            if let Some(cp) = click_pos {
                if action_is_none
                    && active_tool.is_none()
                    && self.rel_pick.is_none()
                    && hit_port_this_click.is_none()
                    && hit_rect.contains(cp)
                {
                    if is_container {
                        let node_d = self.node_depth(node);
                        if hit_container_this_click.as_ref().is_none_or(|prev| {
                            node_d >= self.node_depth_by_key(&prev.canonical_key(), prev.0.len())
                        }) {
                            hit_container_this_click = Some(node.path.clone());
                        }
                    } else {
                        hit_leaf_this_click = Some(node.path.clone());
                    }
                }
            }
            if is_container {
                container_nodes.push(node);
            } else if is_lifeline {
                lifeline_nodes.push(node);
            } else {
                leaf_nodes.push(node);
            }
        }

        // Layer 1: Compound container bodies (outermost to innermost, deferring ports until after edges)
        container_nodes.sort_by_key(|n| self.node_depth(n));
        for node in &container_nodes {
            let key = node.path.canonical_key();
            let meta = meta_by_key.get(&key);
            let children_compartment = container_children_compartment(&key, layout, meta_by_key);
            let screen_rect = Rect::from_min_size(
                self.world_to_screen(Pos2::new(node.rect.x, node.rect.y), origin),
                Vec2::new(node.rect.w * self.zoom, node.rect.h * self.zoom),
            );
            let is_selected = self.is_node_selected(&node.path);
            self.paint_node(&NodePaintCtx {
                painter: clipped,
                node,
                meta,
                rect: screen_rect,
                origin,
                lod,
                selected: is_selected,
                is_container: true,
                children_compartment,
                direction,
                paint_ports: false,
                palette,
            });
        }

        // Layer 1b: Sequence lifelines (headers + dashed vertical stems beneath message arrows)
        for node in &lifeline_nodes {
            let key = node.path.canonical_key();
            let meta = meta_by_key.get(&key);
            let screen_rect = Rect::from_min_size(
                self.world_to_screen(Pos2::new(node.rect.x, node.rect.y), origin),
                Vec2::new(node.rect.w * self.zoom, node.rect.h * self.zoom),
            );
            let is_selected = self.is_node_selected(&node.path);
            self.paint_node(&NodePaintCtx {
                painter: clipped,
                node,
                meta,
                rect: screen_rect,
                origin,
                lod,
                selected: is_selected,
                is_container: false,
                children_compartment: None,
                direction,
                paint_ports: false,
                palette,
            });
        }

        // Layer 2: Frustum-culled deduplicated edges (lines + arrowheads, underneath leaf blocks)
        let mut seen_edges = BTreeSet::new();
        let mut visible_edges: Vec<(usize, &RoutedEdge)> = Vec::new();
        for ie in self.edge_tree.locate_in_envelope_intersecting(view_aabb) {
            if seen_edges.insert(ie.index) {
                if let Some(e) = layout.edges.get(ie.index) {
                    visible_edges.push((ie.index, e));
                }
            }
        }
        visible_edges.sort_by_key(|(idx, _)| *idx);
        self.last_visible_edges = visible_edges.len();

        let focus_active = self.focus_mode && self.has_focus_selection();
        let mut hit_edge_this_click = None;
        let mut dimmed_edges: Vec<(usize, &RoutedEdge)> = Vec::new();
        let mut focused_edges: Vec<(usize, &RoutedEdge)> = Vec::new();
        for &(idx, edge) in &visible_edges {
            if let Some(cp) = click_pos {
                if action_is_none
                    && active_tool.is_none()
                    && self.rel_pick.is_none()
                    && hit_port_this_click.is_none()
                    && hit_leaf_this_click.is_none()
                    && self.hit_test_edge(edge, cp, origin)
                {
                    hit_edge_this_click = Some(idx);
                }
            }
            let is_dimmed = focus_active && !self.is_edge_incident_to_selection(idx, edge, layout);
            if is_dimmed {
                dimmed_edges.push((idx, edge));
            } else {
                focused_edges.push((idx, edge));
            }
        }
        for &(idx, edge) in &dimmed_edges {
            let is_selected = self.selected_edge == Some(idx);
            self.paint_edge_geometry(
                clipped,
                super::edges::EdgePaintCtx {
                    edge_idx: idx,
                    edge,
                    all_edges: &layout.edges,
                    selected: is_selected,
                    dimmed: true,
                },
                origin,
                palette,
            );
        }
        for &(idx, edge) in &focused_edges {
            let is_selected = self.selected_edge == Some(idx);
            self.paint_edge_geometry(
                clipped,
                super::edges::EdgePaintCtx {
                    edge_idx: idx,
                    edge,
                    all_edges: &layout.edges,
                    selected: is_selected,
                    dimmed: false,
                },
                origin,
                palette,
            );
        }

        // Layer 3: Opaque leaf blocks + their border ports ABOVE connectors
        for node in &leaf_nodes {
            let key = node.path.canonical_key();
            let meta = meta_by_key.get(&key);
            let screen_rect = Rect::from_min_size(
                self.world_to_screen(Pos2::new(node.rect.x, node.rect.y), origin),
                Vec2::new(node.rect.w * self.zoom, node.rect.h * self.zoom),
            );
            let is_selected = self.is_node_selected(&node.path);
            self.paint_node(&NodePaintCtx {
                painter: clipped,
                node,
                meta,
                rect: screen_rect,
                origin,
                lod,
                selected: is_selected,
                is_container: false,
                children_compartment: None,
                direction,
                paint_ports: true,
                palette,
            });
        }

        // Layer 4: Compound container border ports above edge endpoints
        if lod == RenderLod::Micro {
            for node in &container_nodes {
                let nkey = node.path.canonical_key();
                for port in &node.ports {
                    self.paint_port(clipped, &nkey, port, origin, palette);
                }
            }
        }

        // Layer 4b: Draggable start/end anchor handles on the selected non-port edge
        if let Some(sel_idx) = self.selected_edge {
            if let Some(edge) = layout.edges.get(sel_idx) {
                self.paint_selected_edge_anchor_handles(clipped, edge, layout, origin, palette);
            }
        }

        // Layer 5: Edge guard badges & relationship labels on top
        if lod == RenderLod::Micro {
            for &(idx, edge) in &dimmed_edges {
                let is_selected = self.selected_edge == Some(idx);
                self.paint_edge_label(clipped, edge, origin, is_selected, palette, true);
            }
            for &(idx, edge) in &focused_edges {
                let is_selected = self.selected_edge == Some(idx);
                self.paint_edge_label(clipped, edge, origin, is_selected, palette, false);
            }
        }
        ClickHits {
            port: hit_port_this_click,
            leaf: hit_leaf_this_click,
            edge: hit_edge_this_click,
            container: hit_container_this_click,
        }
    }

    pub(super) fn paint_overlays_and_hud(
        &self,
        frame: &RenderFrameCtx<'_>,
        pointer_interact: Option<Pos2>,
        pointer_world: Option<Pos2>,
        hover_pos: Option<Pos2>,
    ) {
        let RenderFrameCtx {
            clipped,
            layout,
            visible_nodes,
            avail,
            origin,
            lod: _lod,
            active_tool,
            remote_presences,
            view_title,
            locale: _locale,
            palette,
            ..
        } = *frame;
        let pan = self.pan;
        let zoom = self.zoom;
        // Alignment guide lines while moving a node freely
        if let InteractionMode::NodeDrag(ref ndrag) = self.mode {
            let guide_stroke =
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(110, 210, 255, 160));
            if let Some(ax) = ndrag.alignment_x {
                let sx = self.world_to_screen(Pos2::new(ax, 0.0), origin).x;
                clipped.line_segment(
                    [Pos2::new(sx, avail.top()), Pos2::new(sx, avail.bottom())],
                    guide_stroke,
                );
            }
            if let Some(ay) = ndrag.alignment_y {
                let sy = self.world_to_screen(Pos2::new(0.0, ay), origin).y;
                clipped.line_segment(
                    [Pos2::new(avail.left(), sy), Pos2::new(avail.right(), sy)],
                    guide_stroke,
                );
            }
        }

        if self.multi_selection_count() == 1 {
            if let Some(ref sel_path) = self.selected {
                if let Some(sel_node) = layout.nodes.get(&sel_path.canonical_key()) {
                    self.paint_selection_handles(clipped, sel_node, origin);
                }
            }
        } else if self.multi_selection_count() > 1 {
            let mut union: Option<Rect> = None;
            for key in &self.selected_nodes {
                if let Some(node) = layout.nodes.get(key) {
                    let srect = Rect::from_min_size(
                        self.world_to_screen(Pos2::new(node.rect.x, node.rect.y), origin),
                        Vec2::new(node.rect.w * self.zoom, node.rect.h * self.zoom),
                    );
                    union = Some(match union {
                        Some(u) => u.union(srect),
                        None => srect,
                    });
                }
            }
            if let Some(group_rect) = union {
                let padded = group_rect.expand(6.0);
                let stroke = Stroke::new(1.3, Color32::from_rgba_unmultiplied(96, 175, 255, 170));
                paint_dashed_line(clipped, padded.left_top(), padded.right_top(), stroke);
                paint_dashed_line(clipped, padded.right_top(), padded.right_bottom(), stroke);
                paint_dashed_line(clipped, padded.right_bottom(), padded.left_bottom(), stroke);
                paint_dashed_line(clipped, padded.left_bottom(), padded.left_top(), stroke);
            }
        }

        if let InteractionMode::BoxSelect(ref bsel) = self.mode {
            if bsel.activated {
                let s0 = self.world_to_screen(bsel.start_world, origin);
                let s1 = self.world_to_screen(bsel.current_world, origin);
                let box_rect = Rect::from_two_pos(s0, s1);
                clipped.rect_filled(
                    box_rect,
                    2.0,
                    Color32::from_rgba_unmultiplied(88, 152, 232, 38),
                );
                clipped.rect_stroke(
                    box_rect,
                    2.0,
                    Stroke::new(1.3, Color32::from_rgb(96, 175, 255)),
                    StrokeKind::Inside,
                );
            }
        }

        if let InteractionMode::WireDraft(ref draft) = self.mode {
            self.paint_wire_draft(clipped, draft, origin);
        } else if let Some((ref src_ep, rel_kw)) = self.wire_armed_port {
            if let (Some(pointer), Some(world_ptr)) = (pointer_interact, pointer_world) {
                let hovered = Self::hit_test_port_static(pan, zoom, visible_nodes, pointer, origin)
                    .filter(|t| {
                        !(t.node_path == src_ep.node_path && t.port_name == src_ep.port_name)
                    })
                    .map(|target| {
                        let compat = Self::port_wire_compatibility(rel_kw, src_ep, &target);
                        (target, compat)
                    });
                let preview = WireDraft {
                    source: src_ep.clone(),
                    current_world: world_ptr,
                    hovered_target: hovered,
                    rel_keyword: rel_kw,
                };
                self.paint_wire_draft(clipped, &preview, origin);
            }
        }
        if let InteractionMode::HandleDrag(ref hdrag) = self.mode {
            self.paint_handle_drag(clipped, hdrag, origin);
        }
        if let Some(ref pick) = self.rel_pick {
            if let (Some(src_node), Some(ptr)) = (
                layout.nodes.get(&pick.source_path.canonical_key()),
                hover_pos,
            ) {
                let start = self.world_to_screen(
                    Pos2::new(
                        src_node.rect.x + src_node.rect.w * 0.5,
                        src_node.rect.y + src_node.rect.h * 0.5,
                    ),
                    origin,
                );
                let col = Color32::from_rgb(130, 215, 255);
                paint_dashed_line(clipped, start, ptr, Stroke::new(2.0, col));
                paint_arrowhead(clipped, start, ptr, col);
                clipped.text(
                    ptr + Vec2::new(10.0, -10.0),
                    Align2::LEFT_BOTTOM,
                    format!("Click target for {} (Esc to cancel)", pick.rel_label),
                    FontId::monospace(11.0),
                    col,
                );
            }
        }

        // Remote collaborator node selection rings + live world cursors
        for peer in remote_presences {
            let [r, g, b] = if peer.color_rgb == [0, 0, 0] {
                syssur_collab::color_for_user_id(&peer.user_id)
            } else {
                peer.color_rgb
            };
            let peer_col = Color32::from_rgb(r, g, b);

            if let Some(ref sel_key) = peer.selected_instance {
                if let Some(node) = layout.nodes.get(sel_key) {
                    let srect = Rect::from_min_size(
                        self.world_to_screen(Pos2::new(node.rect.x, node.rect.y), origin),
                        Vec2::new(node.rect.w * self.zoom, node.rect.h * self.zoom),
                    )
                    .expand(3.0);
                    clipped.rect_stroke(
                        srect,
                        4.0,
                        Stroke::new(2.2, peer_col),
                        StrokeKind::Outside,
                    );
                    let tag_pos = srect.right_top() + Vec2::new(0.0, -2.0);
                    let galley = clipped.layout_no_wrap(
                        peer.display_name.clone(),
                        FontId::proportional(10.5),
                        Color32::from_rgb(16, 20, 26),
                    );
                    let pill_rect = Rect::from_min_size(
                        tag_pos - Vec2::new(galley.size().x + 10.0, galley.size().y + 4.0),
                        galley.size() + Vec2::new(10.0, 4.0),
                    );
                    clipped.rect_filled(pill_rect, 3.0, peer_col);
                    clipped.galley(
                        pill_rect.min + Vec2::new(5.0, 2.0),
                        galley,
                        Color32::from_rgb(16, 20, 26),
                    );
                }
            }

            if !view_title.is_empty() && peer.active_view.as_deref() == Some(view_title) {
                if let Some([wx, wy]) = peer.cursor_world {
                    let tip = self.world_to_screen(Pos2::new(wx as f32, wy as f32), origin);
                    if avail.expand(20.0).contains(tip) {
                        clipped.add(egui::Shape::convex_polygon(
                            vec![tip, tip + Vec2::new(11.0, 4.5), tip + Vec2::new(4.5, 11.0)],
                            peer_col,
                            Stroke::new(1.0, Color32::from_rgb(16, 20, 26)),
                        ));
                        let galley = clipped.layout_no_wrap(
                            peer.display_name.clone(),
                            FontId::proportional(10.5),
                            Color32::from_rgb(16, 20, 26),
                        );
                        let pill_rect = Rect::from_min_size(
                            tip + Vec2::new(10.0, 10.0),
                            galley.size() + Vec2::new(10.0, 4.0),
                        );
                        clipped.rect_filled(pill_rect, 3.0, peer_col);
                        clipped.galley(
                            pill_rect.min + Vec2::new(5.0, 2.0),
                            galley,
                            Color32::from_rgb(16, 20, 26),
                        );
                    }
                }
            }
        }

        // Live SysML v2 behavioral animation overlay (active performances, visited trace, breakpoints, fired edges)
        if let Some(anim) = frame.sim_animation.filter(|a| a.active) {
            let active_stroke = Stroke::new(2.8, Color32::from_rgb(48, 214, 136));
            let active_fill = Color32::from_rgba_unmultiplied(48, 214, 136, 36);
            let visited_stroke =
                Stroke::new(1.5, Color32::from_rgba_unmultiplied(76, 175, 255, 160));
            let edge_stroke = Stroke::new(2.6, Color32::from_rgb(255, 196, 64));

            // Highlight recently fired edges/transitions/messages
            for edge in &layout.edges {
                let fired = anim.recent_edges.iter().any(|(s, d)| {
                    let s_tail = s.rsplit("::").next().unwrap_or(s);
                    let d_tail = d.rsplit("::").next().unwrap_or(d);
                    edge.canonical_key.contains(s_tail) && edge.canonical_key.contains(d_tail)
                });
                if fired && edge.waypoints.len() >= 2 {
                    let pts: Vec<Pos2> = edge
                        .waypoints
                        .iter()
                        .map(|w| self.world_to_screen(Pos2::new(w.x, w.y), origin))
                        .collect();
                    for seg in pts.windows(2) {
                        clipped.line_segment([seg[0], seg[1]], edge_stroke);
                    }
                }
            }

            // Highlight active / visited nodes, live badges, and breakpoints
            for &node in visible_nodes {
                let key = node.path.canonical_key();
                let tail = key.rsplit("::").next().unwrap_or(&key);
                let srect = Rect::from_min_size(
                    self.world_to_screen(Pos2::new(node.rect.x, node.rect.y), origin),
                    Vec2::new(node.rect.w * self.zoom, node.rect.h * self.zoom),
                );
                let is_active = anim
                    .active_nodes
                    .iter()
                    .any(|id| id.as_str() == key || id.short_name() == tail);
                let is_visited = anim
                    .visited_nodes
                    .iter()
                    .any(|id| id.as_str() == key || id.short_name() == tail);
                let has_bp = anim
                    .breakpoints
                    .iter()
                    .any(|id| id.as_str() == key || id.short_name() == tail);

                if is_active {
                    let halo = srect.expand(4.0);
                    clipped.rect_filled(halo, CornerRadius::same(7), active_fill);
                    clipped.rect_stroke(
                        halo,
                        CornerRadius::same(7),
                        active_stroke,
                        StrokeKind::Outside,
                    );
                    let badge = anim
                        .live_badges
                        .iter()
                        .find(|(id, _)| id.as_str() == key || id.short_name() == tail)
                        .map(|(_, b)| b.as_str())
                        .unwrap_or("ACTIVE");
                    let gal = clipped.layout_no_wrap(
                        badge.to_string(),
                        FontId::proportional(10.0),
                        Color32::from_rgb(16, 20, 26),
                    );
                    let pill = Rect::from_min_size(
                        Pos2::new(srect.left(), srect.top() - gal.size().y - 6.0),
                        gal.size() + Vec2::new(8.0, 3.0),
                    );
                    clipped.rect_filled(pill, 3.0, Color32::from_rgb(48, 214, 136));
                    clipped.galley(
                        pill.min + Vec2::new(4.0, 1.5),
                        gal,
                        Color32::from_rgb(16, 20, 26),
                    );
                } else if is_visited {
                    clipped.rect_stroke(
                        srect.expand(2.0),
                        CornerRadius::same(5),
                        visited_stroke,
                        StrokeKind::Outside,
                    );
                }

                if has_bp {
                    clipped.circle_filled(
                        Pos2::new(srect.right() - 4.0, srect.top() + 4.0),
                        5.5,
                        Color32::from_rgb(235, 64, 80),
                    );
                }
            }
        }

        // Top-center unobtrusive banner ONLY during active wiring, tool placement, or multi-select
        let active_banner = if let Some((ref src_ep, rel_kw)) = self.wire_armed_port {
            let kind_str = rel_kw.unwrap_or("connect");
            Some(format!(
                "Wiring ({kind_str}) {}.{}: click target port · Esc",
                src_ep.node_label, src_ep.port_name
            ))
        } else if let Some(ref pick) = self.rel_pick {
            Some(format!("{} · Esc", pick.rel_label))
        } else if let Some(t) = active_tool {
            Some(format!("{} · Esc", t.label))
        } else if self.multi_selection_count() > 1 {
            Some(format!("{} selected · Esc", self.multi_selection_count()))
        } else {
            None
        };
        if let Some(banner) = active_banner {
            let font = FontId::proportional(11.5);
            let galley = clipped.layout_no_wrap(banner, font, palette.text_primary);
            let center_top = Pos2::new(avail.center().x, avail.top() + 18.0);
            let pill = Rect::from_center_size(center_top, galley.size() + Vec2::new(18.0, 8.0));
            clipped.rect_filled(
                pill,
                CornerRadius::same(7),
                palette.modal_bg.gamma_multiply(0.94),
            );
            clipped.rect_stroke(
                pill,
                CornerRadius::same(7),
                Stroke::new(1.0, palette.accent),
                StrokeKind::Inside,
            );
            clipped.galley(
                Pos2::new(pill.left() + 9.0, pill.center().y - galley.size().y * 0.5),
                galley,
                palette.text_primary,
            );
        }
    }

    pub(super) fn paint_selection_handles(
        &self,
        painter: &egui::Painter,
        node: &PositionedNode,
        origin: Pos2,
    ) {
        if Self::is_resizable_shape(node.shape) {
            for (_, corner_pos) in self.resize_handle_positions(node, origin) {
                let hrect = Rect::from_center_size(corner_pos, Vec2::splat(7.0));
                painter.rect_filled(hrect, 1.5, Color32::from_rgb(235, 245, 255));
                painter.rect_stroke(
                    hrect,
                    1.5,
                    Stroke::new(1.3, Color32::from_rgb(70, 155, 235)),
                    StrokeKind::Outside,
                );
            }
        }
        let handles = self.selection_handle_positions(node, origin);
        let dirs = [
            Vec2::new(0.0, -1.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(0.0, 1.0),
            Vec2::new(-1.0, 0.0),
        ];
        for (pos, dir) in handles.iter().zip(dirs.iter()) {
            painter.circle_filled(*pos, 6.0, Color32::from_rgb(45, 56, 72));
            painter.circle_stroke(
                *pos,
                6.0,
                Stroke::new(1.2, Color32::from_rgb(110, 200, 245)),
            );
            let tip = *pos + *dir * 3.5;
            let perp = Vec2::new(-dir.y, dir.x);
            let left = *pos - *dir * 2.0 + perp * 2.5;
            let right = *pos - *dir * 2.0 - perp * 2.5;
            painter.line_segment(
                [left, tip],
                Stroke::new(1.3, Color32::from_rgb(200, 235, 255)),
            );
            painter.line_segment(
                [right, tip],
                Stroke::new(1.3, Color32::from_rgb(200, 235, 255)),
            );
        }
    }

    pub(super) fn paint_wire_draft(
        &self,
        painter: &egui::Painter,
        draft: &WireDraft,
        origin: Pos2,
    ) {
        let start = self.world_to_screen(draft.source.world_pos, origin);
        let rel_prefix = draft
            .rel_keyword
            .map(|kw| format!("[{kw}] "))
            .unwrap_or_default();
        let (end_world, color, hint) = match &draft.hovered_target {
            Some((target, PortCompatibility::Compatible)) => {
                let st = draft.source.port_type.as_deref().unwrap_or("Port");
                let tt = target.port_type.as_deref().unwrap_or("Port");
                (
                    target.world_pos,
                    Color32::from_rgb(85, 220, 130),
                    format!("{rel_prefix}Compatible: {st} -> {tt}"),
                )
            }
            Some((
                target,
                PortCompatibility::DirectionMismatch {
                    source_dir,
                    target_dir,
                },
            )) => (
                target.world_pos,
                Color32::from_rgb(245, 180, 70),
                format!("Direction mismatch: {source_dir:?} -> {target_dir:?} (use ~)"),
            ),
            Some((
                target,
                PortCompatibility::TypeMismatch {
                    source_type,
                    target_type,
                },
            )) => (
                target.world_pos,
                Color32::from_rgb(245, 90, 90),
                format!("Type mismatch: {source_type} != {target_type}"),
            ),
            None => (
                draft.current_world,
                Color32::from_rgb(130, 195, 255),
                format!(
                    "Wiring from {}.{}...",
                    draft.source.node_label, draft.source.port_name
                ),
            ),
        };
        let end = self.world_to_screen(end_world, origin);
        let mid_x = (start.x + end.x) * 0.5;
        let pts = [
            start,
            Pos2::new(mid_x, start.y),
            Pos2::new(mid_x, end.y),
            end,
        ];
        for seg in pts.windows(2) {
            painter.line_segment([seg[0], seg[1]], Stroke::new(2.2, color));
        }
        if draft.hovered_target.is_some() {
            painter.circle_stroke(end, 10.0, Stroke::new(2.2, color));
        }
        painter.text(
            end + Vec2::new(12.0, -12.0),
            Align2::LEFT_BOTTOM,
            hint,
            FontId::monospace(11.0),
            color,
        );
    }

    pub(super) fn paint_handle_drag(
        &self,
        painter: &egui::Painter,
        drag: &NodeHandleDrag,
        origin: Pos2,
    ) {
        let start = self.world_to_screen(drag.start_world, origin);
        let (end_world, color, hint) = match &drag.hovered_target {
            Some((_, lbl, _, pos)) => (
                *pos,
                Color32::from_rgb(90, 220, 150),
                format!("Link {} -> {}", drag.source_label, lbl),
            ),
            None => (
                drag.current_world,
                Color32::from_rgb(135, 195, 255),
                format!("Connecting from {}...", drag.source_label),
            ),
        };
        let end = self.world_to_screen(end_world, origin);
        paint_dashed_line(painter, start, end, Stroke::new(2.0, color));
        paint_arrowhead(painter, start, end, color);
        painter.text(
            end + Vec2::new(10.0, -10.0),
            Align2::LEFT_BOTTOM,
            hint,
            FontId::monospace(11.0),
            color,
        );
    }
}
