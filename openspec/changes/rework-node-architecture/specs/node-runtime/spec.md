# Spec Delta

## MODIFIED Requirements

### Requirement: Node environment comes up through one command

Bringing the node runtime up SHALL be a single `just node-up` invocation that checks the host Incus and Docker sockets, builds the node image, creates the container, and waits for the real-provider agent to listen on port 7171, without any manual step inside the container. The invocation SHALL be idempotent: running it against an already-initialized node SHALL leave the host Incus instances and the container untouched.

#### Scenario: Fresh host reaches a working node

- **WHEN** `just node-up` runs on a fresh Linux host with Docker access, host Incus configured, and no prior node container
- **THEN** the command completes successfully, the node container is running, and the agent answers on port 7171

#### Scenario: Re-running bring-up is safe

- **WHEN** `just node-up` runs a second time after a successful first run
- **THEN** it completes without recreating the pool, the network, or deleting any existing instance

### Requirement: Node reset returns the environment to a clean state

A `just node-clean` invocation SHALL stop and remove the node container while leaving host Incus instances and state intact, because Incus lives on the host and not in a container volume.

#### Scenario: Reset wipes node state

- **WHEN** `just node-clean` runs while the node container is up
- **THEN** the node container is removed and the host Incus instances remain untouched

### Requirement: Real-provider agent runs in the node container

The real-provider agent SHALL run inside the node container from the agent binary built into the node image, reach the host Incus daemon through the mounted unix socket, and reach Wings on loopback. The container entrypoint SHALL run the agent and Wings as foreground processes logging to Docker and stop both when the container stops.

#### Scenario: Agent serves real providers from the container

- **WHEN** the node container is up
- **THEN** the agent serves the `agent.v1.NodeAgent` gRPC service with the Incus and Wings providers registered, and the panel connects to it over mTLS

#### Scenario: Agent and Wings logs reach Docker

- **WHEN** the node container runs and either the agent or Wings writes a log line
- **THEN** the line appears in the node container's Docker log stream without a file redirect

#### Scenario: Stopping the container stops both processes

- **WHEN** the node container receives a stop signal
- **THEN** the entrypoint stops the agent and Wings and exits

### Requirement: Node is reachable from the panel and its Incus is reachable from the host

The node container SHALL be reachable from the panel as `node-1` on the agent gRPC port. The node container SHALL NOT run an Incus daemon; it SHALL mount the host's Incus unix socket and the agent SHALL talk to the host Incus through it. The host's Incus HTTPS API SHALL remain reachable from the host for the WebUI.

#### Scenario: Panel reaches the real node

- **WHEN** the panel container dials `node-1:7171`
- **THEN** the real-provider agent in the node container answers over mTLS with the certificate issued for `node-1`

#### Scenario: Node WebUI is reachable from the host

- **WHEN** the host Incus daemon is running
- **THEN** its HTTPS API answers on the host and `just node-webui` configures the WebUI

#### Scenario: Node uses the host Incus socket

- **WHEN** the node container is up
- **THEN** the agent lists instances from the host Incus daemon and no Incus daemon runs inside the container

### Requirement: Wings runs against the shim in the container

The node entrypoint SHALL run the Wings fork inside the node container against the shim the agent serves, using the Wings binary built into the node image — so no Go toolchain exists at runtime.

#### Scenario: Wings boots against the shim

- **WHEN** the node container is up and the real-provider agent (and its shim) is running
- **THEN** the fork boots, fetches its server list from the shim, and reports loading the configuration

### Requirement: Missing capabilities degrade with a clear error

When the host cannot support part of the node runtime — no `/var/lib/incus/unix.socket` for Incus, no `/var/run/docker.sock` for Wings containers, or no KVM for VMs — bring-up SHALL report exactly which capability is missing and what still works, rather than failing mid-way with an opaque daemon error.

#### Scenario: Host without KVM

- **WHEN** the node starts on a host whose KVM is absent
- **THEN** the node reports that virtual machines are unavailable and why, while containers and game servers keep working

#### Scenario: Nested Docker cannot start

- **WHEN** the host Docker socket is missing or unreachable
- **THEN** `just node-up` reports Docker as the missing capability and points at starting Docker on the host

#### Scenario: Missing host sockets

- **WHEN** the host Incus or Docker socket is absent
- **THEN** `just node-up` reports the missing socket and the host setup step instead of starting a half-working node

## ADDED Requirements

### Requirement: Per-instance private subnets

Every instance SHALL have a dedicated fixed private IPv4 `/24` derived from its kind and provider id: VMs use `10.100.0.0/16`, Incus containers `10.101.0.0/16`, and game containers `10.102.0.0/16`, with gateway `.1` and instance address `.2`. Public addresses SHALL NOT be configured on an instance interface.

#### Scenario: VM gets its own subnet

- **WHEN** a VM is created on an Incus node
- **THEN** it is attached to a per-instance Incus network whose subnet is derived from the VM provider id and whose gateway is `.1`, and the VM has private address `.2`

#### Scenario: Pelican container gets its own subnet

- **WHEN** a game server container is created by Wings
- **THEN** it runs on a Docker bridge dedicated to that server with the derived fixed subnet, gateway `.1`, and container address `.2`

#### Scenario: Subnet collision is refused

- **WHEN** a second instance derives the same private subnet as an existing instance on the node
- **THEN** registration fails with a validation error naming the colliding instance instead of sharing the subnet

### Requirement: Node firewall runtime

The node runtime SHALL provide the `nft` binary and the capabilities needed to manage the node's nftables instance firewall. When `nft` is missing or cannot be used, the agent SHALL report the instance firewall unavailable with the reason and keep other node operations working.

#### Scenario: Firewall available in the node container

- **WHEN** the node container is up
- **THEN** the agent can apply an nftables table for an instance and read it back

#### Scenario: Missing nft degrades clearly

- **WHEN** the host has no usable `nft`
- **THEN** the agent reports the instance firewall unavailable with the reason and other node operations still work
