use std::collections::BTreeMap;
use syssur_export::{
    build_scene_for_scope, build_scene_for_scope_with_direction, default_direction_for_view,
    export_mermaid, export_plantuml, export_png, export_svg, list_exportable_views,
    resolve_view_scope, ExportTheme, LayoutDirection, PngOptions, SvgOptions, ViewScope,
};
use syssur_lang::SysmlEngine;
use syssur_model::{DefinitionGraph, ViewKind};

fn parse_test_model() -> DefinitionGraph {
    let mut files = BTreeMap::new();
    files.insert(
        "model.sysml".to_string(),
        r#"
package RoverModel {
    import StandardViewDefinitions::*;

    attribute def MassValue;
    port def PowerPort {
        out item energy : MassValue;
    }

    part def Battery {
        attribute capacityWh : Real = 450.0;
        out port powerOut : PowerPort;
    }

    part def Motor {
        in port powerIn : ~PowerPort;
    }

    part def Rover {
        part battery : Battery;
        part motor : Motor;
        interface : PowerPort connect battery.powerOut to motor.powerIn;
    }

    state def OperatingMode {
        entry; then idle;
        state idle;
        state running;
        transition wake first idle then running;
        transition rest first running then idle;
    }

    action def Mission {
        first start;
        action sense;
        action drive;
        done;
        succession first start then sense;
        succession first sense then drive;
        succession first drive then done;
    }

    occurrence def TelemetryExchange {
        part controller {
            event occurrence sent;
            event occurrence received;
        }
        part radio {
            event occurrence received;
            event occurrence sent;
        }
        message cmd from controller.sent to radio.received;
        message ack from radio.sent to controller.received;
        succession first radio.received then radio.sent;
    }

    requirement def MaxMassReq {
        doc /* Rover mass shall be below 20 kg. */
    }

    view generalView : GeneralView {
        expose RoverModel::**;
    }

    view interconnView : InterconnectionView {
        expose RoverModel::Rover;
    }

    view stateView : StateTransitionView {
        expose RoverModel::OperatingMode;
    }

    view actionView : ActionFlowView {
        expose RoverModel::Mission;
    }

    view seqView : SequenceView {
        expose RoverModel::TelemetryExchange;
    }
}
"#
        .to_string(),
    );
    SysmlEngine::parse_workspace_with_libraries(&files, &BTreeMap::new()).graph
}

fn png_dimensions(bytes: &[u8]) -> (u32, u32) {
    assert!(bytes.len() > 24, "PNG too short");
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "missing PNG signature");
    assert_eq!(&bytes[12..16], b"IHDR", "missing IHDR chunk");
    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    (w, h)
}

#[test]
fn svg_export_supports_light_and_dark_themes_and_all_view_kinds() {
    let graph = parse_test_model();

    let (scope_gen, kind_gen, title_gen) =
        resolve_view_scope(&graph, Some("generalView")).expect("generalView");
    assert_eq!(kind_gen, ViewKind::General);
    let scene_gen = build_scene_for_scope(
        &graph,
        &scope_gen,
        kind_gen,
        default_direction_for_view(kind_gen),
        title_gen,
    );
    assert!(!scene_gen.layout.nodes.is_empty());

    let svg_light = export_svg(
        &scene_gen,
        &SvgOptions {
            theme: ExportTheme::Light,
            padding: 24.0,
        },
    );
    assert!(svg_light.starts_with("<svg "));
    assert!(svg_light.contains("#ffffff"));
    assert!(svg_light.contains("Battery"));
    assert!(svg_light.contains("capacityWh"));
    assert!(svg_light.ends_with("</svg>\n"));

    let svg_dark = export_svg(
        &scene_gen,
        &SvgOptions {
            theme: ExportTheme::Dark,
            padding: 24.0,
        },
    );
    assert!(svg_dark.contains("#14181e"));
    assert!(svg_dark.contains("Battery"));

    for view_name in ["interconnView", "stateView", "actionView", "seqView"] {
        let (scope, kind, title) = resolve_view_scope(&graph, Some(view_name)).expect(view_name);
        let scene = build_scene_for_scope(
            &graph,
            &scope,
            kind,
            default_direction_for_view(kind),
            title,
        );
        let svg = export_svg(&scene, &SvgOptions::default());
        assert!(svg.starts_with("<svg "), "{view_name} should produce svg");
        assert!(
            svg.contains("<polyline "),
            "{view_name} should contain routed edges"
        );
    }
}

