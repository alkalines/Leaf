# Nodes Specification

## Purpose

Compute nodes that host server instances and run the panel's agent.

## Requirements

### Requirement: Node identity
Every node SHALL have a unique id, a name, an address made of a hostname and a gRPC port, a location label, a hypervisor kind, membership in a node group, a maintenance flag, and a connection status drawn from a fixed set. An id, name, hostname, and port are required; a status outside the fixed set SHALL be rejected. A node in maintenance SHALL refuse server creation with 409.

#### Scenario: Node record fields
- **WHEN** a node is created
- **THEN** it carries id, name, hostname, gRPC port, location, kind, group, maintenance flag, and status

#### Scenario: Unknown status rejected
- **WHEN** a node status value outside the fixed set is used
- **THEN** building or updating the node fails with a validation error

#### Scenario: Maintenance blocks creation
- **WHEN** a server is created naming a node in maintenance
- **THEN** the response is 409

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

### Requirement: Nodes persist across restarts
The system SHALL store nodes durably so that a node created before a restart can be found by id and by name afterwards. Saving a node whose name another stored node already has SHALL fail, so a name identifies at most one node.

#### Scenario: Node survives a restart
- **WHEN** a node is saved and the system restarts
- **THEN** the node can be found by id with the same fields, including status and last-seen timestamp

#### Scenario: Duplicate node name rejected
- **WHEN** a second node is saved with the name of an existing node
- **THEN** the save fails with a conflict error

### Requirement: Registering a node
An administrator SHALL be able to register a node with its name, address, location, hypervisor kind, and group, and list, inspect, update, and remove nodes. A node with servers still on it SHALL NOT be removable. Node reads SHALL include capacity (CPU, memory, disk totals and allocation) and the versions of the software it runs.

#### Scenario: Register and list
- **WHEN** an administrator registers a node
- **THEN** the node appears in the list with the registered fields and capacity

#### Scenario: Removal with servers blocked
- **WHEN** an administrator removes a node that still hosts a server
- **THEN** the removal fails with a conflict

#### Scenario: List reports stale node offline
- **WHEN** a node has not reported for longer than the liveness threshold and nodes are listed
- **THEN** the node appears offline in the list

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

### Requirement: Node administration over HTTP
Node and allocation endpoints SHALL require the matching administrative permission: node create, list, inspect, update, and delete (409 with servers), allocations and IP pools, node terminal, media sync, DHCP rebuild, and stats over WebSocket. A user without the permission receives 403. A node-restricted user only sees and acts on nodes in their restriction. The node collection supports filtering, sorting, deployable query, configuration document, and deployment command.

#### Scenario: Admin manages nodes
- **WHEN** an administrator creates and lists nodes
- **THEN** the node appears in the list with its fields

#### Scenario: Node deletion blocked with servers
- **WHEN** an administrator deletes a node that hosts a server
- **THEN** the response is 409 problem+json

#### Scenario: Node stats stream
- **WHEN** an administrator opens a node's stats WebSocket
- **THEN** stats messages keep arriving while it is open

#### Scenario: Deployable query
- **WHEN** an administrator queries deployable nodes for 4096 MB
- **THEN** only nodes with that capacity appear

### Requirement: Admin node screen
Administrators SHALL have a screen listing nodes with their status and last-seen time, and allowing registration, edits, and removal. The screen is not reachable by non-admins. The node detail screen SHALL show overview metrics, configuration, allocations, diagnostics, and bulk server actions.

#### Scenario: Admin sees node status
- **WHEN** an administrator opens the nodes screen
- **THEN** each node appears with its status and last-seen time

#### Scenario: Non-admin has no access
- **WHEN** a non-admin navigates to the admin nodes route
- **THEN** the interface keeps them out of it

#### Scenario: Node detail metrics
- **WHEN** an administrator opens a node's detail screen
- **THEN** capacity, allocations, and live utilization appear

#### Scenario: Node detail follows the caller's permissions
- **WHEN** an administrator with node view but without node update opens a node's detail screen
- **THEN** the configuration credentials are redacted and the controls that change the node, its allocations, or its servers are absent

### Requirement: Node capacity and overallocation
A node SHALL carry memory, disk, and CPU capacity plus an overallocation percentage for each (with -1 meaning unlimited). A node's allocated resources SHALL be the sum of its servers' limits, and a node SHALL be viable for a server when the server's resources fit within capacity plus overallocation. Maintenance mode SHALL exclude a node from deployment.

