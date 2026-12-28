use super::sizing::{fit_part_block_size, PartBlockSizing};
use super::{build_layout_input_for_view, ViewScope};
use std::collections::BTreeMap;
use syssur_lang::SysmlEngine;
use syssur_layout::{LayoutDirection, NodeShape};
use syssur_model::{ElementId, FeatureOrigin, InstancePath, RelationshipKind, ViewKind};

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

fn optional_ptc_25_04_31_fixture() -> Option<String> {
    std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/ptc-25-04-31.sysml"),
    )
    .ok()
}

#[test]
fn block_auto_size_fit_grows_with_title_and_attributes() {
    let (w_short, h_short) = fit_part_block_size(&PartBlockSizing {
        stereotype: "«part def»",
        label: "Wheel",
        type_name: None,
        specializes: None,
        multiplicity: None,
        origin: &FeatureOrigin::Owned,
        attributes: &[],
        port_count: 0,
    });
    let (w_long, _) = fit_part_block_size(&PartBlockSizing {
        stereotype: "«part»",
        label: "powerSubsystemController",
        type_name: Some("RedundantPowerController"),
        specializes: None,
        multiplicity: Some(2),
        origin: &FeatureOrigin::Owned,
        attributes: &[],
        port_count: 0,
    });
    let attrs = vec![
        "mass : Real = 12.5".to_string(),
        "voltage : Real = 24.0".to_string(),
        "temperatureLimitCelsius : Real = 85.0".to_string(),
        "efficiency : Real = 0.94".to_string(),
    ];
    let (w_attrs, h_attrs) = fit_part_block_size(&PartBlockSizing {
        stereotype: "«part def»",
        label: "Motor",
        type_name: None,
        specializes: None,
        multiplicity: None,
        origin: &FeatureOrigin::Owned,
        attributes: &attrs,
        port_count: 0,
    });

    assert!(
        w_short < 160.0 && h_short < 60.0,
        "compact block: ({w_short}, {h_short})"
    );
    assert!(
        w_long > w_short + 150.0,
        "long title must expand width: short={w_short}, long={w_long}"
    );
    assert!(
            w_attrs > 280.0 && h_attrs > h_short + 40.0,
            "attributes must grow width and height: short=({w_short}, {h_short}), attrs=({w_attrs}, {h_attrs})"
        );
}

#[test]
fn part_def_vs_usage_meta_matches_sysml_v2_notation() {
    let mut files = BTreeMap::new();
    files.insert(
        "notation.sysml".to_string(),
        r#"package P {
    abstract part def VehicleBase;
    part def Rover :> VehicleBase {
        part wheel : Wheel[4];
        attribute mass : Real;
    }
    part def Wheel;
    view V : GeneralView {
        expose P::**;
    }
}
"#
        .to_string(),
    );
    let parsed = SysmlEngine::parse_workspace(&files).graph;
    let view_id = ElementId::new("P::V");
    let (_, meta) = build_layout_input_for_view(
        &parsed,
        &ViewScope::SysmlView(view_id),
        ViewKind::General,
        LayoutDirection::TopToBottom,
    );

    let rover_meta = meta.get("P::Rover").expect("Rover definition NodeMeta");
    assert!(rover_meta.is_def);
    assert_eq!(rover_meta.stereotype, "«part def»");
    assert_eq!(rover_meta.specializes.as_deref(), Some("VehicleBase"));

    let base_meta = meta
        .get("P::VehicleBase")
        .expect("VehicleBase abstract definition NodeMeta");
    assert!(base_meta.is_def);
    assert_eq!(base_meta.stereotype, "«abstract part def»");

    let (_, wheel_meta) = meta
        .iter()
        .find(|(k, _)| k.contains("wheel"))
        .expect("wheel usage NodeMeta");
    assert!(!wheel_meta.is_def);
    assert_eq!(wheel_meta.stereotype, "«part»");
    assert_eq!(wheel_meta.multiplicity, Some(4));
}
#[test]
fn interconnection_view_exposes_nested_subsystems_ports_and_connections() {
    let mut files = BTreeMap::new();
    files.insert(
        "types.sysml".into(),
        r#"package RoverTypes {
    item def ElectricalPower;
    item def DriveCommand;
    item def SensorFrame;
    item def InspectionImage;
    item def Telemetry;
    port def PowerPort { out item power : ElectricalPower; }
    port def CommandPort { out item command : DriveCommand; }
    port def SensorPort { out item scanData : SensorFrame; }
    port def ImagePort { out item image : InspectionImage; }
    port def TelemetryPort { out item report : Telemetry; }
}"#
        .into(),
    );
    files.insert(
        "components.sysml".into(),
        r#"package RoverComponents {
    private import ScalarValues::*;
    private import RoverTypes::*;
    part def Battery {
        attribute capacityWh : Real default = 480.0;
        out port supply : PowerPort;
    }
    part def Distribution {
        in port input : PowerPort;
        out port drive : PowerPort;
        out port compute : PowerPort;
        out port payload : PowerPort;
    }
    part def Drive {
        attribute maximumSpeedMps : Real default = 1.5;
        in port power : PowerPort;
        in port command : CommandPort;
    }
    part def Controller {
        attribute obstacleStopDistanceM : Real default = 0.8;
        in port power : PowerPort;
        in port perception : SensorPort;
        in port images : ImagePort;
        out port drive : CommandPort;
        out port status : TelemetryPort;
    }
    part def Lidar {
        attribute rangeM : Real default = 12.0;
        out port scan : SensorPort;
    }
    part def Camera {
        attribute resolutionMP : Real default = 12.0;
        in port power : PowerPort;
        out port image : ImagePort;
    }
    part def Radio {
        attribute rangeM : Real default = 300.0;
        in port telemetry : TelemetryPort;
    }
}"#
        .into(),
    );
    files.insert(
            "system.sysml".into(),
            r#"package RoverSystem {
    private import RoverComponents::*;
    part def InspectionRover {
        part energy {
            part battery : Battery;
            part distribution : Distribution;
            connection batterySupply connect battery.supply to distribution.input;
        }
        part mobility {
            part leftDrive : Drive;
            part rightDrive : Drive;
        }
        part autonomy {
            part controller : Controller;
            part lidar : Lidar;
            connection obstacleScan connect lidar.scan to controller.perception;
        }
        part inspection {
            part camera : Camera;
            part radio : Radio;
        }
        connection leftPower connect energy.distribution.drive to mobility.leftDrive.power;
        connection rightPower connect energy.distribution.drive to mobility.rightDrive.power;
        connection computePower connect energy.distribution.compute to autonomy.controller.power;
        connection cameraPower connect energy.distribution.payload to inspection.camera.power;
        connection leftCommand connect autonomy.controller.drive to mobility.leftDrive.command;
        connection rightCommand connect autonomy.controller.drive to mobility.rightDrive.command;
        connection inspectionImages connect inspection.camera.image to autonomy.controller.images;
        connection missionTelemetry connect autonomy.controller.status to inspection.radio.telemetry;
    }
    part rover : InspectionRover;
}"#
            .into(),
        );
    files.insert(
        "views.sysml".into(),
        r#"package RoverViews {
    private import StandardViewDefinitions::*;
    view architecture : InterconnectionView { expose RoverSystem::InspectionRover; }
}"#
        .into(),
    );

    let parsed = SysmlEngine::parse_workspace(&files);
    let (base_input, _) = build_layout_input_for_view(
        &parsed.graph,
        &ViewScope::SysmlView(ElementId::new("RoverViews::architecture")),
        ViewKind::Interconnection,
        LayoutDirection::LeftToRight,
    );
    let layout = syssur_layout::compute_deterministic_layout(&base_input);

    assert_eq!(
        layout.nodes.len(),
        13,
        "expected InspectionRover + 4 subsystems + 8 component parts, got {:?}",
        layout.nodes.keys().collect::<Vec<_>>()
    );
    assert_eq!(
        layout.edges.len(),
        10,
        "expected all 10 architecture connections (8 cross-subsystem + 2 internal)"
    );

    let parent_of: BTreeMap<String, InstancePath> = base_input
        .nodes
        .iter()
        .filter_map(|n| Some((n.path.canonical_key(), n.parent.clone()?)))
        .collect();
    let battery_key = layout
        .nodes
        .keys()
        .find(|k| k.ends_with("energy::battery"))
        .expect("battery node")
        .clone();
    let energy_parent = parent_of
        .get(&battery_key)
        .expect("battery must have energy container parent");
    assert!(energy_parent.canonical_key().ends_with("energy"));
    let root_parent = parent_of
        .get(&energy_parent.canonical_key())
        .expect("energy must have InspectionRover parent");
    assert!(root_parent.canonical_key().ends_with("InspectionRover"));

    let r_battery = layout.nodes[&battery_key].rect;
    let r_energy = layout.nodes[&energy_parent.canonical_key()].rect;
    let r_root = layout.nodes[&root_parent.canonical_key()].rect;
    assert!(
        r_battery.y >= r_energy.y + 38.0 && r_energy.y >= r_root.y + 38.0,
        "3-level containers must enclose children with header clearance"
    );
}

#[test]
fn state_transition_view_renders_initial_node_and_transition_labels() {
    let mut files = BTreeMap::new();
    files.insert(
        "behavior.sysml".into(),
        r#"package RoverBehavior {
    state def OperatingMode {
        entry; then docked;
        state docked;
        state patrolling;
        state inspecting;
        state returning;
        state charging;
        state safeStop;
        transition dispatch first docked then patrolling;
        transition targetFound first patrolling then inspecting;
        transition inspectionComplete first inspecting then patrolling;
        transition lowReserve first patrolling then returning;
        transition dockReached first returning then charging;
        transition chargeComplete first charging then docked;
        transition obstacleDetected first patrolling then safeStop;
        transition pathClear first safeStop then patrolling;
    }
}"#
        .into(),
    );
    files.insert(
        "views.sysml".into(),
        r#"package RoverViews {
    private import StandardViewDefinitions::*;
    view lifecycle : StateTransitionView { expose RoverBehavior::OperatingMode; }
}"#
        .into(),
    );

    let parsed = SysmlEngine::parse_workspace(&files);
    let (base_input, _) = build_layout_input_for_view(
        &parsed.graph,
        &ViewScope::SysmlView(ElementId::new("RoverViews::lifecycle")),
        ViewKind::StateTransition,
        LayoutDirection::TopToBottom,
    );
    let layout = syssur_layout::compute_deterministic_layout(&base_input);

    let start_spec = base_input
        .nodes
        .iter()
        .find(|n| n.shape == NodeShape::StartCircle)
        .expect("StartCircle initial pseudo-state");
    assert!(
        start_spec
            .parent
            .as_ref()
            .is_some_and(|p| p.canonical_key().ends_with("OperatingMode")),
        "StartCircle should be nested under OperatingMode container"
    );
    let r_start = layout.nodes[&start_spec.path.canonical_key()].rect;
    let r_mode = layout.nodes["RoverBehavior::OperatingMode"].rect;
    assert!(
            r_start.y >= r_mode.y + 38.0 && r_start.x >= r_mode.x + 16.0,
            "StartCircle must be enclosed inside OperatingMode container: start={r_start:?}, mode={r_mode:?}"
        );

    assert_eq!(
        layout
            .edges
            .iter()
            .filter(|edge| edge.kind == RelationshipKind::Transition)
            .count(),
        9,
        "expected 1 initial edge + 8 transitions, got {}",
        layout.edges.len()
    );
    assert_eq!(
        layout
            .edges
            .iter()
            .filter(|edge| edge.kind == RelationshipKind::Membership)
            .count(),
        6,
        "expected one containment membership per state"
    );
    assert!(
        layout
            .edges
            .iter()
            .any(|e| e.label.as_deref() == Some("dispatch")),
        "expected named transition label `dispatch` on routed edge"
    );
}

#[test]
fn requirements_view_synthesizes_related_satisfying_parts_and_edges() {
    let mut files = BTreeMap::new();
    files.insert(
        "components.sysml".into(),
        r#"package RoverComponents {
    private import ScalarValues::*;
    part def Battery {
        attribute reservePercent : Real default = 20.0;
    }
    part def Drive {
        attribute maximumSpeedMps : Real default = 1.5;
    }
    part def Controller {
        attribute obstacleStopDistanceM : Real default = 0.8;
    }
    part def Camera {
        attribute resolutionMP : Real default = 12.0;
    }
}"#
        .into(),
    );
    files.insert(
        "system.sysml".into(),
        r#"package RoverSystem {
    private import RoverComponents::*;
    part def InspectionRover {
        part energy { part battery : Battery; }
        part mobility { part leftDrive : Drive; }
        part autonomy { part controller : Controller; }
        part inspection { part camera : Camera; }
    }
    part rover : InspectionRover;
}"#
        .into(),
    );
    files.insert(
            "requirements.sysml".into(),
            r#"package RoverRequirements {
    private import RoverComponents::*;
    requirement def EnergyReserve { doc /* Keep at least 20 percent battery reserve for the return journey. */ }
    requirement def SafeSpeed { doc /* Limit the left drive nominal indoor speed to 1.5 m/s. */ }
    requirement def ObstacleClearance { doc /* Stop at least 0.8 m before a detected obstacle. */ }
    requirement def InspectionQuality { doc /* Capture inspection images at a resolution of at least 12 MP. */ }
    requirement <'RVR-RESERVE'> reserve : EnergyReserve {
        doc /* Keep at least 20 percent battery reserve for the return journey. */
    }
    requirement <'RVR-SPEED'> speed : SafeSpeed {
        doc /* Limit the left drive nominal indoor speed to 1.5 m/s. */
    }
    requirement <'RVR-CLEAR'> clearance : ObstacleClearance {
        doc /* Stop at least 0.8 m before a detected obstacle. */
    }
    requirement <'RVR-IMAGE'> imaging : InspectionQuality {
        doc /* Capture inspection images at a resolution of at least 12 MP. */
    }
    assert satisfy reserve by RoverSystem::rover.energy.battery;
    assert satisfy speed by RoverSystem::rover.mobility.leftDrive;
    assert satisfy clearance by RoverSystem::rover.autonomy.controller;
    assert satisfy imaging by RoverSystem::rover.inspection.camera;
}"#
            .into(),
        );
    files.insert(
        "views.sysml".into(),
        r#"package RoverViews {
    private import StandardViewDefinitions::*;
    view requirements : GeneralView {
        filter @SysML::RequirementDefinition or @SysML::RequirementUsage;
        expose RoverRequirements::reserve;
        expose RoverRequirements::speed;
        expose RoverRequirements::clearance;
        expose RoverRequirements::imaging;
    }
}"#
        .into(),
    );

    let parsed = SysmlEngine::parse_workspace(&files);
    let (base_input, meta) = build_layout_input_for_view(
        &parsed.graph,
        &ViewScope::SysmlView(ElementId::new("RoverViews::requirements")),
        ViewKind::General,
        LayoutDirection::TopToBottom,
    );
    let layout = syssur_layout::compute_deterministic_layout(&base_input);

    assert_eq!(
        layout.nodes.len(),
        8,
        "expected 4 exposed requirements + 4 related satisfying part blocks, got {:?}",
        layout.nodes.keys().collect::<Vec<_>>()
    );
    assert_eq!(layout.edges.len(), 4, "expected 4 satisfy edges");
    assert!(
        layout
            .edges
            .iter()
            .all(|e| e.kind == RelationshipKind::Satisfy
                && e.label.as_deref() == Some("«assert satisfy»")),
        "expected «assert satisfy» edges, got {:?}",
        layout.edges
    );

    let reserve_meta = meta
        .get("RoverRequirements::reserve")
        .expect("reserve metadata");
    assert_eq!(reserve_meta.type_name.as_deref(), Some("EnergyReserve"));
    let reserve_rect = layout.nodes["RoverRequirements::reserve"].rect;
    assert!(
        reserve_rect.h > 64.0,
        "wrapped requirement card must grow taller than 64px, got {}",
        reserve_rect.h
    );

    let (_, bat_meta) = meta
        .iter()
        .find(|(k, _)| k.contains("battery"))
        .expect("synthesized battery context block");
    assert_eq!(bat_meta.type_name.as_deref(), Some("Battery"));
}

