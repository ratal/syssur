# Code Signing Policy

Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

## Project Roles & Maintainers

The Syssur project enforces role accountability in accordance with SignPath Foundation policy, with Multi-Factor Authentication (MFA) required on GitHub and SignPath accounts:

- **Authors:** `@ratal` (authorized repository committers contributing to `main`)
- **Reviewers:** `@ratal` (reviewing pull requests and build/workflow changes)
- **Approvers:** `@ratal` (authorized to approve release tags and signing requests)

## Privacy Policy

Syssur desktop and CLI applications (`syssur-app`, `syssur`, `syssur-mcp`, `syssur-server`) do not collect telemetry, analytics, crash reports, or hidden usage data, and make no background network calls on startup. Network connections occur only when explicitly configured and initiated by the user (for example: connecting to an AI model provider, a self-hosted `syssur-server`, a Codebeamer/OSLC ALM instance, or fetching pinned Git dependencies).

## Build & Signing Scope

- All signed Windows deliverables (`syssur-windows-x86_64.zip`, containing `syssur-app.exe`, `syssur.exe`, `syssur-mcp.exe`, and `syssur-server.exe`) are compiled reproducibly from public source on GitHub-hosted `windows-latest` runners via [`.github/workflows/release.yml`](.github/workflows/release.yml).
- Only first-party Syssur executables built from this repository are submitted for signing.

## Maintainer CI Configuration (SignPath Foundation)

Once your project application is approved by SignPath Foundation:

1. Create an **Artifact Configuration** in SignPath for `syssur-windows-x86_64.zip` (signing `syssur-app.exe`, `syssur.exe`, `syssur-mcp.exe`, and `syssur-server.exe`), linked to the GitHub connector for `ratal/syssur`.
2. Add the following in GitHub **Settings -> Secrets and variables -> Actions**:
   - **Secret:** `SIGNPATH_API_TOKEN` — API token for the SignPath CI user
   - **Variable:** `SIGNPATH_ORGANIZATION_ID` — your SignPath Organization UUID
   - **Variable (optional):** `SIGNPATH_PROJECT_SLUG` — defaults to `syssur`
   - **Variable (optional):** `SIGNPATH_SIGNING_POLICY_SLUG` — defaults to `release-signing`
