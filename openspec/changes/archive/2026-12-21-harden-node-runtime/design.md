# Design

## Context

See `proposal.md` — Why. Today the panel reaches each node through the `agent.v1.NodeAgent` tonic service over classical mTLS. The real node runs the agent and Wings in one host-network container with `NET_ADMIN`/`NET_RAW`, mounting the host Docker and Incus sockets, `/data`, and the Wings paths. Node configuration is environment-only plus an in-memory pushed document; liveness is polled; the node reports five coarse instance states against the panel's fifteen; VNC is a direct `ws://` connection from the panel to a QEMU websocket bound on all interfaces; and the node holds shared HMAC, Wings, S3, and node credentials.

## Goals / Non-Goals

**Goals:**

- One node runtime port (`NodeRuntime` / `NodeGateway`) with typed operation groups, typed instance references, and a capability snapshot keyed by scope and operation.
- Post-quantum protection at two layers: hybrid TLS 1.3 and a post-quantum body envelope inside it.
- Typed JSON control messages and bounded binary frames on one transport.
- Every user-facing data path, including VNC and console, through the panel and the node port with panel-side authorization.
- A node-local `config.yml` with panel-owned desired revisions, atomic hot reload, rollback, and multiple data roots.
- Authoritative observed state from the node, with snapshot/delta streaming, acknowledgement, staleness, and reconciliation.
- Unprivileged network-facing agent; host authority in narrow executors; no panel data or CA on the node.

**Non-Goals:**

- Hiding gRPC/HTTP2 method names or traffic metadata in this change.
- ML-DSA sender signatures or a TLS-terminating proxy threat model.
- Multiple concurrent game-server data roots; Wings keeps one active game volumes root per node in this change. Additional roots serve backups, archives, media, temp, and Incus pools.
- Rootless Docker or rootless Wings support; the change targets least privilege and validated broker access, not a rootless engine.
- Frontend redesign beyond rendering the now-accurate state and removing node endpoint fields from VNC responses.
- A new object store or a node-to-node direct transfer protocol.

## Decisions

### One node port, one runtime facade

`agent-core` gains a `NodeRuntime` facade that composes the existing provider adapters behind focused operation groups (instances, resources, firewall, system, transfers). `agent-grpc` stays the transport and mapping layer. `domain-nodes` mirrors the facade as focused `NodeGateway` interfaces; `AgentPool` implements them. Every instance call carries `InstanceRef { kind, id }` and the node checks local ownership. The capability snapshot is keyed by `(scope, operation)` with `scope` either `node` or an instance kind, and each entry is `Ready`, `Unavailable(reason)`, or `Unsupported`. Support is derived from registered handlers and overlaid with live readiness. There is no generic `execute(action, payload)` operation.

Rejected: one giant trait that merges control, provider, and host operations (largest compromise boundary); keeping capability strings aggregated across providers (loses kind and readiness).

### Post-quantum transport and body envelope

The channel uses TLS 1.3 with the hybrid `X25519MLKEM768` group and mutual certificates. The node rejects classical-only peers, disables 0-RTT and session resumption initially, and records the negotiated group and peer identity. Certificates stay classical X.509 for now; PQ authentication is a separate migration.

Inside TLS, every message body carries a versioned envelope:

- Per connection, a two-pass ML-KEM-768 handshake: the panel sends an ephemeral ML-KEM-768 key and a ciphertext to the node's static PQ key; the node returns a ciphertext to the panel's ephemeral key. The root secret is `HKDF-Extract(salt = SHA-256(ct1 || ct2 || TLS exporter), IKM = ss1 || ss2)`; labels derive per-direction AES-256-GCM keys and IVs.
- Per record, AES-256-GCM with a deterministic nonce `iv XOR u96(seq)` and AAD binding version, content type, direction, sequence, session id, exporter hash, payload length, and operation id for mutations.
- Strict in-order sequence; any tag or sequence failure closes the connection. Rekey before `2^31` records or 32 GiB per direction by expanding the existing key with HKDF; no new KEM round trip.
- Binary framing on streams; JSON only for the handshake and unary control bodies. No per-message KEM (about 2.3 KiB overhead per message). No base64 for console, VNC, files, or archives.
- The node's static PQ public key is published through the existing PKI as a CA-signed object bound to the node id; the private key never leaves the node. Rotation publishes a new key and evicts active channels. The panel holds no long-lived PQ key.
- The key schedule mirrors HPKE (RFC 9180) so the standardized hybrid KEM id can replace ML-KEM-768 when the PQ HPKE draft is final. No HPKE crate is added now.

