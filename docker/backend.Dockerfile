# syntax=docker/dockerfile:1

# Backend toolchain image: pinned nightly with the Cranelift codegen backend,
# mold, protoc and the pinned cargo tools, including cargo-watch for the
# live-reload dev stack. Source is bind-mounted at run time, so editing code
# never rebuilds the image. Runbook: docs/agents/environment.md

FROM rust:1-slim-bookworm

ARG DEV_UID=1000
ARG DEV_GID=1000
ARG NEXT_VERSION=0.9.154
ARG HAKARI_VERSION=0.9.39
ARG CARGO_WATCH_VERSION=8.5.3
ARG SCCACHE_VERSION=0.19.0
ARG TARGETARCH

# cmake and perl build aws-lc-sys (tonic's tls-aws-lc feature); clang and mold
# are the linker configured in backend/.cargo/config.toml; protoc feeds the
# tonic codegen for the proto crate; curl installs sccache and util-linux
# provides flock for the shared cache server lock.
# hadolint ignore=DL3008
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        ca-certificates curl util-linux clang libclang-dev mold \
        protobuf-compiler cmake perl pkg-config make \
    && rm -rf /var/lib/apt/lists/*

# Pinned sccache from the official musl release, verified by architecture.
# Host-native builds use the same version so they share one client/server
# protocol and one local disk cache.
RUN case "${TARGETARCH:-amd64}" in \
        amd64) sccache_arch="x86_64"; sccache_sha="aa73c7270c997894038c0d8f0d297865f57569e1687883322bc431713d4bb9dd" ;; \
        arm64) sccache_arch="aarch64"; sccache_sha="3e47fc4a71b1ddd1b4294a0de9d34498922fdf41e3cd0bda5df3954e3d6deb9d" ;; \
        *) echo "unsupported architecture: ${TARGETARCH}" >&2; exit 1 ;; \
    esac \
    && curl -fsSL "https://github.com/mozilla/sccache/releases/download/v${SCCACHE_VERSION}/sccache-v${SCCACHE_VERSION}-${sccache_arch}-unknown-linux-musl.tar.gz" -o /tmp/sccache.tar.gz \
    && echo "${sccache_sha}  /tmp/sccache.tar.gz" | sha256sum -c - \
    && tar -xzf /tmp/sccache.tar.gz -C /tmp \
    && install -m 0755 "/tmp/sccache-v${SCCACHE_VERSION}-${sccache_arch}-unknown-linux-musl/sccache" /usr/local/bin/sccache \
    && rm -rf /tmp/sccache*

# Pinned cargo tools first, built with the base stable toolchain into
# /usr/local/cargo (image layer). This must happen before CARGO_HOME moves to
# the cargo-cache volume, whose mount would shadow anything installed there,
# and before the pinned nightly becomes the default toolchain.
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/usr/local/cargo/git,sharing=locked \
    cargo install --locked cargo-nextest --version "${NEXT_VERSION}" \
    && cargo install --locked cargo-hakari --version "${HAKARI_VERSION}" \
    && cargo install --locked cargo-watch --version "${CARGO_WATCH_VERSION}"

# The channel and its components are pinned once, in backend/rust-toolchain.toml.
# `rustup default` makes the pinned nightly the fallback toolchain; at run time
# the bind-mounted rust-toolchain.toml in the workdir resolves to the same
# channel, already installed, so no run-time install is attempted.
COPY backend/rust-toolchain.toml /tmp/toolchain/rust-toolchain.toml
RUN channel="$(sed -n 's/^channel *= *"\(.*\)".*/\1/p' /tmp/toolchain/rust-toolchain.toml)" \
    && rustup toolchain install "$channel" --profile minimal \
        --component rustc-codegen-cranelift --component rust-src \
        --component rustfmt --component clippy \
    && rustup default "$channel" \
    && rm -rf /tmp/toolchain

# CARGO_HOME and CARGO_TARGET_DIR live in the cargo-cache volume. The dev user
# carries the host uid/gid, so files written into the bind mount (cargo fmt,
# hakari, gen-api) are owned by the host user and the volume is writable.
# CARGO_INCREMENTAL=0 stops incremental artifacts in the volume; sccache is
# configured by backend/.cargo/sccache-wrapper.sh and the compose mount.
#
# SQLX_OFFLINE: `apalis-postgres` checks its SQL with `query_file!` macros at
# compile time and ships a `.sqlx` cache; without this the macros demand a live
# Postgres and a clean checkout cannot compile. Runtime queries are unaffected.
ENV CARGO_HOME=/cargo CARGO_TARGET_DIR=/cargo/target SQLX_OFFLINE=true CARGO_INCREMENTAL=0
RUN mkdir -p /cargo/target \
    && groupadd -g "${DEV_GID}" dev \
    && useradd -l -m -u "${DEV_UID}" -g dev -s /bin/bash dev \
    && chown -R dev:dev /cargo
# The base image leaves HOME pointing at /root; the dev user needs its own
# home so the sccache wrapper can create ~/.cache/leaf-sccache without root.
ENV HOME=/home/dev
USER dev
WORKDIR /workspace/backend
