# Design

## Context

`scripts/setup-wsl.sh` currently provisions two unrelated things in one WSL2 guest: the compile toolchain (Rust nightly with Cranelift, mold, protoc, `cargo-nextest`, `cargo-hakari`, Go, Bun) and the privileged node services (Incus, Docker, a root-owned Wings). Only the first half is needed to build and test the workspace, and it is the half that a plain Linux workstation can host in containers. `backend/.cargo/config.toml` already selects the Cranelift codegen backend for the dev profile and LLVM at `opt-level = 1` for dependencies, so the image only has to provide a nightly that ships `rustc-codegen-cranelift`.

## Goals / Non-Goals

**Goals:**

- One `docker compose` command compiles, lints, formats and tests the backend, with no Rust, Go, mold or protoc on the host.
- Compilation caches survive across runs: cargo registry, git checkout and `target/` live in a named volume, so a second `just test` does not rebuild dependencies.
- The pinned toolchain stays in `backend/rust-toolchain.toml`; the image reads it instead of repeating the version.
- The image build does not depend on source files, so editing code never invalidates the image layers.

**Non-Goals:**

- Running Incus or a privileged Wings in containers; both stay on the WSL2 guest through `just incus-status` and `just wings`.
- Hot reload for the backend binaries.
- Replacing `scripts/setup-wsl.sh`; it keeps the node services.

## Decisions

- **Toolchain from `rust-toolchain.toml`, installed at build time and set as the rustup default**: the image extracts the channel from a copy of the pin file, installs it with its components, and runs `rustup default`. At run time the bind-mounted pin file in the workdir resolves to the same channel, already installed, so rustup never attempts an install inside the container. The pin has one home.
- **One volume for `CARGO_HOME` and the target directory** (`/cargo`). `target/` outside the bind mount means no root-owned artifacts and no host `target/` churn; `CARGO_HOME` there keeps the registry between runs.
- **A `dev` user created with the host uid/gid** (`--build-arg UID/GID` from `just build-toolchain`). Recipes that write into the checkout (`cargo fmt`, `cargo hakari generate`, `gen-api`) then produce files owned by the host user, and the volume is owned by the same user on first use.
- **Toolchain from `rust-toolchain.toml`**, installed by running `cargo --version` beside a copy of the file: rustup auto-installs the pinned channel and its `rustc-codegen-cranelift` component. The pin has one home.
- **`rust:1-slim-bookworm` as the base** for the official rustup layout; mold, clang, protoc, `cmake`/`perl` (for `aws-lc-sys`, pulled in by `tonic`'s `tls-aws-lc`) and `libclang-dev` come from apt.
- **`cargo-nextest` and `cargo-hakari` pinned at install time** (`0.9.154`, `0.9.39`), so the image is reproducible and the tools are present in the layer, not the volume.
- **Go builds in a stock `golang:1.27.4-bookworm` service** with `GOCACHE`/`GOMODCACHE` in volumes and the binary written to a volume, not to the bind mount: the Wings artifact the runtime uses is still the WSL one, so the Docker build only has to prove the fork compiles.
- **Cranelift is a compile-speed choice, not a runtime one.** It shortens `cargo build`/`clippy` codegen; dependency crates stay on LLVM with `opt-level = 1` per `backend/.cargo/config.toml`, and their objects are what the target volume caches.
- **The backend dev stack is one supervised container, not three services.** `panel` (profile `dev`) runs `docker/stack-init.sh`, which applies the migrations, creates the development certificates when missing, then starts the mock agent, the API and the worker as background children under `wait -n`; any child exit fails the container and the trap prints the offending log. One container means one place for `docker compose logs`, one network namespace (the API dials the agent through the container's own loopback), and no per-process terminal windows.
- **The API publishes on host loopback only** (`127.0.0.1:8080:8080`), which is what the Vite dev server's `/api` proxy targets. The agent port stays unpublished: the browser never reaches a node, and the panel reaches the agent through the compose network.
- **The dev stack binds `0.0.0.0` inside the container and uses the compose `postgres` host in its URLs** (`API_BIND`, `API_DATABASE_URL`, `AGENT_BIND`, `WORKER_DATABASE_URL`), because the old `just api` bound `127.0.0.1` inside the container with `localhost` as the database host, which could never serve the published port or reach Postgres.
- **The mock node is seeded by `dev-up`, not by the stack container**: the seed runs through `psql` after the health wait, so it lands only once the schema exists and is idempotent (`on conflict (name) do nothing`) for re-runs. The panel then dials it at `agent:7171`, the compose service name.
- **`SESSION_SECRET` from the old demo scripts is dropped**: nothing in the backend reads it (it predates `tower-sessions`'s cookie store choice), so carrying it into the new stack would be dead configuration.
- **Profile `dev` on the `panel` service** keeps a bare `docker compose up` (or `dev-db`) from starting the stack; `compose` auto-enables a profiled service when it is named explicitly, so every recipe targets `panel` by name with `--profile dev` for clarity.

## Risks / Trade-offs

- [First build is slow] → the image compiles two cargo tools and the toolchain installs nightly; both land in layers, so later builds are cached, and the volume removes the dependency rebuild that dominates the second run.
- [Docker socket access is a capability, not a given] → `just` recipes fail with a permission error when the user is not in the `docker` group; the runbook states the one-line fix (`sudo usermod -aG docker $USER`, then re-login) instead of retrying with `sudo`.
- [The Wings submodule is not always checked out] → `just wings-build` fails with Go's "no Go files" error in that state; the runbook says to run `git submodule update --init node/wings` first.
- [Volume-held caches can go stale or fill the disk] → `docker compose down --volumes` drops both, and the runbook names it as the recovery step.
