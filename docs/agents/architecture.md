# Arquitetura do backend

## Mapa de crates (`backend/crates/`)

```
shared/kernel        IDs (newtypes), DomainError, port Clock
shared/config        structs de config (figment)
shared/telemetry     init do tracing
proto                .proto + codegen tonic
domain/domain-users     User, Email, PasswordHash · port UserRepository · feature `fakes`
domain/domain-nodes     Node, NodeStatus · ports NodeRepository, NodeGateway · feature `fakes`
domain/domain-servers   Server, ServerSpec, ServerStatus · ports ServerRepository, JobQueue · feature `fakes`
app/app-auth         AuthService · port PasswordHasher
app/app-nodes        NodeService
app/app-servers      ServerService, ProvisioningService
infra/db-entities    entidades SeaORM
infra/db-migration   migrations
infra/persistence    Pg*Repository (adapters dos repositórios)
infra/agent-client   AgentPool (adapter de NodeGateway, client tonic)
infra/pki            CertificateAuthority (rcgen)
infra/crypto         Argon2Hasher, TOTP
infra/jobs           jobs apalis, ApalisJobQueue (adapter de JobQueue)
http/http-core       AppState, CurrentUser, AdminOnly, ApiError, paginação, OpenAPI base
http/http-sessions   /sessions
http/http-users      /users, /users/me, senha, 2FA
http/http-nodes      /nodes, /allocations
http/http-servers    /servers, power-actions, WebSockets
node/agent-core      port InstanceProvider, ProviderRegistry, MockProvider (feature `mock`)
node/agent-grpc      serviço tonic NodeAgent
node/provider-incus  adapter Incus
node/provider-wings  adapter do fork do Wings
node/wings-shim      servidor local da "remote API" que o Wings chama
e2e                  testes E2E de API (só testes)
workspace-hack       gerado pelo cargo-hakari (não editar à mão)
bins/api · bins/worker · bins/agent   composition roots
```

## Grafo de dependências

| Crate | Pode depender de |
|---|---|
| `kernel` | nada interno |
| `domain-*` | `kernel` |
| `app-*` | `domain-*`, `kernel` |
| `persistence` | `domain-*`, `db-entities`, `kernel` |
| `agent-client` | `domain-nodes`, `proto`, `pki` |
| `http-core` | `app-*`, `kernel` |
| `http-*` | `http-core`, `app-*` |
| `agent-core` | `kernel` |
| `agent-grpc` | `agent-core`, `proto` |
| `provider-*`, `wings-shim` | `agent-core` |
| `bins/*` | o que precisarem montar |

`domain-*` e `app-*` dependem só de Rust puro, `serde`, `thiserror`, `async-trait` e `futures`. Confira com `cargo tree -p <crate>`.

## Padrões

| Padrão | Onde |
|---|---|
| Entity / Value Object | `domain/*` |
| Repository | port no `domain`, adapter no `persistence` |
| Service | `app/*`, um struct por contexto, dependências injetadas no `new` |
| Strategy | `InstanceProvider` (Incus, Wings, Mock), `PasswordHasher` |
| Registry / Factory | `ProviderRegistry`; `from_config` nos bins |
| State | máquina de estados do `Server`: transição inválida retorna `DomainError::Conflict` |
| Builder | specs com muitos opcionais (`ServerSpec::builder()`) |
| Adapter | `IncusApi`, `WingsClient`, `AgentPool`, mappers |
| DTO | request/response em cada `http-*` |

**SOLID:** uma responsabilidade por struct e por crate (arquivo passando de ~300 linhas é sinal para dividir). Comportamento novo entra como nova implementação de trait. Toda implementação de um port (real, fake ou mock) passa na mesma suíte de contrato. Ports pequenos e focados. Serviços dependem de ports, nunca de tipos de infra.

## Criar um crate

1. Pasta na camada certa e entrada em `[workspace.members]`.
2. `[lints] workspace = true`; dependências com `.workspace = true`.
3. `cargo hakari generate`.

## Criar um provider de instância

Struct nova em `node/provider-<nome>` implementando `InstanceProvider`, registrada no `ProviderRegistry` em `bins/agent`. O despacho por tipo vive só no registry.
