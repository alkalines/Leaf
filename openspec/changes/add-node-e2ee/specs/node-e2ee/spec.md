# Spec Delta

## Purpose

End-to-end encryption between the panel and every node agent: long-term panel and node identities, pinned public keys, hybrid post-quantum session establishment, encrypted envelopes, per-node key isolation, and revocation.

## ADDED Requirements

### Requirement: Panel identity keypair
The panel SHALL maintain a long-term hybrid signing keypair (Ed25519 and ML-DSA-65) and a long-term hybrid KEM keypair (X25519 and ML-KEM-768). Private keys SHALL be stored only in panel-controlled key storage and SHALL NOT be returned by any API, database read, OpenAPI document, log, node configuration, or administrator response. Only public keys and their fingerprint SHALL be exposed.

#### Scenario: Private key never exposed
- **WHEN** an administrator requests the panel identity or a node configuration
- **THEN** the response contains only public keys and their fingerprint

#### Scenario: Panel signs node binding
- **WHEN** a node enrolls its identity public keys
- **THEN** the panel signs the node identity binding with its long-term signing key

### Requirement: Node identity keypair
Each node agent SHALL generate its own hybrid signing keypair (Ed25519 and ML-DSA-65) and hybrid KEM keypair (X25519 and ML-KEM-768) locally. The private keys SHALL never leave the node, and the node SHALL submit only its public keys and a certificate signing request during enrollment. The panel SHALL bind the public keys to the node identity after verifying enrollment.

#### Scenario: Node generates identity locally
- **WHEN** the agent starts without node identity material
- **THEN** it generates the keypairs locally and stores the private keys in its PKI directory with owner-only permissions

#### Scenario: Enrollment registers public keys
- **WHEN** the node posts its enrollment
- **THEN** the panel stores the node public keys bound to the node id and returns a signed binding

#### Scenario: Private keys are not sent
- **WHEN** the node enrolls
- **THEN** the request carries public keys and the CSR only, with no private key

### Requirement: Pinned panel identity
A node's configuration SHALL include the panel's identity public keys and fingerprint. The node SHALL verify the panel's enrollment response and every session handshake against those pinned public keys, and SHALL refuse a response or handshake signed by any other key.

#### Scenario: Matching panel accepted
- **WHEN** the node receives an enrollment response signed by the pinned panel key
- **THEN** the node accepts the binding

#### Scenario: Different panel refused
- **WHEN** an enrollment response or handshake is signed by another key
- **THEN** the node refuses it and does not serve the control endpoint

#### Scenario: Configuration carries public keys only
- **WHEN** the panel generates a node configuration
- **THEN** it includes the panel identity public keys and fingerprint and no panel private key

### Requirement: Hybrid post-quantum session
Every E2EE session SHALL use an ephemeral hybrid X25519 and ML-KEM-768 key exchange authenticated by the long-term hybrid signing keys of both parties. Session keys SHALL be derived with HKDF-SHA256 using distinct directional labels, and bodies SHALL be encrypted with ChaCha20-Poly1305 or AES-256-GCM. Classical-only or unknown suites SHALL be refused.

#### Scenario: Hybrid session established
- **WHEN** the panel and node complete the handshake
- **THEN** both derive matching directional keys and exchange an encrypted request and response

#### Scenario: Downgrade refused
- **WHEN** a peer offers a classical-only or unknown suite
- **THEN** the handshake is refused

#### Scenario: Handshake signature verified
- **WHEN** the handshake transcript signature does not verify with the peer identity key
- **THEN** the handshake is refused

#### Scenario: Forward secrecy
- **WHEN** a session ends and a long-term identity key later leaks
- **THEN** the recorded session keys are not recoverable from the long-term key alone

### Requirement: Encrypted envelope and replay protection
Each panel-to-node or node-to-panel message SHALL carry a versioned envelope with suite, session id, direction, sequence, request id, timestamp, nonce, and AEAD ciphertext whose AAD binds those fields. The receiver SHALL reject unknown versions or suites, wrong direction or session, stale timestamps, duplicate or out-of-window sequence numbers, and reused request ids, and SHALL bind responses to the request id.

#### Scenario: Tampered envelope refused
- **WHEN** the ciphertext or an AAD field is altered
- **THEN** the receiver rejects the message and does not dispatch it

#### Scenario: Replay refused
- **WHEN** a previously accepted envelope is replayed
- **THEN** the receiver rejects it

