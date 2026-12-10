# Syssur

[![Launch Syssur Web App](https://img.shields.io/badge/Launch%20Web%20App-WASM-2563eb?style=for-the-badge&logo=webassembly&logoColor=white)](https://ratal.github.io/syssur/)
[![CI](https://github.com/ratal/syssur/actions/workflows/ci.yml/badge.svg)](https://github.com/ratal/syssur/actions/workflows/ci.yml)
[![Deploy WASM to GitHub Pages](https://github.com/ratal/syssur/actions/workflows/pages.yml/badge.svg)](https://github.com/ratal/syssur/actions/workflows/pages.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/License-MIT%20%2F%20Apache--2.0-64748b.svg)](LICENSE-MIT)

**Syssur** is a multi-platform (Native Desktop + Browser/WASM) **Model-Based Systems Engineering (MBSE)** platform written in **Rust**, using **SysML v2** as a human- and LLM-readable *Everything-as-Code* foundation.

### Downloads & Try Online

| Platform | Package | Download | Install / Launch |
| :--- | :--- | :--- | :--- |
| **Web App (Browser)** | WebAssembly + WebGL | [**Launch Syssur WASM**](https://ratal.github.io/syssur/) | Runs 100% client-side in your browser |
| **Linux (`x86_64`)** | Debian package (`.deb`) | [**syssur-linux-amd64.deb**](https://github.com/ratal/syssur/releases/download/latest/syssur-linux-amd64.deb) | `sudo apt install ./syssur-linux-amd64.deb` |
| **Windows (`x86_64`)** | Portable archive (`.zip`) | [**syssur-windows-x86_64.zip**](https://github.com/ratal/syssur/releases/download/latest/syssur-windows-x86_64.zip) | Unzip and run `syssur-app.exe` |
| **macOS (`arm64`)** | App bundle + CLI (`.zip`) | [**syssur-macos-arm64.zip**](https://github.com/ratal/syssur/releases/download/latest/syssur-macos-arm64.zip) | Unzip, open `Syssur.app` *(if Gatekeeper warns: `xattr -cr Syssur.app`)* |
| **VS Code Extension** | Prebuilt WASM Webview (`.vsix`) | [**syssur-vscode.vsix**](https://github.com/ratal/syssur/releases/download/latest/syssur-vscode.vsix) | `code --install-extension syssur-vscode.vsix` |

All packages bundle the full suite (**`syssur-app`** desktop GUI, **`syssur`** CLI, **`syssur-mcp`** MCP server, and **`syssur-server`** collaboration/ALM server) with SHA-256 verification via [**SHA256SUMS.txt**](https://github.com/ratal/syssur/releases/download/latest/SHA256SUMS.txt) and tagged builds on the [Releases](https://github.com/ratal/syssur/releases) page. The browser build runs 100% client-side via WebAssembly + WebGL (with **Rover System** and **Doorbell System** presets, Codebeamer/OSLC/ReqIF sync via `syssur-server` proxy or VS Code extension host, and optional `syssur-server` WebSocket CRDT collaboration).

> **Code Signing Policy:** Free Windows code signing provided by [SignPath.io](https://about.signpath.io/), certificate by [SignPath Foundation](https://signpath.org/). See [CODE_SIGNING_POLICY.md](CODE_SIGNING_POLICY.md) for signing governance and privacy details.

See [SYSSUR_PLAN.md](SYSSUR_PLAN.md) for the full architecture and [CHANGELOG.md](CHANGELOG.md) for release history.

## Key Features

- **Desktop & WebAssembly IDE (`syssur-app`)**: Dockable `egui` + `wgpu` workspace (`eframe` + `egui_dock`) with a compact SysON-style top toolbar, collapsible Explorer & Inspector sidebars, and bottom quick-command/history bar covering the SysML v2 view suite (**General**, **Interconnection**, **Action Flow**, **State Transition**, **Sequence**, **Use Case**, **Geometry**, **Grid**, **Browser**, and **Table 24/25** views), combining an AST syntax-highlighted `.sysml` editor, selectable/copyable diagnostics (`Copy` / `Copy All` + context menu) with one-click `sysmlv2-lint` Quick Fixes, context-aware autocomplete, interactive multi-select/group-drag diagrams (`Package` grey, `part def` blue, `part` green), jump-to-source line navigation, undo/redo history, HiDPI scaling, and modular Project Fluent (`.ftl`) multi-language UI across 9 locales (**English**, **Français**, **Deutsch**, **Español**, **Italiano**, **Português (Brasil)**, **日本語**, **简体中文**, **한국어** with OS/WASM CJK font support).
- **Verification, Expression & Unit Workbench (`syssur-app`, `syssur-lang`, `syssur-server`, `syssur-cli`)**: Dedicated **Verification** dashboard tab with satisfy/verify coverage & diagnostic KPI cards, verdict filters, jump-to-source links, an interactive scoped SysML v2 expression evaluator (`10 [mm] + 2 [cm]`, qualified model queries), cross-dimension unit converter, and **Interval Propagation + optional Z3 SMT solving** (`sysmlv2-solve`) locally on Desktop/CLI (`syssur verify --solve`) or via `syssur-server` (`POST /api/v1/verify`, `POST /api/v1/eval`) for Browser/WASM clients.
- **Deterministic Layout & Inline `@DiagramLayout` Persistence (`syssur-layout`, `syssur-cmd`)**: Layered/tree auto-layout with border port pinning, orthogonal wire routing, interactive node positioning and manual wire-segment dragging, plus explicit **Save Layout** persisting single-line ambient `@DiagramLayout { data = "..."; }` metadata inside `view { ... }` blocks without unresolved-reference warnings (consumed by GUI, CLI, and exporters).
- **Diagram & Interchange Exports (`syssur-export`, `syssur-lang`)**: Pure-Rust SVG and PNG (`resvg`/`tiny-skia`) rendering with Light/Dark themes and PNG scale control, PlantUML, and Mermaid diagram exports, alongside `.kpar`, compact/full JSON, XMI 2.5.1, **RDF/Turtle (`.ttl`)** & **JSON-LD (`.jsonld`)** OSLC semantic projections (with normative OMG §9.1 UUID v5 IRIs and `oslc_rm` traceability predicates), and formatted `.sysml` outputs.
- **Built-in AI Assistant (`syssur-app`, `vscode-syssur`)**: Interactive chat assistant supporting OpenAI, Anthropic Claude, Google Gemini, Ollama, LM Studio, OpenRouter, and Mistral, desktop CLI agent backends (`copilot`, `claude`, `gemini`, `codex`, `opencode`, `agy`), plus native enterprise GitHub Copilot via VS Code's official `vscode.lm` API when running inside `vscode-syssur` — complete with live model discovery, workspace tools, and single-step undo.
- **Bidirectional ALM, Codebeamer, OSLC & ReqIF Sync (`syssur-alm`, `syssur-app`, `syssur-server`, `syssur-cli`)**: Sync `.sysml` requirements and constraints (`@AlmItem`) with Codebeamer REST API v3 (OAuth2 PKCE/SSO + custom field discovery), OSLC-RM 2.1 / Core 3.0 + Delegated UI dialogs, and OMG ReqIF 1.2 / `.reqifz`, directly natively, via VS Code extension-host HTTP proxy, or via `syssur-server`.
- **Headless CI/CD CLI & MCP Server (`syssur-cli`)**: `syssur` binary for `check`, `lint`, `trace`, `verify --solve`, `impact`, `export` (including `rdf-turtle` and `json-ld`), `fmt`, `deps` (resolving pinned cross-repo Git dependencies from `syssur-deps.json` or inline `@GitDependency` with `syssur-deps.lock.json`), `sync-permissions` (syncing GitHub/GitLab/Gitea collaborator access into Syssur RBAC policy files), `exec` (sandboxed Rhai Code Mode), and `mcp` (JSON/SARIF CI reporting and RBAC policy enforcement).
- **Real-Time Collaboration, OIDC/JWT Auth & Presence (`syssur-collab`, `syssur-store`, `syssur-auth`, `syssur-server`)**: Per-file `loro` CRDT collaboration over `axum` WebSockets with live collaborator presence pills (top bar & code editor), remote node selection highlights, world-space diagram cursors, OIDC/JWKS & JWT Bearer/token validation (`syssur-auth`) with session identity propagation (anti-spoofing presence & Git commit author attribution), SQLite snapshot/delta persistence, and Git-friendly `.sysml` materialization.

## Workspace Crates

- [`crates/syssur-model`](crates/syssur-model) — Core domain types (`ElementId`, `InstancePath`, `DefinitionGraph`, `InstanceTree`, `ViewFilter`, `TraceabilityGraph`, inline `DiagramLayout`)
- [`crates/syssur-lang`](crates/syssur-lang) — Adapter over `Open-MBEE/sysml-toolkit` (`sysmlv2-syntax`, `sysmlv2-model`, `sysmlv2-lint`, native `sysmlv2-solve`) for parsing, diagnostics, formatting, expression/unit evaluation, interval/SMT verification, RDF/JSON-LD/XMI/KPAR exports, ambient `@DiagramLayout`, and span-anchored extraction
- [`crates/syssur-layout`](crates/syssur-layout) — 100% deterministic `dagre` layout (canonical AST-span pre-sorter), border port pinning, orthogonal/manual wire router, and `@DiagramLayout` codec
- [`crates/syssur-cmd`](crates/syssur-cmd) — Unified command engine (`SyssurCommand`, span-anchored `.sysml` text edits, undo/redo history)
- [`crates/syssur-export`](crates/syssur-export) — Pure-Rust diagram scene builder and SVG, PNG (`resvg`/`tiny-skia`), PlantUML, and Mermaid exporters
- [`crates/syssur-collab`](crates/syssur-collab) — Per-file `loro` CRDT collaboration and live `UserPresence` cursor/selection awareness
- [`crates/syssur-store`](crates/syssur-store) — Async `ProjectStore` trait with SQLite (`sqlx`) implementation (PostgreSQL-ready schema), pure `.sysml` Git materializer, cross-repo pinned Git-revision SysML v2 dependency resolver (`git_deps`), and GitHub/GitLab/Gitea permission sync (`forge`)
- [`crates/syssur-auth`](crates/syssur-auth) — OIDC discovery, JWKS caching with rotation refresh, JWS cryptographic verification (`RS*`/`PS*`/`ES*`/`EdDSA`/`HS*`), and normalized `UserIdentity` claims
- [`crates/syssur-server`](crates/syssur-server) — `axum` WebSocket CRDT/presence hub + OIDC/JWT session identity propagation + CORS HTTP APIs (`/api/v1/auth/me`, `/api/v1/projects/{id}/sessions`, `/api/v1/verify`, `/api/v1/eval`, `/api/v1/deps/resolve`, `/api/v1/forge/*`)
- [`crates/syssur-cli`](crates/syssur-cli) — Headless CI/CD CLI (`syssur`), pinned Git dependency resolver (`deps`), forge RBAC sync (`sync-permissions`), Rhai Code Mode runner, and SysML v2 MCP server (`syssur mcp` / `syssur-mcp`)
- [`crates/syssur-alm`](crates/syssur-alm) — Bidirectional ALM sync engine (Codebeamer REST API v3 + OAuth2/PKCE, OSLC-RM 2.1 / Core 3.0 RDF consumer, OMG ReqIF 1.2 / `.reqifz`, 3-way conflict resolution, and SysML v2 `@AlmItem` edit planner)
- [`crates/syssur-app`](crates/syssur-app) — Pure Rust `egui` + `wgpu` (`eframe` + `egui_dock` + `rstar`) desktop & WASM graphical editor with built-in AI assistant and VS Code bridge
- [`vscode-syssur`](vscode-syssur) — Zero-toolchain VS Code extension hosting the WASM workbench with `vscode.lm` GitHub Copilot, live `.sysml` sync, and extension-host ALM HTTP bridge

## Quick Start

```bash
# Run the full workspace test suite
cargo test --workspace

# Launch the desktop GUI
cargo run -p syssur-app

# Run or build the WebAssembly app locally with Trunk
cd crates/syssur-app && trunk serve --open

# Verify WebAssembly compilation
cargo build -p syssur-app --target wasm32-unknown-unknown

# Run headless CI/CD checks (lint + traceability + constraint verification)
cargo run -p syssur-cli --bin syssur -- --workspace examples/rover-system check

# Run constraint verification with interval propagation & Z3 SMT solver (when available)
cargo run -p syssur-cli --bin syssur -- --workspace examples/rover-system verify --solve

# Export semantic graph (RDF/Turtle or JSON-LD) or all SVG diagram views
cargo run -p syssur-cli --bin syssur -- --workspace examples/rover-system export --format rdf-turtle
cargo run -p syssur-cli --bin syssur -- --workspace examples/rover-system export --format json-ld
cargo run -p syssur-cli --bin syssur -- --workspace examples/rover-system export --format svg --all-views --out ./out

# Start the SysML v2 MCP server (Code Mode)
cargo run -p syssur-cli --bin syssur -- --workspace examples/rover-system mcp

# Start the collaborative sync & verification server
cargo run -p syssur-server

# Start syssur-server with OIDC/JWT authentication enforced
SYSSUR_AUTH_MODE=required SYSSUR_OIDC_ISSUER=https://idp.example.com/realms/syssur SYSSUR_OIDC_AUDIENCE=syssur-server cargo run -p syssur-server

# Resolve pinned cross-repo Git dependencies and write syssur-deps.lock.json
cargo run -p syssur-cli --bin syssur -- --workspace . deps --write-lock

# Sync GitHub/GitLab/Gitea collaborator permissions into an RBAC policy JSON file
cargo run -p syssur-cli --bin syssur -- sync-permissions --forge github --repo owner/repo --user alice --out policy.json
```

## License

Syssur is dual-licensed under either:

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or <http://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <http://opensource.org/licenses/MIT>)

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions.
