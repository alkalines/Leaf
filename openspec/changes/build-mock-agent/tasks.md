# Tasks

## 1. Provider core

- [ ] 1.1 Define the `InstanceProvider` port and `ProviderRegistry`, and verify the registry dispatches by kind and rejects unsupported kinds in unit tests
- [ ] 1.2 Implement `MockProvider` behind the `mock` feature, and verify the provider contract suite passes: provisioning progress, status, periodic stats, and console echo

## 2. gRPC service

- [ ] 2.1 Implement the `NodeAgent` service in `agent-grpc` over the registry, and verify each RPC (info, stats streams, create progress, delete, power, status, console) passes its in-memory test with the mock provider

## 3. Binary

- [ ] 3.1 Wire `bins/agent` with config, mTLS, health, and reflection, and verify it refuses to start without certificate material
- [ ] 3.2 Verify `grpcurl` with the dev certificates gets answers from `GetNodeInfo` and `StreamInstanceStats` against a running agent
