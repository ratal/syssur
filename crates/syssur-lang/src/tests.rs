use super::*;
use std::collections::BTreeMap;
use syssur_model::*;

#[test]
fn parses_rover_system_example_cleanly() {
    let mut files = BTreeMap::new();
    files.insert(
        "power.sysml".into(),
        include_str!("../../../examples/rover-system/power.sysml").into(),
    );
    files.insert(
        "chassis.sysml".into(),
        include_str!("../../../examples/rover-system/chassis.sysml").into(),
    );
    files.insert(
        "vehicle.sysml".into(),
        include_str!("../../../examples/rover-system/vehicle.sysml").into(),
    );
    files.insert(
        "views.sysml".into(),
        include_str!("../../../examples/rover-system/views.sysml").into(),
    );

    let parsed = SysmlEngine::parse_workspace(&files);
    let errors: Vec<_> = parsed
        .graph
        .diagnostics
        .iter()
        .filter(|d| d.severity == DiagnosticSeverity::Error)
        .collect();
    assert!(
        errors.is_empty(),
        "unexpected error diagnostics: {:?}",
        errors
    );
    assert!(parsed
        .graph
        .part_defs
        .contains_key(&ElementId::new("Power::Powertrain")));
    assert!(parsed
        .graph
        .part_defs
        .contains_key(&ElementId::new("RoverSystem::HeavyDutyRover")));
    assert!(parsed
        .graph
        .views
        .contains_key(&ElementId::new("RoverViews::StructuralBreakdown")));
    assert_eq!(parsed.graph.trace_links.len(), 2);
    assert!(
        parsed
            .graph
            .verdicts
            .iter()
            .any(|v| v.status == VerificationStatus::Satisfied),
        "expected at least one Satisfied requirement verdict, got: {:?}",
        parsed.graph.verdicts
    );

    let rover_tree =
        InstanceNode::expand_from_graph(&parsed.graph, &ElementId::new("RoverSystem::Rover"), 4)
            .expect("rover instance tree");
    assert_eq!(rover_tree.children.len(), 2);
}

#[test]
fn evaluates_violated_requirement_and_reports_semantic_diagnostics() {
    let mut files = BTreeMap::new();
    files.insert(
        "power.sysml".into(),
        include_str!("../../../examples/rover-system/power.sysml").replace("12.0", "8.0"),
    );
    files.insert(
        "chassis.sysml".into(),
        include_str!("../../../examples/rover-system/chassis.sysml").into(),
    );
    files.insert(
        "vehicle.sysml".into(),
        include_str!("../../../examples/rover-system/vehicle.sysml").into(),
    );
    let parsed = SysmlEngine::parse_workspace(&files);
    assert!(
        parsed
            .graph
            .verdicts
            .iter()
            .any(|v| v.status == VerificationStatus::Violated),
        "expected Violated verdict when maxPowerKW=8.0 < 10.0, got: {:?}",
        parsed.graph.verdicts
    );

    let mut broken = BTreeMap::new();
    broken.insert(
        "bad.sysml".into(),
        "package Bad { part x : NonExistentPartDef; }\n".into(),
    );
    let bad_parsed = SysmlEngine::parse_workspace(&broken);
    assert!(
        !bad_parsed.graph.diagnostics.is_empty(),
        "expected semantic diagnostic for unresolved type"
    );
}

#[test]
fn parses_doorbell_system_example_cleanly() {
    let mut files = BTreeMap::new();
    files.insert(
        "structure.sysml".into(),
        include_str!("../../../examples/doorbell-system/structure.sysml").into(),
    );
    files.insert(
        "behavior.sysml".into(),
        include_str!("../../../examples/doorbell-system/behavior.sysml").into(),
    );
    files.insert(
        "requirements.sysml".into(),
        include_str!("../../../examples/doorbell-system/requirements.sysml").into(),
    );

    let parsed = SysmlEngine::parse_workspace(&files);
    let errors: Vec<_> = parsed
        .graph
        .diagnostics
        .iter()
        .filter(|d| d.severity == DiagnosticSeverity::Error)
        .collect();
    assert!(
        errors.is_empty(),
        "unexpected error diagnostics in doorbell-system: {:?}",
        errors
    );

    let story = parsed
        .graph
        .resolve_action(&ElementId::new("System Behavior::Visitor Arrival Story"))
        .expect("Visitor Arrival Story action");
    assert!(story
        .children
        .iter()
        .any(|c| c.kind == ActionNodeKind::Start));
    assert!(story
        .children
        .iter()
        .any(|c| c.kind == ActionNodeKind::Fork));
    assert!(story
        .children
        .iter()
        .any(|c| c.kind == ActionNodeKind::Join));
    assert!(story
        .children
        .iter()
        .any(|c| c.kind == ActionNodeKind::Decide));
    assert!(story
        .children
        .iter()
        .any(|c| c.kind == ActionNodeKind::Merge));
    assert!(story
        .children
        .iter()
        .any(|c| c.kind == ActionNodeKind::Done));

    assert!(
        parsed
            .graph
            .successions
            .iter()
            .any(|s| s.guard.as_deref() == Some("timeElapsed == false")),
        "expected guarded succession, got: {:?}",
        parsed.graph.successions
    );

    let ch02 = parsed
        .graph
        .requirements
        .get(&ElementId::new("Requirements::Chime Cycle"))
        .expect("CH-02 requirement");
    assert_eq!(ch02.short_id.as_deref(), Some("CH-02"));
    assert!(ch02
        .doc
        .as_deref()
        .unwrap_or_default()
        .contains("three chime tones"));

    let arrival_view = parsed
        .graph
        .views
        .get(&ElementId::new("System Behavior::Visitor Arrival"))
        .expect("Visitor Arrival view");
    assert_eq!(arrival_view.kind, ViewKind::ActionFlow);
    assert_eq!(parsed.graph.trace_links.len(), 2);
}

#[test]
fn parses_full_clause7_constructs_cleanly() {
    let mut files = BTreeMap::new();
    files.insert(
        "clause7.sysml".into(),
        r#"
package Clause7Demo {
import ScalarValues::*;
import StandardViewDefinitions::*;

item def SignalPacket;
attribute def MassKG;
enum def ModeEnum { enum idle; enum active; }

abstract part def BaseController {
    attribute mass : MassKG;
}

part controller : BaseController {
    part subA {
        out item sigOut : SignalPacket;
    }
    part subB {
        in item sigIn : SignalPacket;
    }
    flow of SignalPacket from subA.sigOut to subB.sigIn;
    bind subA = subB;
}

state def ControllerStates {
    first Off;
    state Off;
    state Active;
    transition first Off accept startCmd if true then Active;
}

requirement <'R-1'> SafetyReq {
    doc /* Must stay safe. */
}
constraint def SafeMargin {
    doc /* margin > 0 */
}
use case def OperateSystem;
analysis def PowerAnalysis;
verification def SafetyCheck {
    objective {
        verify SafetyReq;
    }
}

dependency from controller to BaseController;
allocate controller.subA to controller.subB;
comment note1 /* Clause 7 note */
view stateView : StateTransitionView {
    expose Clause7Demo::**;
}
}
"#
        .into(),
    );

    let parsed = SysmlEngine::parse_workspace(&files);
    let errors: Vec<_> = parsed
        .graph
        .diagnostics
        .iter()
        .filter(|d| d.severity == DiagnosticSeverity::Error)
        .collect();
    assert!(errors.is_empty(), "unexpected errors: {:?}", errors);
    assert!(parsed
        .graph
        .resolve_state(&ElementId::new("ControllerStates"))
        .is_some());
    assert_eq!(parsed.graph.transitions.len(), 2);
    assert!(parsed
        .graph
        .connections
        .iter()
        .any(|c| c.kind == RelationshipKind::Flow));
    assert!(parsed
        .graph
        .connections
        .iter()
        .any(|c| c.kind == RelationshipKind::Allocate));
    assert!(parsed
        .graph
        .connections
        .iter()
        .any(|c| c.kind == RelationshipKind::Dependency));
    assert!(parsed
        .graph
        .trace_links
        .iter()
        .any(|l| l.kind == RelationshipKind::Verify));
    assert!(parsed
        .graph
        .element_modifiers
        .get(&ElementId::new("Clause7Demo::BaseController"))
        .is_some_and(|m| m.is_abstract));
    assert_eq!(
        parsed
            .graph
            .views
            .get(&ElementId::new("Clause7Demo::stateView"))
            .map(|v| v.kind),
        Some(ViewKind::StateTransition)
    );
}

#[test]
fn parses_ptc_25_04_31_simple_vehicle_model_against_stdlib() {
    let src = include_str!("../../../docs/ptc-25-04-31.sysml");
    assert!(
        parse_source(src).diagnostics.is_empty(),
        "expected 0 syntax parse errors on ptc-25-04-31.sysml"
    );
    let mut files = BTreeMap::new();
    files.insert("ptc-25-04-31.sysml".into(), src.into());
    let parsed = SysmlEngine::parse_workspace(&files);
    let model_diags = parsed
        .graph
        .diagnostics
        .iter()
        .filter(|d| !d.is_lint)
        .count();
    assert!(
        model_diags <= 30,
        "expected <= 30 genuine model diagnostics after stdlib load (down from 252), got {model_diags}"
    );
    for pkg in [
        "ISQ",
        "SI",
        "Quantities",
        "Views",
        "ModelingMetadata",
        "ShapeItems",
        "TradeStudies",
        "VerificationCases",
        "RiskMetadata",
        "Time::DateTime",
    ] {
        let needle = format!("unresolved reference `{pkg}");
        assert!(
            !parsed
                .graph
                .diagnostics
                .iter()
                .any(|d| d.message.contains(&needle)),
            "unexpected unresolved stdlib reference to {pkg}"
        );
    }
    assert!(!parsed.graph.part_defs.is_empty());
    assert!(parsed
        .graph
        .top_level_parts
        .keys()
        .any(|id| id.short_name() == "vehicle_b"));
    assert!(parsed
        .graph
        .states
        .keys()
        .any(|id| id.short_name() == "vehicleStates"));
    assert!(parsed
        .graph
        .views
        .keys()
        .any(|id| id.short_name() == "vehiclePartsTree_Safety"));
    assert!(!parsed.graph.requirements.is_empty());
}

#[test]
fn extracts_nested_part_connections_and_explicit_port_directions() {
    let mut files = BTreeMap::new();
    files.insert(
        "m.sysml".into(),
        r#"package RoverPkg {
port def PowerPort { out item power; }
part def Battery {
    out port supply : PowerPort;
}
part def Distribution {
    in port input : PowerPort;
}
part def InspectionRover {
    part energy {
        part battery : Battery;
        part distribution : Distribution;
        connection batterySupply connect battery.supply to distribution.input;
    }
}
}"#
        .into(),
    );
    let parsed = SysmlEngine::parse_workspace(&files);
    assert!(
        parsed
            .graph
            .connections
            .iter()
            .any(|c| c.name.as_deref() == Some("batterySupply")
                && c.source_path == "battery.supply"
                && c.target_path == "distribution.input"),
        "expected nested batterySupply connection inside part energy, got {:?}",
        parsed.graph.connections
    );
    let dist = parsed
        .graph
        .resolve_part_def(&ElementId::new("RoverPkg::Distribution"))
        .expect("Distribution part def");
    let input_port = dist
        .ports
        .iter()
        .find(|p| p.name == "input")
        .expect("input port");
    assert_eq!(
        input_port.direction,
        PortDirection::In,
        "explicit `in port` must keep PortDirection::In"
    );

    let mut files2 = BTreeMap::new();
    files2.insert(
        "inout.sysml".into(),
        r#"package PortDirPkg {
port def PowerPort { out item power; }
port def MixedPort {
    in item cmd;
    out item telemetry;
}
part def BiNode {
    inout port bi : PowerPort;
    port conjIn : ~PowerPort;
}
}"#
        .into(),
    );
    let parsed2 = SysmlEngine::parse_workspace(&files2);
    let mixed_def = parsed2
        .graph
        .resolve_port_def(&ElementId::new("PortDirPkg::MixedPort"))
        .expect("MixedPort def");
    assert_eq!(mixed_def.direction, PortDirection::InOut);

    let bi_ports = parsed2
        .graph
        .effective_ports_for_def(&ElementId::new("PortDirPkg::BiNode"));
    let bi = bi_ports.iter().find(|p| p.name == "bi").expect("bi port");
    assert_eq!(bi.explicit_direction, Some(PortDirection::InOut));
    assert_eq!(bi.direction, PortDirection::InOut);
    let conj_in = bi_ports
        .iter()
        .find(|p| p.name == "conjIn")
        .expect("conjIn port");
    assert_eq!(conj_in.explicit_direction, None);
    assert!(conj_in.is_conjugated);
    assert_eq!(conj_in.direction, PortDirection::In);
}

