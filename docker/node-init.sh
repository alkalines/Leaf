#!/usr/bin/env bash
# The node runtime's bring-up: start Incus and the nested Docker daemon, then
# idempotently create the `leaf` pool, the `incusbr0` network and the default
# profile, place the Wings binary, and write `/etc/pelican/config.yml`. A
# second run changes nothing that already exists, so it is safe to re-run
# (`just node-init`) inside a live container.
#
# Two call sites: the node-init.service unit runs it on every boot, and a
# developer runs it by hand to re-run the bring-up. It must run as root:
# Incus and Docker are root daemons.
set -euo pipefail

log() { printf '\n=== node-init: %s\n' "$1"; }

if [ "$(id -u)" -ne 0 ]; then
    echo "node-init: must run as root; got uid $(id -u)" >&2
    exit 1
fi

if [ ! -d /run/systemd/system ]; then
    echo "node-init: systemd is not running in this container; it is started by the image's /sbin/init entrypoint, not by this script" >&2
    exit 1
fi

start_services() {
    log "starting incus and the nested docker daemon"
    # Incus first: the agent and every instance depend on it, and its failure
    # modes are the ones this script can diagnose.
    systemctl start incus.socket incus

    if ! systemctl start docker; then
        echo "node-init: the nested Docker daemon cannot start: Wings needs it." \
            "The usual cause is a host kernel without the modules nesting needs" \
            "(bridge, overlay, veth, iptables); load them host-side and re-run." >&2
        systemctl status docker --no-pager || true
        exit 1
    fi
    if ! timeout 60 docker info >/dev/null 2>&1; then
        echo "node-init: the nested Docker daemon started but does not answer docker info within 60s; see docker compose logs node" >&2
        exit 1
    fi
}

report_vm_availability() {
    # The container is privileged, so the device node is ours to create when
    # the host kernel has KVM. `mknod` says "File exists" when it is already
    # there (a previous run, or the runtime injected it); opening the node
    # separates "host has KVM" from "it does not" (open fails with ENODEV
    # when no KVM driver is loaded), which a permission check cannot.
    if [ ! -e /dev/kvm ]; then
        mknod /dev/kvm c 10 232 2>/dev/null || true
    fi
    # Read-only open: `3<>` would create a regular file when the node is
    # absent, and that file opens fine, reporting KVM where there is none.
    if (exec 3</dev/kvm) 2>/dev/null; then
        log "virtual machines available (the container reaches the host's /dev/kvm)"
    else
        rm -f /dev/kvm
        log "virtual machines UNAVAILABLE: the host exposes no usable /dev/kvm. Containers and game servers proceed normally; a VM launch would fail"
    fi
}

init_incus() {
    log "waiting for the incus socket"
    for _ in $(seq 1 60); do
        [ -S /var/lib/incus/unix.socket ] && break
        sleep 1
    done
    if [ ! -S /var/lib/incus/unix.socket ]; then
        echo "node-init: the Incus daemon never created its unix socket; see docker compose logs node" >&2
        exit 1
    fi

    log "pool, network and profile (idempotent)"
    if ! incus storage list --format csv 2>/dev/null | grep -q .; then
        incus storage create leaf dir
    fi
    if ! incus network list --format csv 2>/dev/null | cut -d, -f1 | grep -qx incusbr0; then
        incus network create incusbr0 ipv4.address=10.210.0.1/24 ipv4.nat=true ipv6.address=none
    fi
    # `device add` fails when the device exists, which is the idempotency guard.
    incus profile device add default root disk path=/ pool=leaf 2>/dev/null || true
    incus profile device add default eth0 nic network=incusbr0 name=eth0 2>/dev/null || true
    # Publish the Incus HTTPS API so the node's WebUI is reachable from the
    # host through the compose port, not the host Incus daemon.
    incus config set core.https_address=:8443
    incus storage list --format csv | cut -d, -f1,2
    incus network list --format csv | cut -d, -f1,2
}

wings_setup() {
    log "wings binary"
    if [ ! -x /usr/local/bin/wings ]; then
        echo "node-init: /usr/local/bin/wings is missing from the node image; rebuild it with \`just node-up\`" >&2
        exit 1
    fi
    echo "wings at /usr/local/bin/wings"

    log "wings config"
    mkdir -p /var/lib/pelican/volumes /var/lib/pelican/archives \
        /var/lib/pelican/backups /var/log/pelican /etc/pelican
    if [ ! -f /etc/pelican/config.yml ]; then
        # `remote:` points at wings-shim, which the agent serves in-process on
        # loopback. Same identity and directories as the WSL guest's config.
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
  port: 8080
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
    network_mode: leaf-wings0
    interface: 172.18.0.1
    ispn: false
    driver: bridge
  registries: {}
  tmpfs_size: 100

allowed_mounts: []
allowed_origins: []
CONFIG
        chmod 600 /etc/pelican/config.yml
    fi
}

start_services
report_vm_availability
init_incus
wings_setup
log "node runtime ready"
