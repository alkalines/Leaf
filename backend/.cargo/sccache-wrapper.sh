#!/usr/bin/env bash
# Cargo rustc-wrapper that routes compilation through sccache with one bounded
# cache shared by host-native builds and the toolchain container. Falls back to
# the original compiler command when sccache is missing or disabled.
set -euo pipefail

if [ "${SCCACHE_DISABLE:-}" = "1" ] || ! command -v sccache >/dev/null 2>&1; then
    exec "$@"
fi

cache_dir="${LEAF_SCCACHE_DIR:-${HOME}/.cache/leaf-sccache}"
if ! mkdir -p "$cache_dir" 2>/dev/null || [ ! -w "$cache_dir" ]; then
    exec "$@"
fi
cache_dir="$(cd "$cache_dir" && pwd)"

export SCCACHE_DIR="$cache_dir"
export SCCACHE_CACHE_SIZE="${LEAF_SCCACHE_CACHE_SIZE:-10G}"
# The compiler runs in the client namespace so a server started on the host or
# in the container can serve the other side without path or toolchain drift.
export SCCACHE_CLIENT_SIDE=1
export SCCACHE_SERVER_UDS="${SCCACHE_SERVER_UDS:-${cache_dir}/sccache.sock}"

# sccache's local disk cache allows only one server. Ask the server for its
# mode without starting one; a null mode means no server answered.
server_running() {
    local stats
    stats="$(sccache --show-stats --stats-format json 2>/dev/null || true)"
    case "$stats" in
        *'"effective_cache_mode":null'*) return 1 ;;
        *'"effective_cache_mode":'*) return 0 ;;
        *) return 1 ;;
    esac
}

if ! server_running && command -v flock >/dev/null 2>&1; then
    lock_file="${cache_dir}/sccache.lock"
    exec 9>"$lock_file"
    flock 9
    if ! server_running; then
        if ! sccache --start-server >/dev/null 2>&1; then
            flock -u 9
            exec 9>&-
            exec "$@"
        fi
    fi
    flock -u 9
    exec 9>&-
fi

exec sccache "$@"
