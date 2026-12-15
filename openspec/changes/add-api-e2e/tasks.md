# Tasks

## 1. Suite

- [ ] 1.1 Create the `e2e` crate and implement the full API flow test (register, login, me, node online, server provisioning to running, stats stream receives data, console echoes, power stop/start, delete), and verify the flow passes against a locally started stack
- [ ] 1.2 Add the WebSocket cases to the suite, and verify stats receive data and console input is echoed

## 2. Recipe

- [ ] 2.1 Implement the API part of `just e2e` (clean Postgres, migrations, dev certificates, mock agent, api, worker; wait for health; teardown on success and failure), and verify it goes green from scratch and exits non-zero when a step fails
- [ ] 2.2 Add the API E2E to `just verify`, and verify a full run is green
