use super::*;

use super::parsing::load_optional_upstream_examples;

#[test]
fn resolves_custom_view_def_specialization_and_view_usage_typing() {
    let mut files = BTreeMap::new();
    files.insert(
        "views.sysml".into(),
        r#"package CompressorViews {
private import StandardViewDefinitions::*;
view overview : Structure { expose CompressorSystem::WorkshopContext; }
view maintenance : Actions { expose CompressorBehavior::ServiceCompressor; }
view states : States { expose CompressorBehavior::OperatingMode; }
view def Structure :> InterconnectionView;
view def Actions :> ActionFlowView;
view def States :> StateTransitionView;
}"#
        .into(),
    );
    let parsed = SysmlEngine::parse_workspace(&files);
    assert_eq!(
        parsed.graph.views[&ElementId::new("CompressorViews::overview")].kind,
        ViewKind::Interconnection
    );
    assert_eq!(
        parsed.graph.views[&ElementId::new("CompressorViews::maintenance")].kind,
        ViewKind::ActionFlow
    );
    assert_eq!(
        parsed.graph.views[&ElementId::new("CompressorViews::states")].kind,
        ViewKind::StateTransition
    );
    assert_eq!(
        parsed.graph.views[&ElementId::new("CompressorViews::Structure")].kind,
        ViewKind::Interconnection
    );
}

#[test]
fn extracts_sequence_views_lifelines_messages_and_orders() {
    let Some(files) = load_optional_upstream_examples(&[
        ("seq_model.sysml", "sequences/model.sysml"),
        ("seq_views.sysml", "sequences/views.sysml"),
        ("ac_seq.sysml", "air-compressor/sequence.sysml"),
        ("ac_views.sysml", "air-compressor/views.sysml"),
    ]) else {
        return;
    };

    let parsed = SysmlEngine::parse_workspace(&files).graph;
    assert_eq!(
        parsed.views[&ElementId::new("InteractionViews::exchange")].kind,
        ViewKind::Sequence
    );
    assert_eq!(
        parsed.views[&ElementId::new("CompressorViews::startupSequence")].kind,
        ViewKind::Sequence
    );

    let exchange = parsed
        .sequences
        .get(&ElementId::new("SequenceExample::Exchange"))
        .expect("Exchange SequenceNode");
    assert!(exchange.is_def);
    assert_eq!(exchange.lifelines.len(), 2);
    assert_eq!(exchange.lifelines[0].name, "client");
    assert_eq!(exchange.lifelines[0].events.len(), 2);
    assert_eq!(exchange.lifelines[1].name, "server");
    assert_eq!(exchange.lifelines[1].events.len(), 2);
    assert_eq!(exchange.messages.len(), 2);
    assert_eq!(exchange.messages[0].name.as_deref(), Some("request"));
    assert_eq!(exchange.messages[0].payload.as_deref(), Some("Request"));
    assert_eq!(exchange.messages[0].source, "client.sent");
    assert_eq!(exchange.messages[0].target, "server.received");
    assert_eq!(exchange.messages[1].name.as_deref(), Some("reply"));
    assert_eq!(exchange.messages[1].payload.as_deref(), Some("Reply"));
    assert_eq!(exchange.orders.len(), 1);
    assert_eq!(exchange.orders[0].before, "server.received");
    assert_eq!(exchange.orders[0].after, "server.sent");

    let startup = parsed
        .sequences
        .get(&ElementId::new("CompressorSequence::Startup"))
        .expect("Startup SequenceNode");
    assert_eq!(startup.lifelines.len(), 5);
    assert_eq!(startup.messages.len(), 7);
    assert!(
        !startup.orders.is_empty(),
        "expected then event occurrence ordering inside Startup lifelines"
    );
}

#[test]
fn extracts_inline_sequence_view_lifelines_messages_and_orders() {
    let mut files = BTreeMap::new();
    files.insert(
        "ping_pong.sysml".into(),
        r#"package PingPongModel {
    private import StandardViewDefinitions::*;
    item def Ping;
    item def Pong;
    occurrence def PingPong {
        part sender {
            event occurrence pingOut;
            then event occurrence pongIn;
        }
        part responder {
            event occurrence pingIn;
            then event occurrence pongOut;
        }
        message ping of Ping from sender.pingOut to responder.pingIn;
        message pong of Pong from responder.pongOut to sender.pongIn;
    }
    package PingPongViews {
        private import StandardViewDefinitions::*;
        view pingPong : sv {
            expose PingPongModel::PingPong;
        }
    }
}"#
        .into(),
    );

    let parsed = SysmlEngine::parse_workspace(&files).graph;
    assert_eq!(
        parsed.views[&ElementId::new("PingPongModel::PingPongViews::pingPong")].kind,
        ViewKind::Sequence
    );

    let seq = parsed
        .sequences
        .get(&ElementId::new("PingPongModel::PingPong"))
        .expect("PingPong SequenceNode");
    assert!(seq.is_def);
    assert_eq!(seq.lifelines.len(), 2);
    assert_eq!(seq.lifelines[0].name, "sender");
    assert_eq!(seq.lifelines[0].events.len(), 2);
    assert_eq!(seq.lifelines[1].name, "responder");
    assert_eq!(seq.lifelines[1].events.len(), 2);
    assert_eq!(seq.messages.len(), 2);
    assert_eq!(seq.messages[0].name.as_deref(), Some("ping"));
    assert_eq!(seq.messages[0].payload.as_deref(), Some("Ping"));
    assert_eq!(seq.messages[1].name.as_deref(), Some("pong"));
    assert_eq!(seq.messages[1].payload.as_deref(), Some("Pong"));
    assert!(
        !seq.orders.is_empty(),
        "expected then event occurrence ordering inside PingPong lifelines"
    );
}

