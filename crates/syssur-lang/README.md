# `syssur-lang`

Core SysML v2 language engine, OMG standard & Syssur domain library bundle, AST extraction, semantic resolution, editor services, and normative interchange — free of Z3 (`sysmlv2-solve`) and domain analysis engines (which live in [`syssur-analysis`](../syssur-analysis/README.md)).

## Architecture & Modules
- **Parser & AST Extraction (`src/lib.rs`, `src/ast_util.rs`, `src/extract/`)**: Adapter over `Open-MBEE/sysml-toolkit` (`sysmlv2-syntax`, `sysmlv2-model`, `sysmlv2-lint`) extracting `definitions`, `usages`, `members`, `structure`, `behavior`, `requirements`, `views`, `geometry`, `metadata`, and Section 8.3 `projection` into `syssur_model::DefinitionGraph`.
- **Embedded Libraries (`src/stdlib_catalog.rs`, `src/resolve.rs`)**: Compressed embedded OMG SysML v2 `2026-10` Standard Library plus Syssur domain libraries (`AutomotiveSafety::ISO26262`, `AutomotiveCybersecurity::ISO21434`, `Variability::MBPLE`, `Traceability::SuspectLinks`, `RequirementsEngineering`, `AutomotiveAutosar::AUTOSAR`) and ambient metadata (`@DiagramLayout`, `@AlmItem`, `@MigrationSource`, `@GitDependency`).
- **Editor Services (`src/highlight.rs`, `src/completion.rs`, `src/lint.rs`)**: AST syntax highlighting, context-aware autocomplete, and `sysmlv2-lint` diagnostics with Quick Fixes.
- **Units & Visibility (`src/units.rs`, `src/visibility.rs`)**: Dimensional unit conversion and `WhiteBox`/`BlackBox`/`Deny` visibility projections.
- **Normative Interchange (`src/interchange.rs`, `src/rdf.rs`)**: OMG Compact/Full JSON, XMI 2.5.1, and OSLC semantic **RDF/Turtle (`.ttl`)**, **JSON-LD (`.jsonld`)**, and **RDF/XML** exports. KPAR export emits homogeneous `.sysml` (SysML) or `.kerml` (KerML) archives with normative `.project.json`, `.meta.json`, metamodel URI, and SHA-256 checksums; import validates the complete package and accepts both OMG KPAR kinds.

## Targets & Testing
- Portable pure Rust (`native` + `wasm32-unknown-unknown`, zero Z3 dependency).
- Run unit tests:
  ```bash
  cargo test -p syssur-lang
  ```
