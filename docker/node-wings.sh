#!/usr/bin/env bash
# Runs the Wings fork inside the node container, as root, against the shim the
# real-provider agent serves (started by `just agent-real`): Wings fetches its
# server list from `remote:` in /etc/pelican/config.yml, which node-init.sh
# points at the shim's loopback address.
#
# The binary comes from the shared wings-out volume, copied into
# /usr/local/bin/wings by node-init.sh; this image has no Go at runtime.
set -euo pipefail

wings=/usr/local/bin/wings
config=/etc/pelican/config.yml

if [ ! -x "$wings" ]; then
    echo "node-wings: $wings is missing; run \`just wings-build\` then \`just node-init\`" >&2
    exit 1
fi
if [ ! -f "$config" ]; then
    echo "node-wings: $config is missing; run \`just node-up\`" >&2
    exit 1
fi

exec "$wings" --config "$config" --debug
