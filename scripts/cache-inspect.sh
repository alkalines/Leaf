#!/usr/bin/env bash
# Report build cache usage on the host, in the toolchain container, in sccache
# and in Docker's builder cache.
set -euo pipefail

docker_cmd="${LEAF_DOCKER:-docker}"
sccache_dir="${LEAF_SCCACHE_DIR:-/home/${SUDO_USER:-${USER}}/.cache/leaf-sccache}"

echo "== Host build caches =="
if [ -d backend/target ]; then
    du -sh backend/target
else
    echo "backend/target: absent"
fi
if [ -d "$sccache_dir" ]; then
    du -sh "$sccache_dir"
else
    echo "$sccache_dir: absent"
fi
if [ -d "${HOME}/.cache/sccache" ]; then
    echo "legacy ~/.cache/sccache (not used by Leaf): $(du -sh "${HOME}/.cache/sccache" | awk '{print $1}')"
fi
if command -v sccache >/dev/null 2>&1; then
    echo "-- sccache stats --"
    SCCACHE_DIR="$sccache_dir" \
        SCCACHE_SERVER_UDS="$sccache_dir/sccache.sock" \
        SCCACHE_CACHE_SIZE=10G \
        sccache --show-stats 2>/dev/null | grep -E 'Cache location|Max cache size|Compile requests|Cache hits|Cache misses|Cache hits rate' || true
fi

echo "== Container and Docker caches =="
if "$docker_cmd" info >/dev/null 2>&1; then
    "$docker_cmd" compose --profile tools run --rm -T --no-deps backend bash -c '
        du -sh /cargo /cargo/target /cargo/registry 2>/dev/null || true
        sccache --show-stats 2>/dev/null | grep -E "Cache location|Max cache size|Compile requests|Cache hits|Cache misses|Cache hits rate" || true
    ' || true
    echo "-- Docker storage --"
    "$docker_cmd" system df 2>/dev/null || true
    if "$docker_cmd" buildx version >/dev/null 2>&1; then
        "$docker_cmd" buildx du 2>/dev/null || true
    fi
else
    echo "Docker daemon unavailable; skipping container and builder cache inspection"
fi
