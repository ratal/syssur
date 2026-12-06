# Syssur — Architecture & Implementation Plan

> **Implementation Status:** Core Platform, Language Engine, Deterministic Layout, Live CRDT & Presence UI, All SysML v2 Views, Interchange Exports (JSON, XMI, `.kpar`, RDF/Turtle, JSON-LD), Diagram Exports (SVG, PNG, PlantUML, Mermaid), Verification & Expression/Unit Dashboard (Interval + Z3 SMT), MCP Server & Rhai Code Mode, Headless CLI, Pinned Git Dependencies & Forge Permission Sync, OIDC/JWT Authentication (`syssur-auth` in `syssur-server`), and GitHub Actions CI/CD + GitHub Pages WASM Deploy are **Implemented**. Enterprise **PostgreSQL** and **Server-Side RBAC & Visibility Enforcement** remain in the Enterprise Persistence & Authorization phase.

## Goal Description

**Syssur** is an open, multi-platform (Native Desktop + Browser/WASM) **Model-Based Systems Engineering (MBSE)** platform written in **Rust**. It enables engineering organizations to collaboratively design, compose, version, and verify complex systems using **SysML v2** as a human- and LLM-readable Everything-as-Code foundation.

### Core Architectural Decisions (Aligned via Design Interview)

| Dimension | Decision | Current Status |
| :--- | :--- | :--- |
| **Canonical Source of Truth** | **Hybrid:** Central CRDT store for live multi-user editing, automatically materialized to canonical `.sysml` text files in Git per module/project. | Implemented (`syssur-collab` + `syssur-store` + `syssur-server`); `@DiagramLayout` supports opt-in inline `.sysml` overrides (zero JSON sidecars). |
| **Modeling Language & Engine** | **Native SysML v2** via [`Open-MBEE/sysml-toolkit`](https://github.com/Open-MBEE/sysml-toolkit) (Apache-2.0, pure Rust + WASM) wrapped behind `syssur-lang`. | Implemented (`sysmlv2-syntax`, `sysmlv2-model`, `sysmlv2-lint`, plus native/server `sysmlv2-solve`). |
| **Concurrency Model** | **CRDT-based live sync** (`loro` in pure Rust + WASM) on canonical `.sysml` text per module, with live peer presence & Git snapshot commits. | Implemented (`syssur-collab`, `syssur-server` WS hub, and live collaborator cursors/selections UI). |
| **Composability & Process** | **Native SysML v2 Composition & Views:** `part def`/`port def`/`interface def` vs. contextual usages, packages, `import`, `:>`/`:>>`, `~` conjugation, `DefinitionGraph` + `InstancePath`, `view`/`viewpoint` `expose` filters. | Implemented across `syssur-model`, `syssur-lang`, `syssur-layout`, and `syssur-app`. |
| **GUI & Platform** | **Pure Rust `egui` + `wgpu`** (`eframe` + `egui_dock`) with a compact SysON-style top toolbar, collapsible Explorer/Inspector sidebars, and bottom command/history bar; SysON/Clause 7 views; `rstar` R-tree frustum culling + LOD; modular Project Fluent `.ftl` i18n (9 languages + CJK fonts); Native + WASM (`trunk`). | Implemented in `syssur-app`, deployed to GitHub Pages via CI/CD. |
| **Persistence & Auth** | **SQLite first** (zero-config dev/test & single-binary) behind `ProjectStore` trait; **OIDC/JWT Auth (`syssur-auth`)**; PostgreSQL & Server RBAC deferred. | SQLite + Git materialization implemented in `syssur-store`; OIDC/JWT token validation & identity propagation implemented in `syssur-auth` / `syssur-server`; local RBAC enforced in `syssur-cli` / `syssur-mcp`. PostgreSQL & Server-Side RBAC deferred. |
| **Command Layer & AI (MCP)** | **Unified Command Architecture** (`syssur-cmd`): UI, CLI, LLM assistant, and MCP server (with sandboxed Rhai Code Mode) share typed span-anchored commands. | Implemented across `syssur-cmd`, `syssur-app`, `syssur-cli`, and `syssur-mcp`. |

---

## System Architecture

```mermaid
flowchart TB
    subgraph Clients["Clients (Pure Rust: Native Desktop & Browser WASM)"]
        UI["syssur-app (egui + wgpu / eframe + egui_dock)\nExplorer | Split .sysml Editor | Diagram Canvas | Traceability | Verification & Eval Dashboard"]
        LocalCollab["syssur-collab (Loro CRDT)\nCanonical .sysml Text Doc + Live Peer Presence"]
        LocalLang["syssur-lang (Adapter over sysml-toolkit)\nParser, AST, Resolution, Eval/Units, RDF/JSON/XMI/KPAR"]
        CmdClient["syssur-cmd\nTyped Commands -> Span-Anchored .sysml Edits"]
        UI --> CmdClient
        CmdClient --> LocalCollab
        LocalCollab --> LocalLang
        LocalLang --> UI
    end

    subgraph Server["syssur-server (Rust / axum + tokio)"]
        WS["WebSocket Sync Hub\nRoom-per-Module CRDT + Presence Broadcast"]
        SolveHTTP["HTTP Analysis API (/api/v1/verify, /api/v1/eval)\nInterval Propagation + Z3 SMT Offload for WASM"]
        GitSync["Git Materializer\nCommits canonical .sysml to Git"]
        MCP["syssur-mcp (stdio + HTTP)\nHybrid Tools + Sandboxed Rhai Code Mode"]
        Auth["OIDC / JWT Auth (syssur-auth)\nJWKS Discovery, Token Validation & Identity Propagation\n([Deferred] Server RBAC)"]
        WS --> Auth
        Auth --> GitSync
        MCP --> CmdClient
    end

    subgraph Storage["Persistence Layer (syssur-store trait)"]
        DB[("SQLite (Implemented)\n-> PostgreSQL (Deferred)\nCRDT Snapshots & Traceability Index")]
        Git[("Git Repositories\nPure human-readable .sysml\n(zero JSON sidecar files)")]
    end

    LocalCollab <-->|"WebSocket CRDT Deltas & Presence"| WS
    UI -.->|"CORS HTTP JSON (WASM / Remote)"| SolveHTTP
    Server --> DB
    GitSync --> Git
```

---

## Key Architectural Mechanics

### 1. Everything-as-Code + Live Graphical Editing (Pure `.sysml`, Zero Sidecar Files)
- **Semantic Model = `.sysml` Text CRDT:** Graphical actions compile into `SyssurCommand` edits applied via span-anchored AST edits to the Loro Text CRDT while preserving comments and formatting.
- **Stable Identity (`ElementId` & Normative UUID v5):** Elements use Qualified Names (`Vehicle::Powertrain::engine`) and deterministic normative OMG UUID v5 identifiers (`urn:uuid:...`) for interchange/RDF, without cluttering `.sysml` files with synthetic UUID comments.
- **Deterministic Auto-Layout + Inline Opt-In `@DiagramLayout` (Zero JSON Sidecars):** Diagram layouts are computed deterministically from AST declaration spans (`syssur-layout`). When engineers explicitly save manual overrides, compact `@DiagramLayout` metadata lives inline inside the `.sysml` `view` block—Git repositories never contain `.syssur-view.json` sidecar files.
- **Git Snapshots:** Explicit **Commit Git Snapshot** actions materialize the Loro CRDT frontier cleanly into pure `.sysml` files in Git.

### 2. Native SysML v2 Composability & Large-System Architectural Rules
1. **Separate Definition Graph from Contextual Instance Tree (`InstancePath`):** Dynamically expands `[n]` multiplicities and subsetted `:>` roles so every diagram node, port, selection, and override stays uniquely keyed.
2. **SysML v2 `view` & `viewpoint` Filters (`expose`, `@Meta`, `::>`, Boolean filters):** Evaluates Clause 7 filters, semantic metadata keywords (`#kw`), and view inheritance natively.
3. **Subsetting (`:>`), Redefinition (`:>>`), and Conjugation (`~`):** Renders inherited/subsetted/redefined compartments and conjugated port arrows with live port type/direction compatibility checks.

---

## Rust Workspace Structure

```text
syssur/
├── Cargo.toml                  # Rust workspace manifest
├── .github/workflows/          # GitHub Actions CI, GitHub Pages WASM deploy, Multi-platform Releases
├── crates/
│   ├── syssur-model/           # Domain graph, InstancePath, Clause 7 FilterExpr, TraceabilityGraph
│   ├── syssur-lang/            # Open-MBEE sysml-toolkit adapter, eval/units/SMT solver, RDF/JSON-LD/XMI/KPAR
│   ├── syssur-layout/          # Deterministic Dagre layout (AST-span pre-sort) + orthogonal router + @DiagramLayout DSL
│   ├── syssur-cmd/             # Unified command engine + planner + undo/redo history
│   ├── syssur-collab/          # Loro CRDT document sync + UserPresence awareness (Native + WASM)
│   ├── syssur-store/           # Async ProjectStore trait + SQLite, Git snapshot materializer, pinned Git dep resolver & forge sync
│   ├── syssur-auth/            # OIDC discovery, JWKS caching, JWS cryptographic verification & UserIdentity claims
│   ├── syssur-server/          # Axum WS CRDT hub + Git sync + OIDC/JWT auth + /api/v1/{auth/me,projects/*/sessions,verify,eval,deps/resolve,forge/*} APIs
│   ├── syssur-export/          # Pure-Rust SVG, PNG (resvg/tiny-skia), PlantUML, and Mermaid diagram exporters
│   ├── syssur-cli/             # Headless CI/CD CLI (`syssur`) & MCP Server (`syssur-mcp` + Rhai Code Mode + LocalPolicy)
│   └── syssur-app/             # Pure Rust egui + wgpu/WebGL2 app compiling natively and to WASM via trunk
└── examples/
    ├── rover-system/           # Multi-package composed rover model
    ├── doorbell-system/        # Behavior + requirements tutorial system
    └── vehicle/                # PTC 25-04-31 SimpleVehicle reference model
```

---

## Phased Execution Roadmap

### Phase 1 — Vertical Slice MVP (Completed)
- [x] **Workspace, Occurrence Tree & Language Core (`syssur-model`, `syssur-lang`):** Multi-file SysML v2 parsing against the full bundled OMG SysML v2 Standard Library (`ISQ`, `SI`, `StandardViewDefinitions`, `ScalarValues`, etc.), dynamic `InstancePath`, `:>` / `:>>` / `~`, and Clause 7/8 extraction.
- [x] **Deterministic Layout, Command & Collaboration Engine (`syssur-layout`, `syssur-cmd`, `syssur-collab`):** AST-span deterministic Dagre + orthogonal router, span-anchored `SyssurCommand` undo/redo engine, inline `@DiagramLayout`, and Loro CRDT sync with live `UserPresence`.
- [x] **Persistence & Live Sync Server (`syssur-store`, `syssur-server`):** Async `ProjectStore` with SQLite (`sqlx`), Git commit/load per project, Axum WebSocket CRDT hub, and CORS HTTP `/api/v1/verify` + `/api/v1/eval` endpoints.
- [x] **Desktop + Browser/WASM Editor (`syssur-app`):** `egui_dock` workbench, `rstar` frustum culling + 3-tier LOD canvas, multi-selection/group-drag, jump-to-source `.sysml` editor with AST highlighting & `sysmlv2-lint` Quick Fixes, Traceability Matrix, AI Assistant (CLI agents + cloud/local HTTP), and **collaborator pills + remote cursors/node selection highlights**.

### Phase 2 — MCP Server & Interoperability (Completed; Auth/Postgres Deferred)
- [x] **MCP Server (`syssur-mcp`):** `stdio` and Streamable HTTP transports, Hybrid tools (`list_packages`, `get_sysml_source`, `query_traceability`, `get_diagnostics`, `impact_analysis`, `apply_command`, `propose_sysml_edit`), and sandboxed Rhai Code Mode (`sysml` policy/transactional commit/rollback).
- [x] **Local RBAC Policy Engine (`syssur-cli/src/policy.rs`):** Role (`Viewer`, `Editor`, `Verifier`, `Admin`) and package visibility (`WhiteBox` vs. `BlackBox`) gating for CLI/MCP operations.
- [x] **Normative Interchange & Semantic Exports:** OMG SysML v2 Compact/Full JSON + JSON import, XMI 2.5.1, `.kpar` archive import/export, **RDF/Turtle (`.ttl`)** and **JSON-LD (`.jsonld`)** OSLC semantic projections, plus SVG/PNG/PlantUML/Mermaid diagram exports.
- [x] **Cross-Repo Pinned Git-Revision Module Resolver (`syssur-store/src/git_deps.rs`, `syssur deps`, `POST /api/v1/deps/resolve`):** Discovers `syssur-deps.json` manifests and ambient `@GitDependency` annotations in `.sysml` files, resolves transitive pinned commits/tags/SHAs with subdir support and cycle detection into bare Git object caches, and generates reproducible `syssur-deps.lock.json` lockfiles.
- [x] **GitHub / GitLab / Gitea Permission Sync (`syssur-store/src/forge.rs`, `syssur sync-permissions`, `POST /api/v1/forge/sync-permissions`):** Queries collaborator/member permissions across GitHub, GitLab, and Gitea APIs and translates them into Syssur RBAC roles (`Viewer`/`Verifier`/`Editor`/`Admin`) and `PolicyFileSpec`-compatible package visibility rules (`white-box`/`black-box`/`deny`).

### Phase 3 — Extended SysML v2 Views, Verification & CI/CD (Completed)
- [x] **Full SysML v2 Diagram Suite:** General, Interconnection, Action Flow, State Transition, Sequence, Use Case, Package/Comment, Geometry (3-view orthographic), Grid (tabular), Browser, and Table 24/25 View rendering.
- [x] **Verification & Expression/Unit Dashboard (`CenterTab::Verification`):** Requirements/constraints KPI cards, verdict filters, jump-to-source links, interactive scoped SysML v2 expression evaluator, cross-dimension unit converter, and local/server **Interval Propagation + Z3 SMT solver** reports with witness values and narrowed feature domains.
- [x] **Headless CI/CD & Releases (`syssur` CLI + GitHub Actions):** `syssur check`/`lint`/`trace`/`verify --solve`/`export`/`fmt`/`impact` with SARIF output, CI workflow, cross-platform binary releases, and automated GitHub Pages WASM deployment.

### Deferred / Future Phase — Enterprise Persistence & Authorization
- [ ] **PostgreSQL `ProjectStore` Backend:** Implement `PostgresStore` behind `syssur-store::ProjectStore` using the existing ANSI-compatible schema.
- [x] **OIDC / JWT Authentication (`syssur-auth`):** Token validation, user session identity claims, and identity propagation into `syssur-server` (including WebSocket presence anti-spoofing and Git snapshot author attribution).
- [ ] **Server-Side RBAC & Visibility Enforcement:** Enforce `Viewer` / `Editor` / `Verifier` / `Admin` and `BlackBox` / `WhiteBox` package policies inside `syssur-server` WebSocket rooms and HTTP endpoints.

---

## Verification Status
- **Automated Workspace Suite:** `cargo test --workspace` covers `syssur-model`, `syssur-lang` (including expression/unit evaluation, solver, and RDF/JSON-LD export), `syssur-layout`, `syssur-cmd`, `syssur-collab`, `syssur-store`, `syssur-export`, `syssur-cli`/`syssur-mcp`, `syssur-server` (multi-client WebSocket CRDT + Git snapshot + `/api/v1/verify` & `/api/v1/eval` HTTP endpoints), and `syssur-app`.
- **Cross-Platform CI:** GitHub Actions runs workspace tests, native/WASM `-D warnings` builds, `syssur check` SARIF dogfooding on `examples/rover-system` and `examples/doorbell-system`, and deploys the release WASM bundle to GitHub Pages via `trunk`.
- **Optional Live Manual Check:** Two-client live sync & presence check between `cargo run -p syssur-app` and Browser/WASM (`trunk serve`) connected to `cargo run -p syssur-server`.
