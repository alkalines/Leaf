# Spec Delta

## MODIFIED Requirements

### Requirement: Node liveness tracking

A node SHALL record a last-seen timestamp, updated whenever the node reports observed state or acknowledges a stream message, and MAY record the fingerprint of the certificate it presents. Before the first report the last-seen timestamp is absent. Offline status SHALL be derived from staleness, not from a stored state value.

#### Scenario: First report stamps liveness

- **WHEN** a node that has never reported sends its first report
- **THEN** its last-seen timestamp changes from absent to the report time

#### Scenario: Later report refreshes liveness

- **WHEN** a node reports again after an earlier report
- **THEN** its last-seen timestamp is replaced with the newer report time

#### Scenario: Offline is derived from staleness

- **WHEN** a node's last-seen time is older than the liveness threshold
- **THEN** the panel reports the node offline without storing an offline state on the node

### Requirement: Heartbeat keeps nodes fresh

Each observed-state report from a node's agent SHALL update that node's status, last-seen time, resource readings, and capability snapshot. The panel SHALL persist the observed state with its observation time. A node that stops reporting SHALL become offline rather than staying online.

#### Scenario: Heartbeat updates liveness

- **WHEN** a node's agent reports observed state
- **THEN** its last-seen time, status, resource readings, and capability snapshot refresh

#### Scenario: Silent node goes offline

- **WHEN** a node has not reported for longer than the liveness threshold
- **THEN** its status reads offline

#### Scenario: Observed state keeps its observation time

- **WHEN** the panel reads a node's observed state
- **THEN** the reading carries the time it was observed and its age

### Requirement: Node configuration document and deployment

The panel SHALL produce a node's configuration document from its fields and credentials, redacting credentials without node update permission, and SHALL generate a copyable deployment command with a short-lived credential. Rotating the credential invalidates the previous one and evicts active channels. Updating a node saves a new desired revision with a digest, pushes the latest revision, and reports apply status or push failure. Bootstrap overrides stay in the node config.

#### Scenario: Configuration document

- **WHEN** an administrator requests a node's configuration
- **THEN** the document contains the node's address, ports, and base directory

#### Scenario: Token redacted

- **WHEN** a user without node update permission reads the configuration
- **THEN** the credential fields are redacted

#### Scenario: Deployment command

- **WHEN** an administrator requests the deployment command
- **THEN** the command includes the panel URL, node identifier, and a credential with node-read scope

#### Scenario: Token rotation

- **WHEN** an administrator rotates the node credential
- **THEN** the old credential is rejected, active channels are evicted, and the new one is accepted

#### Scenario: Push failure still saves

- **WHEN** a node update cannot be pushed to an unreachable agent
- **THEN** the update is saved as a pending revision and the response reports the push failure

## ADDED Requirements

### Requirement: Node observed state and capability snapshot

The panel SHALL store the node's latest observed state with boot id, revision, observation time, health, applied configuration status, and a capability snapshot keyed by scope and operation with `Ready`, `Unavailable(reason)`, and `Unsupported`. The panel SHALL expose the observation age and derive offline status from staleness.

#### Scenario: Observed snapshot stored

- **WHEN** a node sends a full observed-state snapshot
- **THEN** the panel stores it with its boot id, revision, and observation time

#### Scenario: Capability snapshot exposed

- **WHEN** an administrator reads a node
- **THEN** the reading includes each capability's readiness state and reason

#### Scenario: Stale observation is visible

- **WHEN** the last observation is older than the freshness window
- **THEN** the panel shows its age and reports the node offline

### Requirement: Node certificate and credential lifecycle

Nodes SHALL generate their own private keys, enroll through a CSR signed by the panel CA, receive short-lived certificates, rotate before expiry, and be revoked and evicted when credentials change. Node credentials SHALL be scoped to the node and SHALL NOT grant panel or other-node access.

#### Scenario: Node enrollment

- **WHEN** a node presents its CSR and valid enrollment token
- **THEN** the panel signs a certificate bound to the node's identity

#### Scenario: Certificate rotation

- **WHEN** a node rotates its certificate before expiry
- **THEN** the new certificate is accepted and the old one is rejected after the overlap window

#### Scenario: Credential revocation evicts channels

- **WHEN** an administrator revokes a node credential
- **THEN** active channels close and the revoked credential is refused

#### Scenario: Node credential scope

- **WHEN** a node uses its credential against the panel
- **THEN** it can only act for that node and cannot read panel data or another node's records

### Requirement: Node configuration revisions

The panel SHALL store desired node configuration as numbered revisions with digests and apply status, coalesce offline changes to the latest revision, and expose pending, applied, degraded, and restart-required states.

#### Scenario: Revision stored with digest

- **WHEN** an administrator changes a node's configuration
- **THEN** the panel stores a numbered revision with a digest and pending status

#### Scenario: Offline changes coalesce

- **WHEN** several changes are made while the node is offline
- **THEN** the panel keeps the latest revision pending and pushes only it when the node reconnects

#### Scenario: Apply status surfaced

- **WHEN** the node reports the result of applying a revision
- **THEN** the panel records applied, degraded, or restart-required with the node's reason

#### Scenario: Stale revision conflict surfaced

- **WHEN** the node rejects a pushed revision as stale
- **THEN** the panel records the conflict and refreshes its view of the node's applied revision
