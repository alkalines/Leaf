# Spec Delta

## ADDED Requirements

### Requirement: Node data roots

A node's base directory SHALL be an absolute host path, and the panel SHALL derive the node's data roots — volumes, backups, archives, temp, and media — under it and push them with the node configuration. A base directory that is not absolute SHALL be rejected. The agent SHALL create the roots it is given and render its services against them.

#### Scenario: Derived roots carried in the configuration

- **WHEN** an administrator sets a node's base directory
- **THEN** the configuration document carries the data roots derived under it

#### Scenario: Relative base directory rejected

- **WHEN** an administrator saves a base directory that is not absolute
- **THEN** the response is 422

#### Scenario: Base directory edit pushed

- **WHEN** an administrator changes a node's base directory
- **THEN** the panel pushes the new data roots and the agent re-renders its Wings configuration against them

### Requirement: Node data endpoint

A node SHALL carry a browser-facing data endpoint: a public base URL, the agent's data listen address, a TLS mode (a certificate and key the agent serves, or an external terminator or tunnel in front), and a relay policy (`fallback`, `always`, or `never`). The panel SHALL build console, VNC and file URLs from the node's public base URL, with optional per-purpose URLs when hostnames are split. The control endpoint SHALL NOT be exposed through the data endpoint.

#### Scenario: Direct TLS data endpoint

- **WHEN** a node's data endpoint is configured with a public URL and a certificate
- **THEN** the browser connects to that URL and the agent serves the data port over TLS

#### Scenario: Tunnel or terminator in front

- **WHEN** a node's data endpoint has TLS mode external and a tunnel hostname as its public URL
- **THEN** the agent listens on loopback and the browser reaches it through that hostname

#### Scenario: Split console and file hostnames

- **WHEN** an administrator sets different public URLs for console and files
- **THEN** console and file links use their own configured URLs

#### Scenario: Relay policy set on a node

- **WHEN** an administrator sets a node's relay policy to `always`
- **THEN** console and file transfers for that node go through the panel and no node data URL is offered

### Requirement: Node reports every instance it holds

The panel SHALL record the state, uptime, and network counters of every instance a node reports, including instances the panel does not own. A server the panel owns SHALL follow the state the node reports for its provider id, and an instance the panel does not know SHALL be reported as unmanaged rather than hidden.

#### Scenario: Owned server state follows the node

- **WHEN** the node reports a server's instance as starting
- **THEN** the panel records the server as starting until the node reports it running

#### Scenario: Unmanaged instance reported

- **WHEN** a node reports an instance the panel has no server for
- **THEN** the node's detail reports it as an unmanaged instance with its state

### Requirement: Node reports its storage pools

A node's status snapshot SHALL carry every storage pool the node holds with its type, capacity, used space, and free space, and the panel SHALL expose them on the node's detail screen.

#### Scenario: Pools reported in the snapshot

- **WHEN** the panel reads a node's status
- **THEN** each pool on the node appears with its type, capacity, used space, and free space

#### Scenario: Pool appears after creation

- **WHEN** an administrator creates a pool on a node
- **THEN** the next status read reports the pool with its capacity

### Requirement: Node storage locations

A node SHALL carry its allowed storage parents and the directory storage locations defined inside them. A directory location SHALL carry a name, a path inside an allowed parent, a purpose (instance disks, game data, backups, or archives), and for an instance location an Incus pool driver. A path outside every allowed parent SHALL be rejected with 422. The node's detail SHALL show each location with its capacity and usage from the snapshot.

#### Scenario: Location added inside a parent

- **WHEN** an administrator adds a location under a node's allowed parent
- **THEN** the location appears with the purpose and its reported capacity and usage

#### Scenario: Location outside the parents rejected

- **WHEN** an administrator adds a directory location outside every allowed parent
- **THEN** the response is 422

#### Scenario: New mount appears without reconfiguration

- **WHEN** an administrator adds a location on a filesystem mounted under a declared parent
- **THEN** the node reports its capacity and the location is usable without restarting the node

### Requirement: Block storage locations

A block storage location SHALL carry a name, a purpose of instance disks, and an Incus pool driver with its device-level source (a ZFS dataset, an LVM volume group, or a Ceph pool). The parent rule SHALL NOT apply to a block location, and the node's detail SHALL show it with its capacity and usage from the snapshot.

#### Scenario: Block location accepted without a parent

- **WHEN** an administrator adds an instance location backed by a ZFS dataset or LVM volume group
- **THEN** it is accepted with its driver and source and reported with its capacity and usage

### Requirement: Instance placement

Every server SHALL record where it lives on its node: the Incus pool of its root disk for a VM or container, and the storage location of its data directory for a game server. The panel SHALL pick the location with the most free space that fits the request unless an administrator chose one, and SHALL keep the recorded placement when the server is resized or reconfigured.

