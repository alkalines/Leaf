#!/bin/bash
# Horde test runner. Runs inside the leaf-horde-runner image.
# Mounts: repo read-only at /src, candidate patches at /patches:ro, build cache at /cargo.
# Args: comma-separated package list (e.g. domain-access,app-access,http-access).
# Optional TEST_NAME selects one integration test binary per package (pkg:test form).
set -u
WORK=/tmp/work
rm -rf "$WORK" && mkdir -p "$WORK"
tar -C /src --exclude='./backend/target' --exclude='./frontend/node_modules' --exclude='./.git' --exclude='./.scratch' -cf - . 2>/dev/null | tar -C "$WORK" -xf - 2>/dev/null
cd "$WORK"
for p in ${PATCHES:-}; do
  git apply --whitespace=nowarn "$p" 2>/dev/null \
    || git apply --ignore-whitespace --whitespace=nowarn "$p" \
    || { echo "=== patch does not apply: $p"; exit 3; }
done
cd "$WORK/backend"
FAILED=0
IFS=',' read -ra SPECS <<< "${1:-}"
for c in "${SPECS[@]}"; do
  package=${c%%:*}; rest=${c#*:}; t=""
  if [ "$package" != "$rest" ]; then t=${rest%%@*}; fi
  echo "=== $c"
  if [ -z "$t" ]; then
    OUT=$(timeout -s KILL "${TEST_TIMEOUT:-900}" cargo nextest run -p "$package" --no-tests=fail 2>&1)
  else
    OUT=$(timeout -s KILL "${TEST_TIMEOUT:-900}" cargo nextest run -p "$package" --test "$t" --no-tests=fail 2>&1)
  fi
  RC=$?
  echo "$OUT" | tail -80
  if [ $RC -ne 0 ]; then FAILED=1; fi
done
echo "=== horde verdict: $([ $FAILED -eq 0 ] && echo PASS || echo FAIL)"
exit $FAILED
