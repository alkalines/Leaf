# Spec Delta

## MODIFIED Requirements

### Requirement: Dev stack runs prebuilt binaries

`just dev-up` SHALL start the mock dev stack with three containers — Postgres, the panel container running both the API and the job worker, and the mock agent — without compiling source inside any container. `just dev-real` SHALL start the real-node stack with Postgres, the panel container, and the isolated node services (agent, executors, and Wings), and `just dev` SHALL additionally run the Vite web server.

#### Scenario: Stack starts without compiling

- **WHEN** `just dev-up` runs against an already-built panel image
- **THEN** the panel, mock agent and Postgres containers start their binaries directly, the health route answers on `127.0.0.1:8080`, and no container invokes Cargo

#### Scenario: Migrations and certificates precede the services

- **WHEN** `just dev-up` runs on a clean database with no certificates
- **THEN** it applies the migrations and issues the development certificates before starting the panel and mock agent services

#### Scenario: Mock stack starts without compiling

- **WHEN** `just dev-up` runs against an already-built panel image
- **THEN** exactly three containers start (Postgres, panel, mock agent), the health route answers on `127.0.0.1:8080`, and the worker heartbeat runs inside the panel container

#### Scenario: Real stack has three containers plus the web server

- **WHEN** `just dev` runs on a host with Docker access and a host Incus socket
- **THEN** Postgres, the panel container, and the node services are running, the Vite dev server starts on `http://localhost:5173`, and no separate worker or mock-agent container is running

#### Scenario: Panel logs include the worker

- **WHEN** an operator runs `docker compose logs panel`
- **THEN** both API and worker log lines appear in the Docker log stream

#### Scenario: Node logs include the agent and Wings

- **WHEN** an operator runs `docker compose logs` for the node services
- **THEN** both agent and Wings log lines appear in the Docker log stream

### Requirement: Real node dev stack runs on Incus

`just dev-real` SHALL start the dev stack against the real-provider node and wait until the observed state reports `node-1` online. The node agent SHALL use a bridge network and reach host Incus and Docker through executors; it SHALL NOT mount the panel data directory or deployment CA. `just dev` SHALL build every Docker image, start this real-node stack, and start the frontend dev server with `just web`.

#### Scenario: Real node is online when dev-real returns

- **WHEN** `just dev-real` completes against a host with Docker access, host Incus, and KVM
- **THEN** the `node-1` node reports observed status online, the mock node `agent` is offline, and creating a VM on `node-1` reaches the host Incus daemon through the node's Incus executor

#### Scenario: One command builds, starts the real stack, and serves the frontend

- **WHEN** `just dev` runs on a host with Docker access, host Incus and Bun
- **THEN** every Docker image is built, the node services and panel are running, `node-1` is online, and Vite starts on `http://localhost:5173`

#### Scenario: Missing host Incus socket is reported

- **WHEN** `just node-up` runs on a host without `/var/lib/incus/unix.socket`
- **THEN** the command fails with the host setup command to run and does not start a node that silently owns a different Incus

## ADDED Requirements

### Requirement: Node runtime mounts no panel data

The node deployment SHALL mount only its own certificate/key, public trust material, config, state directory, and required host paths. It SHALL NOT mount the panel data directory, the deployment CA private key, or other nodes' PKI material.

#### Scenario: Panel data directory is absent

- **WHEN** the node services' mounts are inspected
- **THEN** no panel data directory is mounted

#### Scenario: Deployment CA private key is absent

- **WHEN** the node services' mounts and environment are inspected
- **THEN** no deployment CA private key is present

#### Scenario: Only the node's own identity is mounted

- **WHEN** the node services start
- **THEN** they receive their own certificate and key plus public trust material

### Requirement: Node services have isolated networks and privileges

The agent SHALL run on a bridge network without host networking or capabilities. Only the firewall executor SHALL use host networking with `CAP_NET_ADMIN`, and the host-facts and UPnP services SHALL be separate processes.

#### Scenario: Agent runs on a bridge

- **WHEN** the agent container is inspected
- **THEN** it has no host networking and no added capabilities

#### Scenario: Firewall executor has host networking only for firewall work

- **WHEN** the firewall executor is inspected
- **THEN** it has host networking and `CAP_NET_ADMIN` only

#### Scenario: Daemon sockets are not in the agent

- **WHEN** the agent container is inspected
- **THEN** it mounts neither the Docker socket nor the Incus socket
