# `syssur-analysis`

Domain engineering analysis engines, expression evaluation, and interval/Z3 SMT verification extracted from `syssur-lang` so core parser/export/migration/AUTOSAR/simulation crates do not depend on `sysmlv2-solve` (Z3).

## Architecture & Modules
- **Shared CSV Helper (`src/csv.rs`)**: Single RFC 4180 `csv_escape` helper used by all domain report exporters.
- **Expression, Unit & SMT Evaluation (`src/eval.rs`)**: Scoped SysML v2 expression evaluator, dimensional unit conversion, Interval Propagation, and optional Z3 SMT solving (`sysmlv2-solve` gated on `cfg(not(target_arch = "wasm32"))`).
- **Functional Safety — ISO 26262 (`src/safety/`, `src/safety_smt/`, `src/safety_analysis/`)**:
  - `safety/`: HARA extraction & ISO 26262 normative lint (`types.rs`, `hara.rs`, `lint_export.rs`).
  - `safety_smt/`: Formal SMT/interval verification of ASIL decompositions & Freedom From Interference (`specs.rs`, `eval_proof.rs`, `arch_index.rs`).
  - `safety_analysis/`: Automated hybrid FMEA/FMECA (RPN, AIAG-VDA AP, residual FIT) and IEC 61025 FTA (Minimal Cut Sets, PMHF, SVG/Mermaid/Open-PSA XML) (`types.rs`, `fmea.rs`, `fta.rs`, `export.rs`).
- **Automotive Cybersecurity — ISO/SAE 21434 (`src/cyber/`)**: Asset/threat discovery, S/F/O/P impact & Attack Potential/Feasibility/CAL 1..4 scoring, MITRE CWE multi-hop attack trees & SVG rendering, and 7-category UNECE R155 Annex 5 compliance checking.
- **Variability / MBPLE (`src/variability/`)**: Native `variation`/`variant` extraction, embedded MRV CSP/SAT solver (Native & WASM), native Z3 verification, and `.sysml` variant materialization.
- **Requirements Engineering (`src/req_engineering/`)**: Configurable hierarchical auto-numbering (`@IdScheme`), duplicate-ID lint, hybrid glossary (`@GlossaryTerm`), EN/FR INCOSE/EARS quality scoring, and constraint formalization edit plans.
- **Traceability Suspect Links (`src/suspect/`)**: SHA-256 `@SuspectBaseline` direct & transitive suspect link detection across `Satisfy` and `Verify`, acknowledgement/reflag edit plans, and lint rules.
- **Workspace Enrichment (`src/lib.rs`, `src/coordinator.rs`)**: `enrich_workspace_diagnostics`, workspace parse/analyze entry points, and a bounded generation-tagged cache that reuses immutable live-analysis snapshots for identical inputs.

## Targets & Testing
- Portable pure Rust (`native` + `wasm32-unknown-unknown`; Z3 SMT solver enabled automatically on native).
- Run unit tests:
  ```bash
  cargo test -p syssur-analysis
  ```
