# Syssur for Visual Studio Code

Embedded WebAssembly SysML v2 modeling workbench inside VS Code — zero Rust toolchain or local daemon required on end-user machines.

## Features
- **SysML v2 Modeling Workbench (`Syssur: Open SysML v2 Workbench`)**: Full interactive diagramming (General View, Interconnection View, Action Flow, State Transition, Sequence, Use Case, Requirements Traceability, Package Explorer) + live OMG SysML v2 Standard Library validation.
- **Enterprise GitHub Copilot (`vscode.lm`)**: Select **VS Code Copilot (LM API)** in *Settings -> AI Assistant* to use your organization's GitHub Copilot subscription natively with multi-step SysML modeling tools and single-step undo.
- **Live Workspace `.sysml` / `.kerml` Sync**: Edits in VS Code sync to the workbench; saving in Syssur updates workspace files; clicking elements in Syssur reveals exact spans in VS Code editors.
- **Codebeamer & OSLC Extension-Host Bridge**: Connect directly to corporate Codebeamer / OSLC servers through the VS Code extension host without CORS blocks or running `syssur-server`.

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
   npm install
   npm run compile
   npm test
   npx @vscode/vsce package
   ```
