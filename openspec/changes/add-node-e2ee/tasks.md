# Tasks

## 1. Shared PQ envelope and identity primitives

- [ ] 1.1 Scaffold `backend/crates/pq-envelope`, register it in the workspace, and verify `cargo check -p pq-envelope` and `cargo hakari generate` succeed
- [ ] 1.2 Add red tests for hybrid Ed25519 + ML-DSA-65 signatures and X25519 + ML-KEM-768 key encapsulation, then implement both-must-verify signing and hybrid secret derivation; verify with `cargo test -p pq-envelope`
- [ ] 1.3 Add red tests for the two-message handshake transcript, panel/node role binding, downgrade refusal, directional HKDF labels, and ephemeral key zeroization, then implement the session handshake; verify with `cargo test -p pq-envelope`
- [ ] 1.4 Add red tests for envelope AAD, ciphertext tampering, unknown version/suite, wrong direction/session, timestamp skew, replay window, and request-id response binding, then implement the envelope codec and replay state; verify with `cargo test -p pq-envelope`
- [ ] 1.5 Document the new crate and dependency edges in `docs/agents/architecture.md` and verify `cargo tree -p pq-envelope` has no panel-only dependencies

## 2. Panel identity and node enrollment identity

- [ ] 2.1 Add red tests for panel identity keypair generation, loading, owner-only key-file permissions, no silent overwrite, and public-only fingerprint output; implement panel identity storage in the panel PKI path and verify with `cargo test -p pki` and the panel identity tests
- [ ] 2.2 Add a migration and entity for `node_identities`, domain/repository/service methods to bind, find, and revoke node public keys, and tests for active/revoked lookup; implement and verify with the persistence/domain tests and `cargo test -p app-nodes`
- [ ] 2.3 Add red tests for `panel_identity` public keys and fingerprint in node `config.yml`, node configuration/deployment DTOs, and administrator node views, asserting private keys never appear; implement and verify with `cargo test -p http-nodes -p app-nodes -p leaf-config`
- [ ] 2.4 Add red tests for sealed bootstrap enrollment: node signs and seals its public keys and token pair, panel verifies the token and returns a panel-signed certificate, CA, and node identity binding sealed to the node KEM key; cover valid, missing/rotated token, tampered binding, and panel identity mismatch; implement and verify with `cargo test -p http-nodes -p agent`
- [ ] 2.5 Add red tests for the agent generating node identity keys locally with owner-only permissions, storing the signed binding, and refusing an enrollment response signed by another panel key; implement and verify with `cargo test -p agent`
- [ ] 2.6 Update `docs/agents/node.md` for panel identity keys, node identity keys, and sealed enrollment, and verify the documented configuration fields match the generated `config.yml`

## 3. Control endpoint E2EE (panel to node)

- [ ] 3.1 Add red tests in `agent-http` proving a valid mTLS client without an E2EE envelope is refused, tampered and replayed envelopes are refused, and a valid envelope dispatches the action and returns a sealed response; implement the action-endpoint session middleware and verify with `cargo test -p agent-http`
- [ ] 3.2 Add red tests in `agent-client` for `AgentPool` sealing requests, opening responses, request-id binding, session reuse, rekeying, and bounded session cache; implement and verify with `cargo test -p agent-client`
- [ ] 3.3 Add a test proving `/readyz` remains a plain readiness probe and cannot answer an action; verify with `cargo test -p agent-http`
- [ ] 3.4 Document the encrypted action endpoint and session lifecycle in `docs/agents/node.md` and `docs/agents/rest-api.md`, and verify the documented envelope fields match the codec tests

## 4. Node-facing routes and shim E2EE (node to panel)

