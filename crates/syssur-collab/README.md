# `syssur-collab`

Per-file CRDT text synchronization and real-time multi-user presence layer powered by `loro`.

## Responsibilities
- **CRDT Text Documents (`src/lib.rs`)**: Wraps each canonical `.sysml` workspace file in a `loro::LoroDoc`, exporting/importing incremental updates and snapshots for conflict-free concurrent editing across Desktop and WebAssembly clients.
- **Wire Protocol & Presence**: Defines serializable WebSocket collaboration messages (`Join`, `Sync`, `Delta`, `Presence`, `CommitSnapshot`, `Error`) and live `UserPresence` payloads (authenticated user identity, display color, active file/tab, selected element IDs, and world-space diagram cursor coordinates).

## Targets & Testing
- Portable pure Rust (`native` + `wasm32-unknown-unknown`).
- Run unit tests:
  ```bash
  cargo test -p syssur-collab
  ```
