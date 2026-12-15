#!/usr/bin/env bash
# Rebuild the demo data, start the stack, and capture the panel's screens.
#
# A capture needs a clean database: the first account of a fresh panel is the
# administrator, and a second run against the same database would register a
# plain user and lose the administration links. So this drops the database,
# migrates, starts the agent, API, worker and Vite dev server, captures, and
# stops what it started.
set -euo pipefail

cd "$(dirname "$0")/.."

# The docker client, matching the justfile: plain `docker`, or `sudo docker`
# for a user outside the docker group (LEAF_DOCKER, see environment.md).
read -r -a docker_cmd <<< "${LEAF_DOCKER:-docker}"

shots="frontend/screenshots"

"${docker_cmd[@]}" ps --format '{{.Names}}' | grep backend-run | xargs -r "${docker_cmd[@]}" stop >/dev/null 2>&1 || true

"${docker_cmd[@]}" compose exec -T postgres psql -U leaf -d postgres \
    -v ON_ERROR_STOP=1 \
    -c "drop database if exists leaf with (force);" \
    -c "create database leaf;"

"${docker_cmd[@]}" compose run --rm -T backend cargo run -q -p db-migration

MSYS_NO_PATHCONV=1 "${docker_cmd[@]}" compose run --rm -T -d --name leaf-capture -p 8080:8080 \
    backend bash /workspace/scripts/demo-stack.sh >/dev/null

vite=
stop() {
    if [ -n "$vite" ]; then
        kill "$vite" 2>/dev/null || true
    fi
    "${docker_cmd[@]}" rm -f leaf-capture >/dev/null 2>&1 || true
}
trap stop EXIT

echo "capture: waiting for the API"
for _ in $(seq 1 180); do
    if curl --silent --fail --output /dev/null http://127.0.0.1:8080/api/v1/health; then
        break
    fi
    sleep 1
done

echo "capture: waiting for Vite"
bun run --cwd frontend dev >/tmp/vite-capture.log 2>&1 &
vite=$!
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
