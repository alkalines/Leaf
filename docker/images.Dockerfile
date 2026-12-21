# syntax=docker/dockerfile:1
# Dev stack images, compiled inside the Docker build:
#   rust-build   compiles leaf-api, leaf-agent, leaf-worker and db-migration
#   wings-build  compiles the forked Wings
#   panel        minimal runtime carrying the panel binaries
#   node         node runtime carrying the agent, Wings, nftables and Docker CLI
#
# The panel and node targets share rust-build, so building one after the other
# reuses the cached compilation layers. BUILD_PROFILE defaults to `dev`
# (Cranelift for workspace crates, see backend/.cargo/config.toml); pass
# `--build-arg BUILD_PROFILE=release` for an optimized LLVM build.

FROM rust:1-slim-bookworm AS rust-build
ARG BUILD_PROFILE=dev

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
# The Cargo registry, git checkouts and target directory live in BuildKit cache
# mounts, so rebuilding after a source edit reuses the downloaded crates and the
# compiled dependencies instead of compiling the workspace from scratch. The
# binaries are copied out of the cache mount into the layer for the runtime
# images to copy; the cache itself never enters the runtime images.
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/usr/local/cargo/git,sharing=locked \
    --mount=type=cache,target=/workspace/backend/target,sharing=locked \
    cargo build --profile "${BUILD_PROFILE}" --locked \
        -p leaf-api -p leaf-agent -p leaf-worker -p db-migration \
    && dir="$([ "${BUILD_PROFILE}" = dev ] && echo debug || echo "${BUILD_PROFILE}")" \
    && mkdir -p /out/bin \
    && cp "/workspace/backend/target/${dir}/leaf-api" \
          "/workspace/backend/target/${dir}/leaf-agent" \
          "/workspace/backend/target/${dir}/leaf-worker" \
          "/workspace/backend/target/${dir}/db-migration" \
          /out/bin/
# The panel runtime image runs as the unprivileged DEV_UID user; create the
# default `./data` directory after the build so the cargo layer stays cached.
RUN mkdir -p /out/data

FROM golang:1.27.4-bookworm AS wings-build
WORKDIR /src
COPY node/wings/ /src/
RUN --mount=type=cache,target=/root/.cache/go-build \
    --mount=type=cache,target=/go/pkg/mod \
    go build -o /out/wings ./wings.go

# The default busybox tag is the glibc variant, built on Debian trixie and
# linked against glibc 2.38+, which the bookworm-based distroless panel cannot
# load. The musl variant is built static, so it carries no libc dependency.
FROM busybox:1.36-musl AS busybox

FROM docker:27-cli AS docker-cli

FROM gcr.io/distroless/cc-debian12 AS panel
ARG DEV_UID=1000
ARG DEV_GID=1000
ENV HOME=/tmp
WORKDIR /var/lib/leaf
COPY --chmod=0755 --from=busybox /bin/busybox /usr/local/bin/busybox
COPY --chmod=0755 docker/panel-entrypoint.sh /usr/local/bin/panel-entrypoint.sh
COPY --from=rust-build /out/bin/leaf-api /usr/local/bin/leaf-api
COPY --from=rust-build /out/bin/leaf-agent /usr/local/bin/leaf-agent
COPY --from=rust-build /out/bin/leaf-worker /usr/local/bin/leaf-worker
COPY --from=rust-build /out/bin/db-migration /usr/local/bin/db-migration
COPY --chown=${DEV_UID}:${DEV_GID} --from=rust-build /out/data /var/lib/leaf/data
USER ${DEV_UID}:${DEV_GID}
ENTRYPOINT ["/usr/local/bin/busybox", "sh", "/usr/local/bin/panel-entrypoint.sh"]
CMD []

# Node runtime image: the agent and Wings run as foreground processes logging to
# Docker. Incus and Docker live on the host; the container mounts their unix
# sockets. The Docker CLI provisions per-container bridge networks and nftables
# provides the node firewall. Runbook: docs/agents/environment.md
FROM debian:bookworm-slim AS node

# hadolint ignore=DL3008
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        bash ca-certificates curl iproute2 nftables \
    && rm -rf /var/lib/apt/lists/*

COPY --chmod=0755 --from=rust-build /out/bin/leaf-agent /usr/local/bin/leaf-agent
COPY --chmod=0755 --from=wings-build /out/wings /usr/local/bin/wings
COPY --chmod=0755 --from=docker-cli /usr/local/bin/docker /usr/local/bin/docker
COPY --chmod=0755 docker/node-entrypoint.sh /usr/local/bin/node-entrypoint.sh

ENTRYPOINT ["/usr/local/bin/node-entrypoint.sh"]
