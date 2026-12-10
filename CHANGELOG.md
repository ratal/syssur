# Changelog

All notable changes to Syssur are documented in this file.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and adheres to [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added
- **SysML v2 Modeling Core (`syssur-model`, `syssur-lang`, `syssur-layout`, `syssur-cmd`):** Full OMG SysML v2 Standard Library support, Clause 7/8 extraction, deterministic layout with border port pinning, orthogonal routing, inline `@DiagramLayout`, and span-anchored undo/redo.
- **Desktop & Browser/WASM Workbench (`syssur-app`):** Dockable `egui`/`wgpu` IDE shell across 9 locales (`en-US`, `fr`, `de`, `es`, `it`, `pt-BR`, `ja`, `zh-CN`, `ko`), AST-highlighted `.sysml` editor with `sysmlv2-lint` Quick Fixes, Verification & Expression/Unit dashboard, Command Palette, full `AppSettings` persistence, and built-in AI assistant (HTTP APIs, Copilot/Claude/Gemini/Codex/OpenCode CLIs, and VS Code `vscode.lm`).
- **Real-Time Collaboration, Auth & Verification Server (`syssur-collab`, `syssur-store`, `syssur-auth`, `syssur-server`):** Per-file Loro CRDT sync with live user presence, SQLite + pure `.sysml` Git snapshot commits, OIDC/JWT validation, Interval + Z3 SMT verification endpoints, pinned cross-repo Git dependencies, and forge RBAC sync.
- **CLI, MCP Server & Exporters (`syssur-cli`, `syssur-export`):** `syssur` CI/CD commands, sandboxed Rhai Code Mode, MCP server (`syssur-mcp`), and SVG, PNG, PlantUML, Mermaid, RDF/Turtle, JSON-LD, XMI 2.5.1, and `.kpar` exports.
- **ALM, Codebeamer, OSLC & ReqIF Sync (`syssur-alm`):** Ambient `@AlmItem` bindings, Codebeamer REST API v3 with OAuth2/PKCE and field discovery, OSLC-RM 2.1 / Core 3.0 + TRS + Delegated UI dialogs, OMG ReqIF 1.2 / `.reqifz`, HMAC-SHA256 webhooks & scheduled sync, and 3-way conflict resolution.
- **VS Code WASM Extension (`vscode-syssur`):** Prebuilt WebAssembly workbench inside a VS Code Webview with official `vscode.lm` GitHub Copilot integration, live workspace `.sysml` sync + UTF-8 span reveal, and Codebeamer/OSLC extension-host HTTP bridge.
- **App Versioning & Multi-Platform Packaging:** Compile-time Git SHA/build provenance (`syssur-model`), UI status bar & Settings About panel, `--version` flags, `/health` metadata, Linux `.deb`, Windows portable `.zip`, macOS `arm64` `.zip` (`Syssur.app`), and lockstep `bump-version.mjs` script.
