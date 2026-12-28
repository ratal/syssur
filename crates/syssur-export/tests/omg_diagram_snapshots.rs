use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;
use syssur_export::{
    build_scene_for_scope, default_direction_for_view, export_svg, parse_svg_tree, DiagramScene,
    SvgOptions, ViewScope,
};
use syssur_lang::SysmlEngine;
use syssur_layout::NodeShape;
use syssur_model::{DefinitionGraph, ElementId, RelationshipKind, ViewKind};

#[derive(Debug, Serialize)]
struct CanonicalScene {
    title: String,
    view_kind: String,
    direction: String,
    nodes: Vec<CanonicalNode>,
    edges: Vec<CanonicalEdge>,
}

#[derive(Debug, Serialize)]
struct CanonicalNode {
    key: String,
    label: String,
    shape: String,
    parent: Option<String>,
    is_def: Option<bool>,
    stereotype: Option<String>,
    type_name: Option<String>,
    specializes: Option<String>,
    multiplicity: Option<u32>,
    attributes: Vec<String>,
    doc: Option<String>,
    ports: Vec<CanonicalPort>,
}

#[derive(Debug, Serialize)]
struct CanonicalPort {
    name: String,
    direction: String,
    type_label: Option<String>,
    is_conjugated: bool,
    side: String,
}

#[derive(Debug, Serialize)]
struct CanonicalEdge {
    source: String,
    target: String,
    kind: String,
    label: Option<String>,
    guard: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    end_labels: Option<syssur_model::EdgeEndLabels>,
}

fn canonicalize_scene(scene: &DiagramScene) -> CanonicalScene {
    let mut nodes: Vec<CanonicalNode> = scene
        .layout
        .nodes
        .iter()
        .map(|(key, node)| {
            let meta = scene.meta.get(key);
            let mut ports: Vec<CanonicalPort> = node
                .ports
                .iter()
                .map(|p| CanonicalPort {
                    name: p.name.clone(),
                    direction: format!("{:?}", p.direction),
                    type_label: p.type_label.clone(),
                    is_conjugated: p.is_conjugated,
                    side: format!("{:?}", p.side),
                })
                .collect();
            ports.sort_by(|a, b| a.name.cmp(&b.name).then(a.direction.cmp(&b.direction)));
            CanonicalNode {
                key: key.clone(),
                label: node.label.clone(),
                shape: format!("{:?}", node.shape),
                parent: node.parent.as_ref().map(|p| p.canonical_key()),
                is_def: meta.map(|m| m.is_def),
                stereotype: meta.map(|m| m.stereotype.clone()),
                type_name: meta.and_then(|m| m.type_name.clone()),
                specializes: meta.and_then(|m| m.specializes.clone()),
                multiplicity: meta.and_then(|m| m.multiplicity),
                attributes: meta.map(|m| m.attributes.clone()).unwrap_or_default(),
                doc: meta.and_then(|m| m.doc.clone()),
                ports,
            }
        })
        .collect();
    nodes.sort_by(|a, b| a.key.cmp(&b.key));

    let endpoint_by_id: BTreeMap<&str, (String, String)> = scene
        .input
        .edges
        .iter()
        .map(|e| {
            (
                e.id.as_str(),
                (e.source_node.canonical_key(), e.target_node.canonical_key()),
            )
        })
        .collect();

    let mut edges: Vec<CanonicalEdge> = scene
        .layout
        .edges
        .iter()
        .map(|e| {
            let (source, target) = endpoint_by_id
                .get(e.id.as_str())
                .cloned()
                .unwrap_or_else(|| (String::new(), String::new()));
            CanonicalEdge {
                source,
                target,
                kind: format!("{:?}", e.kind),
                label: e.label.clone(),
                guard: e.guard.clone(),
                end_labels: e.end_labels.clone(),
            }
        })
        .collect();
    edges.sort_by(|a, b| {
        a.source
            .cmp(&b.source)
            .then(a.target.cmp(&b.target))
            .then(a.kind.cmp(&b.kind))
            .then(a.label.cmp(&b.label))
            .then(a.guard.cmp(&b.guard))
    });

    CanonicalScene {
        title: scene.title.clone(),
        view_kind: format!("{:?}", scene.view_kind),
        direction: format!("{:?}", scene.direction),
        nodes,
        edges,
    }
}

fn snapshots_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("snapshots")
}

