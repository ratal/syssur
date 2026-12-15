//! Built-in project presets (Rover System, Doorbell System tutorial, Blank Project)
//! and cross-platform `.sysml` Import/Export workflows (native `rfd` file pickers on Desktop,
//! Blob download + paste/upload modal on Browser/WASM).

use crate::i18n::{tr, Locale, TextKey};
use egui::{RichText, ScrollArea, TextEdit};
use std::collections::BTreeMap;
#[cfg(not(target_arch = "wasm32"))]
use syssur_lang::interchange::import_kpar;
use syssur_lang::interchange::{
    export_compact_json, export_full_json, export_json_ld, export_kpar, export_rdf_turtle,
    export_xmi, import_interchange_json,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectPreset {
    RoverSystem,
    DoorbellSystem,
    AutomotiveAebSafety,
    ConnectedVehicleTara,
    VehicleProductLine,
    AutosarVehicleEcu,
    EvThermalCruiseSil,
    BlankProject,
}

impl ProjectPreset {
    pub fn files(self) -> (&'static str, Vec<(&'static str, &'static str)>) {
        match self {
            Self::RoverSystem => (
                "rover-system",
                vec![
                    (
                        "power.sysml",
                        include_str!("../../../examples/rover-system/power.sysml"),
                    ),
                    (
                        "chassis.sysml",
                        include_str!("../../../examples/rover-system/chassis.sysml"),
                    ),
                    (
                        "vehicle.sysml",
                        include_str!("../../../examples/rover-system/vehicle.sysml"),
                    ),
                    (
                        "views.sysml",
                        include_str!("../../../examples/rover-system/views.sysml"),
                    ),
                ],
            ),
            Self::DoorbellSystem => (
                "doorbell-system",
                vec![
                    (
                        "structure.sysml",
                        include_str!("../../../examples/doorbell-system/structure.sysml"),
                    ),
                    (
                        "behavior.sysml",
                        include_str!("../../../examples/doorbell-system/behavior.sysml"),
                    ),
                    (
                        "requirements.sysml",
                        include_str!("../../../examples/doorbell-system/requirements.sysml"),
                    ),
                ],
            ),
            Self::AutomotiveAebSafety => (
                "automotive-aeb-safety",
                vec![
                    (
                        "aeb_safety.sysml",
                        r#"package AebArchitecture {
    private import ScalarValues::*;
    private import AutomotiveSafety::ISO26262::*;

    port def PerceptionFramePort;
    port def TorqueCommandPort;

    action def SenseRadarTargets;
    action def SenseCameraTargets;
    action def FuseAndVote;
    action def ApplyHydraulicBrake;

    part def RadarChannel {
        @Asil {
            level = ASIL::ASIL_B;
            decomposedFrom = ASIL::ASIL_D;
        }
        port targetOut : PerceptionFramePort;
        perform action senseRadarTargets : SenseRadarTargets {
            @FailureMode {
                mode = "False ghost radar target detection";
                category = FailureModeCategory::ErroneousOutput;
                cause = "Multipath radar clutter or ADC bit-flip";
                localEffect = "Spurious target frame sent to fusion voter";
                systemEffect = "Unintended AEB activation if optical channel agrees";
                detection = "Range-rate plausibility & CRC-16";
                severity = 9;
                occurrenceRating = 3;
                detectionRating = 3;
                fitRate = 85.0;
                diagnosticCoverage = 0.90;
                relatedHazard = "HE-01";
            }
        }
    }

    part def CameraChannel {
        @Asil {
            level = ASIL::ASIL_B;
            decomposedFrom = ASIL::ASIL_D;
        }
        port targetOut : PerceptionFramePort;
        perform action senseCameraTargets : SenseCameraTargets {
            @FailureMode {
                mode = "Misclassified obstacle on highway";
                category = FailureModeCategory::ErroneousOutput;
                cause = "Optical glare or CNN classifier false positive";
                localEffect = "Erroneous bounding box sent to fusion voter";
                systemEffect = "Unintended AEB activation if radar channel agrees";
                detection = "Watchdog frame freeze & temporal plausibility";
                severity = 9;
                occurrenceRating = 3;
                detectionRating = 3;
                fitRate = 95.0;
                diagnosticCoverage = 0.90;
                relatedHazard = "HE-01";
            }
        }
    }

    part def AebController {
        @Asil { level = ASIL::ASIL_D; }
        port radarIn : ~PerceptionFramePort;
        port cameraIn : ~PerceptionFramePort;
        port brakeCmd : TorqueCommandPort;
        perform action fuseAndVote : FuseAndVote {
            @FailureMode {
                mode = "Spurious brake torque arbitration";
                category = FailureModeCategory::UnintendedActivation;
                cause = "Lockstep CPU voting error or ALU transient";
                localEffect = "Uncommanded deceleration request on TorqueCommandPort";
                systemEffect = "Sudden unintended braking on highway (HE-01)";
                detection = "Dual-core lockstep & E2E CAN CRC monitor";
                severity = 10;
                occurrenceRating = 2;
                detectionRating = 2;
                fitRate = 200.0;
                diagnosticCoverage = 0.99;
                relatedHazard = "HE-01";
            }
        }
    }

    part def EscBrakeActuator {
        @Asil { level = ASIL::ASIL_D; }
        port cmdIn : ~TorqueCommandPort;
        perform action applyHydraulicBrake : ApplyHydraulicBrake {
            @FailureMode {
                mode = "Uncommanded solenoid valve pressure buildup";
                category = FailureModeCategory::UnintendedActivation;
                cause = "Valve driver FET short-to-battery";
                localEffect = "Hydraulic pressure applied without controller command";
                systemEffect = "Unintended vehicle deceleration (HE-01)";
                detection = "Current sense feedback & redundant shutoff FET";
                severity = 10;
                occurrenceRating = 2;
                detectionRating = 2;
                fitRate = 150.0;
                diagnosticCoverage = 0.985;
                relatedHazard = "HE-01";
            }
        }
    }

    part def AebSystem :> ItemDefinition {
        attribute :>> itemVersion = "2.1";
        attribute :>> boundarySummary = "Radar + Camera perception, AEB fusion controller, ESC hydraulic actuation";

        part radar : RadarChannel {
            @AsilDecomposition {
                original = ASIL::ASIL_D;
                partA = ASIL::ASIL_B;
                partB = ASIL::ASIL_B;
                elementA = "radar";
                elementB = "camera";
                independent = true;
                rationale = "Diverse radar/optical sensing channels";
            }
        }
        part camera : CameraChannel;
        part controller : AebController;
        part actuator : EscBrakeActuator;

        connect radar.targetOut to controller.radarIn;
        connect camera.targetOut to controller.cameraIn;
        connect controller.brakeCmd to actuator.cmdIn;
    }

    part aebSystem : AebSystem;
}

package AebSafetyHARA {
    private import AutomotiveSafety::ISO26262::*;
    private import SI::s;

    #malfunction occurrence mUnintendedBraking : MalfunctioningBehavior {
        attribute :>> failureMode = FailureModeCategory::UnintendedActivation;
        attribute :>> affectedFunction = "AEB Emergency Braking";
    }

    #malfunction occurrence mLossOfBraking : MalfunctioningBehavior {
        attribute :>> failureMode = FailureModeCategory::LossOfFunction;
        attribute :>> affectedFunction = "AEB Collision Mitigation";
    }

    #malfunction occurrence mDelayedBraking : MalfunctioningBehavior {
        attribute :>> failureMode = FailureModeCategory::DelayedResponse;
        attribute :>> affectedFunction = "AEB Pre-Fill Alert";
    }

    #malfunction occurrence mFalseWarningChime : MalfunctioningBehavior {
        attribute :>> failureMode = FailureModeCategory::ErroneousOutput;
        attribute :>> affectedFunction = "FCW Audible Chime";
    }

    occurrence sitHighwayCruise : OperationalSituation {
        attribute :>> drivingScenario = "Highway driving > 100 km/h with close following traffic";
        attribute :>> exposure = Exposure::E4;
    }

    occurrence sitUrbanPedestrian : OperationalSituation {
        attribute :>> drivingScenario = "Urban crossing 40 km/h with crossing pedestrian";
        attribute :>> exposure = Exposure::E3;
    }

    occurrence sitCityTraffic : OperationalSituation {
        attribute :>> drivingScenario = "Dense urban stop-and-go 30 km/h";
        attribute :>> exposure = Exposure::E3;
    }

    #hazardousEvent occurrence <'HE-01'> heUnintendedHighwayBrake : HazardousEvent {
        @Asil { level = ASIL::ASIL_D; }
        ref :>> malfunction = mUnintendedBraking;
        ref :>> situation = sitHighwayCruise;
        attribute :>> severity = Severity::S3;
        attribute :>> exposure = Exposure::E4;
        attribute :>> controllability = Controllability::C3;
        attribute :>> asil = ASIL::ASIL_D;
    }

    #hazardousEvent occurrence <'HE-02'> heMissedPedestrianStop : HazardousEvent {
        @Asil { level = ASIL::ASIL_C; }
        ref :>> malfunction = mLossOfBraking;
        ref :>> situation = sitUrbanPedestrian;
        attribute :>> severity = Severity::S3;
        attribute :>> exposure = Exposure::E3;
        attribute :>> controllability = Controllability::C3;
        attribute :>> asil = ASIL::ASIL_C;
    }

    #hazardousEvent occurrence <'HE-03'> heDelayedCityBrake : HazardousEvent {
        @Asil { level = ASIL::ASIL_B; }
        ref :>> malfunction = mDelayedBraking;
        ref :>> situation = sitCityTraffic;
        attribute :>> severity = Severity::S2;
        attribute :>> exposure = Exposure::E3;
        attribute :>> controllability = Controllability::C3;
        attribute :>> asil = ASIL::ASIL_B;
    }

    #hazardousEvent occurrence <'HE-04'> heNuisanceWarningChime : HazardousEvent {
        @Asil { level = ASIL::QM; }
        ref :>> malfunction = mFalseWarningChime;
        ref :>> situation = sitCityTraffic;
        attribute :>> severity = Severity::S0;
        attribute :>> exposure = Exposure::E3;
        attribute :>> controllability = Controllability::C1;
        attribute :>> asil = ASIL::QM;
    }

    #safetyGoal requirement <'SG-01'> preventUnintendedDeceleration : SafetyGoal {
        @Asil { level = ASIL::ASIL_D; }
        attribute :>> asil = ASIL::ASIL_D;
        attribute :>> ftti = 0.04 [s];
        attribute :>> safeState = "Inhibit AEB torque request and illuminate MIL";
        attribute :>> mitigatedHazard = "HE-01";
    }

    #safetyGoal requirement <'SG-02'> guaranteeEmergencyDeceleration : SafetyGoal {
        @Asil { level = ASIL::ASIL_C; }
        attribute :>> asil = ASIL::ASIL_C;
        attribute :>> ftti = 0.08 [s];
        attribute :>> safeState = "Latch degraded single-channel braking and alert driver";
        attribute :>> mitigatedHazard = "HE-02";
    }

    #safetyGoal requirement <'SG-03'> boundBrakeLatency : SafetyGoal {
        @Asil { level = ASIL::ASIL_B; }
        attribute :>> asil = ASIL::ASIL_B;
        attribute :>> ftti = 0.12 [s];
        attribute :>> safeState = "Fall back to baseline hydraulic assist";
        attribute :>> mitigatedHazard = "HE-03";
    }

    #fsr requirement <'FSR-01'> dualSensorVoting : FunctionalSafetyRequirement {
        @Asil { level = ASIL::ASIL_D; }
        attribute :>> asil = ASIL::ASIL_D;
        attribute :>> allocatedFunction = "AebController::vote";
        attribute :>> parentGoal = "SG-01";
    }

    #tsr requirement <'TSR-01a'> radarPlausibilityCheck : TechnicalSafetyRequirement {
        @Asil {
            level = ASIL::ASIL_B;
            decomposedFrom = ASIL::ASIL_D;
        }
        attribute :>> asil = ASIL::ASIL_B;
        attribute :>> decomposedFrom = ASIL::ASIL_D;
        attribute :>> allocatedElement = "RadarChannel";
        attribute :>> parentFsr = "FSR-01";
    }

    #tsr requirement <'TSR-01b'> cameraPlausibilityCheck : TechnicalSafetyRequirement {
        @Asil {
            level = ASIL::ASIL_B;
            decomposedFrom = ASIL::ASIL_D;
        }
        attribute :>> asil = ASIL::ASIL_B;
        attribute :>> decomposedFrom = ASIL::ASIL_D;
        attribute :>> allocatedElement = "CameraChannel";
        attribute :>> parentFsr = "FSR-01";
    }
}
"#,
                    ),
                    (
                        "views.sysml",
                        r#"package AebViews {
    import StandardViewDefinitions::*;
    import AebArchitecture::*;
    import AebSafetyHARA::*;

    view architecture : InterconnectionView {
        expose AebArchitecture::aebSystem::**;
    }

    view safetyTrace : GeneralView {
        expose AebSafetyHARA::**;
    }
}
"#,
                    ),
                ],
            ),
            Self::ConnectedVehicleTara => (
                "connected-vehicle-tara",
                vec![
                    (
                        "cyber_tara.sysml",
                        r#"package ConnectedCyberArchitecture {
    private import ScalarValues::*;
    private import AutomotiveSafety::ISO26262::*;
    private import AutomotiveCybersecurity::ISO21434::*;

    port def TelematicsPort;
    port def CanFdPort;
    port def BrakeCmdPort;

    part def TelematicsControlUnit {
        @Asset {
            assetName = "tcu";
            properties = "Confidentiality, Authenticity";
            entryPoint = true;
        }
        @AttackVector {
            cweId = "CWE-287";
            elapsedTime = ElapsedTime::LessThanOneWeek;
            expertise = ExpertiseLevel::Proficient;
            knowledge = KnowledgeLevel::Restricted;
            windowOfOpportunity = WindowOfOpportunity::Unlimited;
            equipment = EquipmentLevel::Standard;
            mitigatedBy = "mTLS Cellular APN Authentication";
            description = "Spoof diagnostic cellular session via unauthenticated modem";
        }
        port cellularOut : TelematicsPort;
    }

    part def CentralGateway {
        @Asset {
            assetName = "gateway";
            properties = "Integrity, Authenticity, Authorization";
        }
        @CyberControl {
            mechanism = "HSM SecOC + Stateful CAN Firewall";
            mitigatedCwe = "CWE-345";
            uneceR155 = UneceR155Category::ExternalConnectivity_4_3_5;
            riskReduction = 2;
        }
        @AttackVector {
            cweId = "CWE-345";
            elapsedTime = ElapsedTime::LessThanOneMonth;
            expertise = ExpertiseLevel::Expert;
            knowledge = KnowledgeLevel::Confidential;
            windowOfOpportunity = WindowOfOpportunity::Moderate;
            equipment = EquipmentLevel::Specialized;
            mitigatedBy = "ECDSA Signed OTA Image";
            description = "Bypass gateway firmware signature verification";
        }
        port wanIn : ~TelematicsPort;
        port chassisOut : CanFdPort;
    }

    part def BrakeActuationEcu {
        @Asil { level = ASIL::ASIL_D; }
        @Asset {
            assetName = "brakeEcu";
            properties = "Integrity, Availability";
            linkedSafetyItem = "HE-CV-01";
        }
        @AttackVector {
            cweId = "CWE-345";
            elapsedTime = ElapsedTime::LessThanOneWeek;
            expertise = ExpertiseLevel::Proficient;
            knowledge = KnowledgeLevel::Confidential;
            windowOfOpportunity = WindowOfOpportunity::Easy;
            equipment = EquipmentLevel::Specialized;
            mitigatedBy = "AUTOSAR SecOC MAC Verification";
            description = "Inject forged emergency deceleration CAN-FD frames";
        }
        port canIn : ~CanFdPort;
        port cmdOut : BrakeCmdPort;
    }

    part def ConnectedVehicleSystem {
        part tcu : TelematicsControlUnit;
        part gateway : CentralGateway;
        part brakeEcu : BrakeActuationEcu;

        connect tcu.cellularOut to gateway.wanIn;
        connect gateway.chassisOut to brakeEcu.canIn;
    }

    part connectedVehicle : ConnectedVehicleSystem;
}

package ConnectedVehicleSecurityAndSafety {
    private import AutomotiveSafety::ISO26262::*;
    private import AutomotiveCybersecurity::ISO21434::*;

    #malfunction occurrence mSpoofedBrakeReq : MalfunctioningBehavior {
        attribute :>> failureMode = FailureModeCategory::UnintendedActivation;
        attribute :>> affectedFunction = "Remote / CAN Brake Command";
    }

    occurrence sitHighwayConnected : OperationalSituation {
        attribute :>> drivingScenario = "Connected highway cruise with active telematics";
        attribute :>> exposure = Exposure::E4;
    }

    #hazardousEvent occurrence <'HE-CV-01'> heRemoteBrakeSpoof : HazardousEvent {
        @Asil { level = ASIL::ASIL_D; }
        ref :>> malfunction = mSpoofedBrakeReq;
        ref :>> situation = sitHighwayConnected;
        attribute :>> severity = Severity::S3;
        attribute :>> exposure = Exposure::E4;
        attribute :>> controllability = Controllability::C3;
        attribute :>> asil = ASIL::ASIL_D;
    }

    #safetyGoal requirement <'SG-CV-01'> preventUnauthorizedBrakeCmd : SafetyGoal {
        @Asil { level = ASIL::ASIL_D; }
        attribute :>> asil = ASIL::ASIL_D;
        attribute :>> ftti = 0.03;
        attribute :>> safeState = "Reject unauthenticated CAN frames and inhibit torque";
        attribute :>> mitigatedHazard = "HE-CV-01";
    }

    #damageScenario occurrence <'DS-01'> dsSpoofedCanBrake : DamageScenario {
        attribute :>> targetAsset = "brakeEcu";
        attribute :>> compromisedProperty = CyberProperty::Integrity;
        attribute :>> safetyImpact = ImpactLevel::Severe;
        attribute :>> operationalImpact = ImpactLevel::Major;
        attribute :>> linkedHazard = "HE-CV-01";
        attribute :>> consequenceSummary = "Unauthorized full braking during highway driving";
    }

    #threatScenario occurrence <'TS-01'> tsSpoofRemoteCell : ThreatScenario {
        attribute :>> targetAsset = "tcu";
        attribute :>> stride = StrideCategory::Spoofing;
        attribute :>> uneceR155 = UneceR155Category::ExternalConnectivity_4_3_5;
        attribute :>> cweId = "CWE-287";
        attribute :>> financialImpact = ImpactLevel::Moderate;
        attribute :>> operationalImpact = ImpactLevel::Major;
        attribute :>> elapsedTime = ElapsedTime::LessThanOneWeek;
        attribute :>> expertise = ExpertiseLevel::Proficient;
        attribute :>> knowledge = KnowledgeLevel::Restricted;
        attribute :>> windowOfOpportunity = WindowOfOpportunity::Unlimited;
        attribute :>> equipment = EquipmentLevel::Standard;
        attribute :>> treatment = RiskTreatment::Reduce;
        attribute :>> controlName = "mTLS + Cellular APN Auth";
    }

    #threatScenario occurrence <'TS-02'> tsTamperOtaUpdate : ThreatScenario {
        attribute :>> targetAsset = "gateway";
        attribute :>> stride = StrideCategory::Tampering;
        attribute :>> uneceR155 = UneceR155Category::UpdateProcedures_4_3_3;
        attribute :>> cweId = "CWE-345";
        attribute :>> financialImpact = ImpactLevel::Major;
        attribute :>> operationalImpact = ImpactLevel::Major;
        attribute :>> elapsedTime = ElapsedTime::LessThanOneMonth;
        attribute :>> expertise = ExpertiseLevel::Expert;
        attribute :>> knowledge = KnowledgeLevel::Confidential;
        attribute :>> windowOfOpportunity = WindowOfOpportunity::Moderate;
        attribute :>> equipment = EquipmentLevel::Specialized;
        attribute :>> treatment = RiskTreatment::Reduce;
        attribute :>> controlName = "ECDSA Signed OTA Image & Secure Boot";
    }

    #threatScenario occurrence <'TS-03'> tsBrakeCanInjection : ThreatScenario {
        attribute :>> targetAsset = "brakeEcu";
        attribute :>> targetDamage = "DS-01";
        attribute :>> stride = StrideCategory::Tampering;
        attribute :>> uneceR155 = UneceR155Category::CommunicationChannels_4_3_2;
        attribute :>> cweId = "CWE-345";
        attribute :>> elapsedTime = ElapsedTime::LessThanOneWeek;
        attribute :>> expertise = ExpertiseLevel::Proficient;
        attribute :>> knowledge = KnowledgeLevel::Confidential;
        attribute :>> windowOfOpportunity = WindowOfOpportunity::Easy;
        attribute :>> equipment = EquipmentLevel::Specialized;
        attribute :>> treatment = RiskTreatment::Reduce;
        attribute :>> controlName = "AUTOSAR SecOC MAC Verification";
    }

    #threatScenario occurrence <'TS-04'> tsDosGatewayFlood : ThreatScenario {
        attribute :>> targetAsset = "gateway";
        attribute :>> stride = StrideCategory::DenialOfService;
        attribute :>> uneceR155 = UneceR155Category::CommunicationChannels_4_3_2;
        attribute :>> cweId = "CWE-400";
        attribute :>> operationalImpact = ImpactLevel::Major;
        attribute :>> elapsedTime = ElapsedTime::LessThanOneDay;
        attribute :>> expertise = ExpertiseLevel::Layman;
        attribute :>> knowledge = KnowledgeLevel::Public;
        attribute :>> windowOfOpportunity = WindowOfOpportunity::Unlimited;
        attribute :>> equipment = EquipmentLevel::Standard;
        attribute :>> treatment = RiskTreatment::Reduce;
        attribute :>> controlName = "CAN-FD Rate Limiter & VLAN Isolation";
    }

    #attackPath occurrence <'AP-01'> apRemoteBrakeCompromise : AttackPath {
        attribute :>> targetThreat = "TS-03";
        attribute :>> cweId = "CWE-345";
        attribute :>> gate = AttackGateKind::AND;
        attribute :>> stepsSummary = "TCU cellular spoof -> Gateway pivot -> Brake CAN injection";
        attribute :>> mitigatedBy = "HSM SecOC + Stateful CAN Firewall";
    }

    #cyberGoal requirement <'CG-01'> enforceSecOcBrakeBus : CybersecurityGoal {
        attribute :>> cal = CyberAssuranceLevel::CAL_4;
        attribute :>> mitigatedThreat = "TS-03";
        attribute :>> uneceR155 = UneceR155Category::CommunicationChannels_4_3_2;
    }
}
"#,
                    ),
                    (
                        "views.sysml",
                        r#"package ConnectedVehicleViews {
    private import StandardViewDefinitions::*;

    view architecture : InterconnectionView {
        expose ConnectedCyberArchitecture::connectedVehicle::**;
    }

    view cyberTrace : GeneralView {
        expose ConnectedVehicleSecurityAndSafety::**;
    }
}
"#,
                    ),
                ],
            ),
            Self::VehicleProductLine => (
                "vehicle-product-line",
                vec![
                    (
                        "product_line.sysml",
                        r#"package VehicleLineArchitecture {
    private import ScalarValues::*;
    private import Variability::MBPLE::*;

    part def PowertrainUnit {
        attribute powerKw : Real;
        attribute massKg : Real;
        attribute co2GPerKm : Real;
    }

    part def EnergyStorageUnit {
        attribute capacityKwh : Real;
        attribute fuelLiters : Real;
    }

    part def BrakingUnit {
        attribute regenRatio : Real;
    }

    part def ElectricDrive :> PowertrainUnit {
        attribute :>> powerKw = 180.0;
        attribute :>> massKg = 95.0;
        attribute :>> co2GPerKm = 0.0;
    }

    part def HybridDrive :> PowertrainUnit {
        attribute :>> powerKw = 155.0;
        attribute :>> massKg = 145.0;
        attribute :>> co2GPerKm = 48.0;
    }

    part def ThermalDrive :> PowertrainUnit {
        attribute :>> powerKw = 140.0;
        attribute :>> massKg = 165.0;
        attribute :>> co2GPerKm = 135.0;
    }

    part def BatteryPack :> EnergyStorageUnit {
        attribute :>> capacityKwh = 78.0;
        attribute :>> fuelLiters = 0.0;
    }

    part def HybridPack :> EnergyStorageUnit {
        attribute :>> capacityKwh = 18.0;
        attribute :>> fuelLiters = 42.0;
    }

    part def FuelTank :> EnergyStorageUnit {
        attribute :>> capacityKwh = 0.0;
        attribute :>> fuelLiters = 60.0;
    }

    part def RegenBraking :> BrakingUnit {
        attribute :>> regenRatio = 0.35;
    }

    part def HydraulicBraking :> BrakingUnit {
        attribute :>> regenRatio = 0.0;
    }

    enum def DriveModeChoice {
        enum Eco;
        enum Comfort;
        enum Sport;
    }

    requirement def EmissionsComplianceReq;
    requirement def ZeroEmissionReq :> EmissionsComplianceReq {
        doc /* EU Zero-Emission Urban ZEV mandate (0 g CO2/km). */
    }
    requirement def Euro7EmissionReq :> EmissionsComplianceReq {
        doc /* Euro 7 tailpipe and particulate threshold compliance. */
    }

    part def VehicleProductLine {
        @Excludes {
            pointA = "powertrain";
            variantA = "electricDrive";
            pointB = "energyStorage";
            variantB = "fuelTank";
            rationale = "Pure battery electric powertrain has no combustion fuel tank.";
        }
        @Excludes {
            pointA = "powertrain";
            variantA = "thermalDrive";
            pointB = "energyStorage";
            variantB = "batteryPack";
            rationale = "Thermal ICE powertrain cannot run on HV traction battery pack alone.";
        }
        @Requires {
            whenPoint = "powertrain";
            whenVariant = "electricDrive";
            requirePoint = "braking";
            requireVariant = "regenBraking";
            rationale = "EV architecture mandates regenerative braking recovery.";
        }
        @Requires {
            whenPoint = "powertrain";
            whenVariant = "electricDrive";
            requirePoint = "emissionsReq";
            requireVariant = "zeroEmission";
            rationale = "Pure EV targets Zero-Emission certification.";
        }
        @Requires {
            whenPoint = "powertrain";
            whenVariant = "hybridDrive";
            requirePoint = "energyStorage";
            requireVariant = "hybridPack";
            rationale = "Plug-in hybrid powertrain requires dual battery and fuel storage.";
        }
        @Excludes {
            pointA = "powertrain";
            variantA = "thermalDrive";
            pointB = "braking";
            variantB = "regenBraking";
            rationale = "Conventional thermal drive lacks traction inverter for regenerative braking.";
        }
        @Excludes {
            pointA = "powertrain";
            variantA = "thermalDrive";
            pointB = "emissionsReq";
            variantB = "zeroEmission";
            rationale = "Internal combustion vehicle emits CO2 and cannot claim Zero-Emission.";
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

        @VariantGroup {
            discipline = "Parameters";
            minSelect = 1;
            maxSelect = 1;
        }
        variation attribute driveMode : String {
            variant attribute eco : String = "Eco";
            variant attribute comfort : String = "Comfort";
            variant attribute sport : String = "Sport";
        }

        variation requirement emissionsReq : EmissionsComplianceReq {
            variant requirement zeroEmission : ZeroEmissionReq;
            variant requirement euro7 : Euro7EmissionReq;
        }

        assert constraint evCoherence { powertrain == powertrain.electricDrive implies energyStorage == energyStorage.batteryPack }
        assert constraint regenPower { braking == braking.regenBraking implies powertrain != powertrain.thermalDrive }
    }

    part evSedan : VehicleProductLine {
        doc /* Pure Electric Sedan Baseline */
        part :>> powertrain : ElectricDrive;
        part :>> energyStorage : BatteryPack;
        part :>> braking : RegenBraking;
        attribute :>> driveMode = "Eco";
    }

    part hybridSuv : VehicleProductLine {
        doc /* Plug-in Hybrid SUV */
        part :>> powertrain : HybridDrive;
        part :>> energyStorage : HybridPack;
        part :>> braking : RegenBraking;
        attribute :>> driveMode = "Comfort";
    }

    part thermalSedan : VehicleProductLine {
        doc /* Conventional Thermal Sedan */
        part :>> powertrain : ThermalDrive;
        part :>> energyStorage : FuelTank;
        part :>> braking : HydraulicBraking;
        attribute :>> driveMode = "Sport";
    }
}
"#,
                    ),
                    (
                        "views.sysml",
                        r#"package VehicleLineViews {
    private import StandardViewDefinitions::*;
    private import VehicleLineArchitecture::*;

    view architecture : GeneralView {
        expose VehicleLineArchitecture::VehicleProductLine::**;
    }
}
"#,
                    ),
                ],
            ),
            Self::AutosarVehicleEcu => (
                "autosar-vehicle-ecu",
                vec![
                    (
                        "autosar_ecu.sysml",
                        r#"package VehicleAutosar {
    private import ScalarValues::*;
    private import AutomotiveAutosar::AUTOSAR::*;

    // Non-annotated physical chassis part (strictly excluded from ARXML export)
    part def SteelChassisFrame {
        attribute massKg : Real = 240.0;
    }

    attribute def BrakePressureBar {
        @AutosarDataType {
            baseType = "uint16";
            bitLength = 16;
            signed = false;
        }
    }

    port def BrakeCommandPort {
        @SenderReceiver {
            interfaceName = "If_BrakeCommand";
            isService = false;
        }
        out item targetDecel : Real;
        out item emergencyFlag : Boolean;
    }

    port def TorqueLimitPort {
        @ClientServer {
            interfaceName = "If_TorqueLimit";
            isService = false;
        }
        in item requestedNm : Real;
    }

    port def PerceptionServicePort {
        @ServiceInterface {
            interfaceName = "Svc_PerceptionObjects";
            serviceId = 4096;
            majorVersion = 2;
            minorVersion = 1;
            protocol = "SOME/IP";
        }
        out item obstacleDistanceM : Real;
    }

    part def RadarPerceptionSwc {
        @SwComponent {
            componentKind = "SensorActuator";
            shortName = "Swc_RadarPerception";
            periodMs = 20.0;
        }
        port objectsOut : PerceptionServicePort;
    }

    part def AebFusionSwc {
        @SwComponent {
            componentKind = "Application";
            shortName = "Swc_AebFusion";
            periodMs = 10.0;
        }
        port perceptionIn : ~PerceptionServicePort;
        port brakeCmdOut : BrakeCommandPort;
        port torqueClient : TorqueLimitPort;

        action aebCycleStep {
            @Runnable {
                symbol = "AebFusion_Main10ms";
                periodMs = 10.0;
                canBeInvokedConcurrently = false;
            }
        }
    }

    part def BrakeActuatorSwc {
        @SwComponent {
            componentKind = "SensorActuator";
            shortName = "Swc_BrakeActuator";
            periodMs = 10.0;
        }
        port brakeCmdIn : ~BrakeCommandPort;

        action applyBrakeStep {
            @Runnable {
                symbol = "BrakeActuator_Apply10ms";
                periodMs = 10.0;
                canBeInvokedConcurrently = false;
            }
        }
    }

    part def AdasControllerEcu {
        @Ecu {
            ecuName = "Ecu_AdasController";
            platform = "Classic";
            busType = "CAN-FD";
            asilLevel = "ASIL D";
        }
        part radar : RadarPerceptionSwc;
        part fusion : AebFusionSwc;
        part brakeAct : BrakeActuatorSwc;

        connect radar.objectsOut to fusion.perceptionIn;
        connect fusion.brakeCmdOut to brakeAct.brakeCmdIn;
    }
}
"#,
                    ),
                    (
                        "views.sysml",
                        r#"package VehicleAutosarViews {
    private import StandardViewDefinitions::*;
    private import VehicleAutosar::*;

    view ecuArchitecture : GeneralView {
        expose VehicleAutosar::**;
    }
}
"#,
                    ),
                ],
            ),
            Self::EvThermalCruiseSil => (
                "ev-thermal-cruise-sil",
                vec![
                    (
                        "ev_thermal_cruise.sysml",
                        r#"package EvThermalCruise {
    private import ScalarValues::*;
    private import TradeStudies::*;

    enum def CoolingMode {
        enum Eco;
        enum Balanced;
        enum Performance;
    }

    item def EngageCruiseSignal;
    item def ResetThermalSignal;

    part def EvCruiseController {
        attribute targetSpeedKph : Real = 90.0;
        attribute batteryTempC : Real = 28.0;
        attribute batterySocPct : Real = 85.0;
        attribute coolingPumpActive : Boolean = false;
        attribute mode : CoolingMode = CoolingMode::Balanced;
    }

    state def CruiseThermalStateMachine {
        attribute batteryTempC : Real = 28.0;
        state Standby;
        state Cruising;
        state ThermalDerate;

        transition tEngage first Standby accept EngageCruiseSignal then Cruising;
        transition tOverheat first Cruising if batteryTempC > 45.0 then ThermalDerate;
        transition tCoolDown first ThermalDerate accept ResetThermalSignal then Standby;
    }

    action def ThermalControlLoop {
        action samplePackTemp;
        action computePumpDuty;
        action commandPump;
        first samplePackTemp then computePumpDuty;
        first computePumpDuty then commandPump;
    }

    requirement def BatteryTempLimitReq {
        doc /* Battery pack temperature shall remain at or below 50 degC under cruise load. */
        subject ctrl : EvCruiseController;
        require constraint { ctrl.batteryTempC <= 50.0 }
    }

    part def AirCooledPack {
        attribute massKg : Real = 380.0;
        attribute costUsd : Real = 4200.0;
        attribute coolingPowerKw : Real = 4.5;
    }

    part def LiquidCooledPack {
        attribute massKg : Real = 415.0;
        attribute costUsd : Real = 5400.0;
        attribute coolingPowerKw : Real = 12.0;
    }

    part def ImmersionCooledPack {
        attribute massKg : Real = 440.0;
        attribute costUsd : Real = 7100.0;
        attribute coolingPowerKw : Real = 22.0;
    }

    analysis thermalArchitectureTrade : TradeStudy {
        subject : EvCruiseController;
        part air : AirCooledPack;
        part liquid : LiquidCooledPack;
        part immersion : ImmersionCooledPack;
    }
}
"#,
                    ),
                    (
                        "views.sysml",
                        r#"package EvThermalCruiseViews {
    private import StandardViewDefinitions::*;
    private import EvThermalCruise::*;

    view stateOverview : StateTransitionView {
        expose EvThermalCruise::CruiseThermalStateMachine::**;
    }

    view actionOverview : ActionFlowView {
        expose EvThermalCruise::ThermalControlLoop::**;
    }
}
"#,
                    ),
                ],
            ),
            Self::BlankProject => (
                "new-project",
                vec![(
                    "model.sysml",
                    "package Model {\n    import StandardViewDefinitions::*;\n\n    view Overview : GeneralView {\n        expose Model::**;\n    }\n}\n",
                )],
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IoModalKind {
    Import,
    Export,
}

#[derive(Clone, Debug)]
pub struct IoModalState {
    pub open: bool,
    pub kind: IoModalKind,
    pub paste_filename: String,
    pub paste_content: String,
    pub replace_workspace: bool,
    pub mount_as_library: bool,
    pub diagram_theme: syssur_export::ExportTheme,
    pub png_scale: f32,
    pub arxml_platform: syssur_autosar::ArxmlPlatform,
    pub arxml_version: syssur_autosar::ArxmlVersion,
}

impl Default for IoModalState {
    fn default() -> Self {
        Self {
            open: false,
            kind: IoModalKind::Import,
            paste_filename: "imported.sysml".to_string(),
            paste_content: String::new(),
            replace_workspace: true,
            mount_as_library: false,
            diagram_theme: syssur_export::ExportTheme::Light,
            png_scale: 2.0,
            arxml_platform: syssur_autosar::ArxmlPlatform::Classic,
            arxml_version: syssur_autosar::ArxmlVersion::R23_11,
        }
    }
}

pub(crate) fn safe_diagram_stem(title: &str) -> String {
    let clean: String = title
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = clean.trim_matches('_');
    if trimmed.is_empty() {
        "diagram".to_string()
    } else {
        trimmed.to_string()
    }
}

#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveTarget {
    SingleFile {
        workspace_file: String,
        path: std::path::PathBuf,
    },
    Folder(std::path::PathBuf),
    FileMap(BTreeMap<String, std::path::PathBuf>),
}