#[test]
fn definitions_view_shows_all_exposed_part_defs_even_when_instantiated_elsewhere() {
    let mut files = BTreeMap::new();
    files.insert(
        "components.sysml".into(),
        r#"package RoverComponents {
    private import ScalarValues::*;
    part def Battery { attribute capacityWh : Real default = 480.0; }
    part def Distribution;
    part def Actuator;
    part def Sensor;
    part def Drive :> Actuator { attribute maximumSpeedMps : Real default = 1.5; }
    part def Controller { attribute obstacleStopDistanceM : Real default = 0.8; }
    part def Lidar :> Sensor { attribute rangeM : Real default = 12.0; }
    part def Camera :> Sensor { attribute resolutionMP : Real default = 12.0; }
    part def Radio { attribute rangeM : Real default = 300.0; }
}"#
        .into(),
    );
    files.insert(
        "system.sysml".into(),
        r#"package RoverSystem {
    private import RoverComponents::*;
    part def InspectionRover {
        part energy {
            part battery : Battery;
            part distribution : Distribution;
        }
        part mobility {
            part leftDrive : Drive;
            part rightDrive : Drive;
        }
        part autonomy {
            part controller : Controller;
            part lidar : Lidar;
        }
        part inspection {
            part camera : Camera;
            part radio : Radio;
        }
    }
}"#
        .into(),
    );
    files.insert(
        "views.sysml".into(),
        r#"package RoverViews {
    private import StandardViewDefinitions::*;
    view definitions : GeneralView {
        filter @SysML::PartDefinition or @SysML::PartUsage;
        expose RoverComponents::**;
    }
}"#
        .into(),
    );

    let parsed = SysmlEngine::parse_workspace(&files);
    let (base_input, _) = build_layout_input_for_view(
        &parsed.graph,
        &ViewScope::SysmlView(ElementId::new("RoverViews::definitions")),
        ViewKind::General,
        LayoutDirection::TopToBottom,
    );
    let layout = syssur_layout::compute_deterministic_layout(&base_input);

    assert_eq!(
        layout.nodes.len(),
        9,
        "expected all 9 RoverComponents part defs, got {:?}",
        layout.nodes.keys().collect::<Vec<_>>()
    );
    let spec_edges = layout
        .edges
        .iter()
        .filter(|e| e.kind == RelationshipKind::Specialization)
        .count();
    assert_eq!(
        spec_edges, 3,
        "expected 3 specialization edges (Drive->Actuator, Lidar->Sensor, Camera->Sensor)"
    );
}

#[test]
fn air_compressor_overview_view_inherits_interconnection_kind_and_renders_parts_and_connections() {
    let mut files = BTreeMap::new();
    files.insert(
        "types.sysml".into(),
        r#"package CompressorTypes {
    item def Power;
    item def Air;
    port def PowerOutlet { out item power : Power; }
    port def AirOutlet { out item air : Air; }
}"#
        .into(),
    );
    files.insert(
        "components.sysml".into(),
        r#"package CompressorComponents {
    private import ScalarValues::*;
    private import CompressorTypes::*;
    part def PowerSupply {
        attribute ratedPower : Real default = 2200.0;
        out port supply : PowerOutlet;
    }
    part def CompressorInterface {
        in port power : ~PowerOutlet;
        out port air : AirOutlet;
    }
    part def AirTool {
        in port inlet : ~AirOutlet;
    }
    part def ServiceConsole;
}"#
        .into(),
    );
    files.insert(
        "system.sysml".into(),
        r#"package CompressorSystem {
    private import CompressorComponents::*;
    part def WorkshopContext {
        part mains : PowerSupply;
        part compressor : CompressorInterface;
        part tool : AirTool;
        part serviceConsole : ServiceConsole;
        connection electricalSupply connect mains.supply to compressor.power;
        connection usableAir connect compressor.air to tool.inlet;
    }
}"#
        .into(),
    );
    files.insert(
        "views.sysml".into(),
        r#"package CompressorViews {
    private import StandardViewDefinitions::*;
    view def Structure :> InterconnectionView;
    view overview : Structure { expose CompressorSystem::WorkshopContext; }
}"#
        .into(),
    );

    let parsed = SysmlEngine::parse_workspace(&files);
    let overview = &parsed.graph.views[&ElementId::new("CompressorViews::overview")];
    assert_eq!(
            overview.kind,
            ViewKind::Interconnection,
            "view overview : Structure must inherit Interconnection from `view def Structure :> InterconnectionView`"
        );

    let (base_input, _) = build_layout_input_for_view(
        &parsed.graph,
        &ViewScope::SysmlView(overview.id.clone()),
        overview.kind,
        LayoutDirection::LeftToRight,
    );
    let layout = syssur_layout::compute_deterministic_layout(&base_input);

    assert_eq!(
        layout.nodes.len(),
        5,
        "expected WorkshopContext + 4 nested parts, got {:?}",
        layout.nodes.keys().collect::<Vec<_>>()
    );
    assert_eq!(
        layout.edges.len(),
        2,
        "expected electricalSupply and usableAir connections"
    );
}

#[test]
fn action_flow_view_renders_action_types_pins_and_item_flows() {
    let mut files = BTreeMap::new();
    files.insert(
        "behavior.sysml".into(),
        r#"package CompressorBehavior {
    item def PressureReading;
    item def TemperatureReading;
    item def ControlCommand;
    action def SensePressure {
        out item reading : PressureReading;
    }
    action def SenseTemperature {
        out item reading : TemperatureReading;
    }
    action def ControlMotor {
        in item reading : PressureReading;
        in item temperature : TemperatureReading;
        out item command : ControlCommand;
    }
    action def CompressAir {
        action sense : SensePressure;
        action temperature : SenseTemperature;
        action control : ControlMotor;
        first start then sense;
        first sense then temperature;
        first temperature then control;
        first control then done;
        flow from sense.reading to control.reading;
        flow from temperature.reading to control.temperature;
    }
}"#
        .into(),
    );
    files.insert(
        "views.sysml".into(),
        r#"package CompressorViews {
    private import StandardViewDefinitions::*;
    view actions : ActionFlowView { expose CompressorBehavior::CompressAir; }
}"#
        .into(),
    );

    let parsed = SysmlEngine::parse_workspace(&files);
    let actions_view = &parsed.graph.views[&ElementId::new("CompressorViews::actions")];
    let (base_input, meta) = build_layout_input_for_view(
        &parsed.graph,
        &ViewScope::SysmlView(actions_view.id.clone()),
        actions_view.kind,
        LayoutDirection::TopToBottom,
    );
    let layout = syssur_layout::compute_deterministic_layout(&base_input);

    let compress_key = "CompressorBehavior::CompressAir";
    assert!(meta[compress_key].is_def);
    assert_eq!(meta[compress_key].stereotype, "«action def»");

    let sense_key = "CompressorBehavior::CompressAir/CompressorBehavior::CompressAir::sense";
    assert!(!meta[sense_key].is_def);
    assert_eq!(meta[sense_key].type_name.as_deref(), Some("SensePressure"));
    assert_eq!(layout.nodes[sense_key].ports.len(), 1);
    assert_eq!(
        layout.nodes[sense_key].ports[0].side,
        syssur_layout::PortSide::Bottom
    );

    let control_key = "CompressorBehavior::CompressAir/CompressorBehavior::CompressAir::control";
    assert_eq!(meta[control_key].type_name.as_deref(), Some("ControlMotor"));
    let control_ports = &layout.nodes[control_key].ports;
    assert_eq!(control_ports.len(), 3);
    assert_eq!(
        control_ports
            .iter()
            .filter(|p| p.side == syssur_layout::PortSide::Top)
            .count(),
        2
    );
    assert_eq!(
        control_ports
            .iter()
            .filter(|p| p.side == syssur_layout::PortSide::Bottom)
            .count(),
        1
    );

    let flow_edges: Vec<_> = layout
        .edges
        .iter()
        .filter(|e| e.kind == RelationshipKind::Flow)
        .collect();
    assert_eq!(flow_edges.len(), 2);
    assert!(flow_edges
        .iter()
        .any(|e| e.label.as_deref() == Some("reading to reading")));
    assert!(flow_edges
        .iter()
        .any(|e| e.label.as_deref() == Some("reading to temperature")));
}

#[test]
fn air_compressor_requirements_view_shows_nested_reqs_attrs_and_trace_links() {
    let mut files = BTreeMap::new();
    files.insert(
        "components.sysml".into(),
        r#"package CompressorComponents {
    private import ScalarValues::*;
    part def Controller { attribute shutdownDuration : Real = 0.5; }
    part def TemperatureSensor { attribute temperature : Real = 310.0; }
    part def Tank { attribute volume : Real = 0.1; attribute pressure : Real = 700000.0; }
    part def CheckValve { attribute deliveryPressure : Real = 650000.0; }
    part def ReliefValve { attribute openingPressure : Real = 780000.0; }
}"#
        .into(),
    );
    files.insert(
        "system.sysml".into(),
        r#"package CompressorSystem {
    private import CompressorComponents::*;
    part def ElectricalAssembly { part controller : Controller; }
    part def CoolingAssembly { part temperature : TemperatureSensor; }
    part def PneumaticAssembly {
        part tank : Tank;
        part regulator : CheckValve;
        part relief : ReliefValve;
    }
    part def Compressor {
        part electrical : ElectricalAssembly;
        part pneumatic : PneumaticAssembly;
        part cooling : CoolingAssembly;
    }
    part def Workshop { part compressor : Compressor; }
    part workshop : Workshop;
}"#
        .into(),
    );
    files.insert(
            "requirements.sysml".into(),
            r#"package CompressorRequirements {
    private import ScalarValues::*;
    private import CompressorComponents::*;
    private import CompressorSystem::*;
    requirement def <'COMP-001'> SafePressure {
        doc /* Tank pressure shall not exceed 800000 Pa. */
        subject tank : Tank;
        attribute maximum : Real default = 800000.0;
    }
    requirement def <'COMP-002'> StorageCapacity {
        doc /* The tank shall provide at least 0.05 cubic metres of storage. */
        subject tank : Tank;
        attribute minimum : Real default = 0.05;
    }
    requirement def <'COMP-003'> ThermalLimit {
        doc /* Normal operation shall remain below 353.15 K. */
        subject sensor : TemperatureSensor;
        attribute maximum : Real default = 353.15;
    }
    requirement def <'COMP-004'> SafeShutdown {
        doc /* The controller shall stop the motor within 1 s. */
        subject controller : Controller;
        attribute maximum : Real default = 1.0;
    }
    requirement def <'COMP-005'> DeliveryPressure {
        doc /* The regulated delivery setting shall be at least 600000 Pa. */
        subject regulator : CheckValve;
        attribute minimum : Real default = 600000.0;
    }
    requirement def <'COMP-006'> PressureProtection {
        doc /* The mechanical relief valve shall open at or below 800000 Pa. */
        subject valve : ReliefValve;
        attribute maximum : Real default = 800000.0;
    }
    requirement workshopSpecification {
        doc /* Bounds and declared trace links. */
        subject compressor : Compressor;
        requirement pressure : SafePressure { subject tank = compressor.pneumatic.tank; }
        requirement capacity : StorageCapacity { subject tank = compressor.pneumatic.tank; }
        requirement temperature : ThermalLimit { subject sensor = compressor.cooling.temperature; }
        requirement shutdown : SafeShutdown { subject controller = compressor.electrical.controller; }
        requirement delivery : DeliveryPressure { subject regulator = compressor.pneumatic.regulator; }
        requirement relief : PressureProtection { subject valve = compressor.pneumatic.relief; }
    }
    assert satisfy workshopSpecification.pressure by CompressorSystem::workshop.compressor.pneumatic.tank;
    assert satisfy workshopSpecification.capacity by CompressorSystem::workshop.compressor.pneumatic.tank;
    assert satisfy workshopSpecification.temperature by CompressorSystem::workshop.compressor.cooling.temperature;
    assert satisfy workshopSpecification.shutdown by CompressorSystem::workshop.compressor.electrical.controller;
    assert satisfy workshopSpecification.delivery by CompressorSystem::workshop.compressor.pneumatic.regulator;
    assert satisfy workshopSpecification.relief by CompressorSystem::workshop.compressor.pneumatic.relief;
    verification def CheckPressure {
        subject compressor : Compressor;
        objective pressureCheck { verify workshopSpecification.pressure; }
    }
    verification def CheckShutdown {
        subject compressor : Compressor;
        objective shutdownCheck { verify workshopSpecification.shutdown; }
    }
}"#
            .into(),
        );
    files.insert(
        "views.sysml".into(),
        r#"package CompressorViews {
    private import StandardViewDefinitions::*;
    view def Requirements :> GeneralView;
    view requirements : Requirements { expose CompressorRequirements::workshopSpecification; }
}"#
        .into(),
    );

    let parsed = SysmlEngine::parse_workspace(&files);
    let req_view = &parsed.graph.views[&ElementId::new("CompressorViews::requirements")];
    let (base_input, meta) = build_layout_input_for_view(
        &parsed.graph,
        &ViewScope::SysmlView(req_view.id.clone()),
        req_view.kind,
        LayoutDirection::TopToBottom,
    );
    let layout = syssur_layout::compute_deterministic_layout(&base_input);

    let req_card_count = base_input
        .nodes
        .iter()
        .filter(|n| n.shape == NodeShape::RequirementCard)
        .count();
    assert_eq!(
        req_card_count, 7,
        "expected workshopSpecification + 6 nested reqs"
    );
    assert!(
        !layout.nodes.contains_key("CompressorSystem::Workshop"),
        "unrelated top-level parts must not leak into requirements view"
    );

    let pressure_key = "CompressorRequirements::workshopSpecification::pressure";
    let pressure_meta = &meta[pressure_key];
    assert_eq!(pressure_meta.short_id.as_deref(), Some("COMP-001"));
    assert!(pressure_meta.doc.is_some());
    assert!(pressure_meta
        .attributes
        .iter()
        .any(|a| a.contains("maximum") && a.contains("800000")));
    assert!(pressure_meta.attributes.iter().any(|a| a == "## subject"));
    assert!(pressure_meta.attributes.iter().any(|a| a == "tank : Tank"));

    assert_eq!(
        layout
            .edges
            .iter()
            .filter(|e| e.kind == RelationshipKind::Composition)
            .count(),
        6
    );
    assert_eq!(
        layout
            .edges
            .iter()
            .filter(|e| e.kind == RelationshipKind::Satisfy)
            .count(),
        6
    );
    assert_eq!(
        layout
            .edges
            .iter()
            .filter(|e| e.kind == RelationshipKind::Verify)
            .count(),
        2
    );
}

