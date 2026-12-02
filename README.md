# Syssur

**Syssur** is a multi-platform (Native Desktop + Browser/WASM) **Model-Based Systems Engineering (MBSE)** platform written in **Rust**, using **SysML v2** as a human- and LLM-readable *Everything-as-Code* foundation.

See [SYSSUR_PLAN.md](SYSSUR_PLAN.md) for the full architecture and phased roadmap.

## Key Features

- **Desktop & WebAssembly IDE (`syssur-app`)**: Dockable `egui` + `wgpu` workspace combining a multi-file `.sysml` text editor, interactive diagrams, Table 24/25 view editing (`expose`, `filter`, `render`, `satisfy viewpoint`, base views), Open/Save/Save As for `.sysml` files and workspace folders, undo/redo history, and multi-language UI support.
- **Deterministic Layout & Inline `@DiagramLayout` Persistence (`syssur-layout`, `syssur-cmd`)**: Layered/tree auto-layout with border port pinning, orthogonal wire routing, interactive node positioning and manual wire-segment dragging, plus explicit **Save Layout** persisting single-line standard SysML v2 `@DiagramLayout { data = "..."; }` metadata inside `view { ... }` blocks (consumed by GUI, CLI, and exporters).
- **Diagram & Interchange Exports (`syssur-export`, `syssur-lang`)**: Pure-Rust SVG and PNG (`resvg`/`tiny-skia`) rendering with Light/Dark themes and PNG scale control, PlantUML, and Mermaid diagram exports, alongside `.kpar`, compact/full JSON, XMI, and formatted `.sysml` outputs.
- **Built-in AI Assistant (`syssur-app`)**: Interactive chat assistant supporting OpenAI, Anthropic Claude, Google Gemini, Ollama, LM Studio, OpenRouter, and Mistral, equipped with live agentic SysML v2 workspace tools and single-step undo.
- **Headless CI/CD CLI & MCP Server (`syssur-cli`)**: `syssur` binary for `check`, `lint`, `trace`, `verify`, `impact`, `export`, `fmt`, `exec` (sandboxed Rhai Code Mode), and `mcp` (JSON/SARIF CI reporting and RBAC policy enforcement).
- **Real-Time Collaboration (`syssur-collab`, `syssur-store`, `syssur-server`)**: Per-file `loro` CRDT collaboration over `axum` WebSockets with SQLite snapshot/delta persistence and Git-friendly `.sysml` materialization.

## Workspace Crates

- [`crates/syssur-model`](crates/syssur-model) — Core domain types (`ElementId`, `InstancePath`, `DefinitionGraph`, `InstanceTree`, `ViewFilter`, `TraceabilityGraph`, inline `DiagramLayout`)
- [`crates/syssur-lang`](crates/syssur-lang) — Adapter over `Open-MBEE/sysml-toolkit` (`sysmlv2-syntax`) for parsing, diagnostics, formatting, interchange exports, and span-anchored extraction
- [`crates/syssur-layout`](crates/syssur-layout) — 100% deterministic `dagre` layout (canonical AST-span pre-sorter), border port pinning, orthogonal/manual wire router, and `@DiagramLayout` codec
- [`crates/syssur-cmd`](crates/syssur-cmd) — Unified command engine (`SyssurCommand`, span-anchored `.sysml` text edits, undo/redo history)
- [`crates/syssur-export`](crates/syssur-export) — Pure-Rust diagram scene builder and SVG, PNG (`resvg`/`tiny-skia`), PlantUML, and Mermaid exporters
- [`crates/syssur-collab`](crates/syssur-collab) — Per-file `loro` CRDT collaboration and presence
- [`crates/syssur-store`](crates/syssur-store) — Async `ProjectStore` trait with SQLite (`sqlx`) implementation (PostgreSQL-ready schema) and pure `.sysml` Git materializer
- [`crates/syssur-server`](crates/syssur-server) — `axum` HTTP/WebSocket live sync hub
- [`crates/syssur-cli`](crates/syssur-cli) — Headless CI/CD CLI (`syssur`), Rhai Code Mode runner, and SysML v2 MCP server (`syssur mcp` / `syssur-mcp`)
- [`crates/syssur-app`](crates/syssur-app) — Pure Rust `egui` + `wgpu` (`eframe` + `egui_dock` + `rstar`) desktop & WASM graphical editor with built-in AI assistant

## Quick Start

```bash
# Run the full workspace test suite
cargo test --workspace

# Launch the desktop GUI
cargo run -p syssur-app

# Verify WebAssembly compilation
cargo check -p syssur-app --target wasm32-unknown-unknown

# Run headless CI/CD checks (lint + traceability + constraint verification)
cargo run -p syssur-cli --bin syssur -- --workspace examples/rover-system check

# Export all diagram views as SVG
cargo run -p syssur-cli --bin syssur -- --workspace examples/rover-system export --format svg --all-views --out ./out

# Start the SysML v2 MCP server (Code Mode)
cargo run -p syssur-cli --bin syssur -- --workspace examples/rover-system mcp

# Start the collaborative sync server
cargo run -p syssur-server
```

## License

Syssur is dual-licensed under either:

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or <http://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <http://opensource.org/licenses/MIT>)

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions.
