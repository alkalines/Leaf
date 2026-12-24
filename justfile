# justfile — root of the monorepo. Every recipe is run from here.
#
# Cargo commands run in the `backend` container (docker/backend.Dockerfile):
# pinned nightly with Cranelift, mold, protoc, cargo-nextest, cargo-hakari and
# sccache. The repository is bind-mounted; the cargo-cache volume keeps
# CARGO_HOME and target/ between runs, and the shared sccache cache lives on the
# host at ~/.cache/leaf-sccache. Run `just build-toolchain` once first.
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

# Direct mode publishes the node agent's data port; external mode keeps it
# behind a terminator or tunnel and publishes no port.
node-compose-files := if env_var_or_default('LEAF_NODE_DIRECT', '') == '1' { "-f docker-compose.yml -f docker-compose.node-direct.yml" } else { "" }

# Compile, lint and test: no services needed, so compose starts none. The
# wrapper prunes obsolete target artifacts (throttled) before running cargo.
cargo-run := docker-cmd + " compose run --rm -T --no-deps backend bash /workspace/scripts/cargo-run.sh cargo"
# Commands that talk to Postgres: let compose bring the database up.
cargo-run-db := docker-cmd + " compose run --rm -T backend bash /workspace/scripts/cargo-run.sh cargo"
# The same container, for a command that is not cargo.
run-db := docker-cmd + " compose run --rm -T backend"
# The same, with the PKI directory pinned for the pki subcommands.
run-db-pki := docker-cmd + " compose run --rm -T -e API_PKI_DIR=/workspace/data/pki backend bash /workspace/scripts/cargo-run.sh"

# Create the host directory the toolchain container bind-mounts for sccache.
# Resolve the same path as docker-compose.yml, including under `sudo just`.
cache-init:
    @mkdir -p "${LEAF_SCCACHE_DIR:-/home/${SUDO_USER:-${USER}}/.cache/leaf-sccache}"

# Show the size of the host, container, sccache and Docker build caches.
cache-inspect: cache-init
    bash scripts/cache-inspect.sh

# Prune obsolete Cargo target artifacts and keep both target directories under
# 15 GiB. Leaves the cargo-cache volume, Cargo registry and application data.
cache-prune: cache-init
    bash scripts/cache-prune.sh --target-dir {{backend}}/target --max-size 15G
    {{docker-cmd}} compose run --rm -T --no-deps backend bash /workspace/scripts/cache-prune.sh --target-dir /cargo/target --max-size 15G

# Delete Cargo target artifacts and the shared sccache cache. Keeps the
# cargo-cache volume, /cargo/registry, /cargo/git and application data.
cache-clean: cache-init
    # Stop the shared sccache server before removing its cache directory.
    -{{docker-cmd}} compose run --rm -T --no-deps backend sccache --stop-server
    @cache_dir="${LEAF_SCCACHE_DIR:-/home/${SUDO_USER:-${USER}}/.cache/leaf-sccache}"; \
        if command -v sccache >/dev/null 2>&1; then \
            SCCACHE_DIR="$cache_dir" SCCACHE_SERVER_UDS="$cache_dir/sccache.sock" sccache --stop-server >/dev/null 2>&1 || true; \
        fi
    rm -rf {{backend}}/target
    rm -rf "${LEAF_SCCACHE_DIR:-/home/${SUDO_USER:-${USER}}/.cache/leaf-sccache}"
    {{docker-cmd}} compose run --rm -T --no-deps backend cargo clean

# Prune the Docker builder cache. This affects every Docker project on the
# host and never removes volumes or application data.
cache-clean-builder:
    {{docker-cmd}} builder prune -f

# List every recipe.
default:
    @just --list

# Build the backend toolchain image for the current host uid/gid.
build-toolchain: cache-init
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

# Build every Docker image, start the real-node dev stack, and start the
# frontend dev server. The node container starts only when its configuration
# file exists; a missing file never blocks the panel or frontend.
dev: build-images dev-real dev-node
    just web