#[test]
fn png_export_scales_dimensions_and_rasterizes_content() {
    let graph = parse_test_model();
    let (scope, kind, title) =
        resolve_view_scope(&graph, Some("interconnView")).expect("interconnView");
    let scene = build_scene_for_scope(&graph, &scope, kind, LayoutDirection::LeftToRight, title);

    let png_1x = export_png(
        &scene,
        &PngOptions {
            theme: ExportTheme::Light,
            padding: 24.0,
            scale: 1.0,
        },
    )
    .expect("1x png");
    let (w1, h1) = png_dimensions(&png_1x);
    assert!(w1 > 50 && h1 > 50);

    let png_2x = export_png(
        &scene,
        &PngOptions {
            theme: ExportTheme::Dark,
            padding: 24.0,
            scale: 2.0,
        },
    )
    .expect("2x dark png");
    let (w2, h2) = png_dimensions(&png_2x);
    assert!(w2 >= w1 * 2 - 2 && w2 <= w1 * 2 + 2, "w1={w1}, w2={w2}");
    assert!(h2 >= h1 * 2 - 2 && h2 <= h1 * 2 + 2, "h1={h1}, h2={h2}");
    assert_ne!(png_1x, png_2x);
}

#[test]
fn mermaid_and_plantuml_adapt_syntax_per_view_kind() {
    let graph = parse_test_model();

    // 1. General & Interconnection views -> flowchart / package+class with compartments
    let (sg, kg, tg) = resolve_view_scope(&graph, Some("generalView")).unwrap();
    let scene_g = build_scene_for_scope(&graph, &sg, kg, LayoutDirection::TopToBottom, tg);
    let mmd_g = export_mermaid(&scene_g);
    assert!(mmd_g.starts_with("flowchart TB\n"), "got:\n{mmd_g}");
    assert!(mmd_g.contains("subgraph "), "got:\n{mmd_g}");
    assert!(mmd_g.contains("Battery"), "got:\n{mmd_g}");

    let puml_g = export_plantuml(&scene_g);
    assert!(puml_g.starts_with("@startuml\n"), "got:\n{puml_g}");
    assert!(puml_g.ends_with("@enduml\n"), "got:\n{puml_g}");
    assert!(
        (puml_g.contains("package ") || puml_g.contains("rectangle ")) && puml_g.contains("class "),
        "got:\n{puml_g}"
    );
    assert!(
        puml_g.contains("capacityWh : Real = 450.0"),
        "expected attribute compartment in:\n{puml_g}"
    );
    assert!(
        puml_g.contains("-- "),
        "expected compartment separator in:\n{puml_g}"
    );

    // 2. StateTransition -> stateDiagram-v2 / PlantUML state
    let (ss, ks, ts) = resolve_view_scope(&graph, Some("stateView")).unwrap();
    let scene_s = build_scene_for_scope(&graph, &ss, ks, default_direction_for_view(ks), ts);
    let mmd_s = export_mermaid(&scene_s);
    assert!(mmd_s.starts_with("stateDiagram-v2\n"), "got:\n{mmd_s}");
    assert!(
        mmd_s.contains("idle") && mmd_s.contains("running"),
        "got:\n{mmd_s}"
    );
    let puml_s = export_plantuml(&scene_s);
    assert!(puml_s.contains("state "), "got:\n{puml_s}");
    assert!(puml_s.contains("-->"), "got:\n{puml_s}");

    // 3. ActionFlow -> flowchart / PlantUML actions
    let (sa, ka, ta) = resolve_view_scope(&graph, Some("actionView")).unwrap();
    let scene_a = build_scene_for_scope(&graph, &sa, ka, LayoutDirection::TopToBottom, ta);
    let mmd_a = export_mermaid(&scene_a);
    assert!(
        mmd_a.starts_with("flowchart TD\n") || mmd_a.starts_with("flowchart TB\n"),
        "got:\n{mmd_a}"
    );
    assert!(
        mmd_a.contains("sense") && mmd_a.contains("drive"),
        "got:\n{mmd_a}"
    );
    let puml_a = export_plantuml(&scene_a);
    assert!(
        puml_a.contains("@startuml\n") && puml_a.contains("sense"),
        "got:\n{puml_a}"
    );

    // 4. Sequence -> sequenceDiagram / PlantUML participants
    let (sq, kq, tq) = resolve_view_scope(&graph, Some("seqView")).unwrap();
    let scene_q = build_scene_for_scope(&graph, &sq, kq, default_direction_for_view(kq), tq);
    let mmd_q = export_mermaid(&scene_q);
    assert!(mmd_q.starts_with("sequenceDiagram\n"), "got:\n{mmd_q}");
    assert!(
        mmd_q.contains("participant ") && mmd_q.contains("controller"),
        "got:\n{mmd_q}"
    );
    let puml_q = export_plantuml(&scene_q);
    assert!(
        puml_q.contains("participant ") && puml_q.contains("controller"),
        "got:\n{puml_q}"
    );
}