#[test]
fn extracts_state_entry_initial_transition_and_transition_names() {
    let mut files = BTreeMap::new();
    files.insert(
        "behavior.sysml".into(),
        r#"package RoverBehavior {
state def OperatingMode {
    entry; then docked;
    state docked;
    state patrolling;
    transition dispatch first docked then patrolling;
}
}"#
        .into(),
    );
    let parsed = SysmlEngine::parse_workspace(&files);
    assert!(
        parsed
            .graph
            .transitions
            .iter()
            .any(|t| t.source == "start" && t.target == "docked"),
        "expected initial transition start -> docked from `entry; then docked;`, got {:?}",
        parsed.graph.transitions
    );
    assert!(
        parsed.graph.transitions.iter().any(|t| {
            t.source == "docked"
                && t.target == "patrolling"
                && t.name.as_deref() == Some("dispatch")
        }),
        "expected named transition `dispatch`, got {:?}",
        parsed.graph.transitions
    );
}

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
fn extracts_action_def_params_typed_usages_and_item_flows() {
    let mut files = BTreeMap::new();
    files.insert(
        "behavior.sysml".into(),
        r#"package CompressorBehavior {
item def PressureReading;
item def ControlCommand;
action def SensePressure {
    out item reading : PressureReading;
}
action def ControlMotor {
    in item reading : PressureReading;
    out item command : ControlCommand;
}
action def CompressAir {
    action sense : SensePressure;
    action control : ControlMotor;
    first start then sense;
    first sense then control;
    first control then done;
    flow from sense.reading to control.reading;
}
}"#
        .into(),
    );
    let parsed = SysmlEngine::parse_workspace(&files);
    let sense_def = &parsed.graph.actions[&ElementId::new("CompressorBehavior::SensePressure")];
    assert!(sense_def.is_def);
    assert_eq!(sense_def.params.len(), 1);
    assert_eq!(sense_def.params[0].name, "reading");
    assert_eq!(sense_def.params[0].direction, PortDirection::Out);

    let control_def = &parsed.graph.actions[&ElementId::new("CompressorBehavior::ControlMotor")];
    assert_eq!(control_def.params.len(), 2);
    assert_eq!(control_def.params[0].direction, PortDirection::In);
    assert_eq!(control_def.params[1].direction, PortDirection::Out);

    let compress = &parsed.graph.actions[&ElementId::new("CompressorBehavior::CompressAir")];
    assert!(compress.is_def);
    let sense_child = compress
        .children
        .iter()
        .find(|c| c.name == "sense")
        .unwrap();
    assert!(!sense_child.is_def);
    assert_eq!(
        sense_child.type_def.as_ref().map(|t| t.as_str()),
        Some("SensePressure")
    );

    let flows: Vec<_> = parsed
        .graph
        .connections
        .iter()
        .filter(|c| c.owner_scope == compress.id && c.kind == RelationshipKind::Flow)
        .collect();
    assert_eq!(flows.len(), 1);
    assert_eq!(flows[0].source_path, "sense.reading");
    assert_eq!(flows[0].target_path, "control.reading");
}

#[test]
fn extracts_nested_requirements_subjects_and_attributes() {
    let mut files = BTreeMap::new();
    files.insert(
        "reqs.sysml".into(),
        r#"package CompressorRequirements {
private import ScalarValues::*;
part def Tank;
part def Compressor;
requirement def <'COMP-001'> SafePressure {
    doc /* Tank pressure shall not exceed 800000 Pa. */
    subject tank : Tank;
    attribute maximum : Real default = 800000.0;
}
requirement workshopSpecification {
    doc /* Bounds and declared trace links. */
    subject compressor : Compressor;
    requirement pressure : SafePressure { subject tank = compressor; }
}
}"#
        .into(),
    );
    let parsed = SysmlEngine::parse_workspace(&files);
    let safe_p =
        &parsed.graph.requirements[&ElementId::new("CompressorRequirements::SafePressure")];
    assert!(!safe_p.is_usage);
    assert_eq!(safe_p.short_id.as_deref(), Some("COMP-001"));
    assert_eq!(
        safe_p.subject.as_ref().map(|s| s.name.as_str()),
        Some("tank")
    );
    assert_eq!(
        safe_p
            .subject
            .as_ref()
            .and_then(|s| s.type_def.as_ref())
            .map(|t| t.as_str()),
        Some("Tank")
    );
    assert_eq!(safe_p.attributes.len(), 1);
    assert_eq!(safe_p.attributes[0].name, "maximum");

    let spec = &parsed.graph.requirements
        [&ElementId::new("CompressorRequirements::workshopSpecification")];
    assert_eq!(spec.children.len(), 1);
    assert_eq!(
        spec.children[0].as_str(),
        "CompressorRequirements::workshopSpecification::pressure"
    );
    let nested_p = &parsed.graph.requirements[&spec.children[0]];
    assert_eq!(
        nested_p.type_def.as_ref().map(|t| t.as_str()),
        Some("CompressorRequirements::SafePressure")
    );
    assert_eq!(
        nested_p
            .subject
            .as_ref()
            .and_then(|s| s.value_expr.as_deref()),
        Some("compressor")
    );
}

fn load_optional_upstream_examples(entries: &[(&str, &str)]) -> Option<BTreeMap<String, String>> {
    let base =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/sysml_view_editor");
    let mut files = BTreeMap::new();
    for &(virtual_name, rel_path) in entries {
        let full_path = base.join(rel_path);
        match std::fs::read_to_string(&full_path) {
            Ok(content) => {
                files.insert((*virtual_name).into(), content);
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return None,
            Err(err) => panic!("failed to read {}: {err}", full_path.display()),
        }
    }
    Some(files)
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
fn extracts_ptc_25_04_31_domain_libraries_and_causation() {
    let mut files = BTreeMap::new();
    files.insert(
        "ptc-25-04-31.sysml".into(),
        include_str!("../../../docs/ptc-25-04-31.sysml").into(),
    );
    files.insert(
        "cause.sysml".into(),
        r#"package HazardModel {
private import CauseAndEffect::*;
occurrence powerLoss;
occurrence controllerBrownout;
#causation connection {
    end #cause ::> powerLoss;
    end #effect ::> controllerBrownout;
}
}"#
        .into(),
    );
    let parsed = SysmlEngine::parse_workspace(&files).graph;

    // §9.7 Geometry (ShapeItems::Box on vehicle_b: 4800 x 1840 x 1350 mm)
    let box_geom = parsed
        .geometry_items
        .values()
        .find(|g| g.shape_kind == ShapeKind::Box && g.length_um == Some(4_800_000))
        .expect("expected 4800 mm Box geometry on vehicle_b");
    assert_eq!(box_geom.width_um, Some(1_840_000));
    assert_eq!(box_geom.height_um, Some(1_350_000));

    // §9.3 Metadata (@Risk, @StatusInfo, @Rationale, #mop, #moe)
    assert!(
        parsed
            .metadata_annotations
            .iter()
            .any(|m| m.metaclass == "Risk" && !m.properties.is_empty()),
        "expected @Risk metadata annotation with properties"
    );
    assert!(
        parsed
            .metadata_annotations
            .iter()
            .any(|m| m.metaclass == "StatusInfo" && m.properties.contains_key("status")),
        "expected @StatusInfo metadata annotation"
    );
    assert!(
        parsed
            .metadata_annotations
            .iter()
            .any(|m| m.metaclass == "Rationale" && m.properties.contains_key("text")),
        "expected @Rationale metadata annotation"
    );
    assert!(
        parsed
            .metadata_annotations
            .iter()
            .any(|m| m.is_prefix && m.metaclass == "mop"),
        "expected #mop prefix metadata"
    );

    // §9.5 Cause & Effect + §9.6 Requirement Derivation + #refinement
    assert!(
        parsed
            .connections
            .iter()
            .any(|c| c.kind == RelationshipKind::Derivation),
        "expected #derivation connection in ptc-25-04-31"
    );
    assert!(
        parsed
            .connections
            .iter()
            .any(|c| c.kind == RelationshipKind::Refinement),
        "expected #refinement dependency in ptc-25-04-31"
    );
    assert!(
        parsed
            .connections
            .iter()
            .any(|c| c.kind == RelationshipKind::Causation
                && c.source_path == "powerLoss"
                && c.target_path == "controllerBrownout"),
        "expected #causation connection powerLoss -> controllerBrownout"
    );

    // §9.4 TradeStudies::TradeStudy
    let ts = parsed
        .trade_studies
        .values()
        .find(|t| t.name == "engineTradeOffAnalysis")
        .expect("expected engineTradeOffAnalysis TradeStudy");
    assert_eq!(ts.alternatives.len(), 2);
    assert!(ts
        .alternatives
        .iter()
        .any(|a| a.name == "vehicle_b_engine4cyl" && a.attributes.contains_key("engine.mass")));
}

#[test]
fn stdlib_catalog_external_libs_units_and_interchange_round_trip() {
    // Catalog covers all 94 OMG stdlib files plus Syssur domain libraries
    let catalog = stdlib_catalog();
    let omg_count = catalog
        .iter()
        .filter(|e| e.category != LibraryCategory::SyssurDomain)
        .count();
    assert_eq!(omg_count, 94, "expected 94 bundled OMG stdlib files");
    assert!(
        catalog
            .iter()
            .any(|e| e.category == LibraryCategory::SyssurDomain
                && e.package_name == "AutomotiveSafety"),
        "expected AutomotiveSafety in SyssurDomain catalog"
    );
    let risk_src = stdlib_source("RiskMetadata").expect("RiskMetadata stdlib source");
    let syms = parse_library_symbols("RiskMetadata", risk_src, LibraryCategory::Domain);
    assert!(
        syms.iter().any(|s| s.name == "Risk"
            && s.normative_uuid
                == interchange::normative_library_uuid("RiskMetadata::Risk", false)),
        "expected normative OMG UUID v5 for RiskMetadata::Risk"
    );

    // External custom library mounting resolves user imports cleanly
    let mut ext = BTreeMap::new();
    ext.insert(
        "company_lib.sysml".into(),
        "library package CompanyLib { part def TelemetryRadio; }".into(),
    );
    let mut user = BTreeMap::new();
    user.insert(
        "robot.sysml".into(),
        r#"package MyRobot {
private import CompanyLib::*;
part def Robot {
    part radio : TelemetryRadio;
}
}"#
        .into(),
    );
    let res = SysmlEngine::parse_workspace_with_libraries(&user, &ext);
    let errors: Vec<_> = res
        .graph
        .diagnostics
        .iter()
        .filter(|d| d.severity == DiagnosticSeverity::Error)
        .collect();
    assert!(
        errors.is_empty(),
        "expected 0 errors with external lib: {errors:?}"
    );

    // §9.8 Unit conversion helpers
    assert_eq!(
        units::parse_length_to_micrometers("4800 [mm]"),
        Some(4_800_000)
    );
    assert_eq!(
        units::parse_quantity_to_si_hint("4800 [mm]").as_deref(),
        Some("4.8 m")
    );
    assert_eq!(
        units::parse_quantity_to_si_hint("100 [degC]").as_deref(),
        Some("373.15 K")
    );

    // §9.1 Compact JSON, Full JSON, XMI, and .kpar ZIP round-trip
    let compact = interchange::export_compact_json(&user, &ext).expect("compact json");
    assert!(compact.contains("TelemetryRadio") || compact.contains("@type"));
    let lifted = interchange::import_interchange_json(&compact).expect("import json");
    assert!(!lifted.is_empty());

    let full = interchange::export_full_json(&user, &ext).expect("full json");
    assert!(full.contains("PartDefinition") || full.contains("@id"));

    let xmi = interchange::export_xmi(&user, &ext).expect("xmi export");
    assert!(xmi.contains("<xmi:XMI") && xmi.contains("xmi:id="));

    let kpar_bytes = interchange::export_kpar("my-robot", &user, &ext).expect("kpar export");
    let kpar_back = interchange::import_kpar(&kpar_bytes).expect("kpar import");
    assert_eq!(kpar_back.project_name, "my-robot");
    assert!(kpar_back.files.iter().any(|(n, _)| n == "robot.sysml"));
    assert!(kpar_back
        .files
        .iter()
        .any(|(n, _)| n == "company_lib.sysml"));
    assert_eq!(
        kpar_back.metadata_index.get("MyRobot").map(String::as_str),
        Some("robot.sysml")
    );
}

#[test]
fn evaluates_ptc_25_04_31_package_and_view_metadata_filters() {
    let mut files = BTreeMap::new();
    files.insert(
        "ptc-25-04-31.sysml".into(),
        include_str!("../../../docs/ptc-25-04-31.sysml").into(),
    );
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
    import Src::**[@Safety];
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
    let mut files = BTreeMap::new();
    files.insert(
        "ptc-25-04-31.sysml".into(),
        include_str!("../../../docs/ptc-25-04-31.sysml").into(),
    );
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
fn resolves_standalone_semantic_metadata_user_defined_keywords() {
    let mut files = BTreeMap::new();
    files.insert(
        "sem.sysml".into(),
        r#"package SituationPkg {
private import Metaobjects::SemanticMetadata;
occurrence situations[*] nonunique;
metadata def situation :> SemanticMetadata {
    :>> baseType = situations meta SysML::Usage;
}
#situation def Failure;
#situation batteryLow : Failure;
}"#
        .into(),
    );
    let graph = SysmlEngine::parse_workspace(&files).graph;

    let sm = graph
        .semantic_metadata_defs
        .get(&ElementId::new("SituationPkg::situation"))
        .expect("SemanticMetadataDef SituationPkg::situation");
    assert!(
        sm.base_type
            .as_deref()
            .is_some_and(|b| b.contains("SysML::Usage")),
        "expected base_type to include SysML::Usage, got {:?}",
        sm.base_type
    );

    let failure = graph
        .generic_elements
        .get(&ElementId::new("SituationPkg::Failure"))
        .expect("#situation def Failure");
    assert!(failure.is_def);
    assert_eq!(failure.custom_keyword.as_deref(), Some("situation"));

    let bat = graph
        .generic_elements
        .get(&ElementId::new("SituationPkg::batteryLow"))
        .expect("#situation batteryLow");
    assert!(!bat.is_def);
    assert_eq!(bat.custom_keyword.as_deref(), Some("situation"));
    assert_eq!(
        bat.type_ref.as_ref().map(|t| t.short_name()),
        Some("Failure")
    );
}