# Start the node container when its configuration exists, or explain how to
# create it without stopping the rest of `just dev`.
dev-node:
    @if [ ! -f data/node-config.yml ]; then \
        echo "dev: skipping the node container; data/node-config.yml is missing."; \
        echo "dev: create a node in the panel, save its configuration file to data/node-config.yml, then run just node-up."; \
    elif just node-up; then \
        :; \
    else \
        echo "dev: the node container did not start; the panel and frontend can still run. Fix the error above and run just node-up." >&2; \
    fi

# Start Postgres for local development.
dev-db:
    {{docker-cmd}} compose up -d postgres

# Run database migrations.
migrate: cache-init
    {{cargo-run-db}} run -p db-migration

# Create, edit, delete, or grant Root Admin to a panel account. Runs inside the
# running panel container against the dev database, without invoking Cargo.
user *args:
    # Usage:
    #   just user create <email> <password> [--username <name>] [--display-name <name>] [--admin]
    #   just user edit <identifier> [--email <email>] [--username <name>] [--display-name <name>] [--password <password>] [--admin|--no-admin]
    #   just user delete <identifier>
    #   just user admin <identifier>
    {{docker-cmd}} compose --profile dev exec -T panel /usr/local/bin/leaf-api user "$@"

# --- The backend dev stack --------------------------------------------------

# Build the panel runtime image and start the mock dev stack: Postgres,
# migrations, development certificates when missing, and the panel container
# running the API and job worker. The API is published on host loopback, so
# the Vite dev server (`just web`) proxies to it. The panel starts with no
# nodes, IP groups, storage pools, or allocations; register a node in the panel,
# save its configuration file to data/agent-config.yml, then run `just agent-up`.
dev-up: build-panel
    {{docker-cmd}} compose up -d --wait postgres
    mkdir -p data/pki
    # `pki init` creates missing files without replacing an existing CA.
    [ -f data/pki/ca.pem ] && [ -f data/pki/panel-identity.json ] || {{docker-cmd}} compose --profile dev run --rm -T --no-deps panel /usr/local/bin/leaf-api pki init
    {{docker-cmd}} compose --profile dev run --rm -T --no-deps panel /usr/local/bin/db-migration
    {{docker-cmd}} compose --profile dev up -d panel
    @ok=0; for _ in $(seq 1 120); do \
        if curl --silent --fail --output /dev/null http://127.0.0.1:8080/api/v1/health; then \
            ok=1; break; \
        fi; \
        sleep 1; \
    done; \
    if [ "$ok" -ne 1 ]; then \
        echo "dev-up: the API never answered; run just dev-logs" >&2; exit 1; \
    fi; \
    echo "dev-up: the panel is up with no nodes configured; follow it with just dev-logs"
    echo "dev-up: create a node in the panel, save its configuration file to data/agent-config.yml, then run just agent-up"

# Start the mock agent after its node configuration exists.
agent-up:
    @[ -f data/agent-config.yml ] || { echo "agent-up: data/agent-config.yml is missing; create a node in the panel, save its configuration file there, then run just agent-up" >&2; exit 1; }
    {{docker-cmd}} compose --profile dev up -d agent
    echo "agent-up: the mock agent is starting; follow it with just dev-logs"

# Build the panel image and start the real-node dev stack: Postgres,
# development certificates, migrations, and the panel container running the API
# and job worker. The panel starts with no nodes or allocations. Create a node
# in the panel, save its configuration file to data/node-config.yml, then run
# `just node-up`.
dev-real: build-panel
    mkdir -p data/pki data/logs
    # `pki init` creates missing files without replacing an existing CA.
    [ -f data/pki/ca.pem ] && [ -f data/pki/panel-identity.json ] || {{docker-cmd}} compose --profile dev run --rm -T --no-deps panel /usr/local/bin/leaf-api pki init
    {{docker-cmd}} compose up -d --wait postgres
    {{docker-cmd}} compose --profile dev run --rm -T --no-deps panel /usr/local/bin/db-migration
    {{docker-cmd}} compose --profile dev up -d panel
    @ok=0; for _ in $(seq 1 120); do \
        if curl --silent --fail --output /dev/null http://127.0.0.1:8080/api/v1/health; then \
            ok=1; break; \
        fi; \
        sleep 1; \
    done; \
    if [ "$ok" -ne 1 ]; then \
        echo "dev-real: the API never answered; run just dev-logs" >&2; exit 1; \
    fi; \
    echo "dev-real: the panel is up with no nodes configured; follow it with just dev-logs"
    echo "dev-real: create a node in the panel, save its configuration file to data/node-config.yml, then run just node-up"

