# Tasks

## 1. Security contracts and primitives

- [x] 1.1 Add a post-quantum envelope module with red tests for the two-pass ML-KEM-768 handshake, HKDF-SHA-256 key schedule, AES-256-GCM records, AAD field binding, sequence enforcement, replay rejection, rekey limits, and key zeroization; implement and verify `cargo test -p <envelope-crate>` passes.
- [x] 1.2 Add red tests for the TLS profile (TLS 1.3 only, required X25519MLKEM768 group, mutual certificates, classical-only refusal, 0-RTT and resumption disabled, TLS exporter binding); implement the rustls/tonic connector and server configuration and verify the focused tests pass.
- [x] 1.3 Add red `pki` and `app-nodes` tests for node-generated keys, CA-signed PQ public key objects, short-lived certificate rotation, revocation, and active-channel eviction; implement and verify the affected crate tests pass.
- [x] 1.4 Add red `agent-core` and `agent-grpc` tests for operation ids, deadlines, durable deduplication, recorded outcomes, changed-payload conflicts, and expired requests; implement and verify the focused tests pass.
- [x] 1.5 Add red `domain-nodes`, `pki`, and `agent-core` tests for panel-signed asymmetric grants (audience, node, instance, action, path or object, size, expiry, unique id, single-use) and public-only node verification; implement and verify the affected crate tests pass.

## 2. One node runtime port and capability snapshot

- [x] 2.1 Add red `agent-core` tests for the `NodeRuntime` facade with typed operation groups, `InstanceRef { kind, id }`, local ownership checks, and no generic execute-by-string operation; implement and verify `cargo test -p agent-core` passes.
- [x] 2.2 Add red `agent-core` tests for the capability snapshot keyed by scope and operation with `Ready`, `Unavailable(reason)`, and `Unsupported` plus live readiness overlay; implement and verify `cargo test -p agent-core` passes.
- [x] 2.3 Add red `domain-nodes` and `agent-client` tests for focused `NodeGateway` interfaces, `AgentPool` implementations, and kind-and-id propagation; split `NodeGatewayParity` and verify the affected crate tests pass.
- [x] 2.4 Add red `agent-grpc` tests for the capability snapshot call, typed operation groups, kind ownership checks, and error mapping; implement and verify `cargo test -p agent-grpc` passes.
- [x] 2.5 Update `provider-incus`, `provider-wings`, and `MockProvider` registration to declare supported operations explicitly; add red tests for Wings lifecycle gaps and unsupported operations; implement and verify the provider tests pass.

## 3. Protocol framing, tunnel, state, and config messages

- [x] 3.1 Add red `agent-grpc` and `agent-client` tests for versioned typed JSON control messages and bounded binary frames inside the envelope; implement codec and framing and verify the focused tests pass.
- [x] 3.2 Add red tests for unified tunnel streams (console, VNC, file, backup, transfer, install-log, SFTP, events) covering capabilities, flow control, frame and byte limits, idle and absolute timeouts, cancellation, and revocation; implement and verify the focused tests pass.
- [x] 3.3 Add red `agent-core` and `agent-grpc` tests for the observed-state stream (snapshot, ordered deltas, boot id, revision, acknowledgement, replay journal, pull snapshot, periodic resync); implement and verify the focused tests pass.
- [x] 3.4 Add red `agent-grpc` tests for node configuration apply (revision, digest, structured apply result, field errors, stale conflict, restart-required); implement and verify the focused tests pass.
- [x] 3.5 Add red tests that panel-facing daemon bearer routes and unauthenticated node VNC, Wings, shim, and SFTP listeners are absent; implement the removals and verify the focused tests pass.

## 4. Node config.yml, hot reload, and data roots

- [x] 4.1 Add red tests for the node configuration schema (`bootstrap`, `desired`, `applied`, schema version), bootstrap ownership, local validation, and unsupported-version rejection; implement the config store and verify the focused tests pass.
- [x] 4.2 Add red `domain-nodes`, `app-nodes`, and persistence tests for desired revisions with digests, CAS updates, offline coalescing, stale conflicts, and apply status; implement and verify the affected crate tests pass.
- [x] 4.3 Add red tests for per-subsystem atomic apply, rollback, degraded state, fail-closed firewall failure, and restart-required rejection; implement the apply engine and verify the focused tests pass.
- [x] 4.4 Refactor providers to read an immutable configuration snapshot per applied revision; add red tests for hot reload without restart and unchanged-digest no-op; implement and verify the provider tests pass.
- [x] 4.5 Add red `domain-storage`, `app-storage`, and node tests for named data roots, purposes, placement on the same node, health, capacity, writability, and migration between roots; implement and verify the affected crate tests pass.
- [x] 4.6 Add red tests for storage pools bound to data roots and pool creation/removal through the Incus executor; implement and verify the focused tests pass.
- [x] 4.7 Add red tests that node config and observed state contain no secrets and that secret fields are refused; implement validation and verify the focused tests pass.

## 5. Observed state and reconciliation

- [x] 5.1 Add red `agent-core` tests for the observed-state model, boot id, monotonic revision, instance observed lifecycle states, and capability snapshot content; implement and verify `cargo test -p agent-core` passes.
- [x] 5.2 Add red `agent-grpc` tests for snapshot and delta streaming, acknowledgement, bounded journal replay, boot-id resync, and pull snapshot; implement and verify `cargo test -p agent-grpc` passes.
- [x] 5.3 Add red `app-nodes` and persistence tests for stored observed state with observation time, capability snapshot, staleness age, and offline derivation; implement and verify the affected crate tests pass.
- [x] 5.4 Add red `app-servers` and `app-provisioning` tests for observed lifecycle correlation, drift re-issue with backoff, orphan listing, missing instances, and interrupted-by-restart recovery; implement and verify the affected crate tests pass.
- [x] 5.5 Add red HTTP tests for reading observed state, observation age, capability readiness, and configuration apply status; implement the API mapping and verify the affected `http-*` tests pass.

