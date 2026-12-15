# `syssur-alm`

Bidirectional Application Lifecycle Management (ALM) synchronization engine connecting SysML v2 requirements and constraints (`@AlmItem`) with Codebeamer, OSLC, and OMG ReqIF.

## Capabilities & Modules
- **Canonical Sync Model (`src/model.rs`, `src/connector.rs`)**: Provider-agnostic `AlmItem`, `AlmLink`, `AlmFieldSchema`, and `AlmConnector` traits mapping SysML v2 requirements/constraints via ambient `@AlmItem` annotations.
- **Codebeamer REST API v3 (`src/codebeamer.rs`, `src/oauth.rs`)**: Tracker item CRUD, custom-field schema discovery (`/v3/trackers/{id}/fields`), Basic/Token auth, and OAuth2 PKCE / SSO / Client Credentials flows with token refresh.
- **OSLC-RM 2.1 / Core 3.0 Consumer (`src/oslc.rs`)**: Service provider catalog discovery, RDF/Turtle & RDF/XML requirement queries, and Delegated UI Selection/Creation dialog descriptors.
- **OMG ReqIF 1.2 & `.reqifz` (`src/reqif.rs`)**: Pure-Rust lossless import/export of ReqIF XML and compressed `.reqifz` archives (including WASM browser file upload/download) preserving requirements, constraints, attributes, and traceability links.
- **3-Way Diff & Conflict Resolution (`src/sync.rs`)**: Base/Local/Remote 3-way diffing, conflict resolution policies, and atomic `syssur-cmd` edit planning keeping `.sysml` files valid.
- **Configuration (`src/config.rs`)**: Workspace `.syssur/alm.json` profiles with opt-in local credential storage (`0600` permissions on native).

## Targets & Testing
- Portable pure Rust (`native` + `wasm32-unknown-unknown` via `syssur-server` proxy or VS Code extension-host bridge).
- Run unit tests:
  ```bash
  cargo test -p syssur-alm
  ```
