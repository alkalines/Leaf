# node-security Specification

## Purpose

Trust boundaries, post-quantum transport and message encryption, signed operation grants, data minimization, and host-authority isolation for panel↔node communication.

## Requirements

### Requirement: Post-quantum transport profile

Every panel↔node connection SHALL use TLS 1.3 with the hybrid X25519MLKEM768 group and mutual certificate authentication, SHALL reject classical-only or downgraded peers, SHALL disable 0-RTT and session resumption initially, and SHALL report the negotiated group and peer identity.

#### Scenario: Hybrid TLS accepted

- **WHEN** the panel and node both offer X25519MLKEM768 and valid mutual certificates
- **THEN** the connection succeeds and records the negotiated group and authenticated peer identity

#### Scenario: Classical-only peer refused

- **WHEN** a peer offers only classical key-exchange groups
- **THEN** the connection is refused before any node operation runs

#### Scenario: Unauthenticated client refused

- **WHEN** a client without a valid certificate connects
- **THEN** the connection is rejected before any service call is answered

#### Scenario: Early data refused

- **WHEN** a client attempts 0-RTT early data
- **THEN** the node refuses the early data and requires a fresh handshake

### Requirement: Post-quantum message body envelope

Every node message body SHALL be encrypted with a versioned envelope: a per-connection two-pass ML-KEM-768 handshake bound to the TLS exporter derives per-direction keys, and each record uses AES-256-GCM with HKDF-SHA-256 keys, deterministic sequence nonces, and AAD binding direction, sequence, session, exporter, content type, and operation id. A tag or sequence failure SHALL close the connection.

#### Scenario: Body stays ciphertext after TLS

- **WHEN** the panel sends a control message to a node
- **THEN** a raw-interface capture observes TLS records wrapping envelope ciphertext, not the JSON or binary payload

#### Scenario: Tampered AAD rejected

- **WHEN** any authenticated field such as direction, sequence, session, exporter, content type, or operation id is altered
- **THEN** tag verification fails and the connection closes

#### Scenario: Replay across sessions rejected

- **WHEN** a recorded envelope record is replayed in a new connection
- **THEN** the node rejects it because the session and exporter binding differ

#### Scenario: Sequence violation closes the connection

- **WHEN** a record arrives with an out-of-order or reused sequence number
- **THEN** the node closes the connection without processing the record

#### Scenario: Key material erased after handshake

- **WHEN** the per-connection handshake completes
- **THEN** ephemeral secrets are erased and later records use only derived session keys

### Requirement: Node identity and certificate lifecycle

Each node SHALL generate its own private keys, obtain its certificate through a CSR signed by the panel CA with a bound node identity, use short-lived certificates, rotate before expiry, and be revoked and evicted when credentials change. Post-quantum key material SHALL rotate without restart.

#### Scenario: Node generates its own keys

- **WHEN** a node enrolls
- **THEN** its private key never leaves the node and the signed certificate names the node identity

#### Scenario: Rotation without restart

- **WHEN** a node rotates its certificate or post-quantum key
- **THEN** new connections use the new material while the old material is rejected after the overlap window

#### Scenario: Revocation evicts active channels

- **WHEN** an administrator revokes a node credential or certificate
- **THEN** active channels close and reconnection with the revoked material is refused

#### Scenario: Expired certificate refused

- **WHEN** a node presents a certificate past its expiry
- **THEN** the panel refuses the connection

### Requirement: Signed operation grants

The panel SHALL authorize node operations with panel-signed asymmetric grants verified by the node using public verification material only. Grants SHALL bind audience, node, instance, action, path or object, size, expiry, and unique id, and SHALL be single-use where replay is possible. Nodes SHALL hold no shared signing secret.

#### Scenario: Valid grant accepted

- **WHEN** the panel sends a valid grant for one instance action before its expiry
- **THEN** the node performs the action and records the grant id

#### Scenario: Expired grant refused

- **WHEN** a node receives a grant after its expiry
- **THEN** the node refuses the operation

#### Scenario: Wrong action or path refused

- **WHEN** a grant for one action, path, or object is used for another
- **THEN** the node refuses the operation

#### Scenario: Replayed single-use grant refused

- **WHEN** a single-use grant is presented a second time
- **THEN** the node refuses the second use

#### Scenario: Node holds no signing secret

- **WHEN** a node inspects its own configuration and keys
- **THEN** it has only public verification material and cannot mint a valid grant

### Requirement: Tunnel authorization

