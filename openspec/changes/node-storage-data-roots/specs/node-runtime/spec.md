## MODIFIED Requirements

### Requirement: Wings runs against the shim in the container

The node entrypoint SHALL run the Wings fork inside the node container against the shim the agent serves, using the Wings binary built into the node image — so no Go toolchain exists at runtime. Wings' data, backup, archive, temp, log, passwd, and machine-id paths SHALL come from the node's applied data roots, and Wings SHALL restart when the rendered configuration changes.

#### Scenario: Wings boots against the shim

- **WHEN** the node container is up and the real-provider agent (and its shim) is running
- **THEN** the fork boots, fetches its server list from the shim, and reports loading the configuration

#### Scenario: Wings paths come from the applied data roots

- **WHEN** the node applies data roots under its storage path
- **THEN** Wings' server data, backup, archive, temp, log, passwd, and machine-id paths are inside those roots and no path points at a fixed host directory

#### Scenario: Wings restarts on a data root change

- **WHEN** the applied data roots change
- **THEN** Wings is restarted with the new rendered configuration and keeps running on the previous paths until then

### Requirement: Isolated node processes and executors

The node runtime SHALL run the network-facing agent unprivileged on a bridge network and SHALL place host authority in narrow executors: a firewall executor (host network namespace, `CAP_NET_ADMIN` only), an Incus executor (Incus socket only), a game executor (Wings), a Docker policy broker, and optional UPnP and host-facts services. The agent SHALL have no host network, no Docker or Incus socket, and no added capabilities.

#### Scenario: Agent runs unprivileged on a bridge

- **WHEN** the agent service is inspected
- **THEN** it runs without host networking, without added capabilities, and without daemon sockets

#### Scenario: Agent and Wings share the credential owner

- **WHEN** the agent and Wings services are inspected
- **THEN** they run as the same unprivileged uid, so the `0600` node-local credential file both read is owned by that uid

#### Scenario: Firewall executor has only network administration

- **WHEN** the firewall executor is inspected
- **THEN** it runs in the host network namespace with `CAP_NET_ADMIN` and no other capability

#### Scenario: Docker policy broker refuses disallowed operations

- **WHEN** a workload requests a privileged container, an arbitrary host mount, or a host namespace
- **THEN** the Docker policy broker refuses the request

#### Scenario: Incus executor holds only the Incus socket

- **WHEN** the Incus executor is inspected
- **THEN** it has the Incus unix socket and not the whole Incus state directory

### Requirement: Node environment comes up through one command

Bringing the node runtime up SHALL be a single `just node-up` invocation that checks the host Incus and Docker sockets, builds the node images, starts the isolated node services, and waits for the real-provider agent on port 7171. The invocation SHALL read the node's storage path from the panel and export it, and SHALL NOT create or chown per-purpose host directories. The invocation SHALL be idempotent.

#### Scenario: Fresh host reaches a working node

- **WHEN** `just node-up` runs on a fresh Linux host with Docker access, host Incus configured, and no prior node services
- **THEN** the command completes successfully, the node services are running, and the agent answers on port 7171

#### Scenario: Re-running bring-up is safe

- **WHEN** `just node-up` runs a second time after a successful first run
- **THEN** it completes without recreating the pool, the network, or deleting any existing instance

#### Scenario: Storage path not writable by the node

- **WHEN** the node storage path is missing or not writable by the node data user
- **THEN** `just node-up` names the storage path and the one-time setup step instead of starting a half-working node

#### Scenario: Storage path mounted from the panel

- **WHEN** the panel defines the node's storage path and `just node-up` starts the node services
- **THEN** every node service that touches node data mounts that host path at the same absolute path

## ADDED Requirements

### Requirement: Executor roots follow the applied data roots

The Docker policy broker's allowed workload roots and the game executor's data and workload roots SHALL come from the node's applied data roots rather than from fixed deployment values.

#### Scenario: Broker and game executor follow the applied data roots

- **WHEN** the node applies data roots under its storage path
- **THEN** the Docker policy broker accepts mounts only under those roots and the game executor uses them for its data and workload roots

#### Scenario: Broker without a policy refuses mounts

- **WHEN** the node has not published allowed roots to the Docker policy broker
- **THEN** the broker refuses every workload mount and reports the missing policy

### Requirement: Node storage path mounts at the same absolute path

Every node service that touches node data SHALL mount the node storage path at the same absolute path the host uses, so the host Docker daemon resolves every game-container bind source and the host Incus daemon sees the same directory.

#### Scenario: Storage path is identical inside and outside the node services

- **WHEN** the node services that touch node data are inspected
- **THEN** each mounts the node storage path at the same absolute path the host uses
