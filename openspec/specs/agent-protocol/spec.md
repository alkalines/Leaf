# Agent Protocol Specification

## Purpose

The gRPC contract between the panel and the node agent: what each side can rely on when it opens the `agent.v1.NodeAgent` service.

## Requirements

### Requirement: Node identity over the wire
A call that asks the agent for node information SHALL return the node's identity: its kinds of instance, and the versions of the software it runs. The panel can rely on this to know what a node can host before it schedules anything.

#### Scenario: Panel asks who the node is
- **WHEN** the panel calls node information on a connected agent
- **THEN** the agent answers with the node's id, its instance kinds, and its software versions

### Requirement: Streams for stats
A call that opens a node stats stream SHALL return node-level resource readings repeatedly until the caller cancels; likewise a per-instance stats stream for instance-level readings. The panel can rely on receiving fresh readings while the stream is open.

#### Scenario: Stats keep arriving
- **WHEN** the panel holds an instance stats stream open
- **THEN** it receives more than one reading while the stream is open

#### Scenario: Instance readings describe the instance
- **WHEN** the panel reads an instance's stats stream
- **THEN** the readings carry that instance's own CPU, memory, disk, and network usage, not the host's

### Requirement: Creation reports progress
A call to create an instance SHALL return a progress stream: step-by-step provisioning progress, ending in success with the provider id, or failure with an error. The panel can rely on the final message to tell those apart.

#### Scenario: Successful creation
- **WHEN** the panel requests creation of an instance and the provider succeeds
- **THEN** the progress stream ends with success and the provider id of the created instance

#### Scenario: Failed creation
- **WHEN** the panel requests creation of an instance and the provider fails
- **THEN** the progress stream ends with failure and the error text

### Requirement: Lifecycle and console calls
The service SHALL expose: instance delete, power action, and instance status as request-response calls, and a bidirectional console stream where input flows to the instance and output flows back. Instance specs carry kind, cpu, memory, disk, image, and provider extras. Power actions SHALL include a forced stop distinct from a graceful stop. Console streams SHALL support VNC sessions for VMs in addition to the text console.

#### Scenario: Console is bidirectional
- **WHEN** the panel sends console input on an open console stream
- **THEN** output produced by the instance in response arrives on the same stream

#### Scenario: Forced stop over the protocol
- **WHEN** the panel requests a forced stop
- **THEN** the provider stops the instance without a graceful shutdown

#### Scenario: VNC session proxied
- **WHEN** the panel opens a VNC console stream for a VM
- **THEN** the VNC session's bytes flow through the stream to the browser client

### Requirement: Health checking
The service SHALL expose standard gRPC health checking so the panel can tell a reachable, ready agent from an unreachable one.

#### Scenario: Healthy agent answers health checks
- **WHEN** the panel sends a gRPC health check to a running agent
- **THEN** the agent answers serving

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

### Requirement: Dispatch by instance kind
The agent SHALL route each instance operation to the provider registered for that instance's kind. An operation for a kind no registered provider serves SHALL fail with an error naming the kind.

#### Scenario: Mock provider answers
- **WHEN** a creation is requested for a kind the mock provider serves
- **THEN** the request goes to the mock provider and its progress is streamed back

#### Scenario: Unsupported kind rejected
- **WHEN** an operation is requested for a kind no provider serves
- **THEN** the agent answers with an error naming the unsupported kind

### Requirement: Mock provider behavior
The mock provider SHALL simulate provisioning with streamed progress and succeed; on success it reports status running, emits stats periodically on a stats stream, and echoes console input back as console output.

#### Scenario: Mock provisioning succeeds
- **WHEN** the mock provider creates an instance
- **THEN** progress messages are followed by success and an assigned provider id

#### Scenario: Mock console echoes
- **WHEN** console input is sent to a mock instance
- **THEN** the same text comes back as console output

### Requirement: The pool reconnects to agents
The panel's connection to a node SHALL be established on first use and re-established after a failure, without restarting the panel. A gateway call made after the agent went away and came back SHALL succeed again.

