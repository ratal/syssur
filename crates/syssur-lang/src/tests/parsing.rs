use super::*;

#[test]
fn exposes_metamodel_faithful_canonical_model_and_diagnostic_identity() {
    let files = BTreeMap::from([(
        "canonical.sysml".to_string(),
        "package P { part def A; part p : A; }".to_string(),
    )]);
    let parsed = SysmlEngine::parse_workspace(&files);

    let part = parsed
        .canonical
        .elements
        .values()
        .find(|element| element.qualified_name.as_deref() == Some("P::p"));
    assert!(
        part.is_some(),
        "canonical model omitted the user part usage"
    );
    assert_eq!(part.unwrap().metaclass, "PartUsage");
    assert!(
        parsed
            .canonical
            .elements
            .values()
            .any(|element| element.metaclass == "FeatureTyping"),
        "canonical model omitted a relationship DefinitionGraph cannot represent"
    );
    assert_eq!(
        parsed.graph.connections.len(),
        0,
        "the compatibility graph must derive only diagram relationships"
    );
    let violations = parsed.canonical.validate();
    assert!(
        violations.is_empty(),
        "canonical parse has invariant violations: {:?}",
        &violations[..violations.len().min(10)]
    );

    let invalid = BTreeMap::from([(
        "invalid.sysml".to_string(),
        "package Invalid { port def P { part x; } }".to_string(),
    )]);
    let invalid = SysmlEngine::parse_workspace(&invalid);
    let normative = invalid
        .graph
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.rule.is_some())
        .expect("normative diagnostic must retain its rule identity");
    let canonical = invalid
        .canonical
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.rule_id == normative.rule)
        .expect("canonical diagnostic projection must retain rule identity");
    assert!(canonical.source_span.is_some());
}

#[test]
fn parses_rover_system_example_cleanly() {
    let mut files = BTreeMap::new();
    files.insert(
        "power.sysml".into(),
        include_str!("../../../../examples/rover-system/power.sysml").into(),
    );
    files.insert(
        "chassis.sysml".into(),
        include_str!("../../../../examples/rover-system/chassis.sysml").into(),
    );
    files.insert(
        "vehicle.sysml".into(),
        include_str!("../../../../examples/rover-system/vehicle.sysml").into(),
    );
    files.insert(
        "views.sysml".into(),
        include_str!("../../../../examples/rover-system/views.sysml").into(),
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
fn syntax_validation_promotes_import_view_and_state_membership_errors() {
    let invalid = BTreeMap::from([(
        "invalid-memberships.sysml".to_string(),
        r#"package InvalidMemberships {
    import ScalarValues::*;
    view def BadView {
        expose InvalidMemberships::*;
    }
    state def BadState {
        state Idle;
        first Idle;
    }
}"#
        .to_string(),
    )]);
    let diagnostics = SysmlEngine::parse_workspace(&invalid).graph.diagnostics;
    assert!(
        diagnostics.iter().any(|diagnostic| diagnostic
            .message
            .contains("an import must declare an explicit visibility")),
        "implicit import visibility was not diagnosed: {diagnostics:?}"
    );
    assert!(
        diagnostics.iter().any(|diagnostic| {
            diagnostic.rule.as_deref() == Some("validateExposeOwningNamespace")
                && diagnostic.message.contains("view definition body")
        }),
        "expose in a view definition was not diagnosed by its normative rule: {diagnostics:?}"
    );
    assert!(
        diagnostics.iter().any(|diagnostic| diagnostic
            .message
            .contains("initial-node member (`first`) is not allowed in a state body")),
        "initial node in a state body was not diagnosed: {diagnostics:?}"
    );

    let valid = BTreeMap::from([(
        "valid-memberships.sysml".to_string(),
        r#"package ValidMemberships {
    private import ScalarValues::*;
    state def GoodState {
        entry; then Idle;
        state Idle;
    }
    action def GoodAction {
        action work;
        first start then work;
    }
    view GoodView {
        expose ValidMemberships::*;
    }
}"#
        .to_string(),
    )]);
    let diagnostics = SysmlEngine::parse_workspace(&valid).graph.diagnostics;
    assert!(
        diagnostics
            .iter()
            .all(|diagnostic| diagnostic.severity != DiagnosticSeverity::Error),
        "legal Part 2a membership forms produced errors: {diagnostics:?}"
    );
}

#[test]
fn parses_doorbell_system_example_cleanly() {
    let mut files = BTreeMap::new();
    files.insert(
        "structure.sysml".into(),
        include_str!("../../../../examples/doorbell-system/structure.sysml").into(),
    );
    files.insert(
        "behavior.sysml".into(),
        include_str!("../../../../examples/doorbell-system/behavior.sysml").into(),
    );
    files.insert(
        "requirements.sysml".into(),
        include_str!("../../../../examples/doorbell-system/requirements.sysml").into(),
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
private import ScalarValues::*;
private import StandardViewDefinitions::*;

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
    entry; then Off;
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

pub(super) fn load_optional_upstream_examples(
    entries: &[(&str, &str)],
) -> Option<BTreeMap<String, String>> {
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
fn parse_workspace_live_preview_repairs_incomplete_block_and_keeps_raw_diagnostics() {
    let mut files = BTreeMap::new();
    files.insert(
        "live.sysml".to_string(),
        "package Live {\n    part def Existing;\n    part def NewSensor {\n".to_string(),
    );

    let res = SysmlEngine::parse_workspace_live_preview(
        &files,
        &BTreeMap::new(),
        &lint::LintOptions::default(),
    );
    assert!(matches!(
        res.preview_mode,
        LivePreviewMode::ShadowRepaired { ref repaired_files }
            if repaired_files == &vec!["live.sysml".to_string()]
    ));
    assert!(res
        .parsed
        .graph
        .part_defs
        .contains_key(&ElementId::new("Live::Existing")));
    assert!(res
        .parsed
        .graph
        .part_defs
        .contains_key(&ElementId::new("Live::NewSensor")));
    assert!(
        res.parsed
            .graph
            .diagnostics
            .iter()
            .any(|d| d.severity == DiagnosticSeverity::Error && d.span.file == "live.sysml"),
        "raw syntax error diagnostics must be preserved verbatim"
    );
}
