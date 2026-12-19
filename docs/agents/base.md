# Base specification

What the build-out delivers, change by change. The build order below is the whole scope: every change is applied and archived, so the behavior lives in `openspec/specs/`, and a new piece of work starts as a change in `openspec/changes/`.

`just verify` runs the whole pipeline: formatting, lint, the in-memory suite, the database suite, the API E2E suite, and the browser suite.

| Order | OpenSpec change | Delivers |
|---|---|---|
| 1 | `scaffold-monorepo` | Repository, toolchain, workspace, frontend, root files |
| 2 | `set-up-node-environment` | WSL2 node: Incus, Docker, Wings runtime |
| 3 | `build-domain-model` | `kernel` + `domain-*` with the server state machine |
| 4 | `build-persistence` | Migrations, SeaORM entities, `Pg*Repository` |
| 5 | `define-agent-protocol` | `agent.proto`, codegen, health |
| 6 | `build-mock-agent` | `agent-core`, `agent-grpc`, `bins/agent` with mTLS |
| 7 | `build-panel-infrastructure` | `pki`, `crypto`, `agent-client`, `jobs` |
| 8 | `build-app-services` | `app-auth`, `app-nodes`, `app-servers` + `ProvisioningService` |
| 9 | `build-http-api` | `http-*`, `bins/api`, `bins/worker` |
| 10 | `add-api-e2e` | `e2e` crate + the API part of `just e2e` |
| 11 | `build-web-interface` | Generated client, screens, Playwright in `just e2e` |
| 12 | `build-real-providers` | `provider-incus`, `wings-shim` + `provider-wings` |
| 13 | `write-project-readme` | Full README |
| 14 | `dockerize-dev-toolchain` | The containerized Rust toolchain and the compose stack |
| 15 | `dockerize-node-runtime` | Docker node: Incus, nested Docker and Wings in a compose service |

The merged specs, by capability:

| Capability | What it covers |
|---|---|
| `users` | Accounts, the password hash, the admin flag, self-service and admin management |
| `sessions` | Registration, login, the second factor, and the session endpoints |
| `servers` | Server records, the state machine, ownership, the HTTP and screen surfaces |
| `nodes` | Node identity, liveness, heartbeat, and admin management |
| `provisioning` | The asynchronous create, delete, and power path |
| `console` | The console WebSocket and the in-browser terminal |
| `http-api` | Error format, pagination, authorization, rate limit, OpenAPI |
| `agent-protocol` | The gRPC contract between panel and agent, over mTLS |
| `audit-logs` | Immutable hash-chained audit ledger, organization/admin/account audit views, and Pelican activity compatibility |

## Out of scope

Billing; full VMs on Incus; changes to the Wings fork beyond pointing the "remote" at the shim; a working noVNC; production deployment.