- [ ] 4.1 Add red tests for node E2EE middleware on `/api/v1/node-agent/nodes/{id}/configuration`, `/api/v1/node-agent/nodes/{id}/reset`, `/api/v1/nodes/{id}/activity`, `/api/remote/*`, backup reports, and transfer reports: token-only requests are refused, foreign-node envelopes are refused, revoked identities are refused, and valid node envelopes are accepted; implement the shared extractor and verify with `cargo test -p http-nodes -p http-remote -p http-operations -p http-backups`
- [ ] 4.2 Add a node E2EE HTTP client and use it for desired-configuration fetch, reset, and activity reporting; add red tests for sealed requests and token-only rejection, implement, and verify with `cargo test -p agent -p agent-core`
- [ ] 4.3 Add red tests for `wings-shim` SFTP forwarding using the node E2EE client, proving the local Wings token is not accepted by the panel and the panel forwarding body is sealed; implement and verify with `cargo test -p wings-shim`
- [ ] 4.4 Document that the Wings token is local to the shim and all panel-facing shim calls use E2EE in `docs/agents/node.md`, and verify the documented contract matches `wings-shim` tests

## 5. Per-node credentials, tickets, and transfers

- [ ] 5.1 Remove `signed_url_secret` from `ApiConfig`, `WorkerConfig`, and `AgentConfig`, replace `TransferVerifier` with verification of panel-identity-signed node-scoped file credentials, and add red tests for expired, tampered, wrong-action, and foreign-node credentials; implement and verify with `cargo test -p agent-core -p agent -p leaf-config`
- [ ] 5.2 Add red tests for panel-signed transfer grants scoped to the instance, source node, target node, and expiry, including refusal of a foreign node pair; implement and verify with the transfer and agent-client tests
- [ ] 5.3 Add red tests for data-port ticket keys derived with HKDF from node identity material, no raw-private-key HMAC, and no shared-secret fallback; implement and verify with `cargo test -p agent -p agent-core`
- [ ] 5.4 Update `docs/agents/node.md` and configuration documentation for the removed shared secret and new credential flow, and verify no documentation instructs setting `signed_url_secret`

## 6. Data-port relay E2EE

- [ ] 6.1 Add red tests proving a panel TLS client certificate alone is refused on the data port, a non-panel E2EE identity is refused, and a valid panel E2EE session opens console, VNC, and file relay connections; implement the relay handshake and verify with `cargo test -p agent-http -p agent-client`
- [ ] 6.2 Add red tests for streaming envelope frames covering sequence/replay, wrong direction, large file chunks, and direct browser ticket behavior remaining unchanged; implement framing and verify with `cargo test -p agent-http`
- [ ] 6.3 Document the E2EE relay path and the browser-direct ticket exception in `docs/agents/node.md`, and verify the documented transport matches the data-port tests

## 7. Revocation, rotation, and non-exposure audit

- [ ] 7.1 Add red tests proving token rotation and node deletion revoke the node identity, close active sessions, refuse old envelopes, and allow re-enrollment only with the rotated token; implement and verify with `cargo test -p app-nodes -p http-nodes -p agent-client`
- [ ] 7.2 Add tests asserting panel and node private keys never appear in API responses, OpenAPI documents, logs, database rows, or generated node configuration; fix any leak and verify the non-exposure tests pass
- [ ] 7.3 Add session invalidation for revoked node identities to `AgentPool` and the data-port relay session cache; verify with the revocation tests
- [ ] 7.4 Document identity revocation, token rotation, and the panel identity rotation constraint in `docs/agents/rest-api.md` and `docs/agents/node.md`, and verify the routes match the OpenAPI document

## 8. Integration and rollout

- [ ] 8.1 Update dev and e2e fixtures/scripts to generate panel identity keys, render the new `config.yml`, and enroll node identities; verify the documented e2e command passes
- [ ] 8.2 Update `docs/agents/node.md`, `docs/agents/architecture.md`, and `docs/agents/environment.md` with the coordinated rollout and key-storage requirements, and verify the documented commands and configuration match the implementation
- [ ] 8.3 Run `just verify` and record the output; verify it is green, or report the exact blocked command and why

## Workflow follow-up

- Archive the change after implementation and review, syncing the delta specs into the main specs.
