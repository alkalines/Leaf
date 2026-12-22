# Tasks

## 1. Shared action contract

- [x] 1.1 Create `backend/crates/agent-api` with the action envelope (`action`, `data`, success flag, `data` or `error` with code and message) and the error codes, and add red tests for envelope round-trip, unknown action, and code-to-domain mapping; verify `cargo test -p agent-api` passes.
- [x] 1.2 Port every payload the current protocol carries into typed request and response structs in `agent-api` (instance spec and state, media, storage pool and volume, lifecycle requests, files, backups, transfers, firewall, node info and configuration, storage locations, placement, data-port tickets), with tests for each shape the panel adapter decodes; verify `cargo test -p agent-api` passes and the crate has no tonic dependency.
- [x] 1.3 Add the operation and status snapshot types to `agent-api` (operation id, steps, progress, outcome; node readings, instance kind, provider id, state, uptime, network counters, pool and location capacity and usage, firewall state with mappings, service health) with red tests for the shapes and optional fields; verify `cargo test -p agent-api` passes.

## 2. Node action server

- [x] 2.1 Replace `agent-grpc` with `backend/crates/node/agent-http`: an axum listener serving `POST /v1/actions` and a readiness probe over mTLS, with red tests for envelope parsing, unknown action, missing or foreign client certificate rejection, and readiness; verify `cargo test -p agent-http` passes.
- [x] 2.2 Add the action dispatch table mapping every action name to the registry, provider, or firewall call it serves, namespace by namespace (`node.*`, `instance.*`, `wings.*`, `incus.*`, `storage.*`, `firewall.*`, `media.*`), with red tests per namespace and an error mapping test for not found, validation, conflict, unsupported, and unavailable; verify `cargo test -p agent-http` passes.
- [x] 2.3 Add the operation registry: long-running actions answer an operation id at once and `node.operation` reads steps, progress, and outcome, driving the existing streaming ports internally; add red tests for progress, success with the provider id, failure with the provider reason, unknown id, and expiry; verify `cargo test -p agent-http` passes.
- [x] 2.4 Wire `backend/bins/agent` to the action server, drop tonic health and reflection, and keep the mock provider deterministic; add red agent tests for the readiness probe, the mock create operation, and an unknown action; verify `cargo test -p leaf-agent` passes.

## 3. Panel adapter over the action endpoint

- [x] 3.1 Replace the tonic client in `backend/crates/infra/agent-client` with an action client that keeps `impl NodeGateway for AgentPool`; add red tests for action dispatch, answer decoding, error-code mapping to domain errors, and a call succeeding after the agent restarted; verify `cargo test -p agent-client` passes.
- [x] 3.2 Port the parity operations in `agent-client/src/parity.rs` to actions; verify `cargo test -p agent-client -p domain-nodes` passes.
- [x] 3.3 Make the adapter read the operation of every long-running action and keep forwarding progress to its callers, so provisioning, media download, rebuild, clone, resize, migration, transfer, and install keep their existing progress behavior; add red tests for progress forwarding and failure; verify `cargo test -p agent-client` and the `app-servers` provisioning tests pass.
- [x] 3.4 Remove `leaf-proto` from the workspace and delete `backend/crates/proto`; verify `cargo check --workspace` passes and no crate references `leaf_proto`.

## 4. Node status snapshot