fn assert_or_update_snapshot(name: &str, scene: &DiagramScene) -> String {
    assert!(
        !scene.layout.nodes.is_empty(),
        "snapshot '{name}' produced an empty DiagramScene (0 nodes)"
    );

    let canonical = canonicalize_scene(scene);
    let mut json =
        serde_json::to_string_pretty(&canonical).expect("serialize canonical DiagramScene");
    json.push('\n');

    let svg = export_svg(scene, &SvgOptions::default());
    assert!(
        svg.starts_with("<svg"),
        "snapshot '{name}' SVG does not start with <svg"
    );
    assert!(
        svg.contains("</svg>"),
        "snapshot '{name}' SVG does not contain </svg>"
    );
    parse_svg_tree(&svg, None).unwrap_or_else(|e| {
        panic!("snapshot '{name}' SVG failed usvg validation: {e}");
    });

    let dir = snapshots_dir();
    let json_path = dir.join(format!("{name}.scene.json"));
    let svg_path = dir.join(format!("{name}.svg"));

    if std::env::var("SYSSUR_UPDATE_SNAPSHOTS").as_deref() == Ok("1") {
        std::fs::create_dir_all(&dir).expect("create snapshots directory");
        std::fs::write(&json_path, &json).expect("write scene.json snapshot");
        std::fs::write(&svg_path, &svg).expect("write svg snapshot");
        return svg;
    }

    let expected_json = std::fs::read_to_string(&json_path).unwrap_or_else(|_| {
        panic!(
            "missing snapshot {} — run with SYSSUR_UPDATE_SNAPSHOTS=1",
            json_path.display()
        )
    });
    assert_eq!(
        json, expected_json,
        "canonical scene mismatch for '{name}' (re-run with SYSSUR_UPDATE_SNAPSHOTS=1 after review)"
    );

    let expected_svg = std::fs::read_to_string(&svg_path).unwrap_or_else(|_| {
        panic!(
            "missing snapshot {} — run with SYSSUR_UPDATE_SNAPSHOTS=1",
            svg_path.display()
        )
    });
    assert_eq!(
        svg, expected_svg,
        "SVG mismatch for '{name}' (re-run with SYSSUR_UPDATE_SNAPSHOTS=1 after review)"
    );

    svg
}

fn parse_single(file: &str, src: &str) -> DefinitionGraph {
    let mut files = BTreeMap::new();
    files.insert(file.to_string(), src.to_string());
    SysmlEngine::parse_workspace(&files).graph
}

fn scene_for_root(graph: &DefinitionGraph, root_id: &str, kind: ViewKind) -> DiagramScene {
    let dir = default_direction_for_view(kind);
    build_scene_for_scope(
        graph,
        &ViewScope::AdHocRoot(ElementId::new(root_id)),
        kind,
        dir,
        root_id,
    )
}

fn has_label(scene: &DiagramScene, needle: &str) -> bool {
    scene
        .layout
        .nodes
        .values()
        .any(|n| n.label.contains(needle))
}

fn has_edge_kind(scene: &DiagramScene, kind: RelationshipKind) -> bool {
    scene.layout.edges.iter().any(|e| e.kind == kind)
}

#[test]
fn sec_8_2_3_01_02_structure_compartments() {
    let graph = parse_single(
        "structure.sysml",
        r#"
package StructureOverview {
    port def SignalPort {
        in item sig;
    }
    part def Controller {
        attribute frequency : Real = 50.0;
        in port cmdIn : SignalPort;
        out port cmdOut : ~SignalPort;
        part core;
    }
}
"#,
    );
    let scene = scene_for_root(&graph, "StructureOverview", ViewKind::General);
    assert!(has_label(&scene, "Controller"));
    let ctrl_key = scene
        .layout
        .nodes
        .iter()
        .find(|(_, n)| n.label == "Controller")
        .map(|(k, _)| k.clone())
        .expect("Controller node present");
    let ctrl = &scene.layout.nodes[&ctrl_key];
    assert_eq!(
        ctrl.ports.len(),
        2,
        "expected 2 boundary ports on Controller"
    );
    let svg = assert_or_update_snapshot("sec_8_2_3_01_02_structure_compartments", &scene);
    assert!(svg.contains("Controller"));
}

