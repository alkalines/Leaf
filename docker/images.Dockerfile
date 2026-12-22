# syntax=docker/dockerfile:1
# Release images, compiled inside the Docker build:
#   rust-build   compiles leaf-api, leaf-agent, leaf-worker and db-migration
#   wings-build  compiles the forked Wings
#   panel        minimal runtime carrying the panel binaries
#   node         node runtime carrying the agent, Wings, nftables and Docker CLI
#
# The panel and node targets share rust-build, so building one after the other
# reuses the cached compilation layers.

FROM rust:1-slim-bookworm AS rust-build

ARG SCCACHE_VERSION=0.19.0
ARG TARGETARCH

# cmake and perl build aws-lc-sys (tonic's tls-aws-lc feature); clang and mold
# are the linker configured in backend/.cargo/config.toml; protoc feeds the
# tonic codegen for the proto crate; curl installs sccache and util-linux
# provides flock for the sccache server lock.
# hadolint ignore=DL3008
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        ca-certificates curl util-linux clang libclang-dev mold \
        protobuf-compiler cmake perl pkg-config make \
    && rm -rf /var/lib/apt/lists/*

# Pinned sccache from the official musl release, verified by architecture.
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
# The sccache cache mount is bounded to 4 GiB and the scratch target directory
# is removed before the layer finishes, so the builder cannot keep an unbounded
# Cargo target tree.
ENV SQLX_OFFLINE=true \
    CARGO_INCREMENTAL=0 \
    CARGO_TARGET_DIR=/tmp/leaf-target \
    LEAF_SCCACHE_DIR=/sccache \
    LEAF_SCCACHE_CACHE_SIZE=4G \
    SCCACHE_DIR=/sccache \
    SCCACHE_CACHE_SIZE=4G \
    SCCACHE_CLIENT_SIDE=1 \
    SCCACHE_SERVER_UDS=/sccache/sccache.sock
WORKDIR /workspace/backend
COPY backend/ /workspace/backend/
# The Cargo registry, git checkouts and sccache cache live in BuildKit cache
# mounts, so rebuilding after a source edit reuses downloaded crates and cached
# library compilations. The binaries are copied out of the scratch target into
# the layer for the runtime images; neither the scratch target nor the cache
# enters the runtime images.
RUN --mount=type=cache,id=leaf-sccache,target=/sccache,sharing=locked \
    --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/usr/local/cargo/git,sharing=locked \
    cargo build --release --locked \
        -p leaf-api -p leaf-agent -p leaf-worker -p db-migration \
    && mkdir -p /out/bin \
    && cp /tmp/leaf-target/release/leaf-api \
          /tmp/leaf-target/release/leaf-agent \
          /tmp/leaf-target/release/leaf-worker \
          /tmp/leaf-target/release/db-migration \
          /out/bin/ \
    && (sccache --stop-server >/dev/null 2>&1 || true) \
    && rm -rf /tmp/leaf-target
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

# Node runtime image: the agent starts and supervises Wings, renders the Wings
# configuration from the panel's desired configuration, and logs both to
# Docker. Incus and Docker live on the host; the container mounts the host root
# at /host and reaches their sockets there. The Docker CLI provisions
# per-container bridge networks and nftables provides the node firewall.
# Runbook: docs/agents/environment.md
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