- [x] 4.1 Add the status snapshot port to `agent-core` with the instance, pool, location, firewall, and service-health readings, and a deterministic mock; add red tests for the snapshot assembly and the mock; verify `cargo test -p agent-core` passes.
- [x] 4.2 Implement the snapshot in `provider-incus` and `provider-wings` (instances with state including starting and stopping, uptime, network counters; pools and locations with capacity and usage; service health) using Incus' recursive instance listing and a slower pool read; add red tests in both crates; verify `cargo test -p provider-incus -p provider-wings` passes (report blocked when Docker is unreachable).
- [x] 4.3 Serve `node.status` from the action server, including the firewall state with dynamic mappings from the node firewall provider and a service-health entry for an unreachable Wings or Incus; add red tests for a healthy node, an unreachable service, and an instance created outside the panel; verify `cargo test -p agent-http` passes.
- [x] 4.4 Make the worker heartbeat read `node.status` and record the node readings, the pool and location inventory, and every reported instance's state, uptime, and network counters, including instances the panel does not own; add red `app-nodes` tests for the snapshot heartbeat, a starting instance, an unmanaged instance, and a silent node going offline; verify `cargo test -p app-nodes` passes.
- [x] 4.5 Replace the on-demand instance state read in `app-servers` schedule runner with the state recorded from the snapshot; add a red test that a starting instance is not read on demand and follows the snapshot; verify `cargo test -p app-servers` passes.
- [ ] 4.6 Persist the reported pool and location inventory and instance states where the storage overview and the node detail read them, with a migration and red persistence tests; verify `cargo test -p persistence` passes.
- [ ] 4.7 Show the reported instances, storage locations, and firewall state on the admin node detail screen; add red frontend tests for the instance states, location capacity rows, and firewall state; run the focused frontend tests and verify `bun run lint` passes.

## 5. Node configuration, Wings, and Incus ownership

- [x] 5.1 Carry the desired node configuration in `domain-nodes`: the base directory, the data roots derived under it, the control endpoint, the browser-facing data endpoint (public base URL, optional console and files URLs, listen address, and TLS mode: certificate and key paths or external), the allowed storage parents, the storage locations, and the Incus network and profile settings, rejecting a base directory that is not absolute and a directory location outside every parent; add red `domain-nodes` tests for the derivation and both rejections; verify `cargo test -p domain-nodes` passes.
- [x] 5.2 Add the `node.configure` action: the agent creates the data roots, renders the Wings configuration from the desired configuration, and reports a refusal with its reason; add red tests for the rendered file, an unchanged configuration leaving the file untouched, and a changed configuration rewriting it; verify `cargo test -p agent-http` passes.
- [x] 5.3 Make the agent supervise Wings: start Wings with the rendered configuration, restart it when the file changes, and stop it when the agent exits; add red agent tests over a fake child process; verify `cargo test -p leaf-agent` passes.
- [x] 5.4 Make the agent reconcile Incus storage pools, networks, and profiles against the desired configuration: create what is missing, leave what matches, and report a refusal with the Incus reason; add red `provider-incus` tests; verify `cargo test -p provider-incus` passes.
- [x] 5.5 Push the desired configuration on node create and update through the control endpoint and report a push failure while keeping the saved change; add red `app-nodes` and `http-nodes` tests; verify `cargo test -p app-nodes -p http-nodes` passes.
- [ ] 5.6 Make the node container start only the agent: update `docker/node-entrypoint.sh`, remove the baked Wings configuration template from the image and compose, and update `docs/agents/environment.md` and `docs/agents/node.md`; verify `docker compose config` where Docker is reachable and `just --dry-run node-up`.

## 6. Storage locations, placement, and container mounts

- [x] 6.1 Add the allowed-parent check, parent symlink, and location creation to `agent-core` and the agent: for each allowed parent make the host absolute path resolve to `/host/<parent>` inside the node container, canonicalize a directory location path, refuse one outside every parent with a validation error, accept a block location (ZFS dataset, LVM volume group, Ceph pool) without the parent rule, create the directory inside a parent, and report capacity and usage; add red tests for a valid location, a block location, an escaping path, a symlink escaping a parent, and a missing parent; verify `cargo test -p agent-core` passes.
- [ ] 6.2 Add the panel location model and routes: locations per node with name, kind (directory or block), path or device-level source, purpose, and pool driver, rejecting a directory path outside every allowed parent with 422, and pushing the change through the control endpoint; add red `domain-nodes`, `app-nodes`, `http-nodes`, and persistence tests and document the routes in `docs/agents/rest-api.md`; verify the affected crate tests pass.
- [x] 6.3 Make the instance root disk pool selectable in `provider-incus` instead of the hardcoded `leaf` (create, resize, rebuild, config update, and orphan-disk listing across all pools), carrying the chosen pool on the create action; add red tests that a chosen pool is used and that resize keeps it; verify `cargo test -p provider-incus` passes.
- [x] 6.4 Place a game server's data directory on its chosen location: the agent creates the real directory under the location and a symlink at the Wings path before Wings creates the server, and reports the placement; add red tests for the symlink target, an existing directory, and a location change refusal; verify `cargo test -p agent-http` passes.
- [x] 6.5 Record and choose placement in the panel: store the pool or location with the server, pick the location with the most free space that fits unless an administrator chose one, and skip a full location; add red `app-servers` tests; verify `cargo test -p app-servers` passes.
- [ ] 6.6 Mount the host root once at `/host` with shared propagation and drop capabilities in `docker-compose.yml`, publish the data port only in direct mode, and update `justfile` and `scripts/setup-host.sh` for the shared root check (`mount --make-rshared /`) and the data port; verify `docker compose config` where Docker is reachable.

