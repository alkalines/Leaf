# Tasks

## 1. HTTP core

- [x] 1.1 Implement `AppState`, `ApiError` → problem+json, pagination, and the OpenAPI base in `http-core`, and verify router tests for the error status mapping and a paged list pass
- [x] 1.2 Implement the `CurrentUser` and `AdminOnly` extractors, and verify a request without a session gets 401 and a non-admin on an admin route gets 403

## 2. Resource crates

- [x] 2.1 Implement `http-sessions` and `http-users` (self-service, password, 2FA, admin management), and verify their router tests pass over fakes
- [x] 2.2 Implement `http-nodes` (nodes, allocations, node stats WebSocket), and verify the router tests, including the 409 on node deletion with servers, pass
- [x] 2.3 Implement `http-servers` (CRUD, power actions and history, stats WebSocket, console WebSocket), and verify the router tests, including owner-only visibility and refused strangers, pass

## 3. Binaries

- [x] 3.1 Wire `bins/api` with sessions, CORS, tracing, compression, timeout, the `POST /sessions` rate limit, the OpenAPI endpoint, and `pki init`/`pki issue-node` subcommands, and verify the API starts and serves its document
- [x] 3.2 Wire `bins/worker` with the provisioning, deletion, and power-action jobs plus the 30s node heartbeat, and verify a job enqueued through the API is executed by the worker against the mock agent

## 4. Verification

- [x] 4.1 Run `just verify` and verify the API and worker steps that exist so far are green