#[test]
fn sec_8_2_3_03_table_01_dependencies() {
    let graph = parse_single(
        "dependency.sysml",
        r#"
package DependencySpec {
    part def Client;
    part def Supplier;
    dependency d1 from Client to Supplier;
}
"#,
    );
    let scene = scene_for_root(&graph, "DependencySpec", ViewKind::General);
    assert!(has_label(&scene, "Client"));
    assert!(has_label(&scene, "Supplier"));
    let svg = assert_or_update_snapshot("sec_8_2_3_03_table_01_dependencies", &scene);
    assert!(svg.contains("Client") && svg.contains("Supplier"));
}

#[test]
fn sec_8_2_3_04_table_02_annotations() {
    let graph = parse_single(
        "annotations.sysml",
        r#"
package AnnotationSpec {
    doc /* Package level documentation. */
    part def Vehicle {
        doc /* Vehicle primary structure. */
    }
    comment c1 about Vehicle /* Review safety margins. */
    rep langRep language "text" /* Vehicle mass <= 1500 kg */
}
"#,
    );
    let scene = scene_for_root(&graph, "AnnotationSpec", ViewKind::General);
    assert!(has_label(&scene, "Vehicle"));
    let svg = assert_or_update_snapshot("sec_8_2_3_04_table_02_annotations", &scene);
    assert!(svg.contains("Vehicle"));
}

#[test]
fn sec_8_2_3_05_table_03_packages() {
    let graph = parse_single(
        "packages.sysml",
        r#"
package OuterPkg {
    package InnerDefs {
        part def Wheel;
    }
    package InnerUsages {
        private import InnerDefs::*;
        alias Tyre for InnerDefs::Wheel;
        part frontWheel : Tyre;
    }
}
"#,
    );
    let scene = scene_for_root(&graph, "OuterPkg", ViewKind::General);
    assert!(
        scene
            .layout
            .nodes
            .values()
            .any(|n| n.shape == NodeShape::PackageFolder && n.label == "OuterPkg"),
        "expected OuterPkg PackageFolder"
    );
    assert!(
        scene
            .layout
            .nodes
            .values()
            .any(|n| n.shape == NodeShape::PackageFolder && n.label == "InnerDefs"),
        "expected nested InnerDefs PackageFolder"
    );
    let svg = assert_or_update_snapshot("sec_8_2_3_05_table_03_packages", &scene);
    assert!(svg.contains("InnerDefs") && svg.contains("InnerUsages"));
}

#[test]
fn sec_8_2_3_06_table_04_def_usage() {
    let graph = parse_single(
        "def_usage.sysml",
        r#"
package DefUsageSpec {
    part def BaseUnit;
    part def SpecialUnit :> BaseUnit;
    variation part def DriveMode;
    part unit : SpecialUnit [4] = null;
}
"#,
    );
    let scene = scene_for_root(&graph, "DefUsageSpec", ViewKind::General);
    assert!(has_label(&scene, "BaseUnit"));
    assert!(has_label(&scene, "SpecialUnit"));
    assert!(has_edge_kind(&scene, RelationshipKind::Specialization));
    let svg = assert_or_update_snapshot("sec_8_2_3_06_table_04_def_usage", &scene);
    assert!(svg.contains("SpecialUnit"));
}

#[test]
fn sec_8_2_3_07_table_05_attributes() {
    let graph = parse_single(
        "attributes.sysml",
        r#"
package AttributeSpec {
    attribute def TorqueValue;
    part def Motor {
        attribute peakTorque : TorqueValue = 250.0;
        attribute nominalVoltage : Real := 48.0;
    }
}
"#,
    );
    let scene = scene_for_root(&graph, "AttributeSpec", ViewKind::General);
    assert!(has_label(&scene, "Motor"));
    let svg = assert_or_update_snapshot("sec_8_2_3_07_table_05_attributes", &scene);
    assert!(svg.contains("peakTorque"));
}

#[test]
fn sec_8_2_3_08_table_06_enumerations() {
    let graph = parse_single(
        "enums.sysml",
        r#"
package EnumSpec {
    enum def GearPosition {
        enum park;
        enum reverse;
        enum neutral;
        enum drive;
    }
    part def Transmission {
        attribute gear : GearPosition;
    }
}
"#,
    );
    let scene = scene_for_root(&graph, "EnumSpec", ViewKind::General);
    assert!(has_label(&scene, "GearPosition"));
    let svg = assert_or_update_snapshot("sec_8_2_3_08_table_06_enumerations", &scene);
    assert!(svg.contains("GearPosition"));
}

