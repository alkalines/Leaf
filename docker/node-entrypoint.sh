#!/usr/bin/env bash
# Runs the real-provider agent and the Wings fork as foreground children so both
# log to Docker. Incus and Docker live on the host; the container reaches them
# through the mounted unix sockets.
set -euo pipefail

if [ ! -S /var/lib/incus/unix.socket ]; then
    echo "node-entrypoint: host Incus socket /var/lib/incus/unix.socket is missing; run sudo bash scripts/setup-host.sh on the host" >&2
    exit 1
fi
if [ ! -S /var/run/docker.sock ]; then
    echo "node-entrypoint: host Docker socket /var/run/docker.sock is missing; start Docker on the host" >&2
    exit 1
fi

mkdir -p /var/lib/pelican/volumes /var/lib/pelican/archives \
    /var/lib/pelican/backups /var/log/pelican /etc/pelican
# The config is generated from this image, so rewrite it on every start and let
# config changes in the node image take effect on an existing host directory.
cat > /etc/pelican/config.yml << 'CONFIG'
app_name: leaf
uuid: 00000000-0000-0000-0000-000000000001
token_id: leaf-dev-node
token: leaf-dev-token

remote: http://127.0.0.1:8081
remote_query:
  timeout: 10
  boot_servers_per_page: 50

api:
  host: 127.0.0.1
  port: 8082
  ssl:
    enabled: false
    cert: ""
    key: ""

system:
  root_directory: /var/lib/pelican
  log_directory: /var/log/pelican
  data: /var/lib/pelican/volumes
  archive_directory: /var/lib/pelican/archives
  backup_directory: /var/lib/pelican/backups
  tmp_directory: /tmp/pelican
  username: root
  timezone: America/Sao_Paulo
  user:
    uid: 0
    gid: 0
  disk_check_interval: 0
  check_permissions_on_boot: false
  enable_log_rotate: false
  crash_detection:
    enabled: false
  sftp:
    bind_address: 127.0.0.1
    bind_port: 2022

docker:
  network:
    name: leaf-wings0
    # Install containers run on Docker's default IPv4 bridge: a host without
    # working IPv6 forwarding/NAT for Docker bridges makes every download stall
    # until the TCP connect timeout. Game servers still get their per-instance
    # network from the provider.
    network_mode: bridge
    ispn: false
    driver: bridge
    interfaces:
      v4:
        subnet: 172.30.0.0/16
        gateway: 172.30.0.1
      v6:
        subnet: fdba:17c8:6c94::/64
        gateway: fdba:17c8:6c94::1011
  registries: {}
  tmpfs_size: 100

allowed_mounts: []
allowed_origins: []
CONFIG
chmod 600 /etc/pelican/config.yml

/usr/local/bin/wings --config /etc/pelican/config.yml &
wings_pid=$!
/usr/local/bin/leaf-agent &
agent_pid=$!

trap 'kill -TERM "$wings_pid" "$agent_pid" 2>/dev/null || true' TERM INT

while kill -0 "$wings_pid" 2>/dev/null && kill -0 "$agent_pid" 2>/dev/null; do
    sleep 1
done

kill -TERM "$wings_pid" "$agent_pid" 2>/dev/null || true
wait "$agent_pid" 2>/dev/null || true