#[test]
fn extracts_action_behavioral_nodes_and_succession_flows() {
    let mut files = BTreeMap::new();
    files.insert(
        "actions_full.sysml".into(),
        r#"package ActionFlowFull {
private import ScalarValues::*;
item def Ping;
action def SubStep;
action def Orchestrate {
    in x : Integer;
    perform sub : SubStep;
    accept p : Ping;
    send p to sub;
    assign x := x + 1;
    if x > 0 {
        action posBranch;
    } else {
        action negBranch;
    }
    while x < 10 {
        action stepLoop;
    }
    for i in (1, 2) {
        action eachItem;
    }
    succession flow from sub to p;
    return res : Integer;
}
}"#
        .into(),
    );
    let graph = SysmlEngine::parse_workspace(&files).graph;
    let orch = graph
        .actions
        .get(&ElementId::new("ActionFlowFull::Orchestrate"))
        .expect("Orchestrate action def");
    let kinds: Vec<ActionNodeKind> = orch.children.iter().map(|c| c.kind).collect();
    assert!(kinds.contains(&ActionNodeKind::Perform), "kinds: {kinds:?}");
    assert!(kinds.contains(&ActionNodeKind::Accept), "kinds: {kinds:?}");
    assert!(kinds.contains(&ActionNodeKind::Send), "kinds: {kinds:?}");
    assert!(kinds.contains(&ActionNodeKind::Assign), "kinds: {kinds:?}");
    assert!(kinds.contains(&ActionNodeKind::If), "kinds: {kinds:?}");
    assert!(
        kinds.contains(&ActionNodeKind::WhileLoop),
        "kinds: {kinds:?}"
    );
    assert!(kinds.contains(&ActionNodeKind::ForLoop), "kinds: {kinds:?}");

    let assign_node = orch
        .children
        .iter()
        .find(|c| c.kind == ActionNodeKind::Assign)
        .expect("Assign node");
    assert!(
        assign_node
            .detail
            .as_deref()
            .is_some_and(|d| d.starts_with("assign ")),
        "detail: {:?}",
        assign_node.detail
    );
    let if_node = orch
        .children
        .iter()
        .find(|c| c.kind == ActionNodeKind::If)
        .expect("If node");
    assert!(if_node.children.iter().any(|c| c.name == "posBranch"));
    assert!(if_node.children.iter().any(|c| c.name == "negBranch"));
    assert!(
        orch.return_param
            .as_deref()
            .is_some_and(|r| r.contains("res")),
        "return_param: {:?}",
        orch.return_param
    );
    assert!(graph
        .connections
        .iter()
        .any(|c| c.kind == RelationshipKind::SuccessionFlow));
}

#[test]
fn extracts_state_subactions_parallel_regions_and_bodyless_exhibit() {
    let mut files = BTreeMap::new();
    files.insert(
        "states_full.sysml".into(),
        r#"package StateFull {
state def Machine parallel {
    state idle {
        entry action boot;
        do action monitor;
        exit action shutdown;
    }
    state active;
    transition first idle then active;
}
part controller {
    exhibit state m : Machine;
}
}"#
        .into(),
    );
    let graph = SysmlEngine::parse_workspace(&files).graph;
    let machine = graph
        .states
        .get(&ElementId::new("StateFull::Machine"))
        .expect("Machine state def");
    assert!(machine.is_parallel);
    let idle = machine
        .children
        .iter()
        .find(|c| c.name == "idle")
        .expect("idle state");
    assert!(idle
        .entry_action
        .as_deref()
        .is_some_and(|s| s.contains("boot")));
    assert!(idle
        .do_action
        .as_deref()
        .is_some_and(|s| s.contains("monitor")));
    assert!(idle
        .exit_action
        .as_deref()
        .is_some_and(|s| s.contains("shutdown")));

    let exhibited = graph
        .states
        .get(&ElementId::new("StateFull::controller::m"))
        .expect("bodyless exhibited state");
    assert_eq!(
        exhibited.type_def.as_ref().map(|t| t.short_name()),
        Some("Machine")
    );
}

#[test]
fn extracts_requirements_constraints_calcs_enums_ports_and_part_features() {
    let mut files = BTreeMap::new();
    files.insert(
        "all_ch7.sysml".into(),
        r#"package Ch7Full {
private import ScalarValues::*;
enum def Color { red; green; blue; }
calc def TotalMass {
    in m1 : Real;
    in m2 : Real;
    return sum : Real;
    m1 + m2
}
constraint def MassLimit {
    in m : Real;
    m <= 1000
}
port def MultiBus {
    in item cmd : Integer;
    out item telemetry : Real;
    attribute baudRate : Integer;
}
concern def SafetyConcern;
part def Operator;
requirement def <'R1'> MassReq {
    actor op : Operator;
    stakeholder eng : Operator;
    frame sc : SafetyConcern;
    assume constraint { 1 == 1 }
    require constraint maxCheck : MassLimit;
}
part def Wheel;
part def Chassis {
    ref driver : Operator;
    item payload : Real;
    attribute count : Integer;
    ref snapshot snap0 : Chassis;
    variation part def WheelVar {
        variant part heavyWheel : Wheel;
    }
    assert constraint limit : MassLimit;
    part w1 : Wheel;
    part w2 : Wheel;
    part w3 : Wheel;
    connect (w1, w2, w3);
}
alias ChassisAlias for Chassis;
view compositeView {
    view subView {
        expose Ch7Full::ChassisAlias;
    }
}
}"#
        .into(),
    );
    let graph = SysmlEngine::parse_workspace(&files).graph;

    let color = &graph.generic_elements[&ElementId::new("Ch7Full::Color")];
    assert!(color.members.contains(&"red".to_string()));
    assert!(color.members.contains(&"blue".to_string()));

    let calc = &graph.generic_elements[&ElementId::new("Ch7Full::TotalMass")];
    assert!(calc.members.iter().any(|m| m.contains("in m1")));
    assert!(calc.members.iter().any(|m| m.starts_with("return ")));
    assert!(calc
        .result_expr
        .as_deref()
        .is_some_and(|r| r.contains("m1 + m2")));

    let cstr = &graph.generic_elements[&ElementId::new("Ch7Full::MassLimit")];
    assert!(cstr.members.iter().any(|m| m.contains("in m")));
    assert!(cstr
        .result_expr
        .as_deref()
        .is_some_and(|r| r.contains("1000")));

    let bus = &graph.port_defs[&ElementId::new("Ch7Full::MultiBus")];
    assert!(bus.features.len() >= 3, "port features: {:?}", bus.features);

    let req = &graph.requirements[&ElementId::new("Ch7Full::MassReq")];
    assert!(req.actors.iter().any(|a| a.contains("op")));
    assert!(req.stakeholders.iter().any(|s| s.contains("eng")));
    assert!(!req.framed_concerns.is_empty());
    assert!(!req.assume_constraints.is_empty());
    assert!(!req.require_constraints.is_empty());

    let chassis = &graph.part_defs[&ElementId::new("Ch7Full::Chassis")];
    assert!(chassis.owned_features.iter().any(|f| f.contains("driver")));
    assert!(chassis.owned_features.iter().any(|f| f.contains("payload")));
    assert!(chassis
        .owned_features
        .iter()
        .any(|f| f.contains("assert constraint limit")));
    let conn_edges: Vec<_> = graph
        .connections
        .iter()
        .filter(|c| c.owner_scope == ElementId::new("Ch7Full::Chassis"))
        .collect();
    assert!(
        conn_edges.len() >= 2,
        "n-ary connector edges: {conn_edges:?}"
    );

    assert_eq!(
        graph
            .resolve_part_def(&ElementId::new("ChassisAlias"))
            .map(|p| p.id.as_str()),
        Some("Ch7Full::Chassis")
    );

    let comp = &graph.views[&ElementId::new("Ch7Full::compositeView")];
    assert_eq!(
        comp.child_views,
        vec![ElementId::new("Ch7Full::compositeView::subView")]
    );
}

#[test]
fn extracts_ch8_metadata_bodies_about_targets_and_universal_annotations() {
    let mut files = BTreeMap::new();
    files.insert(
        "ch8.sysml".into(),
        r#"package Ch8Meta {
abstract metadata def BaseRisk {
    attribute totalRisk : Integer;
}
metadata def Risk :> BaseRisk {
    attribute likelihood : Integer;
}
metadata def kw1 {
    attribute level : Integer;
}
metadata def kw2 {
    attribute tag : String;
}
metadata def CustomExt :> SemanticMetadata {
    :>> baseType = ItemUsage meta SysML::ItemUsage;
    :>> annotatedElement : SysML::ItemUsage;
}
#kw1 #kw2 metadata def TaggedMeta {
    attribute weight : Real;
}
#CustomExt #kw2 item multiTagged;
part def Engine;
part engine : Engine;
@Risk about engine {
    totalRisk = 3;
    likelihood = 2;
}
metadata m : Risk about engine {
    totalRisk = 4;
}
action act {
    #kw1 action step {
        @Risk { totalRisk = 1; }
    }
    @Risk { likelihood = 5; }
}
state st {
    state sub {
        @Risk { totalRisk = 2; }
    }
    @Risk { likelihood = 6; }
}
port def BusPort {
    #kw1 port subPort;
    @Risk { totalRisk = 7; }
}
view myView {
    @Risk { totalRisk = 8; }
}
calc c {
    @Risk { totalRisk = 9; }
    in x : Real;
    return y : Real;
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

    let base_risk = &graph.generic_elements[&ElementId::new("Ch8Meta::BaseRisk")];
    assert!(base_risk.is_def);
    assert!(graph
        .element_modifiers
        .get(&base_risk.id)
        .is_some_and(|m| m.is_abstract));
    assert!(
        base_risk
            .members
            .iter()
            .any(|m| m.contains("totalRisk : Integer")),
        "BaseRisk members: {:?}",
        base_risk.members
    );
    let risk = &graph.generic_elements[&ElementId::new("Ch8Meta::Risk")];
    assert!(
        risk.members
            .iter()
            .any(|m| m.contains("likelihood : Integer")),
        "Risk members: {:?}",
        risk.members
    );

    let custom_ext = &graph.semantic_metadata_defs[&ElementId::new("Ch8Meta::CustomExt")];
    assert!(
        custom_ext
            .annotated_element_types
            .iter()
            .any(|t| t.contains("ItemUsage")),
        "annotated_element_types: {:?}",
        custom_ext.annotated_element_types
    );

    let tagged_meta = &graph.generic_elements[&ElementId::new("Ch8Meta::TaggedMeta")];
    assert_eq!(tagged_meta.kind, SysmlElementKind::Metadata);
    assert_eq!(tagged_meta.custom_keywords, vec!["kw1", "kw2"]);
    assert!(tagged_meta
        .members
        .iter()
        .any(|m| m.contains("weight : Real")));

    let multi = &graph.generic_elements[&ElementId::new("Ch8Meta::multiTagged")];
    assert_eq!(multi.custom_keywords, vec!["CustomExt", "kw2"]);
    assert_eq!(multi.kind, SysmlElementKind::Item);

    let anon_risk = graph
        .generic_elements
        .values()
        .find(|e| e.kind == SysmlElementKind::Metadata && !e.is_def && e.is_anonymous)
        .expect("expected anonymous @Risk about engine element");
    assert!(anon_risk
        .annotated_elements
        .iter()
        .any(|t| t.short_name() == "engine"));
    assert!(anon_risk.members.contains(&"totalRisk = 3".to_string()));
    assert!(anon_risk.members.contains(&"likelihood = 2".to_string()));

    let named_m = &graph.generic_elements[&ElementId::new("Ch8Meta::m")];
    assert!(!named_m.is_anonymous);
    assert!(named_m
        .annotated_elements
        .iter()
        .any(|t| t.short_name() == "engine"));
    assert!(named_m.members.contains(&"totalRisk = 4".to_string()));

    for (target, key, expected) in [
        ("Ch8Meta::act", "likelihood", "5"),
        ("Ch8Meta::act::step", "totalRisk", "1"),
        ("Ch8Meta::st", "likelihood", "6"),
        ("Ch8Meta::st::sub", "totalRisk", "2"),
        ("Ch8Meta::BusPort", "totalRisk", "7"),
        ("Ch8Meta::myView", "totalRisk", "8"),
        ("Ch8Meta::c", "totalRisk", "9"),
    ] {
        let tid = ElementId::new(target);
        let anns: Vec<_> = graph
            .metadata_annotations
            .iter()
            .filter(|a| {
                a.target == tid && a.properties.get(key).map(String::as_str) == Some(expected)
            })
            .collect();
        assert!(
            !anns.is_empty(),
            "expected @Risk({key}={expected}) on {target}, got: {:?}",
            graph
                .metadata_annotations
                .iter()
                .filter(|a| a.target == tid)
                .collect::<Vec<_>>()
        );
    }

    assert!(graph.metadata_annotations.iter().any(|a| {
        a.target == ElementId::new("Ch8Meta::act::step") && a.is_prefix && a.metaclass == "kw1"
    }));
    assert!(graph.metadata_annotations.iter().any(|a| {
        a.target == ElementId::new("Ch8Meta::BusPort::subPort")
            && a.is_prefix
            && a.metaclass == "kw1"
    }));
}

