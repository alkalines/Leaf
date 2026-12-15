# Base specification

What to build in each phase. Order and status live in `TODO.md`; this file only describes. Each phase ends with a **Done when** criterion.

Until Phase 8, `just verify` runs only the steps that already exist; E2E enters it at the end of Phase 8 (API) and Phase 9 (browser).

## Phase 0: Scaffold and initial commit

Builds the whole monorepo, with all folders, crates and configs, compiling and with no logic.

### Repository
- `git init -b main` (if not a repository yet).
- `.gitignore`: `target/`, `node_modules/`, `dist/`, `.env`, `data/`, `playwright-report/`, `test-results/`, `*.log`.
- `.editorconfig` (UTF-8, LF, 4 spaces in Rust, 2 in TS/JSON/YAML/TOML).
- `CLAUDE.md` as a symbolic link to `AGENTS.md` (`ln -s AGENTS.md CLAUDE.md`).
- `node/wings/`: Wings fork as a git submodule. Ask the user for the fork URL. Without an answer, create `node/wings/README.md` explaining that the submodule goes there (`git submodule add <url> node/wings`) and note it in Notes in `TODO.md`.

### Backend
- `backend/rust-toolchain.toml`:
  ```toml
  [toolchain]
  channel = "nightly"
  components = ["rustc-codegen-cranelift-preview", "rust-src", "rustfmt", "clippy"]
  ```
- `backend/.cargo/config.toml`:
  ```toml
  [unstable]
  codegen-backend = true

  [profile.dev]
  codegen-backend = "cranelift"
  debug = "line-tables-only"

  # external dependencies: LLVM + light optimization
  [profile.dev.package."*"]
  codegen-backend = "llvm"
  opt-level = 1

  [target.x86_64-unknown-linux-gnu]
  linker = "clang"
  rustflags = ["-C", "link-arg=-fuse-ld=mold"]
  ```
  Release stays on the default LLVM. If cargo refuses the per-package override, remove the block and note it in Notes; if a crate fails on Cranelift, override that crate only.
- `backend/Cargo.toml`: `[workspace]` with `resolver = "3"`, `members` with every crate in the map in `docs/agents/architecture.md`, `[workspace.package]` (edition, license, `publish = false`), `[workspace.lints]` (rust: `unsafe_code = "forbid"`; clippy: `all` and `pedantic` as warn) and `[workspace.dependencies]` with the internal crates by `path`.
- Every crate created with `cargo new --lib` (or `--bin` in `bins/*`) in its layer's folder, with:
  - `Cargo.toml` using `.workspace = true` and `[lints] workspace = true`;
  - the **internal** dependencies already declared per the graph in `docs/agents/architecture.md`, so the graph holds from the first commit;
  - `src/lib.rs` (or `main.rs`) with a `//!` doc comment stating the crate's responsibility, taken from the crate map.
- Crates with an already reserved feature: `domain-*` with `fakes = []`; `agent-core` with `mock = []`; `persistence` with `db-tests = []`.
- External dependencies in `[workspace.dependencies]` (via `cargo add`, which picks the current version): `tokio`, `async-trait`, `futures`, `axum` (ws, macros), `tower`, `tower-http` (cors, trace, compression-gzip, timeout), `tower_governor`, `sea-orm` 2.x (sqlx-postgres, runtime-tokio-rustls, macros), `sea-orm-migration`, `tonic` (TLS rustls), `prost`, `tonic-prost`, `tonic-health`, `tonic-reflection`, `tonic-prost-build`, `rcgen`, `tower-sessions`, `axum-login`, `argon2`, `totp-rs`, `oauth2`, `apalis`, `apalis-postgres`, `reqwest` (rustls, json), `tokio-tungstenite`, `incus-client`, `utoipa`, `utoipa-axum`, `serde`, `serde_json`, `thiserror`, `anyhow`, `uuid` (v7, serde), `jiff`, `garde`, `tracing`, `tracing-subscriber` (env-filter), `figment`, `dotenvy`. Each crate pulls only the externals it will use in its phase.
- `cargo hakari init` (creates the `workspace-hack` crate) and `cargo hakari generate`.
- `backend/bacon.toml` with the jobs `check`, `clippy` and `test`.

### Frontend
```bash
cd frontend
bun create vite . --template react-ts
bun add @tanstack/react-router @tanstack/react-query @tanstack/react-form @tanstack/react-table \
        zod lucide-react sonner recharts @xterm/xterm @xterm/addon-fit @novnc/novnc \
        tailwindcss @tailwindcss/vite
bun add -d @tanstack/router-plugin @tanstack/react-query-devtools @tanstack/react-router-devtools \
        @hey-api/openapi-ts @biomejs/biome vitest @playwright/test
bunx shadcn@latest init
bunx biome init
```
- Delete the ESLint the template brings; the linter is Biome.
- `vite.config.ts` and folder structure per `docs/agents/frontend.md`, with `.gitkeep` in empty folders.
- Minimal route (`__root.tsx` + `index.tsx` with a placeholder) so the build passes.
- Scripts in `package.json`: `dev`, `build`, `preview`, `gen:api`, `lint` (`biome check`), `test` (`vitest run`), `test:e2e` (`playwright test`).

