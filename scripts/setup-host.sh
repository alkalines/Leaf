#!/usr/bin/env bash
# Prepares the host for the isolated node runtime: host Incus, the data-root
# directories the node services own, the private socket directory, and the
# `leaf-install` Docker bridge. Run with sudo on the host once; it is
# idempotent.
#
# Data-root layout:
#   /var/lib/leaf/volumes   Incus pools and node volume data root (root-owned,
#                           written by the host Incus daemon)
#   /var/lib/leaf/backups   backup data root (root-owned)
#   /var/lib/pelican/volumes, /var/lib/pelican/archives,
#   /var/lib/pelican/backups, /tmp/pelican
#                           Wings paths shared by the game executor (uid 10004)
#                           and Wings (uid 10005); owned by the Wings UID, and
#                           re-run to converge content an earlier root Wings
#                           left behind
#   /run/leaf               private IPC mount point on the host
#
# The node containers keep their own named volumes for config, PKI, state and
# private IPC; these host paths are the data roots the panel assigns to pools
# and workloads.
set -euo pipefail

if [ "$(id -u)" -ne 0 ]; then
    echo "setup-host: run with sudo: sudo bash scripts/setup-host.sh" >&2
    exit 1
fi

# Service UIDs the node compose file runs the isolated services as.
WINGS_UID=10005
PELICAN_DIRS=(/var/lib/pelican /var/lib/pelican/volumes /var/lib/pelican/archives /var/lib/pelican/backups /tmp/pelican)
NODE_ROOTS=(/var/lib/leaf /var/lib/leaf/volumes /var/lib/leaf/backups /run/leaf)

if command -v apt-get >/dev/null 2>&1; then
    apt-get update
    apt-get install -y --no-install-recommends incus incus-client qemu-system-x86 qemu-utils ovmf dnsmasq-base
elif command -v pacman >/dev/null 2>&1; then
    pacman -S --needed --noconfirm incus qemu-full edk2-ovmf dnsmasq
elif command -v dnf >/dev/null 2>&1; then
    dnf install -y incus qemu-kvm qemu-img edk2-ovmf dnsmasq
else
    echo "setup-host: unsupported package manager; install Incus for your distribution and re-run the configuration steps" >&2
    exit 1
fi

systemctl enable --now incus.socket incus

for _ in $(seq 1 60); do
    [ -S /var/lib/incus/unix.socket ] && break
    sleep 1
done
if [ ! -S /var/lib/incus/unix.socket ]; then
    echo "setup-host: incus did not create /var/lib/incus/unix.socket" >&2
    exit 1
fi

if ! incus storage list --format csv 2>/dev/null | cut -d, -f1 | grep -qx leaf; then
    incus storage create leaf dir
fi
if ! incus network list --format csv 2>/dev/null | cut -d, -f1 | grep -qx incusbr0; then
    incus network create incusbr0 ipv4.address=10.210.0.1/24 ipv4.nat=true ipv6.address=none
fi
incus profile device add default root disk path=/ pool=leaf 2>/dev/null || true
incus profile device add default eth0 nic network=incusbr0 name=eth0 2>/dev/null || true
incus config set core.https_address=:8443

# Data roots the node config and Incus executor reference. The host Incus
# daemon (root) creates pools under the volumes root; backups stay separate.
install -d -m 0755 "${NODE_ROOTS[@]}"

# Wings paths are mounted at the same absolute path inside the node and on the
# host so the host Docker daemon can bind-mount server data when Wings creates
# a container. The Wings UID owns them; the game executor (uid 10004) can read
# them to validate workload roots.
install -d -m 0755 -o "${WINGS_UID}" -g "${WINGS_UID}" "${PELICAN_DIRS[@]}"
# Existing content keeps whatever owner an earlier root-run Wings gave it
# (states.json, wings.db, server volumes); converge it so the unprivileged
# Wings can still write its own state.
chown -R "${WINGS_UID}:${WINGS_UID}" /var/lib/pelican /tmp/pelican

# The Docker bridge the install containers and Wings use. `just node-up`
# creates it when missing as well; skip with a clear note when Docker is not
# reachable from this shell.
docker_cmd="${LEAF_DOCKER:-docker}"
read -r -a docker_parts <<< "$docker_cmd"
if command -v "${docker_parts[0]}" >/dev/null 2>&1 && "${docker_parts[@]}" info >/dev/null 2>&1; then
    if ! "${docker_parts[@]}" network inspect leaf-install >/dev/null 2>&1; then
        "${docker_parts[@]}" network create --driver bridge leaf-install
    fi
else
    echo "setup-host: Docker is not reachable from this shell; start Docker and run 'just node-up' to create the leaf-install bridge"
fi

echo "setup-host: host Incus is ready at /var/lib/incus/unix.socket"
echo "setup-host: data roots are ready under /var/lib/leaf and /var/lib/pelican"
if [ -S /var/lib/incus/unix.socket ]; then
    echo "setup-host: Incus socket group is $(stat -c '%g' /var/lib/incus/unix.socket); export INCUS_GID to that value when it is not the compose default 999"
fi
if [ -S /var/run/docker.sock ]; then
    echo "setup-host: Docker socket group is $(stat -c '%g' /var/run/docker.sock); export DOCKER_GID to that value when it is not the compose default 999"
fi
