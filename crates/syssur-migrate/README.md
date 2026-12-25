# `syssur-migrate`

Pure-Rust (Native & WebAssembly) bounded OMG Part 2b SysML v1 → SysML v2 migration utility supporting structural, requirements, parametrics, behavioral, and diagram-to-view conversion.

The conformance layer separately embeds the complete 903-unit Part 2b contract,
a metaclass-preserving UML4SysML source model, the `Mapping` /
`UniqueMapping` / `MainMapping` / `Factory` / `Initializer` runtime contract, and
the Clause 7.3.2 `SysMLv1Library`. These are audited independently from the
legacy product emitter. The contract evaluator executes all 78 initializers, 43
factories, and 782 mapping definitions, recording complete versus partial
operation evidence and rejecting recursive dependency cycles. The release
certificate still fails because independent PDF-reviewed target facts, the Part
2a prerequisite, and several pinned PDF requirements remain incomplete.

The machine-readable, intentionally partial coverage contract is
[`mapping-subset.json`](mapping-subset.json). It is keyed by V1 element/mapping rule and records support level, target kind, dependencies, and limitations. It is not a claim of complete Part 2b conformance.

## Supported Input Dialects (`src/loader.rs`, `src/v1_ir.rs`, `src/diagrams.rs`)
- **OMG SysML v1 / UML 2.5.1 XMI (`.xmi`)**
- **Eclipse Papyrus (`.uml` + `.notation` or `.zip`)** — including automatic sibling `.notation` discovery on Desktop/CLI
- **Cameo Systems Modeler / MagicDraw (`.mdzip` / `.xml`)** — including `<ownedDiagram>` / `<mdElement elementClass="Diagram">` geometry & waypoints
- **Enterprise Architect XMI (`.xmi` / `.xml`)** — including `<xmi:Extension extender="Enterprise Architect"><diagrams>`

## Transformation Pipeline
- **Structural, Requirements & Parametrics (`src/transform/`)**: Packages, Blocks (`part def`), Classes (`occurrence def`), Associations/AssociationClasses (`connection def` with typed ends), InformationItems (`item def`), Part/Value/Reference/Shared properties, Ports (`InterfaceBlock` → `port def`, `ProxyPort`/`FullPort`/`FlowPort` with `~` conjugation), Connectors/ItemFlows, ValueTypes/Units, Signals (`item def`), Enumerations, ConstraintBlocks and executable common-subset constraints (`assert constraint` result expression), Requirements & traceability (`satisfy`, embedded TestCase `verify`, DeriveReqt derivation connections, and explicitly classified Trace/fallback Verify/Allocation dependencies), Instances/Slots, Generalization/Subsetting/Redefinition, and opt-in `@MigrationSource(xmiId=...)`.
- **Behavioral Mapping (`src/behavior_emit.rs`)**:
  - `StateMachine` → `state def` (including orthogonal `parallel` regions, `entry`/`do`/`exit`, pseudostates, transitions, and auto-synthesized signal `item def`s).
  - `Activity` → `action def` (parameters, `decide`/`merge`/`fork`/`join`, call/opaque/accept/send actions, pins, `ControlFlow`, `ObjectFlow`, swimlane partitions).
  - `Interaction` → `SequenceView`-compatible `occurrence def` (lifelines, ordered `event occurrence`s, messages, `alt`/`opt`/`loop`/`par` combined fragments).
  - `Operation` → typed `action`, `UseCase`/`Actor` → `use case def` (`include`/`extend`).
- **Diagram-to-View & `@DiagramLayout` `v2` (`src/views_emit.rs`)**: Emits `views.sysml` (`StandardViewDefinitions::*` views + `expose` clauses + normalized absolute `@DiagramLayout { data = "v2;..."; }`), with independent `include_diagrams` and `include_layouts` flags.
- **Workspace Modes & Reporting (`src/workspace.rs`, `src/report.rs`)**: **New Workspace** and **Extend Current Workspace** (collision resolution: `Rename` / `Merge` / `Skip`), auto-validation against `syssur-lang`'s embedded OMG `2026-10` stdlib, and JSON/Markdown Migration Reports.

## Boundaries and strict mode

- A non-target-language constraint is preserved as a `TextualRepresentation` AST member; migration never substitutes `true`.
- Trace and Verify without a TestCase owner are nonnormative `SysMLv1Library`-annotated dependencies. Classifier/non-feature allocations use the same explicit fallback. These retain identity and endpoints but are not claimed as native SysML v2 semantics.
- `strict: true` rejects unmapped, approximated, partial/nonnormative, and validation-error outcomes. Intentionally skipped standard/tool profiles remain allowed.
- Omitted areas include complete OCL semantics, arbitrary opaque bodies, all UML association ownership/navigability rules, exact tool-specific diagram semantics, and the full behavior/profile surface of Part 2b. Each report row carries its manifest rule, support level, target kind, and limitations.
- `transform_v1_to_canonical` is the abstract contract-evaluator path. It is not
  yet the product emitter and does not make partial expression evidence a
  conformance claim.

## Targets & Testing
- Portable pure Rust (`native` + `wasm32-unknown-unknown`).
- Run unit tests:
  ```bash
  cargo test -p syssur-migrate
  ```