#[test]
fn extracts_library_package_flags_and_all_standard_view_definitions() {
    let mut files = BTreeMap::new();
    files.insert(
        "libs.sysml".into(),
        r#"library package CustomLib {
private import StandardViewDefinitions::*;
part def Sensor;
}
standard library package FakeStd {
part def Actuator;
}
package UserViews {
private import StandardViewDefinitions::*;
view v1 : gv;
view v2 : iv;
view v3 : afv;
view v4 : stv;
view v5 : sv;
view v6 : gev;
view v7 : grv;
view v8 : bv;
view def TreeView :> GeneralView;
view treeV : TreeView;
}"#
        .into(),
    );
    let parsed = SysmlEngine::parse_workspace(&files).graph;
    let custom_lib = &parsed.packages[&ElementId::new("CustomLib")];
    assert!(custom_lib.is_library);
    assert!(!custom_lib.is_standard);
    assert_eq!(custom_lib.stereotype(), "«library»");

    let fake_std = &parsed.packages[&ElementId::new("FakeStd")];
    assert!(fake_std.is_library);
    assert!(fake_std.is_standard);
    assert_eq!(fake_std.stereotype(), "«standard library»");

    assert_eq!(
        parsed.views[&ElementId::new("UserViews::v1")].kind,
        ViewKind::General
    );
    assert_eq!(
        parsed.views[&ElementId::new("UserViews::v2")].kind,
        ViewKind::Interconnection
    );
    assert_eq!(
        parsed.views[&ElementId::new("UserViews::v3")].kind,
        ViewKind::ActionFlow
    );
    assert_eq!(
        parsed.views[&ElementId::new("UserViews::v4")].kind,
        ViewKind::StateTransition
    );
    assert_eq!(
        parsed.views[&ElementId::new("UserViews::v5")].kind,
        ViewKind::Sequence
    );
    assert_eq!(
        parsed.views[&ElementId::new("UserViews::v6")].kind,
        ViewKind::Geometry
    );
    assert_eq!(
        parsed.views[&ElementId::new("UserViews::v7")].kind,
        ViewKind::Grid
    );
    assert_eq!(
        parsed.views[&ElementId::new("UserViews::v8")].kind,
        ViewKind::Browser
    );
    assert_eq!(
        parsed.views[&ElementId::new("UserViews::treeV")].kind,
        ViewKind::General
    );
}

#[test]
fn evaluates_ptc_25_04_31_package_and_view_metadata_filters() {
    let Some(src) = optional_ptc_25_04_31_fixture() else {
        return;
    };
    let mut files = BTreeMap::new();
    files.insert("ptc-25-04-31.sysml".into(), src);
    files.insert(
        "bracketed.sysml".into(),
        r#"package BracketedDemo {
metadata def Safety { attribute isMandatory : ScalarValues::Boolean; }
metadata def Security;
package Src {
    part fender { @Safety { isMandatory = true; } }
    part lock { @Security; }
}
package OnlySafety {
    private import Src::**[@Safety];
}
}"#
        .into(),
    );
    let graph = SysmlEngine::parse_workspace(&files).graph;

    let safety_group = graph
        .packages
        .iter()
        .find(|(id, _)| id.short_name() == "SafetyGroup")
        .map(|(_, p)| p)
        .expect("SafetyGroup package");
    assert!(safety_group
        .filtered_members
        .iter()
        .any(|m| m.short_name() == "bumper"));
    assert!(safety_group
        .filtered_members
        .iter()
        .any(|m| m.short_name() == "seatBelt"));
    assert!(safety_group
        .filtered_members
        .iter()
        .any(|m| m.short_name() == "driverAirBag"));
    assert!(!safety_group
        .filtered_members
        .iter()
        .any(|m| m.short_name() == "keylessEntry"));
    assert!(!safety_group
        .filtered_members
        .iter()
        .any(|m| m.short_name() == "alarm"));

    let sec_group = graph
        .packages
        .iter()
        .find(|(id, _)| id.short_name() == "SecurityGroup")
        .map(|(_, p)| p)
        .expect("SecurityGroup package");
    assert!(sec_group
        .filtered_members
        .iter()
        .any(|m| m.short_name() == "keylessEntry"));
    assert!(sec_group
        .filtered_members
        .iter()
        .any(|m| m.short_name() == "alarm"));
    assert!(!sec_group
        .filtered_members
        .iter()
        .any(|m| m.short_name() == "bumper"));

    let both_group = graph
        .packages
        .iter()
        .find(|(id, _)| id.short_name() == "SafetyandSecurityGroup")
        .map(|(_, p)| p)
        .expect("SafetyandSecurityGroup package");
    for expected in [
        "bumper",
        "keylessEntry",
        "alarm",
        "seatBelt",
        "driverAirBag",
    ] {
        assert!(
            both_group
                .filtered_members
                .iter()
                .any(|m| m.short_name() == expected),
            "expected {expected} in SafetyandSecurityGroup, got {:?}",
            both_group.filtered_members
        );
    }

    let mandatory_group = graph
        .packages
        .iter()
        .find(|(id, _)| id.short_name() == "MandatorySafetyGroup")
        .map(|(_, p)| p)
        .expect("MandatorySafetyGroup package");
    assert!(mandatory_group
        .filtered_members
        .iter()
        .any(|m| m.short_name() == "bumper"));
    assert!(mandatory_group
        .filtered_members
        .iter()
        .any(|m| m.short_name() == "seatBelt"));
    assert!(!mandatory_group
        .filtered_members
        .iter()
        .any(|m| m.short_name() == "driverAirBag"));
    assert!(!mandatory_group
        .filtered_members
        .iter()
        .any(|m| m.short_name() == "alarm"));

    let only_safety = graph
        .packages
        .get(&ElementId::new("BracketedDemo::OnlySafety"))
        .expect("OnlySafety package");
    assert!(only_safety
        .filtered_members
        .iter()
        .any(|m| m.short_name() == "fender"));
    assert!(!only_safety
        .filtered_members
        .iter()
        .any(|m| m.short_name() == "lock"));

    let safety_view = graph
        .views
        .values()
        .find(|v| v.name == "vehiclePartsTree_Safety")
        .expect("vehiclePartsTree_Safety view");
    assert!(
        safety_view
            .element_filters
            .iter()
            .any(|f| f.contains("PartUsage")),
        "expected inherited PartUsage filter: {:?}",
        safety_view.element_filters
    );
    assert!(
        safety_view.filter_exprs.len() >= 2,
        "expected inherited PartUsage + @Safety filter_exprs: {:?}",
        safety_view.filter_exprs
    );
}

