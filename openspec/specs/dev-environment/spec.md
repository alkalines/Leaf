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

### Requirement: Live-reload development stack

`just dev` SHALL start one attached compose stack with Postgres, a one-shot preparation service, the API, the job worker, and the Vite web server, and stopping the command SHALL stop the stack. Every service's log stream SHALL be prefixed with its service name in the same terminal. The API and worker SHALL run from the bind-mounted working tree inside the backend toolchain container and restart on backend source changes without rebuilding a Docker image.

#### Scenario: One command starts the development stack

- **WHEN** `just dev` runs on a host with Docker access
- **THEN** Postgres, the preparation service, the API, the worker, and the web server start in one attached stack, their logs carry distinct service prefixes, and the API answers on `127.0.0.1:8080` after the preparation service completes

#### Scenario: Backend edit restarts without an image build

- **WHEN** a backend source file changes while `just dev` is running
- **THEN** the affected API or worker process rebuilds from the bind-mounted working tree and restarts, and no Docker image is rebuilt

### Requirement: Development preparation and web proxy

The preparation service SHALL apply migrations and issue the panel's development CA and identity when missing before the API and worker start. The web server SHALL listen on `http://localhost:5173` and proxy `/api` to the API service.

#### Scenario: Migrations and certificates precede the services

- **WHEN** `just dev` runs on a clean database with no development certificates
- **THEN** the preparation service applies migrations and creates the panel's development CA and client certificate before the API and worker start

#### Scenario: Web server proxies the API

- **WHEN** the browser requests `/api` from the Vite dev server started by `just dev`
- **THEN** the request is proxied to the compose API service and the panel answers

### Requirement: Node is optional in the development stack

`just dev` SHALL start the real node container only when `data/node-config.yml` exists and the host Incus and Docker sockets are available. When the node configuration is missing or a host socket is unavailable, `just dev` SHALL start Postgres, the preparation service, the API, the worker, and the web server and print how to create the node or run the host setup, without failing the stack.

#### Scenario: First boot without a node configuration

- **WHEN** `just dev` runs and `data/node-config.yml` does not exist
- **THEN** Postgres, the preparation service, the API, the worker, and the web server start, the command prints how to create the node and save `data/node-config.yml`, and the missing node does not fail the stack

#### Scenario: Node starts with its configuration and host sockets

- **WHEN** `just dev` runs with `data/node-config.yml` and both host sockets present
- **THEN** the node container starts in the same stack and its agent enrolls and fetches its configuration

### Requirement: Explicit node start checks its prerequisites

`just node-up` SHALL start the real-provider node container only when `data/node-config.yml` and the host sockets exist, and SHALL report the missing file or socket otherwise.

#### Scenario: Missing host socket is reported

- **WHEN** `just node-up` runs on a host without `/var/lib/incus/unix.socket`
- **THEN** the command fails with the host setup command to run and does not start a node container that silently owns a different Incus

### Requirement: Mock stack remains available

`just dev-up` SHALL start the mock stack from the prebuilt panel image with Postgres and the panel container running both the API and the worker, without compiling source inside any container, and without requiring the node container. Starting the mock agent SHALL require `data/agent-config.yml` from a node the administrator created; `just agent-up` SHALL report the panel step and file path when it is missing. The panel container SHALL forward both API and worker log lines to Docker.

#### Scenario: Mock stack starts independently

- **WHEN** `just dev-up` runs
- **THEN** Postgres and the panel start without requiring the node container

#### Scenario: Mock stack starts without compiling

- **WHEN** `just dev-up` runs against an already-built panel image
- **THEN** Postgres and the panel container start, the health route answers on `127.0.0.1:8080`, and no container invokes Cargo

#### Scenario: Panel logs include the worker

- **WHEN** an operator runs `docker compose logs panel`
- **THEN** both API and worker log lines appear in the Docker log stream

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

The node container entrypoint SHALL start the agent and nothing else. The agent SHALL start Wings and render its configuration, so no Wings configuration file is baked into the node image or the compose stack. The container SHALL mount the shared data directory and read `data/node-config.yml` through `AGENT_CONFIG_PATH`. The node container SHALL forward the agent and Wings log lines to Docker.

#### Scenario: One process in the node container

- **WHEN** the node container starts
- **THEN** the entrypoint starts the agent, and the agent starts Wings

#### Scenario: No baked Wings configuration

- **WHEN** the node image is built and the container starts
- **THEN** no Wings configuration file comes from the image or compose and Wings runs against the file the agent rendered

#### Scenario: Node configuration comes from the panel file

- **WHEN** the node container starts
- **THEN** the agent reads the node identity, token pair, panel URL, and CA from `data/node-config.yml`

#### Scenario: Node logs include the agent and Wings

- **WHEN** an operator runs `docker compose logs node`
- **THEN** both agent and Wings log lines appear in the Docker log stream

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