#[test]
fn air_compressor_definitions_view_shows_all_component_defs_without_stray_duplicates() {
    let mut files = BTreeMap::new();
    files.insert(
        "components.sysml".into(),
        r#"package CompressorComponents {
    private import ScalarValues::*;
    part def PowerSupply { attribute ratedPower : Real default = 2200.0; }
    part def Controller { attribute shutdownDuration : Real default = 0.25; }
    part def Motor;
    part def Pump;
    part def Tank;
    part def Sensor { attribute accuracy : Real default = 0.01; }
    part def PressureSensor :> Sensor;
    part def TemperatureSensor :> Sensor { attribute temperature : Real default = 293.15; }
    part def Valve;
    part def CheckValve :> Valve;
    part def ReliefValve :> Valve;
    part def CoolingFan { attribute ratedPower : Real default = 120.0; }
    part def CoolingAssembly {
        part fan : CoolingFan;
        part temperature : TemperatureSensor;
    }
    part def ServiceConsole;
    part def CompressorInterface;
    part def Operator;
    part def Technician;
    part def AirTool;
}"#
        .into(),
    );
    files.insert(
        "system.sysml".into(),
        r#"package CompressorSystem {
    private import CompressorComponents::*;
    part def Compressor {
        part cooling : CoolingAssembly;
    }
    part def Workshop {
        part compressor : Compressor;
        part spareCompressor : Compressor;
    }
    part workshop : Workshop;
}"#
        .into(),
    );
    files.insert(
        "views.sysml".into(),
        r#"package CompressorViews {
    private import StandardViewDefinitions::*;
    view def Definitions :> GeneralView {
        filter @SysML::PartDefinition or @SysML::PartUsage;
    }
    view definitions : Definitions { expose CompressorComponents::**; }
}"#
        .into(),
    );

    let parsed = SysmlEngine::parse_workspace(&files);
    let defs_view = &parsed.graph.views[&ElementId::new("CompressorViews::definitions")];
    let (base_input, meta) = build_layout_input_for_view(
        &parsed.graph,
        &ViewScope::SysmlView(defs_view.id.clone()),
        defs_view.kind,
        LayoutDirection::TopToBottom,
    );
    let layout = syssur_layout::compute_deterministic_layout(&base_input);

    assert!(
        layout
            .nodes
            .contains_key("CompressorComponents::CoolingFan"),
        "explicitly exposed CoolingFan part def must be shown"
    );
    assert!(
        layout
            .nodes
            .contains_key("CompressorComponents::TemperatureSensor"),
        "explicitly exposed TemperatureSensor part def must be shown"
    );
    let fan_count = layout.nodes.keys().filter(|k| k.ends_with("::fan")).count();
    assert_eq!(
        fan_count,
        1,
        "expected only CoolingAssembly::fan, no stray workshop copies; keys={:?}",
        layout.nodes.keys().collect::<Vec<_>>()
    );

    let spec_edges: Vec<_> = layout
        .edges
        .iter()
        .filter(|e| e.kind == RelationshipKind::Specialization)
        .collect();
    assert_eq!(
            spec_edges.len(),
            4,
            "expected 4 specialization edges (PressureSensor, TemperatureSensor, CheckValve, ReliefValve)"
        );

    let top_keys: Vec<_> = base_input
        .nodes
        .iter()
        .filter(|n| n.parent.is_none())
        .map(|n| n.path.canonical_key())
        .collect();
    for i in 0..top_keys.len() {
        for j in (i + 1)..top_keys.len() {
            let a = layout.nodes[&top_keys[i]].rect;
            let b = layout.nodes[&top_keys[j]].rect;
            let sep_x = a.x + a.w <= b.x || b.x + b.w <= a.x;
            let sep_y = a.y + a.h <= b.y || b.y + b.h <= a.y;
            assert!(
                sep_x || sep_y,
                "top-level nodes {} ({a:?}) and {} ({b:?}) overlap! meta_a={:?}",
                top_keys[i],
                top_keys[j],
                meta.get(&top_keys[i]).map(|m| &m.stereotype)
            );
        }
    }
}

#[test]
fn requirements_view_filter_hides_unfiltered_part_defs_and_links_typed_by() {
    let mut files = BTreeMap::new();
    files.insert(
        "model.sysml".into(),
        r#"package CapacityRequirements {
    part def Tank {
        attribute capacity : ScalarValues::Real;
    }
    part storage : Tank {
        attribute :>> capacity = 20.0;
    }
    requirement def <'REQ-1'> MinimumCapacity {
        doc /* The storage tank shall have capacity of at least ten units. */
        subject tank : Tank;
    }
    requirement <'REQ-1.1'> usableCapacity : MinimumCapacity;
    satisfy usableCapacity by storage;
}"#
        .into(),
    );
    files.insert(
        "views.sysml".into(),
        r#"package CapacityViews {
    private import StandardViewDefinitions::*;
    view requirements : GeneralView {
        filter @SysML::RequirementDefinition or @SysML::RequirementUsage;
        expose CapacityRequirements::**;
    }
}"#
        .into(),
    );

    let parsed = SysmlEngine::parse_workspace(&files);
    let view = &parsed.graph.views[&ElementId::new("CapacityViews::requirements")];
    let (base_input, _) = build_layout_input_for_view(
        &parsed.graph,
        &ViewScope::SysmlView(view.id.clone()),
        view.kind,
        LayoutDirection::TopToBottom,
    );
    let layout = syssur_layout::compute_deterministic_layout(&base_input);

    assert!(
            !layout.nodes.contains_key("CapacityRequirements::Tank"),
            "part def Tank must be filtered out by @SysML::RequirementDefinition or @SysML::RequirementUsage"
        );
    assert!(layout
        .nodes
        .contains_key("CapacityRequirements::MinimumCapacity"));
    assert!(layout
        .nodes
        .contains_key("CapacityRequirements::usableCapacity"));
    assert!(layout.nodes.contains_key("CapacityRequirements::storage"));
    assert!(layout
        .edges
        .iter()
        .any(|e| e.kind == RelationshipKind::Satisfy && e.label.as_deref() == Some("«satisfy»")));
    assert!(layout
        .edges
        .iter()
        .any(|e| e.kind == RelationshipKind::FeatureTyping && e.label.is_none()));
}

#[test]
fn requirements_traceability_resolves_alias_negated_satisfy_and_package_targets() {
    let mut files = BTreeMap::new();
    files.insert(
        "system.sysml".into(),
        r#"package TraceSystem {
    part def Tank { attribute capacity : ScalarValues::Real; }
    package LeftPlant {
        part tank : Tank { attribute :>> capacity = 20.0; }
    }
    package RightPlant {
        part tank : Tank { attribute :>> capacity = 30.0; }
    }
    part spare : Tank { attribute :>> capacity = 40.0; }
}"#
        .into(),
    );
    files.insert(
        "requirements.sysml".into(),
        r#"package TraceRequirements {
    private import TraceSystem::*;
    requirement def <'REQ-CAP'> MinimumCapacity {
        doc /* The storage tank shall provide at least ten units. */
        subject tank : Tank;
    }
    alias CapacityRule for MinimumCapacity;
    requirement <'REQ-LEFT'> leftSpecification {
        doc /* Capacity requirements for the left installation. */
        subject installation : Tank;
        requirement <'REQ-LEFT-CAP'> leftCapacity : CapacityRule {
            subject tank = TraceSystem::LeftPlant::tank;
        }
    }
    requirement <'REQ-RIGHT'> rightSpecification {
        doc /* Capacity requirements for the right installation. */
        subject installation : Tank;
        requirement <'REQ-RIGHT-CAP'> rightCapacity : CapacityRule {
            subject tank = TraceSystem::RightPlant::tank;
        }
    }
    requirement <'REQ-UNLINKED'> unlinkedCapacity : MinimumCapacity;
    requirement <'REQ-EXCLUDED'> excludedCapacity : MinimumCapacity;
    assert not satisfy excludedCapacity by TraceSystem::spare;
    satisfy leftSpecification.leftCapacity by TraceSystem::LeftPlant::tank;
    satisfy rightSpecification.rightCapacity by TraceSystem::RightPlant::tank;
}"#
        .into(),
    );
    files.insert(
        "views.sysml".into(),
        r#"package TraceViews {
    private import StandardViewDefinitions::*;
    view requirements : GeneralView {
        filter @SysML::RequirementDefinition or @SysML::RequirementUsage;
        expose TraceRequirements::MinimumCapacity;
        expose TraceRequirements::leftSpecification;
        expose TraceRequirements::rightSpecification;
        expose TraceRequirements::unlinkedCapacity;
        expose TraceRequirements::excludedCapacity;
        expose TraceRequirements::leftSpecification::leftCapacity;
        expose TraceRequirements::rightSpecification::rightCapacity;
    }
}"#
        .into(),
    );

    let parsed = SysmlEngine::parse_workspace(&files);
    let view = &parsed.graph.views[&ElementId::new("TraceViews::requirements")];
    let (base_input, meta) = build_layout_input_for_view(
        &parsed.graph,
        &ViewScope::SysmlView(view.id.clone()),
        view.kind,
        LayoutDirection::TopToBottom,
    );
    let layout = syssur_layout::compute_deterministic_layout(&base_input);

    assert!(layout.nodes.values().any(|n| n.label == "LeftPlant::tank"));
    assert!(layout.nodes.values().any(|n| n.label == "RightPlant::tank"));
    assert!(meta
        .values()
        .any(|m| m.short_id.as_deref() == Some("REQ-LEFT-CAP")));
    assert!(layout
        .edges
        .iter()
        .any(|e| e.kind == RelationshipKind::Satisfy
            && e.label.as_deref() == Some("«assert not satisfy»")));
    assert_eq!(
        layout
            .edges
            .iter()
            .filter(|e| e.kind == RelationshipKind::Composition)
            .count(),
        2
    );
    assert_eq!(
        layout
            .edges
            .iter()
            .filter(|e| e.kind == RelationshipKind::FeatureTyping && e.label.is_none())
            .count(),
        4
    );
}

#[test]
fn sequence_view_builds_exchange_and_startup_lifelines_and_ordered_messages() {
    let Some(files) = load_optional_upstream_examples(&[
        ("seq_model.sysml", "sequences/model.sysml"),
        ("seq_views.sysml", "sequences/views.sysml"),
        ("ac_seq.sysml", "air-compressor/sequence.sysml"),
        ("ac_views.sysml", "air-compressor/views.sysml"),
    ]) else {
        return;
    };

    let parsed = SysmlEngine::parse_workspace(&files).graph;
    let exchange_view = &parsed.views[&ElementId::new("InteractionViews::exchange")];
    assert_eq!(exchange_view.kind, ViewKind::Sequence);
    let (ex_input, ex_meta) = build_layout_input_for_view(
        &parsed,
        &ViewScope::SysmlView(exchange_view.id.clone()),
        exchange_view.kind,
        LayoutDirection::LeftToRight,
    );
    let ex_layout = syssur_layout::compute_deterministic_layout(&ex_input);
    assert!(ex_layout
        .nodes
        .values()
        .any(|n| n.label == "Exchange" && n.shape == NodeShape::GenericElement));
    assert!(ex_layout
        .nodes
        .values()
        .any(|n| n.label == "client" && n.shape == NodeShape::Lifeline));
    assert!(ex_layout
        .nodes
        .values()
        .any(|n| n.label == "server" && n.shape == NodeShape::Lifeline));
    assert_eq!(
        ex_meta
            .get("SequenceExample::Exchange")
            .map(|m| m.stereotype.as_str()),
        Some("«occurrence def»")
    );
    assert_eq!(ex_layout.edges.len(), 2);
    let req_edge = ex_layout
        .edges
        .iter()
        .find(|e| e.label.as_deref() == Some("request : Request"))
        .expect("request message edge");
    let rep_edge = ex_layout
        .edges
        .iter()
        .find(|e| e.label.as_deref() == Some("reply : Reply"))
        .expect("reply message edge");
    assert_eq!(req_edge.kind, RelationshipKind::Message);
    assert_eq!(rep_edge.kind, RelationshipKind::Message);
    assert!(
        req_edge.waypoints[0].y < rep_edge.waypoints[0].y,
        "request must appear above reply"
    );

    let startup_view = &parsed.views[&ElementId::new("CompressorViews::startupSequence")];
    assert_eq!(startup_view.kind, ViewKind::Sequence);
    let (st_input, _) = build_layout_input_for_view(
        &parsed,
        &ViewScope::SysmlView(startup_view.id.clone()),
        startup_view.kind,
        LayoutDirection::LeftToRight,
    );
    let st_layout = syssur_layout::compute_deterministic_layout(&st_input);
    let st_lifelines: Vec<_> = st_layout
        .nodes
        .values()
        .filter(|n| n.shape == NodeShape::Lifeline)
        .map(|n| n.label.as_str())
        .collect();
    for name in ["operator", "controller", "sensor", "motor", "pump"] {
        assert!(
            st_lifelines.contains(&name),
            "missing lifeline {name} in Startup sequence: {st_lifelines:?}"
        );
    }
    assert_eq!(st_layout.edges.len(), 7);
}

