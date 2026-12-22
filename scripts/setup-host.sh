#!/usr/bin/env bash
# Prepares the host Incus daemon the node container connects to. Run with sudo
# on the host once; it is idempotent.
set -euo pipefail

if [ "$(id -u)" -ne 0 ]; then
    echo "setup-host: run with sudo: sudo bash scripts/setup-host.sh" >&2
    exit 1
fi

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

# The node container mounts the host root with recursive slave propagation, so
# a filesystem mounted under a declared storage parent appears at /host without
# recreating the container.
if [ "$(findmnt -n -o PROPAGATION / 2>/dev/null)" != "shared" ]; then
    mount --make-rshared /
fi

echo "setup-host: host Incus is ready at /var/lib/incus/unix.socket; the node data port is published on 7172 with LEAF_NODE_DIRECT=1 just node-up"