impl SaveTarget {
    pub fn display_label(&self) -> String {
        match self {
            Self::SingleFile { path, .. } => path.display().to_string(),
            Self::Folder(dir) => dir.display().to_string(),
            Self::FileMap(map) => {
                if let Some(first) = map.values().next() {
                    if map.len() == 1 {
                        return first.display().to_string();
                    }
                    if let Some(parent) = first.parent() {
                        return format!("{} ({} files)", parent.display(), map.len());
                    }
                }
                format!("{} file(s)", map.len())
            }
        }
    }
}

pub enum IoAction {
    ImportFiles {
        files: Vec<(String, String)>,
        replace_workspace: bool,
        save_target: Option<SaveTarget>,
    },
    MountLibraries {
        files: Vec<(String, String)>,
    },
    Status(String),
}

pub struct IoModalContext<'a> {
    pub project_name: &'a str,
    pub active_file: &'a str,
    pub files: &'a BTreeMap<String, String>,
    pub external_libraries: &'a BTreeMap<String, String>,
    pub active_scene: Option<&'a syssur_export::DiagramScene>,
    pub graph: &'a syssur_model::DefinitionGraph,
    pub locale: Locale,
}

pub fn show_io_modal(
    ctx: &egui::Context,
    state: &mut IoModalState,
    io_ctx: &IoModalContext<'_>,
) -> Option<IoAction> {
    let IoModalContext {
        project_name,
        active_file,
        files,
        external_libraries,
        active_scene,
        graph,
        locale,
    } = *io_ctx;
    if !state.open {
        return None;
    }
    let mut open = state.open;
    let mut result = None;

    egui::Window::new(tr(locale, TextKey::ImportExportTitle))
        .open(&mut open)
        .order(egui::Order::Foreground)
        .resizable(true)
        .default_width(480.0)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(
                    &mut state.kind,
                    IoModalKind::Import,
                    tr(locale, TextKey::ImportAction),
                );
                ui.selectable_value(
                    &mut state.kind,
                    IoModalKind::Export,
                    tr(locale, TextKey::ExportSysml),
                );
            });
            ui.separator();

            match state.kind {
                IoModalKind::Import => {
                    ui.horizontal(|ui| {
                        ui.checkbox(
                            &mut state.mount_as_library,
                            "Mount as External Model Library",
                        );
                        if !state.mount_as_library {
                            ui.checkbox(
                                &mut state.replace_workspace,
                                "Replace current project",
                            );
                        }
                    });
                    ui.separator();
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        if ui
                            .button("Choose .sysml / .kerml / .json / .kpar File(s)...")
                            .clicked()
                        {
                            let (picked, save_target) = pick_model_files_with_target_native();
                            if !picked.is_empty() {
                                if state.mount_as_library {
                                    result = Some(IoAction::MountLibraries { files: picked });
                                } else {
                                    result = Some(IoAction::ImportFiles {
                                        files: picked,
                                        replace_workspace: state.replace_workspace,
                                        save_target,
                                    });
                                }
                                state.open = false;
                            }
                        }
                        ui.separator();
                    }

                    ui.label(
                        RichText::new("Paste .sysml / .kerml or SysML v2 Interchange JSON:")
                            .strong(),
                    );
                    ui.horizontal(|ui| {
                        ui.label(tr(locale, TextKey::FilenameLabel));
                        ui.text_edit_singleline(&mut state.paste_filename);
                    });
                    ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                        ui.add_sized(
                            [ui.available_width(), 200.0],
                            TextEdit::multiline(&mut state.paste_content).code_editor(),
                        );
                    });
                    ui.horizontal(|ui| {
                        if ui.button(tr(locale, TextKey::ImportAction)).clicked() {
                            let name = state.paste_filename.trim();
                            let body = state.paste_content.trim();
                            if !name.is_empty() && !body.is_empty() {
                                let imported = if body.starts_with('[') || body.starts_with('{') {
                                    import_interchange_json(body)
                                } else {
                                    let final_name =
                                        if name.ends_with(".sysml") || name.ends_with(".kerml") {
                                            name.to_string()
                                        } else {
                                            format!("{name}.sysml")
                                        };
                                    Ok(vec![(final_name, state.paste_content.clone())])
                                };
                                match imported {
                                    Ok(parsed_files) => {
                                        if state.mount_as_library {
                                            result = Some(IoAction::MountLibraries {
                                                files: parsed_files,
                                            });
                                        } else {
                                            result = Some(IoAction::ImportFiles {
                                                files: parsed_files,
                                                replace_workspace: state.replace_workspace,
                                                save_target: None,
                                            });
                                        }
                                        state.open = false;
                                    }
                                    Err(err) => {
                                        result = Some(IoAction::Status(format!(
                                            "Interchange import failed: {err}"
                                        )));
                                    }
                                }
                            }
                        }
                        if ui.button(tr(locale, TextKey::Close)).clicked() {
                            state.open = false;
                        }
                    });
                }
                IoModalKind::Export => {
                    ui.label(format!("Active file: {active_file}"));
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(tr(locale, TextKey::ExportActiveFile)).clicked() {
                            if let Some(content) = files.get(active_file) {
                                result = Some(IoAction::Status(export_single_file(
                                    active_file,
                                    content,
                                )));
                            }
                        }
                        if ui.button(tr(locale, TextKey::ExportAllFiles)).clicked() {
                            result = Some(IoAction::Status(export_all_files(files)));
                        }
                    });

                    ui.separator();
                    ui.label(RichText::new(tr(locale, TextKey::Interchange)).strong());
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Export .kpar Archive").clicked() {
                            let status = match export_kpar(project_name, files, external_libraries)
                            {
                                Ok(bytes) => {
                                    export_binary_file(&format!("{project_name}.kpar"), "kpar", &bytes)
                                }
                                Err(err) => format!("Export .kpar failed: {err}"),
                            };
                            result = Some(IoAction::Status(status));
                        }
                        if ui.button("Compact JSON").clicked() {
                            let status = match export_compact_json(files, external_libraries) {
                                Ok(json) => export_text_ext(
                                    &format!("{project_name}.compact.json"),
                                    "json",
                                    &json,
                                ),
                                Err(err) => format!("Export Compact JSON failed: {err}"),
                            };
                            result = Some(IoAction::Status(status));
                        }
                        if ui.button("Full JSON").clicked() {
                            let status = match export_full_json(files, external_libraries) {
                                Ok(json) => export_text_ext(
                                    &format!("{project_name}.full.json"),
                                    "json",
                                    &json,
                                ),
                                Err(err) => format!("Export Full JSON failed: {err}"),
                            };
                            result = Some(IoAction::Status(status));
                        }
                        if ui.button("XMI 2.5.1").clicked() {
                            let status = match export_xmi(files, external_libraries) {
                                Ok(xmi) => export_text_ext(
                                    &format!("{project_name}.xmi"),
                                    "xmi",
                                    &xmi,
                                ),
                                Err(err) => format!("Export XMI failed: {err}"),
                            };
                            result = Some(IoAction::Status(status));
                        }
                        if ui.button("RDF/Turtle (.ttl)").clicked() {
                            let status = match export_rdf_turtle(files, external_libraries) {
                                Ok(ttl) => export_text_ext(
                                    &format!("{project_name}.ttl"),
                                    "ttl",
                                    &ttl,
                                ),
                                Err(err) => format!("Export RDF/Turtle failed: {err}"),
                            };
                            result = Some(IoAction::Status(status));
                        }
                        if ui.button("JSON-LD (.jsonld)").clicked() {
                            let status = match export_json_ld(files, external_libraries) {
                                Ok(ld) => export_text_ext(
                                    &format!("{project_name}.jsonld"),
                                    "jsonld",
                                    &ld,
                                ),
                                Err(err) => format!("Export JSON-LD failed: {err}"),
                            };
                            result = Some(IoAction::Status(status));
                        }
                    });

                    ui.separator();
                    ui.label(RichText::new("AUTOSAR ARXML").strong());
                    ui.horizontal(|ui| {
                        ui.label("Platform:");
                        ui.selectable_value(
                            &mut state.arxml_platform,
                            syssur_autosar::ArxmlPlatform::Classic,
                            "Classic",
                        );
                        ui.selectable_value(
                            &mut state.arxml_platform,
                            syssur_autosar::ArxmlPlatform::Adaptive,
                            "Adaptive",
                        );
                        ui.separator();
                        ui.label("Version:");
                        for ver in [
                            syssur_autosar::ArxmlVersion::R22_11,
                            syssur_autosar::ArxmlVersion::R23_11,
                            syssur_autosar::ArxmlVersion::R24_11,
                        ] {
                            ui.selectable_value(&mut state.arxml_version, ver, ver.label());
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(tr(locale, TextKey::ExportArxml)).clicked() {
                            let opts = syssur_autosar::ArxmlExportOptions {
                                platform: state.arxml_platform,
                                version: state.arxml_version,
                                split_by_ecu: false,
                                root_package_name: safe_diagram_stem(project_name),
                            };
                            let status = match syssur_autosar::export_arxml(graph, &opts) {
                                Ok(res) => {
                                    if let Some(first) = res.files.first() {
                                        let save_msg = export_text_ext(
                                            &first.filename,
                                            "arxml",
                                            &first.content,
                                        );
                                        format!(
                                            "{save_msg} ({}, {} | ECUs: {}, SWCs: {}, Ifaces: {}, Ports: {}, Conns: {})",
                                            res.report.platform.label(),
                                            res.report.version.label(),
                                            res.report.ecu_count,
                                            res.report.swc_count,
                                            res.report.interface_count,
                                            res.report.port_count,
                                            res.report.connector_count,
                                        )
                                    } else {
                                        "Export ARXML produced no output files".to_string()
                                    }
                                }
                                Err(err) => format!("Export ARXML failed: {err}"),
                            };
                            result = Some(IoAction::Status(status));
                        }
                    });

                    ui.separator();
                    ui.label(
                        RichText::new("Diagram Export (Active View)")
                            .strong(),
                    );
                    if let Some(scene) = active_scene {
                        let stem = safe_diagram_stem(&scene.title);
                        ui.horizontal(|ui| {
                            ui.label("Theme:");
                            ui.selectable_value(
                                &mut state.diagram_theme,
                                syssur_export::ExportTheme::Light,
                                "Light",
                            );
                            ui.selectable_value(
                                &mut state.diagram_theme,
                                syssur_export::ExportTheme::Dark,
                                "Dark",
                            );
                            ui.separator();
                            ui.label("PNG Scale:");
                            for sc in [1.0f32, 2.0, 3.0] {
                                ui.selectable_value(
                                    &mut state.png_scale,
                                    sc,
                                    format!("{}x", sc as u32),
                                );
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("Export SVG").clicked() {
                                let svg = syssur_export::export_svg(
                                    scene,
                                    &syssur_export::SvgOptions {
                                        theme: state.diagram_theme,
                                        ..Default::default()
                                    },
                                );
                                result = Some(IoAction::Status(export_text_ext(
                                    &format!("{stem}.svg"),
                                    "svg",
                                    &svg,
                                )));
                            }
                            if ui.button("Export PNG").clicked() {
                                let status = match syssur_export::export_png(
                                    scene,
                                    &syssur_export::PngOptions {
                                        theme: state.diagram_theme,
                                        scale: state.png_scale,
                                        ..Default::default()
                                    },
                                ) {
                                    Ok(bytes) => export_binary_file(
                                        &format!("{stem}.png"),
                                        "png",
                                        &bytes,
                                    ),
                                    Err(err) => format!("Export PNG failed: {err}"),
                                };
                                result = Some(IoAction::Status(status));
                            }
                            if ui.button("Export PlantUML (.puml)").clicked() {
                                let puml = syssur_export::export_plantuml(scene);
                                result = Some(IoAction::Status(export_text_ext(
                                    &format!("{stem}.puml"),
                                    "puml",
                                    &puml,
                                )));
                            }
                            if ui.button("Export Mermaid (.mmd)").clicked() {
                                let mmd = syssur_export::export_mermaid(scene);
                                result = Some(IoAction::Status(export_text_ext(
                                    &format!("{stem}.mmd"),
                                    "mmd",
                                    &mmd,
                                )));
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            if ui.small_button("Copy SVG").clicked() {
                                let svg = syssur_export::export_svg(
                                    scene,
                                    &syssur_export::SvgOptions {
                                        theme: state.diagram_theme,
                                        ..Default::default()
                                    },
                                );
                                ctx.copy_text(svg);
                                result = Some(IoAction::Status(
                                    "Copied diagram SVG to clipboard".to_string(),
                                ));
                            }
                            if ui.small_button("Copy PlantUML").clicked() {
                                ctx.copy_text(syssur_export::export_plantuml(scene));
                                result = Some(IoAction::Status(
                                    "Copied PlantUML diagram to clipboard".to_string(),
                                ));
                            }
                            if ui.small_button("Copy Mermaid").clicked() {
                                ctx.copy_text(syssur_export::export_mermaid(scene));
                                result = Some(IoAction::Status(
                                    "Copied Mermaid diagram to clipboard".to_string(),
                                ));
                            }
                        });
                    } else {
                        ui.label(
                            RichText::new("Focus a diagram tab to export SVG, PNG, PlantUML, or Mermaid.")
                                .weak(),
                        );
                    }

                    ui.separator();
                    if let Some(content) = files.get(active_file) {
                        ui.label(RichText::new(format!("Preview ({active_file}):")).weak());
                        let mut preview = content.clone();
                        ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                            ui.add_sized(
                                [ui.available_width(), 200.0],
                                TextEdit::multiline(&mut preview).code_editor(),
                            );
                        });
                    }
                    if ui.button(tr(locale, TextKey::Close)).clicked() {
                        state.open = false;
                    }
                }
            }
        });

    state.open &= open;
    result
}

