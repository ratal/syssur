# Syssur Architecture

This document describes the current workspace boundaries, the dependency direction, the
authoritative model at each layer, and the compatibility contract for externally visible
surfaces. It complements the feature-oriented [README](README.md) and the historical roadmap
in [SYSSUR_PLAN.md](SYSSUR_PLAN.md).

## Design constraints

1. The model and language layers contain no GUI, CLI, HTTP, MCP, or storage policy.
2. Domain services accept model values and typed commands; transports own DTOs, status codes,
   messages, authentication, and cancellation.
3. Immutable analysis/rendering work starts from a completed snapshot. Mutation and derived
   indexes are not stored together in serialized model types.
4. Native and WebAssembly builds share model behavior. A feature that requires the operating
   system is isolated behind a target/configuration boundary.
5. A refactor does not change external output silently. CLI/MCP/HTTP, persisted data, and model
   interchange have explicit compatibility handling.

## Crate layers

`tools/check_architecture.py` is the executable policy for this table.

```mermaid
flowchart BT
  model["Layer 0: syssur-model"]
  cmd["Layer 0: syssur-cmd"]
  collab["Layer 0: syssur-collab"]
  adapters["Layer 1: syssur-lang, layout, auth, store"]
  engines["Layer 2: analysis, export, sim, alm, migrate, autosar"]
  docs["Layer 3: syssur-docgen"]
  composition["Layer 4: syssur-app, cli, server"]

  model --> adapters
  cmd --> engines
  collab --> composition
  adapters --> engines
  engines --> docs
  docs --> composition
```

| Layer | Responsibility | Current members |
| --- | --- | --- |
| 0 | Stable identities, serialized domain values, pure collaboration and text-edit primitives | `syssur-model`, `syssur-cmd`, `syssur-collab` |
| 1 | Language/runtime, layout, authentication and persistence adapters | `syssur-lang`, `syssur-layout`, `syssur-auth`, `syssur-store` |
| 2 | Domain engines and interchange with another engineering system | `syssur-analysis`, `syssur-export`, `syssur-sim`, `syssur-alm`, `syssur-migrate`, `syssur-autosar` |
| 3 | Cross-domain document composition | `syssur-docgen` |
| 4 | End-user and deployment composition roots | `syssur-app`, `syssur-cli`, `syssur-server` |

A crate may depend only on a lower-numbered layer. The same policy applies to development
dependencies. Lowering a cross-cutting concern to layer 0 or 1 is preferable to making an
engine depend on a composition root.

## Model authority and snapshots

There are three related representations:

| Representation | Authority | Use |
| --- | --- | --- |
| `CanonicalModel` | Named, unnamed and synthetic metamodel facts, ownership, references and validation invariants | Interchange, generic metamodel operations and canonical conformance evidence |
| `SemanticGraph` | Uniform resolved elements and binary relationships for query | New relationship-by-owner/source/target/metaclass queries and Section 8.3 conformance |
| `DefinitionGraph` | Diagram/analysis-oriented compatibility projection | Existing rendering, views, command context and specialized analyses |

When a relationship can be expressed in `SemanticGraph`, consumers should query it there rather
than add another presentation-specific scan. `DefinitionGraph` remains useful, but it is not an
interchange schema and is not the source of truth for ownership.

The VS Code boundary applies the same rule in the opposite direction: `protocol.ts` validates
and normalizes every untrusted webview message at runtime before `syssurPanel.ts` switches on its
`type`. TypeScript-only casts are not a protocol boundary.

### Derived indexes

`DefinitionGraph` and `SemanticGraph` are mutable, public, serializable projections. Embedding a
cache in either value would make the cache stale after public field mutation. Instead:

1. finish constructing or transforming the graph;
2. build `DefinitionGraphIndex`, `SemanticGraphIndex`, or `IndexedDefinitionGraph`;
3. reuse that index for the complete render, analysis, or command-planning operation;
4. discard it when the graph generation changes.

Indexes are intentionally not serialized. They are safe to rebuild in any target and are tested
against the linear compatibility queries.

## Command and service flow

`syssur-cmd::TextEdit` is the common mutation unit. Commands are planned against source text and
then committed by each host after policy and persistence validation. The shared invariant is:

```text
validate -> plan typed edits -> apply against the original spans -> persist/broadcast -> update UI
```

CLI, MCP and application command paths share planning code where they already perform the same
operation. Server-only operations (RBAC, WebSocket fan-out, PostgreSQL relay, native FMU
execution) remain service implementations. This split is important: transport DTOs must not
become domain model fields.

Further service consolidation should move application-level operations into a crate that depends
on model/engine layers, not into `syssur-model` and not into `syssur-server`.