#### Scenario: Viable node reported
- **WHEN** a node has capacity for a server's resources after overallocation
- **THEN** the node reports viable for that request

#### Scenario: Overallocation unlimited
- **WHEN** a node's memory overallocation is -1
- **THEN** memory capacity never blocks placement on that node

#### Scenario: Maintenance excluded
- **WHEN** a node is in maintenance mode
- **THEN** it is not offered for deployment

### Requirement: Node connection and service fields
A node SHALL carry an address, a scheme of HTTP or HTTPS, a behind-proxy flag, daemon listen, connect, and SFTP ports, an SFTP alias, a base directory, an upload size limit, a public flag, a description, and tags. A loopback address SHALL be rejected. A behind-proxy node SHALL use its connect port as its listen port.

#### Scenario: Node fields stored
- **WHEN** an administrator registers a node with a hostname, scheme, and SFTP port
- **THEN** the node reports those fields

#### Scenario: Loopback rejected
- **WHEN** an administrator registers a node with address `localhost`
- **THEN** the response is 422

#### Scenario: Behind proxy
- **WHEN** a node is marked behind a proxy
- **THEN** its listen port equals its connect port

#### Scenario: Node tags and public flag stored
- **WHEN** an administrator marks a node public and assigns tags
- **THEN** the node reports the public flag and its tags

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

### Requirement: Node diagnostics and system information
The panel SHALL report a node's software version, system information, utilization, and IP addresses, and SHALL collect redacted diagnostics from the node. An unreachable node SHALL be reported as unreachable rather than returning empty data.

#### Scenario: System information read
- **WHEN** an administrator opens a reachable node's overview
- **THEN** its software version, system information, and utilization appear

#### Scenario: Unreachable node
- **WHEN** the node cannot be reached
- **THEN** the request reports it as unreachable

#### Scenario: Diagnostics redacted
- **WHEN** an administrator collects node diagnostics
- **THEN** the result omits secrets

### Requirement: Bulk allocation creation
An administrator SHALL create allocations on a node individually, as an IP with a port range, or as an IP block with a prefix. Ports SHALL be between 1024 and 65535, a range SHALL create at most 1000 ports, and IPv4 blocks SHALL have a prefix between 25 and 32. Existing IP and port pairs SHALL be skipped rather than duplicated. Allocations SHALL carry an optional alias, notes, lock flag, and port display flag.

#### Scenario: Port range created
- **WHEN** an administrator adds `203.0.113.10:27015-27017`
- **THEN** three allocations exist on the node

#### Scenario: Out-of-range port rejected
- **WHEN** an administrator adds port 80
- **THEN** the response is 422

#### Scenario: Range too large rejected
- **WHEN** an administrator requests 1001 ports in one range
- **THEN** the response is 422

#### Scenario: Duplicates skipped
- **WHEN** an administrator adds a range overlapping existing ports
- **THEN** only the missing pairs are created

#### Scenario: Deleting bound allocation refused
- **WHEN** an administrator deletes an allocation bound to a server
- **THEN** the response is 409

### Requirement: Node deletion guard includes transfer batches
A node with servers, or with a running transfer batch as source or target, SHALL NOT be deleted. Deleting a node SHALL fail with 409.

#### Scenario: Node with running batch not deletable
- **WHEN** an administrator deletes a node participating in a running transfer batch
- **THEN** the response is 409

### Requirement: Node connectivity and bulk actions
The panel SHALL probe a node's reachability and WebSocket connectivity and show the result, and SHALL offer bulk power actions and a transfer-batch listing for the servers on a node. Bulk power actions SHALL apply only to eligible servers and report per-server outcomes.

#### Scenario: Reachable node probed
- **WHEN** an administrator opens a node's detail screen
- **THEN** reachability and WebSocket connectivity are reported

#### Scenario: Bulk power applied
- **WHEN** an administrator selects two eligible servers on a node and stops them
- **THEN** both stop requests are issued and each outcome is reported

#### Scenario: Ineligible server skipped
- **WHEN** a selected server is already stopped and a stop is applied
- **THEN** that server is skipped and the others proceed

### Requirement: Allocation lock and port display
An allocation's lock SHALL prevent release by users without node update permission, and its port display flag SHALL control whether the port is shown alongside the address. Releasing an allocation SHALL reset both.

#### Scenario: Port hidden
- **WHEN** an allocation's port display is disabled
- **THEN** its displayed address omits the port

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
