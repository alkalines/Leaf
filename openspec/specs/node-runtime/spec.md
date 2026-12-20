# node-runtime Specification

## Purpose

The node environment — Incus, Docker for Wings, the Wings fork, and the real-provider agent — as an operable unit a developer or CI can bring up, use, reset, and tear down from any Linux host or WSL2 guest with nothing but Docker.

## Requirements

### Requirement: Node environment comes up through one command

Bringing the node runtime up SHALL be a single `just node-up` invocation that builds the node image, creates the container, and brings Incus, its `leaf` pool, the `incusbr0` network, the default profile, and the nested Docker daemon to a ready state, without any manual step inside the container. The invocation SHALL be idempotent: running it against an already-initialized node SHALL leave the existing pool, network, and instances untouched.

#### Scenario: Fresh host reaches a working node
- **WHEN** `just node-up` runs on a fresh Linux host with Docker access and no prior node container
- **THEN** the command completes successfully, the Incus daemon inside the container answers `incus storage list` with the `leaf` pool, and the nested Docker daemon answers `docker ps`

#### Scenario: Re-running bring-up is safe
- **WHEN** `just node-up` runs a second time after a successful first run
- **THEN** it completes without recreating the pool, the network, or deleting any existing instance

### Requirement: Node reset returns the environment to a clean state

A `just node-clean` invocation SHALL stop the node container, drop its state volumes, and leave the host ready for a fresh `just node-up`. Instances, the pool, and the network created inside the old container SHALL NOT survive the reset.

#### Scenario: Reset wipes node state
- **WHEN** a node container holds at least one Incus instance and `just node-clean` runs
- **THEN** the container and its volumes are gone, and the next `just node-up` starts from an empty Incus

### Requirement: Real-provider agent runs in the node container

The real-provider agent (`just agent-real`) SHALL run inside the node container from the agent binary built into the node image, and reach the container's own Incus socket and Wings, so the same command works on Linux and WSL2 with no host Incus installation. Its gRPC port SHALL be published so the panel can reach it from outside the container.

#### Scenario: Agent serves real providers from the container

- **WHEN** the node container is up and `just agent-real` runs
- **THEN** the agent serves the `agent.v1.NodeAgent` gRPC service with the Incus and Wings providers registered, and the panel connects to it over mTLS through the published port

### Requirement: Node is reachable from the panel and its Incus is reachable from the host

The node container SHALL be reachable from the panel on the compose network as `node-1` on the agent gRPC port, and its Incus HTTPS API SHALL be published on host loopback `127.0.0.1:18443` so the Incus WebUI can be pointed at the node container rather than the host daemon.

#### Scenario: Panel reaches the real node

- **WHEN** the panel container dials `node-1:7171`
- **THEN** the real-provider agent in the node container answers over mTLS with the certificate issued for `node-1`

#### Scenario: Node WebUI is reachable from the host

- **WHEN** the node container is up
- **THEN** the node's Incus HTTPS API answers on `127.0.0.1:18443` and the WebUI is served from it

### Requirement: Wings runs against the shim in the container

`just node-wings` SHALL run the Wings fork inside the node container as root, against the shim the agent serves, using the Wings binary built into the node image — so no Go toolchain exists at runtime.

#### Scenario: Wings boots against the shim

- **WHEN** the node container is up, the real-provider agent (and its shim) is running, and `just node-wings` runs
- **THEN** the fork boots, fetches its server list from the shim, and reports loading the configuration

### Requirement: Missing capabilities degrade with a clear error

When the host cannot support part of the node runtime — no `/dev/kvm` for VMs, or a kernel without the modules nested Docker needs — bring-up SHALL report exactly which capability is missing and what still works, rather than failing mid-way with an opaque daemon error.

#### Scenario: Host without KVM
- **WHEN** `just node-up` runs on a host whose `/dev/kvm` is absent
- **THEN** the node comes up for containers and game servers, and the command's output states that virtual machines are unavailable and why

#### Scenario: Nested Docker cannot start
- **WHEN** the container's Docker daemon fails to start because the host kernel lacks the support nesting needs
- **THEN** bring-up fails with a message naming the Docker daemon as the failing piece and pointing at the kernel requirement, not with an unrelated Incus or systemd error
