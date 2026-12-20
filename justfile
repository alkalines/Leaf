# justfile — root of the monorepo. Every recipe is run from here.
#
# Cargo commands run in the `backend` container (docker/backend.Dockerfile):
# pinned nightly with Cranelift, mold, protoc, cargo-nextest and cargo-hakari.
# The repository is bind-mounted and the cargo-cache volume keeps CARGO_HOME and
# target/ between runs. Run `just build-toolchain` once first.
# Runbook: docs/agents/environment.md

# Pass recipe arguments to the shell as positional parameters so `"$@"` keeps
# spaces and special characters intact.
set positional-arguments

backend := "backend"
frontend := "frontend"

# The docker client every recipe and script uses. Plain `docker` needs the user
# in the docker group; on a host where that is not wanted, run everything
# through sudo instead: `LEAF_DOCKER='sudo docker' just verify`, or once per
# shell with `export LEAF_DOCKER='sudo docker'`. The scripts under scripts/
# read the same variable. Any prefix docker accepts works.
docker-cmd := env_var_or_default('LEAF_DOCKER', 'docker')

# Compile, lint and test: no services needed, so compose starts none.
cargo-run := docker-cmd + " compose run --rm -T --no-deps backend cargo"
# Commands that talk to Postgres: let compose bring the database up.
cargo-run-db := docker-cmd + " compose run --rm -T backend cargo"
# The same container, for a command that is not cargo.
run-db := docker-cmd + " compose run --rm -T backend"
# The same, with the PKI directory pinned for the pki subcommands.
run-db-pki := docker-cmd + " compose run --rm -T -e API_PKI_DIR=/workspace/data/pki backend"
# The same, with the node agent's PKI directory pinned to the shared host dir.
cargo-run-pki := docker-cmd + " compose run --rm -T --no-deps -e AGENT_PKI_DIR=/workspace/data/pki backend cargo"

# List every recipe.
default:
    @just --list

# Build the backend toolchain image for the current host uid/gid.
build-toolchain:
    {{docker-cmd}} compose build --build-arg DEV_UID=$(id -u) --build-arg DEV_GID=$(id -g) backend

# Build the panel runtime image (leaf-api, leaf-agent, leaf-worker,
# db-migration) from docker/images.Dockerfile.
build-panel:
    {{docker-cmd}} compose --profile dev build --build-arg DEV_UID=$(id -u) --build-arg DEV_GID=$(id -g) panel

# Build every Docker image: the backend toolchain, the panel runtime image and
# the node runtime image. The panel image builds first so the node build reuses
# the cached rust-build stage.
build-images: build-panel
    {{docker-cmd}} compose build --build-arg DEV_UID=$(id -u) --build-arg DEV_GID=$(id -g) backend
    {{docker-cmd}} compose --profile node build node

# Build every Docker image, start the backend dev stack, and start the frontend
# dev server.
dev: build-images dev-up
    just web

# Start Postgres for local development.
dev-db:
    {{docker-cmd}} compose up -d postgres

# Run database migrations.
migrate:
    {{cargo-run-db}} run -p db-migration

# Create, edit, delete, or grant Root Admin to a panel account.
user *args:
    # Usage:
    #   just user create <email> <password> [--username <name>] [--display-name <name>] [--admin]
    #   just user edit <identifier> [--email <email>] [--username <name>] [--display-name <name>] [--password <password>] [--admin|--no-admin]
    #   just user delete <identifier>
    #   just user admin <identifier>
    {{docker-cmd}} compose run --rm -T -e API_DATABASE_URL=postgres://leaf:leaf@postgres:5432/leaf backend cargo run -q -p leaf-api -- user "$@"

# --- The backend dev stack --------------------------------------------------