#[cfg(not(target_arch = "wasm32"))]
pub fn pick_model_files_with_target_native() -> (Vec<(String, String)>, Option<SaveTarget>) {
    let mut out = Vec::new();
    let mut plain_paths: Vec<(String, std::path::PathBuf)> = Vec::new();
    let mut has_archive = false;
    if let Some(paths) = rfd::FileDialog::new()
        .add_filter(
            "SysML v2 / Interchange",
            &["sysml", "kerml", "json", "kpar"],
        )
        .pick_files()
    {
        for path in paths {
            let ext = path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("imported.sysml")
                .to_string();
            if ext == "kpar" {
                if let Ok(bytes) = std::fs::read(&path) {
                    if let Ok(archive) = import_kpar(&bytes) {
                        out.extend(archive.files);
                        has_archive = true;
                    }
                }
            } else if ext == "json" {
                if let Ok(text) = std::fs::read_to_string(&path) {
                    if let Ok(lifted) = import_interchange_json(&text) {
                        out.extend(lifted);
                        has_archive = true;
                    }
                }
            } else if let Ok(text) = std::fs::read_to_string(&path) {
                plain_paths.push((name.clone(), path));
                out.push((name, text));
            }
        }
    }
    let save_target = if has_archive || plain_paths.is_empty() {
        None
    } else if plain_paths.len() == 1 {
        let (workspace_file, path) = plain_paths.into_iter().next().unwrap();
        Some(SaveTarget::SingleFile {
            workspace_file,
            path,
        })
    } else {
        Some(SaveTarget::FileMap(plain_paths.into_iter().collect()))
    };
    (out, save_target)
}

