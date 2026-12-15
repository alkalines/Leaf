# AGENTS.md

Painel de hospedagem estilo Virtualizor + Pelican: VPS (VMs e containers via Incus) e game servers (fork do Pelican Wings).

- `backend/`: Rust, cargo workspace de crates pequenos (painel + agent dos nodes)
- `frontend/`: Vite + React + TanStack + shadcn sobre Bun. Só interface: toda regra de negócio vive no backend
- `node/wings/`: fork do Wings (Go), git submodule
- Escopo atual: sem billing

## Definição de pronto

Todo código nasce em **TDD**. Se houver uma skill de TDD disponível, carregue-a e siga-a. Senão, o ciclo é: **red** (teste novo falhando pelo motivo certo) → **green** (o mínimo de código para passar) → refactor. Bug começa por um teste red que o reproduz.

Scaffold e arquivos de configuração (Cargo.toml, configs, codegen, componentes do shadcn) são validados pelo build e pelo E2E, sem ciclo red.

Uma tarefa está pronta quando:
1. todo comportamento novo nasceu de um teste red;
2. `just verify` está **verde**;
3. o relatório ao usuário mostra o teste red, depois o green, e a saída do `just verify`.
4. existe um commit para ela.

Teste falhando é informação: corrija o código, ou corrija o teste com justificativa. Mantenha todo teste ativo, sem `#[ignore]`, `.skip` nem asserts afrouxados. Se algo não puder rodar, relate a tarefa como incompleta.

## Arquitetura

Ports & adapters, com as dependências apontando para dentro:
`bins → http, infra → app → domain → kernel`. Os crates `node/*` são isolados do painel e só usam `proto`, `kernel` e `pki`.

- `domain`: entidades, value objects e **ports** (traits). Rust puro, sem IO.
- `app`: serviços que recebem os ports no construtor.
- `infra`, `http`, `node/provider-*`: **adapters**.
- `bins/*`: **composition roots**, o único lugar que conhece os tipos concretos.

## Convenções

- OOP por composição: struct com campos privados e construtor que valida as invariantes. Estado muda por métodos (`server.mark_running()`). Dependências entram como `Arc<dyn Port>`, com `#[async_trait]`.
- Entre camadas trafegam value objects (newtypes): `UserId`, `Email`, `MemoryMb`.
- Cada adapter faz o mapeamento explícito: SeaORM ↔ domínio ↔ DTO HTTP ↔ proto.
- Erros: `thiserror` nas libs, `anyhow` nos bins, `?` em vez de `unwrap()` fora de testes.
- Logs com `tracing` e campos estruturados.
- Dependências: adicione com `cargo add`/`bun add` (pegam a versão atual), declare em `[workspace.dependencies]` e rode `cargo hakari generate`.
- Frontend: `bun` para tudo.

## Git

- Um commit por item concluído do `TODO.md`, feito depois do `just verify` verde, no formato Conventional Commits (`feat(app-servers): ...`, `test(...)`, `chore(...)`).
- O item marcado `[x]` no `TODO.md` vai no mesmo commit.
- Push só quando o usuário pedir.

## Versões novas (seu treino pode ter as antigas)

- SeaORM 2.0: `#[sea_orm::model]`, relações no próprio `Model`.
- axum 0.8: rotas com `/{id}`.
- tonic 0.14: codegen em `tonic-prost-build`, tipos em `tonic-prost`.
- Tailwind v4: `@tailwindcss/vite` + `@import "tailwindcss";`.

Antes de usar a API de um crate, confirme no docs.rs da versão instalada.

## Guardrails

- Segredos, `.env` e `data/pki/` ficam fora do git.
- Senhas com Argon2. Painel ↔ agent sempre por gRPC + mTLS, inclusive em dev.
- Acesso a servidor: só o dono ou um admin (extractors `CurrentUser` e `AdminOnly`).
- Decisão difícil de desfazer e não coberta aqui: pergunte antes. Pedido do usuário no chat prevalece; se for permanente, atualize este arquivo.

## Leia antes de…

- criar crate, trait, serviço ou provider → `docs/agents/architecture.md`
- criar ou mudar rota HTTP → `docs/agents/rest-api.md`
- escrever teste (fakes, banco, E2E) → `docs/agents/testing.md`
- mexer em `node/*`, Incus ou Wings → `docs/agents/node.md`
- mexer em `frontend/` → `docs/agents/frontend.md`
- escolher a próxima tarefa → `TODO.md` (primeiro item não marcado; especificação em `docs/agents/base.md`)

Comandos: `just --list`.
