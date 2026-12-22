#!/usr/bin/env bash
# Run a command (normally cargo) after a throttled prune of the Cargo target
# directory, so just recipes keep the toolchain volume bounded.
set -euo pipefail

script_dir="$(cd "$(dirname "$0")" && pwd)"

if [ -n "${CARGO_TARGET_DIR:-}" ] && [ -d "$CARGO_TARGET_DIR" ]; then
    if ! bash "$script_dir/cache-prune.sh" \
        --quiet \
        --target-dir "$CARGO_TARGET_DIR" \
        --max-size 15G \
        --max-age-days 14 \
        --if-older-minutes 60; then
        echo "cargo-run: cache prune failed; continuing" >&2
    fi
fi

exec "$@"
