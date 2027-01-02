# `syssur-model`

Core domain data model shared across every Syssur crate (Native Desktop, Server, CLI, and WebAssembly).

## Responsibilities
- **Stable Identity (`src/ids.rs`)**: `ElementId`, `QualifiedName`, `InstancePath`, and source byte `Span` anchors used to keep diagram nodes, traceability links, and CRDT edits aligned with canonical `.sysml` text.
- **SysML v2 Semantic Elements (`src/elements.rs`)**: Typed representations for packages, parts, ports, interfaces, connections, attributes, actions, states, transitions, occurrences/sequences, use cases, requirements, constraints, verifications, views, viewpoints, comments, and metadata annotations (`@DiagramLayout`, `@AlmItem`, `@MigrationSource`, safety/cyber/MBPLE/AUTOSAR metadata).
- **Definition Graph (`src/graph.rs`, `src/semantic.rs`, `src/query.rs`)**: Workspace-wide `DefinitionGraph`, the uniform `SemanticGraph`, immutable owner/metaclass/name/relationship indexes, and inheritance/redefinition helpers. Build indexes after graph mutation and reuse them for one snapshot operation; indexes are deliberately not serialized.
- **Instance Expansion (`src/instance.rs`)**: Deterministic `InstanceTree` expansion respecting multiplicities and contextual usages without duplicating definitions.
- **View Filtering (`src/filter.rs`)**: `ViewFilter` and `expose` pattern matching (`Pkg::*`, `Pkg::**`, element filters) aligned with OMG SysML v2 Standard View Definitions (Table 24/25).
- **Build & Version Provenance (`src/version.rs`)**: Compile-time semver, Git SHA, dirty flag, and target metadata (`BuildInfo`) consumed by `syssur-app`, `syssur`, `syssur-mcp`, and `syssur-server`.

## Targets & Testing
- Portable pure Rust (`native` + `wasm32-unknown-unknown`).
- Run unit tests:
  ```bash
  cargo test -p syssur-model
  ```
- Model queries, parsing and index construction are benchmarked by
  `cargo bench -p syssur-lang --bench model_and_parse`.