#[test]
fn sec_8_2_3_09_table_07_occurrences() {
    let graph = parse_single(
        "occurrences.sysml",
        r#"
package OccurrenceSpec {
    item def PwrCmd {
        attribute pwrLevel : Integer;
    }
    individual part def Mission {
        out item pwrCmd : PwrCmd;
        timeslice cruise {
            snapshot start {
                :>> pwrCmd.pwrLevel = 1;
            }
            snapshot done {
                :>> pwrCmd.pwrLevel = 0;
            }
        }
        ref occurrence observer;
        event occurrence launch;
    }
}
"#,
    );
    let scene = scene_for_root(&graph, "OccurrenceSpec", ViewKind::General);
    assert!(has_label(&scene, "Mission"));
    assert!(has_label(&scene, "cruise"));
    let svg = assert_or_update_snapshot("sec_8_2_3_09_table_07_occurrences", &scene);
    assert!(svg.contains("timeslice") || svg.contains("cruise"));
}

#[test]
fn sec_8_2_3_10_table_08_items() {
    let graph = parse_single(
        "items.sysml",
        r#"
package ItemSpec {
    item def Fuel {
        attribute octane : Integer = 95;
    }
    part def Tank {
        item fuel : Fuel;
    }
}
"#,
    );
    let scene = scene_for_root(&graph, "ItemSpec", ViewKind::General);
    assert!(has_label(&scene, "Fuel"));
    assert!(has_label(&scene, "Tank"));
    let svg = assert_or_update_snapshot("sec_8_2_3_10_table_08_items", &scene);
    assert!(svg.contains("Fuel") && svg.contains("Tank"));
}

#[test]
fn sec_8_2_3_11_table_09_parts() {
    let graph = parse_single(
        "parts.sysml",
        r#"
package PartSpec {
    part def Wheel;
    part def Chassis {
        part frontLeft : Wheel;
        part frontRight : Wheel;
    }
    part vehicle : Chassis;
}
"#,
    );
    let scene = scene_for_root(&graph, "PartSpec", ViewKind::General);
    assert!(has_label(&scene, "Chassis"));
    assert!(has_label(&scene, "Wheel"));
    let svg = assert_or_update_snapshot("sec_8_2_3_11_table_09_parts", &scene);
    assert!(svg.contains("Chassis") && svg.contains("vehicle"));
}

#[test]
fn sec_8_2_3_12_table_10_ports() {
    let graph = parse_single(
        "ports.sysml",
        r#"
package PortSpec {
    port def PowerPort {
        out item current;
        in item voltage;
    }
    part def Battery {
        out port powerOut : PowerPort;
    }
    part def Inverter {
        in port powerIn : ~PowerPort;
        inout port diagBus;
    }
}
"#,
    );
    let scene = scene_for_root(&graph, "PortSpec", ViewKind::General);
    assert!(
        has_label(&scene, "PowerPort"),
        "expected «port def» PowerPort in General view per Table 10"
    );
    assert!(scene
        .layout
        .nodes
        .values()
        .any(|n| n.label == "Battery" && !n.ports.is_empty()));
    assert!(scene
        .layout
        .nodes
        .values()
        .any(|n| n.label == "Inverter" && n.ports.iter().any(|p| p.is_conjugated)));
    let svg = assert_or_update_snapshot("sec_8_2_3_12_table_10_ports", &scene);
    assert!(svg.contains("powerOut") && svg.contains("powerIn"));
}

#[test]
fn sec_8_2_3_13_table_11_connections() {
    let graph = parse_single(
        "connections.sysml",
        r#"
package ConnectionSpec {
    action def Snd {
        in payload;
        in receiver;
    }
    action a2 {
        in s;
        action aa {
            part target;
        }
        action snd : Snd {
            in :>> payload = s;
            in :>> receiver = aa.target;
        }
    }
}
"#,
    );
    let scene = scene_for_root(&graph, "ConnectionSpec::a2", ViewKind::ActionFlow);
    assert!(
        has_edge_kind(&scene, RelationshipKind::Binding),
        "expected Binding connector edge per Table 11"
    );
    let svg = assert_or_update_snapshot("sec_8_2_3_13_table_11_connections", &scene);
    assert!(svg.contains('='));
}

