# node-runtime Specification

## Purpose

The node environment — Incus, Docker for Wings, the Wings fork, and the real-provider agent — as an operable unit a developer or CI can bring up, use, reset, and tear down from any Linux host or WSL2 guest with nothing but Docker.

## Requirements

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

### Requirement: Per-instance private IPv6 networks

Every instance SHALL own a fixed private IPv6 `/64` derived from its kind and provider id, alongside its private IPv4 `/24`, with gateway `::1` and instance address `::2`. Incus bridges and Wings Docker bridges SHALL be created with that private IPv6 subnet and IPv6 NAT disabled so public IPv6 addresses never appear on instance interfaces.

#### Scenario: Incus bridge carries the private IPv6 subnet
- **WHEN** the agent creates an Incus instance
- **THEN** its per-instance bridge is configured with the derived private IPv6 gateway and `/64`, IPv6 NAT disabled, and a DHCPv6 range pinned to the instance address

#### Scenario: Docker bridge carries the private IPv6 subnet
- **WHEN** the agent creates a game container bridge
- **THEN** Docker creates the bridge with the derived private IPv6 subnet and gateway

#### Scenario: Private IPv6 collides like IPv4
- **WHEN** two instances derive the same private subnet
- **THEN** the node firewall refuses the second registration with a validation error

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

### Requirement: Incus idempotent instance deletion

Deleting an Incus instance on the node SHALL treat an already-absent instance as deleted and still remove its per-instance network and firewall state. A running instance SHALL be force-stopped before deletion. Genuine Incus transport or refusal errors SHALL still fail.

#### Scenario: Missing instance still removes the network

- **WHEN** the panel deletes an Incus instance whose instance record is already gone from Incus
- **THEN** the node treats the instance as deleted and still removes its per-instance network when present

#### Scenario: Running instance is force-stopped

- **WHEN** the panel deletes a running Incus instance
- **THEN** the node force-stops it before deleting it

#### Scenario: Firewall state cleared

- **WHEN** the panel deletes an Incus instance that has firewall state on the node
- **THEN** the node removes that instance's firewall state even when the instance was already absent

### Requirement: Incus curated OS image catalog

The node SHALL expose the Linux Containers curated OS image catalog filtered to the node architecture, fetching `https://images.linuxcontainers.org/streams/v1/images.json`. Each entry SHALL carry the shortest canonical alias, distribution, release, variant, architecture, and VM and container support; entries SHALL be sorted by distribution, release, variant, and alias and deduplicated by alias.

#### Scenario: Catalog filtered to node architecture

- **WHEN** the node builds the catalog for its Incus-reported architecture
- **THEN** only entries for that architecture appear

#### Scenario: Host architecture fallback

- **WHEN** Incus does not report an architecture
- **THEN** the node filters the catalog to the host architecture

#### Scenario: Canonical alias and support flags

- **WHEN** a catalog product lists several aliases and latest-version image types
- **THEN** the entry carries the shortest trimmed alias and marks VM support when a disk VM image exists and container support when a rootfs or squashfs image exists

#### Scenario: Catalog unavailable

- **WHEN** the node cannot fetch or parse the curated catalog
- **THEN** the catalog request fails as unavailable with the reason

### Requirement: Incus image pulls for local templates

The node SHALL honor the media download `source_kind` (`url`, `file`, or `incus`). For an `all_nodes` Incus-sourced template, the Incus provider SHALL pull the image alias through an Incus image-source request instead of an HTTP download, creating the image under the template name and reporting progress and completion; `dynamic` templates SHALL NOT be downloaded to nodes. `url` and `file` sources SHALL keep the existing download path.

#### Scenario: Incus image alias pulled through the image source

- **WHEN** the panel requests a media download with `source_kind` `incus`, the template name, and an image alias
- **THEN** the Incus provider submits an image-source pull for that alias and reports progress and completion

#### Scenario: URL download keeps working

- **WHEN** the panel requests a media download with `source_kind` `url` and a URL
- **THEN** the node fetches the URL and reports progress and completion

#### Scenario: Dynamic template skips the node download

- **WHEN** an administrator creates a dynamic Incus template
- **THEN** no media download request reaches the node

### Requirement: Incus instances from dynamic templates

The node SHALL create an Incus instance from a dynamic template by resolving the server image `images:<alias>` through the Incus simplestreams image source so Incus pulls the image on demand, without requiring a prior template download on the node. When the image source cannot be reached or the pull fails, instance creation SHALL fail with the Incus error.

#### Scenario: Dynamic template instance pulls from images remote

- **WHEN** the panel asks the node to create an Incus instance with image `images:<alias>`
- **THEN** the Incus create request uses the simplestreams image source for that alias and no local template download is required

#### Scenario: Dynamic pull failure surfaces the node error

- **WHEN** the image source is unreachable or the image pull fails during instance creation
- **THEN** the create fails and the node returns the Incus error
