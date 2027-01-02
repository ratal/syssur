# Security Policy

## Supported versions

Security fixes land on `main` and ship in the rolling [`latest`](https://github.com/ratal/syssur/releases/tag/latest) release. Older builds are not patched.

## Reporting a vulnerability

Please do not open a public issue. [Report it privately on GitHub](https://github.com/ratal/syssur/security/advisories/new), or email [aymeric.rateau@gmail.com](mailto:aymeric.rateau@gmail.com). Include:

- the affected component and version (`syssur --version`, or `GET /health` for the server),
- steps to reproduce, or a proof of concept,
- the impact you expect.

We will agree on a disclosure date with you once the report is confirmed.

## Deployment model

Syssur is local-first. The defaults suit one user on one machine, not a shared network.

| Component | Default | Before exposing it to other users |
| --- | --- | --- |
| `syssur-server` | Listens on `127.0.0.1:8090`. Without an identity provider, authentication is off and every caller is `Admin`. | Set `SYSSUR_AUTH_MODE=required` with an OIDC issuer, and terminate TLS in front of it. |
| Browser access | Only loopback origins and VS Code webviews may call the HTTP and WebSocket APIs. | List your web origins in `SYSSUR_ALLOWED_ORIGINS`. |
| Native FMUs and external solvers | Disabled. Both run caller-supplied code as the server's user. | Set `SYSSUR_ENABLE_NATIVE_EXECUTION=true` only if you trust every `Editor`, ideally in a container. |
| ALM webhooks | Rejected until a secret is configured. | Set `SYSSUR_ALM_WEBHOOK_SECRET` or the profile's `webhook_secret_env`. |
| `syssur mcp --http` | Non-loopback addresses are refused without a token. | Set `SYSSUR_MCP_TOKEN` and terminate TLS in front of it. |
| Expensive server work | Compute/network pools and an explicit request-body cap protect the server process. | Tune `SYSSUR_*_CONCURRENCY`, `SYSSUR_*_TIMEOUT_SECS`, and `SYSSUR_HTTP_BODY_LIMIT_BYTES`; side-effecting FMU/solver/ALM work waits for a terminal result because it cannot be safely undone. |
| Remembered AI provider keys | Native desktop builds keep remembered keys in the OS credential service, not `llm.json`. Browser/WASM keeps the explicitly opted-in key in local storage. | Use desktop builds when the browser storage threat model is unacceptable. |

Opening a model can fetch the Git repositories it declares as dependencies. Open models from sources you trust, or pass `--offline-deps`.