#[test]
fn extracts_view_render_clauses_and_inherits_rendering() {
    let Some(src) = optional_ptc_25_04_31_fixture() else {
        return;
    };
    let mut files = BTreeMap::new();
    files.insert("ptc-25-04-31.sysml".into(), src);
    files.insert(
        "render_views.sysml".into(),
        r#"package RenderDemo {
private import Views::*;
view customIc {
    render asInterconnectionDiagram;
}
view customTable {
    render asElementTable;
}
view customText {
    render asTextualNotation;
}
}"#
        .into(),
    );
    let graph = SysmlEngine::parse_workspace(&files).graph;

    let tree_view = graph
        .views
        .values()
        .find(|v| v.name == "TreeView")
        .expect("TreeView");
    assert_eq!(tree_view.kind, ViewKind::General);
    assert!(tree_view
        .rendering
        .as_deref()
        .is_some_and(|r| r.ends_with("asTreeDiagram")));

    let parts_tree_view = graph
        .views
        .values()
        .find(|v| v.name == "PartsTreeView")
        .expect("PartsTreeView");
    assert_eq!(parts_tree_view.kind, ViewKind::General);
    assert!(parts_tree_view
        .rendering
        .as_deref()
        .is_some_and(|r| r.ends_with("asTreeDiagram")));

    let safety_view = graph
        .views
        .values()
        .find(|v| v.name == "vehiclePartsTree_Safety")
        .expect("vehiclePartsTree_Safety");
    assert_eq!(safety_view.kind, ViewKind::General);
    assert!(safety_view
        .rendering
        .as_deref()
        .is_some_and(|r| r.ends_with("asTreeDiagram")));

    let ic = &graph.views[&ElementId::new("RenderDemo::customIc")];
    assert_eq!(ic.kind, ViewKind::Interconnection);
    assert!(ic
        .rendering
        .as_deref()
        .is_some_and(|r| r.ends_with("asInterconnectionDiagram")));

    let tbl = &graph.views[&ElementId::new("RenderDemo::customTable")];
    assert_eq!(tbl.kind, ViewKind::Grid);
    assert!(tbl
        .rendering
        .as_deref()
        .is_some_and(|r| r.ends_with("asElementTable")));

    let txt = &graph.views[&ElementId::new("RenderDemo::customText")];
    assert!(txt
        .rendering
        .as_deref()
        .is_some_and(|r| r.ends_with("asTextualNotation")));
}

#[test]
fn extracts_view_doc_viewpoints_filters_rendering_and_satisfy_links() {
    let mut files = BTreeMap::new();
    files.insert(
        "views.sysml".into(),
        r#"package ViewsPkg {
    viewpoint def SecurityVP;
    viewpoint secVp : SecurityVP;
    rendering def GraphVizRender;
    rendering graphVizRender : GraphVizRender;

    view def BasePartsView {
        doc /* Base view definition for structural parts */
        satisfy secVp;
        filter @SysML::PartUsage;
        render asElementDiagram;
    }

    view vehiclePartsView : BasePartsView {
        doc /* Vehicle parts focus */
        expose ViewsPkg::*;
        filter @SysML::PortUsage;
        render graphVizRender;
        satisfy secVp;
    }
}"#
        .into(),
    );
    let parsed = SysmlEngine::parse_workspace(&files);
    let errors: Vec<_> = parsed
        .graph
        .diagnostics
        .iter()
        .filter(|d| matches!(d.severity, DiagnosticSeverity::Error))
        .collect();
    assert!(errors.is_empty(), "unexpected errors: {errors:?}");
    let graph = &parsed.graph;

    let vdef = &graph.views[&ElementId::new("ViewsPkg::BasePartsView")];
    assert!(!vdef.is_usage);
    assert_eq!(
        vdef.doc.as_deref(),
        Some("Base view definition for structural parts")
    );
    assert_eq!(vdef.viewpoints, vec!["secVp".to_string()]);
    assert_eq!(vdef.rendering.as_deref(), Some("asElementDiagram"));
    assert!(
        !vdef.filter_expressions_raw.is_empty(),
        "expected raw filter expression on view def, got: {:?}",
        vdef.filter_expressions_raw
    );

    let vusage = &graph.views[&ElementId::new("ViewsPkg::vehiclePartsView")];
    assert!(vusage.is_usage);
    assert_eq!(vusage.doc.as_deref(), Some("Vehicle parts focus"));
    assert_eq!(vusage.expose_patterns, vec!["ViewsPkg::*".to_string()]);
    assert_eq!(vusage.viewpoints, vec!["secVp".to_string()]);
    assert_eq!(vusage.rendering.as_deref(), Some("graphVizRender"));
    assert!(
        !vusage.filter_expressions_raw.is_empty(),
        "expected raw filter expression on view usage, got: {:?}",
        vusage.filter_expressions_raw
    );
    assert!(
        graph.trace_links.iter().any(|l| {
            l.kind == RelationshipKind::Satisfy
                && l.requirement == ElementId::new("secVp")
                && l.target == "ViewsPkg::vehiclePartsView"
        }),
        "expected Satisfy TraceLink for view -> viewpoint, got: {:?}",
        graph.trace_links
    );
}

