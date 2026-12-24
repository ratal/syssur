use std::collections::BTreeMap;
use syssur_lang::SysmlEngine;
use syssur_model::ShapeKind;

const SHAPE_TYPES: &[(&str, ShapeKind)] = &[
    ("PlanarCurve", ShapeKind::PlanarCurve),
    ("PlanarSurface", ShapeKind::PlanarSurface),
    ("Line", ShapeKind::Line),
    ("Path", ShapeKind::Path),
    ("ConicSection", ShapeKind::ConicSection),
    ("Ellipse", ShapeKind::Ellipse),
    ("Circle", ShapeKind::Circle),
    ("Parabola", ShapeKind::Parabola),
    ("Hyperbola", ShapeKind::Hyperbola),
    ("Polygon", ShapeKind::Polygon),
    ("Triangle", ShapeKind::Triangle),
    ("RightTriangle", ShapeKind::RightTriangle),
    ("Quadrilateral", ShapeKind::Quadrilateral),
    ("Rectangle", ShapeKind::Rectangle),
    ("Shell", ShapeKind::Shell),
    ("Disc", ShapeKind::Disc),
    ("CircularDisc", ShapeKind::CircularDisc),
    ("ConicSurface", ShapeKind::ConicSurface),
    ("Ellipsoid", ShapeKind::Ellipsoid),
    ("Sphere", ShapeKind::Sphere),
    ("Paraboloid", ShapeKind::Paraboloid),
    ("Hyperboloid", ShapeKind::Hyperboloid),
    ("Toroid", ShapeKind::Toroid),
    ("Torus", ShapeKind::Torus),
    ("RectangularToroid", ShapeKind::RectangularToroid),
    ("ConeOrCylinder", ShapeKind::ConeOrCylinder),
    ("Cone", ShapeKind::Cone),
    ("EccentricCone", ShapeKind::EccentricCone),
    ("CircularCone", ShapeKind::CircularCone),
    ("RightCircularCone", ShapeKind::RightCircularCone),
    ("Cylinder", ShapeKind::Cylinder),
    ("EccentricCylinder", ShapeKind::EccentricCylinder),
    ("CircularCylinder", ShapeKind::CircularCylinder),
    ("RightCircularCylinder", ShapeKind::RightCircularCylinder),
    ("Polyhedron", ShapeKind::Polyhedron),
    (
        "CuboidOrTriangularPrism",
        ShapeKind::CuboidOrTriangularPrism,
    ),
    ("TriangularPrism", ShapeKind::TriangularPrism),
    ("RightTriangularPrism", ShapeKind::RightTriangularPrism),
    ("Wedge", ShapeKind::Wedge),
    ("Cuboid", ShapeKind::Cuboid),
    ("RectangularCuboid", ShapeKind::RectangularCuboid),
    ("Box", ShapeKind::Box),
    ("Pyramid", ShapeKind::Pyramid),
    ("Tetrahedron", ShapeKind::Tetrahedron),
    ("RectangularPyramid", ShapeKind::RectangularPyramid),
];

fn parse(source: &str) -> syssur_model::DefinitionGraph {
    let mut files = BTreeMap::new();
    files.insert("shape-items.sysml".to_string(), source.to_string());
    SysmlEngine::parse_workspace(&files).graph
}

#[test]
fn extracts_every_shape_items_definition_and_alias() {
    let mut source = String::from("package ShapeCoverage {\n part def Shapes {\n");
    for (index, (shape_type, _)) in SHAPE_TYPES.iter().enumerate() {
        source.push_str(&format!(
            "  item shape{index} : ShapeItems::{shape_type};\n"
        ));
    }
    source.push_str(" }\n}\n");

    let graph = parse(&source);
    for (index, (shape_type, expected)) in SHAPE_TYPES.iter().enumerate() {
        let item = graph
            .geometry_items
            .values()
            .find(|item| item.name == format!("shape{index}"))
            .unwrap_or_else(|| panic!("missing extraction for ShapeItems::{shape_type}"));
        assert_eq!(item.shape_kind, *expected, "{shape_type}");
        assert!(item.source_type.ends_with(shape_type), "{shape_type}");
    }
}

