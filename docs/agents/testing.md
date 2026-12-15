# Testes

Três níveis, do mais rápido ao mais completo. `just verify` roda todos.

## Unitários (`just test`)

`cargo nextest run --workspace`, em memória, em segundos: sem Docker, banco ou rede.

- `domain`: teste as regras direto (transições de estado, validação de value objects).
- `app`: serviços montados com **fakes**. Cada `domain-*` expõe o módulo `fakes` atrás da feature `fakes` (`InMemoryUserRepository`, `FakeNodeGateway`, `FakeJobQueue`, `FixedClock`), usada em `[dev-dependencies]`.
- `http`: routers testados em memória com `tower::ServiceExt::oneshot`, com os serviços montados sobre fakes.
- `node`: `MockProvider` e fakes de `IncusApi`/`WingsClient` atrás de traits.
- **Contrato:** cada port tem uma suíte genérica de testes que roda contra o fake e contra o adapter real (o real roda no nível de banco ou de E2E).

Precisou de banco num teste unitário? O teste está na camada errada: suba-o para o serviço, com fakes.

## Banco (`just test-db`)

Só o crate `persistence`, em `persistence/tests/`, com `required-features = ["db-tests"]`. Usa o Postgres que já está rodando (`just dev-db`) via `DATABASE_URL`, e cada teste roda numa transação com rollback, o que deixa os testes independentes e paralelos. Containers de teste (testcontainers e similares) ficam fora do projeto: o banco real vem sempre do `just dev-db`.

## E2E (`just e2e`)

A receita sobe tudo do zero: Postgres limpo, migrations, certificados de dev, agent (mock), api, worker e Vite em background. Ela espera o `GET /api/v1/health`, roda os dois E2E e derruba os processos no final, inclusive quando falha. Sai com código diferente de zero se qualquer etapa falhar.

- **API** (crate `e2e`, `reqwest` + `tokio-tungstenite`, URL em `E2E_API_URL`): `POST /users` → `POST /sessions` → `GET /users/me` → admin `POST /nodes` → node `online` → `POST /servers` → `running` → WS de stats recebe dados → WS de console ecoa a entrada → `POST /servers/{id}/power-actions` stop e depois start → `DELETE /servers/{id}`.
- **Navegador** (Playwright em `frontend/e2e/`): o mesmo fluxo pela interface: cadastro, login, criar servidor, ver o gráfico, digitar no console.

Comportamento novo que o fluxo não cobre entra no E2E na mesma tarefa.