#[test]
fn extracts_view_diagram_layout_without_polluting_metadata_or_formatter() {
    let mut files = BTreeMap::new();
    let src = r#"package LayoutPkg {
    part def Battery;
    view def CustomView {
        @DiagramLayout { data = "v2;dir=TB;n:LayoutPkg::Battery@10,20"; }
    }
    view mainView : CustomView {
        expose LayoutPkg::*;
        @DiagramLayout { data = "v2;dir=LR;n:LayoutPkg::Battery@40,-15[180x85]"; }
    }
}
"#;
    files.insert("layout.sysml".into(), src.into());
    let parsed = SysmlEngine::parse_workspace(&files);
    let errors: Vec<_> = parsed
        .graph
        .diagnostics
        .iter()
        .filter(|d| {
            matches!(
                d.severity,
                DiagnosticSeverity::Error | DiagnosticSeverity::Warning
            )
        })
        .collect();
    assert!(errors.is_empty(), "unexpected errors/warnings: {errors:?}");

    let vdef = &parsed.graph.views[&ElementId::new("LayoutPkg::CustomView")];
    assert_eq!(
        vdef.layout_data.as_deref(),
        Some("v2;dir=TB;n:LayoutPkg::Battery@10,20")
    );
    let vusage = &parsed.graph.views[&ElementId::new("LayoutPkg::mainView")];
    assert_eq!(
        vusage.layout_data.as_deref(),
        Some("v2;dir=LR;n:LayoutPkg::Battery@40,-15[180x85]")
    );
    assert!(
        !parsed
            .graph
            .metadata_annotations
            .iter()
            .any(|a| a.metaclass.contains("DiagramLayout")),
        "DiagramLayout should be excluded from metadata_annotations"
    );

    let formatted = SysmlEngine::format_source(src);
    let mut fmt_files = BTreeMap::new();
    fmt_files.insert("layout.sysml".into(), formatted);
    let reparsed = SysmlEngine::parse_workspace(&fmt_files);
    assert_eq!(
        reparsed.graph.views[&ElementId::new("LayoutPkg::mainView")]
            .layout_data
            .as_deref(),
        Some("v2;dir=LR;n:LayoutPkg::Battery@40,-15[180x85]")
    );
}

