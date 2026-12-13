//! Interactive IEC 61025 Fault Tree Analysis (FTA) vector canvas rendered via `egui::Painter`.

use crate::ui::theme::ThemePalette;
use egui::{Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use syssur_lang::safety::AsilLevel;
use syssur_lang::safety_analysis::{FtaGateKind, FtaNode, FtaNodeKind, FtaTree};
use syssur_model::ElementId;

#[derive(Clone, Debug)]
pub(crate) struct FtaCanvasState {
    pub(crate) zoom: f32,
    pub(crate) pan: Vec2,
    pub(crate) initialized_for_tree: Option<String>,
}

impl Default for FtaCanvasState {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan: Vec2::new(24.0, 24.0),
            initialized_for_tree: None,
        }
    }
}

struct PlacedNode<'a> {
    node: &'a FtaNode,
    world_pos: Pos2,
    parent_world: Option<Pos2>,
}

const LEAF_SLOT_W: f32 = 178.0;
const LEVEL_STEP_Y: f32 = 114.0;

fn subtree_width(node: &FtaNode) -> f32 {
    if node.children.is_empty() {
        LEAF_SLOT_W
    } else {
        let sum: f32 = node.children.iter().map(subtree_width).sum();
        sum.max(LEAF_SLOT_W)
    }
}

fn layout_tree<'a>(
    node: &'a FtaNode,
    left: f32,
    depth: usize,
    parent: Option<Pos2>,
    out: &mut Vec<PlacedNode<'a>>,
) {
    let w = subtree_width(node);
    let cx = left + w * 0.5;
    let cy = 48.0 + (depth as f32) * LEVEL_STEP_Y;
    let pos = Pos2::new(cx, cy);
    out.push(PlacedNode {
        node,
        world_pos: pos,
        parent_world: parent,
    });

    let children_w: f32 = node.children.iter().map(subtree_width).sum();
    let mut cursor = left + (w - children_w) * 0.5;
    for ch in &node.children {
        let cw = subtree_width(ch);
        layout_tree(ch, cursor, depth + 1, Some(pos), out);
        cursor += cw;
    }
}

fn asil_accent(lvl: Option<AsilLevel>, default_col: Color32) -> Color32 {
    match lvl {
        Some(a) => {
            let [r, g, b] = a.badge_rgb();
            Color32::from_rgb(r, g, b)
        }
        None => default_col,
    }
}

