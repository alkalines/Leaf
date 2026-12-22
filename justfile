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


# The isolated node services started by the node profile.
node-services := "node-agent firewall-executor incus-executor docker-policy-broker game-executor wings upnp-service host-facts"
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
    {{docker-cmd}} compose --profile node build --build-arg DEV_UID=$(id -u) --build-arg DEV_GID=$(id -g)

# Build every Docker image, start the real-node dev stack, and start the
# frontend dev server.
dev: build-images dev-real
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
# development certificates, migrations, the isolated node services (agent,
# executors and Wings), and the panel container running the API and job worker.
# The node is seeded as `node-1` at `node-1:7171` (the panel maps that name to
# the host) with free allocations, and the mock node is stopped so placement
# uses Incus. The API is published on host loopback, so Vite (`just web`)
# proxies to it. `dev-real` waits for the health route and for the worker
# heartbeat to bring `node-1` online.
dev-real: node-up
    {{docker-cmd}} compose up -d --wait postgres
    mkdir -p data/pki data/logs
    # `node-up` issued the development CA and the node-1 certificate into
    # ./data/pki and seeded the node's own PKI volume, so only migrations run
    # here.
    {{docker-cmd}} compose --profile dev run --rm -T --no-deps panel /usr/local/bin/db-migration
    # Stop the mock agent so placement cannot pick the mock node, then seed the
    # real node and its free allocations before the panel and worker start.
    {{docker-cmd}} compose --profile dev stop agent >/dev/null 2>&1 || true
    node_ip="${LEAF_NODE_IP:-$(ip -4 route get 1.1.1.1 2>/dev/null | awk '{print $7}')}"; \
    if [ -z "$node_ip" ]; then echo "dev-real: cannot determine the host IPv4 address; set LEAF_NODE_IP" >&2; exit 1; fi; \
    {{docker-cmd}} compose exec -T postgres psql -U leaf -d leaf -v ON_ERROR_STOP=1 \
        -c "update nodes set status = 'offline' where name = 'agent'" \
        -c "insert into nodes (id, name, hostname, port, location, status) values ('00000000-0000-4000-8000-000000000002', 'node-1', 'node-1', 7171, 'dev', 'offline') on conflict (name) do update set hostname = excluded.hostname, port = excluded.port, location = excluded.location, status = excluded.status" \
        -c "update allocations a set ip = '$node_ip' from nodes n where a.node_id = n.id and n.name = 'node-1' and a.ip = '10.0.0.20'" \
        -c "insert into allocations (id, node_id, ip, port) select gen_random_uuid(), n.id, '$node_ip', p.port from nodes n cross join generate_series(25565, 25574) as p(port) where n.name = 'node-1' on conflict (node_id, ip, port) do nothing"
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
    echo "dev-real: the real node never came online (status: ${status:-missing}); see docker compose logs node-agent and just dev-logs" >&2; exit 1

# Follow the stack's logs: panel, mock agent and every node service.
dev-logs:
    {{docker-cmd}} compose --profile dev --profile node logs -f panel agent {{node-services}}

# Stop the stack. The database, certificates and images survive.
dev-down:
    {{docker-cmd}} compose --profile dev --profile node stop panel agent {{node-services}}

# Create the development certificate authority and the panel client certificate.
pki-init:
    {{cargo-run-pki}} run -q -p leaf-agent -- --pki-init

# Issue this node's serving certificate from the development CA.
agent-issue-cert:
    {{cargo-run-pki}} run -q -p leaf-agent -- --issue-node-cert

# Check that the node-agent container is running the real-provider agent.
agent-real:
    @if {{docker-cmd}} compose --profile node exec -T node-agent bash -c 'exec 3<>/dev/tcp/127.0.0.1/7171' 2>/dev/null; then \
        echo "agent-real: the real node agent is running in the node-agent container"; \
    else \
        echo "agent-real: the node agent is not running; start the node with just node-up" >&2; exit 1; \
    fi

