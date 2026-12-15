# Tasks

## 1. Incus provider

- [x] 1.1 Wrap the Incus API in `IncusApi` (socket, operations with wait, progress), and verify its unit tests pass over a fake transport
- [x] 1.2 Implement `provider-incus` (status, power, create, delete) and verify the `InstanceProvider` contract suite passes over the fake
- [x] 1.3 Verify against real Incus on the WSL2 node that a container is created, powered, and deleted through the provider

## 2. Wings contract

- [x] 2.1 Capture the fork's remote API endpoints in `crates/node/wings-shim/ENDPOINTS.md` (from the fork's debug output), and verify the documented token-authenticated servers call matches the captured wire request

## 3. Wings provider and shim

- [x] 3.1 Implement `wings-shim` serving the captured endpoints from agent-given data, and verify the shim's tests pass per endpoint
- [x] 3.2 Wrap the Wings HTTP/WS calls in `WingsClient` and implement `provider-wings`, and verify the `InstanceProvider` contract suite passes over the fake client
- [x] 3.3 Register the real providers in `bins/agent` behind the agent-real configuration, and verify `just agent-real` comes up with Incus and Wings registered

## 4. Verification

- [ ] 4.1 Verify the full game-server flow on the WSL2 node: Wings boots against the shim and a server created through the agent appears in Wings