#### Scenario: Root disk placed on the chosen pool

- **WHEN** a VM is created with a pool chosen
- **THEN** the VM's root disk is created on that pool and the server records it

#### Scenario: Game server data placed on a location

- **WHEN** a game server is created with a location chosen
- **THEN** its data directory lives under that location and the server records it

#### Scenario: Full location skipped

- **WHEN** the panel picks a location for a new server and one has no free space for it
- **THEN** the panel picks another location with space instead

#### Scenario: Resize keeps placement

- **WHEN** an administrator resizes a server's disk
- **THEN** the disk stays on its recorded pool

## MODIFIED Requirements

### Requirement: Node identity

Every node SHALL have a unique id, a name, an address made of a hostname and a control port, a location label, a hypervisor kind, membership in a node group, a maintenance flag, and a connection status drawn from a fixed set. An id, name, hostname, and port are required; a status outside the fixed set SHALL be rejected. A node in maintenance SHALL refuse server creation with 409.

#### Scenario: Node record fields

- **WHEN** a node is created
- **THEN** it carries id, name, hostname, control port, location, kind, group, maintenance flag, and status

#### Scenario: Unknown status rejected

- **WHEN** a node status value outside the fixed set is used
- **THEN** building or updating the node fails with a validation error

#### Scenario: Maintenance blocks creation

- **WHEN** a server is created naming a node in maintenance
- **THEN** the response is 409

### Requirement: Heartbeat keeps nodes fresh

Each status snapshot the panel reads from a node SHALL update that node's status, last-seen time, resource readings (CPU, memory, disk usage, storage pool capacities, and bandwidth counters), and every instance the node reports. The panel SHALL read the snapshot on a fixed interval of a few seconds, and a node that stops answering SHALL become offline rather than staying online.

#### Scenario: Heartbeat updates liveness

- **WHEN** the panel reads a node's status snapshot
- **THEN** its last-seen time, status, and resource readings refresh

#### Scenario: Instance state refreshed by the snapshot

- **WHEN** the snapshot reports an instance as starting
- **THEN** the panel records that state for the server on that node

#### Scenario: Silent node goes offline

- **WHEN** a node has not answered a status read for longer than the liveness threshold
- **THEN** its status reads offline

### Requirement: Node configuration document and deployment

The panel SHALL produce a node's configuration document from its fields and credentials, redacting credentials for callers without node update permission, and SHALL generate a copyable deployment command carrying a short-lived credential. Rotating the credential invalidates the previous one. Updating a node pushes its desired configuration through the control endpoint; a failed push still saves the change and reports the failure.

#### Scenario: Configuration document

- **WHEN** an administrator requests a node's configuration
- **THEN** the document contains the node's address, ports, base directory, data roots, allowed storage parents, and storage locations

#### Scenario: Token redacted

- **WHEN** a user without node update permission reads the configuration
- **THEN** the credential fields are redacted

#### Scenario: Deployment command

- **WHEN** an administrator requests the deployment command
- **THEN** the command includes the panel URL, node identifier, and a credential with node-read scope

#### Scenario: Token rotation

- **WHEN** an administrator rotates the node credential
- **THEN** the old credential is rejected and the new one accepted

#### Scenario: Push failure still saves

- **WHEN** a node update cannot be pushed to an unreachable agent
- **THEN** the update is saved and the response reports the push failure

#### Scenario: Desired configuration applied

- **WHEN** an administrator updates a node's storage locations, data roots, or Incus settings
- **THEN** the panel pushes the desired configuration and the agent applies it and reports the outcome

### Requirement: Admin node screen

Administrators SHALL have a screen listing nodes with their status and last-seen time, and allowing registration, edits, and removal. The screen is not reachable by non-admins. The node detail screen SHALL show overview metrics, configuration, allocations, diagnostics, bulk server actions, the node's reported instances with their state, its storage locations with capacity and usage, and its firewall state.

#### Scenario: Admin sees node status

- **WHEN** an administrator opens the nodes screen
- **THEN** each node appears with its status and last-seen time

#### Scenario: Non-admin has no access

- **WHEN** a non-admin navigates to the admin nodes route
- **THEN** the interface keeps them out of it

#### Scenario: Node detail metrics

- **WHEN** an administrator opens a node's detail screen
- **THEN** capacity, allocations, live utilization, reported instances, storage locations, and firewall state appear

#### Scenario: Node detail follows the caller's permissions

- **WHEN** an administrator with node view but without node update opens a node's detail screen
- **THEN** the configuration credentials are redacted and the controls that change the node, its allocations, or its servers are absent
