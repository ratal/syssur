# Syssur for Visual Studio Code

Embedded WebAssembly SysML v2 modeling workbench inside VS Code — zero Rust toolchain or local daemon required on end-user machines.

## Features
- **Full SysML v2 Modeling Workbench (`Syssur: Open SysML v2 Workbench`)**: Interactive diagramming (General, Interconnection, Action Flow, State Transition, Sequence, Use Case, Geometry, Grid, Browser, Table 24/25 views), live OMG SysML v2 `2026-10` Standard Library validation, Verification & Expression/Unit dashboard, ISO 26262 Safety (HARA/FMEA/FTA), ISO 21434 Cybersecurity (TARA/CWE/UNECE R155), MBPLE Variability, Requirements Quality & Suspect Links, Native SysML v2 Simulation / FMI / Trade Studies, AUTOSAR ARXML export, SysML v1 → v2 Migration, and Configurable Word (`.docx`) / Vector PDF Document Generation.
- **Enterprise GitHub Copilot (`vscode.lm`)**: Select **VS Code Copilot (LM API)** in *Settings → AI Assistant* to use your organization's GitHub Copilot subscription natively with multi-step SysML modeling tools and single-step undo.
- **Live Workspace `.sysml` / `.kerml` Sync**: Edits in VS Code (including multi-root workspaces) sync to the workbench; saving in Syssur updates workspace files; the built-in editor supports confirmed workspace-wide Find/Replace with atomic undo/redo; clicking elements in Syssur reveals exact UTF-8 spans in VS Code editors.
- **Validated Host/App Protocol**: The extension host rejects malformed or unknown webview messages at runtime before opening files, running language-model tools, writing the workspace, or proxying ALM HTTP.
- **Codebeamer & OSLC Extension-Host Bridge**: Connect directly to corporate Codebeamer / OSLC servers through the VS Code extension host without CORS blocks or running `syssur-server`. Public hosts require an explicit `syssur.almBridge.allowedHosts` entry; redirects are checked again, cross-origin redirects are rejected, and request/response sizes are bounded.
- **9-Locale Interface**: English, Français, Deutsch, Español, Italiano, Português (Brasil), 日本語, 简体中文, 한국어.

The workbench may connect to any `https://` or `wss://` server, and to `localhost`
without encryption. To use an unencrypted server elsewhere, add its hostname to
`syssur.network.allowedInsecureHosts`.

Workspace scans are cached between editor changes, and ordinary content edits
use delta messages instead of resending the entire workspace. Full scans use
bounded concurrency and can be tuned with `syssur.workspace.maxFiles`,
`syssur.workspace.maxFileBytes`, `syssur.workspace.maxTotalBytes`, and
`syssur.workspace.readConcurrency`. Syssur reports omitted or unreadable files
instead of silently returning a partial snapshot.

## Building the `.vsix` Locally
1. Build WebAssembly bundle into `vscode-syssur/media/`:
   ```bash
   trunk build crates/syssur-app/index.html --release --public-url "./"
   mkdir -p vscode-syssur/media
   cp -r dist/* vscode-syssur/media/
   ```
2. Compile and package the extension:
   ```bash
   cd vscode-syssur
   npm ci
   npm run compile
   npm test
   npx @vscode/vsce package
   ```
