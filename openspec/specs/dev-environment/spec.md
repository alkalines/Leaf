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

`just dev-up` SHALL start the dev stack from the built panel image: Postgres, migrations, the development certificates when missing, the panel API, the mock agent and the job worker, and SHALL NOT compile source inside any container. Starting a container SHALL run its already-built binary. `just dev-up` SHALL reconcile the mock node `agent` record so it points at the compose agent on port `7171`, and SHALL wait until the worker heartbeat reports that node online.

#### Scenario: Stack starts without compiling

- **WHEN** `just dev-up` runs against an already-built panel image
- **THEN** the panel, agent and worker containers start their binaries directly, the health route answers on `127.0.0.1:8080`, and no container invokes Cargo

#### Scenario: Migrations and certificates precede the services

- **WHEN** `just dev-up` runs on a clean database with no certificates
- **THEN** it applies the migrations and issues the development certificates before starting the panel, agent and worker services

#### Scenario: Stale mock node record is repaired

- **WHEN** `just dev-up` runs against a database where the `agent` node points at a loopback address or another hostname
- **THEN** the seed updates the record to hostname `agent` on port `7171`, and the worker heartbeat brings the node online

#### Scenario: Mock node is online when dev-up returns

- **WHEN** `just dev-up` completes against the running stack
- **THEN** the `agent` node reports status `online`

### Requirement: `just dev` builds every image, starts the stack, and starts the frontend

`just dev` SHALL build every Docker image, start the backend dev stack with `just dev-up`, and then start the frontend dev server with `just web`, so the panel API answers on `127.0.0.1:8080` and Vite serves the panel on `http://localhost:5173`.

#### Scenario: One command builds, starts the stack, and serves the frontend

- **WHEN** `just dev` runs on a host with Docker access and Bun
- **THEN** every Docker image is built, the panel, agent and worker services are running from the built panel image, the `agent` node is online, and Vite starts on `http://localhost:5173`

### Requirement: Database tests run in a dedicated database

`just test-db` SHALL run the database-backed suites against a dedicated `leaf_test` database on the dev Postgres, creating and migrating it when needed, so the suites never share the dev stack's `leaf` database or race with its services.

#### Scenario: Database tests run while the dev stack is up

- **WHEN** `just test-db` runs while `just dev` services are using the `leaf` database
- **THEN** the tests run in `leaf_test` without locking or clearing the dev stack's tables, and the dev stack's node stays online

#### Scenario: Fresh test database is prepared

- **WHEN** `just test-db` runs and the `leaf_test` database does not exist
- **THEN** it creates `leaf_test` on the dev Postgres, applies the migrations to it, and runs the suites