## 7. Storage pools through the node

- [x] 7.1 Add pool list, create, update, and delete to `provider-incus` with driver, source (directory path or dataset/volume group/Ceph pool), and configuration read, reporting the Incus reason on refusal; add red tests for each operation, an existing pool, and each source kind; verify `cargo test -p provider-incus` passes.
- [x] 7.2 Serve the `incus.pool_*` actions from the action server; add red tests for list, create, update, delete, configuration read, and refusal; verify `cargo test -p agent-http` passes.
- [x] 7.3 Add panel pool management through the node: create, update, and delete refuse a pool holding volumes with 409 and report an unreachable node without creating anything; add red `app-storage` and `http-storage` tests and document the routes in `docs/agents/rest-api.md`; verify `cargo test -p app-storage -p http-storage` passes.

## 8. Firewall ownership and state reporting

- [x] 8.1 Report each instance's firewall state, public addresses, forwarded public ports, applied rules, and active dynamic mappings in the snapshot, dropping an expired mapping and reporting an unavailable firewall with its reason; add red `agent-http` and `nft-firewall` tests; verify `cargo test -p agent-http -p nft-firewall` passes.
- [x] 8.2 Make the panel show the firewall state the node reports instead of the rules it last sent, and record the refusal when the node rejects a rule set; add red `app-firewall` and `http-firewall` tests; verify `cargo test -p app-firewall -p http-firewall` passes.
- [x] 8.3 Add the instance's public ports (allocations, protocol and port) to the firewall target and entry in `agent-core` and `nft-firewall`: render DNAT from the public port to the private address and a forward allow, remove the forwarding when the allocation is removed, keep default-deny for unlisted ports, and report the forwarded ports in the state; add red tests for an allocation forwarded, an unlisted port denied, an allocation removed, and egress source NAT to the public address; verify `cargo test -p agent-core -p nft-firewall` passes.
- [ ] 8.4 Make the Wings fork skip Docker host port bindings when the node firewall owns ports (a flag in the server's allocation settings), keep the container on its private bridge without Docker's `host_ipv4` source NAT, and carry the flag in the shim record; add red Go tests in `node/wings` and red `provider-wings`/`wings-shim` tests for the flag and the absent host port binding; verify the Go tests pass and `cargo test -p provider-wings -p wings-shim` passes. This is a separate commit in the `node/wings` submodule.
- [x] 8.5 Send the server's allocations as public ports with the firewall apply from the panel, re-apply when an allocation is added or released, and report the forwarded ports and the node's firewall state; add red `app-firewall`, `app-servers`, and `http-servers` tests; verify `cargo test -p app-firewall -p app-servers -p http-servers` passes.
- [x] 8.6 Handle game containers created before the firewall-owned-ports flag: the agent detects Docker host port bindings on an existing game container, reports it as needing a recreate, and recreates it through Wings so the bindings are dropped and the container moves to its private bridge before the allocation forwarding applies; add red `provider-wings` and `agent-http` tests for detection, recreate, and the not-yet-recreated report; verify `cargo test -p provider-wings -p agent-http` passes.

## 9. Client data out of the node

- [x] 9.1 Reduce the node's instance records to the runtime spec (provider id, kind, resources, image, network addresses, game runtime spec) and remove every owner, user, and credential field from the shim records; add red `wings-shim` tests asserting the record carries none of them; verify `cargo test -p wings-shim` passes.
- [x] 9.2 Forward Wings' SFTP authentication from the shim to the panel's `/api/remote/sftp/auth` with the node credential, returning the panel's answer, and fail the login with an error when the panel is unreachable; add red `wings-shim` tests for forwarding, refusal, throttling, and unreachable panel, and a panel-side test that the route answers a node credential; verify `cargo test -p wings-shim -p http-remote` passes.
- [x] 9.3 Record SFTP refusals from the panel's own answer and drop user fields from the shim's activity events; add red tests; verify `cargo test -p wings-shim -p http-remote -p app-audit` passes.

## 10. Data port for console, VNC, and files

- [x] 10.1 Add ticket minting and verification to the agent: a ticket names one instance, one action, an expiry under a minute, and for a file transfer one path, signed with a node secret and carrying a single-use nonce; add red tests for a valid ticket, a wrong action, another instance, an expired ticket, a reused ticket, a tampered ticket, and a throttled series of failures; verify `cargo test -p agent-core` passes.
- [x] 10.2 Serve the data port on the agent: console websocket (text and VNC), file download and upload, ticket-only, and no actions; in direct mode TLS with the configured certificate and a public listen address, in external mode loopback plaintext behind the terminator or tunnel; add red tests for a console session, a VNC session, a file round-trip, a missing ticket, a plaintext refusal in direct mode, and a rejected action; verify `cargo test -p agent-http` passes.
- [x] 10.3 Add the ticket actions (`instance.console_ticket`, `instance.file_ticket`) to the action server and make the panel's console, VNC, and signed file routes authorize the caller, ask the node for the ticket, and answer the node's public data URL (per-purpose URL when set) instead of relaying bytes; add red `http-servers` tests that the browser is answered a node URL with a ticket and that no console or file payload crosses the panel; verify `cargo test -p http-servers -p agent-http` passes. `AgentPool::open_console` currently returns `Unsupported` — replace that path with the ticket flow.
- [ ] 10.4 Point the console page at the node's data URL with the ticket for both the text terminal and noVNC; add red frontend tests for the ticket handshake and a refused ticket error; run the focused frontend tests and verify `bun run lint` passes.
- [x] 10.5 Accept the panel's client certificate on the node data port for console and file relay connections, refusing any other certificate; add red `agent-http` tests for the panel certificate, a foreign certificate, and neither; verify `cargo test -p agent-http` passes.
- [x] 10.6 Add the panel relay fallback: the console WebSocket and signed file routes relay to the node's data port over the panel's certificate when the browser cannot reach the direct URL, and a node's relay policy chooses `fallback`, `always`, or `never`; add red `http-servers` and `app-nodes` tests for fallback after a direct failure, always, never, and a direct success that never relays; verify `cargo test -p http-servers -p app-nodes` passes.
- [ ] 10.7 Make the console page and file manager fall back to the panel's relay route when the direct data URL fails, and show the relayed state; add red frontend tests for direct success, fallback, and `never` showing an error; run the focused frontend tests and verify `bun run lint` passes.
- [ ] 10.8 Update `docs/agents/node.md` and `backend/crates/node/wings-shim/ENDPOINTS.md` for the action endpoint, the data port and tickets, the relay fallback and its policy, the forwarded SFTP call, and the storage parents; verify `openspec validate --all --strict` passes.

## 11. Contract boundary and documentation

- [ ] 11.1 Update the `CLAUDE.md` boundary that names gRPC as the panel/node transport to name the action endpoint over mTLS, and update `docs/agents/architecture.md` for the contract crate, the agent HTTP server, and the data port; verify `openspec validate --all --strict` passes.
- [ ] 11.2 Update the `agent-protocol` main spec purpose to describe the control contract instead of the gRPC service; verify `openspec validate --all --strict` passes.

## 12. Verification

- [ ] 12.1 Run `openspec validate rework-node-control-plane --strict` and fix every validation issue.
- [ ] 12.2 Run the affected crate tests, the focused frontend tests, and `just verify` where the environment allows; report any command blocked by unreachable Docker or missing host sockets.

## Workflow follow-up

- Archive `openspec/changes/rework-node-architecture` (its task 12.3) before archiving this change, because this change modifies requirements that change adds.
- Sync the delta specs and archive this change once every task above is complete.
