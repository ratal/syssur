# `syssur-autosar`

Pure-Rust (Native & WebAssembly) AUTOSAR Classic and Adaptive ARXML gateway backed by `autosar-data`.

## Responsibilities & Modules
- **Strict Opt-In Model Extraction (`src/extract.rs`)**: Extracts explicitly annotated SysML v2 elements from the `AutomotiveAutosar::AUTOSAR` metadata library (`@Ecu`, `@SwComponent`, `@SenderReceiver`, `@ClientServer`, `@ServiceInterface`, `@Runnable`, `@AutosarDataType`) along with ports, interfaces, and assembly connectors.
- **AUTOSAR Classic Emitter (`src/classic.rs`)**: Generates XSD-validated Classic ARXML containing `ECU-INSTANCE`, `COMPOSITION-SW-COMPONENT-TYPE`, `APPLICATION` / `SENSOR-ACTUATOR` / `SERVICE` / `CDD-SW-COMPONENT-TYPE`, `SENDER-RECEIVER-INTERFACE`, `CLIENT-SERVER-INTERFACE`, `P-PORT-PROTOTYPE` / `R-PORT-PROTOTYPE`, `ASSEMBLY-SW-CONNECTOR`, `SWC-INTERNAL-BEHAVIOR`, `RUNNABLE-ENTITY`, and `TIMING-EVENT`.
- **AUTOSAR Adaptive Emitter (`src/adaptive.rs`)**: Generates XSD-validated Adaptive ARXML containing `SERVICE-INTERFACE`, `SOMEIP-SERVICE-INTERFACE-DEPLOYMENT`, `ADAPTIVE-APPLICATION-SW-COMPONENT-TYPE`, `MACHINE`, and `EXECUTABLE`.
- **Release & Splitting Support (`src/lib.rs`)**: Supports AUTOSAR releases `R22-11`, `R23-11`, and `R24-11` in single-file or per-ECU (`split_by_ecu`) modes.

## Targets & Testing
- Portable pure Rust (`native` + `wasm32-unknown-unknown`).
- Run unit tests:
  ```bash
  cargo test -p syssur-autosar
  ```
