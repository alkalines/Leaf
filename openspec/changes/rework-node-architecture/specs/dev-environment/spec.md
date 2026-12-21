# Spec Delta

## MODIFIED Requirements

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

### Requirement: Real node dev stack runs on Incus

`just dev-real` SHALL start the dev stack against the real-provider node in the node container and wait until the worker heartbeat reports `node-1` online. The node container SHALL use the host's Incus daemon through the mounted unix socket and the host's Docker daemon through the mounted Docker socket. `just dev` SHALL build every Docker image, start this real-node stack, and start the frontend dev server with `just web`.

#### Scenario: Real node is online when dev-real returns

- **WHEN** `just dev-real` completes against a host with Docker access, host Incus, and KVM
- **THEN** the `node-1` node reports status `online`, the mock node `agent` is offline, and creating a VM on `node-1` reaches the host Incus daemon through the node container's mounted socket

#### Scenario: One command builds, starts the real stack, and serves the frontend

- **WHEN** `just dev` runs on a host with Docker access, host Incus and Bun
- **THEN** every Docker image is built, the node container and panel are running, `node-1` is online, and Vite starts on `http://localhost:5173`

#### Scenario: Missing host Incus socket is reported

- **WHEN** `just node-up` runs on a host without `/var/lib/incus/unix.socket`
- **THEN** the command fails with the host setup command to run and does not start a node container that silently owns a different Incus