#[test]
fn air_compressor_use_cases_view_renders_subject_actors_and_included_use_cases() {
    let Some(files) = load_optional_upstream_examples(&[
        ("use-cases.sysml", "air-compressor/use-cases.sysml"),
        ("views.sysml", "air-compressor/views.sysml"),
        ("ops-model.sysml", "use-cases/model.sysml"),
        ("ops-views.sysml", "use-cases/views.sysml"),
    ]) else {
        return;
    };

    let parsed = SysmlEngine::parse_workspace(&files).graph;

    let uc_view = &parsed.views[&ElementId::new("CompressorViews::useCases")];
    assert_eq!(uc_view.kind, ViewKind::General);
    let (uc_input, uc_meta) = build_layout_input_for_view(
        &parsed,
        &ViewScope::SysmlView(uc_view.id.clone()),
        uc_view.kind,
        LayoutDirection::TopToBottom,
    );
    let uc_layout = syssur_layout::compute_deterministic_layout(&uc_input);

    let operate_key = "CompressorUseCases::operateWorkshop";
    assert!(uc_layout.nodes.contains_key(operate_key));
    assert_eq!(
            uc_meta[operate_key].doc.as_deref(),
            Some(
                "Keep workshop tools supplied with air while protecting equipment and enabling maintenance."
            )
        );
    assert!(uc_layout
        .nodes
        .values()
        .any(|n| n.label == "compressor"
            && uc_meta[&n.path.canonical_key()].stereotype == "«subject»"));
    assert!(uc_layout.nodes.values().any(|n| n.label == "operator"
        && n.shape == NodeShape::ActorStickFigure
        && uc_meta[&n.path.canonical_key()].stereotype == "«actor»"));
    assert!(uc_layout.nodes.values().any(|n| n.label == "technician"
        && n.shape == NodeShape::ActorStickFigure
        && uc_meta[&n.path.canonical_key()].stereotype == "«actor»"));

    for (inc_name, inc_type) in [
        ("charge", "ChargeTank"),
        ("supply", "SupplyAir"),
        ("protect", "ProtectEquipment"),
        ("recover", "RecoverFromFault"),
        ("service", "MaintainEquipment"),
    ] {
        let key = format!("CompressorUseCases::operateWorkshop::{inc_name}");
        let node = uc_layout
            .nodes
            .get(&key)
            .unwrap_or_else(|| panic!("missing included use case node {key}"));
        assert_eq!(node.shape, NodeShape::CaseOval);
        assert_eq!(uc_meta[&key].type_name.as_deref(), Some(inc_type));
    }

    let include_edges: Vec<_> = uc_input
        .edges
        .iter()
        .filter(|e| {
            e.kind == RelationshipKind::Include
                && e.label.as_deref() == Some("«include»")
                && e.source_node.canonical_key() == operate_key
        })
        .collect();
    assert_eq!(include_edges.len(), 5);
    assert_eq!(
        uc_layout
            .edges
            .iter()
            .filter(
                |e| e.kind == RelationshipKind::Include && e.label.as_deref() == Some("«include»")
            )
            .count(),
        5
    );

    assert!(uc_input.edges.iter().any(|e| {
        e.kind == RelationshipKind::Connection
            && e.label.is_none()
            && e.source_node.canonical_key() == operate_key
            && e.target_node.canonical_key() == "CompressorUseCases::operateWorkshop::compressor"
    }));

    let actor_targets = |actor: &str| -> Vec<String> {
        let actor_key = format!("CompressorUseCases::operateWorkshop::{actor}");
        uc_input
            .edges
            .iter()
            .filter(|e| {
                e.kind == RelationshipKind::Connection && e.source_node.canonical_key() == actor_key
            })
            .map(|e| e.target_node.canonical_key())
            .collect()
    };
    let op_targets = actor_targets("operator");
    for expected in ["operateWorkshop", "charge", "supply", "protect", "recover"] {
        assert!(
            op_targets.iter().any(|t| t.ends_with(expected)),
            "operator missing connection to {expected}: {op_targets:?}"
        );
    }
    let tech_targets = actor_targets("technician");
    for expected in ["operateWorkshop", "service"] {
        assert!(
            tech_targets.iter().any(|t| t.ends_with(expected)),
            "technician missing connection to {expected}: {tech_targets:?}"
        );
    }

    let ops_view = &parsed.views[&ElementId::new("OperationViews::scenarios")];
    let (ops_input, ops_meta) = build_layout_input_for_view(
        &parsed,
        &ViewScope::SysmlView(ops_view.id.clone()),
        ops_view.kind,
        LayoutDirection::TopToBottom,
    );
    let ops_layout = syssur_layout::compute_deterministic_layout(&ops_input);
    assert!(ops_layout
        .nodes
        .values()
        .any(|n| n.label.contains("Operate station") && n.shape == NodeShape::CaseOval));
    assert!(ops_layout.nodes.values().any(
        |n| n.label == "station" && ops_meta[&n.path.canonical_key()].stereotype == "«subject»"
    ));
    assert!(ops_layout.nodes.values().any(
        |n| n.label == "operator" && ops_meta[&n.path.canonical_key()].stereotype == "«actor»"
    ));
    assert!(ops_layout
        .nodes
        .values()
        .any(|n| n.label == "inspection" && n.shape == NodeShape::CaseOval));
    assert!(ops_layout
        .edges
        .iter()
        .any(|e| e.label.as_deref() == Some("«include»")));
}

#[test]
fn comment_and_package_views_follow_table2_and_table3_notation() {
    // Locale comment + TextualRep (always runs, self-contained)
    let mut extra_files = BTreeMap::new();
    extra_files.insert(
        "extra_annotations.sysml".into(),
        r#"package ExtraAnnotations {
    part def Box;
    comment Note1 locale "fr_BE" /* Ceci n'est pas une pipe. */
    rep language "Python" /* def f(): return 1 */
}"#
        .into(),
    );
    let extra_parsed = SysmlEngine::parse_workspace(&extra_files).graph;
    let extra_filter = ViewScope::AdHocRoot(ElementId::new("ExtraAnnotations"));
    let (extra_input, extra_meta) = build_layout_input_for_view(
        &extra_parsed,
        &extra_filter,
        ViewKind::General,
        LayoutDirection::TopToBottom,
    );
    let loc_note = extra_input
        .nodes
        .iter()
        .find(|n| n.shape == NodeShape::CommentNote && n.label.contains("fr_BE"))
        .expect("localized comment note");
    assert_eq!(
        extra_meta[&loc_note.path.canonical_key()].stereotype,
        "«comment»"
    );
    let rep_note = extra_input
        .nodes
        .iter()
        .find(|n| {
            n.shape == NodeShape::CommentNote
                && extra_meta[&n.path.canonical_key()].stereotype == "«rep»"
        })
        .expect("textual representation note");
    assert_eq!(
        extra_meta[&rep_note.path.canonical_key()].attributes,
        vec!["language=\"Python\"".to_string()]
    );

    let Some(files) = load_optional_upstream_examples(&[
        ("comments.sysml", "comments/model.sysml"),
        ("comments_views.sysml", "comments/views.sysml"),
        ("packages.sysml", "packages/model.sysml"),
        ("packages_views.sysml", "packages/views.sysml"),
    ]) else {
        return;
    };

    let parsed = SysmlEngine::parse_workspace(&files).graph;

    let doc_view = &parsed.views[&ElementId::new("DocumentationViews::overview")];
    let (doc_input, doc_meta) = build_layout_input_for_view(
        &parsed,
        &ViewScope::SysmlView(doc_view.id.clone()),
        doc_view.kind,
        LayoutDirection::TopToBottom,
    );
    let doc_layout = syssur_layout::compute_deterministic_layout(&doc_input);

    let note_nodes: Vec<_> = doc_layout
        .nodes
        .values()
        .filter(|n| n.shape == NodeShape::CommentNote)
        .collect();
    assert_eq!(note_nodes.len(), 2, "expected 2 CommentNote nodes");

    let anon_note = note_nodes
        .iter()
        .find(|n| {
            doc_meta[&n.path.canonical_key()]
                .doc
                .as_deref()
                .is_some_and(|d| d.contains("block comment"))
        })
        .expect("anonymous block comment note");
    let anon_meta = &doc_meta[&anon_note.path.canonical_key()];
    assert_eq!(anon_meta.stereotype, "");
    assert_eq!(anon_note.label, "");

    let about_note = note_nodes
        .iter()
        .find(|n| {
            doc_meta[&n.path.canonical_key()]
                .doc
                .as_deref()
                .is_some_and(|d| d.contains("Inspect the access panel"))
        })
        .expect("about Pump comment note");
    assert_eq!(
        doc_meta[&about_note.path.canonical_key()].stereotype,
        "«comment»"
    );
    assert!(doc_input.edges.iter().any(|e| {
        e.kind == RelationshipKind::Annotation
            && e.source_node == about_note.path
            && e.target_node.canonical_key() == "CommentExample::Pump"
    }));

    // Packages: dependencies (nested + private imports)
    let deps_view = &parsed.views[&ElementId::new("OrganizationViews::dependencies")];
    let (deps_input, _) = build_layout_input_for_view(
        &parsed,
        &ViewScope::SysmlView(deps_view.id.clone()),
        deps_view.kind,
        LayoutDirection::TopToBottom,
    );
    let deps_layout = syssur_layout::compute_deterministic_layout(&deps_input);
    let org_spec = deps_input
        .nodes
        .iter()
        .find(|n| n.path.canonical_key() == "Organization")
        .expect("Organization package spec");
    assert_eq!(org_spec.shape, NodeShape::PackageFolder);
    assert!(org_spec.header_height > 0.0);
    for sub in [
        "Organization::Common",
        "Organization::Control",
        "Organization::Plant",
    ] {
        let sub_spec = deps_input
            .nodes
            .iter()
            .find(|n| n.path.canonical_key() == sub)
            .unwrap_or_else(|| panic!("missing package {sub}"));
        assert_eq!(sub_spec.shape, NodeShape::PackageFolder);
        assert_eq!(
            sub_spec.parent.as_ref().map(|p| p.canonical_key()),
            Some("Organization".to_string())
        );
        assert!(deps_layout.nodes.contains_key(sub));
    }
    let imp_edges: Vec<_> = deps_input
        .edges
        .iter()
        .filter(|e| {
            e.kind == RelationshipKind::Import && e.label.as_deref() == Some("«private import» *")
        })
        .collect();
    assert_eq!(imp_edges.len(), 2);

    // Packages: outline (child packages as PackageFolder with imports)
    let outline_view = &parsed.views[&ElementId::new("OrganizationViews::outline")];
    let (outline_input, _) = build_layout_input_for_view(
        &parsed,
        &ViewScope::SysmlView(outline_view.id.clone()),
        outline_view.kind,
        LayoutDirection::TopToBottom,
    );
    assert_eq!(
        outline_input
            .nodes
            .iter()
            .filter(|n| n.shape == NodeShape::PackageFolder)
            .count(),
        3
    );
    assert_eq!(
        outline_input
            .edges
            .iter()
            .filter(|e| e.kind == RelationshipKind::Import
                && e.label.as_deref() == Some("«private import» *"))
            .count(),
        2
    );
}

#[test]
fn inline_sequence_use_case_comment_and_package_views_render() {
    let mut files = BTreeMap::new();
    files.insert(
        "inline_views.sysml".into(),
        r#"package InlineViewSuite {
    private import StandardViewDefinitions::*;

    package SeqModel {
        item def Command;
        item def Ack;
        occurrence def Handshake {
            part caller {
                event occurrence cmdOut;
                then event occurrence ackIn;
            }
            part callee {
                event occurrence cmdIn;
                then event occurrence ackOut;
            }
            message sendCmd of Command from caller.cmdOut to callee.cmdIn;
            message sendAck of Ack from callee.ackOut to caller.ackIn;
        }
    }

    package UcModel {
        part def Terminal;
        part def Technician;
        use case def 'Run diagnostics' {
            subject terminal : Terminal;
            actor runner : Technician;
        }
        use case 'Maintain terminal' {
            subject terminal : Terminal;
            actor tech : Technician;
            include use case diag : 'Run diagnostics' {
                subject terminal;
                actor runner = tech;
            }
        }
    }

    package PkgOrg {
        package Common {
            part def Sensor;
        }
        package Controller {
            private import Common::*;
            part sensor : Sensor;
        }
        comment about Common::Sensor /* Calibrate before field deployment. */
    }

    package InlineViews {
        private import StandardViewDefinitions::*;
        view seqView : sv {
            expose InlineViewSuite::SeqModel::Handshake;
        }
        view ucView : gv {
            expose InlineViewSuite::UcModel::*;
        }
        view pkgView : gv {
            expose InlineViewSuite::PkgOrg::*;
            expose InlineViewSuite::PkgOrg::Common::*;
            expose InlineViewSuite::PkgOrg::Controller::*;
        }
    }
}"#
        .into(),
    );

    let parsed = SysmlEngine::parse_workspace(&files).graph;

    // 1. Sequence view: Lifeline nodes + ordered Message edges
    let seq_view = &parsed.views[&ElementId::new("InlineViewSuite::InlineViews::seqView")];
    assert_eq!(seq_view.kind, ViewKind::Sequence);
    let (seq_input, _) = build_layout_input_for_view(
        &parsed,
        &ViewScope::SysmlView(seq_view.id.clone()),
        seq_view.kind,
        LayoutDirection::LeftToRight,
    );
    let seq_layout = syssur_layout::compute_deterministic_layout(&seq_input);
    let lifelines: Vec<_> = seq_layout
        .nodes
        .values()
        .filter(|n| n.shape == NodeShape::Lifeline)
        .map(|n| n.label.as_str())
        .collect();
    assert!(lifelines.contains(&"caller"));
    assert!(lifelines.contains(&"callee"));
    let cmd_edge = seq_layout
        .edges
        .iter()
        .find(|e| {
            e.kind == RelationshipKind::Message && e.label.as_deref() == Some("sendCmd : Command")
        })
        .expect("sendCmd message edge");
    let ack_edge = seq_layout
        .edges
        .iter()
        .find(|e| {
            e.kind == RelationshipKind::Message && e.label.as_deref() == Some("sendAck : Ack")
        })
        .expect("sendAck message edge");
    assert!(
        cmd_edge.waypoints[0].y < ack_edge.waypoints[0].y,
        "sendCmd must appear above sendAck"
    );

    // 2. Use Case view: CaseOval, ActorStickFigure, «subject», «include»
    let uc_view = &parsed.views[&ElementId::new("InlineViewSuite::InlineViews::ucView")];
    let (uc_input, uc_meta) = build_layout_input_for_view(
        &parsed,
        &ViewScope::SysmlView(uc_view.id.clone()),
        uc_view.kind,
        LayoutDirection::TopToBottom,
    );
    let uc_layout = syssur_layout::compute_deterministic_layout(&uc_input);
    assert!(uc_layout
        .nodes
        .values()
        .any(|n| n.label.contains("Maintain terminal") && n.shape == NodeShape::CaseOval));
    assert!(uc_layout
        .nodes
        .values()
        .any(|n| n.shape == NodeShape::ActorStickFigure
            && uc_meta[&n.path.canonical_key()].stereotype == "«actor»"));
    assert!(uc_layout.nodes.values().any(
        |n| n.label == "terminal" && uc_meta[&n.path.canonical_key()].stereotype == "«subject»"
    ));
    assert!(uc_layout
        .edges
        .iter()
        .any(|e| e.kind == RelationshipKind::Include && e.label.as_deref() == Some("«include»")));

    // 3. Package & Comment view: PackageFolder, Import, CommentNote, Annotation
    let pkg_view = &parsed.views[&ElementId::new("InlineViewSuite::InlineViews::pkgView")];
    let (pkg_input, _) = build_layout_input_for_view(
        &parsed,
        &ViewScope::SysmlView(pkg_view.id.clone()),
        pkg_view.kind,
        LayoutDirection::TopToBottom,
    );
    assert!(
        pkg_input
            .nodes
            .iter()
            .filter(|n| n.shape == NodeShape::PackageFolder)
            .count()
            >= 2
    );
    assert!(pkg_input
        .edges
        .iter()
        .any(|e| e.kind == RelationshipKind::Import));
    assert!(pkg_input
        .nodes
        .iter()
        .any(|n| n.shape == NodeShape::CommentNote));
    assert!(pkg_input
        .edges
        .iter()
        .any(|e| e.kind == RelationshipKind::Annotation));
}

