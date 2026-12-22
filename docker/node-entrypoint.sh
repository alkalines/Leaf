#!/usr/bin/env bash
# Starts the real-provider agent. The agent renders the Wings configuration and
# supervises Wings as a child process, so both log to Docker. Incus and Docker
# live on the host; the container reaches them through the host root mount at
# /host and the sockets below it.
set -euo pipefail

if [ ! -S /host/var/lib/incus/unix.socket ]; then
    echo "node-entrypoint: host Incus socket /host/var/lib/incus/unix.socket is missing; run sudo bash scripts/setup-host.sh on the host" >&2
    exit 1
fi
if [ ! -S /host/var/run/docker.sock ]; then
    echo "node-entrypoint: host Docker socket /host/var/run/docker.sock is missing; start Docker on the host" >&2
    exit 1
fi

exec /usr/local/bin/leaf-agent
