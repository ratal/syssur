# `syssur-export`

Pure-Rust diagram scene builder and multi-format diagram exporter (SVG, PNG, PlantUML, Mermaid) shared by Desktop, CLI, Document Generation, and WebAssembly.

## Responsibilities & Modules
- **SysML v2 Diagram Scene Builder (`src/diagram/`)**: Builds layout-resolved visual scenes for General Views, Interconnection Views, Action Flow (`action_flow.rs`), State Transition (`state_machine.rs`), Sequence (`sequence.rs`), Requirements/Traceability (`requirements.rs`), and text/box sizing (`sizing.rs`), including ISO 26262 ASIL and Suspect Link badges.
- **Vector SVG Renderer (`src/svg.rs`)**: Generates crisp, themeable (Light/Dark) standalone SVG diagrams with flat solid-color vector primitives compatible with both browsers and native PDF vectorization (`syssur-docgen`).
- **PNG Rasterizer & CJK Font Support (`src/png.rs`)**: Pure-Rust `resvg` / `usvg` / `tiny-skia` rasterization with configurable scale, `parse_svg_tree(...)` exposure for vector consumers, automatic OS CJK font discovery on native targets, and explicit `extra_font_bytes` injection for WebAssembly.
- **Text Diagram Exporters (`src/plantuml.rs`, `src/mermaid.rs`)**: Exports SysML v2 views to PlantUML and Mermaid syntax.

## Targets & Testing
- Portable pure Rust (`native` + `wasm32-unknown-unknown`).
- Run unit tests:
  ```bash
  cargo test -p syssur-export
  ```
