# `syssur-server`

Collaborative WebSocket CRDT hub, verification/simulation offload server, OSLC Core 3.0 / RM 2.1 / AM 2.1 provider, and ALM CORS proxy built on `axum` and `tokio`.

## Responsibilities & Modules
- **WebSocket CRDT Hub & Core APIs (`src/main.rs`)**:
  - Room-per-module `loro` CRDT synchronization & live `UserPresence` broadcast with OIDC/JWT identity propagation and anti-spoofing.
  - Git snapshot commit endpoint backed by `syssur-store`.
  - Health & build metadata (`GET /health`), session inspection (`GET /api/v1/auth/me`, `GET /api/v1/projects/{id}/sessions`).
  - Browser/WASM offload endpoints for Z3 SMT verification (`POST /api/v1/verify`), expression evaluation (`POST /api/v1/eval`), native FMU & external solver execution (`/api/v1/sim/*`), Git dependency resolution (`POST /api/v1/deps/resolve`), and forge RBAC sync (`POST /api/v1/forge/sync-permissions`).
- **OSLC Provider & TRS (`src/oslc.rs`)**: Exposes SysML v2 packages, requirements, and architecture resources over OSLC Core 3.0 / RM 2.1 / AM 2.1 (`application/rdf+xml`, `text/turtle`, `application/ld+json`), Tracked Resource Set (`/oslc/trs`), and Delegated UI Selection/Creation Dialogs.
- **ALM CORS Proxy (`src/alm_proxy.rs`)**: Proxies Codebeamer REST v3, OAuth2 token exchanges, custom field discovery, and OSLC consumer requests for Browser/WASM clients (`/api/v1/alm/*`).
- **ALM Webhooks & Scheduled Sync (`src/alm_automation.rs`)**: HMAC-SHA256 verified webhook intake and background scheduled ALM synchronization triggers.

## Quick Start
```bash
# Development mode (no auth required)
cargo run -p syssur-server

# With OIDC/JWT authentication enforced
SYSSUR_AUTH_MODE=required \
SYSSUR_OIDC_ISSUER=https://idp.example.com/realms/syssur \
SYSSUR_OIDC_AUDIENCE=syssur-server \
cargo run -p syssur-server
```

## Testing
```bash
cargo test -p syssur-server
```
