# Especificação da base

O que construir em cada fase. A ordem e o estado ficam no `TODO.md`; este arquivo só descreve. Cada fase termina num critério **Pronto quando**.

Até a Fase 8, `just verify` roda apenas as etapas que já existem; o E2E entra nele ao fim da Fase 8 (API) e da Fase 9 (navegador).

## Fase 0: Scaffold e commit inicial

Monta o monorepo inteiro, com todas as pastas, crates e configs, compilando e sem lógica.

### Repositório
- `git init -b main` (se ainda não for um repositório).
- `.gitignore`: `target/`, `node_modules/`, `dist/`, `.env`, `data/`, `playwright-report/`, `test-results/`, `*.log`.
- `.editorconfig` (UTF-8, LF, 4 espaços em Rust, 2 em TS/JSON/YAML/TOML).
- `CLAUDE.md` como link simbólico para `AGENTS.md` (`ln -s AGENTS.md CLAUDE.md`).
- `node/wings/`: fork do Wings como git submodule. Pergunte a URL do fork ao usuário. Sem resposta, crie `node/wings/README.md` explicando que ali entra o submodule (`git submodule add <url> node/wings`) e anote em Notas no `TODO.md`.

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

  # dependências externas: LLVM + otimização leve
  [profile.dev.package."*"]
  codegen-backend = "llvm"
  opt-level = 1

  [target.x86_64-unknown-linux-gnu]
  linker = "clang"
  rustflags = ["-C", "link-arg=-fuse-ld=mold"]
  ```
  Release fica no LLVM padrão. Se o cargo recusar o override por pacote, remova o bloco e anote em Notas; se um crate falhar no Cranelift, faça override só dele.
- `backend/Cargo.toml`: `[workspace]` com `resolver = "3"`, `members` com todos os crates do mapa em `docs/agents/architecture.md`, `[workspace.package]` (edition, license, `publish = false`), `[workspace.lints]` (rust: `unsafe_code = "forbid"`; clippy: `all` e `pedantic` como warn) e `[workspace.dependencies]` com os crates internos por `path`.
- Cada crate criado com `cargo new --lib` (ou `--bin` em `bins/*`) na pasta da sua camada, com:
  - `Cargo.toml` usando `.workspace = true` e `[lints] workspace = true`;
  - as dependências **internas** já declaradas conforme o grafo de `docs/agents/architecture.md`, para o grafo valer desde o primeiro commit;
  - `src/lib.rs` (ou `main.rs`) com um doc comment `//!` dizendo a responsabilidade do crate, tirada do mapa de crates.
- Crates com feature já reservada: `domain-*` com `fakes = []`; `agent-core` com `mock = []`; `persistence` com `db-tests = []`.
- Dependências externas em `[workspace.dependencies]` (via `cargo add`, que pega a versão atual): `tokio`, `async-trait`, `futures`, `axum` (ws, macros), `tower`, `tower-http` (cors, trace, compression-gzip, timeout), `tower_governor`, `sea-orm` 2.x (sqlx-postgres, runtime-tokio-rustls, macros), `sea-orm-migration`, `tonic` (TLS rustls), `prost`, `tonic-prost`, `tonic-health`, `tonic-reflection`, `tonic-prost-build`, `rcgen`, `tower-sessions`, `axum-login`, `argon2`, `totp-rs`, `oauth2`, `apalis`, `apalis-postgres`, `reqwest` (rustls, json), `tokio-tungstenite`, `incus-client`, `utoipa`, `utoipa-axum`, `serde`, `serde_json`, `thiserror`, `anyhow`, `uuid` (v7, serde), `jiff`, `garde`, `tracing`, `tracing-subscriber` (env-filter), `figment`, `dotenvy`. Cada crate só puxa as externas que vai usar na sua fase.
- `cargo hakari init` (cria o crate `workspace-hack`) e `cargo hakari generate`.
- `backend/bacon.toml` com jobs `check`, `clippy` e `test`.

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
- Apague o ESLint que o template traz; o lint é o Biome.
- `vite.config.ts` e estrutura de pastas conforme `docs/agents/frontend.md`, com `.gitkeep` nas pastas vazias.
- Rota mínima (`__root.tsx` + `index.tsx` com um placeholder) para o build passar.
- Scripts no `package.json`: `dev`, `build`, `preview`, `gen:api`, `lint` (`biome check`), `test` (`vitest run`), `test:e2e` (`playwright test`).

### Raiz
- `docker-compose.yml`: Postgres 17 com volume nomeado e healthcheck.
- `.env.example`: `DATABASE_URL`, `API_BIND`, `SESSION_SECRET`, `PKI_DIR`, `E2E_API_URL`, `RUST_LOG`.
- `justfile` com as receitas: `dev-db`, `migrate`, `api`, `worker`, `agent` (mock), `agent-real`, `wings`, `web`, `gen-api`, `hakari`, `fmt`, `lint`, `test` (`cargo nextest run --workspace --no-tests=pass`), `test-db`, `e2e`, `verify` (fmt check + lint + test + test-db + e2e). Receita de fase futura imprime `pendente: fase N` e sai com código 0.
- `README.md` inicial: uma linha do projeto, pré-requisitos (clang, mold, protobuf-compiler, Docker, Go, Bun, `cargo-hakari`, `cargo-nextest`, `just`, `bacon`) e `just --list`.

### Commit inicial
1. `cargo build`, `cargo hakari verify`, `cargo clippy --workspace`, `bun run build` e `bun run lint` passam.
2. Marque os itens da Fase 0 no `TODO.md`.
3. `git add -A` e `git commit -m "chore: scaffold inicial do monorepo"`.

**Pronto quando:** as verificações acima passam, `just --list` mostra todas as receitas, `git log` mostra o commit inicial e `git status` está limpo.

## Fase 1: Domínio
`kernel`, `domain-*` e seus `fakes`. O `Server` tem máquina de estados: `provisioning → running ⇄ stopped`, e de qualquer estado para `error` ou `deleting`.

**Pronto quando:** `just test` verde, cobrindo cada transição válida e inválida e cada value object.

## Fase 2: Persistência
`db-entities`, `db-migration`, `persistence`. Tabelas (todas com `id` uuid v7, `created_at`, `updated_at`):
- `users`: email único, password_hash, totp_secret?, is_admin
- `nodes`: name, fqdn, grpc_port, location, cert_fingerprint?, status, last_seen_at?
- `servers`: owner_id, node_id, name, kind, status, cpu_cores, memory_mb, disk_gb, image, extras (jsonb), external_id?, error_reason?
- `allocations`: node_id, ip, port, server_id?
- `power_actions`: server_id, requested_by, action, status, error?

**Pronto quando:** `just migrate` cria as tabelas e `just test-db` passa a suíte de contrato de cada repositório.

## Fase 3: Proto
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
`InstanceKind { VM, CONTAINER, GAME }`; a spec tem cpu, memória, disco, imagem/egg e `map<string,string> extras`. Inclua `grpc.health.v1`.

**Pronto quando:** `cargo build -p proto` gera client e server.

## Fase 4: Agent em modo mock
`agent-core` (port, registry, `MockProvider`), `agent-grpc`, `bins/agent` (config, mTLS obrigatório, health, reflection). Detalhes em `docs/agents/node.md`.

**Pronto quando:** testes unitários verdes e o `grpcurl` com os certificados de dev recebe resposta de `GetNodeInfo` e `StreamInstanceStats`.

## Fase 5: Infra do painel
`pki` (`init`, `issue_node_cert`, `issue_panel_client_cert`, em `PKI_DIR`), `agent-client` (`AgentPool`, lazy e com reconexão), `crypto`, `jobs`.

**Pronto quando:** testes verdes e o `AgentPool` passa na suíte de contrato do `NodeGateway` contra o agent mock.

## Fase 6: Serviços
`app-auth`, `app-nodes`, `app-servers` (incluindo `ProvisioningService`).

**Pronto quando:** `just test` verde, com cada caso de uso testado sobre fakes.

## Fase 7: HTTP e binários
- `http-*` conforme `docs/agents/rest-api.md`.
- `bins/api`: sessões com `tower-sessions` + `axum-login`, CORS, trace, compressão, timeout, rate limit no `POST /sessions`, `GET /api/openapi.json`, subcomandos `pki init` e `pki issue-node <nome>`.
- `bins/worker`: jobs `ProvisionServer`, `DeleteServer` e `PowerAction` com retry e backoff; `NodeHeartbeat` a cada 30s.

**Pronto quando:** testes de router verdes e o OpenAPI gerado é válido.

## Fase 8: E2E de API
Crate `e2e` e a parte de API do `just e2e`, conforme `docs/agents/testing.md`.

**Pronto quando:** `just e2e` (parte de API) verde do zero.

## Fase 9: Frontend
Telas conforme `docs/agents/frontend.md`, e o Playwright entrando no `just e2e`.

**Pronto quando:** `just verify` verde, incluindo o E2E de navegador.

## Fase 10: Providers reais
- `provider-incus`: `status`, `power`, `create` e `delete` de container.
- `provider-wings` + `wings-shim`: primeiro levante no fork os endpoints do pacote `remote` em `ENDPOINTS.md`; depois implemente o mínimo para o Wings subir e criar um servidor.

**Pronto quando:** testes unitários verdes com fakes de `IncusApi`/`WingsClient`, e `just agent-real` sobe com os providers reais registrados.

## Fase 11: Documentação
README com pré-requisitos, primeiro setup, diagrama de crates, como adicionar um provider e o ajuste de firewall Incus + Docker.

**Pronto quando:** seguindo só o README numa máquina limpa, `just verify` fica verde.

## Fora do escopo
Billing; VMs completas no Incus; mudanças no fork do Wings além de apontar o "remote" para o shim; noVNC funcional; deploy de produção.