#[test]
fn resolves_specialized_shape_defaults_and_extended_parameters() {
    let graph = parse(
        r#"package CustomShapeCoverage {
    item def HydraulicCylinder :> ShapeItems::RightCircularCylinder {
        attribute :>> radius = 7 [mm];
        attribute :>> height = 30 [mm];
    }
    item def CustomTorus :> ShapeItems::Torus {
        attribute :>> majorRadius = 20 [mm];
        attribute :>> minorRadius = 4 [mm];
    }
    part def Assembly {
        item cylinder : HydraulicCylinder;
        item torus : CustomTorus;
    }
}"#,
    );

    let cylinder = graph
        .geometry_items
        .values()
        .find(|item| item.name == "cylinder")
        .expect("custom specialized cylinder");
    assert_eq!(cylinder.shape_kind, ShapeKind::RightCircularCylinder);
    assert_eq!(cylinder.radius_um, Some(7_000));
    assert_eq!(cylinder.height_um, Some(30_000));
    assert_eq!(cylinder.parameters.x_offset_um, Some(0));
    assert_eq!(cylinder.parameters.y_offset_um, Some(0));
    assert_eq!(cylinder.parameters.semi_major_axis_um, Some(7_000));

    let torus = graph
        .geometry_items
        .values()
        .find(|item| item.name == "torus")
        .expect("custom specialized torus");
    assert_eq!(torus.shape_kind, ShapeKind::Torus);
    assert_eq!(torus.parameters.major_radius_um, Some(20_000));
    assert_eq!(torus.parameters.minor_radius_um, Some(4_000));
    assert_eq!(torus.parameters.revolution_radius_um, Some(20_000));
}

#[test]
fn extracts_shape_topology_references() {
    let graph = parse(
        r#"package ShapeTopology {
    part def ShellUsage {
        item shellShape : ShapeItems::Polyhedron {
            item frontFace : ShapeItems::Rectangle;
            item rearFace : ShapeItems::Rectangle;
            binding bind frontFace = rearFace;
            connection connect frontFace to rearFace;
        }
    }
}"#,
    );
    let shape = graph
        .geometry_items
        .values()
        .find(|item| item.name == "shellShape")
        .expect("polyhedron");
    assert!(shape.topology.members.contains_key("frontFace"));
    assert!(shape.topology.members.contains_key("rearFace"));
    assert!(!shape.topology.bindings.is_empty());
    assert!(!shape.topology.connections.is_empty());
}

#[test]
fn extracts_extended_shape_parameters() {
    let graph = parse(
        r#"package ShapeParameters {
    part def ParameterizedShapes {
        item ellipse : ShapeItems::Ellipse {
            attribute :>> semiMajorAxis = 12 [mm];
            attribute :>> semiMinorAxis = 6 [mm];
        }
        item hyperbola : ShapeItems::Hyperbola {
            attribute :>> transverseAxis = 9 [mm];
            attribute :>> conjugateAxis = 4 [mm];
        }
        item ellipsoid : ShapeItems::Ellipsoid {
            attribute :>> semiAxis1 = 10 [mm];
            attribute :>> semiAxis2 = 8 [mm];
            attribute :>> semiAxis3 = 5 [mm];
        }
        item torus : ShapeItems::Torus {
            attribute :>> majorRadius = 20 [mm];
            attribute :>> minorRadius = 3 [mm];
        }
        item rectangularTorus : ShapeItems::RectangularToroid {
            attribute :>> revolutionRadius = 15 [mm];
            attribute :>> rectangleLength = 6 [mm];
            attribute :>> rectangleWidth = 4 [mm];
        }
        item eccentricCone : ShapeItems::EccentricCone {
            attribute :>> semiMajorAxis = 7 [mm];
            attribute :>> semiMinorAxis = 5 [mm];
            attribute :>> height = 30 [mm];
            attribute :>> xoffset = 2 [mm];
            attribute :>> yoffset = 1 [mm];
        }
        item pyramid : ShapeItems::RectangularPyramid {
            attribute :>> baseLength = 14 [mm];
            attribute :>> baseWidth = 9 [mm];
            attribute :>> height = 25 [mm];
            attribute :>> xoffset = 3 [mm];
            attribute :>> yoffset = 2 [mm];
        }
    }
}"#,
    );
    let find = |name: &str| {
        graph
            .geometry_items
            .values()
            .find(|item| item.name == name)
            .unwrap_or_else(|| panic!("missing {name}"))
    };

    let ellipse = find("ellipse");
    assert_eq!(ellipse.parameters.semi_major_axis_um, Some(12_000));
    assert_eq!(ellipse.parameters.semi_minor_axis_um, Some(6_000));
    assert_eq!(find("hyperbola").parameters.transverse_axis_um, Some(9_000));
    assert_eq!(find("hyperbola").parameters.conjugate_axis_um, Some(4_000));
    assert_eq!(find("ellipsoid").parameters.semi_axis1_um, Some(10_000));
    assert_eq!(find("ellipsoid").parameters.semi_axis3_um, Some(5_000));
    assert_eq!(find("torus").parameters.revolution_radius_um, Some(20_000));
    assert_eq!(find("torus").parameters.minor_radius_um, Some(3_000));
    assert_eq!(
        find("rectangularTorus").parameters.rectangle_length_um,
        Some(6_000)
    );
    assert_eq!(
        find("eccentricCone").parameters.semi_minor_axis_um,
        Some(5_000)
    );
    assert_eq!(find("eccentricCone").parameters.x_offset_um, Some(2_000));
    assert_eq!(find("pyramid").parameters.base_length_um, Some(14_000));
    assert_eq!(find("pyramid").parameters.y_offset_um, Some(2_000));
}
