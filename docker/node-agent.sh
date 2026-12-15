#!/usr/bin/env bash
# Runs the real-provider node agent inside the node container, from the
# bind-mounted checkout: Incus through the container's own unix socket, Wings
# against the shim the agent serves in-process, gRPC on 0.0.0.0:7171 (which
# compose publishes on host loopback as 127.0.0.1:17171).
#
# The binary is compiled by the backend toolchain container into the checkout
# (`just agent-build`, run automatically by `just agent-real`); the node image
# carries no Rust. The certificate tree is the one `just agent-issue-cert`
# writes: the agent's working directory there is /workspace/backend, so its
# default `./data/pki` resolves to /workspace/backend/data/pki — pinned here so
# the two agree regardless of the caller's working directory.
set -euo pipefail

binary=/workspace/backend/target/release/leaf-agent

if [ ! -x "$binary" ]; then
    echo "node-agent: $binary is not built; run \`just agent-real\` (it builds first) or \`just agent-build\`" >&2
    exit 1
fi
if [ ! -f /var/lib/incus/unix.socket ]; then
    echo "node-agent: the Incus socket is absent; is the node up (\`just node-up\`)?" >&2
    exit 1
fi

export AGENT_PROVIDER=real
export AGENT_BIND=0.0.0.0:7171
export AGENT_PKI_DIR=/workspace/backend/data/pki

exec "$binary"
