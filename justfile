# justfile — root of the monorepo. Every recipe is run from here.
#
# Cargo commands run in the `backend` container (docker/backend.Dockerfile):
# pinned nightly with Cranelift, mold, protoc, cargo-nextest and cargo-hakari.
# The repository is bind-mounted and the cargo-cache volume keeps CARGO_HOME and
# target/ between runs. Run `just build-toolchain` once first.
# Runbook: docs/agents/environment.md

backend := "backend"
frontend := "frontend"

# Compile, lint and test: no services needed, so compose starts none.
cargo-run := "docker compose run --rm -T --no-deps backend cargo"
# Commands that talk to Postgres: let compose bring the database up.
cargo-run-db := "docker compose run --rm -T backend cargo"
# The same container, for a command that is not cargo.
run-db := "docker compose run --rm -T backend"
# The same, with the PKI directory pinned for the pki subcommands.
run-db-pki := "docker compose run --rm -T -e API_PKI_DIR=/workspace/data/pki backend"

# List every recipe.
default:
    @just --list

# Build the backend toolchain image for the current host uid/gid.
build-toolchain:
    docker compose build --build-arg DEV_UID=$(id -u) --build-arg DEV_GID=$(id -g) backend

# Start Postgres for local development.
dev-db:
    docker compose up -d postgres

# Run database migrations.
migrate:
    {{cargo-run-db}} run -p db-migration

# Run the HTTP panel.
api:
    {{cargo-run-db}} run -p leaf-api

# Run the job worker.
worker:
    {{cargo-run-db}} run -p leaf-worker

# Run the node agent with the mock provider.
agent:
    {{cargo-run-db}} run -p leaf-agent -- --mock

# Create the development certificate authority and the panel client certificate.
pki-init:
    {{cargo-run}} run -p leaf-agent -- --pki-init

# Issue this node's serving certificate from the development CA.
agent-issue-cert:
    {{cargo-run}} run -p leaf-agent -- --issue-node-cert

# Run the node agent with real providers: Incus over its socket, and Wings with
# the shim answering its remote calls. It runs on the node, where both exist.
agent-real:
    AGENT_PROVIDER=real {{cargo-run-db}} run -p leaf-agent

# Prepare the WSL2 node environment (Incus and the Wings runtime).
setup-node:
    wsl -d Ubuntu -- bash scripts/setup-wsl.sh

# Start the Incus daemon and print what it has.
incus-status:
    wsl -d Ubuntu -- bash -lc 'sudo systemctl start incus.socket incus; sudo incus storage list --format csv; sudo incus network list --format csv'

# Run the forked Wings against the shim.
wings:
    wsl -d Ubuntu -- bash -lc 'sudo ~/src/wings/build/wings --config /etc/pelican/config.yml --debug'

# Build the forked Wings in Docker with a warm Go cache.
wings-build:
    docker compose run --rm -T wings-build

# Run the frontend dev server.
web:
    cd {{frontend}} && bun run dev

# Capture the panel's screens into frontend/screenshots, on a clean database.
screenshots:
    bash scripts/capture-screens.sh

# Regenerate the frontend API client from the backend OpenAPI document.
gen-api:
    {{cargo-run}} run -p leaf-api -- openapi > {{backend}}/openapi.json
    cd {{frontend}} && bun run gen:api

# Regenerate the workspace-hack crate.
hakari:
    {{cargo-run}} hakari generate

# Check formatting.
fmt-check:
    {{cargo-run}} fmt --all -- --check
    cd {{frontend}} && bunx biome format

# Format everything.
fmt:
    {{cargo-run}} fmt --all
    cd {{frontend}} && bunx biome format --write

# Lint everything.
lint:
    {{cargo-run}} clippy --workspace --all-targets -- -D warnings
    cd {{frontend}} && bun run lint

# Run the fast in-memory test suite.
test:
    {{cargo-run}} nextest run --workspace --no-tests=pass

# Run the database-backed test suite against the dev Postgres.
test-db: dev-db
    {{cargo-run-db}} nextest run -p persistence -p jobs --features db-tests --no-tests=pass

# Run end-to-end tests: a clean database, migrations, certificates, the mock
# agent, the API, the worker, the API suite, and the browser suite, with a
# teardown that runs even on failure. The API suite runs inside the toolchain
# container; the browser suite runs on the host, against the same stack.
e2e: dev-db
    # The recipes below are bash: the Windows shell just picks by default does
    # not understand `pipefail`, and the e2e scripts rely on it.
    set shell := "bash"
    # A clean database, so a run never inherits state from the last one.
    docker compose exec -T postgres psql -U leaf -d postgres \
        -v ON_ERROR_STOP=1 \
        -c "drop database if exists leaf with (force);" \
        -c "create database leaf;"
    {{cargo-run-db}} run -q -p db-migration
    # The certificates the panel and the node verify each other with.
    rm -rf data/pki backend/data/pki
    MSYS_NO_PATHCONV=1 {{run-db-pki}} cargo run -q -p leaf-api -- pki init
    MSYS_NO_PATHCONV=1 {{run-db-pki}} cargo run -q -p leaf-api -- pki issue-node agent
    bash scripts/e2e-web.sh

# Everything CI runs.
verify: fmt-check lint test test-db e2e
