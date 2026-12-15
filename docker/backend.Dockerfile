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
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        ca-certificates clang libclang-dev mold protobuf-compiler cmake perl \
        pkg-config make \
    && rm -rf /var/lib/apt/lists/*

# The channel and its components are pinned once, in backend/rust-toolchain.toml.
COPY backend/rust-toolchain.toml /tmp/toolchain/rust-toolchain.toml
RUN cd /tmp/toolchain \
    && channel="$(sed -n 's/^channel *= *"\(.*\)".*/\1/p' rust-toolchain.toml)" \
    && rustup toolchain install "$channel" --profile minimal \
        --component rustc-codegen-cranelift --component rust-src \
        --component rustfmt --component clippy

# Pinned cargo tools, in a layer no source edit can invalidate.
RUN cargo install --locked cargo-nextest --version "${NEXT_VERSION}" \
    && cargo install --locked cargo-hakari --version "${HAKARI_VERSION}"

# CARGO_HOME and CARGO_TARGET_DIR live in the cargo-cache volume. The dev user
# carries the host uid/gid, so files written into the bind mount (cargo fmt,
# hakari, gen-api) are owned by the host user and the volume is writable.
ENV CARGO_HOME=/cargo CARGO_TARGET_DIR=/cargo/target
RUN mkdir -p /cargo/target \
    && groupadd -g "${DEV_GID}" dev \
    && useradd -m -u "${DEV_UID}" -g dev -s /bin/bash dev \
    && chown -R dev:dev /cargo
USER dev
WORKDIR /workspace/backend