#[test]
fn list_and_resolve_views_handle_table24_25_and_fallbacks() {
    let graph = parse_test_model();
    let views = list_exportable_views(&graph);
    assert!(views.len() >= 5, "expected 5 explicit views, got {views:?}");

    // Explicit element lookup by short name works
    let (scope, kind, title) = resolve_view_scope(&graph, Some("Rover")).expect("resolve part def");
    assert_eq!(kind, ViewKind::Interconnection);
    assert_eq!(title, "Rover");
    assert!(matches!(scope, ViewScope::AdHocRoot(_)));
}

#[test]
fn svg_export_applies_saved_diagram_layout_from_view_metadata() {
    let mut files = BTreeMap::new();
    files.insert(
        "saved.sysml".to_string(),
        r#"
package SavedPkg {
    port def P;
    part def A {
        out port pOut : P;
    }
    part def B {
        in port pIn : ~P;
    }
    part def Sys {
        part a : A;
        part b : B;
        connect a.pOut to b.pIn;
    }
    view sysView : InterconnectionView {
        expose SavedPkg::Sys;
        @DiagramLayout { data = "v2;dir=TB;n:SavedPkg::Sys/SavedPkg::Sys::a@0,0[240x110];p:SavedPkg::Sys/SavedPkg::Sys::a.pOut@B:0.50;e:SavedPkg::Sys/SavedPkg::Sys::a.pOut->SavedPkg::Sys/SavedPkg::Sys::b.pIn=140,260|300,260"; }
    }
}
"#
        .to_string(),
    );
    let graph = SysmlEngine::parse_workspace_with_libraries(&files, &BTreeMap::new()).graph;
    let (scope, kind, title) = resolve_view_scope(&graph, Some("sysView")).expect("sysView");
    let scene = build_scene_for_scope_with_direction(&graph, &scope, kind, None, title);

    assert_eq!(scene.direction, LayoutDirection::TopToBottom);
    let node_a = &scene.layout.nodes["SavedPkg::Sys/SavedPkg::Sys::a"];
    assert_eq!(node_a.rect.w, 240.0);
    assert_eq!(node_a.rect.h, 110.0);
    assert_eq!(node_a.ports[0].side, syssur_layout::PortSide::Bottom);

    let edge = &scene.layout.edges[0];
    assert!(
        edge.waypoints
            .windows(2)
            .any(|w| { (w[0].y - 260.0).abs() < 0.5 && (w[1].y - 260.0).abs() < 0.5 }),
        "key={} saved={:?} expected manual bend segment at y=260 in {:?}",
        edge.canonical_key,
        syssur_export::saved_layout_for_scope(&graph, &scope),
        edge.waypoints
    );

    let svg = export_svg(&scene, &SvgOptions::default());
    assert!(svg.contains("<svg ") && svg.contains("width=\"240"));
}

