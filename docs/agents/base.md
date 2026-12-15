# Base specification

What the build-out delivers, change by change. Order and status live in `openspec/changes/`: pick the earliest unstarted change; its `tasks.md` is the checklist, `design.md` the how, and the delta specs the behavior. This file only describes and gives the build order.

Until the API E2E change is applied, `just verify` runs only the steps that already exist; E2E enters it at the end of the API E2E change (API) and the web interface change (browser).

| Order | OpenSpec change | Delivers |
|---|---|---|
| 1 | `scaffold-monorepo` | Repository, toolchain, workspace, frontend, root files (done) |
| 2 | `set-up-node-environment` | WSL2 node: Incus, Docker, Wings runtime (done; Windows fallback) |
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
| 14 | `dockerize-node-runtime` | Docker node: Incus, nested Docker and Wings in a compose service |

## Out of scope

Billing; full VMs on Incus; changes to the Wings fork beyond pointing the "remote" at the shim; a working noVNC; production deployment.