## Public surfaces and stability

All workspace packages currently inherit `publish = false`; the Rust crate source API is therefore
not a crates.io compatibility promise. Nevertheless, downstream source consumers inside the
workspace must be given a migration path.

| Surface | Current status | Compatibility rule |
| --- | --- | --- |
| `syssur` CLI command names and machine-readable output | Supported, evolving in 0.x | Additive changes are preferred; removals and JSON shape breaks require a `CHANGELOG.md` migration note and, for CI/SARIF use, a deprecation period when practical |
| MCP tool names and JSON schemas | Versioned by capability negotiation | Keep old aliases during migration; reject malformed requests with stable JSON-RPC errors |
| HTTP routes and response DTOs | Versioned in the path (`/api/v1`, `/api/omg/v2`) | Add routes before removing them; require a migration note for status/body/authorization changes |
| VS Code host/app messages | Internal but persisted as an extension protocol | Add optional fields with `serde(default)` before requiring them; test both old/new hosts |
| JSON/XMI/KPAR/RDF/ARXML/ReqIF | Interoperability formats | Preserve standards compliance and file identity; never silently downgrade malformed input |
| SQLite/PostgreSQL schema | Internal persistence | Use ordered migrations; SQLite and PostgreSQL must implement the same documented operation contract |
| `.syssur-doc.json`, saved layouts, CRDT snapshots | Versioned local data | Add defaults/read-side migration before a writing-format break |
| Loro wire messages | Reconnect-compatible collaboration protocol | Old clients resync through `Hello` version vectors; field additions must remain backward compatible |

### Deprecation checklist

A compatibility shim must record:

- the old and replacement surface;
- an owner and target release for removal;
- a test proving both old and new behavior during the overlap;
- migration text in `CHANGELOG.md`;
- telemetry that distinguishes old usage where it is safe to collect.

## Error and diagnostic boundaries

- Reusable crates return typed `thiserror` errors for failures callers can classify.
- `anyhow` belongs at a binary composition root and must not escape a public library API.
- A boundary converts the full source chain into a stable client message plus a developer-only
  diagnostic. Do not log tokens, credentials, complete private models, or authorization headers.
- Invalid user/imported data is an error, not a partial success. An intentional fallback is
  represented explicitly as `Option` or as a documented preview mode.

## Snapshot and performance boundaries

The parser has two useful modes:

- `parse_workspace*` materializes canonical interchange data and is intended for interchange and
  operations that require all canonical rows.
- `parse_workspace_graph*` avoids canonical materialization for graph-only rendering/analysis.

Choose the cheapest required authority boundary. Do not force all graph consumers through
canonical construction.

The reference benchmark is:

```bash
# Verify every benchmark without a long run.
cargo bench --locked -p syssur-lang --bench model_and_parse -- --test

# Measure and save a Criterion baseline.
cargo bench --locked -p syssur-lang --bench model_and_parse
```

It covers:

- linear versus indexed legacy short-name resolution;
- semantic owner/metaclass queries;
- index construction cost;
- small, medium and larger graph-only workspace parsing.

Criterion output belongs under `target/criterion` and is not committed. Compare baselines before
and after a performance change; do not report an optimization only by inspection.

## Supported target matrix

| Check | Linux | Windows | macOS | WebAssembly | Node/VS Code | PostgreSQL |
| --- | --- | --- | --- | --- | --- | --- |
| Format/Clippy/rustdoc | required | compile/test in CI | core test + release build in the release workflow | app build | lint/compile/test | integration test |
| Workspace tests | required/sharded | informational core | informational core | `syssur-app` build | Node bridge/unit/package | store integration |
| Conformance evidence | pinned workflow | n/a | n/a | app/export paths included in workspace gates | n/a | n/a |
| Release artifact | `.deb`, `.tar.gz` | signed/unsigned `.zip` policy | `.app` `.zip` | WASM/Pages | `.vsix` | server binary configured by env |

`rust-toolchain.toml` is the toolchain contract; CI and local checks use `--locked`. External
tools and standard-library conformance fixtures are pinned revisions, not moving branches.

## Architectural work still open

The following are intentionally tracked rather than hidden by this document:

- split the largest composition and UI modules;
- finish typed errors for all reusable APIs;
- move every repeated workspace operation behind a shared application service;
- add indexes/caches for remaining rendering and policy scans where benchmarks justify them;
- add solver/store/collaboration admission and cancellation tests;
- add public `missing_docs` coverage incrementally rather than suppressing hundreds of warnings;
- add VS Code protocol version negotiation and more multi-root failure tests.
