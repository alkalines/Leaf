# Tasks

## 1. Wings provider persistence

- [x] 1.1 Add a failing provider test that a created server's record is restored in a fresh shim after the provider restarts, and implement state persistence and reload in `provider-wings`.
- [x] 1.2 Add a failing provider test that a configuration update restores a server after state loss, including provider extras, and implement upsert and persistence in `update_config`.

## 2. Panel configuration push

- [x] 2.1 Add a failing panel test that a game server power action sends its configuration to the node before the power call.
- [x] 2.2 Carry provider extras in `InstanceConfiguration` through domain, proto, agent-core, agent-client, agent-grpc, and the panel configuration builder, and apply game server configuration before power actions in the worker.

## 3. Specs and verification

- [x] 3.1 Update the agent protocol and server specs, the node runbook, and verify with focused backend tests, clippy, formatting, and OpenSpec validation.
