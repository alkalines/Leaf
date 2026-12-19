# syntax=docker/dockerfile:1
# Release images, compiled inside the Docker build:
#   rust-build   compiles leaf-api, leaf-agent, leaf-worker and db-migration
#   wings-build  compiles the forked Wings
#   panel        minimal runtime carrying the panel binaries
#   node         node runtime carrying the agent and Wings binaries
#
# The panel and node targets share rust-build, so building one after the other
# reuses the cached compilation layers.

FROM rust:1-slim-bookworm AS rust-build

# cmake and perl build aws-lc-sys (tonic's tls-aws-lc feature); clang and mold
# are the linker configured in backend/.cargo/config.toml; protoc feeds the
# tonic codegen for the proto crate.
# hadolint ignore=DL3008
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        ca-certificates clang libclang-dev mold protobuf-compiler cmake perl \
        pkg-config make \
    && rm -rf /var/lib/apt/lists/*

# The channel and its components are pinned once, in backend/rust-toolchain.toml.
COPY backend/rust-toolchain.toml /tmp/toolchain/rust-toolchain.toml
RUN channel="$(sed -n 's/^channel *= *"\(.*\)".*/\1/p' /tmp/toolchain/rust-toolchain.toml)" \
    && rustup toolchain install "$channel" --profile minimal \
        --component rustc-codegen-cranelift --component rust-src \
        --component rustfmt --component clippy \
    && rustup default "$channel" \
    && rm -rf /tmp/toolchain

# SQLX_OFFLINE: `apalis-postgres` checks its SQL with `query_file!` macros at
# compile time and ships a `.sqlx` cache; without this the macros demand a live
# Postgres and a clean checkout cannot compile. Runtime queries are unaffected.
ENV SQLX_OFFLINE=true
WORKDIR /workspace/backend
COPY backend/ /workspace/backend/
RUN cargo build --release --locked \
        -p leaf-api -p leaf-agent -p leaf-worker -p db-migration
# The panel runtime image runs as the unprivileged DEV_UID user; create the
# default `./data` directory after the build so the cargo layer stays cached.
RUN mkdir -p /out/data

FROM golang:1.27.4-bookworm AS wings-build
WORKDIR /src
COPY node/wings/ /src/
RUN --mount=type=cache,target=/root/.cache/go-build \
    --mount=type=cache,target=/go/pkg/mod \
    go build -o /out/wings ./wings.go

FROM gcr.io/distroless/cc-debian12 AS panel
ARG DEV_UID=1000
ARG DEV_GID=1000
ENV HOME=/tmp
WORKDIR /var/lib/leaf
COPY --from=rust-build /workspace/backend/target/release/leaf-api /usr/local/bin/leaf-api
COPY --from=rust-build /workspace/backend/target/release/leaf-agent /usr/local/bin/leaf-agent
COPY --from=rust-build /workspace/backend/target/release/leaf-worker /usr/local/bin/leaf-worker
COPY --from=rust-build /workspace/backend/target/release/db-migration /usr/local/bin/db-migration
COPY --chown=${DEV_UID}:${DEV_GID} --from=rust-build /out/data /var/lib/leaf/data
USER ${DEV_UID}:${DEV_GID}
CMD ["/usr/local/bin/leaf-api"]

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
FROM ubuntu:26.04 AS node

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

COPY --from=rust-build /workspace/backend/target/release/leaf-agent /usr/local/bin/leaf-agent
COPY --from=wings-build /out/wings /usr/local/bin/wings
COPY docker/node-init.sh docker/node-agent.sh docker/node-wings.sh /usr/local/bin/
COPY docker/node-init.service /etc/systemd/system/node-init.service
RUN chmod +x /usr/local/bin/leaf-agent /usr/local/bin/wings \
             /usr/local/bin/node-init.sh /usr/local/bin/node-agent.sh /usr/local/bin/node-wings.sh \
    # Enabled, not started: it runs on every boot, after the base system.
    && systemctl enable node-init.service

ENTRYPOINT ["/sbin/init"]