#### Scenario: First call connects
- **WHEN** the panel makes its first gateway call to a node
- **THEN** a connection is established lazily and the call succeeds

#### Scenario: Call after agent restart
- **WHEN** the node agent restarts and the panel makes a gateway call
- **THEN** the pool re-establishes the connection and the call succeeds

### Requirement: Incus hosts containers
For container instances, the agent SHALL create, delete, power, and report the status of instances in Incus, streaming provisioning progress and reporting the provider id of a created instance. A failing Incus operation SHALL surface as creation failure with the reason.

#### Scenario: Container created in Incus
- **WHEN** the panel requests creation of a container on the Incus provider
- **THEN** an Incus instance exists, progress was streamed, and the provider id refers to it

#### Scenario: Container stopped and started
- **WHEN** stop and start power actions run for a container
- **THEN** the Incus instance's state follows the actions

#### Scenario: Incus failure reported
- **WHEN** the Incus operation for a creation fails
- **THEN** the progress stream ends with failure and the Incus error text

### Requirement: Wings hosts game servers
For game instances, the agent SHALL manage servers through the Wings fork, and the fork SHALL get its configuration by calling the shim instead of a real panel, so a game server created through the panel is created in Wings and its lifecycle is managed there. The agent SHALL persist each game server's configuration and restore the shim records when it starts, so an agent restart or node reboot does not lose the servers Wings manages.

#### Scenario: Game server created through Wings
- **WHEN** the panel requests creation of a game server on the Wings provider
- **THEN** a server exists in Wings and its state is reported back to the panel

#### Scenario: Wings gets its configuration from the shim
- **WHEN** the Wings fork boots and fetches the servers it manages
- **THEN** it calls the shim and receives the configuration the agent was given over gRPC

#### Scenario: Game server survives an agent restart
- **WHEN** the agent restarts after creating a game server and Wings fetches or syncs the server configuration
- **THEN** the shim answers with the persisted server configuration and Wings accepts the power action

#### Scenario: Game server survives a node reboot
- **WHEN** the node reboots and Wings boots after the agent has started
- **THEN** Wings fetches the persisted server list from the shim and loads the game server

### Requirement: Media and storage operations over the protocol
The protocol SHALL expose template and ISO operations (list, download with progress, delete), storage operations (list pools with capacity, create and delete volumes, resize disks, list orphaned disks, SMART and RAID health), and passthrough device listing. Each operation SHALL report errors with the node's reason.

#### Scenario: Template download over protocol
- **WHEN** the panel requests a template download on a node
- **THEN** progress events stream back and completion is reported

#### Scenario: Pool capacity reported
- **WHEN** the panel lists a node's storage pools
- **THEN** each pool reports its capacity and usage

### Requirement: Server operations over the protocol
The protocol SHALL expose rebuild, clone (with optional snapshot), resize (live and offline), migrate (live and offline, including disk-only), rescue enable and disable, hostname and root password change, and bandwidth and speed cap application. Unsupported operations SHALL return an explicit unsupported status.

#### Scenario: Clone over the protocol
- **WHEN** the panel requests a clone with disks
- **THEN** the node copies the disks and reports progress and the new provider id

#### Scenario: Unsupported live migrate reported
- **WHEN** live migration is requested on a node without it
- **THEN** the call fails with an unsupported error naming the operation

### Requirement: Network operations over the protocol

The protocol SHALL expose firewall rule application and removal, VPC subnet and tunnel configuration, IP allocation hooks for DHCP rebuild, and bandwidth metering reports for instances and nodes. Firewall application SHALL carry the instance kind, the public IPv4 address, the public IPv6 address, and any delegated IPv6 router prefix, and firewall state SHALL report the public IPv6 address, router prefix, and private IPv6 subnet and address.

#### Scenario: Firewall rules applied
- **WHEN** the panel sends firewall rules for a server
- **THEN** the node applies them and reports success

#### Scenario: IPv6 mapping carried over the protocol
- **WHEN** the panel sends firewall rules for a server with a public IPv6 address or delegated router prefix
- **THEN** the node receives the IPv6 values and reports the private IPv6 subnet and address in the firewall state

