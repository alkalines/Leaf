# dev-environment Specification

## Purpose

The local Docker development workflow: images built from source inside Docker, a dev stack that runs prebuilt binaries, and the commands that build the images and start the frontend.

## Requirements

### Requirement: Images build from source inside Docker

`just build-images` SHALL build every Docker image the repository defines — the backend toolchain, the panel runtime image and the node runtime image — with multi-stage Docker builds that compile the binaries inside the build. Each runtime image SHALL contain the compiled binaries and only the dependencies needed to run them, with no Rust or Go toolchain and no source tree. The node runtime image SHALL NOT contain an Incus daemon, QEMU, systemd, or a nested Docker daemon.

#### Scenario: Build compiles inside Docker

- **WHEN** `just build-images` runs on a host with Docker access
- **THEN** the Rust binaries and the Wings fork are compiled in build stages, and the resulting panel image contains `leaf-api`, `leaf-agent`, `leaf-worker` and `db-migration` without the Rust toolchain

#### Scenario: Panel runtime image stays minimal

- **WHEN** the panel image is inspected after a build
- **THEN** it contains the compiled binaries and their runtime libraries, and no compiler, package manager, Cargo cache or backend source

#### Scenario: Node image carries no virtualization daemon

- **WHEN** the node image is inspected after a build
- **THEN** it contains the agent, Wings, nftables tooling, and the Docker CLI, and no Incus daemon, QEMU, systemd, or nested Docker daemon

### Requirement: Dev stack runs prebuilt binaries

`just dev-up` SHALL start the mock dev stack with three containers — Postgres, the panel container running both the API and the job worker, and the mock agent — without compiling source inside any container. `just dev-real` SHALL start the real-node stack with three containers — Postgres, the panel container running both the API and the job worker, and the node container — and `just dev` SHALL additionally run the Vite web server.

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
- **THEN** Postgres, the panel container, and the node container are running, the Vite dev server starts on `http://localhost:5173`, and no separate worker or mock-agent container is running

#### Scenario: Panel logs include the worker

- **WHEN** an operator runs `docker compose logs panel`
- **THEN** both API and worker log lines appear in the Docker log stream

#### Scenario: Node logs include the agent and Wings

- **WHEN** an operator runs `docker compose logs node`
- **THEN** both agent and Wings log lines appear in the Docker log stream

### Requirement: Mock node is ready to host a server

Before starting the services, `just dev-up` SHALL reconcile the mock node `agent` record so it points at the compose agent on port `7171` and SHALL seed free port allocations on that node, so a server can be created without adding an allocation by hand. `just dev-up` SHALL wait until the worker heartbeat reports that node online.

#### Scenario: Stale mock node record is repaired

- **WHEN** `just dev-up` runs against a database where the `agent` node points at a loopback address or another hostname
- **THEN** the seed updates the record to hostname `agent` on port `7171` before the services start, and the worker heartbeat brings the node online

#### Scenario: Mock node is online when dev-up returns

- **WHEN** `just dev-up` completes against the running stack
- **THEN** the `agent` node reports status `online`

#### Scenario: Mock node has free allocations when dev-up returns

- **WHEN** `just dev-up` completes, on a clean database or one left by an earlier run
- **THEN** the `agent` node has at least one free port allocation, so creating a VM or container succeeds without adding an allocation by hand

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

### Requirement: Mock stack remains available

`just dev-up` SHALL start the mock stack without requiring the node container.

#### Scenario: Mock stack starts independently

- **WHEN** `just dev-up` runs
- **THEN** the mock agent and mock node `agent` start without requiring the node container

### Requirement: Database tests run in a dedicated database

`just test-db` SHALL run the database-backed suites against a dedicated `leaf_test` database on the dev Postgres, creating and migrating it when needed, so the suites never share the dev stack's `leaf` database or race with its services.

#### Scenario: Database tests run while the dev stack is up

- **WHEN** `just test-db` runs while the dev stack services are using the `leaf` database
- **THEN** the tests run in `leaf_test` without locking or clearing the dev stack's tables, and the dev stack's node stays online

#### Scenario: Fresh test database is prepared

- **WHEN** `just test-db` runs and the `leaf_test` database does not exist
- **THEN** it creates `leaf_test` on the dev Postgres, applies the migrations to it, and runs the suites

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
