# syntax=docker/dockerfile:1

# Backend toolchain image: pinned nightly with the Cranelift codegen backend,
# mold, protoc and the pinned cargo tools. Source is bind-mounted at run time,
# so editing code never rebuilds the image. Runbook: docs/agents/environment.md

FROM rust:1-slim-bookworm

ARG DEV_UID=1000
ARG DEV_GID=1000
ARG NEXT_VERSION=0.9.154
ARG HAKARI_VERSION=0.9.39

# cmake and perl build aws-lc-sys (tonic's tls-aws-lc feature); clang and mold
# are the linker configured in backend/.cargo/config.toml; protoc feeds the
# tonic codegen for the proto crate.
# hadolint ignore=DL3008
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        ca-certificates clang libclang-dev mold protobuf-compiler cmake perl \
        pkg-config make \
    && rm -rf /var/lib/apt/lists/*

# Pinned cargo tools first, built with the base stable toolchain into
# /usr/local/cargo (image layer). This must happen before CARGO_HOME moves to
# the cargo-cache volume, whose mount would shadow anything installed there,
# and before the pinned nightly becomes the default toolchain.
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/usr/local/cargo/git,sharing=locked \
    cargo install --locked cargo-nextest --version "${NEXT_VERSION}" \
    && cargo install --locked cargo-hakari --version "${HAKARI_VERSION}"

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
#
# SQLX_OFFLINE: `apalis-postgres` checks its SQL with `query_file!` macros at
# compile time and ships a `.sqlx` cache; without this the macros demand a live
# Postgres and a clean checkout cannot compile. Runtime queries are unaffected.
ENV CARGO_HOME=/cargo CARGO_TARGET_DIR=/cargo/target SQLX_OFFLINE=true
RUN mkdir -p /cargo/target \
    && groupadd -g "${DEV_GID}" dev \
    && useradd -l -m -u "${DEV_UID}" -g dev -s /bin/bash dev \
    && chown -R dev:dev /cargo
USER dev
WORKDIR /workspace/backend
