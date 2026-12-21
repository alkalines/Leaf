# Tasks

## 1. Wings endpoint

- [ ] 1.1 Add a red `leaf-config` test that the default `wings_url` is `http://127.0.0.1:8082` and differs from `panel_url`; fix the default in `backend/crates/shared/config/src/lib.rs`, set `AGENT_WINGS_URL` in the node compose service, and verify `cargo test -p leaf-config` passes (report blocked when Docker is unreachable).

## 2. Instance error round-trip

- [ ] 2.1 Add red `agent-grpc` mapping tests for `status_from_error` carrying the bare detail for unavailable and the bare operation name for unsupported; implement in `backend/crates/node/agent-grpc/src/mapping.rs` and verify `cargo test -p agent-grpc` passes (report blocked when Docker is unreachable).
- [ ] 2.2 Add red `agent-client` tests for `instance_error` mapping status codes to domain errors; implement `instance_error` and apply it to the instance-scoped calls in `backend/crates/infra/agent-client/src/lib.rs` and `parity.rs`; verify `cargo test -p agent-client` passes (report blocked when Docker is unreachable).
- [ ] 2.3 Add a red `app-servers` test that starting a container whose node reports the instance missing records `instance not found` on the server and the power action; add `refuse_with` to `FakeNodeGateway`; verify `cargo test -p app-servers` passes (report blocked when Docker is unreachable).
- [ ] 2.4 Run `openspec validate --all --strict`, sync the delta specs, and archive the change once the crate tests above run green.
