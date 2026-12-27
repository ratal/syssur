# `syssur-store`

Dual SQLite & PostgreSQL persistence, Git materialization, cross-repository pinned Git dependency resolution, and forge RBAC permission synchronization.

## Responsibilities & Modules
- **Dual `StoreBackend` & `ProjectStore` (`src/lib.rs`, `src/sqlite.rs`, `src/postgres.rs`)**:
  - `SqliteStore` (zero-config local/single-binary default) and `PostgresStore` (`sqlx` + TLS `rustls`, configurable pool via `SYSSUR_DB_MAX_CONNS`) selected automatically via `StoreBackend::connect(url, max_conns)` (`sqlite:...` vs `postgres://...` / `postgresql://...`).
  - Versioned schema migrations (`v1`: `project_files`, `trace_links`; `v2`: `project_policies`; `v3`: `audit_logs`; `v4`: generic `api_records`) with full parity between SQLite and PostgreSQL. Each migration's DDL and `schema_migrations` ledger update are committed atomically; concurrent startup is serialized.
  - **Multi-replica coordination (zero Redis/Kafka)**: PostgreSQL `LISTEN/NOTIFY` (`syssur_events` channel) for real-time file/policy cache sync across `syssur-server` replicas, plus distributed `pg_advisory_lock` (`ProjectLockGuard`) serializing Git snapshot commits and scheduled ALM runs. Explicit lock release returns typed failures, while background fallback and closed cluster-delivery paths emit diagnostics.
  - Pure `.sysml` Git materializer (`src/git.rs`: `materialize_store_to_dir`, `commit_store_git_snapshot_as`) writing canonical human-readable `.sysml` files (zero JSON sidecars) and attributed Git commits.
- **Cross-Repo Pinned Git Dependencies (`src/git_deps.rs`)**: Discovers `syssur-deps.json` manifests and ambient `@GitDependency` annotations, resolves transitive pinned commits/tags/SHAs with subdir support and cycle detection into bare Git caches, and generates reproducible `syssur-deps.lock.json` lockfiles.
- **Forge Permission Sync (`src/forge.rs`)**: Queries collaborator/member permissions from GitHub, GitLab, and Gitea APIs and maps them to Syssur RBAC roles (`Viewer`, `Verifier`, `Editor`, `Admin`) and package visibility rules (`white-box`, `black-box`, `deny`).

## Targets & Testing
- Native async Rust (`tokio` + `sqlx`).
- Run unit & schema parity tests (SQLite):
  ```bash
  cargo test -p syssur-store
  ```
- Run live PostgreSQL integration tests (migrations, policies, audit log, `LISTEN/NOTIFY`, `pg_advisory_lock`):
  ```bash
  docker compose up -d postgres
  SYSSUR_TEST_POSTGRES_URL=postgres://syssur:syssur@127.0.0.1:5432/syssur cargo test -p syssur-store -- --nocapture
  ```
