# Tasks

## 1. Schema

- [x] 1.1 Write `proto/agent/v1/agent.proto` with the `NodeAgent` service, `InstanceKind`, and all message shapes, and verify `cargo build -p leaf-proto` generates the client and server stubs
- [x] 1.2 Enable gRPC health checking in the generated build, and verify the health service types are present in the generated stubs

## 2. Verification

- [x] 2.1 Verify a round-trip of each message shape (spec, progress, stats, console input/output) in a unit test, so encoding changes fail here first
