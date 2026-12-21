# Tasks

## 1. Wings endpoint and data path

- [ ] 1.1 Add a red `leaf-config` test that the default `wings_url` is `http://127.0.0.1:8082` and differs from `panel_url`; fix the default in `backend/crates/shared/config/src/lib.rs`, set `AGENT_WINGS_URL` in the node compose service, and verify `cargo test -p leaf-config` passes (report blocked when Docker is unreachable).
- [ ] 1.2 Mount `/var/lib/pelican:/var/lib/pelican`, `/etc/pelican:/etc/pelican`, and `/tmp/pelican:/tmp/pelican` in the node compose service, drop the `data/pelican` setup from `just node-up`, update `docs/agents/environment.md`, and verify game server creation and its install script in the live stack once the node image is rebuilt (report blocked when Docker is unreachable).
- [ ] 1.3 Configure Wings install containers on the IPv4-only `leaf-install` user-defined bridge, rewrite the Wings config on every node start, seed `just dev-real` allocations on the host IPv4 address (migrating `10.0.0.20`), and update `docs/agents/environment.md`; verify a Vanilla Minecraft install and start work in the live stack once the node image is rebuilt (report blocked when Docker is unreachable).

## 2. Egg variables at creation

- [ ] 2.1 Add red `domain-eggs`, `http-servers`, and `app-servers` tests for resolving egg variable values at creation and egg change, rejecting blank required variables with a validation error naming the variable, and storing supplied values; implement `resolve_values` and wire it into `http-servers::create` and `app-servers::startup::change_egg`; verify `cargo test -p domain-eggs -p http-servers -p app-servers` passes (report blocked when Docker is unreachable).
- [ ] 2.2 Add a red frontend test that the container creation dialog shows the selected egg's editable variables and sends them as `egg_variables`; implement the fields and query in `frontend/src/features/servers/list.tsx`; verify the focused frontend test passes.
- [ ] 2.3 Send `send logs` after Wings console authentication so opening the panel console shows buffered output; add a provider-wings regression test for the history line; verify `cargo test -p provider-wings` passes (report blocked when Docker is unreachable).

## 3. Instance error round-trip

- [ ] 3.1 Add red `agent-grpc` mapping tests for `status_from_error` carrying the bare detail for unavailable and the bare operation name for unsupported; implement in `backend/crates/node/agent-grpc/src/mapping.rs` and verify `cargo test -p agent-grpc` passes (report blocked when Docker is unreachable).
- [ ] 3.2 Add red `agent-client` tests for `instance_error` mapping status codes to domain errors; implement `instance_error` and apply it to the instance-scoped calls in `backend/crates/infra/agent-client/src/lib.rs` and `parity.rs`; verify `cargo test -p agent-client` passes (report blocked when Docker is unreachable).
- [ ] 3.3 Add a red `app-servers` test that starting a container whose node reports the instance missing records `instance not found` on the server and the power action; add `refuse_with` to `FakeNodeGateway`; verify `cargo test -p app-servers` passes (report blocked when Docker is unreachable).
- [ ] 3.4 Run `openspec validate --all --strict`, sync the delta specs, and archive the change once the crate tests above run green.