#[test]
fn extracts_vehicle_geometry_and_coordinate_frames() {
    assert_eq!(
        crate::units::parse_length_to_micrometers("22/2*25.4 + 110 [mm]"),
        Some(389_400)
    );
    assert_eq!(crate::units::parse_angle_degrees("-90['°']"), Some(-90.0));
    assert_eq!(crate::units::parse_angle_degrees("90 ['°']"), Some(90.0));

    let src = r#"package VehicleGeometryAndCoordinateFrames {
    private import SI::*;
    private import ShapeItems::*;
    private import SpatialItems::*;
    private import MeasurementReferences::CoordinateFrame;
    private import MeasurementReferences::TranslationRotationSequence;
    private import MeasurementReferences::Translation;
    private import MeasurementReferences::Rotation;
    private import Collections::Array;
    private import ScalarValues::Real;

    part def Vehicle :> SpatialItem;

    part def Chassis :> SpatialItem {
        item :>> shape = new Box(4800 [mm], 1840 [mm], 1350 [mm]);
    }

    part def Wheel :> SpatialItem {
        item :>> shape : Cylinder {
            :>> radius = 22/2*25.4 + 110 [mm];
            :>> height = 220 [mm];
        }
        part lugBolts : LugBolt[1..5] :> subSpatialParts;
    }

    part def LugBolt :> SpatialItem {
        item :>> shape : Cylinder {
            :>> radius = 14 [mm];
            :>> height = 40 [mm];
        }
    }

    part vehicle : Vehicle, SpatialItem {
        attribute datum :>> coordinateFrame {
            :>> mRefs = (mm, mm, mm);
        }

        part chassis : Chassis[1] :> componentParts {
            attribute :>> coordinateFrame {
                attribute :>> transformation : TranslationRotationSequence {
                    attribute :>> source = datum;
                    attribute :>> elements = new Translation((-(shape as Box).length/2, -(shape as Box).width/2, 0)[datum]);
                }
            }
        }

        private attribute plusXAxis : Array { :>> dimensions = 3; :>> elements : Real[3] = (1, 0, 0); }
        private attribute frontWheelXShift : Real = 1670;
        private attribute rearWheelXShift : Real = -1820;
        private attribute wheelYShift : Real = 720;

        part leftFrontWheel : Wheel[1] :> componentParts {
            attribute :>> coordinateFrame {
                attribute :>> transformation : TranslationRotationSequence {
                    attribute :>> source = datum;
                    attribute :>> elements = (new Translation((frontWheelXShift, wheelYShift, 80)[datum]), new Rotation(plusXAxis[datum], -90['°']));
                }
            }
        }
        part rightFrontWheel : Wheel[1] :> componentParts {
            attribute :>> coordinateFrame {
                attribute :>> transformation : TranslationRotationSequence {
                    attribute :>> source = datum;
                    attribute :>> elements = (new Translation((frontWheelXShift, -wheelYShift, 80)[datum]), new Rotation((1, 0, 0)[datum], 90['°']));
                }
            }
        }
        part leftRearWheel : Wheel[1] :> componentParts {
            attribute :>> coordinateFrame {
                attribute :>> transformation : TranslationRotationSequence {
                    attribute :>> source = datum;
                    attribute :>> elements = (new Translation((rearWheelXShift, wheelYShift, 80)[datum]), new Rotation((1, 0, 0)[datum], 90['°']));
                }
            }
        }
        part rightRearWheel : Wheel[1] :> componentParts {
            attribute :>> coordinateFrame {
                attribute :>> transformation : TranslationRotationSequence {
                    attribute :>> source = datum;
                    attribute :>> elements = (new Translation((rearWheelXShift, -wheelYShift, 80)[datum]), new Rotation((-1, 0, 0)[datum], 90['°']));
                }
            }
        }
    }
}"#;

    let mut files = BTreeMap::new();
    files.insert("vehicle_geom.sysml".into(), src.into());
    let graph = SysmlEngine::parse_workspace(&files).graph;

    // Templates on part defs
    let chassis_tpl = graph
        .geometry_items
        .values()
        .find(|g| g.is_definition_template && g.name == "Chassis")
        .expect("Chassis template geometry");
    assert_eq!(chassis_tpl.shape_kind, ShapeKind::Box);
    assert_eq!(chassis_tpl.length_um, Some(4_800_000));
    assert_eq!(chassis_tpl.width_um, Some(1_840_000));
    assert_eq!(chassis_tpl.height_um, Some(1_350_000));

    let wheel_tpl = graph
        .geometry_items
        .values()
        .find(|g| g.is_definition_template && g.name == "Wheel")
        .expect("Wheel template geometry");
    assert_eq!(wheel_tpl.shape_kind, ShapeKind::Cylinder);
    assert_eq!(wheel_tpl.radius_um, Some(389_400));
    assert_eq!(wheel_tpl.height_um, Some(220_000));

    let bolt_tpl = graph
        .geometry_items
        .values()
        .find(|g| g.is_definition_template && g.name == "LugBolt")
        .expect("LugBolt template geometry");
    assert_eq!(bolt_tpl.shape_kind, ShapeKind::Cylinder);
    assert_eq!(bolt_tpl.radius_um, Some(14_000));
    assert_eq!(bolt_tpl.height_um, Some(40_000));

    // Concrete vehicle assembly instances
    let concrete: Vec<_> = graph
        .geometry_items
        .values()
        .filter(|g| !g.is_definition_template)
        .collect();
    assert_eq!(
        concrete.len(),
        5,
        "expected chassis + 4 wheels, got: {concrete:?}"
    );

    let chassis = concrete
        .iter()
        .find(|g| g.name == "chassis")
        .expect("chassis instance");
    assert_eq!(chassis.shape_kind, ShapeKind::Box);
    assert!(chassis.box_corner_origin);
    assert_eq!(chassis.position_um, [-2_400_000, -920_000, 0]);

    let lfw = concrete
        .iter()
        .find(|g| g.name == "leftFrontWheel")
        .expect("leftFrontWheel instance");
    assert_eq!(lfw.shape_kind, ShapeKind::Cylinder);
    assert_eq!(lfw.radius_um, Some(389_400));
    assert_eq!(lfw.height_um, Some(220_000));
    assert_eq!(lfw.position_um, [1_670_000, 720_000, 80_000]);
    // Local +Z axis rotated -90° around +X points along +Y
    let axle_dir = lfw.transform_dir([0.0, 0.0, 1.0]);
    assert!(axle_dir[0].abs() < 1e-5);
    assert!((axle_dir[1] - 1.0).abs() < 1e-5);
    assert!(axle_dir[2].abs() < 1e-5);

    let rrw = concrete
        .iter()
        .find(|g| g.name == "rightRearWheel")
        .expect("rightRearWheel instance");
    assert_eq!(rrw.position_um, [-1_820_000, -720_000, 80_000]);
    let rrw_axle = rrw.transform_dir([0.0, 0.0, 1.0]);
    assert!(rrw_axle[0].abs() < 1e-5);
    assert!((rrw_axle[1].abs() - 1.0).abs() < 1e-5);
    assert!(rrw_axle[2].abs() < 1e-5);
}

