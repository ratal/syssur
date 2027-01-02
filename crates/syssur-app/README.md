# `syssur-app`

Pure-Rust multi-platform (Native Desktop + Browser WebAssembly) graphical SysML v2 IDE built on `egui`, `wgpu`, `eframe`, `egui_dock`, and `rstar`.

## Architecture & Modules
- **Application State & Orchestration (`src/app/`)**: Workspace lifecycle (`project.rs`), generation-aware cached reparse and lazy tab relayout state (`reparse.rs`), action dispatch (`actions.rs`, `commands.rs`), selection & focus (`selection.rs`), persistent versioned `AppSettings` & MRU recent workspaces (`settings_store.rs`), and WebSocket `loro` CRDT/presence sync (`sync.rs`).
- **Interactive Diagram Canvas (`src/canvas/`, `src/catalog.rs`)**: High-FPS `rstar` R-tree frustum-culled canvas supporting SysML v2 shapes (`shapes/`, `shape_palette.rs`), port pinning, orthogonal/manual edge routing (`edges.rs`), multi-select, drag/resize, context menus (`context_menu.rs`), focus mode, and live behavioral animation overlays.
- **Workbench UI & Domain Tabs (`src/ui/`, `src/views/`)**:
  - IDE chrome (`chrome/`), `Ctrl+K` Command & Symbol Palette (`command_palette.rs`), Light/Dark theme system (`theme.rs`), custom vector icons (`icons.rs`), dock manager (`dock.rs`).
  - Workspace-wide literal Find/Replace across loaded `.sysml` and `.kerml` files, with cross-file F3 navigation, affected-file confirmation, read-only blocking, and atomic undo/redo.
  - SysML v2 views (`views/browser.rs`, `geometry.rs`, `grid.rs`, `textual.rs`).
  - `GeometryView` extracts and renders the complete §9.7.3 `ShapeItems` family, including planar curves/surfaces, quadric and revolution surfaces, polyhedra, aliases, topology, inherited dimensions, transforms, and CSG roles; abstract or unresolved topology remains selectable through explicit placeholders.
  - Domain tabs: Traceability / Suspect Links / Req Quality & Glossary (`traceability.rs`), Verification & Expression/Unit Solver (`verification.rs`), ISO 26262 Safety HARA / FMEA / FTA (`hara.rs`, `fta_canvas.rs`), ISO 21434 Cyber TARA / CWE Attack Paths (`tara.rs`, `attack_canvas.rs`), MBPLE Variability Matrix (`variability.rs`), Native Simulation & FMI (`simulation.rs`), and Trade Studies / Pareto / Monte-Carlo (`trade_studies.rs`).
  - Modals: Configurable Word/PDF Document Wizard (`docgen.rs`), Bidirectional ALM / Codebeamer / ReqIF Sync (`alm/`), and SysML v1 → v2 Migrator (`migrate.rs`).
- **Built-in AI Assistant (`src/llm/`)**: Supports OpenAI, Anthropic, Gemini, Ollama, LM Studio, OpenRouter, Mistral, desktop CLI agent backends (`copilot`, `claude`, `gemini`, `codex`, `opencode`, `agy`), and enterprise GitHub Copilot via VS Code's `vscode.lm` API (`src/vscode.rs`) with live workspace tools and single-step undo. CLI agents may only edit files in a temporary copy of the workspace unless *Let the agent run any tool without asking* is enabled. Remembered desktop API keys are stored in the operating-system credential service and never written to `llm.json`; browser/WASM still uses explicitly opt-in local storage.
- **Internationalization & CJK Fonts (`src/i18n/`, `locales/`)**: Modular Project Fluent (`.ftl`) translations with 100% key parity across 9 locales (`en-US`, `fr`, `de`, `es`, `it`, `pt-BR`, `ja`, `zh-CN`, `ko`) and dynamic CJK font loading (`fonts.rs`) shared with vector diagram rendering.
- **Platform I/O (`src/io/`, `src/vscode.rs`)**: Native file dialogs (`rfd`), WebAssembly browser file picker/downloads, and typed VS Code Webview `postMessage` bridge.

## Quick Start & Testing
```bash
# Launch Desktop IDE
cargo run -p syssur-app

# Launch Browser/WASM IDE locally
cd crates/syssur-app && trunk serve --open

# Verify WASM build & run unit/UI tests
cargo check -p syssur-app --target wasm32-unknown-unknown
cargo test -p syssur-app
```
