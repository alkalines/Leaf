#!/bin/sh
# Runs the panel API and the job worker in one container, forwarding both log
# streams to Docker. Passing arguments runs that command instead, so one-off
# commands such as migrations and certificate issuance keep working.
set -eu

if [ "$#" -gt 0 ]; then
    exec "$@"
fi

/usr/local/bin/leaf-worker &
worker_pid=$!
/usr/local/bin/leaf-api &
api_pid=$!

trap 'kill -TERM "$worker_pid" "$api_pid" 2>/dev/null || true' TERM INT

while kill -0 "$worker_pid" 2>/dev/null && kill -0 "$api_pid" 2>/dev/null; do
    sleep 1
done

kill -TERM "$worker_pid" "$api_pid" 2>/dev/null || true
wait "$api_pid" 2>/dev/null || true
