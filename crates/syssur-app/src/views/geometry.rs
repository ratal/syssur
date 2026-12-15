//! Standard `GeometryView` (`<gev>` — Chapter 9 §9.2.20 & §9.7 `Geometry` Domain Library):
//! Interactive 2D/3D painter viewport visualizing `ShapeItems` (`Box`, `Cylinder`, `Cone`,
//! `Sphere`) and `SpatialItems`, with isometric/orthographic presets, drag-to-orbit, and click-to-select.

use super::{view_filter_for_scope, ViewScope};
use egui::{Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};
use syssur_model::{DefinitionGraph, ElementId, GeometryItem, ShapeKind, ViewFilter};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum GeometryProjection {
    #[default]
    Isometric,
    TopXY,
    FrontXZ,
    SideYZ,
}

#[derive(Clone, Debug)]
pub(crate) struct GeometryViewState {
    pub(crate) projection: GeometryProjection,
    pub(crate) wireframe: bool,
    pub(crate) yaw: f32,
    pub(crate) pitch: f32,
    pub(crate) zoom: f32,
    pub(crate) show_placeholders: bool,
}

impl Default for GeometryViewState {
    fn default() -> Self {
        Self {
            projection: GeometryProjection::Isometric,
            wireframe: false,
            yaw: 0.65,
            pitch: 0.45,
            zoom: 1.0,
            show_placeholders: true,
        }
    }
}

fn scope_matches_geom(
    scope: &ViewScope,
    filter: Option<&ViewFilter>,
    id: &ElementId,
    owner: &ElementId,
) -> bool {
    match scope {
        ViewScope::SysmlView(_) => {
            filter.is_none_or(|f| f.matches_element(id) || f.matches_element(owner))
        }
        ViewScope::AdHocRoot(root_id) => {
            id == root_id
                || owner == root_id
                || id.as_str().starts_with(&format!("{}::", root_id.as_str()))
                || owner
                    .as_str()
                    .starts_with(&format!("{}::", root_id.as_str()))
        }
    }
}

pub(crate) fn collect_visible_geometry(
    graph: &DefinitionGraph,
    scope: &ViewScope,
) -> Vec<GeometryItem> {
    let filter = view_filter_for_scope(graph, scope);
    let mut items: Vec<GeometryItem> = graph
        .geometry_items
        .values()
        .filter(|g| scope_matches_geom(scope, filter.as_ref(), &g.id, &g.owner_id))
        .cloned()
        .collect();
    if items.is_empty() && !graph.geometry_items.is_empty() {
        items = graph.geometry_items.values().cloned().collect();
    }
    items
}

fn project_pt(p: [f32; 3], yaw: f32, pitch: f32) -> (f32, f32, f32) {
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    let rx = p[0] * cy - p[1] * sy;
    let ry = p[0] * sy + p[1] * cy;
    let rz = p[2];
    let sx = rx;
    let sy_screen = -(rz * cp - ry * sp);
    let depth = ry * cp + rz * sp;
    (sx, sy_screen, depth)
}

fn shape_color(kind: ShapeKind) -> Color32 {
    match kind {
        ShapeKind::Box => Color32::from_rgb(95, 165, 235),
        ShapeKind::Cylinder => Color32::from_rgb(115, 210, 170),
        ShapeKind::Cone => Color32::from_rgb(235, 185, 95),
        ShapeKind::Sphere => Color32::from_rgb(215, 135, 230),
        ShapeKind::SpatialItem => Color32::from_rgb(160, 180, 210),
    }
}

