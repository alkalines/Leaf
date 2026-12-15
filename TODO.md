# TODO

Lista do que fazer, em ordem. Pegue sempre o primeiro item não marcado; a especificação de cada fase está em `docs/agents/base.md`. Marque `[x]` no mesmo commit que conclui o item.

## Fase 0: Scaffold e commit inicial
- [x] Repositório: `git init`, `.gitignore`, `.editorconfig`, link `CLAUDE.md`
- [x] Submodule do fork do Wings em `node/wings` (ou README de placeholder + nota)
- [x] Toolchain: `rust-toolchain.toml`, `.cargo/config.toml` com Cranelift e mold
- [x] Workspace Rust com todos os crates vazios, grafo interno declarado e doc `//!` em cada um
- [x] Dependências externas no workspace + `cargo hakari init`
- [x] Frontend: Vite + deps + shadcn + Biome + estrutura de pastas + rota mínima
- [x] Raiz: `docker-compose.yml`, `.env.example`, `justfile`, `bacon.toml`, README inicial
- [x] Verificações da Fase 0 e commit `chore: scaffold inicial do monorepo`

## Fase 1: Domínio
- [ ] `kernel`: IDs, `DomainError`, `Clock`
- [ ] `domain-users` + fakes
- [ ] `domain-nodes` + fakes
- [ ] `domain-servers` com máquina de estados + fakes

## Fase 2: Persistência
- [ ] Migrations de todas as tabelas
- [ ] Entidades SeaORM
- [ ] Suíte de contrato dos repositórios + `Pg*Repository`

## Fase 3: Proto
- [ ] `agent.proto` + codegen + health

## Fase 4: Agent em modo mock
- [ ] `agent-core`: `InstanceProvider`, `ProviderRegistry`, `MockProvider`
- [ ] `agent-grpc`
- [ ] `bins/agent` com mTLS

## Fase 5: Infra do painel
- [ ] `pki`
- [ ] `crypto`
- [ ] `agent-client` (`AgentPool`)
- [ ] `jobs`

## Fase 6: Serviços
- [ ] `app-auth`
- [ ] `app-nodes`
- [ ] `app-servers` + `ProvisioningService`

## Fase 7: HTTP e binários
- [ ] `http-core` (estado, extractors, problem+json, paginação)
- [ ] `http-sessions`
- [ ] `http-users`
- [ ] `http-nodes`
- [ ] `http-servers` + WebSockets
- [ ] `bins/api`
- [ ] `bins/worker`

## Fase 8: E2E de API
- [ ] Crate `e2e` + `just e2e` (API)

## Fase 9: Frontend
- [ ] Cliente gerado + layout + guard
- [ ] Login e cadastro
- [ ] Servidores: lista, criação, detalhe, gráficos, console
- [ ] Conta: senha e 2FA
- [ ] Admin: nodes e usuários
- [ ] Playwright no `just e2e`

## Fase 10: Providers reais
- [ ] `provider-incus` (container)
- [ ] `ENDPOINTS.md` do `wings-shim`
- [ ] `wings-shim` + `provider-wings`

## Fase 11: Documentação
- [ ] README completo

## Notas
- `backend/.cargo/config.toml` mantém o bloco `[target.x86_64-unknown-linux-gnu]` (clang + mold); Windows usa o linker padrão do MSVC.
- `backend/rust-toolchain.toml` pina `nightly-2026-11-08`: o componente Cranelift não existe em todo nightly.
- `[workspace.lints.cargo]` desliga `unused_dependencies` e `unused_workspace_dependencies`, porque a Fase 0 declara o grafo interno inteiro antes de usar. Voltar a `warn` quando as fases fecharem.
- `incus-client` só entra em `cfg(unix)`: ele não compila no Windows (`nix::unistd`).
- `wings-shim`, `provider-wings`, `agent-grpc` e os crates `http-*` ainda não têm código; só o manifesto e o doc do crate.
<!-- decisões e desvios, uma linha cada -->
