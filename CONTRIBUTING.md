# Contributing to Syssur

Thank you for helping improve Syssur. Contributions of code, tests, documentation, bug reports, examples, localization, and design feedback are welcome.

Please follow the [Code of Conduct](CODE_OF_CONDUCT.md) in all project spaces. If you are planning a large change, start with an issue or discussion first so the design can be reviewed before you invest significant effort.

## Ways to contribute

- Report a reproducible bug with the affected version, operating system, target (desktop, WASM, CLI, server, or VS Code), and relevant logs or model input.
- Propose a feature with its user-visible behavior and expected impact on the existing SysML v2 workflow.
- Improve an existing behavior and add focused regression coverage.
- Add or refine tests, SysML fixtures, examples, or documentation.
- Improve the VS Code extension or one of Syssur's supported UI locales.

Do not include credentials, tokens, private model data, or other sensitive information in issues, logs, fixtures, or pull requests.

## Development setup

### Prerequisites

Install:

- Git
- The stable Rust toolchain from [rustup](https://rustup.rs/)
- The `wasm32-unknown-unknown` target for WebAssembly builds
- Node.js 22 for the version scripts and VS Code extension checks
- [Trunk](https://trunkrs.dev/) when working on or previewing the WebAssembly app

Add the WebAssembly target with:

```bash
rustup target add wasm32-unknown-unknown
```

On Ubuntu or another Debian-based Linux distribution, the desktop build also needs the GUI development libraries used by CI:

```bash
sudo apt-get update
sudo apt-get install -y libxkbcommon-dev libwayland-dev libgl1-mesa-dev pkg-config
```

### Build and explore the project

Clone the repository, then run:

```bash
cargo test --workspace
cargo run -p syssur-app
```

The workspace is split into focused crates under [`crates/`](crates/); each crate has a README describing its responsibilities and target compatibility. Read [ARCHITECTURE.md](ARCHITECTURE.md) before changing a crate dependency or public boundary. Run a crate-specific test while iterating, then run the workspace checks before opening a pull request:

```bash
cargo test -p syssur-lang
```

To serve the browser application:

```bash
cd crates/syssur-app
trunk serve --open
```

The CLI can be run against either supplied example:

```bash
cargo run -p syssur-cli --bin syssur -- \
  --workspace examples/rover-system check
```

See the root [README](README.md) for the complete feature overview and CLI examples.

## Contribution workflow

1. Create an issue for bugs or significant changes, or verify that an existing issue covers the work.
2. Fork the repository and create a focused branch.
3. Keep changes scoped to one concern. Separate unrelated refactors and formatting changes.
4. Add or update tests for changed behavior and documentation for user-visible changes.
5. Run the checks relevant to your change, then the full workspace checks when practical.
6. Open a pull request against `main` and explain the problem, approach, and verification performed.

Commit messages should be concise and describe the change being made. Avoid generated build output, local databases, secrets, editor configuration, and other machine-specific files.

## Code and test expectations

### Rust

#### Error design

- Use `thiserror` for errors returned from reusable library, domain, and
  transport APIs. Preserve sources with `#[source]`/`#[from]`, and expose variants
  for failures callers need to classify or recover from.
- Use `anyhow` only inside binary/application composition roots when adding
  operational context and propagating failures to one terminal boundary. Do not
  expose `anyhow::Result` from public crate APIs.
- Convert errors to a presentation DTO at CLI, HTTP, MCP, and UI boundaries.
  Keep the displayed message stable and safe; include the full source chain only
  in developer diagnostics.
- Use `tracing` for operational logging. Record structured fields for the
  operation and resource, and never log credentials, tokens, authorization
  headers, or full unredacted callback/request payloads.
- Use [`syssur_model::diagnostics::error_chain`](crates/syssur-model/src/diagnostics.rs)
  when a boundary needs the complete source chain.

- Follow standard Rust formatting:

  ```bash
  cargo fmt --all
  ```

- Prefer clear, type-safe implementations and reuse the existing crate boundaries and shared helpers.
- Do not silence warnings, failures, or denied lint checks without a narrowly justified reason.
- Add unit tests near the changed logic and integration tests or fixtures where behavior crosses crate boundaries.
- Keep native and WebAssembly compatibility in mind when editing shared crates.

Before submitting Rust changes, run:

```bash
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps
RUSTFLAGS="-D warnings" cargo build --workspace
RUSTFLAGS="-D warnings" cargo build -p syssur-app --target wasm32-unknown-unknown
```

The PostgreSQL integration test requires a local PostgreSQL instance. To mirror CI's PostgreSQL 16 database, start the repository's service with a `syssur_test` database:

```bash
POSTGRES_DB=syssur_test docker compose up -d postgres
SYSSUR_TEST_POSTGRES_URL=postgres://syssur:syssur@127.0.0.1:5432/syssur_test \
  cargo test -p syssur-store \
  postgres_store_snapshots_policies_audit_notify_and_advisory_locks \
  -- --nocapture
```

Run the database-specific test only when your change affects `syssur-store` or PostgreSQL behavior.

### Dependencies

`deny.toml` defines the accepted licenses and sources, and CI fails on known vulnerabilities. After changing dependencies, run [`cargo deny`](https://embarkstudios.github.io/cargo-deny/):

```bash
cargo deny --locked --all-features check
```

Pin Git dependencies to a commit with `rev`, never to a branch.

### Architecture and performance

The repository enforces crate layers from [ARCHITECTURE.md](ARCHITECTURE.md):

```bash
python3 tools/check_architecture.py
```

Graph caches and indexes must be built after mutation and paired with one graph snapshot. Do not
add a derived index field to a serialized mutable graph without an invalidation contract.

Use the Criterion suite to characterize performance work:

```bash
cargo bench --locked -p syssur-lang --bench model_and_parse -- --test
cargo bench --locked -p syssur-lang --bench model_and_parse
```

The first command is a smoke test; the second records a comparable Criterion baseline below
`target/criterion`. Include measured before/after output in the pull request for a performance
change.

### SysML models and fixtures

- Keep examples valid SysML v2 and small enough to demonstrate the intended behavior clearly.
- Add a regression test for parser, semantic, lint, export, or migration changes rather than relying only on an example.
- When diagram rendering or exported output changes intentionally, update the relevant snapshots and inspect the visual difference.
- Verify the bundled example workspaces when a change can affect model checking:

  ```bash
  cargo run -p syssur-cli --bin syssur -- \
    --workspace examples/rover-system check
  cargo run -p syssur-cli --bin syssur -- \
    --workspace examples/doorbell-system check
  ```

### WebAssembly application

Build the browser target after changes to the app, shared UI logic, localization, or WASM-compatible dependencies:

```bash
RUSTFLAGS="-D warnings" cargo build -p syssur-app --target wasm32-unknown-unknown
```

For a release-style bundle used by packaging or the VS Code extension:

```bash
trunk build crates/syssur-app/index.html --release --public-url "./"
```

Do not commit `dist/` output. Generate the `vscode-syssur/media/` bundle only when developing or packaging the extension locally.

### VS Code extension and Node.js scripts

Run the extension checks from the repository root:

```bash
node scripts/bump-version.mjs --check
node --test scripts/bump-version.test.mjs
cd vscode-syssur && npm ci && npm run lint && npm run compile && npm test
```

When compiling the TypeScript extension, install its development dependencies and build it from its directory:

```bash
cd vscode-syssur
npm install
npm run compile
npm test
```

Use the lockstep version script for release-version changes rather than editing versions independently:

```bash
node scripts/bump-version.mjs --help
```

### Localization

The desktop application contains Fluent translation files under [`crates/syssur-app/locales/`](crates/syssur-app/locales/). When adding or changing a user-visible key:

- Update the English source locale.
- Keep keys aligned across supported locales.
- Preserve placeholders, selectors, and formatting syntax.
- Ask a fluent reviewer to verify translations when possible.

## Pull request checklist

Before requesting review, confirm that:

- [ ] The pull request describes the problem and the chosen approach.
- [ ] The change is focused and does not contain unrelated cleanup.
- [ ] New behavior has appropriate tests or fixture coverage.
- [ ] `cargo fmt --all -- --check` passes when Rust files changed.
- [ ] Relevant crate tests and the workspace test suite pass.
- [ ] Warning-free native and WASM builds pass for applicable changes.
- [ ] Version and VS Code extension checks pass for Node.js or extension changes.
- [ ] Documentation is updated for user-visible behavior or public interfaces.
- [ ] UI, diagram, snapshot, and localization changes were inspected as applicable.
- [ ] No generated output, secrets, credentials, private data, or local databases are included.

Include exact test commands and results in the pull request description. If a required check was not run, explain why. CI runs the authoritative checks in [`.github/workflows/ci.yml`](.github/workflows/ci.yml).

## Release, versioning, and signing

Normal contributions do not need to produce release artifacts or sign binaries. Release version changes must keep the workspace and VS Code extension synchronized with `scripts/bump-version.mjs`.

Read [CODE_SIGNING_POLICY.md](CODE_SIGNING_POLICY.md) before changing release signing, certificate handling, packaging, or signed-deliverable workflows.

## License

Syssur is dual-licensed under the [Apache License, Version 2.0](LICENSE-APACHE) or the [MIT license](LICENSE-MIT), at your option.

Unless you explicitly state otherwise, contributions intentionally submitted for inclusion in the work are provided under both licenses, without additional terms or conditions.
