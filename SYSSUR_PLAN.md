# Syssur — Architecture & Implementation Plan

> **Implementation Status:** All Phases (1 through 6) are **Implemented** — Core Platform, Language Engine (with compressed embedded OMG SysML v2 stdlib), Deterministic Layout & `@DiagramLayout` `v2` Absolute Anchoring, Live CRDT & Presence UI, All SysML v2 Views, Interchange Exports (JSON, XMI, `.kpar`, RDF/Turtle, JSON-LD, RDF/XML), Diagram Exports (SVG, PNG, PlantUML, Mermaid), Configurable Document Generation (`syssur-docgen`: vector Word `.docx` + corporate template merge, vector PDF 1.4 with 9-locale/CJK support, HTML5, Markdown), Verification & Expression/Unit Dashboard (Interval + Z3 SMT), Safety (`ISO 26262` HARA/ASIL SMT/FTA/FMECA), Cybersecurity (`ISO 21434` TARA/UNECE R155), MBPLE, Suspect Links, Requirements Engineering, AUTOSAR Classic/Adaptive ARXML Gateway (`syssur-autosar`), Simulation & FMI 2.0/3.0 CS+ME / Trade Studies Platform (`syssur-sim`), MCP Server (36 hybrid tools) & Rhai Code Mode, Headless CLI, Pinned Git Dependencies & Forge Permission Sync, OIDC/JWT Authentication (`syssur-auth`), **PostgreSQL `PostgresStore` (`LISTEN/NOTIFY` multi-replica sync + `pg_advisory_lock`) & Server-Side RBAC / `WhiteBox`/`BlackBox`/`Deny` Enforcement + Audit Log (`syssur-store`, `syssur-server`, `syssur-app`)**, Modernized IDE Shell (`Option A`, Dark/Light Themes, `Ctrl+K` Command Palette, 9-Locale Fluent i18n, Full `AppSettings` & Recent Workspaces Persistence), AI Assistant (CLI agents including GitHub Copilot CLI + HTTP providers + VS Code `vscode.lm` bridge), Bidirectional ALM Synchronization (`syssur-alm`), **SysML v1 → v2 Migration (`syssur-migrate` Phase 5A + 5B)**, and GitHub Actions CI/CD (including PostgreSQL integration) + GitHub Pages WASM Deploy.

## Goal Description

**Syssur** is an open, multi-platform (Native Desktop + Browser/WASM) **Model-Based Systems Engineering (MBSE)** platform written in **Rust**. It enables engineering organizations to collaboratively design, compose, version, and verify complex systems using **SysML v2** as a human- and LLM-readable Everything-as-Code foundation.

### Core Architectural Decisions (Aligned via Design Interview)

