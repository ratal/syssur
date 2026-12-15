# `syssur-cmd`

Unified typed command engine translating high-level modeling operations from the GUI, CLI, AI Assistant, MCP Server, ALM sync, and SysML v1 migrator into minimal span-anchored `.sysml` text edits.

## Responsibilities & Modules
- **Command Catalog (`src/command.rs`)**: Typed `SyssurCommand` enum covering element creation/deletion/renaming, def ↔ usage conversion, attributes/ports/connections, requirements & traceability (`satisfy`/`verify`), views & `expose`/filter clauses, inline `@DiagramLayout` persistence, `@AlmItem` updates, and raw text replacements.
- **Span-Anchored Edit Planner (`src/planner.rs`, `src/scanner.rs`, `src/attributes.rs`, `src/views.rs`, `src/transforms.rs`)**: Computes minimal byte-range `TextEdit` patches preserving existing comments, formatting, and untouched declarations.
- **Formatting Helpers (`src/format.rs`)**: Indentation and canonical SysML v2 declaration formatting.
- **Undo / Redo History (`src/history.rs`)**: Transactional multi-file edit history with single-step rollback for AI turns, migrations, ALM sync, and interactive canvas actions.

## Targets & Testing
- Portable pure Rust (`native` + `wasm32-unknown-unknown`).
- Run unit tests:
  ```bash
  cargo test -p syssur-cmd
  ```
