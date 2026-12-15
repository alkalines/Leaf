# justfile — root of the monorepo. Every recipe is run from here.

backend := "backend"
frontend := "frontend"

# List every recipe.
default:
    @just --list

# Start Postgres for local development.
dev-db:
    docker compose up -d postgres

# Run database migrations.
migrate:
    cd {{backend}} && cargo run -p db-migration

# Run the HTTP panel.
api:
    cd {{backend}} && cargo run -p leaf-api

# Run the job worker.
worker:
    cd {{backend}} && cargo run -p leaf-worker

# Run the node agent with the mock provider.
agent:
    cd {{backend}} && cargo run -p leaf-agent -- --mock

# Run the node agent with real providers.
agent-real:
    echo "pending: phase 10"

# Prepare the WSL2 node environment (toolchain, Docker, Postgres, Incus, Wings).
setup-node:
    wsl -d Ubuntu -- bash scripts/setup-wsl.sh

# Start the Incus daemon and print what it has.
incus-status:
    wsl -d Ubuntu -- bash -lc 'sudo systemctl start incus.socket incus; sudo incus storage list --format csv; sudo incus network list --format csv'

# Run the forked Wings against the shim.
wings:
    wsl -d Ubuntu -- bash -lc 'sudo ~/src/wings/build/wings --config /etc/pelican/config.yml --debug'

# Run the frontend dev server.
web:
    cd {{frontend}} && bun run dev

# Regenerate the frontend API client from the backend OpenAPI document.
gen-api:
    cd {{backend}} && cargo run -p leaf-api -- openapi > openapi.json
    cd {{frontend}} && bun run gen:api

# Regenerate the workspace-hack crate.
hakari:
    cd {{backend}} && cargo hakari generate

# Check formatting.
fmt-check:
    cd {{backend}} && cargo fmt --all -- --check
    cd {{frontend}} && bunx biome format

# Format everything.
fmt:
    cd {{backend}} && cargo fmt --all
    cd {{frontend}} && bunx biome format --write

# Lint everything.
lint:
    cd {{backend}} && cargo clippy --workspace --all-targets -- -D warnings
    cd {{frontend}} && bun run lint

# Run the fast in-memory test suite.
test:
    cd {{backend}} && cargo nextest run --workspace --no-tests=pass

# Run the database-backed test suite.
test-db:
    echo "pending: phase 2"

# Run end-to-end tests.
e2e:
    echo "pending: phase 8"

# Everything CI runs.
verify: fmt-check lint test test-db e2e
