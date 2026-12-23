#!/usr/bin/env bash
# The API end-to-end stack, inside the toolchain container.
#
# Agent, API, worker and the suite share one container so they share one network
# namespace: the panel reaches the agent at the container's hostname, and the
# suite reaches the API at 127.0.0.1. The database, migrations and certificates
# are already in place when this runs — `just e2e` does those from the host,
# where `docker compose exec postgres` is available.
#
# Every process this script starts is stopped by the trap, and the logs of a
# failed run are printed, so a red e2e names the step that broke.
set -euo pipefail

cd /workspace/backend

tmp="$(mktemp -d)"
pids=()

cleanup() {
    local status=$?

    if [ -f "$tmp/agent.pid" ]; then
        kill "$(cat "$tmp/agent.pid")" 2>/dev/null || true
    fi

    for pid in "${pids[@]}"; do
        if kill -0 "$pid" 2>/dev/null; then
            kill "$pid" 2>/dev/null || true
            wait "$pid" 2>/dev/null || true
        fi
    done

    if [ "$status" -ne 0 ]; then
        echo "e2e: failed (exit $status)" >&2
        for log in "$tmp"/*.log; do
            [ -f "$log" ] || continue
            echo "--- ${log##*/}" >&2
            tail -50 "$log" >&2
        done
    fi

    rm -rf "$tmp"
    exit "$status"
}
trap cleanup EXIT INT TERM

log() {
    echo "e2e: $*"
}

# figment reads each binary's own prefix, so the database URL and the PKI
# directory are set per process rather than exported raw: an unprefixed
# `DATABASE_URL` is invisible to the config loader.
export E2E_API_URL="${E2E_API_URL:-http://127.0.0.1:8080}"
export RUST_LOG="${RUST_LOG:-warn,leaf=info,sqlx=warn,sea_orm=warn}"
database_url="postgres://leaf:leaf@postgres:5432/leaf_e2e"
pki_dir="/workspace/data/pki"

# The suite registers a node, fetches its generated config.yml, and writes it
# here. The watcher starts or restarts the mock agent whenever the file
# changes, so the agent always enrolls with the node the panel last created.
config_file="/workspace/data/e2e-agent-config.yml"
agent_pki_dir="/workspace/data/e2e-agent-pki"
agent_pid_file="$tmp/agent.pid"
rm -f "$config_file"
rm -rf "$agent_pki_dir"

log "building the mock agent"
cargo build -q -p leaf-agent
agent_bin="${CARGO_TARGET_DIR:-/workspace/backend/target}/debug/leaf-agent"

watch_agent() {
    local last=""
    while true; do
        if [ -f "$config_file" ]; then
            local sum
            sum="$(cksum "$config_file" | cut -d' ' -f1)"
            if [ "$sum" != "$last" ]; then
                last="$sum"
                if [ -f "$agent_pid_file" ]; then
                    local old
                    old="$(cat "$agent_pid_file" 2>/dev/null || true)"
                    if [ -n "$old" ] && kill -0 "$old" 2>/dev/null; then
                        kill "$old" 2>/dev/null || true
                        wait "$old" 2>/dev/null || true
                    fi
                fi
                rm -rf "$agent_pki_dir"
                mkdir -p "$agent_pki_dir"
                AGENT_CONFIG_PATH="$config_file" \
                    AGENT_PKI_DIR="$agent_pki_dir" \
                    AGENT_PROVIDER=mock \
                    AGENT_WINGS_CONFIG_PATH="$tmp/wings-config.yml" \
                    "$agent_bin" --mock >>"$tmp/agent.log" 2>&1 &
                echo $! > "$agent_pid_file"
            fi
        fi
        sleep 0.5
    done
}

log "starting the mock agent watcher"
watch_agent &
pids+=($!)

log "starting the API"
# The API suite reaches the API on loopback inside this container. The browser
# suite runs on the host, so when the recipe publishes the port the API also has
# to accept connections arriving through it.
API_BIND="${E2E_API_BIND:-127.0.0.1:8080}" \
    API_DATABASE_URL="$database_url" \
    API_PKI_DIR="$pki_dir" \
    API_SESSION_COOKIE_SECURE=false \
    API_STATS_INTERVAL_MS=200 \
    API_MAIL__PUBLIC_URL="http://127.0.0.1:8080" \
    SESSION_SECRET="e2e-session-secret" \
    cargo run -q -p leaf-api >"$tmp/api.log" 2>&1 &
pids+=($!)

log "starting the worker"
# A one-second heartbeat keeps the suite quick; the production default is 30s.
WORKER_DATABASE_URL="$database_url" \
    WORKER_PKI_DIR="$pki_dir" \
    WORKER_HEARTBEAT_SECONDS=1 \
    WORKER_JOB_POLL_INTERVAL_MS=100 \
    cargo run -q -p leaf-worker >"$tmp/worker.log" 2>&1 &
pids+=($!)

# The toolchain image ships no HTTP client and no python, so readiness is a TCP
# probe. The health route itself is asserted by the suite's first step, which
# names it when it never answers.
wait_for_port() {
    local deadline=$((SECONDS + 180))
    local host port
    host="${E2E_API_URL#*://}"
    host="${host%%[:/]*}"
    port="${E2E_API_URL##*:}"
    port="${port%%/*}"

    while [ "$SECONDS" -lt "$deadline" ]; do
        if (echo >"/dev/tcp/$host/$port") 2>/dev/null; then
            log "the API is listening on $host:$port"
            return 0
        fi
        sleep 1
    done

    echo "e2e: the API never listened at $E2E_API_URL" >&2
    return 1
}

wait_for_port

log "running the API suite"
cargo nextest run -p e2e --features e2e

# The browser suite registers its own node through the screen. Loopback is
# refused, so it needs the container hostname the panel resolves to itself.
printf '%s\n' "$HOSTNAME" > /workspace/.e2e-node-hostname
# The browser suite signs in as the account this suite just registered, so it
# cannot start before this line.
touch /workspace/.e2e-api-done

# The browser suite runs on the host, where the browser and the Vite dev server
# live. This script keeps the stack up until that suite says it is done, which is
# how both suites share one stack instead of each building its own.
if [ -n "${E2E_HOLD_FILE:-}" ]; then
    log "holding the stack until $E2E_HOLD_FILE appears"
    while [ ! -f "$E2E_HOLD_FILE" ]; do
        sleep 1
    done
    log "the browser suite finished"
fi

log "green"