#[test]
fn tables_5_to_26_stereotypes_and_shapes_match_sysml_v2_spec() {
    let mut files = BTreeMap::new();
    files.insert(
        "spec_tables.sysml".into(),
        r#"package SpecTables {
    attribute def Mass;
    enum def Color { red; green; }
    item def Fuel;
    calc def PowerCalc;
    interface def FuelIf;
    connection def MechConn;
    allocation def FuncAlloc;
    flow def FuelFlow;
    constraint def Limit;
    concern def SafetyConcern;
    concern safetyFocus : SafetyConcern;
    analysis def MassAnalysis;
    verification def LoadTest;
    use case def Drive;
    viewpoint def SafetyViewpoint {
        frame safetyFocus;
    }
    metadata def SafetyMeta;
    metadata safetyTag : SafetyMeta;
    action def RunWithTerminate {
        first start;
        then action step1;
        then terminate;
    }
}"#
        .into(),
    );
    let parsed = SysmlEngine::parse_workspace(&files).graph;
    let (gen_input, gen_meta) = build_layout_input_for_view(
        &parsed,
        &ViewScope::AdHocRoot(ElementId::new("SpecTables")),
        ViewKind::General,
        LayoutDirection::TopToBottom,
    );

    let expected_defs = [
        (
            "SpecTables::Mass",
            "«attribute def»",
            NodeShape::GenericElement,
        ),
        ("SpecTables::Color", "«enum def»", NodeShape::GenericElement),
        ("SpecTables::Fuel", "«item def»", NodeShape::GenericElement),
        (
            "SpecTables::PowerCalc",
            "«calc def»",
            NodeShape::GenericElement,
        ),
        (
            "SpecTables::FuelIf",
            "«interface def»",
            NodeShape::GenericElement,
        ),
        (
            "SpecTables::MechConn",
            "«connection def»",
            NodeShape::GenericElement,
        ),
        (
            "SpecTables::FuncAlloc",
            "«allocation def»",
            NodeShape::GenericElement,
        ),
        (
            "SpecTables::FuelFlow",
            "«flow def»",
            NodeShape::GenericElement,
        ),
        (
            "SpecTables::Limit",
            "«constraint def»",
            NodeShape::ConstraintCard,
        ),
        (
            "SpecTables::SafetyConcern",
            "«concern def»",
            NodeShape::ConstraintCard,
        ),
        (
            "SpecTables::MassAnalysis",
            "«analysis def»",
            NodeShape::GenericElement,
        ),
        (
            "SpecTables::LoadTest",
            "«verification def»",
            NodeShape::GenericElement,
        ),
        ("SpecTables::Drive", "«use case def»", NodeShape::CaseOval),
        (
            "SpecTables::SafetyViewpoint",
            "«viewpoint def»",
            NodeShape::GenericElement,
        ),
        (
            "SpecTables::SafetyMeta",
            "«metadata def»",
            NodeShape::GenericElement,
        ),
    ];
    for (key, expected_stereo, expected_shape) in expected_defs {
        let node = gen_input
            .nodes
            .iter()
            .find(|n| n.path.canonical_key() == key)
            .unwrap_or_else(|| panic!("missing node {key}"));
        assert_eq!(node.shape, expected_shape, "unexpected shape for {key}");
        assert!(gen_meta[key].is_def, "expected is_def=true for {key}");
        assert_eq!(gen_meta[key].stereotype, expected_stereo);
    }

    assert_eq!(gen_meta["SpecTables::safetyFocus"].stereotype, "«concern»");
    let tag_node = gen_input
        .nodes
        .iter()
        .find(|n| n.path.canonical_key() == "SpecTables::safetyTag")
        .expect("safetyTag node");
    assert_eq!(tag_node.shape, NodeShape::CommentNote);
    assert_eq!(gen_meta["SpecTables::safetyTag"].stereotype, "«metadata»");

    // Viewpoint frame edge (Table 24)
    let (vp_input, _) = build_layout_input_for_view(
        &parsed,
        &ViewScope::AdHocRoot(ElementId::new("SpecTables::SafetyViewpoint")),
        ViewKind::General,
        LayoutDirection::TopToBottom,
    );
    assert!(vp_input.edges.iter().any(|e| {
        e.kind == RelationshipKind::Frame
            && e.label.as_deref() == Some("«frame»")
            && e.source_node.canonical_key() == "SpecTables::SafetyViewpoint"
    }));

    // Action terminate control node (Table 15)
    let (act_input, _) = build_layout_input_for_view(
        &parsed,
        &ViewScope::AdHocRoot(ElementId::new("SpecTables::RunWithTerminate")),
        ViewKind::ActionFlow,
        LayoutDirection::TopToBottom,
    );
    assert!(
        act_input
            .nodes
            .iter()
            .any(|n| n.shape == NodeShape::TerminateCross),
        "expected TerminateCross node in RunWithTerminate ActionFlow"
    );
}

#[test]
fn library_packages_domain_badges_edges_and_new_views_populate_cleanly() {
    let mut files = BTreeMap::new();
    files.insert(
        "ch9.sysml".into(),
        r#"library package DomainLib {
    private import CauseAndEffect::*;
    private import RequirementDerivation::*;
    private import RiskMetadata::*;
    private import ShapeItems::*;
    part def Sensor {
        item box : Box[1] {
            length1 :>> length = 500 [mm];
            width1 :>> width = 200 [mm];
            height1 :>> height = 100 [mm];
        }
        @Risk { totalRisk = high; }
    }
    requirement reqA;
    requirement reqB;
    #derivation connection {
        end #original ::> reqA;
        end #derive ::> reqB;
    }
    view geo : GeometryView { expose DomainLib::**; }
    view grd : GridView { expose DomainLib::**; }
    view brw : BrowserView { expose DomainLib::**; }
}"#
        .into(),
    );
    let parsed = SysmlEngine::parse_workspace(&files).graph;
    assert_eq!(
        parsed.views[&ElementId::new("DomainLib::geo")].kind,
        ViewKind::Geometry
    );
    assert_eq!(
        parsed.views[&ElementId::new("DomainLib::grd")].kind,
        ViewKind::Grid
    );
    assert_eq!(
        parsed.views[&ElementId::new("DomainLib::brw")].kind,
        ViewKind::Browser
    );

    let (gen_input, gen_meta) = build_layout_input_for_view(
        &parsed,
        &ViewScope::AdHocRoot(ElementId::new("DomainLib")),
        ViewKind::General,
        LayoutDirection::TopToBottom,
    );
    assert!(gen_input.edges.iter().any(|e| {
        e.kind == RelationshipKind::Derivation && e.label.as_deref() == Some("«derivation»")
    }));
    assert!(
        gen_meta[&"DomainLib::Sensor".to_string()]
            .badges
            .iter()
            .any(|(b, _)| b == "RISK:HIGH"),
        "expected RISK:HIGH badge on DomainLib::Sensor NodeMeta"
    );

    let grid_rows = crate::views::grid::collect_grid_rows(
        &parsed,
        &ViewScope::SysmlView(ElementId::new("DomainLib::grd")),
    );
    assert!(grid_rows.iter().any(|r| r.name == "Sensor"));
    assert!(grid_rows
        .iter()
        .any(|r| r.name == "DomainLib" && r.stereotype == "«library»"));

    let geom_items = crate::views::geometry::collect_visible_geometry(
        &parsed,
        &ViewScope::SysmlView(ElementId::new("DomainLib::geo")),
    );
    assert!(!geom_items.is_empty());
}

#[test]
fn vehicle_parts_tree_safety_filters_to_safety_parts_only() {
    let Some(src) = optional_ptc_25_04_31_fixture() else {
        return;
    };
    let mut files = std::collections::BTreeMap::new();
    files.insert("ptc-25-04-31.sysml".into(), src);
    let graph = SysmlEngine::parse_workspace(&files).graph;
    let safety_vid = graph
        .views
        .values()
        .find(|v| v.name == "vehiclePartsTree_Safety")
        .map(|v| v.id.clone())
        .expect("vehiclePartsTree_Safety view");

    let (input, _meta) = build_layout_input_for_view(
        &graph,
        &ViewScope::SysmlView(safety_vid),
        ViewKind::General,
        LayoutDirection::TopToBottom,
    );
    let labels: Vec<&str> = input.nodes.iter().map(|n| n.label.as_str()).collect();
    assert!(
        labels.contains(&"bumper"),
        "expected bumper in vehiclePartsTree_Safety, got {labels:?}"
    );
    assert!(
        labels.iter().any(|l| l.starts_with("seatBelt")),
        "expected seatBelt in vehiclePartsTree_Safety, got {labels:?}"
    );
    assert!(
        labels.contains(&"driverAirBag"),
        "expected driverAirBag in vehiclePartsTree_Safety, got {labels:?}"
    );
    assert!(
        !labels.contains(&"keylessEntry") && !labels.contains(&"alarm"),
        "expected security-only parts to be filtered out, got {labels:?}"
    );
}

#[test]
fn textual_notation_view_renders_filtered_elements() {
    let mut files = std::collections::BTreeMap::new();
    files.insert(
        "textual.sysml".into(),
        r#"package TextualDemo {
    private import Views::*;
    metadata def Safety;
    metadata def Security;
    part bumper { @Safety; }
    part alarm { @Security; }
    view safetyText {
        expose TextualDemo::**;
        filter @Safety;
        render asTextualNotation;
    }
}"#
        .into(),
    );
    let graph = SysmlEngine::parse_workspace(&files).graph;
    let vid = ElementId::new("TextualDemo::safetyText");
    let text = crate::views::textual::render_textual_view(&graph, &ViewScope::SysmlView(vid));
    assert!(
        text.contains("bumper"),
        "expected bumper in textual output:\n{text}"
    );
    assert!(
        !text.contains("part TextualDemo::alarm"),
        "expected alarm to be excluded from textual output:\n{text}"
    );
}

#[test]
fn semantic_metadata_custom_keyword_renders_stereotype_and_specialization() {
    let mut files = std::collections::BTreeMap::new();
    files.insert(
        "custom_kw.sysml".into(),
        r#"package CustomKw {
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
    let (input, meta) = build_layout_input_for_view(
        &graph,
        &ViewScope::AdHocRoot(ElementId::new("CustomKw")),
        ViewKind::General,
        LayoutDirection::TopToBottom,
    );
    assert_eq!(meta["CustomKw::Failure"].stereotype, "«#situation def»");
    assert_eq!(meta["CustomKw::batteryLow"].stereotype, "«#situation»");
    assert!(
        input.edges.iter().any(|e| {
            e.kind == RelationshipKind::FeatureTyping
                && e.source_node.canonical_key() == "CustomKw::batteryLow"
                && e.target_node.canonical_key() == "CustomKw::Failure"
        }),
        "expected FeatureTyping edge from batteryLow to Failure, got {:?}",
        input.edges
    );
}

#[test]
fn action_flow_renders_accept_send_assign_if_loop_and_succession_flow() {
    let mut files = std::collections::BTreeMap::new();
    files.insert(
        "af_full.sysml".into(),
        r#"package ActionFlowRender {
    private import ScalarValues::*;
    item def Msg;
    action def Worker {
        in x : Integer;
        accept m : Msg;
        send m to x;
        assign x := 1;
        if x > 0 {
            action branchA;
        }
        while x < 5 {
            action loopBody;
        }
        succession flow from m to x;
        return doneFlag : Integer;
    }
}"#
        .into(),
    );
    let graph = SysmlEngine::parse_workspace(&files).graph;
    let (input, meta) = build_layout_input_for_view(
        &graph,
        &ViewScope::AdHocRoot(ElementId::new("ActionFlowRender::Worker")),
        ViewKind::ActionFlow,
        LayoutDirection::TopToBottom,
    );
    let stereos: Vec<&str> = meta.values().map(|m| m.stereotype.as_str()).collect();
    assert!(stereos.contains(&"«accept action»"), "stereos: {stereos:?}");
    assert!(stereos.contains(&"«send action»"), "stereos: {stereos:?}");
    assert!(stereos.contains(&"«assign»"), "stereos: {stereos:?}");
    assert!(stereos.contains(&"«if»"), "stereos: {stereos:?}");
    assert!(stereos.contains(&"«while»"), "stereos: {stereos:?}");
    let worker_meta = &meta["ActionFlowRender::Worker"];
    assert!(worker_meta
        .attributes
        .iter()
        .any(|a| a.contains("return") && a.contains("doneFlag")));
    assert!(!input.nodes.is_empty());
}

#[test]
fn state_machine_renders_entry_do_exit_and_parallel_stereotype() {
    let mut files = std::collections::BTreeMap::new();
    files.insert(
        "sm_full.sysml".into(),
        r#"package StateRender {
    state def DeviceModes parallel {
        state ready {
            entry action initHw;
            do action poll;
            exit action sleepHw;
        }
        state fault;
        transition first ready then fault;
    }
}"#
        .into(),
    );
    let graph = SysmlEngine::parse_workspace(&files).graph;
    let (_input, meta) = build_layout_input_for_view(
        &graph,
        &ViewScope::AdHocRoot(ElementId::new("StateRender::DeviceModes")),
        ViewKind::StateTransition,
        LayoutDirection::TopToBottom,
    );
    assert_eq!(
        meta["StateRender::DeviceModes"].stereotype,
        "«parallel state def»"
    );
    let ready_key = meta
        .keys()
        .find(|k| k.ends_with("ready"))
        .expect("ready state key");
    let ready_attrs = &meta[ready_key].attributes;
    assert!(
        ready_attrs.iter().any(|a| a == "entry / initHw"),
        "{ready_attrs:?}"
    );
    assert!(
        ready_attrs.iter().any(|a| a == "do / poll"),
        "{ready_attrs:?}"
    );
    assert!(
        ready_attrs.iter().any(|a| a == "exit / sleepHw"),
        "{ready_attrs:?}"
    );
}