#[test]
fn sec_8_2_3_14_table_12_interfaces() {
    let graph = parse_single(
        "interfaces.sysml",
        r#"
package InterfaceSpec {
    port def DataPort;
    interface def DataLink {
        end src : DataPort;
        end dst : ~DataPort;
    }
    part def Sensor {
        out port dataOut : DataPort;
    }
    part def Processor {
        in port dataIn : ~DataPort;
    }
    part def System {
        part sensor : Sensor;
        part proc : Processor;
        interface link : DataLink connect sensor.dataOut to proc.dataIn;
    }
}
"#,
    );
    let scene = scene_for_root(&graph, "InterfaceSpec::System", ViewKind::Interconnection);
    assert!(has_edge_kind(&scene, RelationshipKind::Interface));
    let svg = assert_or_update_snapshot("sec_8_2_3_14_table_12_interfaces", &scene);
    assert!(svg.contains("sensor") && svg.contains("proc"));
}

#[test]
fn sec_8_2_3_15_table_13_allocations() {
    let graph = parse_single(
        "allocations.sysml",
        r#"
package AllocationSpec {
    part def Logical {
        part component;
    }
    part def Physical {
        part assembly {
            part element;
        }
    }
    part l : Logical {
        part :>> component;
    }
    part p : Physical {
        part :>> assembly {
            part :>> element;
        }
    }
    allocation def LogicalToPhysical {
        end logical : Logical;
        end physical : Physical;
    }
    allocation alloc1 : LogicalToPhysical allocate l to p;
    allocate l.component to p.assembly.element;
}
"#,
    );
    let scene = scene_for_root(&graph, "AllocationSpec", ViewKind::General);
    assert!(
        has_edge_kind(&scene, RelationshipKind::Allocate),
        "expected Allocate edge per Table 13"
    );
    let svg = assert_or_update_snapshot("sec_8_2_3_15_table_13_allocations", &scene);
    assert!(svg.contains("allocate") && !svg.contains("stroke-dasharray"));
}

#[test]
fn sec_8_2_3_16_table_14_flows_messages() {
    let graph = parse_single(
        "flows_messages.sysml",
        r#"
package FlowMsgSpec {
    item def Publish;
    item def Deliver;
    part def PubSubSequence {
        part producer[1] {
            event occurrence publish_source_event;
        }
        message publish_message from producer.publish_source_event to server.publish_target_event;
        part server[1] {
            event occurrence publish_target_event;
            then event occurrence deliver_source_event;
        }
        message deliver_message from server.deliver_source_event to consumer.deliver_target_event;
        part consumer[1] {
            event occurrence deliver_target_event;
        }
    }
}
"#,
    );
    let scene = scene_for_root(&graph, "FlowMsgSpec::PubSubSequence", ViewKind::Sequence);
    assert!(
        scene
            .layout
            .nodes
            .values()
            .filter(|n| n.shape == NodeShape::Lifeline)
            .count()
            >= 3,
        "expected 3 lifelines in sequence view"
    );
    assert!(has_edge_kind(&scene, RelationshipKind::Message));
    let svg = assert_or_update_snapshot("sec_8_2_3_16_table_14_flows_messages", &scene);
    assert!(svg.contains("publish_message"));
}

#[test]
fn sec_8_2_3_17_table_15_actions() {
    let graph = parse_single(
        "actions.sysml",
        r#"
package ActionSpec {
    attribute def Signal;
    action def RunMission {
        in cmd : Signal;
        out status : Signal;
        action validate {
            in s = cmd;
            out ok;
        }
        then action execute {
            send status via this to validate;
        }
        then terminate;
    }
}
"#,
    );
    let scene = scene_for_root(&graph, "ActionSpec::RunMission", ViewKind::ActionFlow);
    assert!(has_label(&scene, "validate"));
    assert!(has_label(&scene, "execute"));
    let svg = assert_or_update_snapshot("sec_8_2_3_17_table_15_actions", &scene);
    assert!(svg.contains("validate") && svg.contains("execute"));
}

