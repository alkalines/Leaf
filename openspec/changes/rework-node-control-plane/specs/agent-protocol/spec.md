# Spec Delta

## ADDED Requirements

### Requirement: One action endpoint

The node agent SHALL answer every control call through one HTTP endpoint that takes a JSON request carrying an action name and a data object and answers with JSON. Action names SHALL be namespaced by the subsystem they drive (`node.`, `instance.`, `wings.`, `incus.`, `storage.`, `firewall.`, `media.`), and an action the agent does not serve SHALL be answered with an unknown-action error naming it.

#### Scenario: Action answered

- **WHEN** the panel posts `{"action": "wings.create_server", "data": {...}}` to the control endpoint
- **THEN** the agent answers with JSON carrying that action's result

#### Scenario: Unknown action rejected

- **WHEN** the panel posts an action name the agent does not serve
- **THEN** the agent answers with an unknown-action error naming the action

### Requirement: Response envelope and errors

Every answer SHALL carry a success flag: a successful answer carries the action's result under `data`, and a failure carries an error with a machine-readable code and a message. An instance the agent does not know SHALL answer with a not-found code, and a provider failure SHALL carry the provider's own message.

#### Scenario: Success answer

- **WHEN** an action succeeds
- **THEN** the answer carries the success flag and the result under `data`

#### Scenario: Unknown instance answers not found

- **WHEN** an action names an instance the agent does not know
- **THEN** the answer carries the not-found code and the message names the instance

#### Scenario: Provider failure carries the reason

- **WHEN** a provider refuses an action with a message
- **THEN** the answer carries the failure code and the provider's message

### Requirement: Long-running actions answer an operation handle

An action that outlives one request — provisioning, media download, rebuild, clone, resize, migration, transfer, install — SHALL answer at once with an operation id and SHALL report its steps, progress and final outcome through a read of that operation. The outcome SHALL be the action's result on success or its error on failure.

#### Scenario: Provisioning answers an operation

- **WHEN** the panel posts a create action
- **THEN** the answer carries an operation id before the instance exists, and reading the operation reports progress and then success with the provider id

#### Scenario: Failed operation reports the reason

- **WHEN** the provider fails a create
- **THEN** reading the operation reports failure with the provider's error text

#### Scenario: Unknown operation rejected

- **WHEN** the panel reads an operation id the agent no longer holds
- **THEN** the answer carries the not-found code

### Requirement: Status snapshot

A status read SHALL answer a full snapshot of the node: resource readings, instance kinds and software versions, every instance with kind, provider id, state including starting and stopping, uptime, and network bytes in and out, every storage pool with capacity and usage, the firewall state with dynamic mappings, and the health of Wings and Incus. The snapshot SHALL carry only what the node holds, with no owner, user, billing or display data.

#### Scenario: Snapshot lists instances

- **WHEN** the panel reads the node status
- **THEN** each instance on the node appears with its state, uptime, and network counters

#### Scenario: Starting instance reported

- **WHEN** an instance is mid-start
- **THEN** the snapshot reports its state as starting rather than running or stopped

#### Scenario: Snapshot carries no client data

- **WHEN** the panel reads the status of a node holding an owned server
- **THEN** the snapshot carries the instance's provider id and runtime data and no owner, user or billing field

### Requirement: Node data port tickets

The node SHALL serve a browser-reachable data port for console text, VNC and file download and upload, and SHALL accept a connection only with a ticket it minted. A ticket SHALL name one instance, one action, an expiry, and one path for a file transfer. The panel SHALL authorize the caller and ask the node for the ticket; the ticket's secret SHALL NOT leave the node.

#### Scenario: Ticket opens a console

- **WHEN** the panel asks the node for a console ticket for an instance and the browser connects to the data port with it
- **THEN** the console session opens and the bytes flow between the browser and the node

#### Scenario: Ticket is scoped

- **WHEN** a console ticket is used for a file upload or for another instance
- **THEN** the node refuses the connection

#### Scenario: Expired ticket refused

- **WHEN** a ticket is used after its expiry
- **THEN** the node refuses the connection

#### Scenario: Ticket works once

- **WHEN** a ticket that already opened a session is presented again
- **THEN** the node refuses the second connection

#### Scenario: No ticket refused

- **WHEN** a browser connects to the data port without a ticket
- **THEN** the node refuses the connection

### Requirement: Data port transport and ticket use

The data port SHALL speak TLS with the certificate the operator configured for the node's data hostname, or sit behind a TLS terminator that forwards to it. A ticket SHALL be single-use and expire within a minute, and the node SHALL rate-limit repeated failed ticket attempts.

#### Scenario: Plaintext refused

- **WHEN** a client connects to the data port without TLS
- **THEN** the node refuses the connection

#### Scenario: Repeated failures throttled

- **WHEN** a client presents invalid tickets repeatedly
- **THEN** the node throttles the attempts