# Bring the node runtime up: check the host sockets, build the images, seed the
# node certificate into its PKI volume, start the isolated node services, and
# wait for the agent on port 7171. Idempotent: an existing Incus pool, network,
# or instance is left untouched, and the node services keep their named
# config/state volumes.
node-up: build-panel
    @[ -S /var/lib/incus/unix.socket ] || { echo "node-up: host Incus socket /var/lib/incus/unix.socket is missing; run: sudo bash scripts/setup-host.sh" >&2; exit 1; }
    @[ -S /var/run/docker.sock ] || { echo "node-up: host Docker socket /var/run/docker.sock is missing; start Docker on the host" >&2; exit 1; }
    @for dir in /var/lib/pelican /var/lib/pelican/volumes /var/lib/pelican/archives /var/lib/pelican/backups /tmp/pelican; do \
        [ -d "$dir" ] && [ "$(stat -c %u "$dir")" = 10005 ] || { echo "node-up: $dir is missing or not owned by the Wings uid 10005; run: sudo bash scripts/setup-host.sh" >&2; exit 1; }; \
    done
    @{{docker-cmd}} network inspect leaf-install >/dev/null 2>&1 || {{docker-cmd}} network create --driver bridge leaf-install
    {{docker-cmd}} compose --profile node build --build-arg DEV_UID=$(id -u) --build-arg DEV_GID=$(id -g)
    # The agent and Wings share uid 10005 because the node-local credential file
    # is mode 0600: the process that creates it and the process that reads it
    # must be the same user, and the agent drops every capability, so root could
    # not read a file owned by another uid. A raw run keeps CAP_CHOWN: the
    # compose services drop ALL capabilities, so they cannot hand the node's
    # volumes to uid 10005. It also installs the Wings config template into
    # node-1-wings-config and creates the credential in node-1-secrets when
    # missing.
    {{docker-cmd}} run --rm -v "$(pwd)/docker/wings-config.yml:/seed/config.yml:ro" \
        -v alkalines-leaf_node-1-wings-config:/etc/pelican \
        -v alkalines-leaf_node-1-config:/etc/leaf \
        -v alkalines-leaf_node-1-pki:/etc/leaf/pki \
        -v alkalines-leaf_node-1-state:/var/lib/leaf \
        -v alkalines-leaf_node-1-secrets:/run/secrets \
        leaf-node:dev /bin/sh -c 'set -eu; install -m 0644 /seed/config.yml /etc/pelican/config.yml; chown -R 10005:10005 /etc/leaf /var/lib/leaf /run/secrets; f=/run/secrets/wings-credential; [ -f "$f" ] || (umask 077; od -An -tx1 -N32 /dev/urandom | tr -d " \n" > "$f"); chown 10005:10005 "$f"; chmod 600 "$f"'
    # The agent refuses to serve without its own certificate and the CA that
    # verifies the panel; issue them into ./data/pki when missing, then seed
    # only the node's own identity into the node-1-pki volume.
    {{docker-cmd}} compose --profile dev run --rm -T --no-deps panel /usr/local/bin/leaf-api pki init
    [ -f data/pki/node-1.pem ] || {{docker-cmd}} compose --profile dev run --rm -T --no-deps panel /usr/local/bin/leaf-api pki issue-node node-1
    {{docker-cmd}} compose --profile node run --rm -T --no-deps --entrypoint /bin/sh -v "$(pwd)/data/pki:/seed:ro" node-agent -c 'mkdir -p /etc/leaf/pki && cp /seed/ca.pem /seed/node-1.pem /seed/node-1-key.pem /etc/leaf/pki/ && if [ -f /seed/grant-verifying-key ]; then cp /seed/grant-verifying-key /etc/leaf/pki/; fi'
    {{docker-cmd}} compose --profile node up -d --wait {{node-services}}
    @for _ in $(seq 1 120); do \
        if bash -c 'exec 3<>/dev/tcp/127.0.0.1/7171' 2>/dev/null; then \
            echo "node-up: the node runtime is ready"; exit 0; \
        fi; \
        if [ -z "$({{docker-cmd}} compose --profile node ps -q node-agent)" ]; then \
            echo "node-up: the node-agent container is not running; run just node-wings" >&2; exit 1; \
        fi; \
        sleep 1; \
    done; \
    echo "node-up: the node runtime did not become ready within 2 minutes; run just node-wings" >&2; exit 1

# Configure the host Incus daemon, data roots and install network. Run with sudo.
node-init:
    sudo bash scripts/setup-host.sh

# A shell in the node-agent container.
node-shell:
    {{docker-cmd}} compose --profile node exec node-agent bash

# Print how to open the host Incus WebUI. The panel's instances live in the
# host Incus daemon.
node-webui:
    incus config set core.https_address=:8443
    echo "node-webui: host Incus is configured; run incus webui (or open https://127.0.0.1:8443)"

# Follow the isolated node services' logs (agent, executors and Wings).
node-wings:
    {{docker-cmd}} compose --profile node logs -f {{node-services}}

# Stop the node services. Host Incus state and the named config/state volumes
# survive.
node-down:
    {{docker-cmd}} compose --profile node stop {{node-services}}

# Stop and remove the node service containers. Host Incus instances and the
# named config/state volumes survive.
node-clean:
    {{docker-cmd}} compose --profile node rm --stop --force {{node-services}}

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