#[test]
fn sec_8_2_3_17_table_16_control_nodes() {
    let graph = parse_single(
        "control_nodes.sysml",
        r#"
package ControlNodeSpec {
    action def Pipeline {
        action stepA;
        action stepB;
        first start;
        then fork f1;
        then stepA;
        then stepB;
        first stepA then j1;
        first stepB then j1;
        join j1;
        then decide d1;
        if true then m1;
        else done;
        merge m1;
        first m1 then done;
    }
}
"#,
    );
    let scene = scene_for_root(&graph, "ControlNodeSpec::Pipeline", ViewKind::ActionFlow);
    assert!(scene
        .layout
        .nodes
        .values()
        .any(|n| n.shape == NodeShape::StartCircle));
    assert!(scene
        .layout
        .nodes
        .values()
        .any(|n| n.shape == NodeShape::DoneBullseye));
    assert!(
        scene
            .layout
            .nodes
            .values()
            .filter(|n| n.shape == NodeShape::ForkJoinBar)
            .count()
            >= 2,
        "expected ForkJoinBar nodes for both fork f1 and join j1"
    );
    assert!(scene
        .layout
        .nodes
        .values()
        .any(|n| n.shape == NodeShape::DecideDiamond));
    assert!(scene
        .layout
        .nodes
        .values()
        .any(|n| n.shape == NodeShape::MergeDiamond));
    let endpoints: BTreeMap<&str, (String, String)> = scene
        .input
        .edges
        .iter()
        .map(|e| {
            (
                e.id.as_str(),
                (e.source_node.canonical_key(), e.target_node.canonical_key()),
            )
        })
        .collect();
    let fanout_a = scene.layout.edges.iter().any(|e| {
        endpoints
            .get(e.id.as_str())
            .is_some_and(|(s, t)| s.ends_with("::f1") && t.ends_with("::stepA"))
    });
    let fanout_b = scene.layout.edges.iter().any(|e| {
        endpoints
            .get(e.id.as_str())
            .is_some_and(|(s, t)| s.ends_with("::f1") && t.ends_with("::stepB"))
    });
    assert!(
        fanout_a && fanout_b,
        "expected both f1->stepA and f1->stepB fan-out edges"
    );
    let svg = assert_or_update_snapshot("sec_8_2_3_17_table_16_control_nodes", &scene);
    assert!(svg.contains("stepA") && svg.contains("stepB"));
}

#[test]
fn sec_8_2_3_18_table_17_states() {
    let graph = parse_single(
        "states.sysml",
        r#"
package StateSpec {
    attribute def StartCmd;
    attribute def StopCmd;
    state def OperatingMode {
        entry; then idle;
        state idle {
            entry action initIdle;
            exit action leaveIdle;
        }
        state active parallel {
            do action monitor;
        }
        transition tStart first idle accept StartCmd then active;
        transition tStop first active accept StopCmd then idle;
    }
}
"#,
    );
    let scene = scene_for_root(
        &graph,
        "StateSpec::OperatingMode",
        ViewKind::StateTransition,
    );
    assert!(has_label(&scene, "idle"));
    assert!(has_label(&scene, "active"));
    assert!(has_edge_kind(&scene, RelationshipKind::Transition));
    let svg = assert_or_update_snapshot("sec_8_2_3_18_table_17_states", &scene);
    assert!(svg.contains("idle") && svg.contains("active"));
}

#[test]
fn sec_8_2_3_19_table_18_calculations() {
    let graph = parse_single(
        "calcs.sysml",
        r#"
package CalcSpec {
    calc def ComputePower {
        in voltage : Real;
        in current : Real;
        return power : Real = voltage * current;
    }
    calc totalPower : ComputePower;
}
"#,
    );
    let scene = scene_for_root(&graph, "CalcSpec", ViewKind::General);
    assert!(has_label(&scene, "ComputePower"));
    let svg = assert_or_update_snapshot("sec_8_2_3_19_table_18_calculations", &scene);
    assert!(svg.contains("ComputePower"));
}

#[test]
fn sec_8_2_3_20_table_19_constraints() {
    let graph = parse_single(
        "constraints.sysml",
        r#"
package ConstraintSpec {
    constraint def MassLimit {
        in actualMass : Real;
        in maxMass : Real;
        actualMass <= maxMass
    }
    part def Drone {
        attribute mass : Real = 1.2;
        assert constraint massCheck : MassLimit {
            in actualMass = mass;
            in maxMass = 2.0;
        }
    }
}
"#,
    );
    let scene = scene_for_root(&graph, "ConstraintSpec", ViewKind::General);
    assert!(has_label(&scene, "MassLimit"));
    let svg = assert_or_update_snapshot("sec_8_2_3_20_table_19_constraints", &scene);
    assert!(svg.contains("MassLimit"));
}