#### Scenario: Bandwidth metering reported
- **WHEN** the panel requests a node's bandwidth metering
- **THEN** per-instance usage counters are returned

### Requirement: File operations over the protocol
The agent service SHALL expose per-instance file operations: list a directory, search, read contents, write contents, create a directory, rename, copy, delete, chmod, compress, decompress, and pull a URL. Paths SHALL be resolved inside the instance's root and a path escaping it SHALL be rejected. The agent SHALL report not-found, exists, and not-editable conditions distinctly so the panel can map them to HTTP errors.

#### Scenario: Read and write
- **WHEN** the panel writes contents to a file and reads it back
- **THEN** the read returns the written contents

#### Scenario: Traversal rejected
- **WHEN** the panel requests a path escaping the instance root
- **THEN** the agent rejects the request with an invalid-path error

#### Scenario: Missing file
- **WHEN** the panel reads a file that does not exist
- **THEN** the agent answers not found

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

### Requirement: Backup operations over the protocol
The agent SHALL expose backup creation, deletion, and restore for an instance, reporting completion asynchronously with status, size, checksum, and the storage location. A backup host of node-local or S3-compatible kind SHALL be selectable per request. The agent SHALL report progress and failure with the reason.

#### Scenario: Backup created
- **WHEN** the panel requests a backup and the agent completes it
- **THEN** the agent reports success with size and checksum

#### Scenario: Backup fails
- **WHEN** the agent cannot archive the instance
- **THEN** it reports failure with the reason

#### Scenario: Restore runs
- **WHEN** the panel requests restoring a backup with truncate
- **THEN** the agent restores the archive and reports the outcome

