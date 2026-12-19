# Tasks

## 1. Domain model and rule validation

- [ ] 1.1 Add red `domain-firewall` tests for the new `NodeFirewall` value object (available, unavailable reason, enabled, ordered rules) and rule validation (allow or deny action, tcp, udp, icmp, or any protocol, blank source or destination, zero or inverted port range, and ICMP with a specific port); implement the model and validation and verify `cargo test -p domain-firewall` passes.
- [ ] 1.2 Add red `domain-firewall` tests for the management-port guard (enable refused without an allow rule covering the agent gRPC port, replacing rules on an enabled node refused when coverage is removed, disabled node accepts rules without coverage) and for `ServerFirewall` without `plan_id`; implement the guard and remove plan references from `ServerFirewall`, then verify `cargo test -p domain-firewall` passes.
- [ ] 1.3 Add red `domain-access` tests that `firewall create` and `firewall delete` are gone from the permission vocabulary while `firewall list`, `firewall view`, and `firewall update` remain with updated descriptions; remove the retired variants and verify `cargo test -p domain-access` passes.
- [ ] 1.4 Add red `domain-audit` catalog tests for `admin.node_firewall_enabled`, `admin.node_firewall_disabled`, and `admin.node_firewall_rules_updated`; add the events and verify `cargo test -p domain-audit` passes.

## 2. Agent UFW provider and protocol

- [ ] 2.1 Create the `node/ufw-firewall` crate with red tests for a command runner and parser covering `ufw status verbose` enabled and default-policy parsing, `ufw show added` plain-rule parsing, rule-to-command mapping, and preserving application-profile rules; implement the parser and mapper and verify `cargo test -p ufw-firewall` passes.
- [ ] 2.2 Add red tests in `node/ufw-firewall` for apply and rollback: snapshot before change, apply rules and enabled state, ensure `deny incoming`, `allow outgoing`, and forwarding allowed, restore the snapshot on failure, and serialize concurrent operations; implement and verify `cargo test -p ufw-firewall` passes.
- [ ] 2.3 Add red tests in `node/ufw-firewall` for unavailable UFW (binary missing or permission failure) reporting unavailable with the reason and refusing mutations; implement and verify `cargo test -p ufw-firewall` passes.
- [ ] 2.4 Add the `GetNodeFirewall`, `SetNodeFirewallEnabled`, and `SetNodeFirewallRules` RPCs and `NodeFirewallRule` and `NodeFirewallState` messages to `backend/crates/proto/proto/agent/v1/agent.proto`; add red `agent-core` and `agent-grpc` tests for the host firewall trait, deterministic mock state, proto mapping, error mapping, and mTLS rejection; implement the trait, mock, handlers, and `bins/agent` wiring, then verify `cargo test -p agent-core -p agent-grpc -p leaf-agent` passes.

## 3. Panel gateway, service, audit, and persistence

- [ ] 3.1 Add red `domain-nodes` gateway contract tests and `agent-client` tests for node firewall state reads, enable and disable, rule replacement mapped to the new RPCs, transport failures mapped to unavailable or unreachable, and reconnect after an agent restart; implement the gateway methods and verify `cargo test -p domain-nodes -p agent-client` passes.
- [ ] 3.2 Add red `app-firewall` service tests for live node state reads without caching, rule application, enable and disable, management-port refusal, unavailable and unreachable mapping, and per-node serialization; implement the node firewall service over the gateway and verify `cargo test -p app-firewall` passes.
- [ ] 3.3 Add red `app-firewall` audit tests for successful and failed enable, disable, and rules changes recording the actor, node subject, outcome, previous and new enabled state and rule counts, and bounded properties; inject the `AuditSink` into `FirewallService`, implement the entries, and verify `cargo test -p app-firewall` passes.
- [ ] 3.4 Add a migration dropping `firewall_plans` and `node_firewalls`, remove the `FirewallPlan` entity, repository, and persistence, remove node firewall persistence from `ServerFirewallRepository`, and preserve existing `server_firewalls` rules while ignoring the old `plan_id`; add red persistence tests for the dropped tables and preserved rules, implement, and verify with `cargo test -p persistence` and `just test-db` where the database is available.

## 4. HTTP API, permissions, and documentation