#[test]
fn evaluates_chained_metadata_access_filter_expr() {
    let mut files = BTreeMap::new();
    files.insert(
        "ch8_filter.sysml".into(),
        r#"package Ch8Filter {
metadata def Risk {
    attribute totalRisk : Integer;
}
part engine {
    @Risk { totalRisk = 3; }
}
part chassis {
    @Risk { totalRisk = 1; }
}
view highRiskView {
    expose Ch8Filter::*;
    filter (engine @@ Risk).totalRisk == 3;
}
view wildcardRiskView {
    expose Ch8Filter::*;
    filter engine.metadata.totalRisk == 3;
}
view lowRiskView {
    expose Ch8Filter::*;
    filter (engine @@ Risk).totalRisk == 99;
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

    let high = &graph.views[&ElementId::new("Ch8Filter::highRiskView")];
    assert!(
        high.filter_exprs.iter().any(|fe| matches!(
            fe,
            FilterExpr::ChainedPropertyCheck {
                target,
                metaclass,
                property,
                op: Some(FilterCmpOp::Eq),
                expected: Some(exp),
            } if target == "engine" && metaclass == "Risk" && property == "totalRisk" && exp == "3"
        )),
        "expected ChainedPropertyCheck on highRiskView, got: {:?}",
        high.filter_exprs
    );
    let vf_high = ViewFilter {
        expose_patterns: high.expose_patterns.clone(),
        filter_exprs: high.filter_exprs.clone(),
        ..ViewFilter::default()
    };
    assert!(vf_high.matches_filter_exprs_in_graph(graph, Some("PartUsage"), &[]));

    let wild = &graph.views[&ElementId::new("Ch8Filter::wildcardRiskView")];
    let vf_wild = ViewFilter {
        expose_patterns: wild.expose_patterns.clone(),
        filter_exprs: wild.filter_exprs.clone(),
        ..ViewFilter::default()
    };
    assert!(vf_wild.matches_filter_exprs_in_graph(graph, Some("PartUsage"), &[]));

    let low = &graph.views[&ElementId::new("Ch8Filter::lowRiskView")];
    let vf_low = ViewFilter {
        expose_patterns: low.expose_patterns.clone(),
        filter_exprs: low.filter_exprs.clone(),
        ..ViewFilter::default()
    };
    assert!(!vf_low.matches_filter_exprs_in_graph(graph, Some("PartUsage"), &[]));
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
fn exports_rdf_turtle_and_json_ld_with_oslc_traceability_and_escaping() {
    let mut files = BTreeMap::new();
    files.insert(
        "power.sysml".into(),
        include_str!("../../../examples/rover-system/power.sysml").into(),
    );
    files.insert(
        "chassis.sysml".into(),
        include_str!("../../../examples/rover-system/chassis.sysml").into(),
    );
    files.insert(
        "vehicle.sysml".into(),
        include_str!("../../../examples/rover-system/vehicle.sysml").into(),
    );
    files.insert(
        "views.sysml".into(),
        include_str!("../../../examples/rover-system/views.sysml").into(),
    );
    files.insert(
        "notes.sysml".into(),
        r#"package EscapingTest {
    requirement def <'R-ESC'> EscapedReq {
        doc /* Quote "here" and
new line \ backslash */
    }
    part def Actuator;
    satisfy EscapedReq by Actuator;
}"#
        .into(),
    );

    let ttl = crate::interchange::export_rdf_turtle(&files, &BTreeMap::new())
        .expect("RDF/Turtle export succeeds");
    assert!(ttl.contains("@prefix sysml: <https://www.omg.org/spec/SysML/2.0/> ."));
    assert!(ttl.contains("@prefix oslc_rm: <http://open-services.net/ns/rm#> ."));
    assert!(ttl.contains("<urn:uuid:"));
    assert!(ttl.contains("oslc_rm:Requirement"));
    assert!(ttl.contains("oslc_rm:satisfiedBy"));
    assert!(ttl.contains("\\\"here\\\""));
    assert!(ttl.contains("\\\\ backslash"));

    let ld_str = crate::interchange::export_json_ld(&files, &BTreeMap::new())
        .expect("JSON-LD export succeeds");
    let ld_val: serde_json::Value = serde_json::from_str(&ld_str).expect("valid JSON-LD");
    assert!(ld_val["@context"]["oslc_rm"].is_string());
    let graph_nodes = ld_val["@graph"].as_array().expect("@graph array");
    assert!(!graph_nodes.is_empty());
    assert!(
        graph_nodes.iter().any(|n| {
            n["oslc_rm:satisfiedBy"].is_object() || n["oslc_rm:satisfiedBy"].is_array()
        }),
        "expected OSLC satisfiedBy object/array link in JSON-LD @graph"
    );
}

#[test]
fn evaluates_expressions_units_and_interval_solver() {
    let mut files = BTreeMap::new();
    files.insert(
        "calc.sysml".into(),
        r#"package CalcDemo {
    import ScalarValues::*;
    import SI::*;
    attribute lengthM : Real = 2.5;
    attribute limitM : Real;
    requirement MaxLen {
        require constraint { limitM <= 5.0 and limitM >= 1.0 }
    }
}"#
        .into(),
    );

    let qty = crate::eval::evaluate_expression(&files, &BTreeMap::new(), None, "10 [mm] + 2 [cm]");
    assert!(qty.error.is_none(), "quantity eval failed: {:?}", qty);
    assert!(
        qty.value.contains("0.03") || qty.value.contains("30"),
        "unexpected quantity value: {:?}",
        qty
    );

    let scoped = crate::eval::evaluate_expression(
        &files,
        &BTreeMap::new(),
        Some("CalcDemo"),
        "lengthM * 4.0",
    );
    assert!(scoped.error.is_none(), "scoped eval failed: {:?}", scoped);
    assert!(
        scoped.value.contains("10"),
        "unexpected scoped value: {:?}",
        scoped
    );

    let converted = crate::units::convert_unit_quantity(100.0, "degC", "K").unwrap();
    assert!((converted - 373.15).abs() < 1e-6);
    assert!(crate::units::convert_unit_quantity(1.0, "mm", "kg").is_err());

    let verified = crate::eval::verify_workspace_with_solver(&files, &BTreeMap::new(), false);
    assert_eq!(verified.constraints.len(), 1);
    assert!(
        !verified.narrowed_ranges.is_empty()
            || verified.undecided + verified.satisfied + verified.violated == 1
    );
}

#[test]
fn ambient_git_dependency_metadata_parses_without_warnings() {
    let mut files = BTreeMap::new();
    files.insert(
        "deps.sysml".into(),
        r#"package CrossRepoDemo {
    @GitDependency {
        name = "power-lib";
        repo = "https://example.com/lib.git";
        rev = "v1.0.0";
    }
    part def Controller;
}
"#
        .into(),
    );

    let parsed = SysmlEngine::parse_workspace(&files);
    let diags: Vec<_> = parsed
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
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
}

#[test]
fn compressed_stdlib_bundle_decompresses_all_sources_cleanly() {
    assert!(crate::STDLIB_BUNDLE_GZ.len() < 400_000);
    assert!(crate::stdlib_sources().len() >= 90);
    let risk = stdlib_source("RiskMetadata").expect("RiskMetadata stdlib source");
    assert!(risk.contains("Risk"));
}

#[test]
fn ambient_alm_item_metadata_and_oslc_rdf_query_work_end_to_end() {
    let mut files = BTreeMap::new();
    files.insert(
        "alm.sysml".into(),
        r#"package AlmDemo {
    import ScalarValues::*;
    requirement <'CB-101'> BrakingDistance {
        doc /* Vehicle shall stop within 35 meters. */
        attribute brakingDist : Real;
        require constraint { brakingDist <= 35.0 }
        @AlmItem {
            provider = "codebeamer";
            tracker = "1001";
            id = "4201";
            version = "7";
            url = "https://cb.example.com/issue/4201";
            status = "Approved";
            syncHash = "deadbeef";
        }
    }
    constraint def MaxTempConstraint {
        doc /* Operating temp below 85C. */
        @AlmItem {
            provider = "codebeamer";
            tracker = "1002";
            id = "4202";
            version = "3";
            url = "https://cb.example.com/issue/4202";
            status = "Draft";
            syncHash = "cafebabe";
        }
    }
}
"#
        .into(),
    );

    let parsed = SysmlEngine::parse_workspace(&files);
    let diags: Vec<_> = parsed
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
    assert!(
        diags.is_empty(),
        "unexpected diagnostics for @AlmItem: {diags:?}"
    );

    let req_uuid = parsed
        .graph
        .element_uuids
        .get(&ElementId::new("AlmDemo::BrakingDistance"))
        .expect("requirement uuid")
        .clone();

    let rdf_xml = crate::rdf::export_rdf_xml(&parsed.graph, Some("https://syssur.local/oslc/res"));
    assert!(rdf_xml.contains("<rdf:RDF"));
    assert!(rdf_xml.contains("owl:sameAs rdf:resource=\"https://cb.example.com/issue/4201\""));
    assert!(rdf_xml.contains("<syssur:almProvider>codebeamer</syssur:almProvider>"));

    let compact = crate::rdf::export_oslc_compact_preview(
        &parsed.graph,
        Some("https://syssur.local/oslc/res"),
        &req_uuid,
    )
    .expect("compact preview");
    assert!(compact.contains("<oslc:Compact"));
    assert!(compact.contains("<dcterms:title>BrakingDistance</dcterms:title>"));
    assert!(compact.contains("<oslc:shortTitle>CB-101</oslc:shortTitle>"));

    let queried = crate::rdf::query_oslc_resources(
        &parsed.graph,
        Some("https://syssur.local/oslc/res"),
        Some(
            "rdf:type=<http://open-services.net/ns/rm#Requirement> and syssur:almTracker=\"1001\"",
        ),
        None,
        crate::rdf::RdfFormat::Turtle,
    )
    .expect("oslc.where query");
    assert!(queried.contains("BrakingDistance"));
    assert!(!queried.contains("MaxTempConstraint"));
}

#[test]
fn ambient_migration_source_metadata_parses_without_warnings() {
    let mut files = BTreeMap::new();
    files.insert(
        "migrated.sysml".into(),
        r#"package MigratedDemo {
    import ScalarValues::*;
    part def Vehicle {
        @MigrationSource {
            xmiId = "_19_0_1_block_vehicle";
            sourceKind = "uml:Class (Block)";
            dialect = "omg-xmi";
        }
        attribute mass : Real;
    }
}
"#
        .into(),
    );

    let parsed = SysmlEngine::parse_workspace(&files);
    let diags: Vec<_> = parsed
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
    assert!(
        diags.is_empty(),
        "unexpected diagnostics for @MigrationSource: {diags:?}"
    );
}

#[test]
fn iso26262_asil_matrix_and_decomposition_rules_match_standard() {
    use crate::safety::{
        compute_asil, is_valid_asil_decomposition, AsilLevel, Controllability as C, Exposure as E,
        Severity as S,
    };

    let sevs = [(S::S0, 0), (S::S1, 1), (S::S2, 2), (S::S3, 3)];
    let exps = [(E::E0, 0), (E::E1, 1), (E::E2, 2), (E::E3, 3), (E::E4, 4)];
    let ctrls = [(C::C0, 0), (C::C1, 1), (C::C2, 2), (C::C3, 3)];

    for (s, sv) in sevs {
        for (e, ev) in exps {
            for (c, cv) in ctrls {
                let expected = if sv == 0 || ev == 0 || cv == 0 {
                    AsilLevel::Qm
                } else {
                    match sv + ev + cv {
                        10 => AsilLevel::D,
                        9 => AsilLevel::C,
                        8 => AsilLevel::B,
                        7 => AsilLevel::A,
                        _ => AsilLevel::Qm,
                    }
                };
                assert_eq!(
                    compute_asil(s, e, c),
                    expected,
                    "mismatch for {s:?} {e:?} {c:?}"
                );
            }
        }
    }

    assert!(is_valid_asil_decomposition(
        AsilLevel::D,
        AsilLevel::B,
        AsilLevel::B
    ));
    assert!(is_valid_asil_decomposition(
        AsilLevel::D,
        AsilLevel::C,
        AsilLevel::A
    ));
    assert!(is_valid_asil_decomposition(
        AsilLevel::D,
        AsilLevel::A,
        AsilLevel::C
    ));
    assert!(is_valid_asil_decomposition(
        AsilLevel::C,
        AsilLevel::B,
        AsilLevel::A
    ));
    assert!(is_valid_asil_decomposition(
        AsilLevel::B,
        AsilLevel::A,
        AsilLevel::A
    ));
    assert!(!is_valid_asil_decomposition(
        AsilLevel::D,
        AsilLevel::B,
        AsilLevel::A
    ));
    assert!(!is_valid_asil_decomposition(
        AsilLevel::C,
        AsilLevel::A,
        AsilLevel::A
    ));
}