| Dimension | Decision | Current Status |
| :--- | :--- | :--- |
| **Canonical Source of Truth** | **Hybrid:** Central CRDT store for live multi-user editing, automatically materialized to canonical `.sysml` text files in Git per module/project. | Implemented (`syssur-collab` + `syssur-store` + `syssur-server`); `@DiagramLayout` supports opt-in inline `.sysml` overrides (zero JSON sidecars). |
| **Modeling Language & Engine** | **Native SysML v2** via [`Open-MBEE/sysml-toolkit`](https://github.com/Open-MBEE/sysml-toolkit) (Apache-2.0, pure Rust + WASM) wrapped behind `syssur-lang`. | Implemented (`sysmlv2-syntax`, `sysmlv2-model`, `sysmlv2-lint`, plus native/server `sysmlv2-solve`). |
| **Concurrency Model** | **CRDT-based live sync** (`loro` in pure Rust + WASM) on canonical `.sysml` text per module, with live peer presence & Git snapshot commits. | Implemented (`syssur-collab`, `syssur-server` WS hub, and live collaborator cursors/selections UI). |
| **Composability & Process** | **Native SysML v2 Composition & Views:** `part def`/`port def`/`interface def` vs. contextual usages, packages, `import`, `:>`/`:>>`, `~` conjugation, `DefinitionGraph` + `InstancePath`, `view`/`viewpoint` `expose` filters. | Implemented across `syssur-model`, `syssur-lang`, `syssur-layout`, and `syssur-app`. |
| **GUI & Platform** | **Pure Rust `egui` + `wgpu`** (`eframe` + `egui_dock`) with modernized IDE shell (Activity Rail, collapsible Explorer/Inspector sidebars, compact top toolbar, bottom command/history bar, Dark/Light themes, `Ctrl+K` Command Palette); SysON/Clause 7 views; `rstar` R-tree frustum culling + LOD; modular Project Fluent `.ftl` i18n (9 languages + CJK fonts); compressed OMG stdlib + `wasm-release` profile; Native + WASM (`trunk`). | Implemented in `syssur-app`, deployed to GitHub Pages via CI/CD. |
| **Persistence & Auth** | **Dual SQLite & PostgreSQL (`StoreBackend`)** behind `ProjectStore` trait (TLS `rustls`, versioned `v1..v3` migrations, `LISTEN/NOTIFY` multi-replica relay, `pg_advisory_lock`); **OIDC/JWT Auth (`syssur-auth`) + Multi-Layer Server RBAC & `BlackBox`/`Deny` Enforcement + Audit Log**. | Implemented across `syssur-model::policy`, `syssur-lang::visibility`, `syssur-auth`, `syssur-store` (`SqliteStore` + `PostgresStore`), `syssur-server`, `syssur-cli`/`syssur-mcp`, and `syssur-app`. |
| **Command Layer & AI (MCP)** | **Unified Command Architecture** (`syssur-cmd`): UI, CLI, LLM assistant (HTTP providers + CLI backends: `agy`, `claude`, `gemini`, `codex`, `copilot`, `opencode`), and MCP server (with sandboxed Rhai Code Mode) share typed span-anchored commands. | Implemented across `syssur-cmd`, `syssur-app`, `syssur-cli`, and `syssur-mcp`. |
| **ALM & Requirements Interop** | **Bidirectional ALM Synchronization (`syssur-alm`)**: Codebeamer REST v3 (incl. OAuth2 PKCE/SSO & custom-field discovery), OMG ReqIF 1.2/`.reqifz` (incl. WASM binary picker), OSLC Core 3.0/RM/AM + TRS + Delegated UI Dialogs, MCP ALM tools, HMAC webhooks & scheduled sync, ambient `@AlmItem` bindings, 3-way diff & conflict resolution, `.syssur/alm.json` + opt-in `0600` credentials, WASM CORS proxy via `syssur-server`. | Implemented across `syssur-lang`, `syssur-alm`, `syssur-server`, `syssur-cli`/`syssur-mcp`, and `syssur-app`. |
| **SysML v1 Migration** | **Pure-Rust OMG Part 2b Migration Engine (`syssur-migrate`)**: WASM-compatible importer for **OMG XMI 2.5.1 (`.xmi`)**, **Eclipse Papyrus (`.uml` + `.notation` / `.zip`)**, **Cameo/MagicDraw (`.mdzip`/`.xml`)**, and **Enterprise Architect XMI**; full structural, requirements, parametrics, behavioral (`StateMachine`, `Activity`, `Interaction`, `Operation`, `UseCase`), and diagram-to-view (`views.sysml` + absolute `@DiagramLayout` `v2`) migration; dual workspace modes, opt-in `@MigrationSource(xmiId=...)` traceability, auto-validation against the embedded OMG `2026-10` stdlib, structured JSON/Markdown Migration Reports, and Desktop/WASM/VS Code GUI + CLI (`syssur migrate`) + MCP (`migrate_sysml_v1`). | Phase 5A + 5B Implemented (`syssur-migrate`, `syssur-layout`, `syssur-lang`, `syssur-cli`, `syssur-app`). |
| **Document Generation** | **Pure-Rust Configurable DocGen (`syssur-docgen`)**: Native & WASM Word (`.docx` with native vector `asvg:svgBlip` + corporate `.docx` template merge), 100% vector PDF 1.4 (`usvg::Tree` → Form XObjects + Korean/Japanese/Chinese Type0 CIDFonts + clickable TOC/Outlines), standalone HTML5, and Markdown; 7 V-Cycle presets, 14 composable sections, Git-versionable `.syssur-doc.json` specs; surfaced in GUI Document Wizard, CLI (`syssur doc` / `syssur export`), MCP (`generate_document`), and Rhai `code_mode`. | Implemented (`syssur-docgen`, `syssur-export`, `syssur-cli`, `syssur-app`). |

---

## System Architecture

```mermaid
flowchart TB
    subgraph Clients["Clients (Pure Rust: Native Desktop & Browser WASM)"]
        UI["syssur-app (egui + wgpu / eframe + egui_dock)\nActivity Rail | Command Palette | Explorer | Split .sysml Editor | Diagram Canvas | Traceability | Verification | ALM Sync"]
        LocalCollab["syssur-collab (Loro CRDT)\nCanonical .sysml Text Doc + Live Peer Presence"]
        LocalLang["syssur-lang (Adapter over sysml-toolkit)\nParser, AST, Resolution, Eval/Units, RDF/JSON/XMI/KPAR"]
        CmdClient["syssur-cmd\nTyped Commands -> Span-Anchored .sysml Edits"]
        AlmClient["syssur-alm\nCodebeamer REST v3 | ReqIF 1.2 | OSLC-RM\n3-Way Diff & @AlmItem Sync"]
        Migrate["syssur-migrate\nOMG Part 2b SysML v1 -> v2\nXMI | Papyrus | Cameo .mdzip | EA\nMigration Report & Validation"]
        UI --> CmdClient
        UI --> AlmClient
        UI --> Migrate
        AlmClient --> CmdClient
        Migrate --> CmdClient
        Migrate --> LocalLang
        CmdClient --> LocalCollab
        LocalCollab --> LocalLang
        LocalLang --> UI
    end

    subgraph Server["syssur-server (Rust / axum + tokio)"]
        WS["WebSocket Sync Hub\nRoom-per-Module CRDT + Presence Broadcast"]
        SolveHTTP["HTTP Analysis API (/api/v1/verify, /api/v1/eval)\nInterval Propagation + Z3 SMT Offload for WASM"]
        OslcAlm["OSLC Core 3.0 / RM / AM + TRS Provider\n& ALM Proxy (/oslc/*, /api/v1/alm/*)"]
        GitSync["Git Materializer\nCommits canonical .sysml to Git"]
        MCP["syssur-mcp (stdio + HTTP)\nHybrid Tools + Sandboxed Rhai Code Mode"]
        Auth["OIDC / JWT Auth (syssur-auth)\nJWKS Discovery, Token Validation & Identity Propagation\n([Remaining] Server RBAC)"]
        WS --> Auth
        Auth --> GitSync
        MCP --> CmdClient
        MCP --> Migrate
    end

    subgraph External["External ALM Systems"]
        ExternalAlm["External ALM Tools\nCodebeamer REST v3 | OSLC-RM | ReqIF 1.2"]
    end

    subgraph Storage["Persistence Layer (syssur-store trait)"]
        DB[("SQLite (Implemented)\n-> PostgreSQL (Remaining)\nCRDT Snapshots & Traceability Index")]
        Git[("Git Repositories\nPure human-readable .sysml\n(zero JSON sidecar files)")]
    end

    LocalCollab <-->|"WebSocket CRDT Deltas & Presence"| WS
    UI -.->|"CORS HTTP JSON (WASM / Remote)"| SolveHTTP
    UI -.->|"WASM ALM Proxy (/api/v1/alm/*)"| OslcAlm
    AlmClient <-->|"Desktop Direct REST / OSLC / ReqIF"| ExternalAlm
    OslcAlm <-->|"Proxy & OSLC / TRS Federation"| ExternalAlm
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

### 3. SysML v1 → v2 Migration Pipeline (OMG Part 2b)
- **Pure-Rust, WASM-Compatible Crate (`crates/syssur-migrate`):** Reuses workspace `roxmltree` (XML/XMI), pure-Rust `flate2` PKZIP extraction (for `.mdzip`, matching `.kpar`/`.reqifz`), and `syssur-lang` (for formatting, ambient `@MigrationSource` metadata, and validation against the bundled OMG `2026-10` stdlib) — zero native-only dependencies.
- **Stage 1 — Dialect-Normalizing XMI/Archive Loader (`loader.rs`, `dialects/{omg_xmi,papyrus,cameo,ea}.rs`):** Detects `.mdzip` ZIP vs. XML/XMI/UML streams, resolves attribute & child-element `xmi:idref`/`href` references, normalizes stereotype applications across OMG XMI 2.5.1, Eclipse Papyrus UML2, Cameo/MagicDraw hostless `.ecore` namespaces, and Enterprise Architect XMI (`UML:TaggedValue` / `SysML1.x:*`), and skips standard UML/SysML libraries plus tool customization profiles (`MagicDraw` `DSL_Customization`, `UI_Prototyping_Profile`, non-config `SimulationProfile` artifacts).
- **Stage 2 — Unified SysML v1 Intermediate Representation (`v1_ir.rs`):** Typed in-memory graph of UML4SysML metaclasses, applied SysML 1.x stereotypes, tagged values, ownership/references, `xmi:id` provenance, and diagram metadata.
- **Stage 3 — OMG Part 2b Transformer & Emitter (`transform/`, `emit.rs`):** Deterministic multi-pass transformation following OMG *SysML v2.1 Part 2b* (quoting non-identifier v1 names, resolving scoping/visibility rules, and emitting idiomatic `.sysml` split per top-level package by default with a `--single-file` option and opt-in `@MigrationSource(xmiId = "...")` traceability toggle).
- **Stage 4 — Post-Migration Validation & Migration Report (`validate.rs`, `report.rs`):** Runs `syssur-lang` against the embedded OMG `2026-10` stdlib and generates a structured per-element Migration Report (`Mapped`, `Approximated`, `Unmapped`, `Skipped` with `xmi:id`, source kind/stereotype, v2 qualified target, rationale, and post-migration diagnostics) exportable as JSON or Markdown.
- **Dual Workspace Import Modes (`workspace.rs`):**
  - *Import as New Workspace:* Creates a fresh project directory (Desktop/CLI) or resets the active in-memory workspace (WASM/VS Code) with the migrated `.sysml` files and optional report.
  - *Import into Current Workspace:* Detects top-level package & filename collisions with explicit `Rename` / `Merge` / `Skip` resolution and commits generated files into the active Loro CRDT workspace as a single atomic undoable operation.

---

## Rust Workspace Structure

```text
syssur/
├── Cargo.toml                  # Rust workspace manifest
├── .github/workflows/          # GitHub Actions CI, GitHub Pages WASM deploy, Multi-platform Releases
├── crates/
│   ├── syssur-model/           # Domain graph, InstancePath, Clause 7 FilterExpr, TraceabilityGraph
│   ├── syssur-lang/            # Open-MBEE sysml-toolkit adapter, compressed stdlib, eval/units/SMT solver, RDF/JSON-LD/RDF-XML/XMI/KPAR, ambient @DiagramLayout & @AlmItem
│   ├── syssur-alm/             # Codebeamer REST v3, ReqIF 1.2/.reqifz, OSLC-RM consumer, .syssur/alm.json, 3-way diff & TextEdit planner
│   ├── syssur-migrate/         # OMG Part 2b SysML v1 -> v2 importer (XMI, Papyrus .uml, Cameo .mdzip, EA), Migration Report & workspace merger (Phase 5A implemented)
│   ├── syssur-layout/          # Deterministic Dagre layout (AST-span pre-sort) + orthogonal router + @DiagramLayout DSL
│   ├── syssur-cmd/             # Unified command engine + planner + undo/redo history
│   ├── syssur-collab/          # Loro CRDT document sync + UserPresence awareness (Native + WASM)
│   ├── syssur-store/           # Async ProjectStore trait + SQLite, Git snapshot materializer, pinned Git dep resolver & forge sync
│   ├── syssur-auth/            # OIDC discovery, JWKS caching, JWS cryptographic verification & UserIdentity claims
│   ├── syssur-server/          # Axum WS CRDT hub + Git sync + OIDC/JWT auth + OSLC/TRS Provider + /api/v1/{auth/me,projects/*/sessions,verify,eval,deps/resolve,forge/*,alm/*} APIs
│   ├── syssur-export/          # Pure-Rust SVG, PNG (resvg/tiny-skia), PlantUML, and Mermaid diagram exporters
│   ├── syssur-cli/             # Headless CI/CD CLI (`syssur`, incl. `syssur alm`) & MCP Server (`syssur-mcp` + Rhai Code Mode + LocalPolicy)
│   └── syssur-app/             # Pure Rust egui + wgpu/WebGL2 IDE (Command Palette, Dark/Light themes, AI assistant + Copilot CLI, ALM Sync modal, WASM build)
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

### Phase 2 — MCP Server, Auth & Interoperability (Completed; Postgres & Server RBAC Remaining)
- [x] **MCP Server (`syssur-mcp`):** `stdio` and Streamable HTTP transports, Hybrid tools (`list_packages`, `get_sysml_source`, `query_traceability`, `get_diagnostics`, `impact_analysis`, `apply_command`, `propose_sysml_edit`), and sandboxed Rhai Code Mode (`sysml` policy/transactional commit/rollback).
- [x] **Local RBAC Policy Engine (`syssur-cli/src/policy.rs`):** Role (`Viewer`, `Editor`, `Verifier`, `Admin`) and package visibility (`WhiteBox` vs. `BlackBox`) gating for CLI/MCP operations.
- [x] **OIDC / JWT Authentication (`syssur-auth`):** Token validation, user session identity claims, and identity propagation into `syssur-server` (including WebSocket presence anti-spoofing and Git snapshot author attribution).
- [x] **Normative Interchange & Semantic Exports:** OMG SysML v2 Compact/Full JSON + JSON import, XMI 2.5.1, `.kpar` archive import/export, **RDF/Turtle (`.ttl`)** and **JSON-LD (`.jsonld`)** OSLC semantic projections, plus SVG/PNG/PlantUML/Mermaid diagram exports.
- [x] **Cross-Repo Pinned Git-Revision Module Resolver (`syssur-store/src/git_deps.rs`, `syssur deps`, `POST /api/v1/deps/resolve`):** Discovers `syssur-deps.json` manifests and ambient `@GitDependency` annotations in `.sysml` files, resolves transitive pinned commits/tags/SHAs with subdir support and cycle detection into bare Git object caches, and generates reproducible `syssur-deps.lock.json` lockfiles.
- [x] **GitHub / GitLab / Gitea Permission Sync (`syssur-store/src/forge.rs`, `syssur sync-permissions`, `POST /api/v1/forge/sync-permissions`):** Queries collaborator/member permissions across GitHub, GitLab, and Gitea APIs and translates them into Syssur RBAC roles (`Viewer`/`Verifier`/`Editor`/`Admin`) and `PolicyFileSpec`-compatible package visibility rules (`white-box`/`black-box`/`deny`).

### Phase 3 — Extended SysML v2 Views, Verification & CI/CD (Completed)
- [x] **Full SysML v2 Diagram Suite:** General, Interconnection, Action Flow, State Transition, Sequence, Use Case, Package/Comment, Geometry (3-view orthographic), Grid (tabular), Browser, and Table 24/25 View rendering.
- [x] **Verification & Expression/Unit Dashboard (`CenterTab::Verification`):** Requirements/constraints KPI cards, verdict filters, jump-to-source links, interactive scoped SysML v2 expression evaluator, cross-dimension unit converter, and local/server **Interval Propagation + Z3 SMT solver** reports with witness values and narrowed feature domains.
- [x] **Headless CI/CD & Releases (`syssur` CLI + GitHub Actions):** `syssur check`/`lint`/`trace`/`verify --solve`/`export`/`fmt`/`impact` with SARIF output, CI workflow, cross-platform binary releases, and automated GitHub Pages WASM deployment.

### Phase 4 — IDE Modernization, WASM Optimization & ALM Synchronization (Completed)
- [x] **Modernized IDE Shell, Theme System & Command Palette (`syssur-app`):** Activity Rail, Dark/Light `ThemePalette`, `Ctrl+K` Command Palette, refactored modular UI panels, and full Project Fluent `.ftl` coverage (including Inspector) across all 9 locales.
- [x] **Full `AppSettings` & Recent Workspaces Persistence (`syssur-app`):** Versioned cross-platform persistence (`settings.json` on Desktop, `localStorage` on WASM, legacy migration) covering display/HiDPI scale, font size, theme, locale, editor settings, and MRU **Project -> Recent Workspaces**.
- [x] **WASM Size Reduction & Stdlib Compression (`syssur-lang`, `Cargo.toml`):** Compressed embedded OMG SysML v2 stdlib bundle and tuned `wasm-release` build profile, plus hot-path optimization.
- [x] **AI Assistant Expansion (`syssur-app/src/llm/`):** Added **GitHub Copilot CLI (`copilot`)** preset, auto-detection, `--help` model discovery, and streaming JSONL execution, plus **`VsCodeCopilot` (`WireProtocol::VsCodeLm`)** for zero-binary enterprise GitHub Copilot usage via VS Code's official Language Model API (`vscode.lm`).
- [x] **Bidirectional ALM & Codebeamer Synchronization (`syssur-alm`, `syssur-lang`, `syssur-server`, `syssur-cli`, `syssur-app`):** Ambient `@AlmItem` bindings, Codebeamer REST API v3 + OAuth2 PKCE/SSO + `/v3/trackers/{id}/fields` discovery, OMG ReqIF 1.2 / `.reqifz` round-trip (incl. WASM browser file picker), OSLC Core 3.0 / RM 2.1 / AM 2.1 + TRS + Selection/Creation Delegated UI Dialogs (`/oslc/*`), `/api/v1/alm/*` WASM CORS proxy + HMAC-SHA256 webhooks & scheduled sync triggers, extension-host `AlmHttpRequest` HTTP bridge when hosted inside VS Code (`wasm32`), `syssur alm` CLI + policy-enforced `syssur-mcp` ALM tools, and IDE **ALM Sync** modal + Inspector link card with 3-way conflict resolution and atomic undo/redo.
- [x] **Zero-Toolchain VS Code Extension (`vscode-syssur/`):** Hosts the precompiled WASM `syssur-app` inside a VS Code Webview with typed `postMessage` bridges (`syssur-app/src/vscode.rs`, `src/lmBridge.ts`, `src/workspaceSync.ts`, `src/almFetchBridge.ts`), `.sysml`/`.kerml` TextMate grammar, official `vscode.lm` enterprise GitHub Copilot tool loop + single-step undo, live workspace `.sysml` sync + UTF-8 span reveal (`OpenFileAtSpan`), and Node Fetch ALM extension-host proxy + `.vsix` CI release packaging.

### Phase 5 — SysML v1 → v2 Migration (`syssur-migrate`; 5A & 5B Implemented)

#### Phase 5A — Core Dialects, Structure/Requirements/Parametrics & All Surfaces (Completed)
- [x] **Crate Scaffold & Dialect Loaders (`crates/syssur-migrate`):** Add `syssur-migrate` to workspace (`roxmltree` + pure-Rust PKZIP/`flate2` + `syssur-lang`, WASM-compatible); implement auto-detecting parsers and profile/library skip rules for OMG XMI 2.5.1 (`.xmi`), Eclipse Papyrus (`.uml`), Cameo/MagicDraw (`.mdzip`/`.xml`), and Enterprise Architect XMI (`.xml`/`.xmi`).
- [x] **OMG Part 2b Structural, Requirements, Parametrics & Instance Mapping:** Transform Packages/Models (`package`), Blocks (`part def`), plain Classes (`occurrence def`), Part/Value/Reference/Shared properties, Ports (`InterfaceBlock` → `port def`, `ProxyPort`/`FullPort`/`FlowPort` → `port` + `~` conjugation), Connectors/BindingConnectors/ItemFlows, ValueTypes/Units/PrimitiveTypes (`attribute def` + `ScalarValues`/`ISQ`/`SI`), Signals (`item def`), Enumerations (`enum def`), ConstraintBlocks & owned Boolean constraints (`constraint def` + `assert constraint`), Requirements & traceability (`requirement`, `satisfy`, `verify`, `derive`, `refine`, `trace`, `«TestCase»` → `verification def`), Allocations (`allocate`), Instances & Slots, Generalization/Subsetting/Redefinition (`:>`/`:>>`), and Comments/Docs (`doc`).
- [x] **Multi-File Emitter, `@MigrationSource` Toggle, Stdlib Validation & Report:** Emit idiomatic `.sysml` split per top-level package (plus single-file option), add ambient `@MigrationSource` opt-in traceability in `syssur-lang`, auto-validate output via `syssur-lang` against the embedded OMG `2026-10` stdlib, and produce JSON/Markdown Migration Reports (`Mapped`/`Approximated`/`Unmapped`/`Skipped` + `xmi:id` + diagnostics).
- [x] **Dual Workspace Modes & Collision Handling:** Implement **Import as New Workspace** and **Import into Current Workspace** (top-level package/filename collision detection with `Rename`/`Merge`/`Skip` + atomic undoable CRDT/workspace commit).
- [x] **IDE GUI, CLI & MCP Surfaces:** Add **Project → Import SysML v1…** + `Ctrl+K` Command Palette modal in `syssur-app` (Desktop file dialog + WASM/VS Code browser `<input type="file">` picker, mode/options toggles, filterable Migration Report preview, JSON/MD export, 9-locale Fluent `.ftl` strings), `syssur migrate` CLI subcommand in `syssur-cli` (`--mode new|extend`, `--single-file`, `--trace-ids`, `--strict`, `--report`, `--validate`), and policy-gated `migrate_sysml_v1` tool in `syssur-mcp` for AI-assisted migration cleanup.
- [x] **Dialect Fixture Test Suite:** Add golden unit/integration fixtures for OMG XMI 2.5.1, Papyrus `.uml`, Cameo `.mdzip`, and EA XMI verifying zero-error `syssur-lang` parsing and Migration Report accuracy across native & `wasm32` targets.
- [x] **Native Functional Safety Library (`AutomotiveSafety::ISO26262`):** Bundled `ISO26262.sysml` under `LibraryCategory::SyssurDomain` covering Part 3 (Item, `MalfunctioningBehavior`, `OperationalSituation`, `HazardousEvent`, `CausesHazard :> Causation`, `HARAAnalysis`, `calc def DetermineASIL`, `SafetyGoal` with FTTI & SafeState) and Part 4/9 (`FunctionalSafetyRequirement`, `TechnicalSafetyRequirement`, `@Asil`, `@AsilDecomposition`, `@FreedomFromInterference`, `calc def AsilRank`, `constraint def AsilDecompositionConstraint`, SemanticMetadata `#malfunction`/`#hazardousEvent`/`#safetyGoal`/`#fsr`/`#tsr`), ISO 26262 HARA extraction & normative lint rules in `syssur-lang::safety`, color-coded ASIL badges in `syssur-export`, and **HARA Matrix** tab (`CenterTab::Hara`) + **Automotive AEB** preset in `syssur-app`.
- [x] **SMT Verification of ISO 26262-9 ASIL Decompositions (`syssur-lang::safety_smt`):** Formal `sysmlv2-solve` (Interval Propagation + Z3 SMT) proof generation and witness synthesis for single-level & recursive multi-level `@AsilDecomposition` annotations and requirement hierarchies, combined with architectural Freedom From Interference (FFI / CCF) checks (distinct/non-nested allocations, direct coupling, upstream shared CCF resources vs qualified downstream voters, `@FreedomFromInterference`), surfaced in `SmtVerifyResponse`, `syssur verify --solve`, MCP `verify_asil_decompositions`, `syssur-server`, `CenterTab::Verification`, and `CenterTab::Hara`.
- [x] **Automated Safety Artifact Generation (`syssur-lang::safety_analysis`):** Hybrid FMEA/FMECA (S/O/D, RPN, AIAG-VDA Action Priority, diagnostic coverage & residual FIT) and Fault Tree Analysis (FTA with IEC 61025 `AND`/`OR` gates inferred from `@AsilDecomposition` redundancy + connections or `@FaultTreeGate`, Minimal Cut Sets SPF/DPF, ISO 26262-5 PMHF computation) derived from `InstanceNode` trees & `ActionNode` graphs, exposed via `syssur safety fmea|fta`, MCP `generate_fmea|generate_fta`, CSV/Markdown/JSON/SVG/Mermaid/Open-PSA XML exports, and unified Sûreté tabs (`HARA | FMEA / FMECA | FTA` + `fta_canvas`) in `syssur-app`.
- [x] **Automotive Cybersecurity & TARA (`AutomotiveCybersecurity::ISO21434` & `syssur-lang::cyber`):** Native ISO/SAE 21434 domain library (`#asset`, `#damageScenario`, `#threatScenario`, `#attackPath`, `#cyberGoal`, `#cyberControl`, `@Asset`, `@Threat`, `@AttackVector`, `@CyberControl`, `@CAL`), hybrid asset & attack-surface discovery, S/F/O/P Impact Rating + ISO 26262 safety bridge, 5-factor Attack Potential → Feasibility → Risk Value (1..5) & CAL 1..4 calculation, MITRE CWE attack trees & multi-hop connection discovery, 7-category UNECE R155 Annex 5 coverage + normative linter, `syssur cyber` CLI, MCP `generate_tara|generate_attack_paths|check_iso21434`, `ConnectedVehicleTara` preset, and dedicated `CenterTab::Tara` (`TARA Matrix | Attack Paths (CWE) | UNECE R155 / ISO 21434` + `attack_canvas`) in `syssur-app`.
- [x] **Model-Based Product Line Engineering (`Variability::MBPLE` & `syssur-lang::variability`):** Native SysML v2 `variation`/`variant` support (`@Requires`, `@Excludes`, `@VariantGroup`, `assert constraint`) across Architecture, Behavior, Requirements, Safety/Cyber, and Parameters; embedded MRV backtracking CSP/SAT solver (Native & WASM) + native Z3/`sysmlv2-solve` verification (`verify_configuration_with_z3`), real-time incompatibility blocking with conflict explanations, bidirectional `.sysml` materialization with undo/redo, CSV/Markdown exports, `syssur mbple` CLI, MCP tools (`list_variations`, `solve_configuration`, `materialize_variant`), `VehicleProductLine` preset, and dedicated `CenterTab::Variability` (`Configuration Matrix | Constraints & Z3 Solver`) in `syssur-app`.
- [x] **Traceability Suspect Links (`Traceability::SuspectLinks` & `syssur-lang::suspect`):** Automatic in-source `@SuspectBaseline` & `@LinkReview` metadata tracking semantic SHA-256 fingerprints across native SysML v2 `Satisfy` and `Verify` links; direct + BFS transitive propagation, Before/After field diffs, atomic undoable baseline & single/batch acknowledgement workflow in `CenterTab::Traceability`, `SUSPECT` / `SUSPECT (T)` diagram badges & explorer markers, `suspect-link` lint rule, CLI (`syssur suspect status|baseline|ack --fail-on-suspect`), and MCP (`list_suspect_links`, `baseline_suspect_links`, `acknowledge_suspect_link`).
- [x] **Requirements Numbering, Uniqueness & Glossary Formalization (`RequirementsEngineering` & `syssur-lang::req_engineering`):** Configurable per-package/hierarchical requirement numbering (`@IdScheme`: `REQ-001`, `SAF-001`, `CYB-001`, `REQ-001.1`) preserving existing IDs with auto-numbering on creation, active uniqueness enforcement (`req-duplicate-id` Error + 1-click Quick-Fix), hybrid SysML v2 glossary (`@GlossaryTerm` + automatic model attribute indexing), bilingual EN/FR INCOSE/EARS textual quality scoring & ambiguity detection, quantitative threshold/range extraction → 1-click `require constraint { ... }` insertion with atomic Undo/Redo in `CenterTab::Traceability` (`Quality & Glossary` sub-view), CLI (`syssur req check|number|glossary|formalize`), and MCP (`check_requirements`, `assign_requirement_ids`, `formalize_requirement`).
- [x] **AUTOSAR ARXML Gateway (`AutomotiveAutosar::AUTOSAR` & `syssur-autosar`):** Native strict-opt-in SysML v2 AUTOSAR metadata library (`@Ecu`, `@SwComponent`, `@SenderReceiver`, `@ClientServer`, `@ServiceInterface`, `@Runnable`, `@AutosarDataType`) and pure-Rust `autosar-data`-backed exporter (Native & WASM) generating XSD-validated **AUTOSAR Classic** (`ECU-INSTANCE`, `COMPOSITION-SW-COMPONENT-TYPE`, `APPLICATION/SENSOR-ACTUATOR/SERVICE/CDD-SW-COMPONENT-TYPE`, `SENDER-RECEIVER-INTERFACE`, `CLIENT-SERVER-INTERFACE`, `P/R-PORT-PROTOTYPE`, `ASSEMBLY-SW-CONNECTOR`, `SWC-INTERNAL-BEHAVIOR` / `RUNNABLE-ENTITY` / `TIMING-EVENT`) and **AUTOSAR Adaptive** (`SERVICE-INTERFACE`, `SOMEIP-SERVICE-INTERFACE-DEPLOYMENT`, `ADAPTIVE-APPLICATION-SW-COMPONENT-TYPE`, `MACHINE`, `EXECUTABLE`) files across `R22-11` / `R23-11` / `R24-11`, supporting single-file and `--split-by-ecu` multi-file output via `syssur export arxml`, MCP `export_arxml`, `syssur-app` Export modal (Desktop & WASM download), and the `AutosarVehicleEcu` preset.
- [x] **Simulation, FMI 2.0/3.0 CS+ME & Multiphysics Trade Studies (`crates/syssur-sim`):** Pure-Rust portable (Native & WASM) simulation crate encapsulating **`fmi-tools/rust-fmi`** (`fmi-schema` FMI 2.0/3.0 + native `fmi` CS & ME binary execution, `FMI-LS-BUS` CAN/CAN-FD/CAN-XL binary codec, `FMI-LS-WASM` archive detection, Euler/RK4/RK45 Dormand-Prince ODE integrators with zero-crossing bisection, and Rhai SIL virtual FMUs); **100% native SysML v2 / KerML step-by-step behavioral execution** (`Action`, `State` incl. `parallel` regions & `entry`/`do`/`exit`, `Sequence`, Occurrences & reversible Snapshots, breakpoints, live canvas animation overlay, SysML v2 `snapshot` trace export, and zero-metadata auto-generated UI Mock-ups); **Trade Studies, What-If, 2D Pareto, Tornado sensitivity & deterministic Monte-Carlo (Random/LHS, P5/P50/P95, requirement pass rates)**; **External Multiphysics Solver Bridges** (`OpenModelica`, `MATLAB/Simulink`, `Mathematica`, `HTTP/JSON`) + pure-Rust **CSV / Excel `.xlsx`** & sensor ingestion; surfaced across `syssur-server` (`/api/v1/sim/*`), `syssur sim` CLI & Rhai `code_mode`, 5 MCP tools (36 hybrid tools total incl. `generate_document`), `EvThermalCruiseSil` preset, and two dedicated GUI tabs (`CenterTab::Simulation` & `CenterTab::TradeStudies`).

#### Phase 5B — Behavioral Mapping & Diagram-to-View/`@DiagramLayout` Migration (Completed)
- [x] **State Machines & Operations:** Map `StateMachine` (`state def`, incl. orthogonal `parallel` regions), simple/composite/final/initial states & pseudostates, `entry`/`do`/`exit` behaviors, `Transition` (`transition ... first ... accept ... if ... do ... then ...`) with auto-synthesized signal `item def`s and guard attributes, and Block `Operation`s (typed `action` with `in`/`out`/`inout`/`return` parameters).
- [x] **Activities & Actions:** Map `Activity` (`action def` / `verification def` for `«TestCase»`), call/opaque/accept/send actions, input/output pins & parameter nodes, `ControlFlow` (`first ... [if ...] then ...`), `ObjectFlow` (`flow ... from ... to ...`), `Decision`/`Merge`/`Fork`/`Join` control nodes, and `ActivityPartition` swimlanes.
- [x] **Interactions & Use Cases:** Map `Interaction` lifelines (`part` + ordered `event occurrence` / `then event occurrence`), messages (`message ... from ... to ...`), and `CombinedFragment` (`alt`/`opt`/`loop`/`par` preserving nested events & operand guards) into `SequenceView`-compatible `occurrence def`, plus `UseCase`/`Actor` (`use case def`, `actor`, `include use case`, `extend`).
- [x] **Diagram-to-View & `@DiagramLayout` `v2` Absolute Anchoring:** Upgraded `@DiagramLayout` to pure absolute anchoring (`v2;dir=...;n:<Key>@x,y[wxh];p:...;e:...`) with automatic `dagre` fallback for unpinned/newly-added nodes; extracted Cameo/MagicDraw (`.mdzip`/`.xml`), Enterprise Architect (`<xmi:Extension><diagrams>`), and Eclipse Papyrus (`.notation` via `.zip`, auto-sibling, `--notation`, and GUI picker) diagrams into dedicated `views.sysml` (`StandardViewDefinitions::*`) with independent `--no-diagrams` / `--no-layouts` toggles across CLI, MCP, and GUI.
- [x] **Configurable Engineering Document Generation (`crates/syssur-docgen`):** Pure-Rust Native & WASM Word (`.docx`) / PDF 1.4 / standalone HTML5 / Markdown generator equivalent to Cameo Report Wizard / Ansys DocGen — 7 V-Cycle presets (`SDD`, `SRS`, `ICD`, `V&V`, ISO 26262 Safety Case, ISO 21434 Cyber TARA, Full Model Book), 14 composable sections, Git-versionable `.syssur-doc.json` specs, corporate `.docx` template inheritance & `{{...}}`/`{{section:...}}` injection (with fragmented run coalescing), **100% vector diagrams** (native OOXML `asvg:svgBlip` + 1× PNG fallback in `.docx`, direct `usvg::Tree` → PDF Form XObject vectors in `.pdf`, inline `<svg>` in `.html`), full **9-locale including Korean (`ko`) & Japanese (`ja`)** CJK support (PDF Type0 CIDFonts + East-Asian `w:rFonts` + CJK diagram vectorization), surfaced across the GUI Document Wizard (`syssur-app`), CLI (`syssur doc` / `syssur export docx|pdf|html|md`), MCP (`generate_document`), and Rhai `code_mode`.

### Phase 6 — Enterprise Persistence & Authorization (Completed)
- [x] **PostgreSQL `ProjectStore` Backend (`syssur-store/src/postgres.rs`, `StoreBackend`):** Dual SQLite & PostgreSQL backend selected automatically via `SYSSUR_DB` (`sqlite:...` vs `postgres://...`), TLS (`rustls`), versioned `v1..v3` migrations (`project_files`, `trace_links`, `project_policies`, `audit_logs`), multi-replica `LISTEN/NOTIFY` cluster event relay (`SYSSUR_PG_SYNC`), distributed `pg_advisory_lock` coordination for Git commits and ALM schedulers, `docker-compose.yml`, and GitHub Actions `postgres-integration` CI job.
- [x] **Server-Side RBAC, `BlackBox`/`Deny` Visibility & Audit Trail (`syssur-model::policy`, `syssur-lang::visibility`, `syssur-auth::policy`, `syssur-server/src/rbac.rs`, `syssur-app/src/ui/governance.rs`):** Multi-layer RBAC resolver (DB project policy + persisted Forge sync > `SYSSUR_POLICY_FILE` > OIDC/JWT claims > fail-closed `Viewer` default when auth required), per-peer filtered WebSocket CRDT fan-out (`WhiteBox` Loro deltas, `BlackBox` read-only `SyncMessage::ReadOnlySnapshot` interface projections, `Deny` hidden files & masked presence, `Verifier` verification-only diff check, `SyncMessage::Error` rejections), full OSLC/TRS & ALM policy enforcement, Admin REST API (`GET/PUT /api/v1/projects/{id}/policy`, `GET /api/v1/projects/{id}/audit`), and Governance & Access UI panel + Role/Read-Only badges in `syssur-app` across all 9 locales.

---

## Verification Status
- **Automated Workspace Suite:** `RUSTFLAGS="-D warnings" cargo test --workspace` covers all 16 workspace crates — `syssur-model`, `syssur-lang`, `syssur-alm`, `syssur-migrate`, `syssur-autosar`, `syssur-sim`, `syssur-docgen`, `syssur-layout`, `syssur-cmd`, `syssur-collab`, `syssur-store`, `syssur-auth`, `syssur-export`, `syssur-cli`/`syssur-mcp`, `syssur-server`, and `syssur-app` (**270 passing tests**, zero warnings, zero `#[allow(clippy::...)]`, native + `wasm32-unknown-unknown` verified).
- **Cross-Platform CI:** GitHub Actions runs workspace tests, native/WASM `-D warnings` builds, `syssur check` SARIF dogfooding on `examples/rover-system` and `examples/doorbell-system`, and deploys the release WASM bundle to GitHub Pages via `trunk`.
- **Optional Live Manual Check:** Two-client live sync & presence check between `cargo run -p syssur-app` and Browser/WASM (`trunk serve`) connected to `cargo run -p syssur-server`.