#[test]
fn sec_8_2_3_21_table_20_requirements() {
    let graph = parse_single(
        "requirements.sysml",
        r#"
package ReqSpec {
    part def Battery;
    concern def SafetyConcern;
    requirement def <'REQ-01'> EnergyReq {
        doc /* Battery shall store at least 400 Wh. */
        subject battery : Battery;
        stakeholder safetyTeam;
    }
    requirement batteryEnergy : EnergyReq;
    satisfy batteryEnergy by Battery;
}
"#,
    );
    let scene = scene_for_root(&graph, "ReqSpec", ViewKind::General);
    assert!(has_label(&scene, "EnergyReq"));
    let svg = assert_or_update_snapshot("sec_8_2_3_21_table_20_requirements", &scene);
    assert!(svg.contains("EnergyReq"));
}

#[test]
fn sec_8_2_3_22_23_table_21_cases_analysis() {
    let graph = parse_single(
        "analysis.sysml",
        r#"
package AnalysisSpec {
    part def Vehicle;
    analysis def RangeAnalysis {
        subject vehicle : Vehicle;
        objective rangeObjective {
            doc /* Maximize vehicle range on a single charge. */
        }
        return rangeKm : Real;
    }
    analysis evRange : RangeAnalysis;
}
"#,
    );
    let scene = scene_for_root(&graph, "AnalysisSpec", ViewKind::General);
    assert!(scene
        .layout
        .nodes
        .values()
        .any(|n| n.label == "RangeAnalysis" && n.shape == NodeShape::GenericElement));
    let svg = assert_or_update_snapshot("sec_8_2_3_22_23_table_21_cases_analysis", &scene);
    assert!(svg.contains("RangeAnalysis"));
}

#[test]
fn sec_8_2_3_24_table_22_verification() {
    let graph = parse_single(
        "verification.sysml",
        r#"
package VerifySpec {
    requirement def <'REQ-02'> ThermalReq {
        doc /* Temperature stays below 60 C. */
    }
    verification def ThermalTest {
        objective thermalObj {
            verify ThermalReq;
        }
    }
    verification runThermal : ThermalTest;
}
"#,
    );
    let scene = scene_for_root(&graph, "VerifySpec", ViewKind::General);
    assert!(scene
        .layout
        .nodes
        .values()
        .any(|n| n.label == "ThermalTest" && n.shape == NodeShape::GenericElement));
    let svg = assert_or_update_snapshot("sec_8_2_3_24_table_22_verification", &scene);
    assert!(svg.contains("ThermalTest"));
}

#[test]
fn sec_8_2_3_25_table_23_use_cases() {
    let graph = parse_single(
        "use_cases.sysml",
        r#"
package UseCaseSpec {
    part def Driver;
    use case def DriveVehicle {
        subject vehicle;
        actor driver : Driver;
        include use case startEngine;
    }
    use case startEngine;
}
"#,
    );
    let scene = scene_for_root(&graph, "UseCaseSpec", ViewKind::General);
    assert!(has_label(&scene, "DriveVehicle"));
    let svg = assert_or_update_snapshot("sec_8_2_3_25_table_23_use_cases", &scene);
    assert!(svg.contains("DriveVehicle"));
}

#[test]
fn sec_8_2_3_26_table_24_views() {
    let graph = parse_single(
        "views.sysml",
        r#"
package ViewSpec {
    part def Rover;
    viewpoint def StructureViewpoint {
        doc /* Stakeholders inspecting structure. */
    }
    rendering def GraphRendering;
    view def StructureViewDef {
        satisfy StructureViewpoint;
        render GraphRendering;
    }
    view roverView : StructureViewDef {
        expose ViewSpec::Rover;
    }
}
"#,
    );
    let scene = scene_for_root(&graph, "ViewSpec", ViewKind::General);
    assert!(has_label(&scene, "Rover"));
    let svg = assert_or_update_snapshot("sec_8_2_3_26_table_24_views", &scene);
    assert!(svg.contains("Rover"));
}

