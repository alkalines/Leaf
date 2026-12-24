# Nodes Specification

## Purpose

Compute nodes that host server instances and run the panel's agent.

## Requirements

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

### Requirement: Node liveness tracking
A node SHALL record a last-seen timestamp, updated whenever the node reports to the panel, and MAY record the fingerprint of the certificate it presents. Before the first report the last-seen timestamp is absent.

#### Scenario: First report stamps liveness
- **WHEN** a node that has never reported sends its first report
- **THEN** its last-seen timestamp changes from absent to the report time

#### Scenario: Later report refreshes liveness
- **WHEN** a node reports again after an earlier report
- **THEN** its last-seen timestamp is replaced with the newer report time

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

The panel SHALL generate a node's `config.yml` with `uuid`, `token_id`, `token`, `remote`, `ca_certificate`, `api.bind`, and `system.pki_dir`, and SHALL redact the token for callers without node update permission. Rotating the token SHALL invalidate the previous one. Node-facing routes SHALL require `Authorization: Bearer <token_id>.<token>`. Creating a node SHALL NOT push before enrollment; updating SHALL push desired configuration and report a failed push while saving the change.

#### Scenario: Configuration document

- **WHEN** an administrator requests a node's configuration
- **THEN** the document contains the node's address, ports, base directory, data roots, allowed storage parents, and storage locations

#### Scenario: Configuration file

- **WHEN** an administrator requests a node's configuration file
- **THEN** the file contains the node's uuid, token id, token, panel URL, CA certificate, control bind address, and PKI directory

#### Scenario: Token redacted

- **WHEN** a user without node update permission reads the configuration document
- **THEN** the token field is redacted

#### Scenario: Deployment command

- **WHEN** an administrator requests the node's generated configuration file
- **THEN** the file includes the panel URL, node identifier, node token, CA certificate, control bind address, and PKI directory

#### Scenario: Token rotation

- **WHEN** an administrator rotates the node token
- **THEN** the old token is rejected and the new token is accepted

#### Scenario: Node authenticates with its token pair

- **WHEN** a node sends `Authorization: Bearer <token_id>.<token>` to a node-agent route
- **THEN** the panel accepts the request only when the token id names that node and the secret matches its stored token

#### Scenario: Push failure still saves

- **WHEN** a node update cannot be pushed to an unreachable agent
- **THEN** the update is saved and the response reports the push failure

#### Scenario: Desired configuration applied

- **WHEN** an administrator updates a node's storage locations, data roots, or Incus settings
- **THEN** the panel pushes the desired configuration and the agent applies it and reports the outcome

### Requirement: Node certificate enrollment with the node token

The panel SHALL sign a node's certificate signing request when the request carries the node's valid token pair, replacing the CSR subject and usage with the node's name and server-auth usage. Enrollment SHALL be repeatable while the token remains valid, and a request with a missing, malformed, mismatched, or rotated token SHALL be refused with 401. The panel SHALL return the signed certificate and its CA certificate.

#### Scenario: Valid node token enrolls a certificate

- **WHEN** a node posts its CSR with its valid node token pair
- **THEN** the panel returns a node certificate naming the node and the panel CA certificate

#### Scenario: Rotated token cannot enroll

- **WHEN** a node posts its CSR with a token that was rotated away
- **THEN** the panel refuses the request with 401

### Requirement: Fresh panel has no preconfigured resources

A fresh panel SHALL contain no nodes, IP groups, storage pools, or allocations. Only the installation defaults already specified for the Root Admin role, email templates, and panel settings SHALL be created.

#### Scenario: Fresh database has no nodes or network resources

- **WHEN** a fresh panel database is migrated and started
- **THEN** the node, IP pool, storage pool, and allocation lists are empty

#### Scenario: Dev stack starts unconfigured

- **WHEN** the dev stack starts against a clean database
- **THEN** the panel lists no nodes, IP groups, storage pools, or allocations until an administrator creates them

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