#[test]
fn extracts_car_with_shape_and_csg_forward_engine_assembly() {
    let src = r#"package CarWithShapeAndCSG {
    private import SpatialItems::*;
    private import ShapeItems::*;
    private import MeasurementReferences::CoordinateFrame;
    private import MeasurementReferences::TranslationRotationSequence;
    private import MeasurementReferences::Translation;
    private import SI::*;

    part def Car :> SpatialItem {
        item :>> shape = new Cuboid(4800 [mm], 1840 [mm], 1350 [mm]);
        attribute datum :>> coordinateFrame {
            :>> mRefs = (mm, mm, mm);
        }
        part powerSource : Engine [1] :> componentParts {
            :>> ecf {
                :>> mRefs = datum.mRefs;
                :>> transformation : TranslationRotationSequence {
                    :>> source = datum;
                    :>> elements = ( new Translation((3800, (1840-190)/2, 40)[datum]) );
                }
            }
        }
    }

    part def Engine :> SpatialItem {
        item :>> shape [1];
        attribute <ecf> engineCoordinateFrame :>> coordinateFrame;

        part rawEngineBlock :> subSpatialParts [1] {
            item :>> shape : Box [1] {
                :>> length = 300 [mm];
                :>> width = 190 [mm];
                :>> height = 330 [mm];
            }
        }

        private attribute rearCylinderSpacing = 90 [mm];
        private item cylinder1 :> subSpatialParts [1] {
            item :>> shape : Cylinder [1] {
                :>> radius = 55 [mm];
                :>> height = 350 [mm];
            }
            attribute :>> coordinateFrame {
                :>> transformation : TranslationRotationSequence {
                    :>> source = ecf;
                    :>> elements = (new Translation( (rearCylinderSpacing, rawEngineBlock.shape.width/2, -10)[ecf]));
                }
            }
        }

        private attribute cylinderSpacing = 2*cylinder1.shape.radius + 20 [mm];
        private item cylinder2 :> subSpatialParts [1] {
            item :>> shape : Cylinder [1] {
                :>> radius = cylinder1.shape.radius;
                :>> height = cylinder1.shape.height;
            }
            attribute :>> coordinateFrame {
                :>> transformation : TranslationRotationSequence {
                    :>> source = ecf;
                    :>> elements = ( new Translation((rearCylinderSpacing + cylinderSpacing, rawEngineBlock.shape.width/2, -10)[ecf]) );
                }
            }
        }

        attribute :> differencesOf[1] {
            item :>> elements = (rawEngineBlock, cylinder1, cylinder2);
        }
    }
}"#;
    let mut files = BTreeMap::new();
    files.insert("car_csg.sysml".into(), src.into());
    let graph = SysmlEngine::parse_workspace(&files).graph;

    let visible: Vec<_> = graph
        .geometry_items
        .values()
        .filter(|g| !g.is_definition_template)
        .collect();
    assert_eq!(
        visible.len(),
        4,
        "expected Car + powerSource.(rawEngineBlock, cylinder1, cylinder2), got: {visible:?}"
    );

    let car = visible
        .iter()
        .find(|g| g.name == "Car")
        .expect("Car cuboid");
    assert_eq!(car.shape_kind, ShapeKind::Box);
    assert!(car.box_corner_origin);
    assert_eq!(car.length_um, Some(4_800_000));
    assert_eq!(car.width_um, Some(1_840_000));
    assert_eq!(car.height_um, Some(1_350_000));

    let block = visible
        .iter()
        .find(|g| g.name == "powerSource.rawEngineBlock")
        .expect("placed rawEngineBlock");
    assert_eq!(block.shape_kind, ShapeKind::Box);
    assert_eq!(block.csg_role, syssur_model::CsgRole::Solid);
    assert_eq!(block.position_um, [3_800_000, 825_000, 40_000]);

    let c1 = visible
        .iter()
        .find(|g| g.name == "powerSource.cylinder1")
        .expect("placed cylinder1 cutout");
    assert_eq!(c1.shape_kind, ShapeKind::Cylinder);
    assert_eq!(c1.csg_role, syssur_model::CsgRole::Cutout);
    assert_eq!(c1.radius_um, Some(55_000));
    assert_eq!(c1.height_um, Some(350_000));
    assert_eq!(c1.position_um, [3_890_000, 920_000, 30_000]);

    let c2 = visible
        .iter()
        .find(|g| g.name == "powerSource.cylinder2")
        .expect("placed cylinder2 cutout");
    assert_eq!(c2.shape_kind, ShapeKind::Cylinder);
    assert_eq!(c2.csg_role, syssur_model::CsgRole::Cutout);
    assert_eq!(c2.radius_um, Some(55_000));
    assert_eq!(c2.height_um, Some(350_000));
    assert_eq!(c2.position_um, [4_020_000, 920_000, 30_000]);
}

#[test]
fn extracts_simple_quadcopter_composite_geometry_and_trig_cone() {
    let src = r#"package SimpleQuadcopter {
    private import SI::*;
    private import SpatialItems::*;
    private import ShapeItems::*;
    private import RealFunctions::sqrt;
    private import TrigFunctions::pi;
    private import TrigFunctions::tan;
    private import MeasurementReferences::TranslationRotationSequence;
    private import MeasurementReferences::Translation;
    private import MeasurementReferences::Rotation;

    part motorShape : SpatialItem {
        item :>> shape : Cylinder {
            :>> radius = 18 [mm];
            :>> height = 30 [mm];
        }
    }

    part def Strut :> SpatialItem {
        part rawStrut :> subSpatialParts {
            item :>> shape : Box {
                :>> length = 160 [mm];
                :>> width = 15 [mm];
                :>> height = 8 [mm];
            }
            attribute :>> coordinateFrame {
                :>> transformation : TranslationRotationSequence {
                    :>> elements = (new Translation((0, shape.width/2, 0)[source]));
                }
            }
        }
        part motorCutout :> subSpatialParts {
            item :>> shape = motorShape.shape;
            attribute :>> coordinateFrame {
                :>> transformation : TranslationRotationSequence {
                    :>> elements = (new Translation((175, 0, -1)[source]));
                }
            }
        }
        attribute :> differencesOf[1] {
            item :>> elements = (rawStrut, motorCutout);
        }
    }

    part def Camera :> SpatialItem {
        part cameraHousing :> subSpatialParts {
            item :>> shape : Cylinder {
                :>> radius = 15 [mm];
                :>> height = 24 [mm];
            }
        }
        item fieldOfView :> subSpatialParts {
            item :>> shape : Cone {
                :>> radius = height * tan(20 * pi/180) [mm];
                :>> height = 500 [mm];
            }
            attribute :>> coordinateFrame {
                :>> transformation : TranslationRotationSequence {
                    :>> elements = (new Rotation((0, 1, 0)[source], 180['°']));
                }
            }
        }
    }

    part quadCopter : SpatialItem {
        attribute datum :>> coordinateFrame { :>> mRefs = (mm, mm, mm); }
        private attribute xStrut : LengthValue = 49.60[mm];
        private attribute yStrut : LengthValue = 24.65[mm];
        private attribute zStrut : LengthValue = 25[mm];

        part strut1 : Strut :> subSpatialParts {
            attribute :>> coordinateFrame {
                :>> transformation : TranslationRotationSequence {
                    :>> elements = (new Translation((xStrut.num, yStrut.num, zStrut.num)[source]),
                                    new Rotation((0, 0, 1)[source], 45['°']));
                }
            }
        }
        part camera : Camera :> subSpatialParts {
            attribute :>> coordinateFrame {
                :>> transformation : TranslationRotationSequence {
                    :>> elements = (new Translation((59, 0, 2)[source]),
                                    new Rotation((0, 1, 0)[source], 50['°']));
                }
            }
        }
    }
}"#;
    let mut files = BTreeMap::new();
    files.insert("quad.sysml".into(), src.into());
    let graph = SysmlEngine::parse_workspace(&files).graph;

    let visible: Vec<_> = graph
        .geometry_items
        .values()
        .filter(|g| !g.is_definition_template)
        .collect();
    assert_eq!(visible.len(), 4, "expected strut1.(rawStrut, motorCutout) + camera.(cameraHousing, fieldOfView), got: {visible:?}");

    let cutout = visible
        .iter()
        .find(|g| g.name == "strut1.motorCutout")
        .expect("strut1.motorCutout");
    assert_eq!(cutout.shape_kind, ShapeKind::Cylinder);
    assert_eq!(cutout.csg_role, syssur_model::CsgRole::Cutout);
    assert_eq!(cutout.radius_um, Some(18_000));
    assert_eq!(cutout.height_um, Some(30_000));

    let fov = visible
        .iter()
        .find(|g| g.name == "camera.fieldOfView")
        .expect("camera.fieldOfView");
    assert_eq!(fov.shape_kind, ShapeKind::Cone);
    assert_eq!(fov.height_um, Some(500_000));
    let expected_r_um = (500_000.0 * (20.0_f64.to_radians()).tan()).round() as i64;
    assert!(
        (fov.radius_um.unwrap() - expected_r_um).abs() <= 2,
        "expected cone radius ~{expected_r_um} um, got {:?}",
        fov.radius_um
    );
}