/// Renders an interactive FTA diagram and returns the clicked node's `ElementId`, if any.
pub(crate) fn show_fta_canvas(
    ui: &mut Ui,
    tree: &FtaTree,
    state: &mut FtaCanvasState,
) -> Option<ElementId> {
    let palette = ThemePalette::from_visuals(ui.visuals());
    let mut placed = Vec::new();
    let tree_w = subtree_width(&tree.root).max(400.0);
    layout_tree(&tree.root, 0.0, 0, None, &mut placed);
    let max_y = placed
        .iter()
        .map(|p| p.world_pos.y)
        .fold(160.0f32, f32::max)
        + 68.0;

    let tree_key = tree.top_event_id.as_str().to_string();
    let avail = ui.available_size();
    let desired = Vec2::new(avail.x.max(360.0), avail.y.clamp(280.0, 520.0));
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click_and_drag());

    if state.initialized_for_tree.as_deref() != Some(tree_key.as_str()) {
        let fit_x = (rect.width() - 32.0) / tree_w.max(1.0);
        let fit_y = (rect.height() - 32.0) / max_y.max(1.0);
        state.zoom = fit_x.min(fit_y).clamp(0.45, 1.15);
        state.pan = Vec2::new(
            (rect.width() - tree_w * state.zoom) * 0.5,
            18.0,
        );
        state.initialized_for_tree = Some(tree_key);
    }

    if response.dragged() {
        state.pan += response.drag_delta();
    }
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.1 {
            let factor = (1.0 + scroll * 0.0015).clamp(0.85, 1.15);
            let old_zoom = state.zoom;
            let new_zoom = (old_zoom * factor).clamp(0.3, 2.2);
            if let Some(pointer) = response.hover_pos() {
                let local = pointer - rect.min;
                let world = (local - state.pan) / old_zoom;
                state.zoom = new_zoom;
                state.pan = local - world * new_zoom;
            } else {
                state.zoom = new_zoom;
            }
        }
    }

    let to_screen = |wp: Pos2| -> Pos2 { rect.min + state.pan + wp.to_vec2() * state.zoom };
    let z = state.zoom;

    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(6), palette.canvas_bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0, palette.border_hairline),
        egui::StrokeKind::Inside,
    );

    let line_stroke = Stroke::new((1.5 * z).max(1.0), palette.text_muted.gamma_multiply(0.75));
    for p in &placed {
        if let Some(parent_wp) = p.parent_world {
            let p1 = to_screen(Pos2::new(parent_wp.x, parent_wp.y + 20.0));
            let p2 = to_screen(Pos2::new(p.world_pos.x, p.world_pos.y - 20.0));
            let mid_y = (p1.y + p2.y) * 0.5;
            painter.line_segment([p1, Pos2::new(p1.x, mid_y)], line_stroke);
            painter.line_segment(
                [Pos2::new(p1.x, mid_y), Pos2::new(p2.x, mid_y)],
                line_stroke,
            );
            painter.line_segment([Pos2::new(p2.x, mid_y), p2], line_stroke);
        }
    }

    let mut clicked_elem: Option<ElementId> = None;
    let click_pos = response.clicked().then(|| response.interact_pointer_pos()).flatten();

    for p in &placed {
        let sp = to_screen(p.world_pos);
        let accent = asil_accent(p.node.asil, palette.accent);
        let hit_rect = match p.node.kind {
            FtaNodeKind::TopEvent => {
                let box_sz = Vec2::new(158.0 * z, 40.0 * z);
                let nrect = Rect::from_center_size(sp, box_sz);
                painter.rect_filled(nrect, CornerRadius::same(5), palette.elevated_bg);
                painter.rect_stroke(
                    nrect,
                    CornerRadius::same(5),
                    Stroke::new((2.0 * z).max(1.2), accent),
                    egui::StrokeKind::Inside,
                );
                let title: String = p.node.label.chars().take(24).collect();
                painter.text(
                    Pos2::new(sp.x, sp.y - 6.0 * z),
                    egui::Align2::CENTER_CENTER,
                    title,
                    FontId::proportional((11.0 * z).clamp(8.0, 16.0)),
                    palette.text_primary,
                );
                if let Some(fit) = p.node.residual_fit {
                    painter.text(
                        Pos2::new(sp.x, sp.y + 9.0 * z),
                        egui::Align2::CENTER_CENTER,
                        format!("PMHF: {fit:.2} FIT"),
                        FontId::proportional((9.5 * z).clamp(7.0, 14.0)),
                        palette.text_muted,
                    );
                }
                nrect
            }
            FtaNodeKind::Gate(FtaGateKind::And) => {
                let hw = 22.0 * z;
                let hh = 20.0 * z;
                let mut pts = Vec::with_capacity(14);
                pts.push(Pos2::new(sp.x - hw, sp.y + hh));
                pts.push(Pos2::new(sp.x - hw, sp.y));
                for i in 0..=10 {
                    let ang = std::f32::consts::PI * (1.0 - (i as f32) / 10.0);
                    pts.push(Pos2::new(
                        sp.x + hw * ang.cos(),
                        sp.y - hh * 0.85 * ang.sin(),
                    ));
                }
                pts.push(Pos2::new(sp.x + hw, sp.y + hh));
                let gate_col = Color32::from_rgb(76, 158, 255);
                painter.add(egui::Shape::convex_polygon(
                    pts,
                    palette.elevated_bg,
                    Stroke::new((1.8 * z).max(1.1), gate_col),
                ));
                painter.text(
                    Pos2::new(sp.x, sp.y + 4.0 * z),
                    egui::Align2::CENTER_CENTER,
                    "AND",
                    FontId::proportional((10.5 * z).clamp(7.5, 15.0)),
                    gate_col,
                );
                let sub: String = p.node.label.chars().take(24).collect();
                painter.text(
                    Pos2::new(sp.x, sp.y + hh + 9.0 * z),
                    egui::Align2::CENTER_CENTER,
                    sub,
                    FontId::proportional((9.0 * z).clamp(7.0, 13.0)),
                    palette.text_muted,
                );
                Rect::from_center_size(sp, Vec2::new(hw * 2.2, hh * 2.4))
            }
            FtaNodeKind::Gate(FtaGateKind::Or) => {
                let hw = 22.0 * z;
                let hh = 20.0 * z;
                let pts = vec![
                    Pos2::new(sp.x - hw, sp.y + hh),
                    Pos2::new(sp.x - hw * 0.9, sp.y - hh * 0.35),
                    Pos2::new(sp.x, sp.y - hh),
                    Pos2::new(sp.x + hw * 0.9, sp.y - hh * 0.35),
                    Pos2::new(sp.x + hw, sp.y + hh),
                    Pos2::new(sp.x, sp.y + hh * 0.45),
                ];
                let gate_col = Color32::from_rgb(198, 140, 255);
                painter.add(egui::Shape::closed_line(
                    pts,
                    Stroke::new((1.8 * z).max(1.1), gate_col),
                ));
                painter.text(
                    Pos2::new(sp.x, sp.y + 1.0 * z),
                    egui::Align2::CENTER_CENTER,
                    "OR",
                    FontId::proportional((10.5 * z).clamp(7.5, 15.0)),
                    gate_col,
                );
                let sub: String = p.node.label.chars().take(24).collect();
                painter.text(
                    Pos2::new(sp.x, sp.y + hh + 9.0 * z),
                    egui::Align2::CENTER_CENTER,
                    sub,
                    FontId::proportional((9.0 * z).clamp(7.0, 13.0)),
                    palette.text_muted,
                );
                Rect::from_center_size(sp, Vec2::new(hw * 2.2, hh * 2.4))
            }
            FtaNodeKind::BasicEvent => {
                let rad = (18.0 * z).max(6.0);
                painter.circle_filled(sp, rad, palette.elevated_bg);
                painter.circle_stroke(sp, rad, Stroke::new((1.8 * z).max(1.1), accent));
                if let Some(a) = p.node.asil {
                    painter.text(
                        sp,
                        egui::Align2::CENTER_CENTER,
                        a.letter(),
                        FontId::proportional((10.5 * z).clamp(7.5, 14.0)),
                        accent,
                    );
                }
                let lbl: String = p.node.label.chars().take(24).collect();
                painter.text(
                    Pos2::new(sp.x, sp.y + rad + 10.0 * z),
                    egui::Align2::CENTER_CENTER,
                    lbl,
                    FontId::proportional((9.5 * z).clamp(7.0, 14.0)),
                    palette.text_primary,
                );
                if let Some(fit) = p.node.residual_fit {
                    let dc_str = p
                        .node
                        .diagnostic_coverage
                        .map_or(String::new(), |d| format!(" · DC {:.0}%", d * 100.0));
                    painter.text(
                        Pos2::new(sp.x, sp.y + rad + 22.0 * z),
                        egui::Align2::CENTER_CENTER,
                        format!("{fit:.2} FIT{dc_str}"),
                        FontId::proportional((8.5 * z).clamp(6.5, 12.5)),
                        palette.text_muted,
                    );
                }
                Rect::from_center_size(sp, Vec2::new(rad * 2.6, rad * 2.6))
            }
        };

        if let Some(cp) = click_pos {
            if hit_rect.contains(cp) {
                if let Some(ref eid) = p.node.element_id {
                    clicked_elem = Some(eid.clone());
                }
            }
        }
    }

    // Small overlay zoom / fit controls in top-right corner of the canvas.
    let hud_rect = Rect::from_min_size(
        Pos2::new(rect.right() - 126.0, rect.top() + 8.0),
        Vec2::new(118.0, 26.0),
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(hud_rect), |ui| {
        ui.horizontal(|ui| {
            if ui.small_button("Fit").clicked() {
                state.initialized_for_tree = None;
            }
            if ui.small_button("−").clicked() {
                state.zoom = (state.zoom / 1.15).clamp(0.3, 2.2);
            }
            if ui.small_button("+").clicked() {
                state.zoom = (state.zoom * 1.15).clamp(0.3, 2.2);
            }
        });
    });

    clicked_elem
}