#[test]
fn iso26262_library_parses_user_hara_model_and_lints_violations() {
    use crate::safety::{extract_hara_rows, run_iso26262_lint, AsilLevel};

    let mut files = BTreeMap::new();
    files.insert(
        "aeb_hara.sysml".into(),
        r#"package AebHARA {
    private import AutomotiveSafety::ISO26262::*;
    private import SI::s;

    part aebItem : ItemDefinition {
        attribute :>> itemVersion = "1.0";
    }

    #malfunction occurrence mUnintendedBrake : MalfunctioningBehavior {
        attribute :>> failureMode = FailureModeCategory::UnintendedActivation;
        attribute :>> affectedFunction = "AEB Emergency Deceleration";
    }

    occurrence sitHighway : OperationalSituation {
        attribute :>> drivingScenario = "Highway cruise 120 km/h with following traffic";
        attribute :>> exposure = Exposure::E4;
    }

    #hazardousEvent occurrence heUnintendedHighwayBrake : HazardousEvent {
        @Asil { level = ASIL::ASIL_D; }
        ref :>> malfunction = mUnintendedBrake;
        ref :>> situation = sitHighway;
        attribute :>> severity = Severity::S3;
        attribute :>> exposure = Exposure::E4;
        attribute :>> controllability = Controllability::C3;
        attribute :>> asil = ASIL::ASIL_D;
    }

    #safetyGoal requirement <'SG-01'> preventUnintendedBraking : SafetyGoal {
        @Asil { level = ASIL::ASIL_D; }
        attribute :>> asil = ASIL::ASIL_D;
        attribute :>> ftti = 0.04 [s];
        attribute :>> safeState = "Inhibit AEB torque request and alert driver";
        attribute :>> mitigatedHazard = "heUnintendedHighwayBrake";
    }

    #fsr requirement <'FSR-01'> redundantPlausibilityCheck : FunctionalSafetyRequirement {
        @Asil { level = ASIL::ASIL_D; }
        attribute :>> asil = ASIL::ASIL_D;
        attribute :>> parentGoal = "SG-01";
    }

    #tsr requirement <'TSR-01a'> radarChannelPlausibility : TechnicalSafetyRequirement {
        @Asil {
            level = ASIL::ASIL_B;
            decomposedFrom = ASIL::ASIL_D;
        }
        @AsilDecomposition {
            original = ASIL::ASIL_D;
            partA = ASIL::ASIL_B;
            partB = ASIL::ASIL_B;
            independent = true;
        }
        attribute :>> asil = ASIL::ASIL_B;
        attribute :>> decomposedFrom = ASIL::ASIL_D;
        attribute :>> parentFsr = "FSR-01";
    }
}
"#
        .into(),
    );

    let parsed = SysmlEngine::parse_workspace(&files);
    let err_or_warn: Vec<_> = parsed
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
    assert!(
        err_or_warn.is_empty(),
        "valid ISO 26262 model should produce 0 errors/warnings, got: {err_or_warn:?}"
    );

    let rows = extract_hara_rows(&parsed.graph);
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(row.event_name, "heUnintendedHighwayBrake");
    assert_eq!(row.computed_asil, Some(AsilLevel::D));
    assert_eq!(row.declared_asil, Some(AsilLevel::D));
    assert_eq!(
        row.safety_goal_name.as_deref(),
        Some("[SG-01] preventUnintendedBraking")
    );
    assert_eq!(row.ftti.as_deref(), Some("0.04 [s]"));
    assert_eq!(
        row.safe_state.as_deref(),
        Some("Inhibit AEB torque request and alert driver")
    );
    assert_eq!(
        row.derived_fsrs,
        vec!["[FSR-01] redundantPlausibilityCheck"]
    );
    assert_eq!(row.derived_tsrs, vec!["[TSR-01a] radarChannelPlausibility"]);

    // Faulty model exercises all 4 ISO 26262 lint rules
    let mut bad_files = BTreeMap::new();
    bad_files.insert(
        "bad_hara.sysml".into(),
        r#"package BadHARA {
    private import AutomotiveSafety::ISO26262::*;

    occurrence heWrongAsil : HazardousEvent {
        attribute severity = Severity::S3;
        attribute exposure = Exposure::E4;
        attribute controllability = Controllability::C3;
        attribute asil = ASIL::ASIL_B;
    }

    requirement <'SG-99'> incompleteGoal : SafetyGoal {
        attribute asil = ASIL::ASIL_C;
    }

    part badSplit {
        @AsilDecomposition {
            original = ASIL::ASIL_D;
            partA = ASIL::ASIL_B;
            partB = ASIL::ASIL_A;
            independent = true;
        }
    }
}
"#
        .into(),
    );
    let bad = SysmlEngine::parse_workspace(&bad_files);
    let safety_diags = run_iso26262_lint(&bad.graph);
    let rules: Vec<_> = safety_diags
        .iter()
        .filter_map(|d| d.rule.as_deref())
        .collect();
    assert!(rules.contains(&"iso26262-asil-mismatch"), "{rules:?}");
    assert!(rules.contains(&"iso26262-missing-safety-goal"), "{rules:?}");
    assert!(
        rules.contains(&"iso26262-safety-goal-incomplete"),
        "{rules:?}"
    );
    assert!(
        rules.contains(&"iso26262-invalid-decomposition"),
        "{rules:?}"
    );
}

#[test]
fn smt_verifies_valid_asil_decomposition_and_qualified_downstream_voter() {
    let mut files = BTreeMap::new();
    files.insert(
        "aeb_smt.sysml".into(),
        r#"package AebSmtPass {
    private import AutomotiveSafety::ISO26262::*;

    port def FramePort;
    part def RadarChannel {
        @Asil { level = ASIL::ASIL_B; }
        port targetOut : FramePort;
    }
    part def CameraChannel {
        @Asil { level = ASIL::ASIL_B; }
        port targetOut : FramePort;
    }
    part def AebController {
        @Asil { level = ASIL::ASIL_D; }
        port radarIn : ~FramePort;
        port cameraIn : ~FramePort;
    }
    part def System {
        part radar : RadarChannel {
            @AsilDecomposition {
                original = ASIL::ASIL_D;
                partA = ASIL::ASIL_B;
                partB = ASIL::ASIL_B;
                elementA = "radar";
                elementB = "camera";
                independent = true;
            }
        }
        part camera : CameraChannel;
        part controller : AebController;
        connect radar.targetOut to controller.radarIn;
        connect camera.targetOut to controller.cameraIn;
    }
}
"#
        .into(),
    );

    let rep = crate::eval::verify_workspace_with_solver(&files, &BTreeMap::new(), true);
    assert!(
        rep.constraints.is_empty(),
        "synthetic ASIL constraints must not leak into user constraints: {:?}",
        rep.constraints
    );
    assert_eq!(rep.asil_decompositions.len(), 1);
    let proof = &rep.asil_decompositions[0];
    assert!(proof.algebraic_valid, "algebraic should pass: {proof:?}");
    assert!(proof.independence.verified, "FFI should pass: {proof:?}");
    assert!(proof.overall_valid, "overall proof should pass: {proof:?}");
    assert!(
        proof
            .independence
            .ffi_justifications
            .iter()
            .any(|j| j.contains("controller") && j.contains("qualified")),
        "expected downstream controller qualification note: {:?}",
        proof.independence.ffi_justifications
    );
}

#[test]
fn smt_detects_invalid_decomposition_and_synthesizes_underconstrained_witness() {
    let mut bad_files = BTreeMap::new();
    bad_files.insert(
        "invalid_split.sysml".into(),
        r#"package BadSplit {
    private import AutomotiveSafety::ISO26262::*;
    part p {
        @AsilDecomposition {
            original = ASIL::ASIL_D;
            partA = ASIL::ASIL_B;
            partB = ASIL::ASIL_A;
            independent = true;
        }
    }
}
"#
        .into(),
    );
    let bad_rep = crate::eval::verify_workspace_with_solver(&bad_files, &BTreeMap::new(), true);
    assert_eq!(bad_rep.asil_decompositions.len(), 1);
    let bad = &bad_rep.asil_decompositions[0];
    assert!(!bad.algebraic_valid);
    assert_eq!(bad.algebraic_status, "Violated");
    assert!(!bad.overall_valid);

    let mut synth_files = BTreeMap::new();
    synth_files.insert(
        "synth_split.sysml".into(),
        r#"package SynthSplit {
    private import AutomotiveSafety::ISO26262::*;
    part p {
        @AsilDecomposition {
            original = ASIL::ASIL_D;
            partA = ASIL::ASIL_A;
            independent = true;
        }
    }
}
"#
        .into(),
    );
    let synth_rep = crate::eval::verify_workspace_with_solver(&synth_files, &BTreeMap::new(), true);
    assert_eq!(synth_rep.asil_decompositions.len(), 1);
    let synth = &synth_rep.asil_decompositions[0];
    assert!(synth.algebraic_valid, "expected valid synthesis: {synth:?}");
    assert_eq!(synth.algebraic_status, "Synthesized");
    assert!(
        !synth.witnesses.is_empty()
            && synth
                .witnesses
                .iter()
                .any(|(_, v)| v.contains("3") || v.contains("ASIL C") || v.contains("4")),
        "expected synthesized witness >= 3 / ASIL C: {:?}",
        synth.witnesses
    );
}

#[test]
fn smt_verifies_recursive_multilevel_requirement_decomposition() {
    let make_doc = |tsr_b_asil: &str| {
        format!(
            r#"package MultiLevelAsil {{
    private import AutomotiveSafety::ISO26262::*;

    part def Arch {{
        part p1a;
        part p1b;
        part p2;
    }}

    #safetyGoal requirement <'SG-1'> sgMain : SafetyGoal {{
        attribute :>> asil = ASIL::ASIL_D;
        attribute :>> ftti = 0.05;
        attribute :>> safeState = "Stop";
    }}

    #fsr requirement <'FSR-A'> fsrA : FunctionalSafetyRequirement {{
        attribute :>> asil = ASIL::ASIL_B;
        attribute :>> decomposedFrom = ASIL::ASIL_D;
        attribute :>> parentGoal = "SG-1";
    }}

    #fsr requirement <'FSR-B'> fsrB : FunctionalSafetyRequirement {{
        attribute :>> asil = ASIL::ASIL_B;
        attribute :>> decomposedFrom = ASIL::ASIL_D;
        attribute :>> allocatedElement = "p2";
        attribute :>> parentGoal = "SG-1";
    }}

    #tsr requirement <'TSR-1a'> tsr1a : TechnicalSafetyRequirement {{
        attribute :>> asil = ASIL::ASIL_A;
        attribute :>> decomposedFrom = ASIL::ASIL_B;
        attribute :>> allocatedElement = "p1a";
        attribute :>> parentFsr = "FSR-A";
    }}

    #tsr requirement <'TSR-1b'> tsr1b : TechnicalSafetyRequirement {{
        attribute :>> asil = ASIL::{tsr_b_asil};
        attribute :>> decomposedFrom = ASIL::ASIL_B;
        attribute :>> allocatedElement = "p1b";
        attribute :>> parentFsr = "FSR-A";
    }}
}}
"#
        )
    };

    let mut ok_files = BTreeMap::new();
    ok_files.insert("ok.sysml".into(), make_doc("ASIL_A"));
    let ok_rep = crate::eval::verify_workspace_with_solver(&ok_files, &BTreeMap::new(), true);
    assert_eq!(ok_rep.asil_decompositions.len(), 2);
    assert!(
        ok_rep.asil_decompositions.iter().all(|d| d.overall_valid),
        "all multi-level decompositions should pass: {:?}",
        ok_rep.asil_decompositions
    );

    let mut fail_files = BTreeMap::new();
    fail_files.insert("fail.sysml".into(), make_doc("QM"));
    let fail_rep = crate::eval::verify_workspace_with_solver(&fail_files, &BTreeMap::new(), true);
    assert_eq!(fail_rep.asil_decompositions.len(), 2);
    assert!(
        fail_rep
            .asil_decompositions
            .iter()
            .all(|d| !d.overall_valid),
        "QM nested leaf must invalidate both FSR-A and SG-1: {:?}",
        fail_rep.asil_decompositions
    );
}

#[test]
fn smt_ffi_catches_structural_violations_and_honors_ffi_annotation() {
    let run = |src: &str| {
        let mut f = BTreeMap::new();
        f.insert("ffi.sysml".into(), src.to_string());
        crate::eval::verify_workspace_with_solver(&f, &BTreeMap::new(), false)
    };

    // 1. Same element violation
    let same = run(r#"package SameElem {
    private import AutomotiveSafety::ISO26262::*;
    part def Sys {
        part ch1 {
            @AsilDecomposition {
                original = ASIL::ASIL_D;
                partA = ASIL::ASIL_B;
                partB = ASIL::ASIL_B;
                elementA = "ch1";
                elementB = "ch1";
            }
        }
    }
}"#);
    assert!(!same.asil_decompositions[0].independence.verified);

    // 2. Nested containment violation
    let nested = run(r#"package NestedElem {
    private import AutomotiveSafety::ISO26262::*;
    part def Sys {
        part outer {
            part inner;
            @AsilDecomposition {
                original = ASIL::ASIL_D;
                partA = ASIL::ASIL_B;
                partB = ASIL::ASIL_B;
                elementA = "outer";
                elementB = "inner";
            }
        }
    }
}"#);
    assert!(!nested.asil_decompositions[0].independence.verified);

    // 3. Unisolated direct connection
    let direct = run(r#"package DirectConn {
    private import AutomotiveSafety::ISO26262::*;
    port def Sig;
    part def Sys {
        part a {
            port p : Sig;
            @AsilDecomposition {
                original = ASIL::ASIL_D;
                partA = ASIL::ASIL_B;
                partB = ASIL::ASIL_B;
                elementA = "a";
                elementB = "b";
            }
        }
        part b { port p : ~Sig; }
        connect a.p to b.p;
    }
}"#);
    assert!(!direct.asil_decompositions[0].independence.verified);

    // 4. Shared upstream CCF -> fails without @FreedomFromInterference, passes with it
    let ccf_bad = run(r#"package CcfBad {
    private import AutomotiveSafety::ISO26262::*;
    port def Pwr;
    part def Sys {
        part pwr { port outP : Pwr; }
        part chA {
            port inP : ~Pwr;
            @AsilDecomposition {
                original = ASIL::ASIL_D;
                partA = ASIL::ASIL_B;
                partB = ASIL::ASIL_B;
                elementA = "chA";
                elementB = "chB";
            }
        }
        part chB { port inP : ~Pwr; }
        connect pwr.outP to chA.inP;
        connect pwr.outP to chB.inP;
    }
}"#);
    assert!(!ccf_bad.asil_decompositions[0].independence.verified);
    assert!(ccf_bad.asil_decompositions[0]
        .independence
        .findings
        .iter()
        .any(|f| f.contains("CCF")));

    let ccf_good = run(r#"package CcfGood {
    private import AutomotiveSafety::ISO26262::*;
    port def Pwr;
    part def Sys {
        part pwr {
            @FreedomFromInterference {
                mechanism = "Dual isolated regulators with current limiters";
            }
            port outP : Pwr;
        }
        part chA {
            port inP : ~Pwr;
            @AsilDecomposition {
                original = ASIL::ASIL_D;
                partA = ASIL::ASIL_B;
                partB = ASIL::ASIL_B;
                elementA = "chA";
                elementB = "chB";
            }
        }
        part chB { port inP : ~Pwr; }
        connect pwr.outP to chA.inP;
        connect pwr.outP to chB.inP;
    }
}"#);
    assert!(
        ccf_good.asil_decompositions[0].overall_valid,
        "CCF justified by @FreedomFromInterference should pass: {:?}",
        ccf_good.asil_decompositions[0]
    );
}