#[cfg(not(target_arch = "wasm32"))]
fn sanitize_relative_path(name: &str) -> std::path::PathBuf {
    let mut rel = std::path::PathBuf::new();
    for comp in std::path::Path::new(name).components() {
        if let std::path::Component::Normal(seg) = comp {
            rel.push(seg);
        }
    }
    if rel.as_os_str().is_empty() {
        rel.push("model.sysml");
    }
    rel
}

#[cfg(not(target_arch = "wasm32"))]
pub fn read_folder_model_files(dir: &std::path::Path) -> Result<Vec<(String, String)>, String> {
    fn visit(
        root: &std::path::Path,
        cur: &std::path::Path,
        out: &mut Vec<(String, String)>,
    ) -> Result<(), String> {
        let entries = std::fs::read_dir(cur)
            .map_err(|e| format!("Failed to read directory {}: {e}", cur.display()))?;
        for entry in entries {
            let entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path();
            let file_name = entry.file_name();
            let fname_str = file_name.to_string_lossy();
            if fname_str.starts_with('.') || fname_str == "target" {
                continue;
            }
            if path.is_dir() {
                visit(root, &path, out)?;
            } else if path.is_file() {
                let ext = path
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if ext == "sysml" || ext == "kerml" {
                    let rel = path
                        .strip_prefix(root)
                        .unwrap_or(&path)
                        .to_string_lossy()
                        .replace('\\', "/");
                    let content = std::fs::read_to_string(&path)
                        .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
                    out.push((rel, content));
                }
            }
        }
        Ok(())
    }

    let mut out = Vec::new();
    visit(dir, dir, &mut out)?;
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) type LoadedWorkspace = (Vec<(String, String)>, SaveTarget, String);

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn load_workspace_from_path_native(
    path: &std::path::Path,
) -> Result<LoadedWorkspace, String> {
    if !path.exists() {
        return Err(format!("Path no longer exists: {}", path.display()));
    }
    if path.is_dir() {
        let files = read_folder_model_files(path)?;
        if files.is_empty() {
            return Err(format!(
                "No .sysml or .kerml files found in {}",
                path.display()
            ));
        }
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("workspace")
            .to_string();
        Ok((files, SaveTarget::Folder(path.to_path_buf()), name))
    } else {
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("model.sysml")
            .to_string();
        let label = path
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("model")
            .to_string();
        if ext == "kpar" {
            let bytes = std::fs::read(path)
                .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
            let archive = import_kpar(&bytes)?;
            let mut map = BTreeMap::new();
            let dir = path.parent().unwrap_or(path);
            for (k, _) in &archive.files {
                map.insert(k.clone(), dir.join(k));
            }
            Ok((archive.files, SaveTarget::FileMap(map), label))
        } else {
            let content = std::fs::read_to_string(path)
                .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
            let target = SaveTarget::SingleFile {
                workspace_file: file_name.clone(),
                path: path.to_path_buf(),
            };
            Ok((vec![(file_name, content)], target, label))
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn pick_folder_model_files_native() -> Option<(std::path::PathBuf, Vec<(String, String)>)> {
    let dir = rfd::FileDialog::new().pick_folder()?;
    match read_folder_model_files(&dir) {
        Ok(files) => Some((dir, files)),
        Err(_) => None,
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn write_workspace_to_target(
    target: &mut SaveTarget,
    files: &BTreeMap<String, String>,
) -> Result<usize, String> {
    if files.is_empty() {
        return Ok(0);
    }
    match target {
        SaveTarget::SingleFile {
            workspace_file,
            path,
        } => {
            let primary_content = files
                .get(workspace_file.as_str())
                .or_else(|| (files.len() == 1).then(|| files.values().next()).flatten());
            let mut count = 0usize;
            if let Some(content) = primary_content {
                if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
                    std::fs::create_dir_all(parent).map_err(|e| {
                        format!("Failed to create directory {}: {e}", parent.display())
                    })?;
                }
                std::fs::write(&*path, content)
                    .map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
                count += 1;
            }
            if files.len() > 1 {
                let mut promoted = BTreeMap::new();
                promoted.insert(workspace_file.clone(), path.clone());
                let base_dir = path
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .map(std::path::Path::to_path_buf)
                    .unwrap_or_else(|| std::path::PathBuf::from("."));
                for (name, content) in files {
                    if name == workspace_file {
                        continue;
                    }
                    let dest = base_dir.join(sanitize_relative_path(name));
                    if let Some(parent) = dest.parent().filter(|p| !p.as_os_str().is_empty()) {
                        std::fs::create_dir_all(parent).map_err(|e| {
                            format!("Failed to create directory {}: {e}", parent.display())
                        })?;
                    }
                    std::fs::write(&dest, content)
                        .map_err(|e| format!("Failed to write {}: {e}", dest.display()))?;
                    promoted.insert(name.clone(), dest);
                    count += 1;
                }
                *target = SaveTarget::FileMap(promoted);
            }
            Ok(count)
        }
        SaveTarget::Folder(dir) => {
            std::fs::create_dir_all(&*dir)
                .map_err(|e| format!("Failed to create directory {}: {e}", dir.display()))?;
            let mut count = 0usize;
            for (name, content) in files {
                let dest = dir.join(sanitize_relative_path(name));
                if let Some(parent) = dest.parent().filter(|p| !p.as_os_str().is_empty()) {
                    std::fs::create_dir_all(parent).map_err(|e| {
                        format!("Failed to create directory {}: {e}", parent.display())
                    })?;
                }
                std::fs::write(&dest, content)
                    .map_err(|e| format!("Failed to write {}: {e}", dest.display()))?;
                count += 1;
            }
            Ok(count)
        }
        SaveTarget::FileMap(map) => {
            let fallback_dir = map
                .values()
                .next()
                .and_then(|p| p.parent())
                .filter(|p| !p.as_os_str().is_empty())
                .map(std::path::Path::to_path_buf)
                .unwrap_or_else(|| std::path::PathBuf::from("."));
            let mut count = 0usize;
            for (name, content) in files {
                let dest = map
                    .get(name)
                    .cloned()
                    .unwrap_or_else(|| fallback_dir.join(sanitize_relative_path(name)));
                if let Some(parent) = dest.parent().filter(|p| !p.as_os_str().is_empty()) {
                    std::fs::create_dir_all(parent).map_err(|e| {
                        format!("Failed to create directory {}: {e}", parent.display())
                    })?;
                }
                std::fs::write(&dest, content)
                    .map_err(|e| format!("Failed to write {}: {e}", dest.display()))?;
                map.entry(name.clone()).or_insert(dest);
                count += 1;
            }
            Ok(count)
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save_workspace_as_native(
    project_name: &str,
    active_file: &str,
    files: &BTreeMap<String, String>,
) -> Option<Result<(SaveTarget, String, usize), String>> {
    if files.len() <= 1 {
        let workspace_file = files
            .get_key_value(active_file)
            .map(|(k, _)| k.clone())
            .or_else(|| files.keys().next().cloned())
            .unwrap_or_else(|| format!("{project_name}.sysml"));
        let path = rfd::FileDialog::new()
            .set_file_name(&workspace_file)
            .add_filter("SysML v2", &["sysml", "kerml"])
            .save_file()?;
        let new_name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(project_name)
            .to_string();
        let mut target = SaveTarget::SingleFile {
            workspace_file,
            path,
        };
        Some(write_workspace_to_target(&mut target, files).map(|count| (target, new_name, count)))
    } else {
        let dir = rfd::FileDialog::new()
            .set_title("Choose folder to save model")
            .pick_folder()?;
        let new_name = dir
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(project_name)
            .to_string();
        let mut target = SaveTarget::Folder(dir);
        Some(write_workspace_to_target(&mut target, files).map(|count| (target, new_name, count)))
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn pick_library_files_native() -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Some(paths) = rfd::FileDialog::new()
        .add_filter("SysML v2 Libraries", &["sysml", "kerml", "kpar"])
        .pick_files()
    {
        for path in paths {
            let ext = path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("library.sysml")
                .to_string();
            if ext == "kpar" {
                if let Ok(bytes) = std::fs::read(&path) {
                    if let Ok(archive) = import_kpar(&bytes) {
                        out.extend(archive.files);
                    }
                }
            } else if let Ok(text) = std::fs::read_to_string(&path) {
                out.push((name, text));
            }
        }
    }
    out
}

#[cfg(not(target_arch = "wasm32"))]
fn export_single_file(name: &str, content: &str) -> String {
    export_text_ext(name, "sysml", content)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn export_text_ext(name: &str, ext: &str, content: &str) -> String {
    if let Some(path) = rfd::FileDialog::new()
        .set_file_name(name)
        .add_filter(ext, &[ext])
        .save_file()
    {
        match std::fs::write(&path, content) {
            Ok(()) => format!("Exported {}", path.display()),
            Err(err) => format!("Export error: {err}"),
        }
    } else {
        "Export cancelled".to_string()
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn export_binary_file(name: &str, ext: &str, bytes: &[u8]) -> String {
    if let Some(path) = rfd::FileDialog::new()
        .set_file_name(name)
        .add_filter(ext, &[ext])
        .save_file()
    {
        match std::fs::write(&path, bytes) {
            Ok(()) => format!("Exported {}", path.display()),
            Err(err) => format!("Export error: {err}"),
        }
    } else {
        "Export cancelled".to_string()
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn export_all_files(files: &BTreeMap<String, String>) -> String {
    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
        let mut count = 0usize;
        for (name, content) in files {
            if std::fs::write(dir.join(name), content).is_ok() {
                count += 1;
            }
        }
        format!("Exported {count} .sysml file(s) to {}", dir.display())
    } else {
        "Export cancelled".to_string()
    }
}

#[cfg(target_arch = "wasm32")]
pub fn save_workspace_wasm(files: &BTreeMap<String, String>) -> String {
    if files.len() == 1 {
        if let Some((name, content)) = files.iter().next() {
            return export_single_file(name, content);
        }
    }
    export_all_files(files)
}

#[cfg(target_arch = "wasm32")]
fn export_single_file(name: &str, content: &str) -> String {
    export_text_ext(name, "sysml", content)
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn export_text_ext(name: &str, _ext: &str, content: &str) -> String {
    match trigger_browser_download(name, content) {
        Ok(()) => format!("Downloaded {name}"),
        Err(err) => format!("Download error: {err}"),
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn export_binary_file(name: &str, _ext: &str, bytes: &[u8]) -> String {
    match trigger_browser_download_bytes(name, bytes) {
        Ok(()) => format!("Downloaded {name}"),
        Err(err) => format!("Download error: {err}"),
    }
}

#[cfg(target_arch = "wasm32")]
fn export_all_files(files: &BTreeMap<String, String>) -> String {
    let mut count = 0usize;
    for (name, content) in files {
        if trigger_browser_download(name, content).is_ok() {
            count += 1;
        }
    }
    format!("Triggered download for {count} .sysml file(s)")
}

#[cfg(target_arch = "wasm32")]
fn trigger_browser_download(filename: &str, content: &str) -> Result<(), String> {
    use wasm_bindgen::JsCast;
    use web_sys::{Blob, BlobPropertyBag, HtmlAnchorElement, Url};

    let parts = js_sys::Array::new();
    parts.push(&wasm_bindgen::JsValue::from_str(content));
    let opts = BlobPropertyBag::new();
    opts.set_type("text/plain;charset=utf-8");
    let blob =
        Blob::new_with_str_sequence_and_options(&parts, &opts).map_err(|e| format!("{e:?}"))?;
    let url = Url::create_object_url_with_blob(&blob).map_err(|e| format!("{e:?}"))?;
    let window = web_sys::window().ok_or("no window")?;
    let document = window.document().ok_or("no document")?;
    let a: HtmlAnchorElement = document
        .create_element("a")
        .map_err(|e| format!("{e:?}"))?
        .dyn_into()
        .map_err(|_| "not anchor")?;
    a.set_href(&url);
    a.set_download(filename);
    a.click();
    let _ = Url::revoke_object_url(&url);
    Ok(())
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn trigger_browser_download_bytes(filename: &str, bytes: &[u8]) -> Result<(), String> {
    use wasm_bindgen::JsCast;
    use web_sys::{Blob, BlobPropertyBag, HtmlAnchorElement, Url};

    let u8_arr = js_sys::Uint8Array::from(bytes);
    let parts = js_sys::Array::new();
    parts.push(&u8_arr.buffer());
    let opts = BlobPropertyBag::new();
    opts.set_type("application/octet-stream");
    let blob = Blob::new_with_u8_array_sequence_and_options(&parts, &opts)
        .map_err(|e| format!("{e:?}"))?;
    let url = Url::create_object_url_with_blob(&blob).map_err(|e| format!("{e:?}"))?;
    let window = web_sys::window().ok_or("no window")?;
    let document = window.document().ok_or("no document")?;
    let a: HtmlAnchorElement = document
        .create_element("a")
        .map_err(|e| format!("{e:?}"))?
        .dyn_into()
        .map_err(|_| "not anchor")?;
    a.set_href(&url);
    a.set_download(filename);
    a.click();
    let _ = Url::revoke_object_url(&url);
    Ok(())
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn trigger_browser_file_upload_bytes(
    accept: &str,
    on_loaded: impl FnOnce(Result<(String, Vec<u8>), String>) + 'static,
) -> Result<(), String> {
    use std::cell::RefCell;
    use std::rc::Rc;
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::JsCast;
    use web_sys::{FileReader, HtmlInputElement};

    let window = web_sys::window().ok_or("no browser window")?;
    let document = window.document().ok_or("no browser document")?;
    let input: HtmlInputElement = document
        .create_element("input")
        .map_err(|e| format!("{e:?}"))?
        .dyn_into()
        .map_err(|_| "not input element")?;
    input.set_type("file");
    input.set_accept(accept);

    let cb_cell = Rc::new(RefCell::new(Some(on_loaded)));
    let input_c = input.clone();
    let cb_cell_change = cb_cell.clone();

    let onchange = Closure::once(move |_ev: web_sys::Event| {
        let Some(files) = input_c.files() else {
            return;
        };
        let Some(file) = files.get(0) else {
            return;
        };
        let filename = file.name();
        let Ok(reader) = FileReader::new() else {
            if let Some(cb) = cb_cell_change.borrow_mut().take() {
                cb(Err("FileReader unavailable".to_string()));
            }
            return;
        };
        let reader_c = reader.clone();
        let cb_cell_load = cb_cell_change.clone();
        let onload = Closure::once(move |_ev: web_sys::Event| {
            let res = reader_c
                .result()
                .map(|val| js_sys::Uint8Array::new(&val).to_vec())
                .map(|bytes| (filename, bytes))
                .map_err(|e| format!("Failed reading uploaded file: {e:?}"));
            if let Some(cb) = cb_cell_load.borrow_mut().take() {
                cb(res);
            }
        });
        reader.set_onload(Some(onload.as_ref().unchecked_ref()));
        onload.forget();
        if let Err(err) = reader.read_as_array_buffer(&file) {
            if let Some(cb) = cb_cell_change.borrow_mut().take() {
                cb(Err(format!("read_as_array_buffer failed: {err:?}")));
            }
        }
    });

    input.set_onchange(Some(onchange.as_ref().unchecked_ref()));
    onchange.forget();
    input.click();
    Ok(())
}