#[test]
fn requirements_calcs_enums_and_nested_views_render_compartments_and_aliases() {
    let mut files = std::collections::BTreeMap::new();
    files.insert(
        "req_enum_view.sysml".into(),
        r#"package ViewAndComp {
    private import ScalarValues::*;
    enum def Mode { auto; manual; }
    calc def PowerCalc {
        in v : Real;
        return w : Real;
        v * 2
    }
    concern def Safety;
    part def Driver;
    part def Vehicle {
        ref pilot : Driver;
    }
    alias CarAlias for Vehicle;
    requirement def StopReq {
        actor pilot : Driver;
        frame sc : Safety;
        assume constraint { 1 == 1 }
        require constraint { 2 > 1 }
    }
    view parentView {
        view innerView {
            expose ViewAndComp::CarAlias;
        }
    }
}"#
        .into(),
    );
    let graph = SysmlEngine::parse_workspace(&files).graph;

    let (gen_input, gen_meta) = build_layout_input_for_view(
        &graph,
        &ViewScope::AdHocRoot(ElementId::new("ViewAndComp")),
        ViewKind::General,
        LayoutDirection::TopToBottom,
    );
    assert!(gen_meta["ViewAndComp::Mode"]
        .attributes
        .contains(&"auto".to_string()));
    assert!(gen_meta["ViewAndComp::PowerCalc"]
        .attributes
        .iter()
        .any(|a| a.starts_with("= v * 2")));
    let stop_attrs = &gen_meta["ViewAndComp::StopReq"].attributes;
    assert!(stop_attrs.iter().any(|a| a == "## actors"));
    assert!(stop_attrs.iter().any(|a| a.starts_with("assume ")));
    assert!(stop_attrs.iter().any(|a| a.starts_with("require ")));
    assert!(
        gen_input
            .edges
            .iter()
            .any(|e| e.kind == RelationshipKind::Frame),
        "expected frame edge in General view"
    );

    let (view_input, _) = build_layout_input_for_view(
        &graph,
        &ViewScope::SysmlView(ElementId::new("ViewAndComp::parentView")),
        ViewKind::General,
        LayoutDirection::TopToBottom,
    );
    assert!(
        view_input.nodes.iter().any(|n| n.label == "Vehicle"),
        "expected CarAlias in child view to resolve to Vehicle: {:?}",
        view_input
            .nodes
            .iter()
            .map(|n| &n.label)
            .collect::<Vec<_>>()
    );
}

#[test]
fn ch8_metadata_annotation_note_renders_name_values_and_about_edge() {
    let mut files = BTreeMap::new();
    files.insert(
        "ch8_note.sysml".into(),
        r#"package Ch8Notes {
    metadata def Risk {
        attribute totalRisk : Integer;
        attribute likelihood : Integer;
    }
    part def Engine;
    part engine : Engine;
    @Risk about engine {
        totalRisk = 3;
        likelihood = 2;
    }
    metadata m : Risk about engine {
        totalRisk = 4;
    }
}"#
        .into(),
    );
    let graph = SysmlEngine::parse_workspace(&files).graph;
    let (input, meta) = build_layout_input_for_view(
        &graph,
        &ViewScope::AdHocRoot(ElementId::new("Ch8Notes")),
        ViewKind::General,
        LayoutDirection::TopToBottom,
    );

    let anon_node = input
        .nodes
        .iter()
        .find(|n| n.shape == NodeShape::CommentNote && n.label == ": Risk")
        .expect("expected anonymous @Risk CommentNote node with `: Risk` header");
    let anon_meta = &meta[&anon_node.path.canonical_key()];
    assert_eq!(anon_meta.stereotype, "«metadata»");
    assert!(anon_meta.attributes.contains(&"totalRisk = 3".to_string()));
    assert!(anon_meta.attributes.contains(&"likelihood = 2".to_string()));
    assert!(
        anon_node.height >= 64.0,
        "expected multi-line note height >= 64, got {}",
        anon_node.height
    );

    let named_node = input
        .nodes
        .iter()
        .find(|n| n.shape == NodeShape::CommentNote && n.label == "m : Risk")
        .expect("expected named metadata CommentNote node `m : Risk`");
    let named_meta = &meta[&named_node.path.canonical_key()];
    assert_eq!(named_meta.stereotype, "«metadata»");
    assert!(named_meta.attributes.contains(&"totalRisk = 4".to_string()));

    assert!(
        input.edges.iter().any(|e| {
            e.kind == RelationshipKind::Annotation
                && e.source_node == anon_node.path
                && e.target_node
                    .leaf()
                    .is_some_and(|l| l.short_name() == "engine")
        }),
        "expected dashed Annotation edge from anonymous @Risk note to engine; edges={:?}",
        input.edges
    );
}

#[test]
fn ch8_metadata_def_renders_abstract_keywords_and_attribute_compartment() {
    let mut files = BTreeMap::new();
    files.insert(
        "ch8_def.sysml".into(),
        r#"package Ch8Def {
    metadata def kw1;
    metadata def kw2;
    abstract #kw1 #kw2 metadata def Risk {
        attribute totalRisk : Integer;
        attribute likelihood : Integer;
    }
    part engine;
    @Risk about engine {
        totalRisk = 3;
    }
}"#
        .into(),
    );
    let graph = SysmlEngine::parse_workspace(&files).graph;
    let scope = ViewScope::AdHocRoot(ElementId::new("Ch8Def"));
    let (input, meta) = build_layout_input_for_view(
        &graph,
        &scope,
        ViewKind::General,
        LayoutDirection::TopToBottom,
    );

    let risk_node = input
        .nodes
        .iter()
        .find(|n| n.label == "Risk" && n.shape == NodeShape::GenericElement)
        .expect("expected Risk metadata def GenericElement node");
    let risk_meta = &meta[&risk_node.path.canonical_key()];
    assert_eq!(risk_meta.stereotype, "«abstract #kw1 #kw2 metadata def»");
    assert!(risk_meta
        .attributes
        .contains(&"totalRisk : Integer".to_string()));
    assert!(risk_meta
        .attributes
        .contains(&"likelihood : Integer".to_string()));

    let text = super::textual::render_textual_view(&graph, &scope);
    assert!(
        text.contains("#kw1 #kw2 metadata def Ch8Def::Risk"),
        "textual view missing multi-keyword metadata def: {text}"
    );
    assert!(
        text.contains("@Risk about engine"),
        "textual view missing `@Risk about engine`: {text}"
    );
}

#[test]
fn port_direction_explicit_inout_and_conjugated_effective_direction() {
    let mut files = BTreeMap::new();
    files.insert(
        "ports.sysml".into(),
        r#"package PortViewPkg {
    port def PowerPort { out item power; }
    part def Controller {
        inout port bi : PowerPort;
        port supplyIn : ~PowerPort;
        out port supplyOut : PowerPort;
    }
}"#
        .into(),
    );
    let graph = SysmlEngine::parse_workspace(&files).graph;
    let (input, _) = build_layout_input_for_view(
        &graph,
        &ViewScope::AdHocRoot(ElementId::new("PortViewPkg")),
        ViewKind::General,
        LayoutDirection::LeftToRight,
    );
    let ctrl = input
        .nodes
        .iter()
        .find(|n| n.label == "Controller")
        .expect("Controller node");

    let bi = ctrl.ports.iter().find(|p| p.name == "bi").expect("bi port");
    assert_eq!(
        bi.direction.effective_direction(bi.is_conjugated),
        syssur_model::PortDirection::InOut
    );

    let supply_in = ctrl
        .ports
        .iter()
        .find(|p| p.name == "supplyIn")
        .expect("supplyIn port");
    assert!(supply_in.is_conjugated);
    assert_eq!(
        supply_in
            .direction
            .effective_direction(supply_in.is_conjugated),
        syssur_model::PortDirection::In
    );

    let supply_out = ctrl
        .ports
        .iter()
        .find(|p| p.name == "supplyOut")
        .expect("supplyOut port");
    assert_eq!(
        supply_out
            .direction
            .effective_direction(supply_out.is_conjugated),
        syssur_model::PortDirection::Out
    );
}

#[test]
fn resolve_port_usage_finds_inherited_nested_portdef_and_nested_action_ports() {
    let mut files = BTreeMap::new();
    files.insert(
        "resolve.sysml".into(),
        r#"package ResolvePkg {
    port def PowerPort { out item power; }
    port def BusPort {
        in port cmd : ~PowerPort;
        out port pwr : PowerPort;
    }
    part def Controller {
        out port inheritedPwr : PowerPort;
    }
    part def System {
        part ctrl : Controller {
            in port localIn : ~PowerPort;
        }
    }
    action def RootAct {
        action childAct {
            in item req;
            out item resp;
        }
    }
}"#
        .into(),
    );
    let graph = SysmlEngine::parse_workspace(&files).graph;

    let (inherited, inh_owner) =
        super::resolve_port_usage(&graph, "ResolvePkg::System::ctrl", None, "inheritedPwr")
            .expect("inherited port on PartUsage with local ports");
    assert_eq!(inherited.direction, syssur_model::PortDirection::Out);
    assert_eq!(inh_owner.as_deref(), Some("Controller"));

    let (local, local_owner) =
        super::resolve_port_usage(&graph, "ResolvePkg::System::ctrl", None, "localIn")
            .expect("local port on PartUsage");
    assert_eq!(local.direction, syssur_model::PortDirection::In);
    assert_eq!(
        local.explicit_direction,
        Some(syssur_model::PortDirection::In)
    );
    assert_eq!(local_owner.as_deref(), Some("ctrl"));

    let (nested_pd, pd_owner) =
        super::resolve_port_usage(&graph, "ResolvePkg::BusPort", None, "cmd")
            .expect("nested port inside PortDef");
    assert_eq!(nested_pd.direction, syssur_model::PortDirection::In);
    assert_eq!(pd_owner.as_deref(), Some("BusPort"));

    let (act_out, act_owner) = super::resolve_port_usage(
        &graph,
        "ResolvePkg::RootAct/ResolvePkg::RootAct::childAct",
        None,
        "resp",
    )
    .expect("pin on nested ActionNode");
    assert_eq!(act_out.direction, syssur_model::PortDirection::Out);
    assert_eq!(act_owner.as_deref(), Some("childAct"));
}

#[test]
fn table24_view_and_view_def_render_compartments_and_expose_satisfy_edges() {
    let mut files = BTreeMap::new();
    files.insert(
        "views.sysml".into(),
        r#"package Pkg {
    part def Engine;
    viewpoint def SecVP;
    viewpoint secVp : SecVP;
    rendering def CustomRender;
    rendering myRender : CustomRender;

    view def BaseView {
        satisfy secVp;
        filter @SysML::PartDefinition;
        render myRender;
    }

    view engineView : BaseView {
        expose Pkg::Engine;
        filter @SysML::PartUsage;
        render myRender;
        satisfy secVp;
    }
}"#
        .into(),
    );
    let parsed = SysmlEngine::parse_workspace(&files);
    let graph = &parsed.graph;

    let (pkg_input, pkg_meta) = build_layout_input_for_view(
        graph,
        &ViewScope::AdHocRoot(ElementId::new("Pkg")),
        ViewKind::General,
        LayoutDirection::TopToBottom,
    );

    let base_meta = pkg_meta
        .get("Pkg::BaseView")
        .expect("BaseView node must appear in package layout");
    assert!(base_meta.is_def);
    assert_eq!(base_meta.stereotype, "«view def»");
    assert!(base_meta.attributes.contains(&"## viewpoints".to_string()));
    assert!(base_meta.attributes.contains(&"## filters".to_string()));
    assert!(base_meta.attributes.contains(&"## rendering".to_string()));

    let eng_view_meta = pkg_meta
        .get("Pkg::engineView")
        .expect("engineView node must appear in package layout");
    assert!(!eng_view_meta.is_def);
    assert_eq!(eng_view_meta.stereotype, "«view»");
    assert_eq!(eng_view_meta.type_name.as_deref(), Some("BaseView"));
    assert!(eng_view_meta
        .attributes
        .contains(&"## viewpoints".to_string()));
    assert!(eng_view_meta.attributes.contains(&"## exposes".to_string()));
    assert!(eng_view_meta.attributes.contains(&"## filters".to_string()));
    assert!(eng_view_meta
        .attributes
        .contains(&"## rendering".to_string()));

    assert!(
        pkg_input.edges.iter().any(|e| {
            e.kind == RelationshipKind::FeatureTyping
                && e.source_node.leaf().map(|l| l.as_str()) == Some("Pkg::engineView")
                && e.target_node.leaf().map(|l| l.as_str()) == Some("Pkg::BaseView")
        }),
        "expected FeatureTyping edge from engineView -> BaseView, got: {:?}",
        pkg_input.edges
    );
    assert!(
        pkg_input.edges.iter().any(|e| {
            e.kind == RelationshipKind::Expose
                && e.source_node.leaf().map(|l| l.as_str()) == Some("Pkg::engineView")
                && e.target_node.leaf().map(|l| l.as_str()) == Some("Pkg::Engine")
                && e.label.as_deref() == Some("«expose»")
        }),
        "expected «expose» edge from engineView -> Engine, got: {:?}",
        pkg_input.edges
    );
    assert!(
        pkg_input.edges.iter().any(|e| {
            e.kind == RelationshipKind::Satisfy
                && e.source_node.leaf().map(|l| l.as_str()) == Some("Pkg::engineView")
                && e.target_node.leaf().map(|l| l.as_str()) == Some("Pkg::secVp")
        }),
        "expected «satisfy» edge from engineView -> secVp, got: {:?}",
        pkg_input.edges
    );
    assert!(
        pkg_input.edges.iter().any(|e| {
            e.kind == RelationshipKind::Dependency
                && e.source_node.leaf().map(|l| l.as_str()) == Some("Pkg::engineView")
                && e.target_node.leaf().map(|l| l.as_str()) == Some("Pkg::myRender")
                && e.label.as_deref() == Some("«render»")
        }),
        "expected «render» edge from engineView -> myRender, got: {:?}",
        pkg_input.edges
    );

    let (view_input, _) = build_layout_input_for_view(
        graph,
        &ViewScope::SysmlView(ElementId::new("Pkg::engineView")),
        ViewKind::General,
        LayoutDirection::TopToBottom,
    );
    assert!(
        !view_input
            .nodes
            .iter()
            .any(|n| n.path.leaf().map(|l| l.as_str()) == Some("Pkg::engineView")),
        "active SysmlView must not render itself inside its own view"
    );
}

