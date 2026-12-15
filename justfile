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

# Run the node agent with real providers.
agent-real:
    echo "pending: phase 10"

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

# Run end-to-end tests.
e2e:
    echo "pending: phase 8"

# Everything CI runs.
verify: fmt-check lint test test-db e2e
