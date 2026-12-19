# Spec Delta

## MODIFIED Requirements

### Requirement: Real-provider agent runs in the node container

The real-provider agent (`just agent-real`) SHALL run inside the node container from the agent binary built into the node image, and reach the container's own Incus socket and Wings, so the same command works on Linux and WSL2 with no host Incus installation. Its gRPC port SHALL be published so the panel can reach it from outside the container.

#### Scenario: Agent serves real providers from the container

- **WHEN** the node container is up and `just agent-real` runs
- **THEN** the agent serves the `agent.v1.NodeAgent` gRPC service with the Incus and Wings providers registered, and the panel connects to it over mTLS through the published port

### Requirement: Wings runs against the shim in the container

`just node-wings` SHALL run the Wings fork inside the node container as root, against the shim the agent serves, using the Wings binary built into the node image — so no Go toolchain exists at runtime.

#### Scenario: Wings boots against the shim

- **WHEN** the node container is up, the real-provider agent (and its shim) is running, and `just node-wings` runs
- **THEN** the fork boots, fetches its server list from the shim, and reports loading the configuration
