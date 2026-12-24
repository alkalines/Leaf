# Design

## Context

See `proposal.md` — Why. Current implementation relevant to this design:

- The panel has one deployment CA (`ca.pem`/`ca-key.pem`) and one panel client identity (`panel.pem`/`panel-key.pem`) loaded by `agent-client::PkiMaterial` in both the API and worker. Every node verifies the same panel certificate against the CA. The panel's private key is not returned by an API today, but it is a shared file on the panel and is not a per-node pinned identity.
- A node's `config.yml` carries `uuid`, `token_id`, `token`, `remote`, `ca_certificate`, `api.bind`, and `system.pki_dir`. The agent already generates its TLS key pair and CSR locally (`pki::generate_csr`); the private key never leaves the node. This part is aligned with the requested model.
- The control endpoint (`agent-http`) requires mTLS from the CA but has no per-request authentication, request id, timestamp, or replay protection.
- Node-facing panel routes authenticate the node with `Authorization: Bearer <token_id>.<token>` (enrollment, desired configuration, reset, activity, `/api/remote/*`, backup reports, SFTP forwarding). The panel's HTTP listener is plain HTTP at the application layer; TLS is expected from deployment.
- `signed_url_secret` is shared by `ApiConfig`, `WorkerConfig`, and `AgentConfig`, with the literal default `leaf-dev-signed-url-secret`. `TransferVerifier` on every node uses it. The data-port ticket key uses raw `node-key.pem` bytes with a fallback to the shared secret. This breaks per-node key isolation.
- The panel data-port relay authenticates with the shared panel client certificate; browser direct connections use single-use tickets. `wings-shim` forwards SFTP auth to the panel with the node bearer token, and activity reporting does the same.
- `rustls 0.23` with `aws-lc-rs` is already in the workspace and provides `X25519MLKEM768` for outer TLS. `chacha20poly1305`, `hmac`, `sha2`, and `rand` are already workspace dependencies. There is a panel-specific `infra/crypto` crate; it cannot be used by `node/*` crates because of the dependency direction.

So the current system is **not** organized as traditional per-node E2EE: nodes generate their own TLS private key locally, but the panel uses one shared certificate, nodes have no pinned panel identity key, and application traffic is not encrypted or authenticated independently of TLS.

## Goals / Non-Goals

**Goals:**

- Panel long-term hybrid identity keypair (signing and KEM). Private keys stay on the panel and are never exposed through an API, database read, OpenAPI document, log, node configuration, or administrator response.
- Node long-term hybrid identity keypair generated locally. Private keys never leave the node; the panel stores only public keys bound to the node.
- Mandatory E2EE on every panel-to-node and node-to-panel agent exchange, independent of outer mTLS/TLS. A compromised TLS terminator or stolen panel client certificate alone cannot read or forge an E2EE message.
- Per-node key isolation: no shared symmetric secret on nodes; per-node credential derivation or panel-identity signatures; compromise of one node cannot decrypt, impersonate, or forge credentials for another node.
- Hybrid post-quantum primitives, forward-secret sessions, replay and downgrade protection, revocation, and rotation.
- Cover the complete panel/agent surface list: control actions, enrollment, desired configuration, reset, activity, `/api/remote/*`, backup and transfer reports, SFTP forwarding, file-transfer credentials, and the panel data-port relay.

**Non-Goals:**

- Browser-to-node direct data-port E2EE. The browser is not the panel; the direct data port keeps its TLS and single-use ticket, while the panel relay path is covered by E2EE. Tickets and file URLs are still protected against cross-node forgery.
- Node-to-node direct transfer transport. Transfer credentials are panel-signed and node-scoped; a direct data channel between two nodes would be a separate protocol.
- Replacing outer mTLS/TLS or the node token as the enrollment bootstrap. The CA and node token remain, but they are no longer the sole application-layer trust anchor.
- HSM/TPM-backed key storage, remote attestation, or key transparency. Panel key files are protected by host permissions or an external secret store.
- Protecting against a compromised panel host. The panel is the central trust anchor and can issue commands and credentials to all nodes; E2EE protects recorded sessions from later panel key leakage through forward secrecy, not from a live compromised panel.
- Changing the browser-facing user authentication or panel HTTP session model.

