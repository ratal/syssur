# `syssur-server`

Collaborative WebSocket CRDT hub with per-peer RBAC / `BlackBox` / `Deny` enforcement, dual SQLite & PostgreSQL (`LISTEN/NOTIFY` + `pg_advisory_lock`) persistence, persistent audit trail, verification/simulation offload, OSLC Core 3.0 / RM 2.1 / AM 2.1 provider, and ALM CORS proxy built on `axum` and `tokio`.

## Responsibilities & Modules
- **Library Composition Root (`src/lib.rs`, `src/main.rs`)**: Route, service, state and
  background-task composition lives in the library; the binary only translates
  `syssur_server::run()` failures into an exit code. Server tests therefore exercise the same
  router without launching a separate process.
- **Runtime Services & Lifecycle (`src/services.rs`, `src/state.rs`)**:
  - `AppState` exposes cohesive room, policy/cache, TRS, ALM, and background-task services rather than route-owned mutable maps.
  - Policy and Forge caches are bounded and time-limited; TRS histories and ALM run histories are bounded. Empty WebSocket rooms and idle ALM synchronization locks are removed.
  - Scheduler, cluster relay, and WebSocket sender tasks are registered centrally, supervised for panics, and cancelled during graceful server shutdown.
- **Per-Peer Filtered WebSocket CRDT Hub & Core APIs (`src/main.rs`)**:
  - Per-session filtered `loro` CRDT fan-out: `WhiteBox` files sync bidirectionally via CRDT deltas, `BlackBox` files are delivered as read-only sanitized public interface snapshots (`SyncMessage::ReadOnlySnapshot`), and `Deny` files are omitted from versions, deltas, and presence.
  - Role enforcement on WebSockets (`Viewer` read-only, `Verifier` verification-only diff guard, `Editor`/`Admin` full writes & Git commits) with structured `SyncMessage::Error` rejections.
  - Multi-replica PostgreSQL `LISTEN/NOTIFY` relay (`SYSSUR_PG_SYNC=true`) synchronizing room files and live policy updates across stateless server pods.
  - Health & build metadata (`GET /health` with `db_backend` & `rbac_enforced`), session inspection (`GET /api/v1/auth/me`, `GET /api/v1/projects/{id}/sessions`), Z3/eval/sim/deps offload (`/api/v1/verify`, `/api/v1/eval`, `/api/v1/sim/*`, `/api/v1/deps/resolve`).
- **Multi-Layer Server RBAC, Admin REST API & Audit Trail (`src/rbac.rs`)**:
  - Resolves effective role & package visibility in priority order: DB project policy (Admin API + persisted Forge sync) > static `SYSSUR_POLICY_FILE` > OIDC/JWT `roles`/`groups` claims > fail-closed default (`SYSSUR_DEFAULT_ROLE=viewer` when `SYSSUR_AUTH_MODE=required`).
  - `GET /api/v1/projects/{project_id}/policy` (caller effective policy + full editable document for `Admin`), `PUT /api/v1/projects/{project_id}/policy` (`Admin` only, live-broadcasts policy refreshes to connected peers), and `GET /api/v1/projects/{project_id}/audit` (`Admin` only).
- **Policy-Filtered OSLC Provider & TRS (`src/oslc.rs`)**: Filters `Deny` packages and redacts `BlackBox` internals across `/oslc/projects/{id}/query`, `/resources/{uuid}`, `/dialogs/select`, and `/trs/*`; requires write permission for `POST /dialogs/create`.
- **ALM CORS Proxy & Automation (`src/alm_proxy.rs`, `src/alm_automation.rs`)**: RBAC-gated Codebeamer/OSLC proxy (`/api/v1/alm/*`), webhooks authenticated by a mandatory HMAC-SHA256 signature, and distributed-lock-protected (`pg_advisory_lock`) scheduled sync.

## Quick Start
```bash
# Development mode (SQLite in-memory, auth disabled)
cargo run -p syssur-server

# Enterprise PostgreSQL + OIDC/JWT + Fail-Closed RBAC
SYSSUR_DB=postgres://syssur:syssur@localhost:5432/syssur \
SYSSUR_DB_MAX_CONNS=16 \
SYSSUR_PG_SYNC=true \
SYSSUR_AUTH_MODE=required \
SYSSUR_DEFAULT_ROLE=viewer \
SYSSUR_OIDC_ISSUER=https://idp.example.com/realms/syssur \
SYSSUR_OIDC_AUDIENCE=syssur-server \
cargo run -p syssur-server
```

## Security configuration
Authentication is **off** unless an identity provider is configured, and every caller is then `Admin`. That is only appropriate on the default loopback address.

| Variable | Default | Effect |
| --- | --- | --- |
| `SYSSUR_ADDR` | `127.0.0.1:8090` | Listen address. |
| `SYSSUR_AUTH_MODE` | `required` if an issuer, JWKS or JWT secret is set, otherwise `disabled` | `disabled`, `optional` or `required`. |
| `SYSSUR_ALLOWED_ORIGINS` | empty | Comma-separated browser origins (such as `https://ratal.github.io`) allowed in addition to loopback and VS Code webviews. Other origins get `403`, including on WebSocket upgrades. On loopback without mandatory authentication, the `Host` header is checked too. |
| `SYSSUR_ENABLE_NATIVE_EXECUTION` | `false` | Allows `Editor`s to run native FMU binaries and external solver scripts. Both execute caller-supplied code as the server's user. |
| `SYSSUR_ALM_WEBHOOK_SECRET` | unset | HMAC secret for ALM webhooks. Webhooks are rejected without one. |
| `SYSSUR_HTTP_BODY_LIMIT_BYTES` | `67108864` | Explicit maximum request body size. Oversized JSON receives `413`. |
| `SYSSUR_COMPUTE_CONCURRENCY` | `4` | Maximum simultaneous parser/verification/FMU/solver operations. Excess work receives `503` without queueing. |
| `SYSSUR_NETWORK_CONCURRENCY` | `8` | Maximum simultaneous ALM/Forge/Git network operations. |
| `SYSSUR_COMPUTE_TIMEOUT_SECS` | `120` | Deadline for non-side-effecting compute work. A timed-out blocking OS task retains its permit until it exits; FMU/solver runs wait for a terminal result. |
| `SYSSUR_NETWORK_TIMEOUT_SECS` | `60` | Deadline for read-only ALM/Forge work. ALM synchronization is durable and holds its project lock until remote work finishes. |

- Running an FMU, evaluating a solver and resolving Git dependencies require the `Editor` role. Pass `project_id` in the request to use the caller's role on that project instead of their server-wide role.
- Tokens in `?access_token=` are accepted only for WebSocket upgrades and embedded OSLC dialogs. Send `Authorization: Bearer` everywhere else.

## Testing
```bash
cargo test -p syssur-server
cargo clippy -p syssur-server --all-targets -- -D warnings
```