The panel SHALL authenticate and authorize every user-facing stream and action, and the node SHALL accept only a valid scoped capability. Light data streams SHALL travel through the node port and panel tunnel; VNC and SFTP MAY be served directly by the node only with a short-lived single-use panel-issued capability and panel-consulted login and permission checks. No node VNC, SFTP, Wings, or shim listener SHALL accept a connection without a valid capability.

#### Scenario: Panel authorizes every session

- **WHEN** a user opens a console, VNC, file, backup, transfer, install-log, or SFTP session
- **THEN** the panel authenticates and authorizes the session before any node stream or direct node endpoint is used

#### Scenario: Unauthorized user refused

- **WHEN** a user lacks the permission for the requested stream or action
- **THEN** the panel refuses before issuing a capability or opening a node stream

#### Scenario: Permission change closes active streams

- **WHEN** a user's permission, ownership, or node credential changes during an open stream or direct VNC/SFTP session
- **THEN** the panel notifies the node over the authenticated node channel and the node closes the matching session

#### Scenario: Node verifies the capability

- **WHEN** the node receives a tunnel stream or direct VNC/SFTP connection with an invalid, expired, replayed, or foreign-instance capability
- **THEN** the node refuses it and opens no local attachment

#### Scenario: Direct VNC and SFTP connections carry a capability

- **WHEN** a client connects directly to a node's VNC or SFTP endpoint
- **THEN** the node requires a valid panel-issued capability, verifies it with public material, and consults the panel for login and permission checks

#### Scenario: No unauthenticated node listener

- **WHEN** the node's listening sockets are inspected from outside the host
- **THEN** no VNC, SFTP, Wings, or shim listener accepts a connection without a valid panel-issued capability

### Requirement: Data minimization on nodes

The node SHALL receive only its own certificate/key, public trust material, runtime settings, and the resolved execution plan for assigned workloads. It SHALL NOT receive the panel data directory, deployment CA, other nodes' keys, egg catalogs, account data, or unrelated allocations. Secrets SHALL be delivered just in time and kept out of logs, diagnostics, config, and persisted state.

#### Scenario: Node has no panel data or CA

- **WHEN** the node's filesystem mounts and configuration are inspected
- **THEN** they contain no panel data directory and no deployment CA private key

#### Scenario: Workload secrets are not persisted or logged

- **WHEN** node logs, diagnostics, config, and state files are inspected
- **THEN** no root password, VNC password, install variable secret, or backup credential appears

#### Scenario: Only assigned workload configuration is sent

- **WHEN** the panel pushes configuration for a workload
- **THEN** it carries the resolved execution plan for that workload and no inventory metadata, egg catalog, or unrelated allocation

#### Scenario: Shared signing secrets are absent

- **WHEN** the node configuration is inspected
- **THEN** no shared signed-URL or transfer HMAC secret is present

### Requirement: Host authority isolation

The network-facing agent SHALL run unprivileged without host networking or Docker/Incus sockets. Host authority SHALL live in narrow executors: a firewall executor with CAP_NET_ADMIN only, an Incus executor with the Incus socket only, a game executor with Wings, a Docker policy broker, and optional UPnP and host-facts services. Docker and Incus sockets SHALL NOT be mounted into the agent.

#### Scenario: Agent has no host authority

- **WHEN** the agent container is inspected
- **THEN** it has no host networking, no Docker or Incus socket, and no added capabilities

#### Scenario: Firewall executor accepts desired state only

- **WHEN** a firewall change reaches the executor
- **THEN** it validates a typed desired-state operation and rejects arbitrary nft scripts

#### Scenario: Broker rejects disallowed Docker operation

- **WHEN** a workload requests a privileged container, an arbitrary host mount, or a host namespace
- **THEN** the Docker policy broker refuses the request

#### Scenario: Firewall enforcement failure fails closed

- **WHEN** the firewall executor cannot apply a change
- **THEN** it preserves the last-known-good filtering and refuses new exposure

### Requirement: Mutation deduplication and deadlines

Every mutating node operation SHALL carry an operation id and deadline. The node SHALL durably deduplicate operation ids, return the recorded outcome for a retry with the same payload, reject a changed payload for an already-seen id, and refuse expired operations.

#### Scenario: Retry returns the recorded outcome

- **WHEN** the panel retries an operation id after a lost response
- **THEN** the node returns the recorded outcome without repeating the work

#### Scenario: Changed payload under the same id rejected

- **WHEN** a request reuses an operation id with a different payload
- **THEN** the node rejects it with a conflict

#### Scenario: Expired deadline not executed

- **WHEN** a request arrives after its deadline
- **THEN** the node refuses it without starting the operation

#### Scenario: Duplicate create does not duplicate an instance

- **WHEN** an instance creation is retried with the same operation id
- **THEN** only one instance exists