#[test]
fn geometry_view_renders_true_3d_cylinders_cones_spheres_and_vehicle_assembly() {
    use crate::views::geometry::{show_geometry_view, GeometryProjection, GeometryViewState};
    use syssur_model::{identity_rotation_micro, CsgRole, GeometryItem, ShapeKind, Span};

    let src = r#"package VehicleGeomTest {
    private import SI::*;
    private import ShapeItems::*;
    private import SpatialItems::*;
    private import MeasurementReferences::TranslationRotationSequence;
    private import MeasurementReferences::Translation;
    private import MeasurementReferences::Rotation;

    part def Chassis :> SpatialItem {
        item :>> shape = new Box(4800 [mm], 1840 [mm], 1350 [mm]);
    }
    part def Wheel :> SpatialItem {
        item :>> shape : Cylinder {
            :>> radius = 22/2*25.4 + 110 [mm];
            :>> height = 220 [mm];
        }
    }
    part vehicle : SpatialItem {
        attribute datum :>> coordinateFrame { :>> mRefs = (mm, mm, mm); }
        part chassis : Chassis[1] {
            attribute :>> coordinateFrame {
                attribute :>> transformation : TranslationRotationSequence {
                    attribute :>> elements = new Translation((-(shape as Box).length/2, -(shape as Box).width/2, 0)[datum]);
                }
            }
        }
        part leftFrontWheel : Wheel[1] {
            attribute :>> coordinateFrame {
                attribute :>> transformation : TranslationRotationSequence {
                    attribute :>> elements = (new Translation((1670, 720, 80)[datum]), new Rotation((1, 0, 0)[datum], -90['°']));
                }
            }
        }
    }
}"#;
    let mut files = std::collections::BTreeMap::new();
    files.insert("vg.sysml".into(), src.into());
    let mut graph = SysmlEngine::parse_workspace(&files).graph;

    // Also add a Cone and Sphere to exercise all ShapeKind render paths
    graph.geometry_items.insert(
        ElementId::new("VehicleGeomTest::noseCone"),
        GeometryItem {
            id: ElementId::new("VehicleGeomTest::noseCone"),
            owner_id: ElementId::new("VehicleGeomTest::vehicle"),
            name: "noseCone".into(),
            shape_kind: ShapeKind::Cone,
            source_type: "ShapeItems::Cone".into(),
            length_um: None,
            width_um: None,
            height_um: Some(600_000),
            radius_um: Some(250_000),
            position_um: [2_600_000, 0, 500_000],
            rotation_micro: GeometryItem::rotation_from_axis_angle([0.0, 1.0, 0.0], 90.0),
            box_corner_origin: false,
            is_definition_template: false,
            csg_role: CsgRole::Solid,
            raw_dimensions: Default::default(),
            parameters: Default::default(),
            topology: Default::default(),
            span: Span::new("vg.sysml", 0, 10),
        },
    );
    graph.geometry_items.insert(
        ElementId::new("VehicleGeomTest::lidar"),
        GeometryItem {
            id: ElementId::new("VehicleGeomTest::lidar"),
            owner_id: ElementId::new("VehicleGeomTest::vehicle"),
            name: "lidar".into(),
            shape_kind: ShapeKind::Sphere,
            source_type: "ShapeItems::Sphere".into(),
            length_um: None,
            width_um: None,
            height_um: None,
            radius_um: Some(120_000),
            position_um: [0, 0, 1_470_000],
            rotation_micro: identity_rotation_micro(),
            box_corner_origin: false,
            is_definition_template: false,
            csg_role: CsgRole::Solid,
            raw_dimensions: Default::default(),
            parameters: Default::default(),
            topology: Default::default(),
            span: Span::new("vg.sysml", 0, 10),
        },
    );

    let ctx = egui::Context::default();
    let scope = ViewScope::AdHocRoot(ElementId::new("VehicleGeomTest"));
    for (proj, wireframe, show_templates) in [
        (GeometryProjection::Isometric, false, false),
        (GeometryProjection::Isometric, true, false),
        (GeometryProjection::TopXY, false, true),
        (GeometryProjection::FrontXZ, false, false),
        (GeometryProjection::SideYZ, true, true),
    ] {
        let mut state = GeometryViewState {
            projection: proj,
            wireframe,
            show_templates,
            ..GeometryViewState::default()
        };
        let mut shape_count = 0usize;
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = show_geometry_view(ui, &graph, &scope, &mut state);
            });
        });
        out.textures_delta.clear();
        for clipped in &out.shapes {
            if let egui::epaint::Shape::Vec(v) = &clipped.shape {
                shape_count += v.len();
            } else {
                shape_count += 1;
            }
        }
        // True 3D tessellated cylinder + cone + sphere + box emits dozens of polygons/paths
        assert!(
            shape_count > 30,
            "expected rich 3D tessellated shapes for ({proj:?}, wireframe={wireframe}), got {shape_count}"
        );
    }
}

#[test]
fn sequence_view_renders_part_def_pubsub_sequence_and_chronological_order() {
    let src = r#"package ServerSequenceModel {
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
    let mut files = std::collections::BTreeMap::new();
    files.insert("seq.sysml".into(), src.into());
    let graph = SysmlEngine::parse_workspace(&files).graph;

    // Both direct part def root AND enclosing package root render the sequence diagram
    for root in ["ServerSequenceModel::PubSubSequence", "ServerSequenceModel"] {
        let (input, _meta) = build_layout_input_for_view(
            &graph,
            &ViewScope::AdHocRoot(ElementId::new(root)),
            ViewKind::Sequence,
            LayoutDirection::LeftToRight,
        );
        let lifelines: Vec<_> = input
            .nodes
            .iter()
            .filter(|n| n.shape == syssur_layout::NodeShape::Lifeline)
            .collect();
        assert_eq!(lifelines.len(), 3, "expected 3 lifelines for root={root}");

        let layout = syssur_layout::compute_deterministic_layout(&input);
        let msg_y = |lbl: &str| -> f32 {
            layout
                .edges
                .iter()
                .find(|e| e.label.as_deref() == Some(lbl))
                .and_then(|e| e.waypoints.first().map(|p| p.y))
                .unwrap_or_else(|| panic!("missing routed message {lbl} for root={root}"))
        };
        assert!(
            msg_y("subscribe_message") < msg_y("publish_message")
                && msg_y("publish_message") < msg_y("deliver_message"),
            "expected subscribe < publish < deliver chronologically"
        );
    }
}

#[test]
fn sequence_realization_anchors_all_events_on_messages_without_orphan_dots() {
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
    let src_real2 = r#"package ServerSequenceRealization_2 {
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
    let src_out2 = r#"package ServerSequenceOutsideRealization_2 {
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
    let mut files = std::collections::BTreeMap::new();
    files.insert("main.sysml".into(), src_main.into());
    files.insert("real2.sysml".into(), src_real2.into());
    files.insert("out2.sysml".into(), src_out2.into());
    let graph = SysmlEngine::parse_workspace(&files).graph;

    for root in [
        "ServerSequenceRealization_2::realization_2",
        "ServerSequenceOutsideRealization_2::realization_2",
    ] {
        let (input, _meta) = build_layout_input_for_view(
            &graph,
            &ViewScope::AdHocRoot(ElementId::new(root)),
            ViewKind::Sequence,
            LayoutDirection::LeftToRight,
        );
        let layout = syssur_layout::compute_deterministic_layout(&input);
        let msg_ys: Vec<(String, f32)> = layout
            .edges
            .iter()
            .filter_map(|e| {
                let lbl = e.label.clone()?;
                let y = e.waypoints.first()?.y;
                Some((lbl, y))
            })
            .collect();
        let msg_y = |lbl: &str| -> f32 {
            msg_ys
                .iter()
                .find(|(l, _)| l == lbl)
                .map(|(_, y)| *y)
                .unwrap_or_else(|| panic!("missing routed message {lbl} for {root}"))
        };
        let sub_y = msg_y("subscribe_message");
        let pub_y = msg_y("publish_message");
        let del_y = msg_y("deliver_message");
        assert!(
            sub_y < pub_y && pub_y < del_y,
            "{root}: expected subscribe ({sub_y}) < publish ({pub_y}) < deliver ({del_y})"
        );

        let expected_counts = [
            ("producer", 1usize),
            ("server", 3usize),
            ("consumer", 2usize),
        ];
        for (ll_name, expected_ports) in expected_counts {
            let ll = layout
                .nodes
                .values()
                .find(|n| n.shape == syssur_layout::NodeShape::Lifeline && n.label == ll_name)
                .unwrap_or_else(|| panic!("{root}: missing lifeline {ll_name}"));
            assert_eq!(
                ll.ports.len(),
                expected_ports,
                "{root}: unexpected port count on {ll_name}"
            );
            for port in &ll.ports {
                let aligned = msg_ys
                    .iter()
                    .any(|(_, my)| (my - port.anchor.y).abs() < 1.0);
                assert!(
                    aligned,
                    "{root}: orphan event dot {ll_name}.{} at y={} does not match any message row {:?}",
                    port.name, port.anchor.y, msg_ys
                );
            }
        }
    }
}

#[test]
fn table7_occurrences_individuals_timeslices_and_snapshots_extract_and_display() {
    let src = r#"package OccurrenceTest {
    occurrence def Occ {
        attribute a;
        ref occurrence occ1 : Occ;
        occurrence occ2 : Occ;
        item x;
        part y;
        individual snapshot s : Ind;
        timeslice t;
    }

    occurrence occ : Occ {
        occurrence o1 : Occ;
        ref occurrence o2 : Occ;
        item z;
    }

    individual occurrence def Ind {
        snapshot s2;
        timeslice t2;
    }

    individual occurrence ind : Ind, Occ {
        snapshot s3;
        individual timeslice t3 :> ind;
        individual snapshot s4 : Ind;
    }

    occurrence o1 {
        occurrence o2;
    }

    individual def IO1;
    individual item def II1;
    individual part def IP1;

    part def Transport2 {
        timeslice :>> portionOfLife {
            snapshot :>> start {
                :>> elapseTime = 0 [s];
            }
            snapshot :>> done {
                :>> elapseTime = 2 [s];
            }
        }
    }

    item def PwrCmd {
        attribute pwrLevel : ScalarValues::Integer;
    }
}"#;
    let mut files = std::collections::BTreeMap::new();
    files.insert("occ.sysml".into(), src.into());
    let graph = SysmlEngine::parse_workspace(&files).graph;

    // `Occ` has `part y;` but no sequence events/messages -> must NOT be misclassified as Sequence
    assert!(
        graph.sequences.is_empty(),
        "structural occurrence def must not be misclassified as a sequence: {:?}",
        graph.sequences.keys().collect::<Vec<_>>()
    );

    // Full package General view displays all Table 7 elements with nested containment & stereotypes
    let (input, meta) = build_layout_input_for_view(
        &graph,
        &ViewScope::AdHocRoot(ElementId::new("OccurrenceTest")),
        ViewKind::General,
        LayoutDirection::TopToBottom,
    );

    let parent_of = |key: &str| -> Option<String> {
        input
            .nodes
            .iter()
            .find(|n| n.path.canonical_key() == key)
            .and_then(|n| n.parent.as_ref().map(|p| p.canonical_key()))
    };
    let stereo_of = |key: &str| -> String {
        meta.get(key)
            .unwrap_or_else(|| panic!("missing NodeMeta for {key}"))
            .stereotype
            .clone()
    };

    assert_eq!(stereo_of("OccurrenceTest::Occ"), "«occurrence def»");
    assert_eq!(stereo_of("OccurrenceTest::Occ::occ1"), "«ref occurrence»");
    assert_eq!(stereo_of("OccurrenceTest::Occ::occ2"), "«occurrence»");
    assert_eq!(stereo_of("OccurrenceTest::Occ::s"), "«individual snapshot»");
    assert_eq!(stereo_of("OccurrenceTest::Occ::t"), "«timeslice»");
    assert_eq!(
        stereo_of("OccurrenceTest::Ind"),
        "«individual occurrence def»"
    );
    assert_eq!(stereo_of("OccurrenceTest::ind"), "«individual occurrence»");
    assert_eq!(
        stereo_of("OccurrenceTest::ind::t3"),
        "«individual timeslice»"
    );
    assert_eq!(
        stereo_of("OccurrenceTest::ind::s4"),
        "«individual snapshot»"
    );
    assert_eq!(
        stereo_of("OccurrenceTest::IO1"),
        "«individual occurrence def»"
    );
    assert_eq!(stereo_of("OccurrenceTest::II1"), "«individual item def»");
    assert_eq!(stereo_of("OccurrenceTest::IP1"), "«individual part def»");

    // Verify nested containment
    assert_eq!(
        parent_of("OccurrenceTest::Occ::occ1").as_deref(),
        Some("OccurrenceTest::Occ")
    );
    assert_eq!(
        parent_of("OccurrenceTest::Occ::s").as_deref(),
        Some("OccurrenceTest::Occ")
    );
    assert_eq!(
        parent_of("OccurrenceTest::o1::o2").as_deref(),
        Some("OccurrenceTest::o1")
    );
    assert_eq!(
        parent_of("OccurrenceTest::Transport2::portionOfLife").as_deref(),
        Some("OccurrenceTest::Transport2")
    );
    assert_eq!(
        parent_of("OccurrenceTest::Transport2::portionOfLife::start").as_deref(),
        Some("OccurrenceTest::Transport2::portionOfLife")
    );

    // Opening a single occurrence (`ind`) expands its nested snapshots/timeslices and typed-by `Ind`
    let (ind_input, _) = build_layout_input_for_view(
        &graph,
        &ViewScope::AdHocRoot(ElementId::new("OccurrenceTest::ind")),
        ViewKind::General,
        LayoutDirection::TopToBottom,
    );
    let ind_keys: Vec<_> = ind_input
        .nodes
        .iter()
        .map(|n| n.path.canonical_key())
        .collect();
    assert!(ind_keys.contains(&"OccurrenceTest::ind".to_string()));
    assert!(ind_keys.contains(&"OccurrenceTest::ind::s3".to_string()));
    assert!(ind_keys.contains(&"OccurrenceTest::ind::t3".to_string()));
    assert!(ind_keys.contains(&"OccurrenceTest::ind::s4".to_string()));
    assert!(ind_keys.contains(&"OccurrenceTest::Ind".to_string()));

    // Verify SVG export renders dashed border for referential `ref occurrence occ1`
    let scene = syssur_export::build_scene_for_scope(
        &graph,
        &ViewScope::AdHocRoot(ElementId::new("OccurrenceTest::Occ")),
        ViewKind::General,
        LayoutDirection::TopToBottom,
        "Occ",
    );
    let svg = syssur_export::export_svg(&scene, &syssur_export::SvgOptions::default());
    assert!(
        svg.contains("stroke-dasharray=\"5,3\""),
        "expected dashed border for ref occurrence occ1 in SVG"
    );

    // Item def `PwrCmd` displays its attributes compartment, and anonymous redefinitions
    // render as `:>> portionOfLife` / `:>> start` / `:>> done` (never `start :> start`)
    let pwr_meta = meta.get("OccurrenceTest::PwrCmd").expect("PwrCmd NodeMeta");
    assert!(
        pwr_meta.attributes.iter().any(|a| a.contains("pwrLevel")),
        "expected pwrLevel attribute on item def PwrCmd, got: {:?}",
        pwr_meta.attributes
    );
    let t2_scene = syssur_export::build_scene_for_scope(
        &graph,
        &ViewScope::AdHocRoot(ElementId::new("OccurrenceTest::Transport2")),
        ViewKind::General,
        LayoutDirection::TopToBottom,
        "Transport2",
    );
    let t2_svg = syssur_export::export_svg(&t2_scene, &syssur_export::SvgOptions::default());
    assert!(
        t2_svg.contains(":&gt;&gt; portionOfLife")
            && t2_svg.contains(":&gt;&gt; start")
            && t2_svg.contains(":&gt;&gt; done"),
        "expected `:>>` anonymous redefinition titles in SVG, got:\n{t2_svg}"
    );
    assert!(
        !t2_svg.contains("start :&gt; start")
            && !t2_svg.contains("portionOfLife :&gt; portionOfLife"),
        "anonymous redefinitions must not duplicate name as `x :> x`"
    );
}