Standardization and crate notes: ML-KEM is final in FIPS 203; the hybrid TLS group is deployed though its TLS draft is still an I-D; HPKE PQ KEM registration is still an I-D. `ml-kem` 0.3.8, `aes-gcm`, `hkdf`, `sha2`, and `zeroize` are in the dependency tree. `ml-kem` has not been independently audited; it sits behind hybrid TLS as defense in depth. Verify that tonic/rustls can enforce the group and expose the TLS exporter; if the high-level configuration cannot enforce it, terminate the same profile in explicit rustls/HTTP2 adapters.

Rejected: per-message HPKE (overhead and no forward secrecy for static keys); bespoke combiner (no standard and not needed because TLS already supplies X25519); classical-only TLS (fails the future-quantum requirement); QUIC (new transport without solving a gRPC limitation).

### JSON control messages and binary frames

Control messages use a versioned typed JSON schema (ProtoJSON or a typed JSON codec) carried inside the envelope. Bulk payloads use bounded binary frames (64 KiB plaintext chunks) with the same envelope. The single node port carries both. gRPC/HTTP2 metadata remains visible; hiding it is a future change, not a claim of this one.

Rejected: a generic JSON RPC surface; an application-layer encrypted JSON envelope outside TLS as the only protection; a second transport for binary data.

### Unified tunnel and panel authorization

The panel authenticates the user, checks origin, rate limits, and permissions for every user-facing stream and action, then mints a short-lived single-use capability naming the node, instance, actions, expiry, and unique id. Light control streams — console, file, backup, transfer, install-log, and events — travel through the per-session bidirectional stream on the node port: the node verifies the capability, checks local ownership and path, and attaches to the local provider.

Traffic-heavy VNC and SFTP are served directly by the node: the panel returns the node's authenticated endpoint plus the minted capability, and the browser or SFTP client connects to the node with it. The node verifies the capability with public material only and consults the panel over the authenticated node channel for login and permission checks; the panel notifies the node of permission or credential changes and the node closes matching active sessions. VNC and SFTP bytes never traverse the panel.

Stream types on the tunnel: `Console` (input/output/resize), `File` (list/read/write/upload/download chunks), `Backup` (streamed archive), `Transfer` (progress and bytes), `Events` (activity, install logs, callbacks), plus the capability issuance for direct `Vnc` and `Sftp` sessions. Limits: bounded channels, HTTP/2 flow control, max frame size, max in-flight bytes, idle and absolute session lifetimes, open rate limits, cancellation on browser close or panel revoke. Permission or credential changes close active streams.

VNC: QEMU VNC, RFB, and QMP bind loopback only. The node exposes an authenticated VNC endpoint (TLS) that verifies the panel-issued capability and bridges to the VM's loopback VNC socket; the VNC session response returns the node endpoint, the capability, and its expiry, never the node-side VNC password. SFTP: the node exposes an SFTP endpoint that verifies the panel-issued capability and consults the panel for login and permissions; the panel is not in the byte path. Wings API and shim bind loopback or Unix sockets.

Rejected: relaying VNC and SFTP bytes through the panel (panel becomes a data-plane bottleneck); an unauthenticated direct node VNC or SFTP listener; HTTP chunked proxy for bidirectional console; one multiplexed tunnel stream (per-session streams are simpler to isolate and cancel).

### Node configuration and hot reload

`/etc/leaf/config.yml` (override `LEAF_CONFIG`) is node-owned and versioned. Sections: `bootstrap` (node id, listen, PKI paths, state directory, panel URL, credential reference, provider endpoints), `desired` (panel-owned last accepted revision: storage data roots, pools, network and subnets, features), and `applied` (node-written revision and time). The panel stores desired revisions `(node_id, revision, digest, document, applied_revision, last_error)` and pushes the latest revision over the node port. The node validates locally, applies subsystems in order `data_roots -> pools -> network/subnets -> firewall -> features`, writes the file via temp file, fsync, rename, and directory fsync, and rolls back applied subsystems on failure. If rollback fails it keeps the previous file, marks the subsystem degraded, and fails closed for new exposure. Bootstrap fields are never overwritten by a push.

