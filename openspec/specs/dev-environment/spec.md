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

`just dev-up` SHALL start the mock dev stack with Postgres and the panel container running both the API and the job worker, without compiling source inside any container. `just dev-real` SHALL start the real-node stack with Postgres and the panel container, and `just dev` SHALL additionally run the Vite web server. The mock and real node containers SHALL start only after an administrator creates the node in the panel and saves the generated `config.yml` to the node configuration path.

#### Scenario: Stack starts without compiling

- **WHEN** `just dev-up` runs against an already-built panel image
- **THEN** the panel and Postgres containers start their binaries directly, the health route answers on `127.0.0.1:8080`, and no container invokes Cargo

#### Scenario: Migrations and certificates precede the services

- **WHEN** `just dev-up` runs on a clean database with no certificates
- **THEN** it applies the migrations and creates the panel's development CA and client certificate before starting the panel services

#### Scenario: Mock stack starts without compiling

- **WHEN** `just dev-up` runs against an already-built panel image
- **THEN** Postgres and the panel container start, the health route answers on `127.0.0.1:8080`, and the worker heartbeat runs inside the panel container

#### Scenario: Real stack has three containers plus the web server

- **WHEN** `just dev` runs on a host with Docker access and a host Incus socket
- **THEN** Postgres and the panel container are running, the Vite dev server starts on `http://localhost:5173`, and the node container starts only after its `config.yml` exists

#### Scenario: Panel logs include the worker

- **WHEN** an operator runs `docker compose logs panel`
- **THEN** both API and worker log lines appear in the Docker log stream

#### Scenario: Node logs include the agent and Wings

- **WHEN** an operator runs `docker compose logs node`
- **THEN** both agent and Wings log lines appear in the Docker log stream

### Requirement: Real node dev stack runs on Incus

`just dev-real` SHALL start Postgres and the panel container and SHALL NOT seed a node or allocations. `just node-up` SHALL start the real-provider node container only when `data/node-config.yml` exists, and SHALL report the panel step and file path when it does not. `just dev` SHALL build every Docker image, start the panel and Vite, and let the administrator register a node and save its `config.yml` before starting the node.

#### Scenario: Real node is online when dev-real returns

- **WHEN** an administrator creates a node in the panel, saves its `config.yml` to `data/node-config.yml`, and runs `just node-up`
- **THEN** the node container starts, the agent enrolls and fetches its configuration, and the panel reads the node online

#### Scenario: One command builds, starts the real stack, and serves the frontend

- **WHEN** `just dev` runs on a host with Docker access and Bun
- **THEN** every Docker image is built, Postgres and the panel are running, Vite starts on `http://localhost:5173`, and the panel has no nodes until an administrator creates one

#### Scenario: Missing host Incus socket is reported

- **WHEN** `just node-up` runs on a host without `/var/lib/incus/unix.socket`
- **THEN** the command fails with the host setup command to run and does not start a node container that silently owns a different Incus

### Requirement: Mock stack remains available

`just dev-up` SHALL start the mock stack without requiring the node container. Starting the mock agent SHALL require `data/agent-config.yml` from a node the administrator created; `just dev-up` SHALL report the panel step and file path when it is missing.

#### Scenario: Mock stack starts independently

- **WHEN** `just dev-up` runs
- **THEN** Postgres and the panel start without requiring the node container

#### Scenario: Mock agent starts after its configuration exists

- **WHEN** an administrator creates the mock node in the panel, saves its `config.yml` to `data/agent-config.yml`, and runs `just agent-up`
- **THEN** the mock agent enrolls and the panel reads the node online

### Requirement: Database tests run in a dedicated database

`just test-db` SHALL run the database-backed suites against a dedicated `leaf_test` database on the dev Postgres, creating and migrating it when needed, so the suites never share the dev stack's `leaf` database or race with its services. `just e2e` SHALL run the API and browser suites against a dedicated `leaf_e2e` database and SHALL NOT drop, migrate, or write fixtures into the dev stack's `leaf` database.

#### Scenario: Database tests run while the dev stack is up

- **WHEN** `just test-db` runs while the dev stack services are using the `leaf` database
- **THEN** the tests run in `leaf_test` without locking or clearing the dev stack's tables, and the dev stack's node stays online

#### Scenario: Fresh test database is prepared

- **WHEN** `just test-db` runs and the `leaf_test` database does not exist
- **THEN** it creates `leaf_test` on the dev Postgres, applies the migrations to it, and runs the suites

#### Scenario: E2E leaves the dev database untouched

- **WHEN** `just e2e` runs while the dev stack is using `leaf`
- **THEN** the suites create, migrate, and use `leaf_e2e`, and the dev database's nodes, IP groups, storage pools, and allocations are unchanged

### Requirement: Node container starts only the agent

The node container entrypoint SHALL start the agent and nothing else. The agent SHALL start Wings and render its configuration, so no Wings configuration file is baked into the node image or the compose stack. The container SHALL mount the shared data directory and read `data/node-config.yml` through `AGENT_CONFIG_PATH`.

#### Scenario: One process in the node container

- **WHEN** the node container starts
- **THEN** the entrypoint starts the agent, and the agent starts Wings

#### Scenario: No baked Wings configuration

- **WHEN** the node image is built and the container starts
- **THEN** no Wings configuration file comes from the image or compose and Wings runs against the file the agent rendered

#### Scenario: Node configuration comes from the panel file

- **WHEN** the node container starts
- **THEN** the agent reads the node identity, token pair, panel URL, and CA from `data/node-config.yml`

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
