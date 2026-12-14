library package AutomotiveAutosar {
    doc
    /*
     * Native Syssur AUTOSAR Classic & Adaptive modeling metadata library
     * enabling strict opt-in translation of annotated ECUs, SWCs, ports,
     * interfaces, data types, and runnables into XSD-validated ARXML.
     */

    library package AUTOSAR {
        private import ScalarValues::*;

        metadata def Ecu {
            doc /* Marks a SysML v2 part def / usage as an AUTOSAR ECU (`ECU-INSTANCE` / `MACHINE`). */
            attribute ecuName : String [0..1];
            attribute platform : String [0..1];
            attribute busType : String [0..1];
            attribute autosarVersion : String [0..1];
            attribute asilLevel : String [0..1];
        }

        metadata def SwComponent {
            doc /* Marks a SysML v2 part def as an AUTOSAR SW-C (`Application`, `SensorActuator`, `Service`, `ComplexDeviceDriver`, `Composition`, or `Adaptive`). */
            attribute componentKind : String [0..1];
            attribute shortName : String [0..1];
            attribute category : String [0..1];
            attribute periodMs : Real [0..1];
        }

        metadata def Runnable {
            doc /* Marks a SysML v2 action inside a `@SwComponent` as a `RUNNABLE-ENTITY`. */
            attribute symbol : String [0..1];
            attribute periodMs : Real [0..1];
            attribute canBeInvokedConcurrently : Boolean [0..1];
        }

        metadata def SenderReceiver {
            doc /* Marks a SysML v2 port def or item def as a Classic `SENDER-RECEIVER-INTERFACE`. */
            attribute interfaceName : String [0..1];
            attribute isService : Boolean [0..1];
        }

        metadata def ClientServer {
            doc /* Marks a SysML v2 port def or interface def as a Classic `CLIENT-SERVER-INTERFACE`. */
            attribute interfaceName : String [0..1];
            attribute isService : Boolean [0..1];
        }

        metadata def ServiceInterface {
            doc /* Marks a SysML v2 port def or interface def as an Adaptive `SERVICE-INTERFACE` (SOME/IP). */
            attribute interfaceName : String [0..1];
            attribute serviceId : Integer [0..1];
            attribute majorVersion : Integer [0..1];
            attribute minorVersion : Integer [0..1];
            attribute protocol : String [0..1];
        }

        metadata def AutosarDataType {
            doc /* Configures AUTOSAR `IMPLEMENTATION-DATA-TYPE` mapping (`uint8`, `uint16`, `uint32`, `sint32`, `float32`, `float64`, `boolean`). */
            attribute baseType : String;
            attribute bitLength : Integer [0..1];
            attribute signed : Boolean [0..1];
        }
    }
}
