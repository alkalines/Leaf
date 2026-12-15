# Node: agent, Incus e Wings

O painel fala com cada node **só** pelo serviço gRPC `agent.v1.NodeAgent`, com mTLS. Dentro do node, o agent despacha para os providers:

```
agent (tonic) → ProviderRegistry
   ├─ IncusProvider (Vm, Container) ──unix socket──▶ Incus
   ├─ WingsProvider (Game) ──HTTP/WS 127.0.0.1──▶ Wings (fork, Go)
   └─ MockProvider (dev e testes)
wings-shim (127.0.0.1) ◀── "remote API" chamada pelo Wings
```

## Port `InstanceProvider` (`agent-core`)

```rust
#[async_trait]
pub trait InstanceProvider: Send + Sync {
    fn kinds(&self) -> &'static [InstanceKind];
    async fn create(&self, spec: InstanceSpec, progress: ProgressSink) -> Result<ExternalId>;
    async fn delete(&self, id: &ExternalId) -> Result<()>;
    async fn power(&self, id: &ExternalId, action: PowerAction) -> Result<()>;
    async fn status(&self, id: &ExternalId) -> Result<InstanceState>;
    async fn stats(&self, id: &ExternalId) -> Result<BoxStream<'static, InstanceStats>>;
    async fn console(&self, id: &ExternalId) -> Result<ConsoleSession>;
}
```

O `MockProvider` simula o provisionamento com progresso, emite stats a cada 1s e ecoa o console. É o modo padrão do `just agent`.

## Incus (`provider-incus`)

- Conecta pelo unix socket (`/var/lib/incus/unix.socket`, configurável).
- O crate `incus-client` (gerado do OpenAPI oficial, ainda 0.1.x) fica encapsulado na struct `IncusApi`: o resto do crate só conhece `IncusApi`, então trocar por um cliente próprio é uma mudança local.
- Escritas retornam uma *operation*; espere com `/1.0/operations/{id}/wait` e repasse o andamento ao `ProgressSink`.
- Console e exec do Incus são websockets (`tokio-tungstenite`).

## Wings (`provider-wings` + `wings-shim`)

- O fork do Wings escuta em `127.0.0.1`. O `WingsClient` encapsula as chamadas HTTP/WS dele, com endpoint e token vindos do config do agent.
- O Wings busca a configuração dos servidores e reporta estados chamando o painel (pacote `remote` do código Go). Quem responde no lugar do painel é o `wings-shim`, usando os dados que o agent recebeu por gRPC. O fork aponta o "remote" para o shim.
- Os endpoints que o pacote `remote` chama, com os campos esperados, ficam documentados em `crates/node/wings-shim/ENDPOINTS.md`. Esse arquivo é a fonte de verdade do shim; atualize-o junto com o código.

## Incus + Docker no mesmo host

O Wings usa Docker, e o Docker altera a política de FORWARD do firewall, o que pode cortar a rede das instâncias do Incus. A configuração que resolve isso fica no README, com um teste manual de conectividade.
