#!/usr/bin/env bash
# Rebuild the demo data, start the backend dev stack, and capture the panel's
# screens.
#
# A capture needs a clean database: the first account of a fresh panel is the
# administrator, and a second run against the same database would register a
# plain user and lose the administration links. So this stops the stack, drops
# the database, brings the stack back (which migrates and seeds the mock node),
# starts the Vite dev server, captures, and stops the stack again.
set -euo pipefail

cd "$(dirname "$0")/.."

# The docker client, matching the justfile: plain `docker`, or `sudo docker`
# for a user outside the docker group (LEAF_DOCKER, see environment.md).
read -r -a docker_cmd <<< "${LEAF_DOCKER:-docker}"

shots="frontend/screenshots"
"${docker_cmd[@]}" compose --profile dev stop panel agent worker >/dev/null 2>&1 || true

"${docker_cmd[@]}" compose --profile dev build --build-arg DEV_UID=$(id -u) --build-arg DEV_GID=$(id -g) panel
"${docker_cmd[@]}" compose up -d --wait postgres

"${docker_cmd[@]}" compose exec -T postgres psql -U leaf -d postgres \
    -v ON_ERROR_STOP=1 \
    -c "drop database if exists leaf with (force);" \
    -c "create database leaf;"

# The stack runs prebuilt binaries: issue the certificates when missing, apply
# the migrations, then start the panel, agent and worker services. The mock
# node record is seeded below, the way `just dev-up` does.
mkdir -p data/pki
[ -f data/pki/ca.pem ] || "${docker_cmd[@]}" compose --profile dev run --rm -T --no-deps panel /usr/local/bin/leaf-api pki init
[ -f data/pki/agent.pem ] || "${docker_cmd[@]}" compose --profile dev run --rm -T --no-deps panel /usr/local/bin/leaf-api pki issue-node agent
"${docker_cmd[@]}" compose --profile dev run --rm -T --no-deps panel /usr/local/bin/db-migration
"${docker_cmd[@]}" compose --profile dev up -d panel agent worker
for _ in $(seq 1 120); do
    if curl --silent --fail --output /dev/null http://127.0.0.1:8080/api/v1/health; then
        break
    fi
    sleep 1
done
curl --silent --fail --output /dev/null http://127.0.0.1:8080/api/v1/health

vite=
stop() {
    if [ -n "$vite" ]; then
        kill "$vite" 2>/dev/null || true
    fi
    "${docker_cmd[@]}" compose --profile dev stop panel agent worker >/dev/null 2>&1 || true
}
trap stop EXIT

echo "capture: waiting for Vite"
bun run --cwd frontend dev >/tmp/vite-capture.log 2>&1 &
for _ in $(seq 1 120); do
    if curl --silent --fail --output /dev/null http://localhost:5173/; then
        break
    fi
    sleep 1
done

echo "capture: taking the screens"
rm -rf "$shots"
mkdir -p "$shots"
(
    cd frontend
    E2E_FRONT_URL=http://localhost:5173 \
        bunx playwright test --config playwright.capture.config.ts
)

echo "capture: $(ls "$shots" | wc -l) screens in $shots"