# Follow the stack's logs: panel, mock agent and node.
dev-logs:
    {{docker-cmd}} compose --profile dev --profile node logs -f panel agent node

# Stop the stack. The database, certificates and images survive.
dev-down:
    {{docker-cmd}} compose --profile dev --profile node stop panel agent node

# Create the development certificate authority, panel client certificate, and panel identity.
pki-init: cache-init
    {{run-db-pki}} cargo run -q -p leaf-api -- pki init

# Check that the node container is running the real-provider agent. The agent
# renders the Wings configuration and supervises Wings, so this only reports
# state.
agent-real:
    @if {{docker-cmd}} compose --profile node exec -T node bash -c 'exec 3<>/dev/tcp/127.0.0.1/7171' 2>/dev/null; then \
        echo "agent-real: the real node agent is running in the node container"; \
    else \
        echo "agent-real: the node agent is not running; start the node with just node-up" >&2; exit 1; \
    fi

# Bring the node runtime up: check the host sockets and shared root, build the
# image, start the container, and wait for the agent port. Idempotent; the node
# container mounts the host root at /host and logs the agent and Wings to
# Docker. Set LEAF_NODE_DIRECT=1 (or run `just node-direct`) to publish the
# agent's data port.
node-up:
    @[ -S /var/lib/incus/unix.socket ] || { echo "node-up: host Incus socket /var/lib/incus/unix.socket is missing; run: sudo bash scripts/setup-host.sh" >&2; exit 1; }
    @[ -S /var/run/docker.sock ] || { echo "node-up: host Docker socket /var/run/docker.sock is missing; start Docker on the host" >&2; exit 1; }
    @findmnt -n -o PROPAGATION / 2>/dev/null | grep -q '^shared' || { echo "node-up: the host root is not shared; run: sudo bash scripts/setup-host.sh" >&2; exit 1; }
    @[ -f data/node-config.yml ] || { echo "node-up: data/node-config.yml is missing; create a node in the panel, save its configuration file there, then run just node-up" >&2; exit 1; }
    {{docker-cmd}} compose --profile node build node
    mkdir -p data
    {{docker-cmd}} compose --profile node {{node-compose-files}} up -d node
    @if [ "{{env_var_or_default('LEAF_NODE_DIRECT', '')}}" = "1" ]; then \
        echo "node-up: publishing the node data port on 7172"; \
    fi
    @cid="$({{docker-cmd}} compose --profile node ps -q node)"; \
    if [ -z "$cid" ]; then \
        echo "node-up: the node container is not running" >&2; exit 1; \
    fi; \
    for _ in $(seq 1 120); do \
        if {{docker-cmd}} exec "$cid" bash -c 'exec 3<>/dev/tcp/127.0.0.1/7171' 2>/dev/null; then \
            echo "node-up: the node runtime is ready"; exit 0; \
        fi; \
        if [ -z "$({{docker-cmd}} inspect --format '{{"{{"}}.State.Running}}' "$cid" 2>/dev/null | grep true)" ]; then \
            echo "node-up: the node container is not running; see docker logs $cid" >&2; exit 1; \
        fi; \
        sleep 1; \
    done; \
    echo "node-up: the node runtime did not become ready within 2 minutes; see docker logs $cid" >&2; exit 1

# Start the node runtime with its data port published for direct mode.
node-direct:
    LEAF_NODE_DIRECT=1 just node-up

# Configure the host Incus daemon the node container uses. Run with sudo.
node-init:
    bash scripts/setup-host.sh

# A root shell in the node container.
node-shell:
    {{docker-cmd}} compose --profile node exec node bash

# Print how to open the host Incus WebUI. The panel's instances live in the
# host Incus daemon.
node-webui:
    incus config set core.https_address=:8443
    echo "node-webui: host Incus is configured; run incus webui (or open https://127.0.0.1:8443)"

# Follow the node container's logs (agent and Wings).
node-wings:
    {{docker-cmd}} compose --profile node logs -f node

# Stop the node container. Host Incus state survives because it lives on the
# host, not in a container volume.
node-down:
    {{docker-cmd}} compose --profile node stop node

# Stop and remove the node container. Host Incus instances and state survive.
node-clean:
    {{docker-cmd}} compose --profile node rm --stop --force node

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
gen-api: cache-init
    {{cargo-run}} run -p leaf-api -- openapi > {{backend}}/openapi.json
    cd {{frontend}} && bun run gen:api

# Regenerate the workspace-hack crate.
hakari: cache-init
    {{cargo-run}} hakari generate

# Check formatting.
fmt-check: cache-init
    {{cargo-run}} fmt --all -- --check
    cd {{frontend}} && bun run format:check

# Format everything.
fmt: cache-init
    {{cargo-run}} fmt --all
    cd {{frontend}} && bun run format

# Lint everything.
lint: cache-init
    {{cargo-run}} clippy --workspace --all-targets -- -D warnings
    cd {{frontend}} && bun run lint

# Run the fast in-memory test suite.
test: cache-init
    # The agent-client pool tests spawn the real agent binary.
    {{cargo-run}} build -p leaf-agent
    {{cargo-run}} nextest run --workspace --no-tests=pass

# Run the database-backed test suite against a dedicated database on the dev
# Postgres, so it never locks or clears the dev stack's `leaf` database.
test-db: cache-init
    {{docker-cmd}} compose up -d --wait postgres
    @{{docker-cmd}} compose exec -T postgres psql -U leaf -d postgres -tAc "select 1 from pg_database where datname = 'leaf_test'" | grep -q 1 \
        || {{docker-cmd}} compose exec -T postgres psql -U leaf -d postgres -v ON_ERROR_STOP=1 -c "create database leaf_test"
    {{docker-cmd}} compose run --rm -T -e DATABASE_URL=postgres://leaf:leaf@postgres:5432/leaf_test backend bash /workspace/scripts/cargo-run.sh cargo run -q -p db-migration
    {{docker-cmd}} compose run --rm -T -e DATABASE_URL=postgres://leaf:leaf@postgres:5432/leaf_test backend bash /workspace/scripts/cargo-run.sh cargo nextest run -p persistence -p jobs --features db-tests --no-tests=pass

# Run end-to-end tests: a dedicated clean database, migrations, the panel
# certificates, the API, the worker, the mock agent started from the node's
# generated config.yml, the API suite, and the browser suite, with a teardown
# that runs even on failure. The API suite runs inside the toolchain container;
# the browser suite runs on the host, against the same stack. The dev `leaf`
# database is never dropped or written.
e2e: dev-db cache-init
    # The recipes below are bash: the Windows shell just picks by default does
    # not understand `pipefail`, and the e2e scripts rely on it.
    set shell := "bash"
    # A clean e2e database, so a run never inherits state and never touches the
    # dev stack's `leaf` database.
    {{docker-cmd}} compose exec -T postgres psql -U leaf -d postgres \
        -v ON_ERROR_STOP=1 \
        -c "drop database if exists leaf_e2e with (force);" \
        -c "create database leaf_e2e;"
    {{docker-cmd}} compose run --rm -T -e DATABASE_URL=postgres://leaf:leaf@postgres:5432/leaf_e2e backend bash /workspace/scripts/cargo-run.sh cargo run -q -p db-migration
    # The panel's CA and client certificate; nodes enroll their own certificates
    # from the generated config.yml.
    rm -rf data/pki backend/data/pki
    rm -f data/e2e-agent-config.yml
    rm -rf data/e2e-agent-pki
    MSYS_NO_PATHCONV=1 {{run-db-pki}} cargo run -q -p leaf-api -- pki init
    bash scripts/e2e-web.sh

# Validate every OpenSpec change and spec.
spec-check:
    openspec validate --all --strict

# Everything CI runs.
verify: fmt-check lint test test-db e2e spec-check