### Requirement: Panel relay connections

The node's data port SHALL accept the panel's client certificate as an alternative to a browser ticket, for console and file relay connections only. A connection with neither a valid ticket nor the panel's certificate SHALL be refused.

#### Scenario: Panel relays with its certificate

- **WHEN** the panel opens a console or file stream to the node's data port with its client certificate
- **THEN** the node accepts the connection for that instance and action

#### Scenario: Other certificate refused

- **WHEN** a client presents a certificate that is not the panel's
- **THEN** the node refuses the connection

### Requirement: The action endpoint carries control messages only

The action endpoint SHALL carry control messages only: console bytes, VNC bytes, and file contents SHALL use the node's data port and SHALL NOT be posted as actions.

#### Scenario: Console bytes are not actions

- **WHEN** a user types into a server's console
- **THEN** the bytes travel over the node's data port and no console payload is posted to the action endpoint

## MODIFIED Requirements

### Requirement: The agent serves the protocol over mTLS

The agent SHALL serve its control endpoint over TLS and SHALL accept connections only from clients presenting a certificate from the panel's certificate authority. A client without a valid certificate SHALL be rejected before any action is answered, and a readiness probe SHALL answer whether the agent is serving.

#### Scenario: mTLS client accepted

- **WHEN** a client with a certificate from the panel's authority connects and reads the node status
- **THEN** the agent answers with the node's status

#### Scenario: Unauthenticated client rejected

- **WHEN** a client without a valid certificate connects
- **THEN** the connection is rejected before any action is answered

#### Scenario: Readiness probe

- **WHEN** the panel probes the agent's readiness
- **THEN** a serving agent answers ready

### Requirement: Lifecycle and console calls

The control endpoint SHALL expose instance delete, power action, and instance status as request-response calls. Instance specs carry kind, cpu, memory, disk, image, and provider extras. Power actions SHALL include a forced stop distinct from a graceful stop. Console sessions, including VNC sessions for VMs, SHALL open on the node's data port with a ticket.

#### Scenario: Console is bidirectional

- **WHEN** the panel sends console input on an open console session
- **THEN** output produced by the instance in response arrives on the same session

#### Scenario: Forced stop over the protocol

- **WHEN** the panel requests a forced stop
- **THEN** the provider stops the instance without a graceful shutdown

#### Scenario: VNC session proxied

- **WHEN** the panel opens a VNC session for a VM
- **THEN** the VNC session's bytes flow over the node's data port to the browser client

### Requirement: Mock provider behavior

The mock provider SHALL simulate provisioning with progress and succeed; on success it reports status running, reports its readings in the node status snapshot, and echoes console input back as console output.

#### Scenario: Mock provisioning succeeds

- **WHEN** the mock provider creates an instance
- **THEN** the operation reports progress and then success with an assigned provider id

#### Scenario: Mock console echoes

- **WHEN** console input is sent to a mock instance
- **THEN** the same text comes back as console output

### Requirement: Incus hosts containers

For container instances, the agent SHALL create, delete, power, and report the status of instances in Incus, reporting provisioning progress through the operation and reporting the provider id of a created instance. A failing Incus operation SHALL surface as creation failure with the reason.

#### Scenario: Container created in Incus

- **WHEN** the panel requests creation of a container on the Incus provider
- **THEN** an Incus instance exists, the operation reported progress, and the provider id refers to it

#### Scenario: Container stopped and started

- **WHEN** stop and start power actions run for a container
- **THEN** the Incus instance's state follows the actions

#### Scenario: Incus failure reported

- **WHEN** the Incus operation for a creation fails
- **THEN** the operation ends with failure and the Incus error text

### Requirement: Wings hosts game servers

For game instances, the agent SHALL manage servers through the Wings fork, and the fork SHALL get its configuration by calling the shim instead of a real panel, so a game server created through the panel is created in Wings and its lifecycle is managed there. The agent SHALL persist each game server's configuration and restore the shim records when it starts, so an agent restart or node reboot does not lose the servers Wings manages.

#### Scenario: Game server created through Wings

- **WHEN** the panel requests creation of a game server on the Wings provider
- **THEN** a server exists in Wings and its state is reported back to the panel

#### Scenario: Wings gets its configuration from the shim

- **WHEN** the Wings fork boots and fetches the servers it manages
- **THEN** it calls the shim and receives the configuration the agent was given over the control channel

#### Scenario: Game server survives an agent restart

- **WHEN** the agent restarts after creating a game server and Wings fetches or syncs the server configuration
- **THEN** the shim answers with the persisted server configuration and Wings accepts the power action

#### Scenario: Game server survives a node reboot

- **WHEN** the node reboots and Wings boots after the agent has started
- **THEN** Wings fetches the persisted server list from the shim and loads the game server

### Requirement: Instance firewall protocol

