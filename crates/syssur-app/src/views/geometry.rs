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
        ShapeKind::Box | ShapeKind::RectangularCuboid | ShapeKind::Cuboid => {
            Color32::from_rgb(95, 165, 235)
        }
        kind if kind.is_cylinder_like() => Color32::from_rgb(100, 210, 165),
        kind if kind.is_cone_like() => Color32::from_rgb(235, 185, 95),
        ShapeKind::Sphere
        | ShapeKind::Ellipsoid
        | ShapeKind::Paraboloid
        | ShapeKind::Hyperboloid => Color32::from_rgb(215, 135, 230),
        ShapeKind::Torus | ShapeKind::Toroid | ShapeKind::RectangularToroid => {
            Color32::from_rgb(110, 190, 225)
        }
        ShapeKind::Triangle
        | ShapeKind::RightTriangle
        | ShapeKind::TriangularPrism
        | ShapeKind::RightTriangularPrism
        | ShapeKind::Wedge
        | ShapeKind::Pyramid
        | ShapeKind::Tetrahedron
        | ShapeKind::RectangularPyramid => Color32::from_rgb(220, 150, 105),
        ShapeKind::SpatialItem => Color32::from_rgb(160, 180, 210),
        _ => Color32::from_rgb(145, 195, 220),
    }
}

fn parameter_m(it: &GeometryItem, name: &str, fallback: f64) -> f64 {
    it.parameter_um(name)
        .map(|value| value as f64 / 1_000_000.0)
        .unwrap_or(fallback)
}

#[derive(Default)]
struct ShapeMesh {
    faces: Vec<Vec<[f64; 3]>>,
    polylines: Vec<(Vec<[f64; 3]>, bool)>,
}

impl ShapeMesh {
    fn points(&self) -> impl Iterator<Item = [f64; 3]> + '_ {
        self.faces.iter().flatten().copied().chain(
            self.polylines
                .iter()
                .flat_map(|(points, _)| points.iter().copied()),
        )
    }

    fn placeholder() -> Self {
        let p = box_local_faces(1.0, 1.0, 1.0, false);
        Self {
            faces: p,
            polylines: Vec::new(),
        }
    }
}

