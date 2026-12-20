//! Standard `GeometryView` (`<gev>` — Chapter 9 §9.2.20 & §9.7 `Geometry` Domain Library):
//! Interactive 2D/3D painter viewport visualizing `ShapeItems` (`Box`, `Cylinder`, `Cone`,
//! `Sphere`) and `SpatialItems`, with isometric/orthographic presets, true 3D tessellation,
//! coordinate-frame transforms, drag-to-orbit, and click-to-select.

use super::{view_filter_for_scope, ViewScope};
use egui::{
    Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Ui, Vec2,
};
use std::f64::consts::TAU;
use syssur_model::{
    identity_rotation_micro, CsgRole, DefinitionGraph, ElementId, GeometryItem, ShapeKind,
    ViewFilter,
};

const CYLINDER_SEGMENTS: usize = 32;
const CONE_SEGMENTS: usize = 28;
const SPHERE_SEGMENTS: usize = 32;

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
    pub(crate) show_templates: bool,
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
            show_templates: false,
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
        ViewScope::SysmlView(_) | ViewScope::Workspace => {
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

fn filter_templates(items: Vec<GeometryItem>, show_templates: bool) -> Vec<GeometryItem> {
    if show_templates {
        return items;
    }
    let has_concrete = items.iter().any(|g| !g.is_definition_template);
    if has_concrete {
        items
            .into_iter()
            .filter(|g| !g.is_definition_template)
            .collect()
    } else {
        items
    }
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

fn view_space_normal(n: [f32; 3], yaw: f32, pitch: f32) -> [f32; 3] {
    let (sx, sy_screen, depth) = project_pt(n, yaw, pitch);
    let len = (sx * sx + sy_screen * sy_screen + depth * depth).sqrt();
    if len < 1e-6 {
        [0.0, 0.0, 1.0]
    } else {
        [sx / len, -sy_screen / len, depth / len]
    }
}

fn shape_color(it: &GeometryItem) -> Color32 {
    match it.csg_role {
        CsgRole::Cutout => return Color32::from_rgb(235, 105, 95),
        CsgRole::Intersection => return Color32::from_rgb(175, 130, 240),
        CsgRole::Solid => {}
    }
    match it.shape_kind {
        ShapeKind::Box => Color32::from_rgb(95, 165, 235),
        ShapeKind::Cylinder => Color32::from_rgb(100, 210, 165),
        ShapeKind::Cone => Color32::from_rgb(235, 185, 95),
        ShapeKind::Sphere => Color32::from_rgb(215, 135, 230),
        ShapeKind::SpatialItem => Color32::from_rgb(160, 180, 210),
    }
}

fn shape_world_centroid(it: &GeometryItem) -> [f32; 3] {
    let local = match it.shape_kind {
        ShapeKind::Box | ShapeKind::SpatialItem => {
            if it.box_corner_origin {
                [
                    it.length_m().unwrap_or(1.0) * 0.5,
                    it.width_m().unwrap_or(1.0) * 0.5,
                    it.height_m().unwrap_or(1.0) * 0.5,
                ]
            } else {
                [0.0, 0.0, 0.0]
            }
        }
        ShapeKind::Cylinder | ShapeKind::Cone => [0.0, 0.0, it.height_m().unwrap_or(0.5) * 0.5],
        ShapeKind::Sphere => [0.0, 0.0, 0.0],
    };
    to_f32_3(it.transform_point_m(local))
}

fn shade_color(base: Color32, normal_world: [f32; 3], yaw: f32, pitch: f32, alpha: u8) -> Color32 {
    let vn = view_space_normal(normal_world, yaw, pitch);
    let diffuse = (vn[0] * -0.35 + vn[1] * 0.55 + vn[2].abs() * 0.75).max(0.0);
    let factor = (0.42 + 0.58 * diffuse).clamp(0.35, 1.15);
    let r = (f32::from(base.r()) * factor).clamp(0.0, 255.0) as u8;
    let g = (f32::from(base.g()) * factor).clamp(0.0, 255.0) as u8;
    let b = (f32::from(base.b()) * factor).clamp(0.0, 255.0) as u8;
    Color32::from_rgba_unmultiplied(r, g, b, alpha)
}

fn to_f32_3(p: [f64; 3]) -> [f32; 3] {
    [p[0] as f32, p[1] as f32, p[2] as f32]
}

fn box_world_corners(it: &GeometryItem) -> [[f32; 3]; 8] {
    let lx = it.length_m().unwrap_or(1.0);
    let wy = it.width_m().unwrap_or(1.0);
    let hz = it.height_m().unwrap_or(1.0);
    let (x0, x1, y0, y1, z0, z1) = if it.box_corner_origin {
        (0.0, lx, 0.0, wy, 0.0, hz)
    } else {
        (
            -lx * 0.5,
            lx * 0.5,
            -wy * 0.5,
            wy * 0.5,
            -hz * 0.5,
            hz * 0.5,
        )
    };
    let local = [
        [x0, y0, z0],
        [x1, y0, z0],
        [x1, y1, z0],
        [x0, y1, z0],
        [x0, y0, z1],
        [x1, y0, z1],
        [x1, y1, z1],
        [x0, y1, z1],
    ];
    local.map(|pt| to_f32_3(it.transform_point_m(pt)))
}

fn sample_world_bounds_points(it: &GeometryItem, out: &mut Vec<[f32; 3]>) {
    match it.shape_kind {
        ShapeKind::Box | ShapeKind::SpatialItem => {
            out.extend_from_slice(&box_world_corners(it));
        }
        ShapeKind::Cylinder => {
            let r = it.radius_m().unwrap_or(0.25);
            let h = it.height_m().unwrap_or(0.5);
            for z in [0.0, h] {
                for i in 0..8 {
                    let th = (i as f64) * TAU / 8.0;
                    out.push(to_f32_3(it.transform_point_m([
                        r * th.cos(),
                        r * th.sin(),
                        z,
                    ])));
                }
            }
        }
        ShapeKind::Cone => {
            let r = it.radius_m().unwrap_or(0.25);
            let h = it.height_m().unwrap_or(0.5);
            out.push(to_f32_3(it.transform_point_m([0.0, 0.0, h])));
            for i in 0..8 {
                let th = (i as f64) * TAU / 8.0;
                out.push(to_f32_3(it.transform_point_m([
                    r * th.cos(),
                    r * th.sin(),
                    0.0,
                ])));
            }
        }
        ShapeKind::Sphere => {
            let r = it.radius_m().unwrap_or(0.5);
            for local in [
                [-r, 0.0, 0.0],
                [r, 0.0, 0.0],
                [0.0, -r, 0.0],
                [0.0, r, 0.0],
                [0.0, 0.0, -r],
                [0.0, 0.0, r],
            ] {
                out.push(to_f32_3(it.transform_point_m(local)));
            }
        }
    }
}

fn format_length_short(m: f64) -> String {
    if m.abs() < 0.1 {
        format!("{:.0}mm", m * 1000.0)
    } else {
        format!("{m:.2}m")
    }
}

fn format_shape_label(it: &GeometryItem) -> String {
    let base = match it.shape_kind {
        ShapeKind::Box | ShapeKind::SpatialItem => {
            match (it.length_m(), it.width_m(), it.height_m()) {
                (Some(l), Some(w), Some(h)) => format!("{} ({l:.2}×{w:.2}×{h:.2} m)", it.name),
                _ => it.name.clone(),
            }
        }
        ShapeKind::Cylinder | ShapeKind::Cone => match (it.radius_m(), it.height_m()) {
            (Some(r), Some(h)) => format!(
                "{} (R={}, H={})",
                it.name,
                format_length_short(r),
                format_length_short(h)
            ),
            (Some(r), None) => format!("{} (R={})", it.name, format_length_short(r)),
            _ => it.name.clone(),
        },
        ShapeKind::Sphere => match it.radius_m() {
            Some(r) => format!("{} (R={})", it.name, format_length_short(r)),
            None => it.name.clone(),
        },
    };
    match it.csg_role {
        CsgRole::Solid => base,
        CsgRole::Cutout => format!("{base} [cutout]"),
        CsgRole::Intersection => format!("{base} [intersect]"),
    }
}

enum DrawPrimitive {
    Polygon {
        depth: f32,
        pts: Vec<Pos2>,
        fill: Color32,
        stroke: Stroke,
    },
    Polyline {
        depth: f32,
        pts: Vec<Pos2>,
        closed: bool,
        stroke: Stroke,
    },
    Sphere {
        depth: f32,
        center: Pos2,
        radius_px: f32,
        fill: Option<Color32>,
        stroke: Stroke,
    },
}

impl DrawPrimitive {
    fn depth(&self) -> f32 {
        match self {
            Self::Polygon { depth, .. }
            | Self::Polyline { depth, .. }
            | Self::Sphere { depth, .. } => *depth,
        }
    }
}

struct HitBox {
    owner_id: ElementId,
    label: String,
    rect: Rect,
    depth: f32,
}

fn push_box_primitives(
    it: &GeometryItem,
    base_col: Color32,
    wireframe: bool,
    yaw: f32,
    pitch: f32,
    to_screen: &impl Fn([f32; 3]) -> (Pos2, f32),
    prims: &mut Vec<DrawPrimitive>,
) -> Rect {
    let corners = box_world_corners(it);
    let proj: Vec<(Pos2, f32)> = corners.iter().map(|&v| to_screen(v)).collect();

    let faces: [([usize; 4], [f64; 3]); 6] = [
        ([0, 3, 2, 1], [0.0, 0.0, -1.0]),
        ([4, 5, 6, 7], [0.0, 0.0, 1.0]),
        ([0, 1, 5, 4], [0.0, -1.0, 0.0]),
        ([2, 3, 7, 6], [0.0, 1.0, 0.0]),
        ([1, 2, 6, 5], [1.0, 0.0, 0.0]),
        ([3, 0, 4, 7], [-1.0, 0.0, 0.0]),
    ];
    for (idx, local_n) in faces {
        let pts = vec![
            proj[idx[0]].0,
            proj[idx[1]].0,
            proj[idx[2]].0,
            proj[idx[3]].0,
        ];
        let avg_d = (proj[idx[0]].1 + proj[idx[1]].1 + proj[idx[2]].1 + proj[idx[3]].1) * 0.25;
        let world_n = to_f32_3(it.transform_dir(local_n));
        if wireframe {
            prims.push(DrawPrimitive::Polyline {
                depth: avg_d,
                pts,
                closed: true,
                stroke: Stroke::new(1.3, base_col),
            });
        } else {
            let fill = shade_color(base_col, world_n, yaw, pitch, 68);
            prims.push(DrawPrimitive::Polygon {
                depth: avg_d,
                pts,
                fill,
                stroke: Stroke::new(1.2, base_col),
            });
        }
    }

    bounds_from_projected(&proj)
}

fn push_cylinder_primitives(
    it: &GeometryItem,
    base_col: Color32,
    wireframe: bool,
    yaw: f32,
    pitch: f32,
    to_screen: &impl Fn([f32; 3]) -> (Pos2, f32),
    prims: &mut Vec<DrawPrimitive>,
) -> Rect {
    let r = it.radius_m().unwrap_or(0.25);
    let h = it.height_m().unwrap_or(0.5);
    let barrel_alpha: u8 = if it.csg_role == CsgRole::Cutout {
        130
    } else {
        195
    };
    let cap_alpha: u8 = if it.csg_role == CsgRole::Cutout {
        155
    } else {
        215
    };

    let mut bot = Vec::with_capacity(CYLINDER_SEGMENTS);
    let mut top = Vec::with_capacity(CYLINDER_SEGMENTS);
    for i in 0..CYLINDER_SEGMENTS {
        let th = (i as f64) * TAU / (CYLINDER_SEGMENTS as f64);
        let (st, ct) = th.sin_cos();
        let pb = to_f32_3(it.transform_point_m([r * ct, r * st, 0.0]));
        let pt = to_f32_3(it.transform_point_m([r * ct, r * st, h]));
        bot.push(to_screen(pb));
        top.push(to_screen(pt));
    }

    if wireframe {
        let bot_d = bot.iter().map(|(_, d)| *d).sum::<f32>() / (CYLINDER_SEGMENTS as f32);
        let top_d = top.iter().map(|(_, d)| *d).sum::<f32>() / (CYLINDER_SEGMENTS as f32);
        prims.push(DrawPrimitive::Polyline {
            depth: bot_d,
            pts: bot.iter().map(|(p, _)| *p).collect(),
            closed: true,
            stroke: Stroke::new(1.4, base_col),
        });
        prims.push(DrawPrimitive::Polyline {
            depth: top_d,
            pts: top.iter().map(|(p, _)| *p).collect(),
            closed: true,
            stroke: Stroke::new(1.4, base_col),
        });
        let step = (CYLINDER_SEGMENTS / 8).max(1);
        for i in (0..CYLINDER_SEGMENTS).step_by(step) {
            prims.push(DrawPrimitive::Polyline {
                depth: (bot[i].1 + top[i].1) * 0.5,
                pts: vec![bot[i].0, top[i].0],
                closed: false,
                stroke: Stroke::new(1.0, base_col.gamma_multiply(0.75)),
            });
        }
    } else {
        // Side barrel quads (back-face culled in view space so curved surfaces stay clean and smooth)
        for i in 0..CYLINDER_SEGMENTS {
            let j = (i + 1) % CYLINDER_SEGMENTS;
            let mid_th = ((i as f64) + 0.5) * TAU / (CYLINDER_SEGMENTS as f64);
            let world_n = to_f32_3(it.transform_dir([mid_th.cos(), mid_th.sin(), 0.0]));
            let vn = view_space_normal(world_n, yaw, pitch);
            if vn[2] < -0.05 {
                continue;
            }
            let avg_d = (bot[i].1 + bot[j].1 + top[j].1 + top[i].1) * 0.25;
            let fill = shade_color(base_col, world_n, yaw, pitch, barrel_alpha);
            prims.push(DrawPrimitive::Polygon {
                depth: avg_d,
                pts: vec![bot[i].0, bot[j].0, top[j].0, top[i].0],
                fill,
                stroke: Stroke::new(0.4, fill),
            });
        }

        // Circular end caps + crisp rim outlines
        for (ring, local_n) in [(&bot, [0.0, 0.0, -1.0]), (&top, [0.0, 0.0, 1.0])] {
            let world_n = to_f32_3(it.transform_dir(local_n));
            let vn = view_space_normal(world_n, yaw, pitch);
            let avg_d = ring.iter().map(|(_, d)| *d).sum::<f32>() / (CYLINDER_SEGMENTS as f32);
            let pts: Vec<Pos2> = ring.iter().map(|(p, _)| *p).collect();
            if vn[2] >= -0.02 {
                let fill = shade_color(base_col, world_n, yaw, pitch, cap_alpha);
                prims.push(DrawPrimitive::Polygon {
                    depth: avg_d + 0.001,
                    pts: pts.clone(),
                    fill,
                    stroke: Stroke::new(1.5, base_col),
                });
            } else {
                prims.push(DrawPrimitive::Polyline {
                    depth: avg_d - 0.001,
                    pts,
                    closed: true,
                    stroke: Stroke::new(1.0, base_col.gamma_multiply(0.55)),
                });
            }
        }
    }

    let mut all = bot;
    all.extend(top);
    bounds_from_projected(&all)
}

fn push_cone_primitives(
    it: &GeometryItem,
    base_col: Color32,
    wireframe: bool,
    yaw: f32,
    pitch: f32,
    to_screen: &impl Fn([f32; 3]) -> (Pos2, f32),
    prims: &mut Vec<DrawPrimitive>,
) -> Rect {
    let r = it.radius_m().unwrap_or(0.25);
    let h = it.height_m().unwrap_or(0.5).max(1e-4);

    let apex = to_screen(to_f32_3(it.transform_point_m([0.0, 0.0, h])));
    let mut base = Vec::with_capacity(CONE_SEGMENTS);
    for i in 0..CONE_SEGMENTS {
        let th = (i as f64) * TAU / (CONE_SEGMENTS as f64);
        let p = to_f32_3(it.transform_point_m([r * th.cos(), r * th.sin(), 0.0]));
        base.push(to_screen(p));
    }

    if wireframe {
        let base_d = base.iter().map(|(_, d)| *d).sum::<f32>() / (CONE_SEGMENTS as f32);
        prims.push(DrawPrimitive::Polyline {
            depth: base_d,
            pts: base.iter().map(|(p, _)| *p).collect(),
            closed: true,
            stroke: Stroke::new(1.4, base_col),
        });
        let step = (CONE_SEGMENTS / 8).max(1);
        for i in (0..CONE_SEGMENTS).step_by(step) {
            prims.push(DrawPrimitive::Polyline {
                depth: (base[i].1 + apex.1) * 0.5,
                pts: vec![base[i].0, apex.0],
                closed: false,
                stroke: Stroke::new(1.1, base_col.gamma_multiply(0.8)),
            });
        }
    } else {
        let slope_z = r / h;
        let norm_len = (1.0 + slope_z * slope_z).sqrt();
        for i in 0..CONE_SEGMENTS {
            let j = (i + 1) % CONE_SEGMENTS;
            let mid_th = ((i as f64) + 0.5) * TAU / (CONE_SEGMENTS as f64);
            let world_n = to_f32_3(it.transform_dir([
                mid_th.cos() / norm_len,
                mid_th.sin() / norm_len,
                slope_z / norm_len,
            ]));
            let vn = view_space_normal(world_n, yaw, pitch);
            if vn[2] < -0.05 {
                continue;
            }
            let avg_d = (base[i].1 + base[j].1 + apex.1) / 3.0;
            let fill = shade_color(base_col, world_n, yaw, pitch, 195);
            prims.push(DrawPrimitive::Polygon {
                depth: avg_d,
                pts: vec![base[i].0, base[j].0, apex.0],
                fill,
                stroke: Stroke::new(0.4, fill),
            });
        }

        let base_n = to_f32_3(it.transform_dir([0.0, 0.0, -1.0]));
        let base_vn = view_space_normal(base_n, yaw, pitch);
        let base_d = base.iter().map(|(_, d)| *d).sum::<f32>() / (CONE_SEGMENTS as f32);
        let pts: Vec<Pos2> = base.iter().map(|(p, _)| *p).collect();
        if base_vn[2] >= -0.02 {
            let fill = shade_color(base_col, base_n, yaw, pitch, 210);
            prims.push(DrawPrimitive::Polygon {
                depth: base_d + 0.001,
                pts,
                fill,
                stroke: Stroke::new(1.5, base_col),
            });
        } else {
            prims.push(DrawPrimitive::Polyline {
                depth: base_d - 0.001,
                pts,
                closed: true,
                stroke: Stroke::new(1.1, base_col.gamma_multiply(0.6)),
            });
        }
    }

    base.push(apex);
    bounds_from_projected(&base)
}

fn push_sphere_primitives(
    it: &GeometryItem,
    base_col: Color32,
    wireframe: bool,
    scale: f32,
    to_screen: &impl Fn([f32; 3]) -> (Pos2, f32),
    prims: &mut Vec<DrawPrimitive>,
) -> Rect {
    let r = it.radius_m().unwrap_or(0.5);
    let (center, depth) = to_screen(to_f32_3(it.transform_point_m([0.0, 0.0, 0.0])));
    let r_px = ((r as f32) * scale).max(10.0);
    let fill = if wireframe {
        None
    } else {
        Some(Color32::from_rgba_unmultiplied(
            base_col.r(),
            base_col.g(),
            base_col.b(),
            130,
        ))
    };
    prims.push(DrawPrimitive::Sphere {
        depth,
        center,
        radius_px: r_px,
        fill,
        stroke: Stroke::new(1.7, base_col),
    });

    // Draw 3 orthogonal great-circle rings to convey 3D orientation when orbiting
    for ring_plane in 0..3 {
        let mut pts = Vec::with_capacity(SPHERE_SEGMENTS);
        let mut depth_sum = 0.0f32;
        for i in 0..SPHERE_SEGMENTS {
            let th = (i as f64) * TAU / (SPHERE_SEGMENTS as f64);
            let (s, c) = th.sin_cos();
            let local = match ring_plane {
                0 => [r * c, r * s, 0.0],
                1 => [r * c, 0.0, r * s],
                _ => [0.0, r * c, r * s],
            };
            let (p2, d) = to_screen(to_f32_3(it.transform_point_m(local)));
            pts.push(p2);
            depth_sum += d;
        }
        prims.push(DrawPrimitive::Polyline {
            depth: depth_sum / (SPHERE_SEGMENTS as f32) + 0.002,
            pts,
            closed: true,
            stroke: Stroke::new(1.0, base_col.gamma_multiply(0.65)),
        });
    }

    Rect::from_center_size(center, Vec2::splat(r_px * 2.0))
}

fn bounds_from_projected(proj: &[(Pos2, f32)]) -> Rect {
    let (min_x, max_x, min_y, max_y) = proj.iter().fold(
        (
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
        ),
        |(ax, bx, ay, by), (p2, _)| (ax.min(p2.x), bx.max(p2.x), ay.min(p2.y), by.max(p2.y)),
    );
    Rect::from_min_max(Pos2::new(min_x, min_y), Pos2::new(max_x, max_y))
}

fn draw_ground_grid(
    painter: &egui::Painter,
    center_w: [f32; 3],
    radius: f32,
    ground_z: f32,
    to_screen: &impl Fn([f32; 3]) -> (Pos2, f32),
) {
    let half = (radius * 1.15).max(0.5);
    let step = if half > 3.0 {
        1.0
    } else if half > 0.8 {
        0.5
    } else {
        0.1
    };
    let count = (half / step).ceil().min(12.0) as i32;
    let extent = (count as f32) * step;
    let gx0 = (center_w[0] / step).round() * step;
    let gy0 = (center_w[1] / step).round() * step;
    let grid_stroke = Stroke::new(0.8, Color32::from_rgba_unmultiplied(120, 140, 170, 38));
    for i in -count..=count {
        let offset = (i as f32) * step;
        let (a, _) = to_screen([gx0 + offset, gy0 - extent, ground_z]);
        let (b, _) = to_screen([gx0 + offset, gy0 + extent, ground_z]);
        painter.line_segment([a, b], grid_stroke);

        let (c, _) = to_screen([gx0 - extent, gy0 + offset, ground_z]);
        let (d, _) = to_screen([gx0 + extent, gy0 + offset, ground_z]);
        painter.line_segment([c, d], grid_stroke);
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
        ui.checkbox(&mut state.show_templates, "Templates");
        ui.checkbox(&mut state.show_placeholders, "Placeholders");
        if ui.button("Reset Camera").clicked() {
            *state = GeometryViewState::default();
        }
    });
    ui.separator();

    let mut items = filter_templates(collect_visible_geometry(graph, scope), state.show_templates);
    if items.is_empty() && state.show_placeholders {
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
                rotation_micro: identity_rotation_micro(),
                box_corner_origin: false,
                is_definition_template: false,
                csg_role: CsgRole::Solid,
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

    // Compute world-space bounding box over all transformed shape sample points.
    let mut sample_pts = Vec::new();
    for it in &items {
        sample_world_bounds_points(it, &mut sample_pts);
    }
    let (mut min_w, mut max_w) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    for pt in &sample_pts {
        for axis in 0..3 {
            min_w[axis] = min_w[axis].min(pt[axis]);
            max_w[axis] = max_w[axis].max(pt[axis]);
        }
    }
    let scene_center = [
        (min_w[0] + max_w[0]) * 0.5,
        (min_w[1] + max_w[1]) * 0.5,
        (min_w[2] + max_w[2]) * 0.5,
    ];
    let dx = max_w[0] - min_w[0];
    let dy = max_w[1] - min_w[1];
    let dz = max_w[2] - min_w[2];
    let scene_radius = (0.5 * (dx * dx + dy * dy + dz * dz).sqrt()).max(0.05);
    let scale = (rect.width().min(rect.height()) * 0.42 / scene_radius) * state.zoom;
    let center = rect.center();

    let to_screen = |pt: [f32; 3]| -> (Pos2, f32) {
        let rel = [
            pt[0] - scene_center[0],
            pt[1] - scene_center[1],
            pt[2] - scene_center[2],
        ];
        let (sx, sy, depth) = project_pt(rel, state.yaw, state.pitch);
        (
            Pos2::new(center.x + sx * scale, center.y + sy * scale),
            depth,
        )
    };

    draw_ground_grid(&painter, scene_center, scene_radius, min_w[2], &to_screen);

    let mut prims: Vec<DrawPrimitive> = Vec::new();
    let mut hit_boxes: Vec<HitBox> = Vec::with_capacity(items.len());

    for it in &items {
        let base_col = shape_color(it);
        let hit_rect = match it.shape_kind {
            ShapeKind::Box | ShapeKind::SpatialItem => push_box_primitives(
                it,
                base_col,
                state.wireframe,
                state.yaw,
                state.pitch,
                &to_screen,
                &mut prims,
            ),
            ShapeKind::Cylinder => push_cylinder_primitives(
                it,
                base_col,
                state.wireframe,
                state.yaw,
                state.pitch,
                &to_screen,
                &mut prims,
            ),
            ShapeKind::Cone => push_cone_primitives(
                it,
                base_col,
                state.wireframe,
                state.yaw,
                state.pitch,
                &to_screen,
                &mut prims,
            ),
            ShapeKind::Sphere => {
                push_sphere_primitives(it, base_col, state.wireframe, scale, &to_screen, &mut prims)
            }
        };
        let (_, center_depth) = to_screen(shape_world_centroid(it));
        hit_boxes.push(HitBox {
            owner_id: it.owner_id.clone(),
            label: format_shape_label(it),
            rect: hit_rect,
            depth: center_depth,
        });
    }

    // Painter's algorithm: draw farthest primitives first, closest last.
    prims.sort_by(|a, b| a.depth().total_cmp(&b.depth()));
    for prim in prims {
        match prim {
            DrawPrimitive::Polygon {
                pts, fill, stroke, ..
            } => {
                painter.add(Shape::convex_polygon(pts, fill, stroke));
            }
            DrawPrimitive::Polyline {
                pts,
                closed,
                stroke,
                ..
            } => {
                if closed {
                    painter.add(Shape::closed_line(pts, stroke));
                } else {
                    painter.add(Shape::line(pts, stroke));
                }
            }
            DrawPrimitive::Sphere {
                center,
                radius_px,
                fill,
                stroke,
                ..
            } => {
                if let Some(fill_col) = fill {
                    painter.circle_filled(center, radius_px, fill_col);
                }
                painter.circle_stroke(center, radius_px, stroke);
            }
        }
    }

    let click_pos = if resp.clicked() {
        resp.interact_pointer_pos()
    } else {
        None
    };

    // Hit-test & draw labels above geometry (sorted back-to-front so frontmost hit wins)
    hit_boxes.sort_by(|a, b| a.depth.total_cmp(&b.depth));
    let mut placed_labels: Vec<Rect> = Vec::with_capacity(hit_boxes.len());
    for hb in &hit_boxes {
        if let Some(cp) = click_pos {
            if hb.rect.contains(cp) {
                selected_element = Some(hb.owner_id.clone());
            }
        }
        let est_w = (hb.label.len() as f32 * 6.4).max(40.0);
        let est_h = 13.5f32;
        let mut top_c = Pos2::new(hb.rect.center().x, hb.rect.top() - 6.0);
        for _ in 0..5 {
            let cand = Rect::from_min_max(
                Pos2::new(top_c.x - est_w * 0.5, top_c.y - est_h),
                Pos2::new(top_c.x + est_w * 0.5, top_c.y),
            );
            if placed_labels.iter().any(|r| r.intersects(cand)) {
                top_c.y -= est_h + 2.0;
            } else {
                placed_labels.push(cand);
                break;
            }
        }
        painter.text(
            top_c,
            Align2::CENTER_BOTTOM,
            &hb.label,
            FontId::proportional(11.5),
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
        let (dx_t, dy_t, _) = project_pt(vec, state.yaw, state.pitch);
        let tip = Pos2::new(triad_origin.x + dx_t * 24.0, triad_origin.y + dy_t * 24.0);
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