#[test]
fn extracts_part_def_and_part_usage_interaction_sequences_with_event_occurrences() {
    let src_main = r#"package ServerSequenceModel {
    part def PubSubSequence {
        part producer[1] {
            event occurrence publish_source_event;
        }
        message publish_message from producer.publish_source_event to server.publish_target_event;
        part server[1] {
            event occurrence subscribe_target_event;
            then event occurrence publish_target_event;
            then event occurrence deliver_source_event;
        }
        message subscribe_message from consumer.subscribe_source_event to server.subscribe_target_event;
        message deliver_message from server.deliver_source_event to consumer.deliver_target_event;
        part consumer {
            event occurrence subscribe_source_event;
            then event occurrence deliver_target_event;
        }
    }
}"#;
    let src_outside = r#"package ServerSequenceModelOutside {
    public import ServerSequenceModel::*;
    part def PubSubSequenceOutside :> PubSubSequence {
        part :>> producer {
            event publish_source_event = publish_message.start;
        }
        part :>> server {
            event occurrence :>> subscribe_target_event = subscribe_message.done;
            then event occurrence :>> publish_target_event = publish_message.done;
            then event occurrence :>> deliver_source_event = deliver_message.start;
        }
        part :>> consumer {
            event occurrence :>> subscribe_source_event = subscribe_message.start;
            then event occurrence :>> deliver_target_event = deliver_message.done;
        }
    }
}"#;
    let src_realization = r#"package ServerSequenceRealization_2 {
    private import ServerSequenceModel::*;
    part realization_2 : PubSubSequence {
        part :>> producer {
            event producerBehavior.publish[1] :>> publish_source_event;
        }
        part :>> server {
            event serverBehavior.subscribing.accepter[1] :>> subscribe_target_event;
            event serverBehavior.delivering.accepter[1] :>> publish_target_event;
            event serverBehavior.delivering.effect[1] :>> deliver_source_event;
        }
        part :>> consumer {
            event consumerBehavior.subscribe[1] :>> subscribe_source_event;
            event consumerBehavior.delivery[1] :>> deliver_target_event;
        }
        flow :>> publish_message {
            end :>> source ::> producer.publicationPort;
            end :>> target ::> server.publicationPort;
        }
        flow :>> subscribe_message {
            end :>> source ::> consumer.subscriptionPort;
            end :>> target ::> server.subscriptionPort;
        }
        flow :>> deliver_message {
            end :>> source ::> server;
            end :>> target ::> consumer;
        }
    }
}"#;

    let mut files = BTreeMap::new();
    files.insert("main.sysml".into(), src_main.into());
    files.insert("outside.sysml".into(), src_outside.into());
    files.insert("realization.sysml".into(), src_realization.into());
    let graph = SysmlEngine::parse_workspace(&files).graph;

    let seq = graph
        .sequences
        .get(&ElementId::new("ServerSequenceModel::PubSubSequence"))
        .expect("PubSubSequence should be extracted as SequenceNode");
    assert_eq!(seq.lifelines.len(), 3);
    assert_eq!(seq.messages.len(), 3);
    assert_eq!(
        seq.orders.len(),
        3,
        "expected 3 `then` event orders (2 on server + 1 on consumer), got: {:?}",
        seq.orders
    );
    let server_ll = seq
        .lifelines
        .iter()
        .find(|l| l.name == "server")
        .expect("server lifeline");
    assert_eq!(server_ll.events.len(), 3);

    let out_seq = graph
        .sequences
        .get(&ElementId::new(
            "ServerSequenceModelOutside::PubSubSequenceOutside",
        ))
        .expect("PubSubSequenceOutside should be extracted as SequenceNode");
    assert_eq!(out_seq.lifelines.len(), 3);
    assert_eq!(
        out_seq.messages.len(),
        3,
        "expected 3 messages synthesized from .start/.done bindings, got: {:?}",
        out_seq.messages
    );
    assert_eq!(out_seq.orders.len(), 3);

    let real_seq = graph
        .sequences
        .get(&ElementId::new(
            "ServerSequenceRealization_2::realization_2",
        ))
        .expect("realization_2 part usage should be extracted as SequenceNode");
    assert_eq!(real_seq.lifelines.len(), 3);
    assert_eq!(real_seq.messages.len(), 3);
    assert_eq!(
        real_seq.orders.len(),
        3,
        "realization_2 should inherit 3 chronological `then` orders from PubSubSequence: {:?}",
        real_seq.orders
    );
    fn msg_by_name<'a>(
        s: &'a syssur_model::SequenceNode,
        name: &str,
    ) -> &'a syssur_model::SequenceMessage {
        s.messages
            .iter()
            .find(|m| m.name.as_deref() == Some(name))
            .unwrap_or_else(|| panic!("missing message {name} in {}", s.id))
    }
    let pub_m = msg_by_name(real_seq, "publish_message");
    assert_eq!(pub_m.source, "producer.publish_source_event");
    assert_eq!(pub_m.target, "server.publish_target_event");
    let sub_m = msg_by_name(real_seq, "subscribe_message");
    assert_eq!(sub_m.source, "consumer.subscribe_source_event");
    assert_eq!(sub_m.target, "server.subscribe_target_event");
    let del_m = msg_by_name(real_seq, "deliver_message");
    assert_eq!(del_m.source, "server.deliver_source_event");
    assert_eq!(del_m.target, "consumer.deliver_target_event");
}

