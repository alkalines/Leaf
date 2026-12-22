# Spec Delta

## ADDED Requirements

### Requirement: Node container starts only the agent

The node container entrypoint SHALL start the agent and nothing else. The agent SHALL start Wings and render its configuration, so no Wings configuration file is baked into the node image or the compose stack.

#### Scenario: One process in the node container

- **WHEN** the node container starts
- **THEN** the entrypoint starts the agent, and the agent starts Wings

#### Scenario: No baked Wings configuration

- **WHEN** the node image is built and the container starts
- **THEN** no Wings configuration file comes from the image or compose and Wings runs against the file the agent rendered

### Requirement: Node container sees the host root

The node container SHALL bind-mount the host root at `/host` once with shared propagation, so a new host filesystem mounted anywhere appears under `/host` without recreating the container. For each allowed storage parent the node configuration declares, the agent SHALL make that host absolute path resolve inside the node container to `/host/<parent>`.

#### Scenario: Host root mounted once with propagation

- **WHEN** the node container starts
- **THEN** the host root is mounted at `/host` read-write with shared propagation and a new host filesystem mounted at `/data` appears at `/host/data` without recreating the container

#### Scenario: New parent needs no compose change

- **WHEN** an administrator declares `/data` as an allowed storage parent
- **THEN** the agent makes `/data` resolve to `/host/data` inside the node container and the location works without editing `docker-compose.yml`

### Requirement: Node container drops capabilities and confines instances

The node container SHALL drop every capability and add back only `NET_ADMIN` and `NET_RAW`. It SHALL publish the agent's data port only when the node's data endpoint is direct; with a terminator or tunnel in front it SHALL publish no port. An instance SHALL only ever receive its own subdirectory of a location, never a parent or the host root.

#### Scenario: Capabilities dropped

- **WHEN** the node container starts
- **THEN** it holds only `NET_ADMIN` and `NET_RAW` and, in direct mode, the data port is its only published port


#### Scenario: No port published behind a tunnel

- **WHEN** the node's data endpoint has TLS mode external
- **THEN** the node container publishes no port and the agent's data listener binds loopback

#### Scenario: Instance sees only its own directory

- **WHEN** a game container starts from a location
- **THEN** its bind mount source is its own directory under the location and neither a parent nor `/host`

## MODIFIED Requirements

### Requirement: Real node dev stack runs on Incus

`just dev-real` SHALL start the dev stack against the real-provider node in the node container and wait until the panel reads `node-1` online from its status snapshot. `just dev` SHALL build every Docker image, start this real-node stack, and start the frontend dev server with `just web`.

#### Scenario: Real node is online when dev-real returns

- **WHEN** `just dev-real` completes against a host with Docker access and KVM
- **THEN** the `node-1` node reports status `online`, the mock node `agent` is offline, and creating a VM on `node-1` reaches the real-provider agent in the node container

#### Scenario: One command builds, starts the real stack, and serves the frontend

- **WHEN** `just dev` runs on a host with Docker access and Bun
- **THEN** every Docker image is built, the node runtime and real-provider agent are running, `node-1` is online, and Vite starts on `http://localhost:5173`

#### Scenario: Missing host Incus socket is reported

- **WHEN** `just node-up` runs on a host without `/var/lib/incus/unix.socket`
- **THEN** the command fails with the host setup command to run and does not start a node container that silently owns a different Incus

## REMOVED Requirements

### Requirement: Node Incus WebUI is reachable from the host

**Reason**: Incus runs on the host over its unix socket and the node container no longer publishes an Incus API; the agent is the only client.

**Migration**: Use the panel's node detail screen for node and pool state, and the host's own `incus` CLI or WebUI for operator access to Incus.
