#!/usr/bin/env bash
# The backend dev stack: migrations, development certificates, then the mock
# agent, the panel API and the job worker under one supervisor loop.
#
# Runs as the compose `panel` service (`just dev-up`). The compose environment
# already carries each binary's `API_`, `AGENT_` and `WORKER_` variables, so
# this script only sequences the steps and the children inherit them. If any
# child exits, the container stops and prints the log that names it.
set -euo pipefail

cd /workspace/backend

database_url="${DATABASE_URL:-postgres://leaf:leaf@postgres:5432/leaf}"
pki_dir="${API_PKI_DIR:-/workspace/backend/data/pki}"
export API_SESSION_COOKIE_SECURE="${API_SESSION_COOKIE_SECURE:-false}"
node_name="${AGENT_NODE_ID:-agent}"

tmp="$(mktemp -d)"
pids=()

log() { printf 'stack: %s\n' "$*"; }

cleanup() {
    local status=$?

    for pid in "${pids[@]}"; do
        kill "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
    done

    if [ "$status" -ne 0 ]; then
        echo "stack: exiting (status $status); recent logs:" >&2
        for log_file in "$tmp"/*.log; do
            [ -f "$log_file" ] || continue
            echo "--- ${log_file##*/}" >&2
            tail -50 "$log_file" >&2
        done
    fi

    rm -rf "$tmp"
    exit "$status"
}
trap cleanup EXIT INT TERM

log "applying migrations"
DATABASE_URL="$database_url" cargo run -q -p db-migration

# `pki init` regenerates the CA, which would invalidate every issued
# certificate, so both commands run only when their files are missing.
log "preparing the development certificates"
mkdir -p "$pki_dir"
[ -f "$pki_dir/ca.pem" ] || cargo run -q -p leaf-api -- pki init
[ -f "$pki_dir/$node_name.pem" ] || cargo run -q -p leaf-api -- pki issue-node "$node_name"

log "starting the mock agent"
cargo run -q -p leaf-agent >"$tmp/agent.log" 2>&1 &
pids+=($!)

log "starting the API"
cargo run -q -p leaf-api >"$tmp/api.log" 2>&1 &
pids+=($!)

log "starting the worker"
cargo run -q -p leaf-worker >"$tmp/worker.log" 2>&1 &
pids+=($!)

log "up; agent, API and worker are running"
wait -n
# Any child exit — success or failure — means the stack is down. A non-zero
# `wait` already left through the trap; a zero one falls through to here.
exit 1
