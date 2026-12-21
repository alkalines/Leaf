# Spec Delta

## MODIFIED Requirements

### Requirement: Node environment comes up through one command

Bringing the node runtime up SHALL be a single `just node-up` invocation that checks the host Incus and Docker sockets, builds the node images, starts the isolated node services, and waits for the real-provider agent to listen on port 7171, without any manual step inside a container. The invocation SHALL be idempotent: running it against an already-initialized node SHALL leave the host Incus instances and the node state untouched.

#### Scenario: Fresh host reaches a working node

- **WHEN** `just node-up` runs on a fresh Linux host with Docker access, host Incus configured, and no prior node services
- **THEN** the command completes successfully, the node services are running, and the agent answers on port 7171

#### Scenario: Re-running bring-up is safe

- **WHEN** `just node-up` runs a second time after a successful first run
- **THEN** it completes without recreating the pool, the network, or deleting any existing instance

### Requirement: Real-provider agent runs in the node container

The real-provider agent SHALL run as an unprivileged service from the agent binary built into the node image, with no host networking and no Docker or Incus socket. It SHALL reach host Incus and Docker through narrow executors over private IPC and reach Wings through the game executor. The node deployment SHALL run the agent, executors, and Wings as foreground processes logging to Docker and stop them together.

#### Scenario: Agent serves real providers from the container

- **WHEN** the node services are up
- **THEN** the agent serves the `agent.v1.NodeAgent` gRPC service with the real providers registered, and the panel connects over the required post-quantum transport

#### Scenario: Agent has no host authority

- **WHEN** the agent service is inspected
- **THEN** it has no host networking, no Docker or Incus socket, and no added capabilities

#### Scenario: Agent and Wings logs reach Docker

- **WHEN** the node services run and any process writes a log line
- **THEN** the line appears in the Docker log stream without a file redirect

#### Scenario: Stopping the container stops both processes

- **WHEN** the node deployment receives a stop signal
- **THEN** the entrypoint stops the agent, executors, and Wings and exits

### Requirement: Node is reachable from the panel and its Incus is reachable from the host

The node agent SHALL be reachable from the panel on its gRPC port over the bridge network. The node SHALL NOT run an Incus daemon; an Incus executor SHALL reach the host Incus daemon through its unix socket. The host's Incus HTTPS API SHALL remain reachable from the host for the WebUI.

#### Scenario: Panel reaches the real node

- **WHEN** the panel dials the node's agent port
- **THEN** the agent answers over the required post-quantum transport with the certificate issued for the node

#### Scenario: Node WebUI is reachable from the host

- **WHEN** the host Incus daemon is running
- **THEN** its HTTPS API answers on the host and `just node-webui` configures the WebUI

#### Scenario: Node uses the host Incus socket

- **WHEN** the node services are up
- **THEN** the Incus executor lists instances from the host Incus daemon and no Incus daemon runs inside the node

### Requirement: Missing capabilities degrade with a clear error

When the host cannot support part of the node runtime — no `/var/lib/incus/unix.socket` for Incus, no `/var/run/docker.sock` for Wings containers, no KVM for VMs, or no usable firewall executor — bring-up SHALL report exactly which capability is missing and what still works, rather than failing mid-way with an opaque daemon error.

#### Scenario: Host without KVM

- **WHEN** the node starts on a host whose KVM is absent
- **THEN** the node reports that virtual machines are unavailable and why, while containers and game servers keep working

#### Scenario: Nested Docker cannot start

- **WHEN** the host Docker socket is missing or unreachable
- **THEN** `just node-up` reports Docker as the missing capability and points at starting Docker on the host

#### Scenario: Missing host sockets

- **WHEN** the host Incus or Docker socket is absent
- **THEN** `just node-up` reports the missing socket and the host setup step instead of starting a half-working node

#### Scenario: Firewall executor unavailable

- **WHEN** the firewall executor cannot apply rules
- **THEN** the node reports the instance firewall unavailable with the reason while other operations keep working

## ADDED Requirements

### Requirement: Isolated node processes and executors

The node runtime SHALL run the network-facing agent unprivileged on a bridge network and SHALL place host authority in narrow executors: a firewall executor (host network namespace, `CAP_NET_ADMIN` only), an Incus executor (Incus socket only), a game executor (Wings), a Docker policy broker, and optional UPnP and host-facts services. The agent SHALL have no host network, no Docker or Incus socket, and no added capabilities.

#### Scenario: Agent runs unprivileged on a bridge

- **WHEN** the agent service is inspected
- **THEN** it runs without host networking, without added capabilities, and without daemon sockets

#### Scenario: Firewall executor has only network administration

- **WHEN** the firewall executor is inspected
- **THEN** it runs in the host network namespace with `CAP_NET_ADMIN` and no other capability

#### Scenario: Docker policy broker refuses disallowed operations

- **WHEN** a workload requests a privileged container, an arbitrary host mount, or a host namespace
- **THEN** the Docker policy broker refuses the request

#### Scenario: Incus executor holds only the Incus socket

- **WHEN** the Incus executor is inspected
- **THEN** it has the Incus unix socket and not the whole Incus state directory

### Requirement: Node configuration and state layout

The node SHALL keep its versioned configuration file at `/etc/leaf/config.yml` (overridable by environment) and its observed state under a state directory, with multiple data roots configured by the panel. The node SHALL restart on its last applied configuration when the panel is unavailable.

#### Scenario: Configuration path is fixed

- **WHEN** the node starts
- **THEN** it reads its configuration from the configured path and reports the applied revision

#### Scenario: State survives restart

- **WHEN** the node restarts
- **THEN** it reloads its last applied configuration and observed state from the state directory

#### Scenario: Panel offline at boot

- **WHEN** the panel is unreachable when the node starts
- **THEN** the node keeps running on its last applied configuration and reports the panel unreachable

### Requirement: Node listeners require a capability

QEMU VNC, RFB, and QMP SHALL bind loopback only; the Wings API and shim SHALL bind loopback or Unix sockets; UPnP SHALL not be a user path. The node SHALL expose VNC and SFTP to users only through endpoints that require a valid panel-issued capability and consult the panel for login and permissions. No unauthenticated user listener SHALL accept connections.

#### Scenario: QEMU VNC binds loopback

- **WHEN** a VM's VNC is configured
- **THEN** the QEMU VNC websocket and RFB and QMP sockets bind loopback only

#### Scenario: Wings and shim stay local

- **WHEN** Wings and the shim start
- **THEN** their endpoints bind loopback or a Unix socket and are not published

#### Scenario: Node VNC and SFTP endpoints require a capability

- **WHEN** a client connects to the node's VNC or SFTP endpoint
- **THEN** the node refuses the connection unless it carries a valid panel-issued capability

#### Scenario: No unauthenticated user listeners

- **WHEN** the node's listening sockets are inspected from outside the host
- **THEN** no VNC, SFTP, Wings, or shim listener accepts a connection without a valid panel-issued capability
