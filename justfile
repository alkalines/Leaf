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
# The same, with the node agent's PKI directory pinned to the shared host dir.
cargo-run-pki := docker-cmd + " compose run --rm -T --no-deps -e AGENT_PKI_DIR=/workspace/data/pki backend bash /workspace/scripts/cargo-run.sh cargo"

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
# frontend dev server.
dev: build-images dev-real
    just web

# Start Postgres for local development.
dev-db:
    {{docker-cmd}} compose up -d postgres

# Run database migrations.
migrate: cache-init
    {{cargo-run-db}} run -p db-migration

# Create, edit, delete, or grant Root Admin to a panel account.
user *args: cache-init
    # Usage:
    #   just user create <email> <password> [--username <name>] [--display-name <name>] [--admin]
    #   just user edit <identifier> [--email <email>] [--username <name>] [--display-name <name>] [--password <password>] [--admin|--no-admin]
    #   just user delete <identifier>
    #   just user admin <identifier>
    {{docker-cmd}} compose run --rm -T -e API_DATABASE_URL=postgres://leaf:leaf@postgres:5432/leaf backend bash /workspace/scripts/cargo-run.sh cargo run -q -p leaf-api -- user "$@"

# --- The backend dev stack --------------------------------------------------

# Build the panel runtime image and start the mock dev stack: Postgres,
# migrations, development certificates when missing, the mock node with free
# allocations, and the panel container running the API and job worker. The API
# is published on host loopback, so the Vite dev server (`just web`) proxies to
# it. `dev-up` waits for the health route and for the worker heartbeat to bring
# the mock node online.
dev-up: build-panel
    {{docker-cmd}} compose up -d --wait postgres
    mkdir -p data/pki
    # `pki init` replaces the CA, which would invalidate every issued
    # certificate, so both commands run only when their files are missing.
    [ -f data/pki/ca.pem ] || {{docker-cmd}} compose --profile dev run --rm -T --no-deps panel /usr/local/bin/leaf-api pki init
    [ -f data/pki/agent.pem ] || {{docker-cmd}} compose --profile dev run --rm -T --no-deps panel /usr/local/bin/leaf-api pki issue-node agent
    {{docker-cmd}} compose --profile dev run --rm -T --no-deps panel /usr/local/bin/db-migration
    # The mock node the panel provisions on, and the free allocations a server
    # needs before it can be created. Both writes run before the services
    # start: the worker heartbeat writes the node row back from its snapshot,
    # so seeding after it is up could clobber the hostname the upsert repaired.
    # The upsert repairs a stale record (for example one left by an older run
    # with a loopback hostname or by an e2e run), so a re-run converges on the
    # compose agent. The allocation insert skips pairs that already exist, so a
    # bound allocation from an earlier run never blocks the dev seed.
    {{docker-cmd}} compose exec -T postgres psql -U leaf -d leaf -v ON_ERROR_STOP=1 \
        -c "insert into nodes (id, name, hostname, port, location, status) values ('00000000-0000-4000-8000-000000000001', 'agent', 'agent', 7171, 'dev', 'offline') on conflict (name) do update set hostname = excluded.hostname, port = excluded.port, location = excluded.location, status = excluded.status" \
        -c "insert into allocations (id, node_id, ip, port) select gen_random_uuid(), n.id, '10.0.0.10', p.port from nodes n cross join generate_series(25565, 25574) as p(port) where n.name = 'agent' on conflict (node_id, ip, port) do nothing"
    {{docker-cmd}} compose --profile dev up -d panel agent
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
    @status=""; \
    for _ in $(seq 1 60); do \
        status="$({{docker-cmd}} compose exec -T postgres psql -U leaf -d leaf -tAc "select status from nodes where name = 'agent'")"; \
        if [ "$status" = "online" ]; then \
            echo "dev-up: the mock node is online"; exit 0; \
        fi; \
        sleep 1; \
    done; \
    echo "dev-up: the mock node never came online (status: ${status:-missing}); run just dev-logs" >&2; exit 1

