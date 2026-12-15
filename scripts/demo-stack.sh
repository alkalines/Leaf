#!/usr/bin/env bash
# The demo stack: agent, API and worker in one container, with the API published
# so the host's Vite dev server can proxy to it. Used for screenshots, not CI.
set -euo pipefail

cd /workspace/backend

tmp="$(mktemp -d)"
pids=()
pki_dir="/workspace/data/pki"
database_url="postgres://leaf:leaf@postgres:5432/leaf"

cleanup() {
    for pid in "${pids[@]:-}"; do
        kill "$pid" 2>/dev/null || true
    done
}
trap cleanup EXIT INT TERM

AGENT_NODE_ID="agent" \
    AGENT_BIND="127.0.0.1:7171" \
    AGENT_PKI_DIR="$pki_dir" \
    cargo run -q -p leaf-agent -- --mock >"$tmp/agent.log" 2>&1 &
pids+=($!)

API_BIND="0.0.0.0:8080" \
    API_DATABASE_URL="$database_url" \
    API_PKI_DIR="$pki_dir" \
    API_STATS_INTERVAL_MS=200 \
    SESSION_SECRET="demo-session-secret" \
    cargo run -q -p leaf-api >"$tmp/api.log" 2>&1 &
pids+=($!)

WORKER_DATABASE_URL="$database_url" \
    WORKER_PKI_DIR="$pki_dir" \
    WORKER_HEARTBEAT_SECONDS=1 \
    WORKER_JOB_POLL_INTERVAL_MS=100 \
    cargo run -q -p leaf-worker >"$tmp/worker.log" 2>&1 &
pids+=($!)

echo "demo: agent, api and worker are starting"
wait
