# API REST

Recursos são substantivos no plural; a ação é o método HTTP. Ações que não são CRUD viram **sub-recurso**, criado com `POST` (`POST /servers/{id}/power-actions`); login é criação de sessão (`POST /sessions`).

## Métodos

| Método | Uso | Sucesso |
|---|---|---|
| `GET /recursos` | listar | `200` |
| `GET /recursos/{id}` | buscar um | `200` |
| `POST /recursos` | criar | `201` + `Location` + corpo; `202` se assíncrono |
| `PUT /recursos/{id}` | substituir inteiro (idempotente) | `200` |
| `PATCH /recursos/{id}` | alterar parcialmente | `200` |
| `DELETE /recursos/{id}` | remover (idempotente) | `204`; `202` se assíncrono |

## Formato

- Prefixo `/api/v1`. URLs minúsculas, plural, `kebab-case`. IDs UUID v7 no path. Alias `me` para o usuário logado.
- No máximo 1 nível de aninhamento (`/nodes/{id}/allocations`); além disso, use o recurso direto com filtro.
- Listas: `?page=1&per_page=25` (máx. 100), filtro por campo (`?status=running`), ordenação `?sort=-created_at,name`. Resposta `{ "data": [...], "meta": { "page", "per_page", "total" } }`. Item único: o objeto direto.
- JSON `snake_case`, datas RFC 3339 UTC.
- Erros em RFC 9457 (`application/problem+json`): `{ type, title, status, detail, errors: { campo: [msgs] } }`. Códigos: `400` malformado, `401` sem login, `403` sem permissão, `404` inexistente ou invisível para o usuário, `409` conflito ou transição inválida, `422` validação, `429` rate limit.
- Operação longa retorna `202` com o recurso em status intermediário; o cliente acompanha por `GET` ou WebSocket.
- WebSockets são sub-recursos de leitura: `/servers/{id}/stats/stream`, `/servers/{id}/console`.
- Todo endpoint documentado no OpenAPI (`utoipa`), com todos os códigos de resposta.

## Mapa de rotas (`/api/v1`)

| Recurso | Rotas |
|---|---|
| Health | `GET /health` |
| Sessões | `POST /sessions` (login; exige `totp_code` se 2FA ativo), `GET /sessions/current`, `DELETE /sessions/current` |
| Usuários | `GET /users` (admin), `POST /users` (cadastro; admin pode definir `is_admin`), `GET /users/{id}`, `PUT /users/{id}`, `PATCH /users/{id}`, `DELETE /users/{id}` (admin ou o próprio), `GET /users/me`, `PATCH /users/me` |
| Senha | `PUT /users/me/password` |
| 2FA | `POST /users/me/two-factor` (segredo pendente + URI otpauth), `POST /users/me/two-factor/verifications` (ativa com código), `DELETE /users/me/two-factor` (desativa, exige código) |
| Nodes (admin) | `GET /nodes`, `POST /nodes`, `GET /nodes/{id}`, `PUT /nodes/{id}`, `PATCH /nodes/{id}`, `DELETE /nodes/{id}` (`409` se tiver servidores), `GET /nodes/{id}/stats/stream` (WS) |
| Allocations (admin) | `GET /nodes/{id}/allocations`, `POST /nodes/{id}/allocations`, `GET /allocations/{id}`, `PATCH /allocations/{id}`, `DELETE /allocations/{id}` |
| Servidores | `GET /servers` (o usuário vê os seus; admin vê todos, filtro `?owner_id=`), `POST /servers` (`202`, `provisioning`), `GET /servers/{id}`, `PUT /servers/{id}`, `PATCH /servers/{id}`, `DELETE /servers/{id}` (`202`, `deleting`) |
| Energia | `POST /servers/{id}/power-actions` (`{ "action": "start" \| "stop" \| "restart" \| "kill" }` → `202`), `GET /servers/{id}/power-actions` (histórico) |
| Tempo real | `GET /servers/{id}/stats/stream` (WS), `GET /servers/{id}/console` (WS bidirecional) |

Recurso novo = crate `http-<recurso>`, um handler por método, DTOs próprios, rotas registradas com `utoipa-axum`. Requisições que criam, deletam ou disparam power-actions apenas enfileiram jobs; quem fala com o agent é o worker.