#[test]
fn sequence_realizations_inherit_events_payloads_and_orders_for_nested_and_empty_lifelines() {
    let src_main = r#"package ServerSequenceModel {
    package SignalDefinitions {
        item def Publish;
        item def Subscribe;
        item def Deliver;
    }
    private import SignalDefinitions::*;
    part def PubSubSequence {
        part producer[1] {
            event occurrence publish_source_event;
        }
        message publish_message of Publish from producer.publish_source_event to server.publish_target_event;
        part server[1] {
            event occurrence subscribe_target_event;
            then event occurrence publish_target_event;
            then event occurrence deliver_source_event;
        }
        message subscribe_message of Subscribe from consumer.subscribe_source_event to server.subscribe_target_event;
        message deliver_message of Deliver from server.deliver_source_event to consumer.deliver_target_event;
        part consumer {
            event occurrence subscribe_source_event;
            then event occurrence deliver_target_event;
        }
    }
}"#;
    let src_real3 = r#"package ServerSequenceRealization_3 {
    private import ServerSequenceModel::*;
    part producer_3;
    part server_3;
    part consumer_3;
    part realization_2 : PubSubSequence {
        part :>> producer :> producer_3 {
            event producerBehavior.publish[1] :>> publish_source_event;
        }
        part :>> server :> server_3 {
            event serverBehavior.subscribing[1] :>> subscribe_target_event;
            event serverBehavior.publishing[1] :>> publish_target_event;
            event serverBehavior.delivering[1] :>> deliver_source_event;
        }
        part :>> consumer :> consumer_3 {
            event consumerBehavior.subscribe[1] :>> subscribe_source_event;
            event consumerBehavior.delivery[1] :>> deliver_target_event;
        }
        flow :>> publish_message from producer.producerBehavior.publish.request to server.serverBehavior.publishing.request;
        flow :>> subscribe_message from consumer.consumerBehavior.subscribe.request to server.serverBehavior.subscribing.request;
        flow :>> deliver_message from server.serverBehavior.delivering.response to consumer.consumerBehavior.delivery.response;
    }
}"#;
    let src_outside_real2 = r#"package ServerSequenceOutsideRealization_2 {
    private import ServerSequenceModel::*;
    part producer_2;
    part server_2;
    part consumer_2;
    part realization_2 : PubSubSequence {
        part :>> producer :> producer_2;
        part :>> server :> server_2;
        part :>> consumer :> consumer_2;
        flow :>> publish_message {
            end :>> source ::> producer.publicationPort;
            end :>> target ::> server.publicationPort;
        }
        flow :>> subscribe_message {
            end :>> source ::> consumer.subscriptionPort;
            end :>> target ::> server.subscriptionPort;
        }
        flow :>> deliver_message {
            end :>> source ::> server;
            end :>> target ::> consumer;
        }
    }
}"#;

    let mut files = BTreeMap::new();
    files.insert("main.sysml".into(), src_main.into());
    files.insert("real3.sysml".into(), src_real3.into());
    files.insert("outside_real2.sysml".into(), src_outside_real2.into());
    let graph = SysmlEngine::parse_workspace(&files).graph;

    for seq_key in [
        "ServerSequenceRealization_3::realization_2",
        "ServerSequenceOutsideRealization_2::realization_2",
    ] {
        let seq = graph
            .sequences
            .get(&ElementId::new(seq_key))
            .unwrap_or_else(|| panic!("{seq_key} should be in graph.sequences"));
        assert_eq!(seq.lifelines.len(), 3, "{seq_key}: expected 3 lifelines");
        assert_eq!(seq.messages.len(), 3, "{seq_key}: expected 3 messages");
        assert_eq!(seq.orders.len(), 3, "{seq_key}: expected 3 orders");
        let total_events: usize = seq.lifelines.iter().map(|l| l.events.len()).sum();
        assert_eq!(total_events, 6, "{seq_key}: expected 6 inherited events");
        let pub_m = seq
            .messages
            .iter()
            .find(|m| m.name.as_deref() == Some("publish_message"))
            .expect("publish_message");
        assert_eq!(pub_m.source, "producer.publish_source_event", "{seq_key}");
        assert_eq!(pub_m.target, "server.publish_target_event", "{seq_key}");
        assert_eq!(pub_m.payload.as_deref(), Some("Publish"), "{seq_key}");
    }
}
