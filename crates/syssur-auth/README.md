# `syssur-auth`

OIDC discovery, JWKS key-set caching, cryptographic JWT verification, and multi-layer RBAC policy resolution for `syssur-server`.

## Responsibilities & Modules
- **Normalized Identity Claims (`src/claims.rs`)**: Extracts `UserIdentity` (`sub`, `preferred_username`, `name`, `email`, `roles` incl. Keycloak `realm_access.roles`, `groups`, `scopes`, `iss`, `aud`, `exp`) from validated JWT payloads.
- **JWKS & Key Verification (`src/jwk.rs`)**: Pure-Rust JWS verification powered by `ring` supporting `RS256`/`RS384`/`RS512`, `PS256`/`PS384`/`PS512`, `ES256`/`ES384`, `EdDSA`, and `HS256`/`HS384`/`HS512`.
- **OIDC Discovery & Token Validator (`src/validator.rs`, `src/lib.rs`)**: Fetches `.well-known/openid-configuration`, caches JWKS with automatic rotation refresh on unknown `kid`, and enforces issuer, audience, and expiration checks.
- **Multi-Layer RBAC Policy Resolution (`src/policy.rs`)**: Re-exports portable `syssur_model::policy::*` types (`Role`, `PackageVisibility`, `ProjectPolicyDocument`, `SubjectPolicyRule`, `LocalPolicy`, `AccessPolicy`) and implements `resolve_policy_for_identity(...)` combining DB rules (direct user > group/forge), static policy files, `OidcClaimMapping`, and fail-closed defaults.

## Targets & Testing
- Native async Rust (`tokio` + `ring`).
- Run unit tests:
  ```bash
  cargo test -p syssur-auth
  ```