The control endpoint SHALL carry instance firewall operations. Applying SHALL carry the provider id, kind, public addresses, the instance's public ports (its allocations, protocol and port), and rules, removing SHALL enter bypass, and reading SHALL return public and private addresses, forwarded public ports, enabled state, rules and mappings. Invalid input SHALL answer a validation code, an unavailable firewall an unavailable code, and an unsupported operation an unsupported code.

#### Scenario: Apply firewall with public address

- **WHEN** the panel posts the firewall apply action with a provider id, kind, public address, and rules
- **THEN** the agent applies the rules to the node nftables table and answers success

#### Scenario: Apply firewall with public ports

- **WHEN** the panel posts the firewall apply action with a provider id, kind, public address, public ports, and rules
- **THEN** the agent forwards those public ports to the instance's private address, applies the rules, and answers success

#### Scenario: Remove firewall enters bypass mode

- **WHEN** the panel posts the firewall remove action for an instance
- **THEN** the agent puts the instance firewall in bypass mode and answers success

#### Scenario: Read firewall state

- **WHEN** the panel posts the firewall read action for an instance
- **THEN** the agent returns its public address, private subnet, private address, forwarded public ports, enabled state, rules, and active dynamic mappings

#### Scenario: Invalid rules rejected

- **WHEN** the panel sends a rule with an invalid port range or protocol
- **THEN** the agent rejects the request with a validation code before touching nftables

#### Scenario: Missing nft reported

- **WHEN** the node has no usable `nft`
- **THEN** applying a firewall answers the unavailable code with the reason and leaves the existing firewall state unchanged

### Requirement: Instance deletion protocol

The control endpoint SHALL delete instances by provider id and kind (`vm`, `container`, or `game`). Deletion SHALL be idempotent: a not-found instance or no claiming provider SHALL answer success, and the instance's firewall state SHALL be removed after success or when already absent.

#### Scenario: Delete with explicit kind

- **WHEN** the panel posts the delete action with a provider id and the kind `vm`, `container`, or `game`
- **THEN** the agent resolves the provider for that kind and deletes the instance

#### Scenario: Delete without kind uses the provider probe

- **WHEN** the panel posts the delete action with an empty kind
- **THEN** the agent locates the provider by probing registered providers and deletes the instance

#### Scenario: Invalid kind rejected

- **WHEN** the panel posts the delete action with a kind other than `vm`, `container`, or `game`
- **THEN** the agent rejects the request with a validation code before touching any provider

#### Scenario: Already deleted instance succeeds

- **WHEN** the panel deletes an instance the provider reports as not found, or for which no provider claims the instance
- **THEN** the agent answers success instead of an error

#### Scenario: Firewall state cleared on deletion

- **WHEN** the panel deletes an instance and the instance is deleted or already absent
- **THEN** the agent removes the instance's firewall state and ignores a firewall removal error

#### Scenario: Provider failure returns mapped error

- **WHEN** the resolved provider fails deletion with a genuine error
- **THEN** the agent returns the failure code the provider error names

### Requirement: OS image catalog protocol

The control endpoint SHALL return the curated operating system images available to the node, aggregating media providers that support OS images. Each entry SHALL carry alias, distribution, release, variant, architecture, VM support, and container support.

#### Scenario: List catalog entries

- **WHEN** the panel asks a node whose media provider supports OS images for the catalog
- **THEN** the agent returns the catalog entries with alias, distribution, release, variant, architecture, VM flag, and container flag

#### Scenario: No supporting provider

- **WHEN** the panel asks a node with no media provider that supports OS images for the catalog
- **THEN** the agent answers the unsupported code

#### Scenario: Catalog fetch failure

- **WHEN** the node cannot fetch or parse the curated catalog
- **THEN** the answer carries the unavailable code with the reason

### Requirement: Media download source kind

The media download action SHALL carry a `source_kind` naming where the source comes from: `url`, `file`, or `incus`. The agent SHALL forward the source kind and source to the media provider so `incus` names an image alias the node pulls through its image source and `url` or `file` names a downloadable location.

#### Scenario: Media download carries source kind

- **WHEN** the panel posts a media download action with a name, source, and `source_kind`
- **THEN** the agent forwards the source kind to the media provider and the operation reports progress and completion

#### Scenario: Incus source kind reaches the provider

- **WHEN** the panel posts a media download action with `source_kind` `incus` and an image alias
- **THEN** the provider receives the alias with the `incus` source kind

## REMOVED Requirements

### Requirement: Streams for stats

**Reason**: Node and instance readings are reported by the periodic status snapshot instead of long-lived streams.

**Migration**: Read the node status snapshot; instance readings come from the same snapshot.

### Requirement: Creation reports progress

**Reason**: Progress travels through an operation handle so the control endpoint stays request-response.

**Migration**: Read the operation returned by the create action until it finishes.

### Requirement: Health checking

**Reason**: The gRPC health service does not exist on the action endpoint.

**Migration**: Read the agent readiness probe or read the node status.
