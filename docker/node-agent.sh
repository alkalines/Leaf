#!/usr/bin/env bash
# Runs the real-provider node agent inside the node container, from the agent
# binary built into the node image: Incus through the container's own unix
# socket, Wings against the shim the agent serves in-process, gRPC on
# 0.0.0.0:7171 (which compose publishes on host loopback as 127.0.0.1:17171).
#
# The binary is compiled by docker/images.Dockerfile (`rust-build`) and copied
# into the node image; the node image carries no Rust. The certificate tree is
# the one `just agent-issue-cert` writes under ./data/pki, mounted at /data/pki.
set -euo pipefail

binary=/usr/local/bin/leaf-agent

if [ ! -x "$binary" ]; then
    echo "node-agent: $binary is missing from the node image; rebuild it with \`just node-up\`" >&2
    exit 1
fi
if [ ! -S /var/lib/incus/unix.socket ]; then
    echo "node-agent: the Incus socket is absent; is the node up (\`just node-up\`)?" >&2
    exit 1
fi

export AGENT_PROVIDER=real
export AGENT_BIND=0.0.0.0:7171
export AGENT_PKI_DIR=/data/pki

exec "$binary"