## Decisions

### Identity keys and storage

Use two long-term hybrid keypairs per principal:

- **Signing:** Ed25519 + ML-DSA-65, used to authenticate enrollment bindings and session handshakes.
- **KEM:** X25519 + ML-KEM-768, used to establish session secrets and to seal bootstrap enrollment messages.

**Panel identity.** The panel generates the keypairs once when PKI is initialized (or on first startup if absent) and stores them in panel-controlled key storage under `PKI_DIR` with owner-only permissions, or behind an external secret-store integration. API and worker load the same identity from the shared secret store; the private keys are never written to the database, returned by an endpoint, included in OpenAPI, logged, or copied into `config.yml`. The public keys and a SHA-256 fingerprint are exposed in node configuration/deployment and administrator node views. If the key files are missing, the panel generates a new identity only with an explicit operator action; it does not silently replace a pinned identity.

**Node identity.** On first start without identity material, the agent generates its own signing and KEM keypairs locally, stores the private keys under `PKI_DIR` with `0600` permissions, and keeps them separate from the TLS certificate key. The agent sends only its public keys and CSR during enrollment. The panel stores the public keys in a new `node_identities` table (node id, signing public key, KEM public key, fingerprint, enrolled timestamp, revoked timestamp) and returns a panel-signed binding. The node stores that binding and verifies it against the panel public keys pinned in `config.yml`.

The existing TLS certificate and CA remain for outer mTLS; the existing node certificate is server-auth only and cannot act as a panel client certificate. The panel client certificate also remains for outer mTLS, but it is not sufficient for application-level relay or action authorization.

### Pinned panel identity and configuration

`config.yml` gains a `panel_identity` block containing the panel signing public key, KEM public key, and fingerprint. The administrator receives this file through the existing node configuration/deployment flow. The node refuses an enrollment response, handshake, or panel-signed credential whose signature does not verify with the pinned panel signing key. A node configured for one panel cannot be redirected to another panel by an HTTPS compromise.

### Handshake and envelope

Create a new shared crate, `backend/crates/pq-envelope`, with no panel-specific dependencies, used by `agent-client`, `agent-http`, `bins/agent`, and the panel HTTP layer. It owns the suite identifiers, identity key types, handshake transcript, envelope type, HKDF derivation, and replay state. `agent-api` continues to own the inner action contract.

**Suite v1:**

- Signatures: Ed25519 + ML-DSA-65 (both must verify).
- KEM: X25519 + ML-KEM-768 (both contribute to the shared secret).
- KDF: HKDF-SHA256 with distinct labels for each direction and purpose.
- AEAD: ChaCha20-Poly1305 (already in the workspace; AES-256-GCM may be added as a second suite only after suite negotiation tests exist).

**Session establishment.** Roles are initiator and responder (panel-initiated for control actions and panel relay; node-initiated for enrollment, configuration, activity, and remote routes). The handshake is two messages:

1. Initiator sends `Hello`: version, suite, session id, ephemeral X25519 public key, ephemeral ML-KEM-768 encapsulation key, an ML-KEM-768 ciphertext to the responder's long-term KEM public key, nonce, timestamp, and a hybrid signature over the canonical transcript.
2. Responder verifies the signature and timestamp, then sends `Reply`: ephemeral X25519 public key, an ML-KEM-768 ciphertext to the initiator's ephemeral KEM key, nonce, timestamp, and a hybrid signature over the transcript including the responder's ephemeral values.

Both sides compute `X25519(ephemeral, ephemeral)` plus the two ML-KEM shared secrets, then derive directional keys with HKDF-SHA256 over the transcript hash. Ephemeral private keys are zeroized after key derivation. Session keys are not derived from the node token; the token is only a bootstrap credential. The long-term KEM keys provide initial key establishment, while the ephemeral X25519 and ephemeral ML-KEM values provide forward secrecy. Signatures bind the long-term identities to the ephemeral transcript, preventing an active man-in-the-middle even if outer TLS is terminated.