#[test]
fn safety_analysis_derives_hybrid_fmeca_rpn_ap_and_residual_fit() {
    use crate::safety_analysis::{
        compute_action_priority, format_fmea_csv, format_fmea_markdown, generate_fmea,
        ActionPriority,
    };

    assert_eq!(compute_action_priority(9, 4, 2), ActionPriority::High);
    assert_eq!(compute_action_priority(9, 2, 2), ActionPriority::Medium);
    assert_eq!(compute_action_priority(3, 2, 2), ActionPriority::Low);

    let mut files = BTreeMap::new();
    files.insert(
        "hybrid_fmea.sysml".into(),
        r#"package HybridFmea {
    private import AutomotiveSafety::ISO26262::*;

    port def DataPort;
    action def ComputeCmd;

    part def Actuator {
        @Asil { level = ASIL::ASIL_D; }
        port cmdIn : ~DataPort;
        perform action drive : ComputeCmd {
            @FailureMode {
                mode = "Spurious valve activation";
                category = FailureModeCategory::UnintendedActivation;
                cause = "Driver FET short";
                localEffect = "Valve opens uncommanded";
                detection = "Current sense monitor";
                severity = 10;
                occurrenceRating = 4;
                detectionRating = 3;
                fitRate = 100.0;
                diagnosticCoverage = 0.98;
                relatedHazard = "HE-10";
            }
        }
    }

    part def Sensor {
        @Asil { level = ASIL::ASIL_C; }
        port dataOut : DataPort;
    }

    part def System {
        part sensor : Sensor;
        part actuator : Actuator;
        connect sensor.dataOut to actuator.cmdIn;
    }

    #hazardousEvent occurrence <'HE-10'> heSpurious : HazardousEvent {
        attribute :>> severity = Severity::S3;
        attribute :>> exposure = Exposure::E4;
        attribute :>> controllability = Controllability::C3;
        attribute :>> asil = ASIL::ASIL_D;
    }

    part sys : System;
}
"#
        .into(),
    );

    let parsed = SysmlEngine::parse_workspace(&files);
    let rep = generate_fmea(&parsed.graph);
    assert_eq!(
        rep.rows.len(),
        2,
        "expected 1 explicit + 1 inferred row: {:?}",
        rep.rows
    );
    let explicit = rep.rows.iter().find(|r| !r.inferred).expect("explicit row");
    assert_eq!(explicit.rpn, Some(120));
    assert_eq!(explicit.action_priority, Some(ActionPriority::High));
    let rf = explicit.residual_fit.expect("residual fit");
    assert!((rf - 2.0).abs() < 1e-6, "100 * (1 - 0.98) = 2.0, got {rf}");

    let inferred = rep.rows.iter().find(|r| r.inferred).expect("inferred row");
    assert_eq!(inferred.element_name, "sensor");
    assert!(
        inferred
            .local_effect
            .as_deref()
            .is_some_and(|e| e.contains("actuator")),
        "expected downstream effect propagation: {:?}",
        inferred.local_effect
    );

    let csv = format_fmea_csv(&rep);
    assert!(csv.contains("Spurious valve activation"));
    let md = format_fmea_markdown(&rep);
    assert!(md.contains("| FMEA-001 |"));
}

#[test]
fn safety_analysis_derives_fta_gates_mcs_pmhf_and_exports() {
    use crate::safety_analysis::{
        format_fta_mermaid, format_fta_open_psa_xml, format_fta_svg, generate_fta, FtaGateKind,
        FtaNodeKind, DEFAULT_MISSION_HOURS,
    };

    let mut files = BTreeMap::new();
    files.insert(
        "fta_model.sysml".into(),
        r#"package FtaModel {
    private import AutomotiveSafety::ISO26262::*;

    port def Sig;

    part def ChannelA {
        @Asil { level = ASIL::ASIL_B; }
        @FailureMode {
            mode = "ChA erroneous output";
            fitRate = 100.0;
            diagnosticCoverage = 0.90;
            relatedHazard = "HE-01";
        }
        port outP : Sig;
    }

    part def ChannelB {
        @Asil { level = ASIL::ASIL_B; }
        @FailureMode {
            mode = "ChB erroneous output";
            fitRate = 100.0;
            diagnosticCoverage = 0.90;
            relatedHazard = "HE-01";
        }
        port outP : Sig;
    }

    part def Voter {
        @Asil { level = ASIL::ASIL_D; }
        @FailureMode {
            mode = "Voter lockstep fault";
            fitRate = 200.0;
            diagnosticCoverage = 0.99;
            relatedHazard = "HE-01";
        }
        port inA : ~Sig;
        port inB : ~Sig;
    }

    part def RedundantSys {
        part chA : ChannelA {
            @AsilDecomposition {
                original = ASIL::ASIL_D;
                partA = ASIL::ASIL_B;
                partB = ASIL::ASIL_B;
                elementA = "chA";
                elementB = "chB";
                independent = true;
            }
        }
        part chB : ChannelB;
        part voter : Voter;
        connect chA.outP to voter.inA;
        connect chB.outP to voter.inB;
    }

    #hazardousEvent occurrence <'HE-01'> heTop : HazardousEvent {
        attribute :>> severity = Severity::S3;
        attribute :>> exposure = Exposure::E4;
        attribute :>> controllability = Controllability::C3;
        attribute :>> asil = ASIL::ASIL_D;
    }

    part sys : RedundantSys;
}
"#
        .into(),
    );

    let parsed = SysmlEngine::parse_workspace(&files);
    let fta = generate_fta(&parsed.graph, DEFAULT_MISSION_HOURS);
    assert_eq!(fta.trees.len(), 1);
    let tree = &fta.trees[0];
    assert_eq!(
        tree.spf_count, 1,
        "voter should be 1 SPF: {:?}",
        tree.minimal_cut_sets
    );
    assert_eq!(
        tree.dpf_count, 1,
        "(chA AND chB) should be 1 DPF: {:?}",
        tree.minimal_cut_sets
    );
    let pmhf = tree.computed_pmhf_fit.expect("PMHF computed");
    assert!(
        pmhf > 1.99 && pmhf < 2.1,
        "expected ~2.001 FIT (2.0 from voter + ~0.001 from chA*chB), got {pmhf}"
    );
    assert_eq!(tree.pmhf_meets_target, Some(true));

    fn has_gate(n: &crate::safety_analysis::FtaNode, gk: FtaGateKind) -> bool {
        matches!(n.kind, FtaNodeKind::Gate(g) if g == gk)
            || n.children.iter().any(|c| has_gate(c, gk))
    }
    assert!(has_gate(&tree.root, FtaGateKind::And));
    assert!(has_gate(&tree.root, FtaGateKind::Or));

    let mmd = format_fta_mermaid(tree);
    assert!(mmd.starts_with("flowchart TD"));
    let svg = format_fta_svg(tree);
    assert!(svg.contains("<svg") && svg.contains("</svg>") && svg.contains("AND"));
    let xml = format_fta_open_psa_xml(tree);
    assert!(
        xml.contains("<opsa-mef>") && xml.contains("<define-fault-tree") && xml.contains("<and>")
    );
}

#[test]
fn iso21434_risk_matrix_attack_potential_and_cal_match_standard() {
    use crate::cyber::{
        compute_cal, compute_risk_value, AttackPotential, CalLevel, FeasibilityLevel, ImpactLevel,
    };

    let high_ap = AttackPotential {
        elapsed_time: 1,
        expertise: 3,
        knowledge: 3,
        window: 1,
        equipment: 0,
    };
    assert_eq!(high_ap.total(), 8);
    assert_eq!(high_ap.feasibility(), FeasibilityLevel::High);

    let vlow_ap = AttackPotential {
        elapsed_time: 19,
        expertise: 8,
        knowledge: 7,
        window: 10,
        equipment: 7,
    };
    assert_eq!(vlow_ap.total(), 51);
    assert_eq!(vlow_ap.feasibility(), FeasibilityLevel::VeryLow);

    assert_eq!(
        compute_risk_value(ImpactLevel::Severe, FeasibilityLevel::High),
        5
    );
    assert_eq!(
        compute_risk_value(ImpactLevel::Severe, FeasibilityLevel::Medium),
        4
    );
    assert_eq!(
        compute_risk_value(ImpactLevel::Major, FeasibilityLevel::High),
        4
    );
    assert_eq!(
        compute_risk_value(ImpactLevel::Negligible, FeasibilityLevel::High),
        1
    );

    assert_eq!(
        compute_cal(ImpactLevel::Severe, FeasibilityLevel::High),
        CalLevel::Cal4
    );
    assert_eq!(
        compute_cal(ImpactLevel::Major, FeasibilityLevel::High),
        CalLevel::Cal3
    );
    assert_eq!(
        compute_cal(ImpactLevel::Major, FeasibilityLevel::Medium),
        CalLevel::Cal2
    );
    assert_eq!(
        compute_cal(ImpactLevel::Negligible, FeasibilityLevel::Low),
        CalLevel::Qm
    );
}

#[test]
fn iso21434_tara_attack_paths_safety_bridge_and_lint_rules_work() {
    use crate::cyber::{
        format_attack_tree_mermaid, format_attack_tree_svg, format_compliance_markdown,
        format_tara_csv, format_tara_markdown, generate_attack_paths, generate_compliance_report,
        generate_tara, run_iso21434_lint, CalLevel, ImpactLevel,
    };

    let mut files = BTreeMap::new();
    files.insert(
        "tara.sysml".into(),
        r#"package ConnectedTaraDemo {
    private import AutomotiveSafety::ISO26262::*;
    private import AutomotiveCybersecurity::ISO21434::*;

    port def WanPort;
    port def BusPort;

    part def Tcu {
        @Asset { assetName = "tcu"; entryPoint = true; }
        port wanOut : WanPort;
    }
    part def Gateway {
        @Asset { assetName = "gateway"; }
        @CyberControl {
            mechanism = "SecOC Firewall";
            mitigatedCwe = "CWE-345";
            riskReduction = 2;
        }
        port inWan : ~WanPort;
        port outBus : BusPort;
    }
    part def BrakeEcu {
        @Asil { level = ASIL::ASIL_D; }
        @Asset { assetName = "brakeEcu"; linkedSafetyItem = "HE-99"; }
        port inBus : ~BusPort;
    }
    part def Veh {
        part tcu : Tcu;
        part gateway : Gateway;
        part brakeEcu : BrakeEcu;
        connect tcu.wanOut to gateway.inWan;
        connect gateway.outBus to brakeEcu.inBus;
    }
    part veh : Veh;

    #hazardousEvent occurrence <'HE-99'> heBrakeAttack : HazardousEvent {
        attribute :>> severity = Severity::S3;
        attribute :>> exposure = Exposure::E4;
        attribute :>> controllability = Controllability::C3;
        attribute :>> asil = ASIL::ASIL_D;
    }

    #safetyGoal requirement <'SG-99'> sgBrake : SafetyGoal {
        attribute :>> asil = ASIL::ASIL_D;
        attribute :>> ftti = 0.05;
        attribute :>> safeState = "Inhibit spoofed torque";
        attribute :>> mitigatedHazard = "HE-99";
    }

    #damageScenario occurrence <'DS-99'> dsBrake : DamageScenario {
        attribute :>> targetAsset = "brakeEcu";
        attribute :>> linkedHazard = "HE-99";
    }

    #threatScenario occurrence <'TS-99'> tsCanSpoof : ThreatScenario {
        attribute :>> targetAsset = "brakeEcu";
        attribute :>> targetDamage = "DS-99";
        attribute :>> stride = StrideCategory::Tampering;
        attribute :>> uneceR155 = UneceR155Category::CommunicationChannels_4_3_2;
        attribute :>> cweId = "CWE-345";
        attribute :>> elapsedTime = ElapsedTime::LessThanOneWeek;
        attribute :>> expertise = ExpertiseLevel::Proficient;
        attribute :>> knowledge = KnowledgeLevel::Restricted;
        attribute :>> windowOfOpportunity = WindowOfOpportunity::Easy;
        attribute :>> equipment = EquipmentLevel::Standard;
        attribute :>> treatment = RiskTreatment::Reduce;
    }

    #attackPath occurrence <'AP-99'> apSpoof : AttackPath {
        attribute :>> targetThreat = "TS-99";
        attribute :>> cweId = "CWE-345";
        attribute :>> gate = AttackGateKind::AND;
    }
}
"#
        .into(),
    );

    let parsed = SysmlEngine::parse_workspace(&files);
    let errs: Vec<_> = parsed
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
    assert!(
        errs.is_empty(),
        "expected 0 errors/warnings on ConnectedTaraDemo: {errs:?}"
    );

    let tara = generate_tara(&parsed.graph);
    assert!(tara.assets.len() >= 3);
    let ts99 = tara
        .threats
        .iter()
        .find(|t| t.name.contains("TS-99"))
        .expect("TS-99 threat");
    assert_eq!(ts99.impact.safety, ImpactLevel::Severe);
    assert_eq!(ts99.safety_asil, Some(crate::safety::AsilLevel::D));
    assert_eq!(ts99.risk_value, 5);
    assert_eq!(ts99.cal, CalLevel::Cal4);
    assert!(
        ts99.residual_risk < ts99.risk_value,
        "expected SecOC Firewall to reduce risk"
    );

    let paths = generate_attack_paths(&parsed.graph);
    assert!(
        paths
            .multi_hop_paths
            .iter()
            .any(|p| p.hops == vec!["tcu", "gateway", "brakeEcu"]),
        "expected multi-hop path tcu -> gateway -> brakeEcu: {:?}",
        paths.multi_hop_paths
    );
    assert!(!paths.trees.is_empty());
    assert!(format_attack_tree_mermaid(&paths.trees[0]).starts_with("flowchart TD"));
    assert!(format_attack_tree_svg(&paths.trees[0]).contains("<svg"));
    assert!(format_tara_csv(&tara).contains("CWE-345"));
    assert!(format_tara_markdown(&tara).contains("| TS-001 |"));

    let comp = generate_compliance_report(&parsed.graph);
    assert!(comp.categories_addressed >= 1);
    assert!(format_compliance_markdown(&comp).contains("UNECE R155"));

    // Faulty model exercises ISO 21434 lint rules
    let mut bad_files = BTreeMap::new();
    bad_files.insert(
        "bad_cyber.sysml".into(),
        r#"package BadCyber {
    private import AutomotiveCybersecurity::ISO21434::*;
    #threatScenario occurrence tsUnmitigated : ThreatScenario {
        attribute :>> targetAsset = "ecu";
        attribute :>> stride = StrideCategory::Spoofing;
        attribute :>> safetyImpact = ImpactLevel::Severe;
        attribute :>> feasibility = FeasibilityLevel::High;
    }
}
"#
        .into(),
    );
    let bad = SysmlEngine::parse_workspace(&bad_files);
    let rules: Vec<_> = run_iso21434_lint(&bad.graph)
        .into_iter()
        .filter_map(|d| d.rule)
        .collect();
    assert!(
        rules.contains(&"iso21434-unmitigated-high-risk".to_string()),
        "{rules:?}"
    );
    assert!(
        rules.contains(&"iso21434-missing-treatment".to_string()),
        "{rules:?}"
    );
    assert!(
        rules.contains(&"iso21434-missing-cwe-or-r155".to_string()),
        "{rules:?}"
    );
}

