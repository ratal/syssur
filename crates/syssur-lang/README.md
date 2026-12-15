# `syssur-lang`

SysML v2 language engine, OMG standard & Syssur domain library bundle, semantic analyzer, solver bridge, and domain engineering modules.

## Architecture & Modules
- **Parser & AST Extraction (`src/lib.rs`, `src/ast_util.rs`, `src/extract/`)**: Adapter over `Open-MBEE/sysml-toolkit` (`sysmlv2-syntax`, `sysmlv2-model`, `sysmlv2-lint`, native `sysmlv2-solve`) extracting `structure`, `behavior`, `requirements`, `views`, and `metadata` into `syssur_model::DefinitionGraph`.
- **Embedded Libraries (`src/stdlib_catalog.rs`, `src/resolve.rs`)**: Compressed embedded OMG SysML v2 `2026-10` Standard Library plus Syssur domain libraries:
  - `AutomotiveSafety::ISO26262`
  - `AutomotiveCybersecurity::ISO21434`
  - `Variability::MBPLE`
  - `Traceability::SuspectLinks`
  - `RequirementsEngineering`
  - `AutomotiveAutosar::AUTOSAR`
  - Ambient metadata (`@DiagramLayout`, `@AlmItem`, `@MigrationSource`, `@GitDependency`).
- **Editor Services (`src/highlight.rs`, `src/completion.rs`, `src/lint.rs`)**: AST syntax highlighting, context-aware autocomplete, and `sysmlv2-lint` diagnostics with Quick Fixes.
- **Expression, Unit & SMT Evaluation (`src/eval.rs`, `src/units.rs`)**: Scoped SysML v2 expression evaluator, dimensional unit conversion, Interval Propagation, and optional Z3 SMT solving (`sysmlv2-solve`).
- **Functional Safety — ISO 26262 (`src/safety.rs`, `src/safety_smt.rs`, `src/safety_analysis.rs`)**: HARA extraction & lint, formal SMT/interval verification of ASIL decompositions & Freedom From Interference (FFI/CCF), automated FMEA/FMECA (RPN, AIAG-VDA Action Priority, residual FIT), and FTA (IEC 61025 gates, Minimal Cut Sets, PMHF, SVG/Mermaid/Open-PSA XML).
- **Automotive Cybersecurity — ISO/SAE 21434 (`src/cyber.rs`)**: Asset/threat discovery, S/F/O/P impact & Attack Potential/Feasibility/CAL 1..4 scoring, MITRE CWE multi-hop attack trees & SVG rendering, and 7-category UNECE R155 Annex 5 compliance checking.
- **Variability / MBPLE (`src/variability.rs`)**: Native `variation`/`variant` extraction, embedded MRV CSP/SAT solver (Native & WASM) + native Z3 constraint verification, and `.sysml` variant materialization.
- **Requirements Engineering & Suspect Links (`src/req_engineering.rs`, `src/suspect.rs`)**: Configurable hierarchical auto-numbering (`@IdScheme`), duplicate-ID lint, hybrid glossary (`@GlossaryTerm`), EN/FR INCOSE/EARS quality scoring & constraint formalization, and SHA-256 `@SuspectBaseline` direct/transitive suspect link detection across `Satisfy` and `Verify`.
- **Normative Interchange (`src/interchange.rs`, `src/rdf.rs`)**: OMG Compact/Full JSON, XMI 2.5.1, `.kpar` archive import/export, and OSLC semantic **RDF/Turtle (`.ttl`)**, **JSON-LD (`.jsonld`)**, and **RDF/XML** exports.

## Targets & Testing
- Portable pure Rust (`native` + `wasm32-unknown-unknown`; Z3 SMT solver automatically enabled on native).
- Run unit tests:
  ```bash
  cargo test -p syssur-lang
  ```