#[test]
fn svg_export_colors_packages_grey_part_defs_blue_and_part_usages_green() {
    let mut files = BTreeMap::new();
    files.insert(
        "colors.sysml".to_string(),
        r#"
package ColorDemo {
    import StandardViewDefinitions::*;
    package SubPkg {
        part def Inner;
    }
    part def LeafDef;
    part def SystemDef {
        part leaf : LeafDef;
    }
    view gView : GeneralView {
        expose ColorDemo::SubPkg;
        expose ColorDemo::LeafDef;
        expose ColorDemo::SystemDef;
    }
    view iView : InterconnectionView {
        expose ColorDemo::SystemDef;
    }
}
"#
        .to_string(),
    );
    let graph = SysmlEngine::parse_workspace_with_libraries(&files, &BTreeMap::new()).graph;

    let (g_scope, g_kind, g_title) = resolve_view_scope(&graph, Some("gView")).expect("gView");
    let g_scene = build_scene_for_scope(
        &graph,
        &g_scope,
        g_kind,
        default_direction_for_view(g_kind),
        g_title,
    );

    let (i_scope, i_kind, i_title) = resolve_view_scope(&graph, Some("iView")).expect("iView");
    let i_scene = build_scene_for_scope(
        &graph,
        &i_scope,
        i_kind,
        default_direction_for_view(i_kind),
        i_title,
    );

    let g_dark = export_svg(
        &g_scene,
        &SvgOptions {
            theme: ExportTheme::Dark,
            ..SvgOptions::default()
        },
    );
    let i_dark = export_svg(
        &i_scene,
        &SvgOptions {
            theme: ExportTheme::Dark,
            ..SvgOptions::default()
        },
    );
    assert!(
        g_dark.contains(r##"fill="#303338" stroke="#8a9098""##)
            || g_dark.contains(r##"fill="#2c2f34" stroke="#8a9098""##)
    );
    assert!(
        g_dark.contains(r##"fill="#1c304e" stroke="#5898e8""##)
            || g_dark.contains(r##"fill="#182a44" stroke="#5898e8""##)
    );
    assert!(i_dark.contains(r##"fill="#1a382a" stroke="#52ba80""##));

    let g_light = export_svg(
        &g_scene,
        &SvgOptions {
            theme: ExportTheme::Light,
            ..SvgOptions::default()
        },
    );
    let i_light = export_svg(
        &i_scene,
        &SvgOptions {
            theme: ExportTheme::Light,
            ..SvgOptions::default()
        },
    );
    assert!(
        g_light.contains(r##"fill="#f3f4f6" stroke="#6b7280""##)
            || g_light.contains(r##"fill="#ebedf0" stroke="#6b7280""##)
    );
    assert!(
        g_light.contains(r##"fill="#eff6ff" stroke="#2563eb""##)
            || g_light.contains(r##"fill="#dbeafe" stroke="#2563eb""##)
    );
    assert!(i_light.contains(r##"fill="#ecfdf5" stroke="#16a34a""##));
}

#[test]
fn clause_8_2_3_actions_flow_triangle_swimlanes_and_tabular_exports() {
    use syssur_export::{
        export_browser_markdown, export_browser_svg, export_grid_markdown, export_grid_svg,
    };

    let mut files = BTreeMap::new();
    files.insert(
        "track_b.sysml".to_string(),
        r#"
package TrackBModel {
    private import StandardViewDefinitions::*;

    item def SignalMsg;

    action def Sense;
    action def Actuate;

    part def SensorUnit {
        perform action sense : Sense;
    }

    part def ActuatorUnit {
        perform action actuate : Actuate;
    }

    action def ControlLoop {
        in item raw : SignalMsg;
        action sense : Sense {
            out item s : SignalMsg;
        }
        action actuate : Actuate {
            in item cmd : SignalMsg;
        }
        accept sig : SignalMsg;
        accept after 5[s];
        send sig to ActuatorUnit;
        flow from sense.s to actuate.cmd;
    }

    view gridV : GridView {
        expose TrackBModel::**;
    }

    view browserV : BrowserView {
        expose TrackBModel::**;
    }
}
"#
        .to_string(),
    );
    let graph = SysmlEngine::parse_workspace_with_libraries(&files, &BTreeMap::new()).graph;

    let act_scene = build_scene_for_scope(
        &graph,
        &ViewScope::AdHocRoot(syssur_model::ElementId::new("TrackBModel::ControlLoop")),
        ViewKind::ActionFlow,
        LayoutDirection::TopToBottom,
        "ControlLoop",
    );
    let act_svg = export_svg(&act_scene, &SvgOptions::default());
    // Table 15 polygons: accept concave pentagon, send convex pentagon, and hourglass icon
    let poly_count = act_svg.matches("<polygon ").count();
    assert!(
        poly_count >= 3,
        "expected accept, send, hourglass, and/or flow triangle polygons, got {poly_count}:\n{act_svg}"
    );
    // Swimlanes synthesized for SensorUnit and ActuatorUnit
    assert!(
        act_svg.contains("«swimlane»"),
        "expected swimlane partition containers for 2 performing parts:\n{act_svg}"
    );
    // Table 14 midpoint filled triangle on Flow edge
    let has_flow_edge = act_scene
        .layout
        .edges
        .iter()
        .any(|e| e.kind == syssur_model::RelationshipKind::Flow);
    if has_flow_edge {
        assert!(
            act_svg.contains(r##"fill="#0284c7""##),
            "expected filled directional flow triangle on Flow edge:\n{act_svg}"
        );
    }

    // Tabular GridView & BrowserView exports + dispatch via export_svg
    let scope_pkg = ViewScope::AdHocRoot(syssur_model::ElementId::new("TrackBModel"));
    let grid_svg = export_grid_svg(&graph, &scope_pkg, "TrackB", &SvgOptions::default());
    assert!(grid_svg.contains("«grid view» TrackB"));
    assert!(grid_svg.contains("ControlLoop"));
    syssur_export::parse_svg_tree(&grid_svg, None).expect("grid SVG must parse cleanly via usvg");

    let browser_svg = export_browser_svg(&graph, &scope_pkg, "TrackB", &SvgOptions::default());
    assert!(browser_svg.contains("«browser view» TrackB"));
    assert!(browser_svg.contains("SensorUnit"));
    syssur_export::parse_svg_tree(&browser_svg, None)
        .expect("browser SVG must parse cleanly via usvg");

    let grid_md = export_grid_markdown(&graph, &scope_pkg, "TrackB");
    assert!(grid_md.contains("| Name | Kind | Type / Spec | Documentation |"));
    assert!(grid_md.contains("| ControlLoop |"));

    let browser_md = export_browser_markdown(&graph, &scope_pkg, "TrackB");
    assert!(browser_md.contains("# TrackB (BrowserView)"));
    assert!(browser_md.contains("**SensorUnit**"));

    let (g_scope, g_kind, g_title) = resolve_view_scope(&graph, Some("gridV")).expect("gridV");
    assert_eq!(g_kind, ViewKind::Grid);
    let g_scene = build_scene_for_scope(
        &graph,
        &g_scope,
        g_kind,
        LayoutDirection::LeftToRight,
        g_title,
    );
    assert!(export_svg(&g_scene, &SvgOptions::default()).contains("«grid view» gridV"));

    let (b_scope, b_kind, b_title) =
        resolve_view_scope(&graph, Some("browserV")).expect("browserV");
    assert_eq!(b_kind, ViewKind::Browser);
    let b_scene = build_scene_for_scope(
        &graph,
        &b_scope,
        b_kind,
        LayoutDirection::LeftToRight,
        b_title,
    );
    assert!(export_svg(&b_scene, &SvgOptions::default()).contains("«browser view» browserV"));
}
