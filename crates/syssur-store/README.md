# `syssur-store`

Persistence, Git materialization, cross-repository pinned Git dependency resolution, and forge RBAC permission synchronization.

## Responsibilities & Modules
- **Async `ProjectStore` & SQLite Backend (`src/lib.rs`)**:
  - `ProjectStore` async trait backed by `SqliteStore` (`sqlx`, PostgreSQL-ready ANSI SQL schema) persisting CRDT snapshots, delta logs, and traceability indices.
  - Pure `.sysml` Git materializer writing canonical human-readable `.sysml` files (zero JSON sidecars) and creating attributed Git commits.
- **Cross-Repo Pinned Git Dependencies (`src/git_deps.rs`)**: Discovers `syssur-deps.json` manifests and ambient `@GitDependency` annotations, resolves transitive pinned commits/tags/SHAs with subdir support and cycle detection into bare Git caches, and generates reproducible `syssur-deps.lock.json` lockfiles.
- **Forge Permission Sync (`src/forge.rs`)**: Queries collaborator/member permissions from GitHub, GitLab, and Gitea APIs and maps them to Syssur RBAC roles (`Viewer`, `Verifier`, `Editor`, `Admin`) and package visibility rules (`white-box`, `black-box`, `deny`).

## Targets & Testing
- Native async Rust (`tokio` + `sqlx`).
- Run unit tests:
  ```bash
  cargo test -p syssur-store
  ```
