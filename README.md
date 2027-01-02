# Syssur

[![Launch Syssur Web App](https://img.shields.io/badge/Launch%20Web%20App-WASM-2563eb?style=for-the-badge&logo=webassembly&logoColor=white)](https://ratal.github.io/syssur/)
[![CI](https://github.com/ratal/syssur/actions/workflows/ci.yml/badge.svg)](https://github.com/ratal/syssur/actions/workflows/ci.yml)
[![Deploy WASM to GitHub Pages](https://github.com/ratal/syssur/actions/workflows/pages.yml/badge.svg)](https://github.com/ratal/syssur/actions/workflows/pages.yml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/License-MIT%20%2F%20Apache--2.0-64748b.svg)](LICENSE-MIT)

**Syssur** is a multi-platform (Native Desktop + Browser/WASM) **Model-Based Systems Engineering (MBSE)** platform written in **Rust**, using **SysML v2** as a human- and LLM-readable *Everything-as-Code* foundation.

> **Part 2a conformance status:** Syssur is **not fully conformant** with the
> pinned OMG Systems Modeling Language Part 2a specification. The CI-generated
> [claim certificate workflow](tools/omg-conformance/README.md) preserves
> verified, partial, unsupported, and blocked evidence; feature availability and
> broad corpus usability are not a full Part 2a conformance claim.
>
> **Part 2b status:** Syssur is also **not fully conformant** with the
> SysML v1 → v2 transformation specification. The pinned inventory now covers
> all 903 named units; 897 are structurally executable through a contract-driven
> evaluator, but remain partial without independent target facts. The separate
> certificate still fails on six specification-blocked mappings, unresolved PDF
> dependencies, the Part 2a target-model prerequisite, and exact library
> validation evidence. Product migration support is intentionally described
> separately from Part 2b conformance.
>
> **Part 3 Systems Modeling API status:** the six REST/HTTP PSM service
> families currently have 36 machine-checked operation records, exact route
> bindings, and focused end-to-end evidence in the
> [Part 3 registry/certificate](tools/omg-conformance/README.md). This is
> bounded implementation evidence, not an independent full OMG conformance
> claim; any newly untested operation blocks certificate validation.

### Downloads & Try Online

| Platform | Package | Download | Install / Launch |
| :--- | :--- | :--- | :--- |
| **Web App (Browser)** | WebAssembly + WebGL | [**Launch Syssur WASM**](https://ratal.github.io/syssur/) | Runs 100% client-side in your browser |
| **Linux (`x86_64`)** | Debian package (`.deb`) | [**syssur-linux-amd64.deb**](https://github.com/ratal/syssur/releases/download/latest/syssur-linux-amd64.deb) | `sudo apt install ./syssur-linux-amd64.deb` |
| **Windows (`x86_64`)** | Portable archive (`.zip`) | [**syssur-windows-x86_64.zip**](https://github.com/ratal/syssur/releases/download/latest/syssur-windows-x86_64.zip) | Unzip and run `syssur-app.exe` |
| **macOS (`arm64`)** | App bundle + CLI (`.zip`) | [**syssur-macos-arm64.zip**](https://github.com/ratal/syssur/releases/download/latest/syssur-macos-arm64.zip) | Unzip, open `Syssur.app` *(if Gatekeeper warns: `xattr -cr Syssur.app`)* |
| **VS Code Extension** | Prebuilt WASM Webview (`.vsix`) | [**syssur-vscode.vsix**](https://github.com/ratal/syssur/releases/download/latest/syssur-vscode.vsix) | `code --install-extension syssur-vscode.vsix` |

All packages bundle the full suite (**`syssur-app`** desktop GUI, **`syssur`** CLI, **`syssur-mcp`** MCP server, and **`syssur-server`** collaboration/ALM/simulation server) with SHA-256 verification via [**SHA256SUMS.txt**](https://github.com/ratal/syssur/releases/download/latest/SHA256SUMS.txt) and tagged builds on the [Releases](https://github.com/ratal/syssur/releases) page. Verify where a download was built with `gh attestation verify <file> --repo ratal/syssur`. The browser build runs 100% client-side via WebAssembly + WebGL — including 7 built-in presets (**Rover System**, **Doorbell System**, **Automotive AEB Safety (ISO 26262)**, **Connected Vehicle TARA (ISO 21434)**, **Vehicle Product Line (MBPLE)**, **AUTOSAR Vehicle ECU (ARXML)**, and **EV Thermal & Cruise SIL (FMI / Trade Study)**), Codebeamer/OSLC/ReqIF sync via `syssur-server` or VS Code extension host, and optional `syssur-server` WebSocket CRDT collaboration & native FMU/Z3/solver bridging.

> **Code Signing Policy:** Free Windows code signing provided by [SignPath.io](https://about.signpath.io/), certificate by [SignPath Foundation](https://signpath.org/). See [CODE_SIGNING_POLICY.md](CODE_SIGNING_POLICY.md) for signing governance and privacy details.

See [ARCHITECTURE.md](ARCHITECTURE.md) for crate boundaries, authoritative models, compatibility policy, and the supported target matrix; [SYSSUR_PLAN.md](SYSSUR_PLAN.md) for the implementation history/roadmap; [CHANGELOG.md](CHANGELOG.md) for release history; and [SECURITY.md](SECURITY.md) before exposing `syssur-server` or `syssur mcp --http` to a network.

## Key Features

- **Desktop & WebAssembly IDE (`syssur-app`)**: Dockable `egui` + `wgpu` workspace (`eframe` + `egui_dock`) with a modernized Activity Rail, `Ctrl+K` Command & Symbol Palette, collapsible Explorer & Details/Code/AI Inspector, and the full SysML v2 view suite (**General**, **Interconnection**, **Action Flow**, **State Transition**, **Sequence**, **Use Case**, **Geometry**, **Grid**, **Browser**, and **Table 24/25** views) plus dedicated domain workbenches (**Traceability / Suspect Links / Req Quality**, **Verification**, **Safety HARA/FMEA/FTA**, **Cybersecurity TARA**, **Variability MBPLE**, **Simulation**, and **Trade Studies**). Includes AST syntax-highlighted `.sysml` editing, workspace-wide literal Find/Replace with cross-file navigation and atomic undo/redo, selectable diagnostics with one-click `sysmlv2-lint` Quick Fixes, context-aware autocomplete, live diagram animation overlays, persistent settings & recent workspaces, HiDPI scaling, and Project Fluent (`.ftl`) i18n across 9 locales (**English**, **Français**, **Deutsch**, **Español**, **Italiano**, **Português (Brasil)**, **日本語**, **简体中文**, **한국어**).
- **Simulation, FMI 2.0/3.0 (CS & ME) & Rhai SIL (`syssur-sim`, `syssur-app`, `syssur-cli`, `syssur-server`)**: Encapsulates [`fmi-tools/rust-fmi`](https://github.com/fmi-tools/rust-fmi) (`fmi-schema` portable Natif/WASM + native `fmi` C ABI loader) for **FMI 2.0 & 3.0 Co-Simulation and Model Exchange**, pure-Rust ODE integrators (**Euler**, **RK4**, **RK45 Dormand-Prince** with zero-crossing bisection), **`FMI-LS-BUS`** (CAN / CAN-FD / CAN-XL binary operation codec & bus monitor), **`FMI-LS-WASM`** archive detection, Rhai-scripted virtual FMUs, and an HTTP `syssur-server` bridge (`/api/v1/sim/fmu/*`) for running native `.fmu` binaries from WASM.
- **Native SysML v2 / KerML Step-by-Step Execution & Auto UI Mock-ups (`syssur-sim`, `syssur-app`)**: Pure SysML v2 behavioral execution (no UML fUML or W3C SCXML) over `Action`, `State` (including `parallel` orthogonal regions & `entry`/`do`/`exit`), and `Sequence` models with **Play / Pause / Step / Step Back** (reversible `Snapshot` history), breakpoints, real-time glowing canvas animation overlays, native SysML v2 `occurrence`/`snapshot` trace export, and zero-metadata **auto-generated interactive UI Mock-ups** (sliders, toggles, enum selectors, signal trigger push-buttons, gauges, LEDs, live plots) derived directly from SysML v2 attributes, ports, and triggers.
- **Trade Studies, Monte-Carlo & Multiphysics Solver Bridges (`syssur-sim`, `syssur-app`, `syssur-cli`, `syssur-server`)**: Dedicated **Trade Studies** tab & CLI for `TradeStudies::TradeStudy` evaluation, *What-If* sweeps, **2D Pareto frontier** plots, **Tornado sensitivity** analysis, and deterministic **Monte-Carlo** simulation (Uniform, Normal, Triangular, Log-Normal; Random & **Latin Hypercube Sampling (LHS)**; **P5/P50/P95** quantiles, histograms, and requirement pass-rate gauges), alongside pluggable external solver bridges (**OpenModelica `omc`**, **MATLAB/Simulink**, **Wolfram/Mathematica**, **HTTP/JSON**) and pure-Rust **CSV / Excel (`.xlsx`)** & sensor telemetry ingestion.
- **Functional Safety — ISO 26262 (`syssur-lang`, `syssur-app`, `syssur-cli`)**: Native `AutomotiveSafety::ISO26262` library (`#malfunction`, `#hazardousEvent`, `#safetyGoal`, `#fsr`, `#tsr`, `@Asil`, `@AsilDecomposition`, `@FreedomFromInterference`), **HARA Matrix**, formal **Z3 SMT / interval verification of ASIL decompositions & FFI/CCF independence**, and automated **FMEA/FMECA** (RPN, AIAG-VDA Action Priority, residual FIT) & **FTA** (IEC 61025 gates, Minimal Cut Sets, PMHF, Open-PSA XML / SVG / Mermaid exports).
- **Automotive Cybersecurity — ISO/SAE 21434 & UNECE R155 (`syssur-lang`, `syssur-app`, `syssur-cli`)**: Native `AutomotiveCybersecurity::ISO21434` library (`@Asset`, `@Threat`, `@AttackVector`, `@CyberControl`, `@CAL`), **TARA Matrix**, multi-hop **MITRE CWE attack path discovery & interactive canvas**, automated Attack Potential / Feasibility / Risk Value & CAL 1..4 scoring, and 7-category **UNECE R155 Annex 5** compliance checking.
- **Product Line Engineering — MBPLE (`syssur-lang`, `syssur-app`, `syssur-cli`)**: Native SysML v2 `variation`/`variant` support (`@Requires`, `@Excludes`, `@VariantGroup`, `assert constraint`) with an interactive **Configuration Matrix**, real-time **CSP/SAT + Z3** conflict resolution blocking incompatible selections, and bidirectional `.sysml` variant materialization with atomic undo/redo.
- **Requirements Engineering & Suspect Links (`syssur-lang`, `syssur-app`, `syssur-cli`)**: Configurable hierarchical requirement auto-numbering (`@IdScheme`), duplicate-ID lint with 1-click Quick Fix, hybrid SysML v2 glossary (`@GlossaryTerm` + model attribute indexing), bilingual EN/FR INCOSE/EARS quality scoring with 1-click `require constraint { ... }` formalization, and SHA-256 `@SuspectBaseline` direct & transitive **Suspect Links** tracking across `Satisfy` and `Verify` relationships.
- **AUTOSAR Classic & Adaptive ARXML Gateway (`syssur-autosar`, `syssur-app`, `syssur-cli`)**: Strict opt-in `AutomotiveAutosar::AUTOSAR` library (`@Ecu`, `@SwComponent`, `@SenderReceiver`, `@ClientServer`, `@ServiceInterface`, `@Runnable`, `@AutosarDataType`) powered by `autosar-data` (Native & WASM) producing XSD-validated **AUTOSAR Classic** (`ECU-INSTANCE`, `SWC`, `P/R-PORT`, `ASSEMBLY-SW-CONNECTOR`, `RUNNABLE-ENTITY`, `TIMING-EVENT`) and **AUTOSAR Adaptive** (`SERVICE-INTERFACE`, `SOME/IP`, `MACHINE`, `EXECUTABLE`) files across `R22-11` / `R23-11` / `R24-11` (single-file or `--split-by-ecu`).
- **SysML v1 → v2 Migration (`syssur-migrate`, `syssur-app`, `syssur-cli`)**: Pure-Rust, intentionally partial Part 2b-oriented importer (Native & WASM) for **OMG XMI 2.5.1 (`.xmi`)**, **Eclipse Papyrus (`.uml` + `.notation` / `.zip`)**, **Cameo/MagicDraw (`.mdzip`)**, and **Enterprise Architect XMI**. It covers selected structural, requirements, parametric, behavioral, and diagram-to-view mappings, with New/Extend workspace modes, collision resolution, exhaustive per-element reporting, and a machine-readable support manifest. Unmapped, approximated, and nonnormative mappings are explicitly classified; this is not a complete OMG Part 2b conformance claim.
- **Verification, Expression & Unit Workbench (`syssur-app`, `syssur-lang`, `syssur-server`, `syssur-cli`)**: Dedicated **Verification** dashboard tab with satisfy/verify coverage & diagnostic KPI cards, verdict filters, jump-to-source links, an interactive scoped SysML v2 expression evaluator (`10 [mm] + 2 [cm]`, qualified model queries), cross-dimension unit converter, and **Interval Propagation + optional Z3 SMT solving** (`sysmlv2-solve`) locally on Desktop/CLI (`syssur verify --solve`) or via `syssur-server` (`POST /api/v1/verify`, `POST /api/v1/eval`) for Browser/WASM clients.
- **Deterministic Layout & Inline `@DiagramLayout` `v2` Persistence (`syssur-layout`, `syssur-cmd`)**: Layered/tree auto-layout with border port pinning, orthogonal wire routing, interactive node positioning and manual wire-segment dragging, plus explicit **Save Layout** persisting single-line ambient `@DiagramLayout { data = "v2;..."; }` absolute coordinates inside `view { ... }` blocks (with automatic `dagre` fallback for unpinned/newly-added nodes and zero unresolved-reference warnings).
- **Configurable Document Generation — Word / PDF (`syssur-docgen`, `syssur-app`, `syssur-cli`)**: Pure-Rust (Native & WASM, zero external tools) equivalent to Cameo Report Wizard / Ansys DocGen with **7 V-Cycle presets** (`SDD`, `SRS`, `ICD`, `V&V`, ISO 26262 Safety Case, ISO 21434 Cyber TARA, Full Model Book), **14 composable sections**, Git-versionable `.syssur-doc.json` specs, **corporate Word `.docx` template merging** (preserving styles/headers/footers/cover + fragmented run coalescing + `{{...}}` / `{{section:...}}` tags), **100% vector diagrams** (native OOXML `asvg:svgBlip` + 1× PNG fallback in `.docx`, direct `usvg::Tree` → PDF `/Subtype /Form` vector XObjects in `.pdf`, inline `<svg>` in `.html`), and full **9-locale including Korean (`ko`) & Japanese (`ja`)** support (PDF Type0 CIDFonts `UniKS-UTF16-H` / `UniJIS-UTF16-H` + East-Asian `w:rFonts` in `.docx`).
- **Diagram & Interchange Exports (`syssur-export`, `syssur-lang`, `syssur-autosar`)**: Pure-Rust SVG and PNG (`resvg`/`tiny-skia`) rendering with Light/Dark themes and PNG scale control, PlantUML, and Mermaid diagram exports, alongside `.kpar`, compact/full JSON, XMI 2.5.1, **AUTOSAR `.arxml`**, **RDF/Turtle (`.ttl`)** & **JSON-LD (`.jsonld`)** OSLC semantic projections (with normative OMG §9.1 UUID v5 IRIs and `oslc_rm` traceability predicates), and formatted `.sysml` outputs.
- **Built-in AI Assistant (`syssur-app`, `vscode-syssur`)**: Interactive chat assistant supporting OpenAI, Anthropic Claude, Google Gemini, Ollama, LM Studio, OpenRouter, and Mistral, desktop CLI agent backends (`copilot`, `claude`, `gemini`, `codex`, `opencode`, `agy`), plus native enterprise GitHub Copilot via VS Code's official `vscode.lm` API when running inside `vscode-syssur` — complete with live model discovery, workspace tools, and single-step undo.
- **Bidirectional ALM, Codebeamer, OSLC & ReqIF Sync (`syssur-alm`, `syssur-app`, `syssur-server`, `syssur-cli`)**: Sync `.sysml` requirements and constraints (`@AlmItem`) with Codebeamer REST API v3 (OAuth2 PKCE/SSO + custom field discovery), OSLC-RM 2.1 / Core 3.0 + Delegated UI dialogs, and OMG ReqIF 1.2 / `.reqifz` (including WASM upload), directly natively, via VS Code extension-host HTTP proxy, or via `syssur-server`.
- **Headless CI/CD CLI & MCP Server (`syssur-cli`)**: `syssur` binary for `check`, `lint`, `trace`, `verify --solve`, `impact`, `export` (including `arxml`, `docx`, `pdf`, `html`, `md`, `rdf-turtle`, `json-ld`, `svg`, `png`), `doc` (`presets`, `init-spec`, `generate`), `sim` (`run`, `fmu`, `trade-study`, `monte-carlo`, `solver`), `safety` (`fmea`, `fta`), `cyber` (`tara`, `attack-paths`, `check`), `mbple`, `suspect`, `req`, `migrate`, `fmt`, `deps`, `sync-permissions`, `exec` (sandboxed Rhai Code Mode + SIL/FMI & docgen APIs), and `mcp` (**36 hybrid MCP tools**, JSON/SARIF CI reporting, and RBAC policy enforcement).
- **Real-Time Collaboration, PostgreSQL HA, OIDC/JWT Auth & Server RBAC (`syssur-collab`, `syssur-store`, `syssur-auth`, `syssur-server`)**: Per-file `loro` CRDT collaboration over `axum` WebSockets with live collaborator presence pills, remote node selection highlights, world-space diagram cursors, OIDC/JWKS & JWT Bearer/token validation (`syssur-auth`), **server-side RBAC & `WhiteBox`/`BlackBox`/`Deny` enforcement** (per-peer filtered WebSocket fan-out + read-only `BlackBox` interface projections, OSLC/TRS & ALM policy filtering, Admin REST API `/api/v1/projects/{id}/policy`, persistent `audit_logs`), **dual SQLite & PostgreSQL (`PostgresStore`) persistence** with versioned migrations, TLS (`rustls`), multi-replica `LISTEN/NOTIFY` cluster relay, distributed `pg_advisory_lock` coordination, and pure `.sysml` Git snapshot commits.

## Workspace Crates

Each workspace crate includes its own `README.md` with module structure, target compatibility, and test instructions:

- [`crates/syssur-model`](crates/syssur-model/README.md) — Core domain types (`ElementId`, `InstancePath`, `DefinitionGraph`, `InstanceTree`, `ViewFilter`, `TraceabilityGraph`, inline `DiagramLayout`, `BuildInfo`)
- [`crates/syssur-lang`](crates/syssur-lang/README.md) — Core adapter over `Open-MBEE/sysml-toolkit` (`sysmlv2-syntax`, `sysmlv2-model`, `sysmlv2-lint`, zero Z3 dependency) with compressed embedded OMG `2026-10` stdlib & Syssur domain libraries, AST/semantic extraction, highlighting, autocomplete, units, visibility projections, and RDF/JSON-LD/XMI/KPAR exports
- [`crates/syssur-analysis`](crates/syssur-analysis/README.md) — Domain engineering analysis engines (expression evaluation & native `sysmlv2-solve`/Z3 SMT, ISO 26262 HARA/ASIL SMT/FTA/FMECA, ISO/SAE 21434 TARA/CWE/UNECE R155, MBPLE variability CSP/Z3, requirements numbering/glossary/formalization, and `@SuspectBaseline` suspect links)
- [`crates/syssur-layout`](crates/syssur-layout/README.md) — 100% deterministic `dagre` layout (canonical AST-span pre-sorter), border port pinning, orthogonal/manual wire router, and `@DiagramLayout` `v2` pure absolute anchoring codec
- [`crates/syssur-cmd`](crates/syssur-cmd/README.md) — Unified command engine (`SyssurCommand`, span-anchored `.sysml` text edits, undo/redo history)
- [`crates/syssur-export`](crates/syssur-export/README.md) — Pure-Rust diagram scene builder and SVG, PNG (`resvg`/`tiny-skia` + CJK font support), PlantUML, and Mermaid exporters
- [`crates/syssur-docgen`](crates/syssur-docgen/README.md) — Pure-Rust (Native & WASM) configurable Word (`.docx` with native vector `asvg:svgBlip` & corporate template merger), vector PDF 1.4 (with Korean/Japanese/Chinese Type0 CIDFonts & clickable TOC/Outlines), standalone HTML5, and Markdown report generator
- [`crates/syssur-autosar`](crates/syssur-autosar/README.md) — Pure-Rust AUTOSAR Classic & Adaptive ARXML gateway (`autosar-data`, strict XSD validation for `R22-11` / `R23-11` / `R24-11`, single-file & `--split-by-ecu`, Native & WASM)
- [`crates/syssur-sim`](crates/syssur-sim/README.md) — Pure-Rust simulation platform (Native & WASM): FMI 2.0/3.0 CS & ME (`fmi-tools/rust-fmi`), ODE RK4/RK45 + zero-crossing, `FMI-LS-BUS`, `FMI-LS-WASM`, Rhai SIL engine, native SysML v2 / KerML behavioral execution & auto UI Mock-ups, Trade Studies / Pareto / Tornado / Monte-Carlo (LHS), external multiphysics solver bridges, and CSV/Excel `.xlsx` ingestion
- [`crates/syssur-migrate`](crates/syssur-migrate/README.md) — Pure-Rust Part 2b-oriented SysML v1 → v2 migration utility with an explicit, bounded mapping manifest (OMG XMI 2.5.1, Eclipse Papyrus `.uml` + `.notation`, Cameo/MagicDraw `.mdzip`, Enterprise Architect XMI; selected structural, behavioral, and diagram mappings; Native & WASM)
- [`crates/syssur-collab`](crates/syssur-collab/README.md) — Per-file `loro` CRDT collaboration and live `UserPresence` cursor/selection awareness
- [`crates/syssur-store`](crates/syssur-store/README.md) — Async `ProjectStore` trait with dual SQLite (`SqliteStore`) and PostgreSQL (`PostgresStore`, TLS `rustls`, versioned `v1..v3` migrations, `LISTEN/NOTIFY` cluster sync, `pg_advisory_lock`) backends behind `StoreBackend`, pure `.sysml` Git materializer, cross-repo pinned Git-revision SysML v2 dependency resolver (`git_deps`), and GitHub/GitLab/Gitea permission sync (`forge`)
- [`crates/syssur-auth`](crates/syssur-auth/README.md) — OIDC discovery, JWKS caching with rotation refresh, JWS cryptographic verification (`RS*`/`PS*`/`ES*`/`EdDSA`/`HS*`), normalized `UserIdentity` claims, and multi-layer RBAC policy resolver (`resolve_policy_for_identity`)
- [`crates/syssur-server`](crates/syssur-server/README.md) — `axum` per-peer RBAC/Black-Box filtered WebSocket CRDT/presence hub + PostgreSQL multi-replica `LISTEN/NOTIFY` relay + OIDC/JWT auth + persistent audit trail + CORS HTTP APIs (`/api/v1/auth/me`, `/api/v1/projects/{id}/policy`, `/api/v1/projects/{id}/audit`, `/api/v1/projects/{id}/sessions`, `/api/v1/verify`, `/api/v1/eval`, `/api/v1/sim/*`, `/api/v1/alm/*`, `/oslc/*`, `/api/v1/deps/resolve`, `/api/v1/forge/*`)
- [`crates/syssur-cli`](crates/syssur-cli/README.md) — Headless CI/CD CLI (`syssur`), document generation, simulation/safety/cyber/MBPLE/AUTOSAR/migration commands, Rhai Code Mode & SIL runner, and SysML v2 MCP server (`syssur mcp` / `syssur-mcp`, 36 hybrid tools)
- [`crates/syssur-alm`](crates/syssur-alm/README.md) — Bidirectional ALM sync engine (Codebeamer REST API v3 + OAuth2/PKCE, OSLC-RM 2.1 / Core 3.0 RDF consumer, OMG ReqIF 1.2 / `.reqifz`, 3-way conflict resolution, and SysML v2 `@AlmItem` edit planner)
- [`crates/syssur-app`](crates/syssur-app/README.md) — Pure Rust `egui` + `wgpu` (`eframe` + `egui_dock` + `rstar`) desktop & WASM graphical IDE with live behavioral animation, Simulation & Trade Studies tabs, Document Wizard, built-in AI assistant, and VS Code bridge
- [`vscode-syssur`](vscode-syssur/README.md) — Zero-toolchain VS Code extension hosting the WASM workbench with `vscode.lm` GitHub Copilot, live `.sysml` sync, and extension-host ALM HTTP bridge

## Quick Start

```bash
# Run the full workspace test suite
cargo test --locked --workspace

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

# Export semantic graph (RDF/Turtle or JSON-LD), AUTOSAR ARXML, or all SVG diagram views
cargo run -p syssur-cli --bin syssur -- --workspace examples/rover-system export --format rdf-turtle
cargo run -p syssur-cli --bin syssur -- --workspace examples/rover-system export --format json-ld
cargo run -p syssur-cli --bin syssur -- --workspace examples/rover-system export --format svg --all-views --out ./out
cargo run -p syssur-cli --bin syssur -- --workspace <dir> export arxml --platform classic --autosar-version r23-11 --out system.arxml
cargo run -p syssur-cli --bin syssur -- --workspace <dir> export arxml --split-by-ecu --out ./arxml_out

# Simulation: native SysML v2 behavioral execution, FMI 2.0/3.0 CS+ME / Rhai SIL, Trade Study & Monte-Carlo
cargo run -p syssur-cli --bin syssur -- --workspace <dir> sim run --steps 10 --format sysml
cargo run -p syssur-cli --bin syssur -- --workspace <dir> sim fmu --mode me --ode rk4 --out sil.csv
cargo run -p syssur-cli --bin syssur -- --workspace <dir> sim trade-study --format markdown
cargo run -p syssur-cli --bin syssur -- --workspace <dir> sim monte-carlo --samples 500 --lhs --format markdown

# Safety (ISO 26262), Cybersecurity (ISO 21434), MBPLE, Suspect Links, Requirements & SysML v1 Migration
cargo run -p syssur-cli --bin syssur -- --workspace <dir> safety fmea --format markdown
cargo run -p syssur-cli --bin syssur -- --workspace <dir> cyber tara --format markdown
cargo run -p syssur-cli --bin syssur -- --workspace <dir> mbple list
cargo run -p syssur-cli --bin syssur -- --workspace <dir> suspect status --fail-on-suspect
cargo run -p syssur-cli --bin syssur -- --workspace <dir> req check --format markdown
cargo run -p syssur-cli --bin syssur -- migrate --input model.mdzip --out ./migrated

# Configurable Document Generation (Word .docx with vector SVG, vector PDF incl. Korean/Japanese, HTML5, Markdown)
cargo run -p syssur-cli --bin syssur -- doc presets
cargo run -p syssur-cli --bin syssur -- doc init-spec --preset sdd --out sdd.syssur-doc.json
cargo run -p syssur-cli --bin syssur -- --workspace examples/rover-system doc generate --preset sdd --format docx --template corporate.docx --out Rover_SDD.docx
cargo run -p syssur-cli --bin syssur -- --workspace examples/rover-system doc generate --preset full --format pdf --locale ko --out Rover_Book_KO.pdf
cargo run -p syssur-cli --bin syssur -- --workspace examples/rover-system export pdf --out Rover_SDD.pdf

# Start the SysML v2 MCP server (Code Mode or Hybrid Mode with 36 tools)
cargo run -p syssur-cli --bin syssur -- --workspace examples/rover-system mcp --mode hybrid

# Start the collaborative sync & verification server (SQLite default, or PostgreSQL HA via SYSSUR_DB)
cargo run -p syssur-server

# Same, but also accept the hosted web app and allow native FMUs / external solvers
SYSSUR_ALLOWED_ORIGINS=https://ratal.github.io SYSSUR_ENABLE_NATIVE_EXECUTION=true \
cargo run -p syssur-server

# Start syssur-server backed by PostgreSQL + OIDC/JWT authentication & fail-closed RBAC enforced
SYSSUR_DB=postgres://syssur:syssur@localhost:5432/syssur \
SYSSUR_PG_SYNC=true \
SYSSUR_AUTH_MODE=required \
SYSSUR_OIDC_ISSUER=https://idp.example.com/realms/syssur \
SYSSUR_OIDC_AUDIENCE=syssur-server \
cargo run -p syssur-server

# Or launch PostgreSQL + syssur-server with Docker Compose
docker compose up -d postgres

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