#[test]
fn sec_8_2_3_27_table_26_metadata() {
    let graph = parse_single(
        "metadata.sysml",
        r#"
package MetadataSpec {
    metadata def SafetyTag {
        attribute level : String;
    }
    #SafetyTag part def BrakeController;
    @SafetyTag about BrakeController {
        level = "ASIL-D";
    }
}
"#,
    );
    let scene = scene_for_root(&graph, "MetadataSpec", ViewKind::General);
    assert!(has_label(&scene, "BrakeController"));
    assert!(
        scene
            .layout
            .nodes
            .values()
            .any(|n| n.shape == NodeShape::CommentNote),
        "expected CommentNote for @SafetyTag metadata usage"
    );
    assert!(
        has_edge_kind(&scene, RelationshipKind::Annotation),
        "expected Annotation edge from @SafetyTag to BrakeController"
    );
    let svg = assert_or_update_snapshot("sec_8_2_3_27_table_26_metadata", &scene);
    assert!(svg.contains("BrakeController"));
}

#[test]
fn xmi_8_3_metaclasses_all_mapped_to_8_2_3_spec() {
    use std::collections::BTreeSet;
    use syssur_export::diagram::metaclass_spec::{spec_for_metaclass, OMG_8_3_METACLASS_SPECS};

    let expected_concrete: &[&str] = &[
        "AcceptActionUsage",
        "ActionDefinition",
        "ActionUsage",
        "ActorMembership",
        "AllocationDefinition",
        "AllocationUsage",
        "AnalysisCaseDefinition",
        "AnalysisCaseUsage",
        "AssertConstraintUsage",
        "AssignmentActionUsage",
        "AttributeDefinition",
        "AttributeUsage",
        "BindingConnectorAsUsage",
        "CalculationDefinition",
        "CalculationUsage",
        "CaseDefinition",
        "CaseUsage",
        "ConcernDefinition",
        "ConcernUsage",
        "ConjugatedPortDefinition",
        "ConjugatedPortTyping",
        "ConnectionDefinition",
        "ConnectionUsage",
        "ConstraintDefinition",
        "ConstraintUsage",
        "DecisionNode",
        "Definition",
        "EnumerationDefinition",
        "EnumerationUsage",
        "EventOccurrenceUsage",
        "ExhibitStateUsage",
        "FlowDefinition",
        "FlowUsage",
        "ForLoopActionUsage",
        "ForkNode",
        "FramedConcernMembership",
        "IfActionUsage",
        "IncludeUseCaseUsage",
        "InterfaceDefinition",
        "InterfaceUsage",
        "ItemDefinition",
        "ItemUsage",
        "JoinNode",
        "MembershipExpose",
        "MergeNode",
        "MetadataDefinition",
        "MetadataUsage",
        "NamespaceExpose",
        "ObjectiveMembership",
        "OccurrenceDefinition",
        "OccurrenceUsage",
        "PartDefinition",
        "PartUsage",
        "PerformActionUsage",
        "PortConjugation",
        "PortDefinition",
        "PortUsage",
        "ReferenceUsage",
        "RenderingDefinition",
        "RenderingUsage",
        "RequirementConstraintMembership",
        "RequirementDefinition",
        "RequirementUsage",
        "RequirementVerificationMembership",
        "SatisfyRequirementUsage",
        "SendActionUsage",
        "StakeholderMembership",
        "StateDefinition",
        "StateSubactionMembership",
        "StateUsage",
        "SubjectMembership",
        "SuccessionAsUsage",
        "SuccessionFlowUsage",
        "TerminateActionUsage",
        "TransitionFeatureMembership",
        "TransitionUsage",
        "TriggerInvocationExpression",
        "Usage",
        "UseCaseDefinition",
        "UseCaseUsage",
        "VariantMembership",
        "VerificationCaseDefinition",
        "VerificationCaseUsage",
        "ViewDefinition",
        "ViewRenderingMembership",
        "ViewUsage",
        "ViewpointDefinition",
        "ViewpointUsage",
        "WhileLoopActionUsage",
    ];
    let mut seen = BTreeSet::new();
    for spec in OMG_8_3_METACLASS_SPECS {
        assert!(
            seen.insert(spec.metaclass),
            "duplicate metaclass in OMG_8_3_METACLASS_SPECS: {}",
            spec.metaclass
        );
    }
    for mc in expected_concrete {
        assert!(
            spec_for_metaclass(mc).is_some(),
            "missing OMG 8.3 concrete metaclass in OMG_8_3_METACLASS_SPECS: {mc}"
        );
    }
}