### Requirement: Configuration and install operations
The agent SHALL accept a full instance configuration update (resources, environment, startup, image, allocations, mounts, provider extras, and the egg's process configuration) and apply it to the running instance, and SHALL run an instance's install script on request. Configuration updates SHALL be idempotent and SHALL restore a game server the agent does not know yet from the supplied configuration.

#### Scenario: Configuration applied
- **WHEN** the panel updates a server's memory limit and sends the configuration
- **THEN** the agent applies the new limit to the instance

#### Scenario: Idempotent update
- **WHEN** the same configuration is sent twice
- **THEN** the second application succeeds without changing the instance further

#### Scenario: Configuration restores an unknown game server
- **WHEN** the panel sends a game server's full configuration after the agent lost its state
- **THEN** the agent registers the server with the shim using the supplied extras and the server can be powered again

#### Scenario: Install script runs
- **WHEN** the panel requests an install for a game server
- **THEN** the agent runs the script in the install container and reports the result

### Requirement: Transfer operations
The agent SHALL export an instance for transfer to another node and import an exported instance on the receiving node, streaming progress and reporting failure with the reason. The agent SHALL cancel an in-progress transfer on request, stopping the export or import and discarding partial state. A transfer credential SHALL be scoped to one instance and SHALL expire.

#### Scenario: Export and import
- **WHEN** a node exports a server and another node imports it
- **THEN** the server exists on the target node with its files and configuration

#### Scenario: Export fails
- **WHEN** the source node cannot export the instance
- **THEN** it reports failure with the reason

#### Scenario: Credential expiry
- **WHEN** an import uses an expired transfer credential
- **THEN** the node refuses the request

#### Scenario: Transfer cancelled
- **WHEN** the panel asks the node to cancel an in-progress transfer
- **THEN** the node stops the transfer and discards partial state

### Requirement: Instance firewall protocol

The `agent.v1.NodeAgent` service SHALL carry instance firewall operations over mTLS. `ApplyFirewall` SHALL carry the provider id, kind, public address, and rules; `RemoveFirewall` SHALL enter bypass; `GetInstanceFirewall` SHALL return public and private addresses, enabled state, rules, and mappings. Invalid input SHALL return `INVALID_ARGUMENT`, an unavailable firewall `UNAVAILABLE`, and unsupported operations `UNIMPLEMENTED`.

#### Scenario: Apply firewall with public address

- **WHEN** the panel sends `ApplyFirewall` with a provider id, kind, public address, and rules
- **THEN** the agent applies the rules to the node nftables table and answers success

#### Scenario: Remove firewall enters bypass mode

- **WHEN** the panel sends `RemoveFirewall` for an instance
- **THEN** the agent puts the instance firewall in bypass mode and answers success

#### Scenario: Read firewall state

- **WHEN** the panel sends `GetInstanceFirewall` for an instance
- **THEN** the agent returns its public address, private subnet, private address, enabled state, rules, and active dynamic mappings

#### Scenario: Invalid rules rejected

- **WHEN** the panel sends a rule with an invalid port range or protocol
- **THEN** the agent rejects the request with `INVALID_ARGUMENT` before touching nftables

#### Scenario: Missing nft reported

- **WHEN** the node has no usable `nft`
- **THEN** applying a firewall returns an unavailable status with the reason and leaves the existing firewall state unchanged

### Requirement: Instance deletion protocol

The `agent.v1.NodeAgent` service SHALL delete instances through `DeleteInstance`, resolving the provider from an optional kind (`vm`, `container`, or `game`) and keeping the legacy provider probe when the kind is absent. Deletion SHALL be idempotent: a not-found instance or no claiming provider SHALL answer success, and the instance's firewall state SHALL be removed after success or when already absent.

#### Scenario: Delete with explicit kind

- **WHEN** the panel sends `DeleteInstance` with a provider id and the kind `vm`, `container`, or `game`
- **THEN** the agent resolves the provider for that kind and deletes the instance

#### Scenario: Delete without kind uses the provider probe

- **WHEN** the panel sends `DeleteInstance` with an empty kind
- **THEN** the agent locates the provider by probing registered providers and deletes the instance

#### Scenario: Invalid kind rejected

- **WHEN** the panel sends `DeleteInstance` with a kind other than `vm`, `container`, or `game`
- **THEN** the agent rejects the request with `INVALID_ARGUMENT` before touching any provider

#### Scenario: Already deleted instance succeeds

- **WHEN** the panel sends `DeleteInstance` for an instance the provider reports as not found, or for which no provider claims the instance
- **THEN** the agent answers success instead of an error

#### Scenario: Firewall state cleared on deletion

- **WHEN** the panel sends `DeleteInstance` and the instance is deleted or already absent
- **THEN** the agent removes the instance's firewall state and ignores a firewall removal error

#### Scenario: Provider failure returns mapped error

- **WHEN** the resolved provider fails deletion with a genuine error
- **THEN** the agent returns the mapped error status

### Requirement: OS image catalog protocol

The `agent.v1.NodeAgent` service SHALL expose `ListOsImages` returning the curated operating system images available to the node, aggregating media providers that support OS images. Each entry SHALL carry alias, distribution, release, variant, architecture, VM support, and container support.

#### Scenario: List catalog entries

- **WHEN** the panel sends `ListOsImages` to a node whose media provider supports OS images
- **THEN** the agent returns the catalog entries with alias, distribution, release, variant, architecture, VM flag, and container flag

#### Scenario: No supporting provider

- **WHEN** the panel sends `ListOsImages` to a node with no media provider that supports OS images
- **THEN** the agent returns `UNIMPLEMENTED`

#### Scenario: Catalog fetch failure

- **WHEN** the node cannot fetch or parse the curated catalog
- **THEN** `ListOsImages` returns `UNAVAILABLE` with the reason

### Requirement: Media download source kind

The `DownloadMedia` request SHALL carry a `source_kind` field naming where the source comes from: `url`, `file`, or `incus`. The agent SHALL forward the source kind and source to the media provider so `incus` names an image alias the node pulls through its image source and `url` or `file` names a downloadable location.

#### Scenario: Media download carries source kind

- **WHEN** the panel sends `DownloadMedia` with a name, source, and `source_kind`
- **THEN** the agent forwards the source kind to the media provider and streams progress and completion

#### Scenario: Incus source kind reaches the provider

- **WHEN** the panel sends `DownloadMedia` with `source_kind` `incus` and an image alias
- **THEN** the provider receives the alias with the `incus` source kind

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
