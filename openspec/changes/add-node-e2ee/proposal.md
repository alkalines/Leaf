# Proposal

## Why

Leaf's panel-to-node and node-to-panel traffic currently relies on a shared deployment CA, one panel client certificate used for every node, long-lived node bearer tokens, and a shared `signed_url_secret`. Compromise of TLS termination, the shared panel certificate, or one node's shared secret therefore exposes or lets an attacker forge traffic for other nodes, and recorded bodies have no post-quantum or end-to-end protection.

## What Changes

- **Panel identity keypair:** the panel generates a long-term hybrid signing keypair (Ed25519 + ML-DSA-65) and a long-term hybrid KEM keypair (X25519 + ML-KEM-768). The private keys are stored only on the panel, are never returned by any API, database field, OpenAPI schema, log, or generated node configuration, and are not exposed to administrators. Only the public keys and their fingerprint are shown to administrators and placed in a node's `config.yml`.
- **Node identity keypair:** each node agent generates its own hybrid signing and KEM keypairs locally. The private keys never leave the node. During enrollment the node submits its public keys, the panel verifies the enrollment credential and binds the keys to the node, and the node verifies the panel's identity using the public keys pinned in its `config.yml`.
- **Mandatory E2EE envelope:** every panel-to-node and node-to-panel agent message carries a versioned encrypted envelope. Sessions use an ephemeral hybrid X25519 + ML-KEM-768 key exchange authenticated with the long-term hybrid signing keys, HKDF-SHA256 directional keys, and ChaCha20-Poly1305 or AES-256-GCM AEAD. Envelopes bind direction, sequence, request id, timestamp, and session, and reject replays, downgrades, and unknown suites.
- **All panel and node-agent surfaces:** the envelope covers control actions, enrollment, desired configuration, reset, activity reporting, `/api/remote/*`, backup and transfer reports, SFTP forwarding, file-transfer credentials, and the panel's data-port relay. Token-only or plaintext node-facing requests are refused; the existing mTLS layer remains as outer transport hardening but is no longer trusted for application authentication or confidentiality.
- **Per-node key isolation:** no shared symmetric secret is stored on nodes. The shared `signed_url_secret` and raw private-key ticket HMAC are replaced by per-node keys derived with HKDF or by panel-identity-signed, node-scoped credentials. Compromise of one node must not decrypt, impersonate, or forge credentials for another node.
- **Revocation and rotation:** rotating or deleting a node revokes its registered identity keys and invalidates its active sessions; the panel refuses subsequent envelopes from the old identity. Enrollment uses the node token pair only on the enrollment route, sealed to the panel identity, and the node verifies the panel's signed enrollment response before trusting the binding.
- **BREAKING** Node-facing routes no longer accept a bare node bearer token as sufficient authentication, `config.yml` carries the panel identity public keys and fingerprint, and the shared `signed_url_secret` configuration is removed.

## Capabilities

### New Capabilities

- `node-e2ee`: panel and node identity keypairs, pinned public keys, hybrid post-quantum session establishment, encrypted envelope format, replay and downgrade protection, per-node key isolation, and revocation.

### Modified Capabilities

- `agent-protocol`: the action endpoint, panel relay, and node data-port panel authentication require the E2EE envelope; browser tickets remain a separate direct-access credential.
- `nodes`: the node configuration document includes panel identity public keys, enrollment registers node identity public keys, and token rotation/deletion revokes node identity material.
- `node-runtime`: the agent generates and stores its own identity keys, verifies the pinned panel identity, and uses E2EE for every panel-facing call and control/data-port exchange.
- `wings-shim`: the shim's panel-facing calls use the node's E2EE transport; the local Wings token is not accepted by the panel as a substitute for node identity.

## Impact

`backend/crates/node/agent-api` (versioned envelope and session contract), `agent-http` (control endpoint and data-port relay), `agent-client` (panel-to-node client), `infra/pki` and a new shared crypto module (hybrid keys, handshake, AEAD, HKDF), `bins/agent`, `bins/api`, `bins/worker`, `http-nodes`, `http-remote`, `http-operations`, `http-backups`, `wings-shim`, `domain-nodes`/`app-nodes` for identity-key storage and revocation, database migrations for node identity public keys and panel identity metadata, configuration/OpenAPI/frontend node configuration display, and node/protocol documentation. Existing mTLS certificates and node tokens remain for outer transport and bootstrap only.