Consumers read an immutable `ConfigSnapshot` behind a shared handle; provider constructors take the handle, not captured paths. Unchanged digests are skipped. Instance operations take a read snapshot; a node-wide lock serializes applies while per-instance locks stay independent. Changes requiring restart (bootstrap, PKI, provider topology, pool driver, removing a root in use) are rejected at validation as `restart_required`. Offline changes coalesce to the latest revision; a node rejects a stale revision with a conflict naming its current revision.

Data roots are named, purpose-scoped directories (`volumes`, `backups`, `archives`, `temp`, `media`) with an optional reserve. The panel assigns placement to a root on the same node; the node reports root health, capacity, and writability. Incus pools reference a data root and are created or removed through the Incus executor. Wings keeps one active game volumes root per node in this change.

Secrets never appear in config or observed state; credentials are file references or just-in-time delivery, and keys are referenced by path.

Rejected: panel-written config file (no local validation or rollback); environment-only config (needs restart); a single `base_directory` (no multiple locations or placement).

### Observed state, snapshot and deltas

The node owns observed facts; the panel owns desired intent. The node maintains `(boot_id, state_revision)` and reports a full snapshot followed by ordered deltas on one stream. The panel acknowledges `acked_revision`; the node keeps a bounded delta journal and replays unacknowledged deltas after reconnect. A `boot_id` change or a gap causes a fresh snapshot; the panel can also pull a snapshot, and a periodic full snapshot bounds drift. Observed content: node health, software versions, capability snapshot, storage-root health, firewall enforcement status, applied config revision and apply status, and instance records (`provider_id`, `kind`, observed lifecycle `creating|installing|starting|running|stopping|stopped|failed|restoring|deleting|unknown`, operation id, progress, last error).

The panel persists observed state with `observed_at`, derives offline from staleness, and keeps the observed lifecycle separate from `ServerStatus`. Reconciliation: drift with no in-flight operation is recorded and the desired action re-issued with backoff; an orphan provider id is listed, never adopted; a missing provider id after the node reports ready marks the server missing or in error; a node restart fails interrupted operations with `interrupted_by_restart` and preserves suspended and failed states; the node reports `initializing` until providers are enumerated. The node never mutates panel records; the panel never trusts client-supplied ids.

Rejected: panel polling only (stale and high-latency); node event stream without snapshots (gaps after reconnect); reusing `ServerStatus` on the node (mixes business rules with observed facts).

### Privilege split and data minimization

| Process | User / capabilities | Access | Network |
|---|---|---|---|
| Agent | non-root, drop all | own cert/key, public trust, config, state, private IPC | bridge; only node port published |
| Game executor + shim | non-root, drop all | game volumes, private state, local Wings credential, restricted network IPC | private game network |
| Wings | separate process/container, dedicated UID where validated | Docker policy socket, restricted config and required Pelican paths | private game network |
| Docker policy broker | dedicated daemon-access user; root-equivalent trust | Docker socket only; allowlisted workload roots, networks, devices | Unix socket only |
| Incus executor | dedicated daemon-access user; root-equivalent trust | Incus socket only, not `/var/lib/incus` | local service or isolated sandbox |
| Firewall executor | dedicated service, `CAP_NET_ADMIN` only | nft, private firewall state, authenticated Unix IPC | host network namespace; no TCP listener |
| UPnP responder | separate non-root | mapping-only IPC | host-side instance interfaces only |
| Host facts | read-only user | selected host metrics and addresses | host namespace; IPC only |

Docker and Incus sockets are root-equivalent; a read-only mount is not API authorization. The brokers validate request bodies: workload identity, image policy, mounts, devices, networking, capabilities, and streaming operations. A generic HTTP verb proxy is insufficient. The firewall executor accepts typed desired-state operations, never raw nft scripts, and preserves last-known-good filtering while refusing new exposure on failure. If enforcement is unavailable, the node reports the capability unavailable with a reason and keeps other operations working.

Data minimization: the node gets only its own cert/key and public trust; no panel data directory, deployment CA, other nodes' keys, egg catalogs, account data, or unrelated allocations. Grants are panel-signed asymmetric tokens (Ed25519/JWS-like profile) verified with public material and bound to audience, node, instance, action, path or object, size, expiry, and unique id; single-use where replay is possible. The node holds no shared HMAC signing secret. S3 backup access uses object-scoped presigned URLs or short-lived scoped credentials. Workload secrets are delivered just in time and excluded from logs, diagnostics, config, and persisted state. Wings recovery manifests are minimal and secret-free; missing secrets rehydrate from the panel or wait for it.

