#!/usr/bin/env bash
# The browser end-to-end suite, from the host.
#
# The stack (agent, API, worker) runs in the toolchain container, where the
# panel reaches the agent on loopback; the browser and the Vite dev server live
# on the host, because that is where the browser is. One API port is published
# so the page's `/api` proxy has something to reach.
#
# The container script keeps the stack alive until this one writes the hold
# file, so both suites share one stack and one database. Every failure path
# removes the file too, so a red run never leaves the container waiting.
set -euo pipefail

# The docker client, matching the justfile: plain `docker`, or `sudo docker`
# for a user outside the docker group (LEAF_DOCKER, see environment.md).
read -r -a docker_cmd <<< "${LEAF_DOCKER:-docker}"

cd "$(dirname "$0")/.."

hold=".e2e-hold"
api_done=".e2e-api-done"
rm -f "$hold" "$api_done"

api_url="${E2E_API_URL:-http://127.0.0.1:8080}"

# The stack runs the API suite first, then waits for the browser suite.
MSYS_NO_PATHCONV=1 "${docker_cmd[@]}" compose run --rm -T \
    -p 8080:8080 \
    -e E2E_API_BIND=0.0.0.0:8080 \
    -e E2E_HOLD_FILE=/workspace/"$hold" \
    -e E2E_API_DONE=/workspace/"$api_done" \
    backend bash /workspace/scripts/e2e-api.sh &
stack=$!

release() {
    touch "$hold"
}
trap release EXIT

echo "e2e-web: waiting for the API at $api_url"
for _ in $(seq 1 600); do
    if curl --silent --fail --output /dev/null "$api_url/api/v1/health"; then
        break
    fi
    if ! kill -0 "$stack" 2>/dev/null; then
        echo "e2e-web: the stack exited before the API answered" >&2
        wait "$stack" || true
        exit 1
    fi
    sleep 1
done

if ! curl --silent --fail --output /dev/null "$api_url/api/v1/health"; then
    echo "e2e-web: the API never listened at $api_url" >&2
    exit 1
fi

# The API suite registers the account this suite signs in as, so the browser
# waits for it to finish rather than racing it for the first account.
echo "e2e-web: waiting for the API suite"
for _ in $(seq 1 900); do
    if [ -f "$api_done" ]; then
        break
    fi
    if ! kill -0 "$stack" 2>/dev/null; then
        echo "e2e-web: the stack exited before the API suite finished" >&2
        wait "$stack" || true
        exit 1
    fi
    sleep 1
done

if [ ! -f "$api_done" ]; then
    echo "e2e-web: the API suite never finished" >&2
    exit 1
fi

node_hostname="$(cat .e2e-node-hostname)"
echo "e2e-web: running the browser suite"
status=0
E2E_API_URL="$api_url" E2E_NODE_HOSTNAME="$node_hostname" bun run --cwd frontend test:e2e || status=$?

# The container is waiting for the hold file, so it only exits once that exists.
# Writing it here, before the wait, is what lets the stack finish at all.
release

# The container reports its own status too: a red API suite has to fail the
# recipe even when the browser suite passed.
wait "$stack" || status=$?

if [ "$status" -ne 0 ]; then
    echo "e2e-web: red" >&2
    exit "$status"
fi

echo "e2e-web: green"
