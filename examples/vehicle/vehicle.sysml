package Vehicle {
    public import StandardViewDefinitions::*;
    private import ScalarValues::*;

    doc /* Connected vehicle ecosystem model linking a vehicle, cloud servers, and the driver's smartphone. */

    // =========================================================================
    // Data Items
    // =========================================================================

    item def TelemetryData {
        attribute vehicleId : String;
        attribute speedKmh : Real;
        attribute batteryLevelPct : Real;
        attribute latitude : Real;
        attribute longitude : Real;
    }

    item def DiagnosticReport {
        attribute faultCode : String;
        attribute severity : String;
    }

    item def RemoteCommand {
        attribute commandType : String;
        attribute authToken : String;
    }

    item def SoftwareUpdate {
        attribute version : String;
        attribute checksum : String;
    }

    item def VehicleStatus {
        attribute locked : Boolean;
        attribute batteryLevelPct : Real;
        attribute rangeKm : Real;
    }

    // =========================================================================
    // Port Definitions
    // =========================================================================

    port def CellularLinkPort {
        out item telemetry : TelemetryData;
        out item diagnostics : DiagnosticReport;
        in item remoteCommand : RemoteCommand;
        in item softwareUpdate : SoftwareUpdate;
    }

    port def SmartphoneLinkPort {
        out item vehicleStatus : VehicleStatus;
        in item remoteCommand : RemoteCommand;
    }

    port def CloudApiPort {
        in item remoteCommand : RemoteCommand;
        out item vehicleStatus : VehicleStatus;
    }

    port def VehicleBusPort;

    port def InternalServicePort;

    // =========================================================================
    // Interface Definitions
    // =========================================================================

    interface def VehicleCloudInterface {
        end vehiclePort : CellularLinkPort;
        end cloudPort : ~CellularLinkPort;

        flow of TelemetryData from vehiclePort.telemetry to cloudPort.telemetry;
        flow of DiagnosticReport from vehiclePort.diagnostics to cloudPort.diagnostics;
        flow of RemoteCommand from cloudPort.remoteCommand to vehiclePort.remoteCommand;
        flow of SoftwareUpdate from cloudPort.softwareUpdate to vehiclePort.softwareUpdate;
    }

    interface def VehicleSmartphoneInterface {
        end vehiclePort : SmartphoneLinkPort;
        end smartphonePort : ~SmartphoneLinkPort;

        flow of VehicleStatus from vehiclePort.vehicleStatus to smartphonePort.vehicleStatus;
        flow of RemoteCommand from smartphonePort.remoteCommand to vehiclePort.remoteCommand;
    }

    interface def SmartphoneCloudInterface {
        end smartphonePort : ~CloudApiPort;
        end cloudPort : CloudApiPort;

        flow of RemoteCommand from smartphonePort.remoteCommand to cloudPort.remoteCommand;
        flow of VehicleStatus from cloudPort.vehicleStatus to smartphonePort.vehicleStatus;
    }

    // =========================================================================
    // Vehicle Architecture
    // =========================================================================

    part def TelematicsControlUnit {
        port cellularPort : CellularLinkPort;
        port smartphonePort : SmartphoneLinkPort;
        port busPort : VehicleBusPort;
    }

    part def Powertrain {
        attribute powerKw : Real;
        attribute batteryCapacityKwh : Real;
        port busPort : VehicleBusPort;
    }

    part def BodyControlModule {
        attribute doorsLocked : Boolean;
        port busPort : VehicleBusPort;
    }

    part def InfotainmentSystem {
        attribute softwareVersion : String;
        port busPort : VehicleBusPort;
    }

    part def Vehicle {
        attribute vin : String;
        attribute modelName : String;
        attribute maxRangeKm : Real;

        port cellularPort : CellularLinkPort;
        port smartphonePort : SmartphoneLinkPort;

        part telematicsUnit : TelematicsControlUnit;
        part powertrain : Powertrain;
        part bodyController : BodyControlModule;
        part infotainment : InfotainmentSystem;

        bind cellularPort = telematicsUnit.cellularPort;
        bind smartphonePort = telematicsUnit.smartphonePort;

        connection tcuToPowertrain connect telematicsUnit.busPort to powertrain.busPort;
        connection tcuToBody connect telematicsUnit.busPort to bodyController.busPort;
        connection tcuToInfotainment connect telematicsUnit.busPort to infotainment.busPort;
    }

    // =========================================================================
    // Cloud Servers Architecture
    // =========================================================================

    part def ApiGateway {
        port vehicleLinkPort : ~CellularLinkPort;
        port mobileApiPort : CloudApiPort;
        port servicePort : InternalServicePort;
    }

    part def TelemetryService {
        port servicePort : InternalServicePort;
        port storagePort : InternalServicePort;
    }

    part def OtaUpdateService {
        port servicePort : InternalServicePort;
    }

    part def RemoteCommandService {
        port servicePort : InternalServicePort;
    }

    part def FleetDatabase {
        port storagePort : InternalServicePort;
    }

    part def CloudServerNode {
        attribute hostname : String;
        attribute region : String;
    }

    part def CloudServerCluster {
        attribute region : String;
        attribute endpointUrl : String;

        port vehicleLinkPort : ~CellularLinkPort;
        port mobileApiPort : CloudApiPort;

        part apiGateway : ApiGateway;
        part telemetryService : TelemetryService;
        part otaService : OtaUpdateService;
        part commandService : RemoteCommandService;
        part fleetDatabase : FleetDatabase;
        part serverNodes : CloudServerNode [1..*];

        bind vehicleLinkPort = apiGateway.vehicleLinkPort;
        bind mobileApiPort = apiGateway.mobileApiPort;

        connection gatewayToTelemetry connect apiGateway.servicePort to telemetryService.servicePort;
        connection gatewayToOta connect apiGateway.servicePort to otaService.servicePort;
        connection gatewayToCommands connect apiGateway.servicePort to commandService.servicePort;
        connection telemetryToDatabase connect telemetryService.storagePort to fleetDatabase.storagePort;
    }

    // =========================================================================
    // Driver's Smartphone Architecture
    // =========================================================================

    part def VehicleCompanionApp {
        attribute appVersion : String;
        port localCommPort : InternalServicePort;
        port cloudCommPort : InternalServicePort;
    }

    part def ShortRangeTransceiver {
        port vehiclePort : ~SmartphoneLinkPort;
        port appPort : InternalServicePort;
    }

    part def MobileNetworkModem {
        port cloudPort : ~CloudApiPort;
        port appPort : InternalServicePort;
    }

    part def DriverSmartphone {
        attribute deviceId : String;
        attribute osVersion : String;

        port vehiclePort : ~SmartphoneLinkPort;
        port cloudPort : ~CloudApiPort;

        part companionApp : VehicleCompanionApp;
        part shortRangeTransceiver : ShortRangeTransceiver;
        part mobileModem : MobileNetworkModem;

        bind vehiclePort = shortRangeTransceiver.vehiclePort;
        bind cloudPort = mobileModem.cloudPort;

        connection appToShortRange connect companionApp.localCommPort to shortRangeTransceiver.appPort;
        connection appToModem connect companionApp.cloudCommPort to mobileModem.appPort;
    }

    // =========================================================================
    // Top-Level Connected Vehicle System
    // =========================================================================

    part def ConnectedVehicleEcosystem {
        part vehicle : Vehicle;
        part cloudServers : CloudServerCluster;
        part driverSmartphone : DriverSmartphone;

        interface vehicleCloudLink : VehicleCloudInterface
            connect vehicle.cellularPort to cloudServers.vehicleLinkPort;

        interface vehicleSmartphoneLink : VehicleSmartphoneInterface
            connect vehicle.smartphonePort to driverSmartphone.vehiclePort;

        interface smartphoneCloudLink : SmartphoneCloudInterface
            connect driverSmartphone.cloudPort to cloudServers.mobileApiPort;
    }

    part connectedVehicleSystem : ConnectedVehicleEcosystem;

    view overView : GeneralView {
        expose Vehicle::**;
        @DiagramLayout { data = "v1;dir=TB;ar=1.59;n:Vehicle::ApiGateway@1049,282;n:Vehicle::CloudServerNode@-306,95;n:Vehicle::ConnectedVehicleEcosystem/Vehicle::ConnectedVehicleEcosystem::cloudServers@-13,56;n:Vehicle::ConnectedVehicleEcosystem/Vehicle::ConnectedVehicleEcosystem::cloudServers/Vehicle::CloudServerCluster::apiGateway@-13,56;n:Vehicle::ConnectedVehicleEcosystem/Vehicle::ConnectedVehicleEcosystem::cloudServers/Vehicle::CloudServerCluster::commandService@-13,56;n:Vehicle::ConnectedVehicleEcosystem/Vehicle::ConnectedVehicleEcosystem::cloudServers/Vehicle::CloudServerCluster::fleetDatabase@-13,56;n:Vehicle::ConnectedVehicleEcosystem/Vehicle::ConnectedVehicleEcosystem::cloudServers/Vehicle::CloudServerCluster::otaService@-13,56;n:Vehicle::ConnectedVehicleEcosystem/Vehicle::ConnectedVehicleEcosystem::cloudServers/Vehicle::CloudServerCluster::serverNodes@-13,56;n:Vehicle::ConnectedVehicleEcosystem/Vehicle::ConnectedVehicleEcosystem::cloudServers/Vehicle::CloudServerCluster::telemetryService@-13,56;n:Vehicle::ConnectedVehicleEcosystem/Vehicle::ConnectedVehicleEcosystem::driverSmartphone@0,22;n:Vehicle::ConnectedVehicleEcosystem/Vehicle::ConnectedVehicleEcosystem::driverSmartphone/Vehicle::DriverSmartphone::companionApp@-58,24;n:Vehicle::ConnectedVehicleEcosystem/Vehicle::ConnectedVehicleEcosystem::driverSmartphone/Vehicle::DriverSmartphone::mobileModem@-50,22;n:Vehicle::ConnectedVehicleEcosystem/Vehicle::ConnectedVehicleEcosystem::driverSmartphone/Vehicle::DriverSmartphone::shortRangeTransceiver@3,67;n:Vehicle::DriverSmartphone@-1209,-960;n:Vehicle::DriverSmartphone/Vehicle::DriverSmartphone::companionApp@-1209,-960;n:Vehicle::DriverSmartphone/Vehicle::DriverSmartphone::mobileModem@-1209,-960;n:Vehicle::DriverSmartphone/Vehicle::DriverSmartphone::shortRangeTransceiver@-1209,-960;n:Vehicle::MobileNetworkModem@-368,-513;n:Vehicle::OtaUpdateService@404,107;n:Vehicle::ShortRangeTransceiver@-368,-513;n:Vehicle::TelemetryService@767,190;n:Vehicle::Vehicle/Vehicle::Vehicle::bodyController@0,14;n:Vehicle::Vehicle/Vehicle::Vehicle::infotainment@1,-69;n:Vehicle::Vehicle/Vehicle::Vehicle::powertrain@9,-69;n:Vehicle::Vehicle/Vehicle::Vehicle::telematicsUnit@0,-9;n:Vehicle::VehicleCompanionApp@279,-393;p:Vehicle::ConnectedVehicleEcosystem/Vehicle::ConnectedVehicleEcosystem::cloudServers.mobileApiPort@T:0.20;p:Vehicle::ConnectedVehicleEcosystem/Vehicle::ConnectedVehicleEcosystem::cloudServers.vehicleLinkPort@T:0.80;p:Vehicle::ConnectedVehicleEcosystem/Vehicle::ConnectedVehicleEcosystem::driverSmartphone.vehiclePort@T:0.52;p:Vehicle::ConnectedVehicleEcosystem/Vehicle::ConnectedVehicleEcosystem::vehicle.cellularPort@B:0.79;p:Vehicle::ConnectedVehicleEcosystem/Vehicle::ConnectedVehicleEcosystem::vehicle.smartphonePort@B:0.25"; }
    }
}