- [ ] 4.1 Add red `http-firewall` router tests for `GET /api/v1/firewall/nodes` (page, search, filter, node restriction 404, unreachable row, `firewall list`), `GET /api/v1/nodes/{id}/firewall` (`firewall view`, 400 malformed id, 404 invisible node, unavailable and unreachable states), `PUT /api/v1/nodes/{id}/firewall` and `PUT /api/v1/nodes/{id}/firewall/rules` (`firewall update`, 409 management-port refusal, 422 invalid rules, 503 unavailable), and 403 for missing permissions; implement handlers, DTOs, node visibility, and OpenAPI annotations, then verify `cargo test -p http-firewall` passes.
- [ ] 4.2 Add red `http-firewall` tests that `/api/v1/firewall/plans` routes return 404, that clearing a server firewall requires `firewall update`, and that server firewall reads and rule replacement keep their access rules; remove the plan handlers and DTOs and update the handlers and OpenAPI, then verify `cargo test -p http-firewall` passes.
- [ ] 4.3 Regenerate the OpenAPI document and frontend client with `just gen-api`, update `docs/agents/rest-api.md` for `/firewall/nodes`, the node firewall routes, retired plan routes, and the changed clear permission, and verify the generated files match the generators and the documented routes exist.

## 5. Node runtime

- [ ] 5.1 Install `ufw` in the node image (`docker/images.Dockerfile`) and WSL2 setup (`scripts/setup-wsl.sh`), and update `docs/agents/node.md` and `docs/agents/environment.md` with the node firewall runtime and forwarding requirement; verify with the node runtime probe and tests described in `docs/agents/environment.md` after probing Docker access and following the environment permission rules.
- [ ] 5.2 Add a red agent test that a missing `ufw` binary reports the node firewall unavailable with the reason while other agent calls keep working; implement the degradation and verify `cargo test -p leaf-agent -p agent-grpc` passes.

## 6. Frontend shared editor, Firewalls screen, and node detail

- [ ] 6.1 Build the shared node firewall editor with Simple and Advanced icon button group, Add rule sheet with port field and SSH, Standard HTTP, Standard HTTPS, RDP, MySQL, and PostgreSQL presets, Advanced inline Action, Source, Destination, Ports, and Protocol editing with staged Add rule and Remove until Save, enable and disable beside the mode group with an Are you sure? confirmation, unavailable and unreachable states, and mutation scope per node; add red component tests for each flow (preset adds a port, API refusal keeps the sheet open, inline edit saves, staged changes, disable confirms and keeps rules, unavailable has no controls, unreachable shows the error), implement, and verify the frontend component test suite passes.
- [ ] 6.2 Replace the `/admin/firewall` placeholder and old plan screen with the node firewall list from `GET /api/v1/firewall/nodes` and the shared editor opened from a row action, gated by `firewall list` and `firewall update`, with no page-level tabs; add red route and component tests for listing, unreachable and unavailable rows, opening the editor, read-only callers, and permission denial, implement, and verify the frontend tests and `bun run lint` pass.
- [ ] 6.3 Add the permission-gated Firewall section to the node detail screen using the shared editor, rendered with `firewall view`, editable with `firewall update`, and hidden with no firewall request without `firewall view`; add red component tests, implement, and verify the frontend tests pass.
- [ ] 6.4 Remove firewall plan client usage, plan component tests, and stale plan references; update `docs/agents/frontend.md` and `docs/agents/interface.md` for the Firewalls screen, node detail Firewall section, and shared editor; verify the frontend tests and `bun run lint` pass.

## 7. Integration and verification

- [ ] 7.1 Extend the API E2E flow with the mock agent's deterministic node firewall so an administrator lists nodes, reads firewall state, replaces rules, enables and disables the firewall, and sees the audit entries; verify the API E2E suite passes.
- [ ] 7.2 Extend the browser E2E suite for the admin Firewalls screen and node detail Firewall section covering permission gating, Simple and Advanced editing, enable and disable confirmation, and unavailable and unreachable states; verify the browser E2E suite passes.
- [ ] 7.3 Run `openspec validate add-node-firewall --strict` and `just verify`, confirm the full pipeline is green, and reconcile the active `minimal-interface` placeholder declaration for Firewalls so only one Firewalls screen definition remains.

## Workflow follow-up

- Update the active `minimal-interface` change's admin-console placeholder declaration for Firewalls in the same session the implementation lands.
- Archive the change after review and verification pass, and verify the merged specs.