**Envelope v1.** Every message body is a JSON envelope:

```json
{
  "v": 1,
  "suite": "hybrid-x25519-mlkem768-ed25519-mldsa65-chacha20poly1305",
  "session_id": "base64",
  "direction": "initiator_to_responder",
  "seq": 1,
  "request_id": "base64-16-bytes",
  "timestamp_ms": 1766400000000,
  "nonce": "base64-12-bytes",
  "ciphertext": "base64"
}
```

The AAD is the canonical serialization of every field except `ciphertext`, including version, suite, session id, direction, sequence, request id, timestamp, and nonce. The inner plaintext is the existing action JSON or route payload. Responses carry the same `request_id`, the opposite direction, and the next sequence number in that direction. The receiver rejects unknown version/suite, wrong direction or session, stale timestamps (default ±5 minutes), duplicate or out-of-window sequence numbers (sliding window of 128), reused request ids, and failed authentication. Sessions are bound to the node id and both identity fingerprints; a session for one node is never accepted for another. Sessions have a TTL (default 15 minutes), message/byte limits, and rekey; session caches are bounded.

The `/readyz` liveness probe remains a plain readiness endpoint with no action and no node data; it does not carry E2EE state.

### Applying E2EE to every panel/agent surface

| Surface | Direction | Integration |
|---|---|---|
| Control actions (`POST /v1/actions`) | Panel → node | `agent-client` seals the `ActionRequest`; `agent-http` middleware opens it, verifies node/session/sequence, dispatches, and seals the `ActionResponse`. |
| Enrollment | Node → panel | Bootstrap envelope sealed to the panel KEM public key, with the node token pair inside the sealed payload; response contains the signed certificate, CA, and panel-signed node identity binding sealed to the node KEM public key. |
| Desired configuration, reset | Node → panel | Node-facing routes under `/api/v1/node-agent/nodes/{id}/...` require a node-authenticated E2EE envelope. |
| Activity, backup and transfer reports | Node → panel | Replace bearer-only clients with the shared node E2EE client; panel verifies node identity and node id in the path/body. |
| `/api/remote/*` | Node/shim → panel | Panel route middleware accepts only node E2EE envelopes; the local Wings token is not accepted by the panel. |
| SFTP forwarding | Shim → panel | `wings-shim` forwards SFTP authentication through the node E2EE client; Wings continues to use its local token only against the local shim. |
| File-transfer credentials and transfer grants | Panel → node/browser | Panel signs credentials with the panel identity (or a per-node HKDF-derived key); node verifies with the pinned panel key and checks node scope. The shared `signed_url_secret` is removed. |
| Data-port panel relay | Panel → node | The relay establishes an E2EE session with the data-port listener; console, VNC, and file bytes are sealed in envelope frames. The panel TLS client certificate alone is refused. |
| Browser direct data port | Browser → node | Out of scope for E2EE; keeps TLS and single-use tickets. Tickets are node-scoped and verified with a node-identity-derived HKDF key, not raw private key bytes or a shared secret. |

Node-facing routes no longer accept a bearer token as the sole credential. The enrollment route is the only route that accepts the token pair, and only inside the sealed bootstrap envelope. A request with a valid mTLS certificate but no valid E2EE envelope is refused.

### Key isolation and credential replacement

Remove `signed_url_secret` from `ApiConfig`, `WorkerConfig`, and `AgentConfig` and delete its default literal. Replace `TransferVerifier`'s shared-key verification with verification against the panel signing public key pinned on the node, binding the credential to the instance, action/path, source and target node, and expiry. Replace the data-port ticket key's raw `node-key.pem` bytes and fallback with `HKDF-SHA256(node identity key material, "leaf/node-ticket/v1")`, and keep ticket nonces single-use and throttled.

Each node stores only its own private keys, the panel's public keys, the public CA certificate, and its own public binding. It never stores another node's private key or a panel/CA private key. The panel stores all nodes' public keys and the panel private identity key, so the panel remains the central trust anchor; a node compromise is contained to that node. The panel's CA private key and panel identity private key must never be copied to a node's PKI directory.