Rejected: one container with agent and Wings and both sockets (largest boundary); bridged agent with raw sockets (removes network privileges but retains host-equivalent control); a generic endpoint-filtering proxy (Docker authorization plugins have streaming limitations).

### Operation safety

Every mutation carries an operation id and deadline. The node durably deduplicates operation ids, returns the recorded outcome for a retry with the same payload, rejects a changed payload for a seen id with a conflict, and refuses expired operations. Retries reuse the id. The node checks ownership against local assignment, not a client-supplied id.

## Risks / Trade-offs

- **Panel becomes the data-plane bottleneck** for console, files, transfers, and backups → per-stream flow control, byte and session limits, bounded queues, and bandwidth tests; size the panel accordingly. VNC and SFTP bypass the panel data path and are served directly by the node with a panel-issued capability.
- **Direct node VNC and SFTP endpoints widen the node's exposure** → TLS with the panel-issued capability verified with public material only, short-lived single-use capabilities, login and permission checks consulted with the panel, revocation closing active sessions, and no unauthenticated listener reachable.
- **Double encryption cost** → AES-GCM hardware acceleration and amortized per-connection KEM; measure console and file throughput before enabling large transfers.
- **`ml-kem` crate is unaudited** → it sits behind hybrid TLS as defense in depth; if the supply-chain requirement tightens, switch the KEM to `aws-lc-rs` behind the same envelope.
- **Wings single global data directory** → one active game volumes root per node in this change; additional roots serve backups, archives, media, temp, and Incus pools; multi-root game placement is a later decision.
- **Wings privilege and rootless compatibility unverified** → test real install, ownership, network, backup, and console paths; start with a dedicated UID or isolated minimal-capability root and do not claim rootless support.
- **Config apply races in-flight instance operations** → per-instance locks, read snapshots, and a node-wide apply lock; stale revisions rejected.
- **State stream write amplification** → coalesce deltas, bound the journal, snapshot periodically, and batch panel persistence.
- **Two sources of truth** → explicit desired/observed labels, observation age, and reconciliation rules; panel business rules never read observed state as authority.
- **Docker/Incus broker compromise is host-critical** → treat the brokers as privileged, validate request bodies, and use dedicated workload hosts where isolation must survive broker compromise.
- **gRPC/HTTP2 metadata remains visible** → documented limitation; body and control payloads are encrypted, not the RPC surface.
- **Coordinated cutover** → the new profile is the only accepted profile; nodes and panel deploy together. Envelope versioning allows future profiles without another cutover.

## Migration Plan

1. Contain credentials: remove the panel data and PKI mounts from the node, rotate exposed development credentials, generate node keys on the node, and publish the node PQ public key through the PKI.
2. Close bypasses: tunnel console, move activity and callbacks to the node channel, remove panel-facing bearer routes, bind QEMU VNC and Wings/shim to loopback or Unix sockets, and replace direct SFTP/VNC listeners with node endpoints that require a panel-issued capability.
3. Enforce the transport: verify tonic/rustls group enforcement and TLS exporter access; ship the hybrid TLS profile and v1 envelope as the only accepted profile; add the tamper, replay, sequence, and downgrade tests; fail closed on incompatible peers.
4. Introduce `config.yml` and hot reload: schema and store, panel desired revisions, atomic apply and rollback, provider config snapshots, multiple data roots, and pool bindings.
5. Introduce observed state: node snapshot/delta stream, acknowledgement and journal, panel persistence and staleness, reconciliation, drift/orphan/missing handling, and interrupted-operation recovery.
6. Unify the port and tunnel: `NodeRuntime` facade, capability snapshot, gateway split, tunnel streams for console, files, backups, transfers, install logs, and events, plus capability-authenticated direct node endpoints for VNC and SFTP with panel-consulted login and permissions.
7. Split privileges: firewall executor, Incus executor, game executor with Wings, Docker policy broker, UPnP and host-facts services, and the new node deployment, compose, image, and setup scripts.
8. Remove legacy paths, update docs, run the crate and frontend checks, validate, and archive.

Rollback: each stage keeps the previous protocol or config revision behind the envelope/schema version and the node's previous config file; the node never accepts a downgrade automatically. A failed firewall or config apply preserves the last-known-good state.

## Open Questions

None blocking. Deferred to future changes: ML-DSA-65 sender signatures if a TLS-terminating proxy becomes in scope; hiding HTTP/2 metadata; multiple concurrent game-server data roots; validating rootless Wings and Docker; replacing `ml-kem` with a FIPS-validated provider if required.