#### Scenario: Response bound to request
- **WHEN** a response carries another request id
- **THEN** the sender rejects the response

#### Scenario: Unknown suite refused
- **WHEN** an envelope names an unsupported version or suite
- **THEN** the receiver rejects it

### Requirement: All panel and node-agent surfaces covered
Every panel-to-node and node-to-panel agent exchange SHALL use the E2EE envelope, including control actions, enrollment, desired configuration, reset, activity, `/api/remote/*`, backup and transfer reports, SFTP forwarding, file-transfer credentials, and the panel's data-port relay. A request authenticated only by mTLS or a bearer token SHALL be refused for these surfaces. Outer TLS SHALL NOT be trusted for application authentication or confidentiality.

#### Scenario: Token-only request refused
- **WHEN** a node-facing route receives only a node bearer token without a valid E2EE envelope
- **THEN** the panel refuses the request

#### Scenario: mTLS-only action refused
- **WHEN** the control endpoint receives a valid client certificate but no valid E2EE envelope
- **THEN** the agent refuses the request

#### Scenario: Compromised outer TLS
- **WHEN** outer TLS is terminated or its key is compromised
- **THEN** the message body remains encrypted and sender identity still requires the E2EE identity or session

#### Scenario: Panel relay covered
- **WHEN** the panel relays console, VNC, or file bytes to the node data port
- **THEN** those bytes travel inside the E2EE session

#### Scenario: Local Wings shim covered
- **WHEN** the shim forwards SFTP authentication or reports activity to the panel
- **THEN** it uses the node's E2EE transport and the panel rejects a token-only request

### Requirement: Per-node key isolation
The system SHALL NOT store a shared symmetric secret on nodes. File-transfer credentials, transfer credentials, and tickets SHALL be signed by the panel identity or derived per node with HKDF, and each node SHALL verify only credentials scoped to that node. Compromise of one node SHALL NOT decrypt another node's sessions, impersonate the panel, or forge another node's credentials.

#### Scenario: Compromised node cannot forge another node's credential
- **WHEN** node A's key material is used to mint a file or transfer credential for node B
- **THEN** node B refuses the credential

#### Scenario: No shared transfer secret on a node
- **WHEN** a node's configuration and PKI directory are inspected
- **THEN** no secret shared with other nodes is present

#### Scenario: Other node sessions unreadable
- **WHEN** node A's keys and recorded envelopes for node B are available
- **THEN** node A cannot decrypt node B's envelopes

### Requirement: Revocation and rotation
Rotating a node token or deleting a node SHALL revoke that node's registered identity public keys and invalidate its active E2EE sessions. The panel SHALL refuse envelopes signed by a revoked node identity. Enrollment SHALL accept the node token pair only on the enrollment route, protected by the panel identity, and rotating the token SHALL revoke the node identity.

#### Scenario: Rotation revokes identity
- **WHEN** an administrator rotates a node token
- **THEN** the old node identity is refused and its active sessions are closed

#### Scenario: Deletion revokes identity
- **WHEN** an administrator deletes a node
- **THEN** its identity keys are revoked

#### Scenario: Revoked identity cannot reconnect
- **WHEN** a revoked node presents a valid envelope signed by its old key
- **THEN** the panel refuses it

#### Scenario: Rotated token allows fresh enrollment
- **WHEN** a node enrolls with the rotated token and fresh identity public keys
- **THEN** the panel accepts the new binding and refuses the previous token

### Requirement: Enrollment binding and administrator visibility
Node enrollment SHALL bind the node's public keys to its node id only after the panel verifies a valid enrollment credential, and the panel SHALL return a panel-signed binding that the node verifies against the pinned panel identity. Administrators SHALL see the panel identity public keys and fingerprint and the node identity public keys and fingerprint, and SHALL NOT receive any private key.

#### Scenario: Valid enrollment binds keys
- **WHEN** a node enrolls with a valid credential and public keys
- **THEN** the panel binds the keys to the node and returns a signed binding

#### Scenario: Invalid credential refused
- **WHEN** enrollment carries a missing, expired, or used credential
- **THEN** the panel refuses the enrollment

#### Scenario: Administrator sees fingerprints only
- **WHEN** an administrator reads a node configuration or deployment
- **THEN** the panel public keys, node public keys, and fingerprints appear, and no private key appears

#### Scenario: Node rejects unsigned binding
- **WHEN** the panel's enrollment response lacks a valid panel signature
- **THEN** the node refuses the enrollment
