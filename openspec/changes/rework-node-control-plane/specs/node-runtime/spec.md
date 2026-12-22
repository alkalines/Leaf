# Spec Delta

## ADDED Requirements

### Requirement: Node agent renders the Wings configuration

The agent SHALL render the Wings configuration from the node configuration the panel pushes — the node's data roots, the loopback API address, the shim as the panel remote, and the node's credential — write it where Wings reads it, and restart Wings when the rendered configuration changes. No Wings configuration file SHALL need hand editing on a node.

#### Scenario: Wings configuration written from the node configuration

- **WHEN** the panel pushes a node configuration naming a data root
- **THEN** the agent writes the Wings configuration naming that root and starts Wings with it

#### Scenario: Wings configuration follows a change

- **WHEN** the panel changes the node configuration
- **THEN** the agent rewrites the Wings configuration and restarts Wings

#### Scenario: Wings configuration survives an agent restart

- **WHEN** the agent restarts
- **THEN** it renders the Wings configuration from the configuration it holds and Wings boots against it

### Requirement: Node agent configures Incus

The agent SHALL create and update the Incus storage pools, networks, and profiles the node needs from the node configuration the panel pushes, and SHALL report a refusal or failure with the Incus reason instead of leaving the node half-configured.

#### Scenario: Storage pool created from the node configuration

- **WHEN** the panel pushes a node configuration naming an Incus storage pool
- **THEN** the agent creates the pool in Incus and reports it

#### Scenario: Existing pool left untouched

- **WHEN** the pool already exists with the same definition
- **THEN** the agent leaves it and reports success

#### Scenario: Refusal reported

- **WHEN** Incus refuses a pool or network change
- **THEN** the agent reports the failure with the Incus reason

### Requirement: Node status snapshot comes from the node

The agent SHALL build the status snapshot from the node's own sources — Incus, Wings, the node firewall, and the host — so the report is what the node holds and not what the panel last sent it.

#### Scenario: Snapshot reflects the node

- **WHEN** an instance exists in Incus that the panel never created
- **THEN** the snapshot reports it with its state

#### Scenario: Service unhealthy

- **WHEN** Wings or Incus does not answer
- **THEN** the snapshot reports that service unhealthy with the reason and still reports the rest of the node

### Requirement: Node data port

The agent SHALL serve a browser-reachable data port that carries console text, VNC and file download and upload, accepts only a single-use ticket the node minted, and never serves an action. The data port SHALL serve TLS with the configured certificate, or bind loopback behind a terminator or tunnel. The control port SHALL stay reachable only by the panel over mTLS.

#### Scenario: Browser reaches the node directly

- **WHEN** a browser opens a console with a ticket from the panel
- **THEN** the console bytes travel between the browser and the node's data port without crossing the panel

#### Scenario: Data port refuses an action

- **WHEN** a client posts an action to the data port
- **THEN** the node refuses it

### Requirement: Node storage locations

The node container SHALL expose the host root at `/host` with shared propagation and the agent SHALL make each allowed storage parent resolve at its host absolute path inside the container. The agent SHALL create and reconcile a directory storage location inside an allowed parent, SHALL refuse a directory location outside every parent with a validation error, and SHALL NOT apply the parent rule to a block location (a ZFS dataset, LVM volume group, or Ceph pool used only for instance disks).

#### Scenario: Location created inside a declared parent

- **WHEN** the panel defines a location under a declared parent
- **THEN** the agent creates it and reports its capacity and usage in the snapshot

#### Scenario: Location outside the parents refused

- **WHEN** the panel defines a location outside every declared parent
- **THEN** the agent refuses it with a validation error naming the parent rule

#### Scenario: New mount under a parent appears

- **WHEN** an operator mounts a new filesystem under a declared parent on the host
- **THEN** the node container sees it without being recreated

#### Scenario: Wings works in a placed location

- **WHEN** a game server's data directory is placed on a location and a file is managed through Wings
- **THEN** Wings reads and writes the file in the location and the game container is started with that directory mounted

#### Scenario: Incus instance disk on a location

- **WHEN** a VM or container is created on a pool whose source is a location
- **THEN** the agent creates it through Incus without reading or writing the location's path itself

## MODIFIED Requirements

### Requirement: Real-provider agent runs in the node container

The real-provider agent SHALL run inside the node container from the agent binary built into the node image, reach the host Incus daemon through the mounted unix socket, and reach Wings on loopback. The container entrypoint SHALL start only the agent, and the agent SHALL start Wings as a supervised child so both log to Docker and both stop when the container stops.

#### Scenario: Agent serves real providers from the container

- **WHEN** the node container is up
- **THEN** the agent serves its control endpoint with the Incus and Wings providers registered, and the panel connects to it over mTLS

#### Scenario: Agent starts Wings

- **WHEN** the node container starts
- **THEN** the agent starts the Wings fork against the shim it serves

#### Scenario: Agent and Wings logs reach Docker

- **WHEN** the node container runs and either the agent or Wings writes a log line
- **THEN** the line appears in the node container's Docker log stream without a file redirect

#### Scenario: Stopping the container stops both processes

- **WHEN** the node container receives a stop signal
- **THEN** the agent stops Wings and exits

### Requirement: Node is reachable from the panel and its Incus is reachable from the host

The node container SHALL be reachable from the panel only through the agent's control endpoint, and from browsers only through the agent's data port with a ticket. The node container SHALL NOT run an Incus daemon; it SHALL mount the host's Incus unix socket and the agent SHALL talk to the host Incus through it. Wings and the host Incus API SHALL listen on loopback with the agent as their only client, and the node container SHALL NOT publish either listener.

#### Scenario: Panel reaches the real node

- **WHEN** the panel calls the node's control endpoint
- **THEN** the real-provider agent in the node container answers over mTLS with the certificate issued for the node

#### Scenario: Node uses the host Incus socket

- **WHEN** the node container is up
- **THEN** the agent lists instances from the host Incus daemon and no Incus daemon runs inside the container

#### Scenario: Node WebUI is reachable from the host

- **WHEN** the host Incus daemon is running
- **THEN** its HTTPS API answers on the host loopback and `just node-webui` configures the host's WebUI remote

#### Scenario: Node internals are not published

- **WHEN** the node container is up
- **THEN** Wings, the host Incus HTTPS API, and the agent's control port are reachable only on the host's loopback, and the agent's data port is the only listener the node publishes

### Requirement: Wings runs against the shim in the container

The agent SHALL start the Wings fork inside the node container as a supervised child against the shim the agent serves, using the Wings binary built into the node image — so no Go toolchain exists at runtime and no hand-written Wings configuration is required.

#### Scenario: Wings boots against the shim

- **WHEN** the node container is up
- **THEN** the agent starts Wings, the fork fetches its server list from the shim, and it reports loading the configuration
