# `syssur-lang`

Core SysML v2 language engine, OMG standard & Syssur domain library bundle, AST extraction, semantic resolution, editor services, and normative interchange — free of Z3 (`sysmlv2-solve`) and domain analysis engines (which live in [`syssur-analysis`](../syssur-analysis/README.md)).

## Architecture & Modules
- **Canonical Model (`src/canonical.rs`)**: Every toolkit resolved authored element, including unnamed/synthetic rows, is retained with normative IDs, metaclass/property facts, ownership, references, relationship endpoints, source spans, implied status, and workspace derived/full-JSON facts. Imported library rows retain their explicit metamodel graph; generic schema-aware CRUD and transactional invariant checks are provided by `syssur_model::CanonicalModel`. `WorkspaceParseResult::canonical` is the authoritative parse boundary.
- **Parser & AST Extraction (`src/lib.rs`, `src/ast_util.rs`, `src/extract/`)**: Adapter over `Open-MBEE/sysml-toolkit` (`sysmlv2-syntax`, `sysmlv2-model`, `sysmlv2-lint`) extracting a compatibility `syssur_model::DefinitionGraph` projection for diagrams and analyses.
- **Embedded Libraries (`src/stdlib_catalog.rs`, `src/resolve.rs`)**: Compressed embedded OMG SysML v2 `2026-10` Standard Library plus Syssur domain libraries (`AutomotiveSafety::ISO26262`, `AutomotiveCybersecurity::ISO21434`, `Variability::MBPLE`, `Traceability::SuspectLinks`, `RequirementsEngineering`, `AutomotiveAutosar::AUTOSAR`) and ambient metadata (`@DiagramLayout`, `@AlmItem`, `@MigrationSource`, `@GitDependency`).
- **Editor Services (`src/highlight.rs`, `src/completion.rs`, `src/lint.rs`)**: AST syntax highlighting, context-aware autocomplete, and `sysmlv2-lint` diagnostics with Quick Fixes.
- **Units & Visibility (`src/units.rs`, `src/visibility.rs`)**: Dimensional unit conversion and `WhiteBox`/`BlackBox`/`Deny` visibility projections.
- **Normative Interchange (`src/interchange.rs`, `src/interchange_phase5.rs`, `src/rdf.rs`)**: Compact/Full JSON is checked through the canonical metamodel boundary; XMI 2.5.1 import/export uses UUID-bearing nested ownership and validated metamodel namespaces. KPAR output/import enforces homogeneous model roots, exact index/checksum sets, metadata, safe relative paths, ZIP method/size bounds, and all ten pinned official archives. JSON/XMI/KPAR corruption and representative official round trips are covered by `interchange_phase5.rs`. A strict all-row XMI/library graph comparison remains partially blocked by pinned-toolkit positional UUID/owned-element differences; those cases are recorded rather than marked Part 2a-verified.
- **Snapshot Query Performance (`syssur-model/src/query.rs`, `benches/model_and_parse.rs`)**: Graph-only parsing avoids canonical interchange materialization, lint inputs borrow the original workspace buffers, and rendering/analysis can reuse immutable semantic and legacy indexes. Use the Criterion benchmark before changing a graph query or parse phase.

## Targets & Testing
- Portable pure Rust (`native` + `wasm32-unknown-unknown`, zero Z3 dependency).
- Run unit tests:
  ```bash
  cargo test -p syssur-lang
  cargo bench --locked -p syssur-lang --bench model_and_parse -- --test
  ```