#[test]
fn mbple_variability_extraction_csp_blocking_z3_and_materialization() {
    use crate::variability::{
        autocomplete_configuration, evaluate_configuration, extract_variability_model,
        format_variability_csv, format_variability_markdown, materialize_configuration_sysml,
        verify_configuration_with_z3, workspace_has_variability, VariationDiscipline,
    };

    let mut files = BTreeMap::new();
    let src = r#"
package VehicleLine {
    private import ScalarValues::*;
    private import Variability::MBPLE::*;

    part def PowertrainUnit;
    part def ElectricDrive :> PowertrainUnit;
    part def HybridDrive :> PowertrainUnit;
    part def ThermalDrive :> PowertrainUnit;

    part def EnergyStorageUnit;
    part def BatteryPack :> EnergyStorageUnit;
    part def HybridPack :> EnergyStorageUnit;
    part def FuelTank :> EnergyStorageUnit;

    part def BrakingUnit;
    part def RegenBraking :> BrakingUnit;
    part def HydraulicBraking :> BrakingUnit;

    enum def DriveModeChoice {
        enum Eco;
        enum Sport;
    }

    part def VehicleProductLine {
        @Excludes {
            pointA = "powertrain";
            variantA = "electricDrive";
            pointB = "energyStorage";
            variantB = "fuelTank";
            rationale = "Pure EV has no combustion fuel tank.";
        }
        @Requires {
            whenPoint = "powertrain";
            whenVariant = "electricDrive";
            requirePoint = "braking";
            requireVariant = "regenBraking";
            rationale = "EV mandates regenerative braking.";
        }
        @Requires {
            whenPoint = "powertrain";
            whenVariant = "hybridDrive";
            requirePoint = "energyStorage";
            requireVariant = "hybridPack";
        }
        @Excludes {
            pointA = "powertrain";
            variantA = "thermalDrive";
            pointB = "energyStorage";
            variantB = "batteryPack";
        }

        variation part powertrain : PowertrainUnit {
            variant part electricDrive : ElectricDrive;
            variant part hybridDrive : HybridDrive;
            variant part thermalDrive : ThermalDrive;
        }
        variation part energyStorage : EnergyStorageUnit {
            variant part batteryPack : BatteryPack;
            variant part hybridPack : HybridPack;
            variant part fuelTank : FuelTank;
        }
        variation part braking : BrakingUnit {
            variant part regenBraking : RegenBraking;
            variant part hydraulicBraking : HydraulicBraking;
        }
        variation attribute driveMode : String {
            variant attribute eco : String = "Eco";
            variant attribute sport : String = "Sport";
        }

        assert constraint evStorage { powertrain == powertrain.electricDrive implies energyStorage == energyStorage.batteryPack }
    }

    part evSedan : VehicleProductLine {
        part :>> powertrain : ElectricDrive;
        part :>> energyStorage : BatteryPack;
        part :>> braking : RegenBraking;
        attribute :>> driveMode = "Eco";
    }
}
"#;
    files.insert("product_line.sysml".to_string(), src.to_string());

    let parsed = SysmlEngine::parse_workspace(&files);
    let err_or_warn: Vec<_> = parsed
        .graph
        .diagnostics
        .iter()
        .filter(|d| !matches!(d.severity, syssur_model::DiagnosticSeverity::Info))
        .collect();
    assert!(
        err_or_warn.is_empty(),
        "MBPLE workspace must parse without errors/warnings: {err_or_warn:?}"
    );
    assert!(workspace_has_variability(&parsed.graph));

    let model = extract_variability_model(&parsed.graph);
    assert!(
        model
            .points
            .iter()
            .any(|p| p.name == "powertrain" && p.variants.len() == 3),
        "points: {:?}",
        model.points
    );
    assert!(
        model
            .points
            .iter()
            .any(|p| p.name == "energyStorage" && p.variants.len() == 3),
        "points: {:?}",
        model.points
    );
    assert!(
        model
            .points
            .iter()
            .any(|p| p.name == "driveMode" && p.discipline == VariationDiscipline::Parameters),
        "expected driveMode parameter variation: {:?}",
        model.points
    );
    assert!(
        model.constraints.len() >= 5,
        "expected @Excludes, @Requires, and assert constraint: {:?}",
        model.constraints
    );
    assert_eq!(model.configurations.len(), 1);
    assert_eq!(
        model.configurations[0]
            .selections
            .get("powertrain")
            .map(String::as_str),
        Some("electricDrive")
    );

    // Selecting electricDrive must block fuelTank & hybridPack & hydraulicBraking in real time.
    let mut partial = BTreeMap::new();
    partial.insert("powertrain".to_string(), "electricDrive".to_string());
    let eval_partial = evaluate_configuration(&model, &partial);
    assert!(eval_partial.is_consistent);
    assert!(!eval_partial.is_complete);
    assert!(
        eval_partial
            .blocked_choices
            .iter()
            .any(|b| b.point_name == "energyStorage" && b.variant_name == "fuelTank"),
        "fuelTank must be blocked when electricDrive is active: {:?}",
        eval_partial.blocked_choices
    );
    assert!(
        eval_partial
            .blocked_choices
            .iter()
            .any(|b| b.point_name == "braking" && b.variant_name == "hydraulicBraking"),
        "hydraulicBraking must be blocked when electricDrive requires regenBraking: {:?}",
        eval_partial.blocked_choices
    );

    // Auto-complete partial selection with hybridDrive.
    let mut partial_hybrid = BTreeMap::new();
    partial_hybrid.insert("powertrain".to_string(), "hybridDrive".to_string());
    let completed = autocomplete_configuration(&model, &partial_hybrid)
        .expect("hybridDrive partial config must auto-complete");
    assert_eq!(
        completed.get("energyStorage").map(String::as_str),
        Some("hybridPack")
    );

    // Verify valid configuration with Z3 / interval bridge -> SAT
    let sat_rep = verify_configuration_with_z3(&model, &completed);
    assert!(
        sat_rep.sat_status.starts_with("SAT"),
        "expected SAT status, got: {sat_rep:?}"
    );

    // Verify conflicting configuration -> UNSAT
    let mut conflict = BTreeMap::new();
    conflict.insert("powertrain".to_string(), "electricDrive".to_string());
    conflict.insert("energyStorage".to_string(), "fuelTank".to_string());
    let unsat_rep = verify_configuration_with_z3(&model, &conflict);
    assert_eq!(unsat_rep.sat_status, "UNSAT");
    assert!(!unsat_rep.unsat_reasons.is_empty());

    // Materialize into SysML v2 and re-parse with 0 errors/warnings
    let mat_block =
        materialize_configuration_sysml(&model, "customEv", "VehicleProductLine", &completed);
    let last_brace = src.rfind('}').unwrap();
    let updated_src = format!("{}\n{}\n}}", &src[..last_brace], mat_block);
    files.insert("product_line.sysml".to_string(), updated_src);
    let reparsed = SysmlEngine::parse_workspace(&files);
    let re_errs: Vec<_> = reparsed
        .graph
        .diagnostics
        .iter()
        .filter(|d| !matches!(d.severity, syssur_model::DiagnosticSeverity::Info))
        .collect();
    assert!(
        re_errs.is_empty(),
        "materialized SysML v2 must parse cleanly: {re_errs:?}\nBlock:\n{mat_block}"
    );

    let csv = format_variability_csv(&model, &eval_partial, &partial);
    assert!(csv.contains("powertrain,electricDrive,true,Selected"));
    assert!(csv.contains("energyStorage,fuelTank,false,Blocked"));
    let md = format_variability_markdown(&model, &eval_partial, &partial);
    assert!(md.contains("MBPLE Configuration Matrix"));
    assert!(md.contains("evSedan"));
}

#[test]
fn suspect_links_baseline_transitive_propagation_ack_reflag_and_lint() {
    use crate::suspect::{
        analyze_suspect_links, compute_element_snapshot, format_suspect_csv,
        format_suspect_markdown, plan_acknowledge_edits, plan_baseline_edits, plan_reflag_edits,
        run_suspect_lint, SuspectLinkKind, SuspectStatus,
    };
    use syssur_model::SuspectImpact;

    let initial_src = r#"
package TraceChain {
    private import ScalarValues::*;
    private import RequirementDerivation::*;
    private import ModelingMetadata::*;

    part def BrakeUnit;
    part def AbstractController {
        doc /* Generic braking control interface */
    }
    part brakeCtrl : BrakeUnit {
        satisfy reqSub;
    }

    #refinement dependency brakeRefined to AbstractController;
    part brakeRefined : AbstractController {
        doc /* Refined 200Hz ABS controller */
    }

    requirement <'REQ-01'> reqSystem {
        doc /* Stop distance must stay under 35m. */
        attribute maxTimeS : Real = 1.0;
    }

    requirement <'REQ-01.1'> reqSub {
        doc /* Brake actuator response requirement. */
        attribute maxLatencyMs : Real = 50.0;
    }

    #derivation connection {
        end #original ::> reqSystem;
        end #derive ::> reqSub;
    }

    verification def BrakeTest {
        objective {
            verify reqSub;
        }
    }
}
"#;

    let mut files = BTreeMap::new();
    files.insert("chain.sysml".to_string(), initial_src.to_string());

    let parsed = SysmlEngine::parse_workspace(&files);
    let err_or_warn: Vec<_> = parsed
        .graph
        .diagnostics
        .iter()
        .filter(|d| !matches!(d.severity, syssur_model::DiagnosticSeverity::Info))
        .collect();
    assert!(
        err_or_warn.is_empty(),
        "initial workspace errs: {err_or_warn:?}"
    );

    // 1. Formatting invariance check
    let reformatted_src =
        initial_src.replace("    attribute maxTimeS", "        attribute maxTimeS");
    let mut fmt_files = BTreeMap::new();
    fmt_files.insert("chain.sysml".to_string(), reformatted_src);
    let fmt_parsed = SysmlEngine::parse_workspace(&fmt_files);
    let req_sys_id = syssur_model::ElementId::new("TraceChain::reqSystem");
    assert_eq!(
        compute_element_snapshot(&parsed.graph, &req_sys_id).fingerprint,
        compute_element_snapshot(&fmt_parsed.graph, &req_sys_id).fingerprint
    );

    // 2. Unbaselined workspace -> Unbaselined statuses and 0 suspect lint warnings
    let rep_unbaselined = analyze_suspect_links(&parsed.graph);
    assert_eq!(
        rep_unbaselined.links.len(),
        4,
        "expected Derive, Refine, Satisfy, Verify: {:?}",
        rep_unbaselined.links
    );
    assert_eq!(rep_unbaselined.unbaselined_count, 4);
    assert!(run_suspect_lint(&parsed.graph).is_empty());

    // 3. Initialize baseline -> clean SysML v2 edits, 0 errors/warnings, all Clean
    let baseline_edits =
        plan_baseline_edits(&files, &parsed.graph, "alice", "2026-12-13T10:00:00Z");
    assert!(!baseline_edits.is_empty());
    for (f, content) in baseline_edits {
        files.insert(f, content);
    }
    let baselined = SysmlEngine::parse_workspace(&files);
    let base_errs: Vec<_> = baselined
        .graph
        .diagnostics
        .iter()
        .filter(|d| !matches!(d.severity, syssur_model::DiagnosticSeverity::Info))
        .collect();
    assert!(
        base_errs.is_empty(),
        "baselined SysML v2 must have 0 errors/warnings: {base_errs:?}\n{}",
        files["chain.sysml"]
    );
    let rep_clean = analyze_suspect_links(&baselined.graph);
    assert_eq!(
        rep_clean.clean_count, 4,
        "expected 4 clean links: {rep_clean:?}"
    );
    assert_eq!(rep_clean.total_suspect_count(), 0);

    // 4. Modify upstream reqSystem -> DirectSuspect on Derive, TransitiveSuspect on Satisfy & Verify
    let modified_src = files["chain.sysml"].replace(
        "/* Stop distance must stay under 35m. */",
        "/* Stop distance must stay under 28m. */",
    );
    files.insert("chain.sysml".to_string(), modified_src);
    let drifted = SysmlEngine::parse_workspace(&files);
    let rep_drift = analyze_suspect_links(&drifted.graph);
    assert_eq!(
        rep_drift.direct_suspect_count, 1,
        "drift rep: {rep_drift:?}"
    );
    assert_eq!(
        rep_drift.transitive_suspect_count, 2,
        "expected Satisfy & Verify transitive: {rep_drift:?}"
    );

    let derive_link = rep_drift
        .links
        .iter()
        .find(|l| l.kind == SuspectLinkKind::Derive)
        .unwrap()
        .clone();
    assert_eq!(derive_link.status, SuspectStatus::DirectSuspect);
    assert!(derive_link.diffs.iter().any(|d| d.field == "doc"));

    let satisfy_link = rep_drift
        .links
        .iter()
        .find(|l| l.kind == SuspectLinkKind::Satisfy)
        .unwrap()
        .clone();
    assert_eq!(satisfy_link.status, SuspectStatus::TransitiveSuspect);
    assert_eq!(satisfy_link.hops, 2);
    assert_eq!(
        drifted
            .graph
            .suspect_elements
            .get(&syssur_model::ElementId::new("TraceChain::reqSub"))
            .copied(),
        Some(SuspectImpact::Direct)
    );
    assert_eq!(
        drifted
            .graph
            .suspect_elements
            .get(&syssur_model::ElementId::new("TraceChain::brakeCtrl"))
            .copied(),
        Some(SuspectImpact::Transitive)
    );

    let lint_diags = run_suspect_lint(&drifted.graph);
    assert_eq!(lint_diags.len(), 3);
    assert!(lint_diags
        .iter()
        .all(|d| d.rule.as_deref() == Some("suspect-link")));

    let csv = format_suspect_csv(&rep_drift);
    assert!(csv.contains("Direct Suspect") && csv.contains("Transitive Suspect"));
    let md = format_suspect_markdown(&rep_drift);
    assert!(md.contains("Suspect Links Report"));

    // 5. Acknowledge direct + transitive suspect links -> re-parses cleanly & returns to Clean
    let suspect_ids: Vec<String> = rep_drift
        .links
        .iter()
        .filter(|l| l.status.is_suspect())
        .map(|l| l.id.clone())
        .collect();
    let ack_edits = plan_acknowledge_edits(
        &files,
        &drifted.graph,
        &suspect_ids,
        "bob",
        "2026-12-13T11:00:00Z",
        "Verified 28m margin is satisfied",
    );
    for (f, content) in ack_edits {
        files.insert(f, content);
    }
    let acked = SysmlEngine::parse_workspace(&files);
    let ack_errs: Vec<_> = acked
        .graph
        .diagnostics
        .iter()
        .filter(|d| !matches!(d.severity, syssur_model::DiagnosticSeverity::Info))
        .collect();
    assert!(
        ack_errs.is_empty(),
        "acknowledged SysML v2 must have 0 errors/warnings: {ack_errs:?}\n{}",
        files["chain.sysml"]
    );
    let rep_acked = analyze_suspect_links(&acked.graph);
    assert_eq!(
        rep_acked.total_suspect_count(),
        0,
        "after ack: {rep_acked:?}"
    );
    assert!(acked.graph.suspect_elements.is_empty());

    // 6. Re-flag direct link restores DirectSuspect + downstream TransitiveSuspect
    let reflag_edits =
        plan_reflag_edits(&files, &acked.graph, std::slice::from_ref(&derive_link.id));
    for (f, content) in reflag_edits {
        files.insert(f, content);
    }
    let reflagged = SysmlEngine::parse_workspace(&files);
    let rep_reflagged = analyze_suspect_links(&reflagged.graph);
    assert_eq!(rep_reflagged.direct_suspect_count, 1);
}