# Build the panel runtime image and start the dev stack: Postgres, migrations,
# development certificates when missing, then the panel API, the mock agent
# and the job worker. The API is published on host loopback, so the Vite dev
# server (`just web`) proxies to it. `dev-up` waits for the health route,
# reconciles the mock node `agent` and waits for the worker heartbeat to bring
# it online.
dev-up: build-panel
    {{docker-cmd}} compose up -d --wait postgres
    mkdir -p data/pki
    # `pki init` replaces the CA, which would invalidate every issued
    # certificate, so both commands run only when their files are missing.
    [ -f data/pki/ca.pem ] || {{docker-cmd}} compose --profile dev run --rm -T --no-deps panel /usr/local/bin/leaf-api pki init
    [ -f data/pki/agent.pem ] || {{docker-cmd}} compose --profile dev run --rm -T --no-deps panel /usr/local/bin/leaf-api pki issue-node agent
    {{docker-cmd}} compose --profile dev run --rm -T --no-deps panel /usr/local/bin/db-migration
    {{docker-cmd}} compose --profile dev up -d panel agent worker
    @ok=0; for _ in $(seq 1 120); do \
        if curl --silent --fail --output /dev/null http://127.0.0.1:8080/api/v1/health; then \
            ok=1; break; \
        fi; \
        sleep 1; \
    done; \
    if [ "$ok" -ne 1 ]; then \
        echo "dev-up: the API never answered; run just dev-logs" >&2; exit 1; \
    fi; \
    echo "dev-up: the stack is up; follow it with just dev-logs"
    # The mock node the panel provisions on. The upsert repairs a stale record
    # (for example one left by an older run with a loopback hostname, which the
    # domain validation rejects), so a re-run converges on the compose agent.
    {{docker-cmd}} compose exec -T postgres psql -U leaf -d leaf -v ON_ERROR_STOP=1 \
        -c "insert into nodes (id, name, hostname, port, location, status) values ('00000000-0000-4000-8000-000000000001', 'agent', 'agent', 7171, 'dev', 'offline') on conflict (name) do update set hostname = excluded.hostname, port = excluded.port, location = excluded.location, status = excluded.status"
    @status=""; \
    for _ in $(seq 1 60); do \
        status="$({{docker-cmd}} compose exec -T postgres psql -U leaf -d leaf -tAc "select status from nodes where name = 'agent'")"; \
        if [ "$status" = "online" ]; then \
            echo "dev-up: the mock node is online"; exit 0; \
        fi; \
        sleep 1; \
    done; \
    echo "dev-up: the mock node never came online (status: ${status:-missing}); run just dev-logs" >&2; exit 1

# Follow the stack's logs: agent, API and worker.
dev-logs:
    {{docker-cmd}} compose --profile dev logs -f panel agent worker

# Stop the stack. The database, certificates and images survive.
dev-down:
    {{docker-cmd}} compose --profile dev stop panel agent worker

# Create the development certificate authority and the panel client certificate.
pki-init:
    {{cargo-run-pki}} run -q -p leaf-agent -- --pki-init

# Issue this node's serving certificate from the development CA.
agent-issue-cert:
    {{cargo-run-pki}} run -q -p leaf-agent -- --issue-node-cert

# Run the node agent with real providers, inside the node container: Incus
# through the container's own socket, Wings against the shim it serves.
# `node-agent.sh` pins AGENT_PROVIDER, AGENT_BIND and the shared PKI path.
agent-real:
    {{docker-cmd}} compose --profile node exec -T node /usr/local/bin/node-agent.sh