### Root
- `docker-compose.yml`: Postgres 17 with a named volume and healthcheck.
- `.env.example`: `DATABASE_URL`, `API_BIND`, `SESSION_SECRET`, `PKI_DIR`, `E2E_API_URL`, `RUST_LOG`.
- `justfile` with the recipes: `dev-db`, `migrate`, `api`, `worker`, `agent` (mock), `agent-real`, `wings`, `web`, `gen-api`, `hakari`, `fmt`, `lint`, `test` (`cargo nextest run --workspace --no-tests=pass`), `test-db`, `e2e`, `verify` (fmt check + lint + test + test-db + e2e). A future-phase recipe prints `pending: phase N` and exits with code 0.
- Initial `README.md`: one line about the project, prerequisites (clang, mold, protobuf-compiler, Docker, Go, Bun, `cargo-hakari`, `cargo-nextest`, `just`, `bacon`) and `just --list`.

### Initial commit
1. `cargo build`, `cargo hakari verify`, `cargo clippy --workspace`, `bun run build` and `bun run lint` pass.
2. Mark the Phase 0 items in `TODO.md`.
3. `git add -A` and `git commit -m "chore: initial monorepo scaffold"`.

**Done when:** the checks above pass, `just --list` shows every recipe, `git log` shows the initial commit and `git status` is clean.

## Phase 1: Domain
`kernel`, `domain-*` and their `fakes`. `Server` has a state machine: `provisioning → running ⇄ stopped`, and from any state to `error` or `deleting`.

**Done when:** `just test` green, covering every valid and invalid transition and every value object.

## Phase 2: Persistence
`db-entities`, `db-migration`, `persistence`. Tables (all with `id` uuid v7, `created_at`, `updated_at`):
- `users`: unique email, password_hash, totp_secret?, is_admin
- `nodes`: name, fqdn, grpc_port, location, cert_fingerprint?, status, last_seen_at?
- `servers`: owner_id, node_id, name, kind, status, cpu_cores, memory_mb, disk_gb, image, extras (jsonb), external_id?, error_reason?
- `allocations`: node_id, ip, port, server_id?
- `power_actions`: server_id, requested_by, action, status, error?

**Done when:** `just migrate` creates the tables and `just test-db` passes every repository's contract suite.

## Phase 3: Proto
`proto/agent/v1/agent.proto`, `package agent.v1`:
```proto
service NodeAgent {
  rpc GetNodeInfo(GetNodeInfoRequest) returns (NodeInfo);
  rpc StreamNodeStats(StreamNodeStatsRequest) returns (stream NodeStats);
  rpc CreateInstance(CreateInstanceRequest) returns (stream ProvisionProgress);
  rpc DeleteInstance(DeleteInstanceRequest) returns (DeleteInstanceResponse);
  rpc PowerAction(PowerActionRequest) returns (PowerActionResponse);
  rpc GetInstanceStatus(GetInstanceStatusRequest) returns (InstanceStatus);
  rpc StreamInstanceStats(StreamInstanceStatsRequest) returns (stream InstanceStats);
  rpc Console(stream ConsoleInput) returns (stream ConsoleOutput);
}
```
`InstanceKind { VM, CONTAINER, GAME }`; the spec has cpu, memory, disk, image/egg and `map<string,string> extras`. Include `grpc.health.v1`.

**Done when:** `cargo build -p proto` generates client and server.

## Phase 4: Agent in mock mode
`agent-core` (port, registry, `MockProvider`), `agent-grpc`, `bins/agent` (config, mandatory mTLS, health, reflection). Details in `docs/agents/node.md`.

**Done when:** unit tests green and `grpcurl` with the dev certificates gets a response from `GetNodeInfo` and `StreamInstanceStats`.

## Phase 5: Panel infrastructure
`pki` (`init`, `issue_node_cert`, `issue_panel_client_cert`, in `PKI_DIR`), `agent-client` (`AgentPool`, lazy with reconnection), `crypto`, `jobs`.

**Done when:** tests green and `AgentPool` passes the `NodeGateway` contract suite against the mock agent.

## Phase 6: Services
`app-auth`, `app-nodes`, `app-servers` (including `ProvisioningService`).

**Done when:** `just test` green, with every use case tested over fakes.

## Phase 7: HTTP and binaries
- `http-*` per `docs/agents/rest-api.md`.
- `bins/api`: sessions with `tower-sessions` + `axum-login`, CORS, trace, compression, timeout, rate limit on `POST /sessions`, `GET /api/openapi.json`, subcommands `pki init` and `pki issue-node <name>`.
- `bins/worker`: jobs `ProvisionServer`, `DeleteServer` and `PowerAction` with retry and backoff; `NodeHeartbeat` every 30s.

**Done when:** router tests green and the generated OpenAPI is valid.

## Phase 8: API E2E
`e2e` crate and the API part of `just e2e`, per `docs/agents/testing.md`.

**Done when:** `just e2e` (API part) green from scratch.

## Phase 9: Frontend
Screens per `docs/agents/frontend.md`, and Playwright entering `just e2e`.

**Done when:** `just verify` green, including the browser E2E.

## Phase 10: Real providers
- `provider-incus`: container `status`, `power`, `create` and `delete`.
- `provider-wings` + `wings-shim`: first capture in the fork the endpoints of the `remote` package in `ENDPOINTS.md`; then implement the minimum for Wings to boot and create a server.

**Done when:** unit tests green with `IncusApi`/`WingsClient` fakes, and `just agent-real` comes up with the real providers registered.

## Phase 11: Documentation
README with prerequisites, first setup, crate diagram, how to add a provider, and the Incus + Docker firewall fix.

**Done when:** following only the README on a clean machine, `just verify` goes green.

## Out of scope
Billing; full VMs on Incus; changes to the Wings fork beyond pointing the "remote" at the shim; a working noVNC; production deployment.
