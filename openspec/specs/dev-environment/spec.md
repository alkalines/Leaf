# dev-environment Specification

## Purpose

The local Docker development workflow: images built from source inside Docker, a dev stack that runs prebuilt binaries, and the commands that build the images and start the frontend.

## Requirements

### Requirement: Images build from source inside Docker

`just build-images` SHALL build every Docker image the repository defines — the backend toolchain, the panel runtime image and the node runtime image — with multi-stage Docker builds that compile the binaries inside the build. Each runtime image SHALL contain the compiled binaries and only the dependencies needed to run them, with no Rust or Go toolchain and no source tree.

#### Scenario: Build compiles inside Docker

- **WHEN** `just build-images` runs on a host with Docker access
- **THEN** the Rust binaries and the Wings fork are compiled in build stages, and the resulting panel image contains `leaf-api`, `leaf-agent`, `leaf-worker` and `db-migration` without the Rust toolchain

#### Scenario: Panel runtime image stays minimal

- **WHEN** the panel image is inspected after a build
- **THEN** it contains the compiled binaries and their runtime libraries, and no compiler, package manager, Cargo cache or backend source

### Requirement: Dev stack runs prebuilt binaries

`just dev-up` SHALL start the dev stack from the built panel image: Postgres, migrations, the development certificates when missing, the panel API, the mock agent and the job worker, and SHALL NOT compile source inside any container. Starting a container SHALL run its already-built binary.

#### Scenario: Stack starts without compiling

- **WHEN** `just dev-up` runs against an already-built panel image
- **THEN** the panel, agent and worker containers start their binaries directly, the health route answers on `127.0.0.1:8080`, and no container invokes Cargo

#### Scenario: Migrations and certificates precede the services

- **WHEN** `just dev-up` runs on a clean database with no certificates
- **THEN** it applies the migrations and issues the development certificates before starting the panel, agent and worker services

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

`just dev-real` SHALL start the dev stack against the real-provider node in the node container and wait until the worker heartbeat reports `node-1` online. `just dev` SHALL build every Docker image, start this real-node stack, and start the frontend dev server with `just web`.

#### Scenario: Real node is online when dev-real returns

- **WHEN** `just dev-real` completes against a host with Docker access and KVM
- **THEN** the `node-1` node reports status `online`, the mock node `agent` is offline, and creating a VM on `node-1` reaches the real-provider agent in the node container

#### Scenario: One command builds, starts the real stack, and serves the frontend

- **WHEN** `just dev` runs on a host with Docker access and Bun
- **THEN** every Docker image is built, the node runtime and real-provider agent are running, `node-1` is online, and Vite starts on `http://localhost:5173`

### Requirement: Node Incus WebUI is reachable from the host

The node container's Incus HTTPS API SHALL be reachable on host loopback `127.0.0.1:18443`, and `just node-webui` SHALL configure it as the host's `leaf-node` Incus remote and print how to open its WebUI.

#### Scenario: Node Incus WebUI is reachable from the host

- **WHEN** the node container is up and `just node-webui` runs
- **THEN** the node's Incus HTTPS API answers on `127.0.0.1:18443`, the host's `leaf-node` remote points at it, and the output names the `incus webui` command for `leaf-node:`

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