# Build the panel and node images, start the real-node dev stack: Postgres,
# development certificates, migrations, the node container running the
# real-provider agent and Wings, and the panel container running the API and
# job worker. The node is seeded as `node-1` at `node-1:7171` (the panel maps
# that name to the host) with free allocations, and the mock node is stopped so
# placement uses Incus. The API is published on host loopback, so Vite (`just
# web`) proxies to it. `dev-real` waits for the health route and for the worker
# heartbeat to bring `node-1` online.
dev-real: build-panel
    mkdir -p data/pki data/logs
    # `pki init` replaces the CA, so both commands run only when their files are
    # missing. The node certificate is issued for `node-1`, the panel's node id,
    # before the node container starts: the agent exits when its certificate
    # material is missing.
    [ -f data/pki/ca.pem ] || {{docker-cmd}} compose --profile dev run --rm -T --no-deps panel /usr/local/bin/leaf-api pki init
    [ -f data/pki/node-1.pem ] || {{docker-cmd}} compose --profile dev run --rm -T --no-deps panel /usr/local/bin/leaf-api pki issue-node node-1
    just node-up
    {{docker-cmd}} compose up -d --wait postgres
    {{docker-cmd}} compose --profile dev run --rm -T --no-deps panel /usr/local/bin/db-migration
    # Stop the mock agent so placement cannot pick the mock node, then seed the
    # real node and its free allocations before the panel and worker start.
    {{docker-cmd}} compose --profile dev stop agent >/dev/null 2>&1 || true
    {{docker-cmd}} compose exec -T postgres psql -U leaf -d leaf -v ON_ERROR_STOP=1 \
        -c "update nodes set status = 'offline' where name = 'agent'" \
        -c "insert into nodes (id, name, hostname, port, location, status) values ('00000000-0000-4000-8000-000000000002', 'node-1', 'node-1', 7171, 'dev', 'offline') on conflict (name) do update set hostname = excluded.hostname, port = excluded.port, location = excluded.location, status = excluded.status" \
        -c "insert into allocations (id, node_id, ip, port) select gen_random_uuid(), n.id, '10.0.0.20', p.port from nodes n cross join generate_series(25565, 25574) as p(port) where n.name = 'node-1' on conflict (node_id, ip, port) do nothing"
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
    echo "dev-real: the stack is up; follow it with just dev-logs"
    @status=""; \
    for _ in $(seq 1 60); do \
        status="$({{docker-cmd}} compose exec -T postgres psql -U leaf -d leaf -tAc "select status from nodes where name = 'node-1'")"; \
        if [ "$status" = "online" ]; then \
            echo "dev-real: the real node is online"; exit 0; \
        fi; \
        sleep 1; \
    done; \
    echo "dev-real: the real node never came online (status: ${status:-missing}); see docker compose logs node and just dev-logs" >&2; exit 1

# Follow the stack's logs: panel, mock agent and node.
dev-logs:
    {{docker-cmd}} compose --profile dev --profile node logs -f panel agent node

# Stop the stack. The database, certificates and images survive.
dev-down:
    {{docker-cmd}} compose --profile dev --profile node stop panel agent node

# Create the development certificate authority and the panel client certificate.
pki-init: cache-init
    {{cargo-run-pki}} run -q -p leaf-agent -- --pki-init

# Issue this node's serving certificate from the development CA.
agent-issue-cert: cache-init
    {{cargo-run-pki}} run -q -p leaf-agent -- --issue-node-cert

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
    @[ -f data/pki/ca.pem ] && [ -f data/pki/node-1.pem ] && [ -f data/pki/node-1-key.pem ] || { echo "node-up: node-1 certificate material is missing; run just dev-real or create it with just pki-init && just agent-issue-cert" >&2; exit 1; }
    {{docker-cmd}} compose --profile node build node
    mkdir -p data/pki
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

# Run end-to-end tests: a clean database, migrations, certificates, the mock
# agent, the API, the worker, the API suite, and the browser suite, with a
# teardown that runs even on failure. The API suite runs inside the toolchain
# container; the browser suite runs on the host, against the same stack.
e2e: dev-db cache-init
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