fn shape_world_centroid(it: &GeometryItem) -> [f32; 3] {
    let mesh = shape_mesh(it);
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for point in mesh.points() {
        for axis in 0..3 {
            min[axis] = min[axis].min(point[axis]);
            max[axis] = max[axis].max(point[axis]);
        }
    }
    let local = if min[0].is_finite() {
        [
            (min[0] + max[0]) * 0.5,
            (min[1] + max[1]) * 0.5,
            (min[2] + max[2]) * 0.5,
        ]
    } else {
        [0.0, 0.0, 0.0]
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

fn box_local_corners(lx: f64, wy: f64, hz: f64, corner_origin: bool) -> [[f64; 3]; 8] {
    let (x0, x1, y0, y1, z0, z1) = if corner_origin {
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
    [
        [x0, y0, z0],
        [x1, y0, z0],
        [x1, y1, z0],
        [x0, y1, z0],
        [x0, y0, z1],
        [x1, y0, z1],
        [x1, y1, z1],
        [x0, y1, z1],
    ]
}

fn box_local_faces(lx: f64, wy: f64, hz: f64, corner_origin: bool) -> Vec<Vec<[f64; 3]>> {
    let p = box_local_corners(lx, wy, hz, corner_origin);
    [
        [0, 3, 2, 1],
        [4, 5, 6, 7],
        [0, 1, 5, 4],
        [2, 3, 7, 6],
        [1, 2, 6, 5],
        [3, 0, 4, 7],
    ]
    .into_iter()
    .map(|face| face.into_iter().map(|index| p[index]).collect())
    .collect()
}

fn box_world_corners(it: &GeometryItem) -> [[f32; 3]; 8] {
    let lx = it.length_m().unwrap_or(1.0);
    let wy = it.width_m().unwrap_or(1.0);
    let hz = it.height_m().unwrap_or(1.0);
    let local = box_local_corners(lx, wy, hz, it.box_corner_origin);
    local.map(|pt| to_f32_3(it.transform_point_m(pt)))
}

fn ring_points(
    radius_x: f64,
    radius_y: f64,
    z: f64,
    center: [f64; 2],
    segments: usize,
) -> Vec<[f64; 3]> {
    (0..segments)
        .map(|index| {
            let angle = index as f64 * TAU / segments as f64;
            [
                center[0] + radius_x * angle.cos(),
                center[1] + radius_y * angle.sin(),
                z,
            ]
        })
        .collect()
}

fn bridge_rings(bottom: &[[f64; 3]], top: &[[f64; 3]]) -> Vec<Vec<[f64; 3]>> {
    (0..bottom.len())
        .map(|index| {
            let next = (index + 1) % bottom.len();
            vec![bottom[index], bottom[next], top[next], top[index]]
        })
        .collect()
}

fn polygon_prism(base: Vec<[f64; 3]>, height: f64) -> ShapeMesh {
    let top: Vec<_> = base
        .iter()
        .map(|point| [point[0], point[1], height])
        .collect();
    let mut faces = bridge_rings(&base, &top);
    faces.push(base.clone());
    faces.push(top);
    ShapeMesh {
        faces,
        polylines: Vec::new(),
    }
}

fn polygon_pyramid(mut base: Vec<[f64; 3]>, apex: [f64; 3]) -> ShapeMesh {
    let mut faces = Vec::with_capacity(base.len() + 1);
    for index in 0..base.len() {
        let next = (index + 1) % base.len();
        faces.push(vec![base[index], base[next], apex]);
    }
    faces.push(std::mem::take(&mut base));
    ShapeMesh {
        faces,
        polylines: Vec::new(),
    }
}

fn rectangular_base(length: f64, width: f64) -> Vec<[f64; 3]> {
    let hx = length * 0.5;
    let hy = width * 0.5;
    vec![
        [-hx, -hy, 0.0],
        [hx, -hy, 0.0],
        [hx, hy, 0.0],
        [-hx, hy, 0.0],
    ]
}

fn triangular_base(length: f64, width: f64, x_offset: f64) -> Vec<[f64; 3]> {
    vec![
        [-length * 0.5, -width * 0.5, 0.0],
        [length * 0.5, -width * 0.5, 0.0],
        [x_offset, width * 0.5, 0.0],
    ]
}

fn shape_mesh(it: &GeometryItem) -> ShapeMesh {
    let length = it.length_m().unwrap_or(1.0);
    let width = it.width_m().unwrap_or(0.6);
    let height = it.height_m().unwrap_or(1.0);
    let radius = it.radius_m().unwrap_or(0.3);
    let semi_major = parameter_m(it, "semiMajorAxis", radius.max(length * 0.5));
    let semi_minor = parameter_m(it, "semiMinorAxis", radius.max(width * 0.5));
    let x_offset = parameter_m(it, "xoffset", 0.0);
    let y_offset = parameter_m(it, "yoffset", 0.0);
    let base_length = parameter_m(it, "baseLength", length);
    let base_width = parameter_m(it, "baseWidth", width);

    match it.shape_kind {
        ShapeKind::Box
        | ShapeKind::Cuboid
        | ShapeKind::RectangularCuboid
        | ShapeKind::SpatialItem => ShapeMesh {
            faces: box_local_faces(length, width, height, it.box_corner_origin),
            polylines: Vec::new(),
        },
        ShapeKind::Line | ShapeKind::PlanarCurve | ShapeKind::Path => ShapeMesh {
            faces: Vec::new(),
            polylines: vec![(
                vec![[-length * 0.5, 0.0, 0.0], [length * 0.5, 0.0, 0.0]],
                false,
            )],
        },
        ShapeKind::Ellipse | ShapeKind::Circle | ShapeKind::ConicSection => {
            let ring = ring_points(semi_major, semi_minor, 0.0, [0.0, 0.0], 48);
            ShapeMesh {
                faces: Vec::new(),
                polylines: vec![(ring, true)],
            }
        }
        ShapeKind::Parabola => {
            let focal = parameter_m(it, "focalDistance", radius.max(0.2));
            let span = parameter_m(it, "length", semi_major * 2.0);
            let points = (-24..=24)
                .map(|index| {
                    let x = span * index as f64 / 48.0;
                    [x, x * x / (4.0 * focal.max(1e-6)), 0.0]
                })
                .collect();
            ShapeMesh {
                faces: Vec::new(),
                polylines: vec![(points, false)],
            }
        }
        ShapeKind::Hyperbola => {
            let a = parameter_m(it, "transverseAxis", semi_major);
            let b = parameter_m(it, "conjugateAxis", semi_minor);
            let branches = [-1.0, 1.0].map(|sign| {
                let points = (-20..=20)
                    .map(|index| {
                        let t = index as f64 / 10.0;
                        [sign * a * (1.0 + t * t).sqrt(), b * t, 0.0]
                    })
                    .collect();
                (points, false)
            });
            ShapeMesh {
                faces: Vec::new(),
                polylines: branches.into(),
            }
        }
        ShapeKind::Triangle | ShapeKind::RightTriangle => ShapeMesh {
            faces: vec![triangular_base(length, width, x_offset)],
            polylines: Vec::new(),
        },
        ShapeKind::Polygon
        | ShapeKind::Quadrilateral
        | ShapeKind::Rectangle
        | ShapeKind::PlanarSurface => ShapeMesh {
            faces: vec![rectangular_base(length, width)],
            polylines: Vec::new(),
        },
        ShapeKind::Disc => ShapeMesh {
            faces: vec![ring_points(semi_major, semi_minor, 0.0, [0.0, 0.0], 48)],
            polylines: Vec::new(),
        },
        ShapeKind::CircularDisc => ShapeMesh {
            faces: vec![ring_points(radius, radius, 0.0, [0.0, 0.0], 48)],
            polylines: Vec::new(),
        },
        ShapeKind::Shell | ShapeKind::ConicSurface | ShapeKind::Toroid | ShapeKind::Polyhedron => {
            if it.shape_kind == ShapeKind::Toroid {
                let major = parameter_m(it, "revolutionRadius", radius.max(0.5));
                let minor = major.min(radius).max(0.08);
                torus_mesh(major, minor, 16, 10)
            } else {
                ShapeMesh::placeholder()
            }
        }
        ShapeKind::Ellipsoid => ellipsoid_mesh(
            parameter_m(it, "semiAxis1", semi_major),
            parameter_m(it, "semiAxis2", semi_minor),
            parameter_m(it, "semiAxis3", height * 0.5),
            18,
            10,
        ),
        ShapeKind::Sphere => ellipsoid_mesh(radius, radius, radius, 18, 10),
        ShapeKind::Paraboloid => {
            let focal = parameter_m(it, "focalDistance", radius.max(0.2));
            let h = height.max(0.2);
            let extent = (4.0 * focal * h).sqrt();
            let rings: Vec<_> = (0..=8)
                .map(|step| {
                    let z = h * step as f64 / 8.0;
                    let r = (4.0 * focal * z).sqrt();
                    ring_points(r, r, z, [0.0, 0.0], 28)
                })
                .collect();
            let mut faces = Vec::new();
            for pair in rings.windows(2) {
                faces.extend(bridge_rings(&pair[0], &pair[1]));
            }
            if extent > 0.0 {
                faces.push(rings.last().cloned().unwrap_or_default());
            }
            ShapeMesh {
                faces,
                polylines: Vec::new(),
            }
        }
        ShapeKind::Hyperboloid => {
            let a = parameter_m(it, "transverseAxis", semi_major);
            let b = parameter_m(it, "conjugateAxis", semi_minor);
            let half_h = height.max(0.2) * 0.5;
            let rings: Vec<_> = (0..=10)
                .map(|step| {
                    let z = -half_h + height * step as f64 / 10.0;
                    let scale = (1.0 + (z / half_h).powi(2)).sqrt();
                    ring_points(a * scale, b * scale, z, [0.0, 0.0], 28)
                })
                .collect();
            let mut faces = Vec::new();
            for pair in rings.windows(2) {
                faces.extend(bridge_rings(&pair[0], &pair[1]));
            }
            ShapeMesh {
                faces,
                polylines: Vec::new(),
            }
        }
        ShapeKind::Torus => torus_mesh(
            parameter_m(
                it,
                "majorRadius",
                parameter_m(it, "revolutionRadius", radius.max(0.5)),
            ),
            parameter_m(it, "minorRadius", radius.max(0.15)),
            24,
            12,
        ),
        ShapeKind::RectangularToroid => rectangular_torus_mesh(
            parameter_m(it, "revolutionRadius", radius.max(0.5)),
            parameter_m(it, "rectangleLength", length.max(0.2)),
            parameter_m(it, "rectangleWidth", width.max(0.15)),
            24,
        ),
        ShapeKind::ConeOrCylinder
        | ShapeKind::Cylinder
        | ShapeKind::EccentricCylinder
        | ShapeKind::CircularCylinder
        | ShapeKind::RightCircularCylinder => {
            let bottom = ring_points(semi_major, semi_minor, 0.0, [0.0, 0.0], 32);
            let top = ring_points(semi_major, semi_minor, height, [x_offset, y_offset], 32);
            let mut faces = bridge_rings(&bottom, &top);
            faces.push(bottom);
            faces.push(top);
            ShapeMesh {
                faces,
                polylines: Vec::new(),
            }
        }
        ShapeKind::Cone
        | ShapeKind::EccentricCone
        | ShapeKind::CircularCone
        | ShapeKind::RightCircularCone => {
            let base = ring_points(semi_major, semi_minor, 0.0, [0.0, 0.0], 32);
            let apex = [x_offset, y_offset, height];
            let mut faces: Vec<_> = (0..base.len())
                .map(|index| {
                    let next = (index + 1) % base.len();
                    vec![base[index], base[next], apex]
                })
                .collect();
            faces.push(base);
            ShapeMesh {
                faces,
                polylines: Vec::new(),
            }
        }
        ShapeKind::TriangularPrism | ShapeKind::RightTriangularPrism | ShapeKind::Wedge => {
            polygon_prism(triangular_base(length, width, x_offset), height)
        }
        ShapeKind::CuboidOrTriangularPrism => ShapeMesh::placeholder(),
        ShapeKind::Pyramid => polygon_pyramid(
            rectangular_base(base_length, base_width),
            [x_offset, y_offset, height],
        ),
        ShapeKind::Tetrahedron => polygon_pyramid(
            triangular_base(base_length, base_width, x_offset),
            [0.0, 0.0, height],
        ),
        ShapeKind::RectangularPyramid => polygon_pyramid(
            rectangular_base(base_length, base_width),
            [x_offset, y_offset, height],
        ),
    }
}

fn ellipsoid_mesh(
    rx: f64,
    ry: f64,
    rz: f64,
    lon_segments: usize,
    lat_segments: usize,
) -> ShapeMesh {
    let mut rings = Vec::with_capacity(lat_segments.saturating_sub(1));
    for lat in 1..lat_segments {
        let phi =
            -std::f64::consts::FRAC_PI_2 + std::f64::consts::PI * lat as f64 / lat_segments as f64;
        let cos_phi = phi.cos();
        rings.push(ring_points(
            rx * cos_phi,
            ry * cos_phi,
            rz * phi.sin(),
            [0.0, 0.0],
            lon_segments,
        ));
    }
    let mut faces = Vec::new();
    let south = [0.0, 0.0, -rz];
    let north = [0.0, 0.0, rz];
    if let Some(first) = rings.first() {
        for index in 0..lon_segments {
            faces.push(vec![south, first[index], first[(index + 1) % lon_segments]]);
        }
    }
    for pair in rings.windows(2) {
        faces.extend(bridge_rings(&pair[0], &pair[1]));
    }
    if let Some(last) = rings.last() {
        for index in 0..lon_segments {
            faces.push(vec![last[index], north, last[(index + 1) % lon_segments]]);
        }
    }
    ShapeMesh {
        faces,
        polylines: Vec::new(),
    }
}

fn torus_mesh(major: f64, minor: f64, major_segments: usize, minor_segments: usize) -> ShapeMesh {
    let mut grid = Vec::with_capacity(major_segments);
    for major_index in 0..major_segments {
        let u = major_index as f64 * TAU / major_segments as f64;
        let mut row = Vec::with_capacity(minor_segments);
        for minor_index in 0..minor_segments {
            let v = minor_index as f64 * TAU / minor_segments as f64;
            row.push([
                (major + minor * v.cos()) * u.cos(),
                (major + minor * v.cos()) * u.sin(),
                minor * v.sin(),
            ]);
        }
        grid.push(row);
    }
    let mut faces = Vec::new();
    for i in 0..major_segments {
        for j in 0..minor_segments {
            faces.push(vec![
                grid[i][j],
                grid[(i + 1) % major_segments][j],
                grid[(i + 1) % major_segments][(j + 1) % minor_segments],
                grid[i][(j + 1) % minor_segments],
            ]);
        }
    }
    ShapeMesh {
        faces,
        polylines: Vec::new(),
    }
}

fn rectangular_torus_mesh(major: f64, length: f64, width: f64, segments: usize) -> ShapeMesh {
    let half_length = length * 0.5;
    let half_width = width * 0.5;
    let profile = [
        [major - half_length, -half_width],
        [major + half_length, -half_width],
        [major + half_length, half_width],
        [major - half_length, half_width],
    ];
    let mut rings = Vec::with_capacity(segments);
    for index in 0..segments {
        let angle = index as f64 * TAU / segments as f64;
        rings.push(
            profile
                .iter()
                .map(|p| [p[0] * angle.cos(), p[0] * angle.sin(), p[1]])
                .collect::<Vec<_>>(),
        );
    }
    let mut faces = Vec::new();
    for i in 0..segments {
        let next_ring = (i + 1) % segments;
        for j in 0..4 {
            faces.push(vec![
                rings[i][j],
                rings[next_ring][j],
                rings[next_ring][(j + 1) % 4],
                rings[i][(j + 1) % 4],
            ]);
        }
    }
    ShapeMesh {
        faces,
        polylines: Vec::new(),
    }
}

fn sample_world_bounds_points(it: &GeometryItem, out: &mut Vec<[f32; 3]>) {
    match it.shape_kind {
        kind if kind.is_box_like() => {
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
        _ => {
            for point in shape_mesh(it).points() {
                out.push(to_f32_3(it.transform_point_m(point)));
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
        kind if kind.is_box_like() => match (it.length_m(), it.width_m(), it.height_m()) {
            (Some(l), Some(w), Some(h)) => format!("{} ({l:.2}×{w:.2}×{h:.2} m)", it.name),
            _ => it.name.clone(),
        },
        kind if kind.is_cylinder_like() || kind.is_cone_like() => {
            match (it.radius_m(), it.height_m()) {
                (Some(r), Some(h)) => format!(
                    "{} (R={}, H={})",
                    it.name,
                    format_length_short(r),
                    format_length_short(h)
                ),
                (Some(r), None) => format!("{} (R={})", it.name, format_length_short(r)),
                _ => {
                    let a = parameter_m(it, "semiMajorAxis", 0.0);
                    let b = parameter_m(it, "semiMinorAxis", 0.0);
                    if a > 0.0 && b > 0.0 {
                        format!("{} ({:.2}×{:.2} m)", it.name, a, b)
                    } else {
                        it.name.clone()
                    }
                }
            }
        }
        ShapeKind::Sphere | ShapeKind::Ellipsoid => match it.radius_m() {
            Some(r) => format!("{} (R={})", it.name, format_length_short(r)),
            None => format!("{} ({:?})", it.name, it.shape_kind),
        },
        _ => format!("{} ({:?})", it.name, it.shape_kind),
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

fn push_mesh_primitives(
    it: &GeometryItem,
    base_col: Color32,
    wireframe: bool,
    yaw: f32,
    pitch: f32,
    to_screen: &impl Fn([f32; 3]) -> (Pos2, f32),
    prims: &mut Vec<DrawPrimitive>,
) -> Rect {
    let mesh = shape_mesh(it);
    let mut projected = Vec::new();
    for face in mesh.faces {
        let world: Vec<[f64; 3]> = face
            .iter()
            .map(|point| it.transform_point_m(*point))
            .collect();
        let proj: Vec<(Pos2, f32)> = world
            .iter()
            .map(|point| to_screen(to_f32_3(*point)))
            .collect();
        projected.extend(proj.iter().copied());
        let avg_depth =
            proj.iter().map(|(_, depth)| *depth).sum::<f32>() / proj.len().max(1) as f32;
        let pts: Vec<_> = proj.iter().map(|(point, _)| *point).collect();
        if wireframe {
            prims.push(DrawPrimitive::Polyline {
                depth: avg_depth,
                pts,
                closed: true,
                stroke: Stroke::new(1.2, base_col),
            });
        } else {
            let normal_world = if world.len() >= 3 {
                let ab = [
                    (world[1][0] - world[0][0]) as f32,
                    (world[1][1] - world[0][1]) as f32,
                    (world[1][2] - world[0][2]) as f32,
                ];
                let ac = [
                    (world[2][0] - world[0][0]) as f32,
                    (world[2][1] - world[0][1]) as f32,
                    (world[2][2] - world[0][2]) as f32,
                ];
                [
                    ab[1] * ac[2] - ab[2] * ac[1],
                    ab[2] * ac[0] - ab[0] * ac[2],
                    ab[0] * ac[1] - ab[1] * ac[0],
                ]
            } else {
                [0.0, 0.0, 1.0]
            };
            let fill = shade_color(base_col, normal_world, yaw, pitch, 150);
            prims.push(DrawPrimitive::Polygon {
                depth: avg_depth,
                pts,
                fill,
                stroke: Stroke::new(0.65, base_col.gamma_multiply(0.85)),
            });
        }
    }
    for (line, closed) in mesh.polylines {
        let proj: Vec<_> = line
            .iter()
            .map(|point| to_screen(to_f32_3(it.transform_point_m(*point))))
            .collect();
        projected.extend(proj.iter().copied());
        let avg_depth =
            proj.iter().map(|(_, depth)| *depth).sum::<f32>() / proj.len().max(1) as f32;
        prims.push(DrawPrimitive::Polyline {
            depth: avg_depth,
            pts: proj.iter().map(|(point, _)| *point).collect(),
            closed,
            stroke: Stroke::new(1.7, base_col),
        });
    }
    bounds_from_projected(&projected)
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
                source_type: "ShapeItems::Box".to_string(),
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
                parameters: Default::default(),
                topology: Default::default(),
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
            kind if kind.is_box_like() => push_box_primitives(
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
            _ => push_mesh_primitives(
                it,
                base_col,
                state.wireframe,
                state.yaw,
                state.pitch,
                &to_screen,
                &mut prims,
            ),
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

#[cfg(test)]
mod shape_coverage_tests {
    use super::*;

    #[test]
    fn every_shape_kind_has_nonempty_finite_mesh_or_outline() {
        let kinds = [
            ShapeKind::PlanarCurve,
            ShapeKind::PlanarSurface,
            ShapeKind::Line,
            ShapeKind::Path,
            ShapeKind::ConicSection,
            ShapeKind::Ellipse,
            ShapeKind::Circle,
            ShapeKind::Parabola,
            ShapeKind::Hyperbola,
            ShapeKind::Polygon,
            ShapeKind::Triangle,
            ShapeKind::RightTriangle,
            ShapeKind::Quadrilateral,
            ShapeKind::Rectangle,
            ShapeKind::Shell,
            ShapeKind::Disc,
            ShapeKind::CircularDisc,
            ShapeKind::ConicSurface,
            ShapeKind::Ellipsoid,
            ShapeKind::Sphere,
            ShapeKind::Paraboloid,
            ShapeKind::Hyperboloid,
            ShapeKind::Toroid,
            ShapeKind::Torus,
            ShapeKind::RectangularToroid,
            ShapeKind::ConeOrCylinder,
            ShapeKind::Cone,
            ShapeKind::EccentricCone,
            ShapeKind::CircularCone,
            ShapeKind::RightCircularCone,
            ShapeKind::Cylinder,
            ShapeKind::EccentricCylinder,
            ShapeKind::CircularCylinder,
            ShapeKind::RightCircularCylinder,
            ShapeKind::Polyhedron,
            ShapeKind::CuboidOrTriangularPrism,
            ShapeKind::TriangularPrism,
            ShapeKind::RightTriangularPrism,
            ShapeKind::Wedge,
            ShapeKind::Cuboid,
            ShapeKind::RectangularCuboid,
            ShapeKind::Box,
            ShapeKind::Pyramid,
            ShapeKind::Tetrahedron,
            ShapeKind::RectangularPyramid,
            ShapeKind::SpatialItem,
        ];
        for (index, shape_kind) in kinds.into_iter().enumerate() {
            let item = GeometryItem {
                id: ElementId::new(format!("shape{index}")),
                owner_id: ElementId::new("owner"),
                name: format!("shape{index}"),
                shape_kind,
                source_type: format!("{shape_kind:?}"),
                length_um: Some(1_000_000),
                width_um: Some(600_000),
                height_um: Some(800_000),
                radius_um: Some(300_000),
                position_um: [0, 0, 0],
                rotation_micro: identity_rotation_micro(),
                box_corner_origin: false,
                is_definition_template: false,
                csg_role: CsgRole::Solid,
                raw_dimensions: Default::default(),
                parameters: Default::default(),
                topology: Default::default(),
                span: syssur_model::Span::new("test.sysml", 0, 1),
            };
            let points: Vec<_> = shape_mesh(&item).points().collect();
            assert!(!points.is_empty(), "empty mesh for {shape_kind:?}");
            assert!(
                points
                    .iter()
                    .all(|point| point.iter().all(|coordinate| coordinate.is_finite())),
                "non-finite mesh for {shape_kind:?}"
            );
        }
    }
}
