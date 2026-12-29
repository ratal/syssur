# `syssur-cli`

Headless CI/CD CLI (`syssur`), sandboxed Rhai Code Mode runner, RBAC policy engine, and SysML v2 Model Context Protocol server (`syssur mcp` / `syssur-mcp`).

## Binaries & Modules
- **`syssur` CLI (`src/main.rs`, `src/workspace.rs`, `src/analysis.rs`)**:
  - Core QA & CI/CD: `check`, `lint` (JSON / SARIF), `trace`, `verify --solve` (Interval + Z3 SMT), `impact`, `fmt`, `deps` (cross-repo pinned Git lockfiles), `sync-permissions` (GitHub/GitLab/Gitea → RBAC JSON).
  - Exports: `export` (`kpar`, `compact-json`, `full-json`, `xmi`, `rdf-turtle`, `json-ld`, `svg`, `png`, `plantuml`, `mermaid`, `arxml`, `docx`, `pdf`, `html`, `md`).
  - Document Generation (`src/doc.rs`): `doc presets`, `doc init-spec`, `doc generate` (Word `.docx` with vector SVG & corporate template merge, vector PDF with CJK support, HTML5, Markdown).
  - Domain Workflows: `sim` (`run`, `fmu`, `trade-study`, `monte-carlo`, `solver`), `safety` (`fmea`, `fta`), `cyber` (`tara`, `attack-paths`, `check`), `mbple`, `suspect` (`status`, `baseline`, `ack`), `req` (`check`, `number`, `glossary`, `formalize`), `alm` (`src/alm.rs`), and `migrate` (`src/migrate.rs`).
- **MCP Server (`src/mcp/`, `src/bin/syssur_mcp.rs`)**: `stdio` and Streamable HTTP transports supporting **Code Mode** and **Hybrid Mode (36 tools)** covering workspace queries, edits, verification, ALM sync, SysML v1 migration, safety/cyber/MBPLE/requirements, AUTOSAR ARXML, simulation, and `generate_document`.
- **Sandboxed Rhai Code Mode (`src/code_mode.rs`)**: Safe, bounded Rhai execution environment with transactional dry-run/commit/rollback, batch queries, diagram/semantic/document exports (`syssur.generate_document`), and SIL/FMI scripting APIs.
- **RBAC Policy Engine (`src/policy.rs`)**: Role (`Viewer`, `Verifier`, `Editor`, `Admin`) and package visibility (`WhiteBox`, `BlackBox`, `Deny`) enforcement across CLI, MCP, and Code Mode (`policy_filtered_graph`).

## Quick Start & Testing
```bash
cargo run -p syssur-cli --bin syssur -- --workspace examples/rover-system check
cargo run -p syssur-cli --bin syssur -- --workspace examples/rover-system doc generate --preset sdd --format docx --out sdd.docx
cargo run -p syssur-cli --bin syssur -- --workspace examples/rover-system mcp --mode hybrid

# Streamable HTTP. Non-loopback addresses require a bearer token.
cargo run -p syssur-cli --bin syssur -- --workspace examples/rover-system mcp --http 127.0.0.1:8091

cargo test -p syssur-cli
```