#[test]
fn req_engineering_numbering_uniqueness_glossary_and_formalization() {
    use crate::req_engineering::{
        analyze_requirements, format_req_analysis_csv, format_req_analysis_markdown,
        next_requirement_id, plan_add_glossary_term, plan_assign_missing_ids,
        plan_fix_duplicate_ids, plan_insert_formalized_constraint, GlossaryEntry, GlossarySource,
        IdUniquenessStatus, QualityFindingKind,
    };

    let src = r#"
package ReqEngDemo {
    private import ScalarValues::*;
    private import RequirementsEngineering::*;

    @IdScheme {
        prefix = "SYS";
        padWidth = 3;
        separator = "-";
        hierarchical = true;
    }

    @GlossaryTerm {
        termName = "puissance moteur";
        aliases = "motor power, continuous power";
        termDefinition = "Continuous mechanical power output at shaft";
        bindsTo = "pt.maxPowerKW";
        unitSymbol = "kW";
        category = "Powertrain";
    }

    part def Powertrain {
        attribute maxPowerKW : Real;
        attribute operatingTempC : Real;
    }

    requirement def <'SYS-001'> MotorPowerReq {
        doc /* Le groupe motopropulseur doit fournir une puissance moteur d'au moins 12 kW. */
        subject pt : Powertrain;
        requirement childLatencyReq {
            doc /* The controller shall respond within 50 ms. */
        }
    }

    requirement def <'SYS-001'> DuplicateIdReq {
        doc /* The system should be fast and sufficient for normal operation. */
    }

    requirement def ThermalRangeReq {
        doc /* The powertrain shall maintain operating temp between 20 and 60 °C. */
        subject pt : Powertrain;
    }
}
"#;
    let mut files = BTreeMap::new();
    files.insert("reqs.sysml".to_string(), src.to_string());

    let parsed = SysmlEngine::parse_workspace(&files);
    // Active uniqueness control must raise `req-duplicate-id` Error with Quick-Fix!
    let dup_diag = parsed
        .graph
        .diagnostics
        .iter()
        .find(|d| d.rule.as_deref() == Some("req-duplicate-id"))
        .expect("duplicate short_id must trigger req-duplicate-id error");
    assert_eq!(dup_diag.severity, syssur_model::DiagnosticSeverity::Error);
    assert!(
        !dup_diag.fixes.is_empty(),
        "req-duplicate-id must provide a Quick-Fix"
    );

    let rep = analyze_requirements(&parsed.graph);
    assert_eq!(rep.duplicate_id_count, 1);
    assert_eq!(rep.missing_id_count, 2);

    // Next ID for child of SYS-001 must be hierarchical SYS-001.1
    let pkg_id = syssur_model::ElementId::new("ReqEngDemo");
    let parent_id = syssur_model::ElementId::new("ReqEngDemo::MotorPowerReq");
    assert_eq!(
        next_requirement_id(&parsed.graph, Some(&pkg_id), Some(&parent_id)),
        "SYS-001.1"
    );

    // Check French glossary match + quantitative formalization (`pt.maxPowerKW >= 12.0`)
    let power_item = rep
        .items
        .iter()
        .find(|i| i.name == "MotorPowerReq")
        .expect("MotorPowerReq item");
    assert!(
        power_item
            .matched_glossary_terms
            .iter()
            .any(|t| t == "puissance moteur"),
        "expected glossary match: {:?}",
        power_item.matched_glossary_terms
    );
    let power_sug = power_item
        .suggestions
        .first()
        .expect("expected >= 12.0 kW suggestion")
        .clone();
    assert_eq!(power_sug.lhs, "pt.maxPowerKW");
    assert_eq!(power_sug.operator, ">=");
    assert!(power_sug
        .sysml_snippet
        .contains("require constraint { pt.maxPowerKW >= 12.0 }"));

    // Check INCOSE ambiguity findings on DuplicateIdReq
    let amb_item = rep
        .items
        .iter()
        .find(|i| i.name == "DuplicateIdReq")
        .expect("DuplicateIdReq item");
    assert!(amb_item.quality_score < 80);
    assert!(amb_item
        .findings
        .iter()
        .any(|f| f.kind == QualityFindingKind::AmbiguousTerm));

    // Check range formalization on ThermalRangeReq
    let therm_item = rep
        .items
        .iter()
        .find(|i| i.name == "ThermalRangeReq")
        .expect("ThermalRangeReq item");
    let therm_sug = therm_item
        .suggestions
        .first()
        .expect("expected 20..60 range suggestion")
        .clone();
    assert!(
        therm_sug.sysml_snippet.contains(">= 20.0") && therm_sug.sysml_snippet.contains("<= 60.0"),
        "range snippet: {}",
        therm_sug.sysml_snippet
    );

    // Apply: assign missing IDs, fix duplicate IDs, insert formalized constraint, add glossary term
    for (f, c) in plan_assign_missing_ids(&files, &parsed.graph) {
        files.insert(f, c);
    }
    let after_missing = SysmlEngine::parse_workspace(&files);
    for (f, c) in plan_fix_duplicate_ids(&files, &after_missing.graph) {
        files.insert(f, c);
    }
    let after_dups = SysmlEngine::parse_workspace(&files);
    let rep_unique = analyze_requirements(&after_dups.graph);
    assert_eq!(
        rep_unique.duplicate_id_count, 0,
        "duplicates fixed: {rep_unique:?}"
    );
    assert_eq!(
        rep_unique.missing_id_count, 0,
        "missing IDs assigned: {rep_unique:?}"
    );
    assert!(rep_unique
        .items
        .iter()
        .all(|i| i.id_status == IdUniquenessStatus::Unique));
    // First SYS-001 preserved, child assigned SYS-001.1
    assert_eq!(
        rep_unique
            .items
            .iter()
            .find(|i| i.name == "MotorPowerReq")
            .and_then(|i| i.short_id.as_deref()),
        Some("SYS-001")
    );
    assert_eq!(
        rep_unique
            .items
            .iter()
            .find(|i| i.name == "childLatencyReq")
            .and_then(|i| i.short_id.as_deref()),
        Some("SYS-001.1")
    );

    // Insert formalized constraint on MotorPowerReq and add new @GlossaryTerm
    for (f, c) in
        plan_insert_formalized_constraint(&files, &after_dups.graph, &parent_id, &power_sug)
    {
        files.insert(f, c);
    }
    let after_formal = SysmlEngine::parse_workspace(&files);
    let new_term = GlossaryEntry {
        term: "stopping distance".to_string(),
        aliases: vec!["distance d'arrêt".to_string()],
        definition: "Total vehicle deceleration distance to standstill".to_string(),
        binds_to: "stopDistanceM".to_string(),
        unit: "m".to_string(),
        category: "Braking".to_string(),
        source: GlossarySource::Metadata,
        element_id: None,
    };
    for (f, c) in plan_add_glossary_term(&files, &after_formal.graph, &pkg_id, &new_term) {
        files.insert(f, c);
    }
    let final_parsed = SysmlEngine::parse_workspace(&files);
    let final_errs: Vec<_> = final_parsed
        .graph
        .diagnostics
        .iter()
        .filter(|d| !matches!(d.severity, syssur_model::DiagnosticSeverity::Info))
        .collect();
    assert!(
        final_errs.is_empty(),
        "final req_engineering workspace must have 0 errors/warnings: {final_errs:?}\n{}",
        files["reqs.sysml"]
    );
    let final_rep = analyze_requirements(&final_parsed.graph);
    assert!(final_rep
        .glossary
        .iter()
        .any(|g| g.term == "stopping distance"));
    assert!(format_req_analysis_csv(&final_rep).contains("SYS-001"));
    assert!(format_req_analysis_markdown(&final_rep).contains("Requirements Engineering"));
}

#[test]
fn visibility_projection_blackbox_mixed_deny_and_verifier_diff() {
    use crate::visibility::{
        is_verification_only_diff, policy_filtered_graph, project_file_for_policy, FileProjection,
    };
    use syssur_model::policy::{LocalPolicy, PackageVisibility, Role};

    let mut files = BTreeMap::new();
    let oem_src = r#"package OemCore {
    port def CanPort;
    part def BmsController {
        in port canIn : CanPort;
        part internalFilter;
        attribute secretGain = 42;
    }
}
package TopSecret {
    part def ClassifiedAlgo;
}
"#;
    files.insert("mixed.sysml".to_string(), oem_src.to_string());
    let parsed = SysmlEngine::parse_workspace(&files);

    // Policy: OemCore=BlackBox, TopSecret=Deny -> mixed file projects ONLY OemCore public interface
    let policy = LocalPolicy::new(Role::Editor, PackageVisibility::WhiteBox)
        .with_package_rule("OemCore", PackageVisibility::BlackBox)
        .with_package_rule("TopSecret", PackageVisibility::Deny);

    match project_file_for_policy(&parsed.graph, "mixed.sysml", &policy) {
        FileProjection::BlackBox(summary) => {
            assert!(summary.contains("part def BmsController"));
            assert!(summary.contains("in port canIn : CanPort"));
            assert!(!summary.contains("internalFilter"));
            assert!(!summary.contains("secretGain"));
            assert!(!summary.contains("TopSecret"));
            assert!(!summary.contains("ClassifiedAlgo"));
        }
        other => panic!("expected BlackBox projection, got {other:?}"),
    }

    let filtered = policy_filtered_graph(&files, &BTreeMap::new(), &parsed.graph, &policy);
    assert!(filtered
        .part_defs
        .values()
        .any(|p| p.name == "BmsController"));
    assert!(!filtered
        .part_defs
        .values()
        .any(|p| p.name == "ClassifiedAlgo"));

    // Verifier-only diff check: adding a requirement is allowed; changing a part def is rejected.
    let base = "package P {\n    part def Controller;\n}\n";
    let verif_ok = "package P {\n    part def Controller;\n    requirement def SafeReq;\n}\n";
    let arch_bad = "package P {\n    part def Controller;\n    part def RogueModule;\n}\n";
    assert!(is_verification_only_diff("p.sysml", base, verif_ok));
    assert!(!is_verification_only_diff("p.sysml", base, arch_bad));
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
}
