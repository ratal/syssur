# `syssur-layout`

100% deterministic SysML v2 diagram layout engine, border port pin allocator, orthogonal/manual wire router, and `@DiagramLayout` `v2` codec.

## Responsibilities & Modules
- **Deterministic Layered & Compound Layout (`src/lib.rs`, `src/compound.rs`, `src/components.rs`, `src/types.rs`)**: Canonical AST-span pre-sorter feeding `dagre` so identical models always produce identical layouts across platforms and sessions, with compound container sizing and disconnected-component packing.
- **Sequence Diagram Layout (`src/sequence.rs`)**: Lifeline spacing, ordered event occurrences, message arrows, and `alt`/`opt`/`loop`/`par` combined fragment frames.
- **Border Port Pinning (`src/ports.rs`)**: Automatic and user-pinned (`Top`/`Right`/`Bottom`/`Left` + offset) port placement along block perimeters.
- **Orthogonal & Manual Wire Routing (`src/routing.rs`)**: Obstacle-aware orthogonal edge routing with support for explicit user-dragged waypoints.
- **`@DiagramLayout` `v2` Absolute Anchoring (`src/overrides.rs`)**:
  - Encodes/decodes single-line ambient metadata inside `view { ... }` blocks:
    ```sysml
    @DiagramLayout { data = "v2;dir=TB;n:Pkg::Part@120,80[220x110];p:Pkg::Part.inPort@L:0.5;e:e1=200,130|320,130"; }
    ```
  - Pinned nodes render at their exact saved coordinates independent of `dagre`; newly added/unpinned nodes fall back to `dagre` and are automatically placed below pinned bounds to prevent overlap.

## Targets & Testing
- Portable pure Rust (`native` + `wasm32-unknown-unknown`).
- Run unit tests:
  ```bash
  cargo test -p syssur-layout
  ```
