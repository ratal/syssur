# `syssur-auth`

OIDC discovery, JWKS key-set caching, cryptographic JWT verification, and multi-layer RBAC policy resolution for `syssur-server`.

## Responsibilities & Modules
- **Normalized Identity Claims (`src/claims.rs`)**: Extracts `UserIdentity` (`sub`, `preferred_username`, `name`, `email`, `roles` incl. Keycloak `realm_access.roles`, `groups`, `scopes`, `iss`, `aud`, `exp`) from validated JWT payloads.
- **JWKS & Key Verification (`src/jwk.rs`)**: Pure-Rust JWS verification powered by `ring` supporting `RS256`/`RS384`/`RS512`, `PS256`/`PS384`/`PS512`, `ES256`/`ES384`, `EdDSA`, and `HS256`/`HS384`/`HS512`.
- **OIDC Discovery & Token Validator (`src/validator.rs`, `src/lib.rs`)**: Fetches `.well-known/openid-configuration`, caches JWKS with automatic rotation refresh on unknown `kid`, coalesces concurrent refreshes, publishes discovery/keys atomically, and enforces issuer, audience, and expiration checks. `SYSSUR_AUTH_HTTP_TIMEOUT_SECS` bounds each OIDC/JWKS operation (default 10 seconds), successful responses are limited to 4 MiB, error diagnostics to 1 KiB, and `SYSSUR_AUTH_JWKS_TTL_SECS` controls normal cache reuse. Concurrent failures are shared for the one-second retry window instead of causing a thundering herd.
- **Origin Policy (`src/origin.rs`)**: Local/Webview origin and DNS-rebinding `Host` validation with typed configuration and rejection errors, shared by HTTP and MCP transports.
- **Multi-Layer RBAC Policy Resolution (`src/policy.rs`)**: Re-exports portable `syssur_model::policy::*` types (`Role`, `PackageVisibility`, `ProjectPolicyDocument`, `SubjectPolicyRule`, `LocalPolicy`, `AccessPolicy`) and implements `resolve_policy_for_identity(...)` combining DB rules (direct user > group/forge), static policy files, `OidcClaimMapping`, and fail-closed defaults.

## Targets & Testing
- Native async Rust (`tokio` + `ring`).
- Run unit tests:
  ```bash
  cargo test -p syssur-auth
  ```
