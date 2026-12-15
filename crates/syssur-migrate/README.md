# `syssur-migrate`

Pure-Rust (Native & WebAssembly) OMG Part 2b SysML v1 → SysML v2 migration engine supporting structural, requirements, parametrics, behavioral, and diagram-to-view conversion.

## Supported Input Dialects (`src/loader.rs`, `src/v1_ir.rs`, `src/diagrams.rs`)
- **OMG SysML v1 / UML 2.5.1 XMI (`.xmi`)**
- **Eclipse Papyrus (`.uml` + `.notation` or `.zip`)** — including automatic sibling `.notation` discovery on Desktop/CLI
- **Cameo Systems Modeler / MagicDraw (`.mdzip` / `.xml`)** — including `<ownedDiagram>` / `<mdElement elementClass="Diagram">` geometry & waypoints
- **Enterprise Architect XMI (`.xmi` / `.xml`)** — including `<xmi:Extension extender="Enterprise Architect"><diagrams>`

## Transformation Pipeline
- **Structural, Requirements & Parametrics (`src/transform.rs`)**: Packages, Blocks (`part def`), Classes (`occurrence def`), Part/Value/Reference/Shared properties, Ports (`InterfaceBlock` → `port def`, `ProxyPort`/`FullPort`/`FlowPort` with `~` conjugation), Connectors/ItemFlows, ValueTypes/Units, Signals (`item def`), Enumerations, ConstraintBlocks (`constraint def` + `assert constraint`), Requirements & traceability (`satisfy`, `verify`, `«TestCase»` → `verification def`), Allocations, Instances/Slots, Generalization/Subsetting/Redefinition, and opt-in `@MigrationSource(xmiId=...)`.
- **Behavioral Mapping (`src/behavior_emit.rs`)**:
  - `StateMachine` → `state def` (including orthogonal `parallel` regions, `entry`/`do`/`exit`, pseudostates, transitions, and auto-synthesized signal `item def`s).
  - `Activity` → `action def` (parameters, `decide`/`merge`/`fork`/`join`, call/opaque/accept/send actions, pins, `ControlFlow`, `ObjectFlow`, swimlane partitions).
  - `Interaction` → `SequenceView`-compatible `occurrence def` (lifelines, ordered `event occurrence`s, messages, `alt`/`opt`/`loop`/`par` combined fragments).
  - `Operation` → typed `action`, `UseCase`/`Actor` → `use case def` (`include`/`extend`).
- **Diagram-to-View & `@DiagramLayout` `v2` (`src/views_emit.rs`)**: Emits `views.sysml` (`StandardViewDefinitions::*` views + `expose` clauses + normalized absolute `@DiagramLayout { data = "v2;..."; }`), with independent `include_diagrams` and `include_layouts` flags.
- **Workspace Modes & Reporting (`src/workspace.rs`, `src/report.rs`)**: **New Workspace** and **Extend Current Workspace** (collision resolution: `Rename` / `Merge` / `Skip`), auto-validation against `syssur-lang`'s embedded OMG `2026-10` stdlib, and JSON/Markdown Migration Reports.

## Targets & Testing
- Portable pure Rust (`native` + `wasm32-unknown-unknown`).
- Run unit tests:
  ```bash
  cargo test -p syssur-migrate
  ```
