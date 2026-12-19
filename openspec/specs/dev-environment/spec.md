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

### Requirement: `just dev` builds every image, starts the stack, and starts the frontend

`just dev` SHALL build every Docker image, start the backend dev stack with `just dev-up`, and then start the frontend dev server with `just web`, so the panel API answers on `127.0.0.1:8080` and Vite serves the panel on `http://localhost:5173`.

#### Scenario: One command builds, starts the stack, and serves the frontend

- **WHEN** `just dev` runs on a host with Docker access and Bun
- **THEN** every Docker image is built, the panel, agent and worker services are running from the built panel image, and Vite starts on `http://localhost:5173`