#[test]
fn action_test_a2_bindings_pins_and_send_flows_render_per_table11() {
    let src = r#"
package ActionTest {
    action def A { in x; }

    action a: A {
        first start;
        action b { in y = x; }
        bind x = b.y;
    }

    attribute def S;

    action a1 {
        first start;
        then send new S() to b;
    }

    action a2 {
        in s : S;
        action aa {
            out part target;
        }
        flow aa.target to snd.receiver;
        action snd send {
            in :>> payload = s;
        }
        action snd2 send via this to aa.target;
        bind s = snd2.payload;
    }

    action b {
        attribute f : ScalarValues::Boolean;
        ref action a : A;
    }
}
"#;
    let mut files = std::collections::BTreeMap::new();
    files.insert("ActionTest.sysml".into(), src.into());
    let graph = SysmlEngine::parse_workspace(&files).graph;

    // 1. Inspect `action a2` in ActionFlow view
    let (input, meta) = build_layout_input_for_view(
        &graph,
        &ViewScope::AdHocRoot(ElementId::new("ActionTest::a2")),
        ViewKind::ActionFlow,
        LayoutDirection::TopToBottom,
    );
    let node_by_label = |lbl: &str| {
        input
            .nodes
            .iter()
            .find(|n| n.label == lbl)
            .unwrap_or_else(|| panic!("missing action node `{lbl}`"))
    };
    let a2 = node_by_label("a2");
    let aa = node_by_label("aa");
    let snd = node_by_label("snd");
    let snd2 = node_by_label("snd2");

    assert!(
        a2.header_height > 0.0,
        "compound action a2 needs header_height"
    );
    assert!(a2.ports.iter().any(|p| p.name == "s"));
    assert!(aa.ports.iter().any(|p| p.name == "target"));
    assert!(
        snd.ports.iter().any(|p| p.name == "payload")
            && snd.ports.iter().any(|p| p.name == "receiver"),
        "expected payload and receiver pins on snd, got: {:?}",
        snd.ports
    );
    assert!(
        snd2.ports.iter().any(|p| p.name == "payload")
            && snd2.ports.iter().any(|p| p.name == "receiver"),
        "expected payload and receiver pins on snd2, got: {:?}",
        snd2.ports
    );

    // No bogus `"send signal"` text on snd or snd2
    let snd_meta = &meta[&snd.path.canonical_key()];
    assert!(
        snd_meta
            .attributes
            .iter()
            .all(|a| !a.contains("send signal")),
        "snd should not display bogus `send signal`: {:?}",
        snd_meta.attributes
    );
    let snd2_meta = &meta[&snd2.path.canonical_key()];
    assert!(
        snd2_meta
            .attributes
            .iter()
            .any(|a| a == "send via this to aa.target"),
        "expected `send via this to aa.target` detail on snd2, got: {:?}",
        snd2_meta.attributes
    );

    // Edges inside a2:
    // - flow aa.target -> snd.receiver
    // - bind a2.s = snd.payload (from `in :>> payload = s;`)
    // - bind a2.s = snd2.payload (from `bind s = snd2.payload;`)
    // - bind aa.target = snd2.receiver (from `send via this to aa.target;`)
    let has_edge = |src_lbl: &str,
                    src_port: &str,
                    dst_lbl: &str,
                    dst_port: &str,
                    kind: RelationshipKind,
                    expected_lbl: Option<&str>| {
        input.edges.iter().any(|e| {
            let s_ok = e.source_node.leaf().map(|id| id.short_name()) == Some(src_lbl)
                && e.source_port.as_deref() == Some(src_port);
            let d_ok = e.target_node.leaf().map(|id| id.short_name()) == Some(dst_lbl)
                && e.target_port.as_deref() == Some(dst_port);
            let lbl_ok = expected_lbl.is_none_or(|l| e.label.as_deref() == Some(l));
            s_ok && d_ok && e.kind == kind && lbl_ok
        })
    };
    assert!(
        has_edge(
            "aa",
            "target",
            "snd",
            "receiver",
            RelationshipKind::Flow,
            None
        ),
        "missing flow aa.target -> snd.receiver; edges: {:?}",
        input.edges
    );
    assert!(
        has_edge(
            "a2",
            "s",
            "snd",
            "payload",
            RelationshipKind::Binding,
            Some("="),
        ),
        "missing binding a2.s = snd.payload; edges: {:?}",
        input.edges
    );
    assert!(
        has_edge(
            "a2",
            "s",
            "snd2",
            "payload",
            RelationshipKind::Binding,
            Some("="),
        ),
        "missing binding a2.s = snd2.payload; edges: {:?}",
        input.edges
    );
    assert!(
        has_edge(
            "aa",
            "target",
            "snd2",
            "receiver",
            RelationshipKind::Binding,
            Some("="),
        ),
        "missing binding aa.target = snd2.receiver; edges: {:?}",
        input.edges
    );

    // Full layout + SVG rendering for a2
    let scene = syssur_export::build_scene_for_scope(
        &graph,
        &ViewScope::AdHocRoot(ElementId::new("ActionTest::a2")),
        ViewKind::ActionFlow,
        LayoutDirection::TopToBottom,
        "a2",
    );
    assert_eq!(scene.layout.edges.len(), 4, "expected 4 routed edges in a2");
    let a2_rect = scene.layout.nodes[&a2.path.canonical_key()].rect;
    for edge in &scene.layout.edges {
        assert!(
            edge.waypoints.len() >= 2,
            "edge {} must have waypoints",
            edge.id
        );
        if edge.kind == RelationshipKind::Binding {
            assert_eq!(edge.label.as_deref(), Some("="));
            // Parent-to-child binding from a2.s must route inward (never left of a2's left border)
            if edge.waypoints[0].x <= a2_rect.x + 1.0 {
                assert!(
                    edge.waypoints[1].x >= a2_rect.x - 0.5,
                    "delegation binding from a2.s should stub inward, got waypoints: {:?}",
                    edge.waypoints
                );
            }
        }
    }
    let svg = syssur_export::export_svg(&scene, &syssur_export::SvgOptions::default());
    assert!(
        svg.contains(">=</text>"),
        "expected Table 11 `=` binding label in SVG"
    );
    assert!(
        !svg.contains("send signal"),
        "SVG must not contain bogus `send signal`"
    );

    // 2. Inspect `action a : A`: inherits `x` and deduplicates `in y = x;` + `bind x = b.y;`
    let (a_input, _) = build_layout_input_for_view(
        &graph,
        &ViewScope::AdHocRoot(ElementId::new("ActionTest::a")),
        ViewKind::ActionFlow,
        LayoutDirection::TopToBottom,
    );
    let a_node = a_input
        .nodes
        .iter()
        .find(|n| n.label == "a")
        .expect("missing node a");
    assert!(
        a_node.ports.iter().any(|p| p.name == "x"),
        "action a : A must inherit pin `x` from A"
    );
    let a_bindings: Vec<_> = a_input
        .edges
        .iter()
        .filter(|e| e.kind == RelationshipKind::Binding)
        .collect();
    assert_eq!(
        a_bindings.len(),
        1,
        "expected exactly 1 deduplicated binding in action a, got: {:?}",
        a_bindings
    );
    assert_eq!(a_bindings[0].label.as_deref(), Some("="));
    assert_eq!(a_bindings[0].source_port.as_deref(), Some("x"));
    assert_eq!(a_bindings[0].target_port.as_deref(), Some("y"));

    // 3. Inspect `action a1`: `send new S() to b` must NOT synthesize a bogus pin `b` on `a1`
    let (a1_input, _) = build_layout_input_for_view(
        &graph,
        &ViewScope::AdHocRoot(ElementId::new("ActionTest::a1")),
        ViewKind::ActionFlow,
        LayoutDirection::TopToBottom,
    );
    let a1_node = a1_input
        .nodes
        .iter()
        .find(|n| n.label == "a1")
        .expect("missing node a1");
    assert!(
        !a1_node.ports.iter().any(|p| p.name == "b"),
        "a1 must not synthesize a fake pin `b` for external target"
    );
}

#[test]
fn allocation_test_renders_table13_arrows_compartments_and_deduplicated_parts() {
    let src = r#"
package AllocationTest {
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
        allocate l.component to assembly.element;
    }

    allocation def A;

    allocation def Logical_to_Physical :> A {
        end logical : Logical;
        end physical : Physical;
    }

    allocation allocation1 : Logical_to_Physical allocate l to p;
    allocation allocation2 : Logical_to_Physical allocate (
        logical ::> l,
        physical ::> p
    );

    allocate l.component to p.assembly.element;
}
"#;
    let mut files = std::collections::BTreeMap::new();
    files.insert("AllocationTest.sysml".into(), src.into());
    let graph = SysmlEngine::parse_workspace(&files).graph;

    // 1. All 4 allocations extracted (including the one inside `part p`)
    let alloc_conns: Vec<_> = graph
        .connections
        .iter()
        .filter(|c| c.kind == RelationshipKind::Allocate)
        .collect();
    assert_eq!(
        alloc_conns.len(),
        4,
        "expected 4 Allocate edges (p inner allocate, allocation1, allocation2, top-level allocate), got: {:?}",
        alloc_conns
    );

    // 2. Package General view:
    //    - `p` has single deduplicated `assembly` -> `element` (no duplicate inherited + redefined!)
    //    - dashed open-V `«allocate»` edges for l -> p (allocation1, allocation2) AND l.component -> p.assembly.element
    //    - `allocation def A` and `allocation def Logical_to_Physical :> A` with `end` features
    //    - no redundant floating boxes for allocation1 / allocation2 when rendered as arrows
    let (pkg_input, pkg_meta) = build_layout_input_for_view(
        &graph,
        &ViewScope::AdHocRoot(ElementId::new("AllocationTest")),
        ViewKind::General,
        LayoutDirection::TopToBottom,
    );
    let p_assemblies: Vec<_> = pkg_input
        .nodes
        .iter()
        .filter(|n| {
            n.label == "assembly" && n.path.canonical_key().starts_with("AllocationTest::p/")
        })
        .collect();
    assert_eq!(
        p_assemblies.len(),
        1,
        "redefined `part :>> assembly` inside `part p` must not duplicate `assembly`, got: {:?}",
        p_assemblies
    );
    let p_elements: Vec<_> = pkg_input
        .nodes
        .iter()
        .filter(|n| {
            n.label == "element" && n.path.canonical_key().starts_with("AllocationTest::p/")
        })
        .collect();
    assert_eq!(
        p_elements.len(),
        1,
        "redefined `part :>> element` inside `p::assembly` must not duplicate `element`, got: {:?}",
        p_elements
    );

    let alloc_edges: Vec<_> = pkg_input
        .edges
        .iter()
        .filter(|e| e.kind == RelationshipKind::Allocate)
        .collect();
    assert_eq!(
        alloc_edges.len(),
        4,
        "expected 4 resolved Allocate edges in AllocationTest General view, got: {:?}",
        alloc_edges
    );
    assert!(
        alloc_edges.iter().any(|e| {
            e.source_node.canonical_key() == "AllocationTest::l"
                && e.target_node.canonical_key() == "AllocationTest::p"
                && e.label.as_deref() == Some("«allocate» allocation1 : Logical_to_Physical")
        }),
        "missing allocation1 dashed arrow; got: {:?}",
        alloc_edges
    );
    assert!(
        alloc_edges.iter().any(|e| {
            e.source_node.canonical_key() == "AllocationTest::l"
                && e.target_node.canonical_key() == "AllocationTest::p"
                && e.label.as_deref() == Some("«allocate» allocation2 : Logical_to_Physical")
        }),
        "missing allocation2 dashed arrow; got: {:?}",
        alloc_edges
    );
    assert!(
        alloc_edges.iter().any(|e| {
            e.source_node
                .canonical_key()
                .ends_with("AllocationTest::l::component")
                && e.target_node
                    .canonical_key()
                    .ends_with("AllocationTest::p::assembly::element")
                && e.source_port.is_none()
                && e.target_port.is_none()
                && e.label.as_deref() == Some("«allocate»")
        }),
        "missing nested part allocation l.component -> p.assembly.element; got: {:?}",
        alloc_edges
    );
    assert!(
        !pkg_input.nodes.iter().any(|n| n.label == "allocation1" || n.label == "allocation2"),
        "binary allocation usages already shown as arrows should not render duplicate floating boxes"
    );
    let l2p_meta = pkg_meta
        .get("AllocationTest::Logical_to_Physical")
        .expect("Logical_to_Physical allocation def must exist");
    assert_eq!(l2p_meta.stereotype, "«allocation def»");
    assert!(
        l2p_meta.attributes.iter().any(|a| a.contains("logical"))
            && l2p_meta.attributes.iter().any(|a| a.contains("physical")),
        "expected end features on Logical_to_Physical, got: {:?}",
        l2p_meta.attributes
    );

    // SVG renders solid lines (no `stroke-dasharray`) and `«allocate»` labels per Clause 7.15.1
    let scene = syssur_export::build_scene_for_scope(
        &graph,
        &ViewScope::AdHocRoot(ElementId::new("AllocationTest")),
        ViewKind::General,
        LayoutDirection::TopToBottom,
        "AllocationTest",
    );
    let svg = syssur_export::export_svg(&scene, &syssur_export::SvgOptions::default());
    assert!(
        !svg.contains("stroke-dasharray=\"6 4\"") && svg.contains("«allocate»"),
        "expected Clause 7.15.1 solid «allocate» arrows in SVG"
    );

    // 3. Single-part view (`root p`, Interconnection): deduplicated `assembly`/`element`
    //    plus Table 13 `allocatedFrom` compartment entries
    let (p_input, p_meta) = build_layout_input_for_view(
        &graph,
        &ViewScope::AdHocRoot(ElementId::new("AllocationTest::p")),
        ViewKind::Interconnection,
        LayoutDirection::LeftToRight,
    );
    assert_eq!(
        p_input
            .nodes
            .iter()
            .filter(|n| n.label == "assembly")
            .count(),
        1,
        "root p must have exactly 1 `assembly`, got: {:?}",
        p_input.nodes
    );
    assert_eq!(
        p_input
            .nodes
            .iter()
            .filter(|n| n.label == "element")
            .count(),
        1,
        "root p must have exactly 1 `element`, got: {:?}",
        p_input.nodes
    );
    let elem_node = p_input
        .nodes
        .iter()
        .find(|n| n.label == "element")
        .expect("element node in root p");
    let elem_meta = &p_meta[&elem_node.path.canonical_key()];
    assert!(
        elem_meta
            .attributes
            .iter()
            .any(|a| a == "allocatedFrom l.component"),
        "expected `allocatedFrom l.component` on element in isolated root p view, got: {:?}",
        elem_meta.attributes
    );

    // 4. Clicking `allocation1` in Explorer opens focused allocation view with l -> p arrow
    let (a1_input, _) = build_layout_input_for_view(
        &graph,
        &ViewScope::AdHocRoot(ElementId::new("AllocationTest::allocation1")),
        ViewKind::General,
        LayoutDirection::TopToBottom,
    );
    assert!(
        a1_input
            .edges
            .iter()
            .any(|e| e.kind == RelationshipKind::Allocate),
        "opening allocation1 as AdHocRoot should render its dashed «allocate» arrow"
    );
}