## 6. Unified tunnel, console, and VNC

- [x] 6.1 Add red panel tunnel-session tests for per-stream and per-action authorization, origin checks, rate limits, capability minting, and revocation on permission or credential changes; implement the session manager and verify the focused tests pass.
- [x] 6.2 Add red console and VNC tests for panel-only console connections, panel-authorized VNC sessions returning the node endpoint and a scoped capability (no node-side password), loopback-only QEMU VNC, capability-authenticated direct node VNC with RFB frames and resize, panel-consulted login and permission checks with revocation, and cancellation; implement and verify the focused tests pass.
- [x] 6.3 Add red tests for the node SFTP endpoint authenticated by a panel-issued capability with panel-consulted login and permissions (no panel byte relay), revocation on permission change, and the absence of an unauthenticated SFTP listener; implement and verify the focused tests pass.
- [x] 6.4 Add red tests for panel tunnel limits, backpressure, slow-consumer cancellation, timeouts, and audit records, plus direct VNC/SFTP session limits and audit; implement and verify the focused tests pass.

## 7. Files, backups, transfers, and shim

- [x] 7.1 Add red `domain-nodes`, `agent-core`, and `http-*` tests for asymmetric file grants, streamed reads, writes, uploads, and downloads, path validation at both ends, and upload limits; implement and verify the affected crate tests pass.
- [x] 7.2 Add red `app-backups` and node tests for object-scoped presigned URLs or short-lived scoped credentials, absence of long-lived S3 credentials on the node, streamed backup transfer, checksums, and cancellation; implement and verify the affected crate tests pass.
- [x] 7.3 Add red `app-servers` and `domain-nodes` tests for scoped transfer grants, panel-relayed or object-store transfer bytes, callbacks over the node channel, and replay refusal; implement and verify the affected crate tests pass.
- [x] 7.4 Add red `wings-shim` tests for loopback or Unix-socket binding, a unique rotatable node-local credential, reports over the node channel, and removal of panel-facing bearer routes; implement and verify `cargo test -p wings-shim` passes.

## 8. Activity, callbacks, and node events

- [x] 8.1 Add red `activity-log` and node tests for acknowledged, deduplicated activity delivery, outbox persistence, retry after lost acknowledgement, and restart recovery; implement and verify the affected crate tests pass.
- [x] 8.2 Move shim reports, install logs, container status, and transfer callbacks onto the node channel; add red tests for acknowledgement and deduplication; implement and verify the focused tests pass.
- [x] 8.3 Remove the legacy HTTP bearer activity and remote routes; add red tests that they answer not found; implement and verify the affected `http-*` tests pass.

## 9. Privilege split and node deployment

- [x] 9.1 Add red deployment-spec tests for the agent container (no host networking, no Docker or Incus socket, no added capabilities, only own certificate/key and public trust); update `docker-compose.yml`, `docker/images.Dockerfile`, and the node entrypoint and verify `docker compose config` and the focused tests pass.
- [x] 9.2 Add a firewall executor with red tests for typed desired-state validation, rejection of raw nft scripts, atomic apply and rollback, fail-closed behavior, host networking, and `CAP_NET_ADMIN` only; implement and verify its crate tests pass.
- [x] 9.3 Add an Incus executor with red tests for socket-only access, pool and instance operations, and state-directory confinement; implement and verify its crate tests pass.
- [x] 9.4 Add a game executor and Docker policy broker with red tests for allowed workload roots, images, mounts, devices, networks, and capabilities and refusal of privileged or host-namespace requests; implement and verify the focused tests pass.
- [x] 9.5 Add separate UPnP and host-facts services with red tests for their capabilities, network binding, and failure reporting; implement and verify the focused tests pass.
- [x] 9.6 Update `just node-up`, `justfile`, `scripts/setup-host.sh`, and the node service definitions for isolated node services, multiple data roots, and config/state mounts; verify the documented commands and `docker compose config`.
- [x] 9.7 Update `docs/agents/node.md`, `docs/agents/environment.md`, `docs/agents/architecture.md`, and `docs/agents/rest-api.md` for the unified port, PQ envelope, tunnel, config/state, and executors; verify the documented commands and links.

## 10. Integration and verification

- [x] 10.1 Run the affected crate tests (`pq-envelope`, `pki`, `agent-core`, `agent-grpc`, `agent-client`, `provider-incus`, `provider-wings`, `nft-firewall`, `upnp-igd`, `app-nodes`, `app-servers`, `app-firewall`, `app-media`, `app-backups`, `app-storage`, and the changed `http-*` crates) and fix failures.
- [x] 10.2 Run the focused frontend tests for VNC session responses and observed state display and `bun run lint`; fix failures.
- [x] 10.3 Run `openspec validate harden-node-runtime --strict` and `just verify`; report any command blocked by unreachable Docker, host sockets, or missing test infrastructure.
- [x] 10.4 Update the affected documentation and delta specs after implementation and confirm `openspec validate --all --strict` passes.

## Workflow follow-up

- Archive the change after every task is complete and `just verify` is green.
- Verify the archived change and the synced main specs.
