# Node runtime image: systemd as PID 1, carrying Incus (containers, and VMs
# through the host's /dev/kvm, which a privileged container sees), a nested
# Docker daemon for Wings, and the host tools incusd needs. Bring-up runs as a
# systemd unit baked in here; docker/node-init.sh is both the unit's program
# and the manual re-run entry. Runbook: docs/agents/environment.md
#
# The package set is the one scripts/setup-wsl.sh installs on the WSL2 guest,
# from the same 26.04 archive, so the container and the guest run the same
# Incus. qemu + ovmf + qemu-system-modules-spice are the three packages whose
# absence breaks VMs in ways that only surface at the first VM.

FROM ubuntu:26.04

# `container=docker` makes systemd skip units that make no sense inside a
# container (mount units for the host's own filesystems); RTMIN+3 is systemd's
# clean shutdown signal, so `docker stop` halts the node's daemons properly.
ENV container=docker
STOPSIGNAL SIGRTMIN+3

# hadolint ignore=DL3008
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        systemd systemd-sysv \
        incus incus-client \
        qemu-system-x86 qemu-utils qemu-system-modules-spice ovmf \
        dnsmasq-base dnsmasq \
        docker.io containerd \
        iproute2 rsync attr tar squashfs-tools xz-utils \
        ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    # A container needs no gettys and no logind session plumbing.
    && rm -f /lib/systemd/system/multi-user.target.wants/getty.target \
              /lib/systemd/system/multi-user.target.wants/systemd-logind.service \
    # Incus runs its own dnsmasq per network; the system unit only fights it.
    && systemctl disable dnsmasq

COPY docker/node-init.sh docker/node-agent.sh docker/node-wings.sh /usr/local/bin/
COPY docker/node-init.service /etc/systemd/system/node-init.service
RUN chmod +x /usr/local/bin/node-init.sh /usr/local/bin/node-agent.sh /usr/local/bin/node-wings.sh \
    # Enabled, not started: it runs on every boot, after the base system.
    && systemctl enable node-init.service

# The Wings binary arrives through the wings-out volume (built by
# `just wings-build`), mounted at /usr/local/bin/wings-src; node-init.sh
# copies it into place, so the runtime image needs no Go.
ENTRYPOINT ["/sbin/init"]