# Bring the node runtime up: build the image (agent and Wings included), start
# the container (systemd as PID 1), and wait for node-init to report the
# runtime ready. Idempotent; on a host without /dev/kvm it reports that VMs
# are unavailable and continues.
node-up:
    {{docker-cmd}} compose --profile node build node
    mkdir -p data/pki
    {{docker-cmd}} compose --profile node up -d node
    # `compose logs` spans every container generation, so the wait reads only
    # the current one: `docker logs <id>` on the id `up` created. node-init
    # reports on the container console: the ready line ends the wait, a
    # node-init error line fails it, the container dying fails it.
    @cid="$({{docker-cmd}} compose --profile node ps -q node)"; \
    for _ in $(seq 1 600); do \
        if {{docker-cmd}} logs "$cid" 2>/dev/null | grep -q "node-init: node runtime ready"; then \
            echo "node-up: the node runtime is ready"; exit 0; \
        fi; \
        if {{docker-cmd}} logs "$cid" 2>/dev/null | grep -q "node-init: .*\(cannot start\|never\|not running\|does not answer\|missing\)"; then \
            echo "node-up: the node runtime failed to come up; see docker logs $cid" >&2; exit 1; \
        fi; \
        if [ -z "$({{docker-cmd}} inspect --format '{{"{{"}}.State.Running}}' "$cid" 2>/dev/null | grep true)" ]; then \
            echo "node-up: the node container is not running; see docker logs $cid" >&2; exit 1; \
        fi; \
        sleep 1; \
    done; \
    echo "node-up: the node runtime did not report ready within 10 minutes; see docker logs $cid" >&2; exit 1

# Re-run the bring-up inside a live node container.
node-init:
    {{docker-cmd}} compose --profile node exec -T node /usr/local/bin/node-init.sh

# A root shell in the node container.
node-shell:
    {{docker-cmd}} compose --profile node exec node bash

# Run the Wings fork in the node container against the shim (agent-real).
node-wings:
    {{docker-cmd}} compose --profile node exec -T node /usr/local/bin/node-wings.sh

# Stop the node container; its Incus state volume survives.
node-down:
    {{docker-cmd}} compose --profile node stop node

# Stop and remove the node container and drop its Incus state volume, so the
# next node-up starts from an empty Incus. Only `incus-state` is removed:
# `down --volumes` is project-wide and would take pgdata and the caches too.
node-clean:
    {{docker-cmd}} compose --profile node rm --stop --force node
    # The volume name carries the compose project name (the directory), so it
    # is resolved from compose rather than hardcoded.
    {{docker-cmd}} volume rm -f $({{docker-cmd}} compose --profile node config --format json | jq -r '.volumes["incus-state"].name')

# --- Windows-only fallbacks -----------------------------------------------
# The WSL2 guest as the node, for a Windows workstation that wants host-native
# Incus. On Linux these never apply: the Docker node (node-up) is the path.

# Prepare the WSL2 node environment (Incus and the Wings runtime).
setup-node-wsl:
    wsl -d Ubuntu -- bash scripts/setup-wsl.sh

# Start the Incus daemon in the WSL2 guest and print what it has.
incus-status-wsl:
    wsl -d Ubuntu -- bash -lc 'sudo systemctl start incus.socket incus; sudo incus storage list --format csv; sudo incus network list --format csv'

# Run the forked Wings in the WSL2 guest against the shim.
wings-wsl:
    wsl -d Ubuntu -- bash -lc 'sudo ~/src/wings/build/wings --config /etc/pelican/config.yml --debug'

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
    cd {{frontend}} && bun run format:check

# Format everything.
fmt:
    {{cargo-run}} fmt --all
    cd {{frontend}} && bun run format

# Lint everything.
lint:
    {{cargo-run}} clippy --workspace --all-targets -- -D warnings
    cd {{frontend}} && bun run lint

# Run the fast in-memory test suite.
test:
    # The agent-client pool tests spawn the real agent binary.
    {{cargo-run}} build -p leaf-agent
    {{cargo-run}} nextest run --workspace --no-tests=pass

# Run the database-backed test suite against a dedicated database on the dev
# Postgres, so it never locks or clears the dev stack's `leaf` database.
test-db:
    {{docker-cmd}} compose up -d --wait postgres
    @{{docker-cmd}} compose exec -T postgres psql -U leaf -d postgres -tAc "select 1 from pg_database where datname = 'leaf_test'" | grep -q 1 \
        || {{docker-cmd}} compose exec -T postgres psql -U leaf -d postgres -v ON_ERROR_STOP=1 -c "create database leaf_test"
    {{docker-cmd}} compose run --rm -T -e DATABASE_URL=postgres://leaf:leaf@postgres:5432/leaf_test backend cargo run -q -p db-migration
    {{docker-cmd}} compose run --rm -T -e DATABASE_URL=postgres://leaf:leaf@postgres:5432/leaf_test backend cargo nextest run -p persistence -p jobs --features db-tests --no-tests=pass

# Run end-to-end tests: a clean database, migrations, certificates, the mock
# agent, the API, the worker, the API suite, and the browser suite, with a
# teardown that runs even on failure. The API suite runs inside the toolchain
# container; the browser suite runs on the host, against the same stack.
e2e: dev-db
    # The recipes below are bash: the Windows shell just picks by default does
    # not understand `pipefail`, and the e2e scripts rely on it.
    set shell := "bash"
    # A clean database, so a run never inherits state from the last one.
    {{docker-cmd}} compose exec -T postgres psql -U leaf -d postgres \
        -v ON_ERROR_STOP=1 \
        -c "drop database if exists leaf with (force);" \
        -c "create database leaf;"
    {{cargo-run-db}} run -q -p db-migration
    # The certificates the panel and the node verify each other with.
    rm -rf data/pki backend/data/pki
    MSYS_NO_PATHCONV=1 {{run-db-pki}} cargo run -q -p leaf-api -- pki init
    MSYS_NO_PATHCONV=1 {{run-db-pki}} cargo run -q -p leaf-api -- pki issue-node agent
    bash scripts/e2e-web.sh

# Validate every OpenSpec change and spec.
spec-check:
    openspec validate --all --strict

# Everything CI runs.
verify: fmt-check lint test test-db e2e spec-check