### Revocation, rotation, and enrollment lifecycle

- Rotating a node token marks the current `node_identities` row revoked, invalidates active sessions for that node, and requires the node to re-enroll with the new token. The panel rejects envelopes signed by a revoked identity.
- Deleting a node revokes its identity row and removes its sessions; historical audit records may retain the public fingerprint, never a private key.
- Enrollment is repeatable only with the current token pair; a rotated-away token is refused with 401. The node verifies the panel-signed binding before writing identity state and serving its control endpoint.
- Administrators can see panel public keys/fingerprint and node public keys/fingerprint in node configuration/deployment and node views. No endpoint, DTO, database query, log field, or OpenAPI schema exposes a private key.
- Panel identity rotation is a deliberate operator action outside this change's automatic flow: the operator must distribute new public keys in updated node configurations before replacing the panel identity. The design records this as a migration constraint rather than silently rotating keys.

## Risks / Trade-offs

- **[ML-KEM/ML-DSA implementation maturity]** → Use hybrid construction with established classical primitives (X25519, Ed25519), isolate the suite behind `pq-envelope`, add published test vectors, and keep the suite identifier versioned so a future provider (for example an audited `aws-lc-rs` backend) can replace the RustCrypto implementation. RustCrypto's `ml-kem` documentation warns that the implementation has not been independently audited; the hybrid construction limits the impact of a break in either primitive.
- **[Breaking rollout]** → There is no plaintext/bearer fallback; the panel and node agents must be upgraded together and existing node configurations must be regenerated with `panel_identity`. A partially upgraded fleet sees E2EE-required routes refuse old nodes rather than downgrade. Document the coordinated rollout in the change tasks and dev/e2e scripts.
- **[Panel private key storage]** → The panel private identity key is a file/secret-store secret, not an API secret. Compromise of the panel host remains a trust-anchor event. Enforce `0600` permissions, never log or serialize private material, and support an external secret-store path for multi-host panel deployments.
- **[Streaming overhead and buffering]** → Per-chunk AEAD and sequence state add overhead to console/VNC/file relay. Bound chunk sizes, use a sliding replay window, and keep session caches bounded per node; handshakes happen per session, not per message.
- **[Browser direct path remains bearer]** → Direct browser tickets and signed URLs can still be stolen if the browser or its TLS path is compromised. This is outside panel↔node E2EE; tickets are short-lived, single-use, node-scoped, and never shared across nodes.
- **[Clock skew]** → Replay timestamp checks depend on node and panel clocks. Allow a configurable skew window (default five minutes) and log/reject only outside it; sequence/session checks remain authoritative.
- **[Panel API and worker key sharing]** → Both processes need the same panel identity. If they run on different hosts, a shared secret store is required; storing private keys in the database is explicitly rejected.

## Migration Plan

1. Add `pq-envelope` and identity key types with tests for hybrid handshake, envelope AAD, replay, downgrade, and key isolation.
2. Add panel identity generation/loading to the panel PKI path and expose only public keys/fingerprint in node configuration/deployment and administrator views.
3. Add the `node_identities` migration and node enrollment binding/revocation logic.
4. Update `bins/agent` to generate node identity keys, verify the pinned panel identity, enroll the public keys and CSR in the sealed bootstrap exchange, and store the signed binding.
5. Wrap `agent-client` and `agent-http` control actions; add node E2EE middleware to `/api/v1/node-agent/*`, activity, `/api/remote/*`, backup reports, and SFTP forwarding; update `wings-shim` to use the node E2EE client.
6. Replace `signed_url_secret` and raw-key ticket HMAC with panel-identity-signed, node-scoped credentials and HKDF-derived ticket keys; remove the shared configuration fields and defaults.
7. Add E2EE framing to the data-port panel relay; keep direct browser tickets on TLS.
8. Update dev/e2e fixtures and docs to generate panel identity keys and new `config.yml` files; because this is breaking, roll out panel and nodes together. Rollback restores the previous panel and agent versions and regenerates PKI/config files; the new identity table can remain unused and contains no private keys.