pub(crate) fn show_geometry_view(
    ui: &mut Ui,
    graph: &DefinitionGraph,
    scope: &ViewScope,
    state: &mut GeometryViewState,
) -> Option<ElementId> {
    let mut selected_element = None;

    ui.horizontal(|ui| {
        ui.label(RichText::new("GeometryView <gev>").strong());
        ui.separator();
        for (proj, lbl) in [
            (GeometryProjection::Isometric, "Isometric"),
            (GeometryProjection::TopXY, "Top (XY)"),
            (GeometryProjection::FrontXZ, "Front (XZ)"),
            (GeometryProjection::SideYZ, "Side (YZ)"),
        ] {
            if ui.selectable_label(state.projection == proj, lbl).clicked() {
                state.projection = proj;
                match proj {
                    GeometryProjection::Isometric => {
                        state.yaw = 0.65;
                        state.pitch = 0.45;
                    }
                    GeometryProjection::TopXY => {
                        state.yaw = 0.0;
                        state.pitch = std::f32::consts::FRAC_PI_2 - 0.01;
                    }
                    GeometryProjection::FrontXZ => {
                        state.yaw = 0.0;
                        state.pitch = 0.0;
                    }
                    GeometryProjection::SideYZ => {
                        state.yaw = std::f32::consts::FRAC_PI_2;
                        state.pitch = 0.0;
                    }
                }
            }
        }
        ui.separator();
        ui.checkbox(&mut state.wireframe, "Wireframe");
        ui.checkbox(&mut state.show_placeholders, "Placeholders");
        if ui.button("Reset Camera").clicked() {
            *state = GeometryViewState::default();
        }
    });
    ui.separator();

    let mut items = collect_visible_geometry(graph, scope);
    if items.is_empty() && state.show_placeholders {
        // Synthesize lightweight spatial placeholder envelopes from exposed top-level parts or part defs.
        for (idx, pu) in graph.top_level_parts.values().take(6).enumerate() {
            let x_um = (idx as i64 % 3) * 1_800_000;
            let y_um = (idx as i64 / 3) * 1_800_000;
            items.push(GeometryItem {
                id: pu.id.clone(),
                owner_id: pu.id.clone(),
                name: format!("{} (envelope)", pu.name),
                shape_kind: ShapeKind::Box,
                length_um: Some(1_200_000),
                width_um: Some(900_000),
                height_um: Some(800_000),
                radius_um: None,
                position_um: [x_um, y_um, 0],
                raw_dimensions: Default::default(),
                span: pu.span.clone(),
            });
        }
    }

    let avail = ui.available_size();
    let (resp, painter) = ui.allocate_painter(
        Vec2::new(avail.x.max(200.0), avail.y.max(200.0)),
        Sense::click_and_drag(),
    );
    let rect = resp.rect;
    painter.rect_filled(rect, 0.0, Color32::from_rgb(20, 24, 32));

    if resp.dragged() {
        let d = resp.drag_delta();
        state.yaw += d.x * 0.01;
        state.pitch = (state.pitch + d.y * 0.01).clamp(-1.5, 1.5);
    }
    let scroll_y = ui.input(|i| i.smooth_scroll_delta.y);
    if rect.contains(ui.input(|i| i.pointer.hover_pos().unwrap_or_default()))
        && scroll_y.abs() > 0.1
    {
        state.zoom = (state.zoom * (1.0 + scroll_y * 0.002)).clamp(0.2, 8.0);
    }

    if items.is_empty() {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "No ShapeItems / SpatialItems found in scope.",
            FontId::proportional(14.0),
            Color32::from_gray(165),
        );
        return None;
    }

    let mut max_span = 0.5f32;
    for it in &items {
        let lx = it.length_m().unwrap_or(1.0) as f32;
        let wy = it
            .width_m()
            .unwrap_or(it.radius_m().map(|r| r * 2.0).unwrap_or(1.0)) as f32;
        let hz = it
            .height_m()
            .unwrap_or(it.radius_m().map(|r| r * 2.0).unwrap_or(1.0)) as f32;
        let p = it.position_m();
        max_span = max_span
            .max((p[0] as f32).abs() + lx)
            .max((p[1] as f32).abs() + wy)
            .max((p[2] as f32).abs() + hz);
    }
    let scale = (rect.width().min(rect.height()) * 0.42 / max_span) * state.zoom;
    let center = rect.center();

    let to_screen = |pt: [f32; 3]| -> (Pos2, f32) {
        let (sx, sy, depth) = project_pt(pt, state.yaw, state.pitch);
        (
            Pos2::new(center.x + sx * scale, center.y + sy * scale),
            depth,
        )
    };

    // Sort shapes back-to-front by center depth
    let mut indexed: Vec<(f32, usize)> = items
        .iter()
        .enumerate()
        .map(|(i, it)| {
            let p = it.position_m();
            let (_, _, depth) = project_pt(
                [p[0] as f32, p[1] as f32, p[2] as f32],
                state.yaw,
                state.pitch,
            );
            (depth, i)
        })
        .collect();
    indexed.sort_by(|a, b| a.0.total_cmp(&b.0));

    let click_pos = if resp.clicked() {
        resp.interact_pointer_pos()
    } else {
        None
    };

    for (_, idx) in indexed {
        let it = &items[idx];
        let p = it.position_m();
        let px = p[0] as f32;
        let py = p[1] as f32;
        let pz = p[2] as f32;
        let hx = (it.length_m().unwrap_or(1.0) as f32) * 0.5;
        let hy = (it
            .width_m()
            .unwrap_or(it.radius_m().map(|r| r * 2.0).unwrap_or(1.0)) as f32)
            * 0.5;
        let hz = (it
            .height_m()
            .unwrap_or(it.radius_m().map(|r| r * 2.0).unwrap_or(1.0)) as f32)
            * 0.5;
        let base_col = shape_color(it.shape_kind);

        let verts = [
            [px - hx, py - hy, pz - hz],
            [px + hx, py - hy, pz - hz],
            [px + hx, py + hy, pz - hz],
            [px - hx, py + hy, pz - hz],
            [px - hx, py - hy, pz + hz],
            [px + hx, py - hy, pz + hz],
            [px + hx, py + hy, pz + hz],
            [px - hx, py + hy, pz + hz],
        ];
        let proj: Vec<(Pos2, f32)> = verts.iter().map(|&v| to_screen(v)).collect();

        if it.shape_kind == ShapeKind::Sphere {
            let (c2, _) = to_screen([px, py, pz]);
            let r_px = (hx.max(hy).max(hz) * scale).max(12.0);
            if !state.wireframe {
                painter.circle_filled(
                    c2,
                    r_px,
                    Color32::from_rgba_unmultiplied(base_col.r(), base_col.g(), base_col.b(), 65),
                );
            }
            painter.circle_stroke(c2, r_px, Stroke::new(1.8, base_col));
        } else {
            let faces: [[usize; 4]; 6] = [
                [0, 1, 2, 3],
                [4, 5, 6, 7],
                [0, 1, 5, 4],
                [2, 3, 7, 6],
                [1, 2, 6, 5],
                [3, 0, 4, 7],
            ];
            let mut face_order: Vec<(f32, [usize; 4])> = faces
                .into_iter()
                .map(|f| {
                    let avg_d = (proj[f[0]].1 + proj[f[1]].1 + proj[f[2]].1 + proj[f[3]].1) * 0.25;
                    (avg_d, f)
                })
                .collect();
            face_order.sort_by(|a, b| a.0.total_cmp(&b.0));

            for (fi, (_, f)) in face_order.iter().enumerate() {
                let pts = vec![proj[f[0]].0, proj[f[1]].0, proj[f[2]].0, proj[f[3]].0];
                if !state.wireframe {
                    let alpha = (35 + fi * 12).min(95) as u8;
                    painter.add(egui::Shape::convex_polygon(
                        pts.clone(),
                        Color32::from_rgba_unmultiplied(
                            base_col.r(),
                            base_col.g(),
                            base_col.b(),
                            alpha,
                        ),
                        Stroke::new(1.3, base_col),
                    ));
                } else {
                    for k in 0..4 {
                        painter
                            .line_segment([pts[k], pts[(k + 1) % 4]], Stroke::new(1.3, base_col));
                    }
                }
            }
        }

        let (min_x, max_x, min_y, max_y) = proj.iter().fold(
            (
                f32::INFINITY,
                f32::NEG_INFINITY,
                f32::INFINITY,
                f32::NEG_INFINITY,
            ),
            |(ax, bx, ay, by), (p2, _)| (ax.min(p2.x), bx.max(p2.x), ay.min(p2.y), by.max(p2.y)),
        );
        let hit_rect = Rect::from_min_max(Pos2::new(min_x, min_y), Pos2::new(max_x, max_y));
        if let Some(cp) = click_pos {
            if hit_rect.contains(cp) {
                selected_element = Some(it.owner_id.clone());
            }
        }

        let dims_lbl = match (it.length_m(), it.width_m(), it.height_m()) {
            (Some(l), Some(w), Some(h)) => format!("{} ({l:.2}×{w:.2}×{h:.2} m)", it.name),
            _ => it.name.clone(),
        };
        let top_c = Pos2::new(hit_rect.center().x, hit_rect.top() - 6.0);
        painter.text(
            top_c,
            Align2::CENTER_BOTTOM,
            dims_lbl,
            FontId::proportional(12.0),
            Color32::from_gray(235),
        );
    }

    // Draw XYZ orientation triad in bottom-left corner
    let triad_origin = Pos2::new(rect.left() + 42.0, rect.bottom() - 42.0);
    for (vec, col, lbl) in [
        ([1.0, 0.0, 0.0], Color32::from_rgb(240, 100, 100), "X"),
        ([0.0, 1.0, 0.0], Color32::from_rgb(100, 225, 130), "Y"),
        ([0.0, 0.0, 1.0], Color32::from_rgb(110, 175, 250), "Z"),
    ] {
        let (dx, dy, _) = project_pt(vec, state.yaw, state.pitch);
        let tip = Pos2::new(triad_origin.x + dx * 24.0, triad_origin.y + dy * 24.0);
        painter.line_segment([triad_origin, tip], Stroke::new(2.0, col));
        painter.text(
            tip,
            Align2::CENTER_CENTER,
            lbl,
            FontId::proportional(11.0),
            col,
        );
    }

    painter.rect_stroke(
        rect,
        0.0,
        Stroke::new(1.0, Color32::from_gray(55)),
        StrokeKind::Inside,
    );

    selected_element
}
