# Spec Delta

## MODIFIED Requirements

### Requirement: The agent serves the protocol over mTLS

The agent SHALL serve the `NodeAgent` service, health checking, and reflection over TLS 1.3 with the hybrid X25519MLKEM768 group and mutual certificate authentication, and SHALL accept only clients presenting a certificate from the panel's certificate authority. Clients without a valid certificate or unable to negotiate the required post-quantum transport SHALL be rejected. Every message body SHALL carry the versioned post-quantum envelope.

#### Scenario: mTLS client accepted

- **WHEN** a client with a certificate from the panel's authority connects over the required hybrid TLS group and valid body envelope
- **THEN** the agent answers with the node's identity

#### Scenario: Unauthenticated client rejected

- **WHEN** a client without a valid certificate connects
- **THEN** the connection is rejected before any service call is answered

#### Scenario: Classical-only peer rejected

- **WHEN** a client cannot negotiate X25519MLKEM768
- **THEN** the connection is rejected before any service call is answered

#### Scenario: Envelope failure closes the connection

- **WHEN** a message body fails envelope authentication or sequence validation
- **THEN** the agent closes the connection without processing the message

### Requirement: Signed file transfers

The panel SHALL mint short-lived panel-signed asymmetric grants for downloading and uploading files, scoped to one node, one instance, one path where applicable, one action, and one size, and the agent SHALL verify each grant with public verification material before touching the filesystem. File bytes SHALL travel through the node tunnel. An expired, altered, replayed, or wrong-action grant SHALL be rejected by the agent.

#### Scenario: Download URL works

- **WHEN** a client fetches a file through a valid panel-issued grant before expiry
- **THEN** the file's bytes are returned through the panel tunnel

#### Scenario: Expired URL rejected

- **WHEN** the grant is used after expiry
- **THEN** the node refuses the request

#### Scenario: Wrong action rejected

- **WHEN** an upload grant is used to download
- **THEN** the node refuses the request

#### Scenario: Replayed single-use grant rejected

- **WHEN** a single-use grant is presented a second time
- **THEN** the node refuses the second use

## ADDED Requirements

### Requirement: Unified node runtime port and capability snapshot

The `NodeAgent` service SHALL expose one node runtime port with typed operation groups and a capability snapshot keyed by scope and operation with `Ready`, `Unavailable(reason)`, and `Unsupported` states. Every instance operation SHALL carry the instance kind and provider id. No generic execute-by-string operation SHALL exist.

#### Scenario: Capability snapshot reports per-kind readiness

- **WHEN** the panel asks a node for its capabilities
- **THEN** the snapshot reports each scope and operation with its readiness state and reason

#### Scenario: Unavailable capability carries a reason

- **WHEN** KVM is absent on a node
- **THEN** VM creation reports unavailable with a reason while container creation stays ready

#### Scenario: Unsupported operation reported

- **WHEN** a node has no handler for an operation
- **THEN** the snapshot reports it unsupported and a call returns unsupported

#### Scenario: Instance operations carry kind and provider id

- **WHEN** the panel sends an instance operation
- **THEN** the request names the instance kind and provider id and the node checks local ownership

### Requirement: Typed control messages and binary frames

Control messages SHALL use a versioned typed JSON schema and console, VNC, file, and archive payloads SHALL use bounded binary frames. Both SHALL travel inside the post-quantum envelope on the single node port; no second transport and no plaintext side channel SHALL exist.

#### Scenario: Control message is typed JSON

- **WHEN** the panel sends a control request
- **THEN** its payload is a versioned typed JSON message inside the envelope

#### Scenario: Bulk payload uses binary frames

- **WHEN** console, VNC, file, or archive bytes travel to or from a node
- **THEN** they use bounded binary frames without base64 JSON wrapping

#### Scenario: No second node transport

- **WHEN** the node's listeners are inspected
- **THEN** only the single node port accepts panel traffic

### Requirement: Unified tunnel streams

The protocol SHALL expose scoped tunnel streams for console, file, backup, transfer, install-log, and event delivery, each with a per-stream capability, flow control, frame and byte limits, timeouts, cancellation, and revocation. VNC and SFTP sessions SHALL be panel-authorized and served directly by capability-authenticated node endpoints that consult the panel for login and permissions.

#### Scenario: Stream opens with a capability

- **WHEN** the panel opens a tunnel stream or a direct VNC/SFTP session
- **THEN** it sends a scoped capability naming the node, instance, actions, expiry, and unique id

#### Scenario: Cancellation closes the stream

- **WHEN** the browser disconnects or the panel cancels the session
- **THEN** the node stops the stream and releases the local attachment

#### Scenario: Limits close an abusive stream

- **WHEN** a stream exceeds its frame, byte, idle, or absolute limit
- **THEN** the node closes the stream and records the reason

#### Scenario: Revocation closes active streams

- **WHEN** the panel revokes a capability or permission
- **THEN** the node closes the matching active streams and direct VNC/SFTP sessions

#### Scenario: Direct VNC and SFTP sessions are authorized

- **WHEN** a client connects to a node's VNC or SFTP endpoint
- **THEN** the node verifies the panel-issued capability with public material, consults the panel for login and permission checks, and refuses an invalid or expired capability

### Requirement: Node observed-state stream

The node SHALL stream a full snapshot followed by ordered deltas with a boot id, monotonic revision, acknowledgement, and bounded replay journal, plus a pull snapshot and periodic full resync.

#### Scenario: Snapshot precedes deltas

- **WHEN** a node connects to the panel
- **THEN** the stream starts with a full snapshot and then ordered deltas

#### Scenario: Reconnect replays unacknowledged deltas

- **WHEN** the stream drops and reconnects with the same boot id
- **THEN** the node replays deltas after the panel's acknowledged revision

#### Scenario: Boot id change triggers a fresh snapshot

- **WHEN** the node reports a new boot id
- **THEN** the panel discards the old revision chain and requests a full snapshot

#### Scenario: Pull snapshot verifies state

- **WHEN** the panel requests a snapshot outside the stream
- **THEN** the node returns its current observed state and revision

### Requirement: Node configuration apply over the protocol

The protocol SHALL carry a node configuration revision with its digest and return a structured apply result naming applied subsystems, resulting revision, restart-required fields, and field errors.

#### Scenario: Apply result returned

- **WHEN** the panel pushes a valid configuration revision
- **THEN** the node returns the applied revision and per-subsystem status

#### Scenario: Validation errors returned

- **WHEN** the configuration is invalid
- **THEN** the node returns structured field errors and keeps the previous revision

#### Scenario: Stale revision conflicts

- **WHEN** the pushed revision is older than the applied revision
- **THEN** the node returns a conflict naming its current revision

### Requirement: Mutating requests carry operation id and deadline

Every mutating node request SHALL carry an operation id and deadline, and a retry SHALL reuse the same values so the node can deduplicate the work.

#### Scenario: Operation id echoed

- **WHEN** the panel sends a mutating request
- **THEN** the node records the operation id and returns it in the outcome

#### Scenario: Retry reuses the id

- **WHEN** the panel retries after a lost response
- **THEN** it sends the same operation id and deadline
