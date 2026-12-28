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
                        include_str!("../../../../examples/rover-system/power.sysml"),
                    ),
                    (
                        "chassis.sysml",
                        include_str!("../../../../examples/rover-system/chassis.sysml"),
                    ),
                    (
                        "vehicle.sysml",
                        include_str!("../../../../examples/rover-system/vehicle.sysml"),
                    ),
                    (
                        "views.sysml",
                        include_str!("../../../../examples/rover-system/views.sysml"),
                    ),
                ],
            ),
            Self::DoorbellSystem => (
                "doorbell-system",
                vec![
                    (
                        "structure.sysml",
                        include_str!("../../../../examples/doorbell-system/structure.sysml"),
                    ),
                    (
                        "behavior.sysml",
                        include_str!("../../../../examples/doorbell-system/behavior.sysml"),
                    ),
                    (
                        "requirements.sysml",
                        include_str!("../../../../examples/doorbell-system/requirements.sysml"),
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
    private import StandardViewDefinitions::*;
    private import AebArchitecture::*;
    private import AebSafetyHARA::*;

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
                    "package Model {\n    private import StandardViewDefinitions::*;\n\n    view Overview : GeneralView {\n        expose Model::**;\n    }\n}\n",
                )],
            ),
        }
    }
}
