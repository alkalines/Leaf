# Design

## Context

See `proposal.md` for motivation. The current firewall implementation lives in `domain-firewall` (`FirewallPlan`, `ServerFirewall` with a `plan_id` and rules, `NodeFirewall` with a cached `NodeFirewallKind` of `csf`, `native`, or `unsupported`), `app-firewall::FirewallService`, `http-firewall` (`/api/v1/firewall/plans/*`, `/api/v1/servers/{id}/firewall*`, and `/api/v1/nodes/{id}/firewall`), and `infra/persistence` (`firewall_plans`, `server_firewalls`, and `node_firewalls` aggregate tables). Server firewall rules are pushed to the instance provider through `NodeGatewayParity::apply_firewall` and `remove_firewall`, and `apply_plan` copies the plan's rules into `ServerFirewall.rules`; the old node firewall GET and PUT only read and write the cached row and never contact the node. The admin screen at `frontend/src/routes/_app/admin/firewall.tsx` manages plans, while the server firewall UI at `frontend/src/features/servers/detail/firewall.tsx` already implements the Simple and Advanced modes, the Add rule sheet with presets, inline Advanced editing, and the Disable firewall confirmation. The node agent serves `agent.v1.NodeAgent` over gRPC + mTLS, with `NetworkProvider` for per-instance network operations and `NodeSystemSource` in `bins/agent/src/host.rs` for host-level facts; the node runtime image (`docker/images.Dockerfile`) and `scripts/setup-wsl.sh` install the node's packages but not UFW. The active `minimal-interface` change puts Firewalls in the Infrastructure category at `/admin/firewall` gated by `firewall list` and turns the admin Firewalls screen into a to-be-constructed placeholder until this change lands.

## Goals / Non-Goals

**Goals:**

- Make the node's UFW host firewall the single source of truth for node firewall state, read and changed live through the node agent over mTLS.
- Reuse the server firewall rule model and editor patterns so Simple and Advanced modes behave the same for nodes.
- Apply rule and enablement changes safely: preserve forwarding, guard the agent's management port, roll back on failure, and serialize operations per node.
- Replace the admin Firewalls placeholder with a node firewall screen and add the same editor to node detail under `firewall list`, `firewall view`, and `firewall update`.
- Retire firewall plans, cached node firewall state, the CSF and native kinds, and the unused plan permissions without losing existing server firewall rules.

**Non-Goals:**

- Supporting CSF, nftables directly, firewalld, or other host firewall engines.
- Installing or configuring UFW on arbitrary hosts beyond the node runtime image and WSL2 setup; a missing UFW degrades to unavailable.
- Changing how per-server rules reach Incus or Wings providers beyond removing plan assignment and the plan-based bulk apply path.
- Firewall alerting, scheduling, rule templates, or billing.

## Decisions

### UFW is the node firewall and the node is the source of truth

The node firewall is the host's UFW firewall. `NodeFirewallKind` and the `node_firewalls` table are removed; the panel reads live state from the agent on every read and never presents a cached row as current. The list endpoint queries the agent for each node on the requested page and reports unreachable nodes as unreachable without failing the page. The alternative of caching state in Postgres for a faster list was rejected because the current cache already misled administrators (the old PUT never touched the host), and rules can change on the host outside the panel.

### Host firewall port in the agent, not `NetworkProvider`

`agent-core` gains a host-level firewall trait (`state`, `set_enabled`, `set_rules`) with its own rule and state types. A new `node/ufw-firewall` crate implements it with a command runner abstraction so tests inject a fake UFW binary; the real adapter runs `ufw` from PATH. `bins/agent` constructs the provider and hands it to `AgentService` beside the host system source, and the mock agent gets an in-memory deterministic implementation. The alternative of adding methods to `NetworkProvider` was rejected because that trait is registered per instance kind, and a node may register several providers with no single owner for the host. UFW operations are serialized behind an async mutex inside the provider so two concurrent panel requests cannot interleave snapshots and applies.

### Protocol calls

`agent.v1.NodeAgent` gains three unary calls: `GetNodeFirewall`, `SetNodeFirewallEnabled`, and `SetNodeFirewallRules`. Their messages carry `NodeFirewallRule { action, protocol, source, destination, ports }` and `NodeFirewallState { available, unavailable_reason, enabled, rules }`, and every mutation answers with the resulting state. The alternative of streaming state changes was rejected because mutations are administrator-triggered and the state is small. Transport failures map to a node-unreachable `DomainError`; a missing or unusable UFW maps to unavailable with the reason; host command failures map to a node failure and the agent rolls back before returning.

### Rule model and UFW mapping

The existing `FirewallRule` value object (action allow or deny, protocol tcp, udp, icmp, or any, source, destination, port range or any) is shared by server and node firewalls. Validation rejects blank source or destination, unknown action or protocol, zero or inverted port ranges, and an ICMP rule with a specific port with 422 before the agent is contacted. The UFW adapter maps each rule to `ufw allow|deny [from SRC] [to DST] [port P] [proto PROTO]` and reads state from `ufw status verbose` (enabled and default policies) plus `ufw show added` (plain added rules). Application-profile rules are preserved and not shown as editable plain rules; any other line the parser cannot represent makes the state read fail with the reason rather than letting a save overwrite rules the panel does not understand. Applying rules ensures `default deny incoming`, `default allow outgoing`, and forwarding allowed (UFW's routed policy) so Incus and Docker instances keep network connectivity, matching the FORWARD-policy note in `docs/agents/environment.md`. The alternative of issuing only incremental `ufw allow` and `ufw delete` calls from the panel was rejected because the Advanced editor saves a complete rule list and the agent must reconcile removals and additions together.

### Safe apply, rollback, and management-port guard

Before a mutation, the UFW adapter snapshots the plain rules and enabled state. It applies the desired rules and enabled state, verifies by re-reading, and on any failure restores the snapshot and returns the failure. The panel refuses with 409 when enabling the firewall, or replacing the rules of an enabled node, would leave no allow rule covering TCP to the node agent's gRPC port (protocol tcp or any, action allow, port range covering the node's port), naming the port in the error. Disabling runs `ufw disable` and keeps the rules for re-enabling; unlike clearing a server firewall, disabling a node firewall does not delete its rules. The alternative of injecting an implicit allow rule for the agent port was rejected because it would be invisible to the operator and could expose the management port to unexpected sources; refusing the change makes the operator add an explicit rule.

### HTTP API, permissions, and node visibility

`http-firewall` exposes `GET /api/v1/firewall/nodes` (page, search, filter, and node visibility; `firewall list`), `GET /api/v1/nodes/{id}/firewall` (`firewall view`), `PUT /api/v1/nodes/{id}/firewall` with `{ enabled }` (`firewall update`), and `PUT /api/v1/nodes/{id}/firewall/rules` with `{ rules }` (`firewall update`). Node visibility uses the same `visible_nodes` check as `http-nodes` so unknown or restricted nodes return 404, malformed ids return 400, and missing permission returns 403. The response view carries node id, availability, unavailable reason, enabled, and rules; the list row carries node id, name, hostname, status, last-seen time, reachability, availability, enabled, and rule count. Server firewall reads keep server access; `PUT /servers/{id}/firewall/rules` and `DELETE /servers/{id}/firewall` both require `firewall update`. `firewall create` and `firewall delete` are removed from the permission vocabulary and existing role grants for them are dropped in migration, because only plans used them; the alternative of leaving dead permissions was rejected.

### Audit

`domain-audit` gains `AdminNodeFirewallEnabled => "admin.node_firewall_enabled"`, `AdminNodeFirewallDisabled => "admin.node_firewall_disabled"`, and `AdminNodeFirewallRulesUpdated => "admin.node_firewall_rules_updated"`. `FirewallService` receives the `AuditSink` and appends an entry after the agent answers, with the actor context, the node as subject, success or failure outcome, previous and new enabled state, previous and new rule count, and bounded properties. Failed changes append a failure outcome and leave the node unchanged. The alternative of relying only on generic admin logging was rejected because firewall changes are security-sensitive and need the node subject and outcome recorded consistently.

### Shared node firewall editor and screens

The frontend extracts a shared node firewall editor used by both the admin Firewalls screen and node detail. It follows the server firewall UI: a `ButtonGroup` with icons for Simple (`Shield`) and Advanced (`SlidersHorizontal`) using `aria-pressed` rather than tabs, an Enable firewall button when disabled or a destructive Disable firewall button when enabled beside the group in both modes, Simple mode with an Allowed ports `ResourceTable`, an Add rule sheet with a port field and the SSH, Standard HTTP, Standard HTTPS, RDP, MySQL, and PostgreSQL presets, and Advanced mode with Action, Source, Destination, Ports, and Protocol read-only plus an Edit action that turns cells into inline selects and inputs, stages Add rule and Remove until Save, and sends the full list on Save. Disable firewall asks for an "Are you sure?" confirmation and keeps the rules. Mutations use a scope per node so overlapping saves serialize, and API errors stay visible, including inside the Add rule sheet. An unavailable firewall renders the reason with no rule or enable controls; an unreachable node renders the error with no cached rules. The admin Firewalls screen at `/admin/firewall` replaces the placeholder with a `ResourceTable` of nodes from `GET /api/v1/firewall/nodes` and opens the shared editor in a wide side sheet from a row action gated by `firewall update`; the route stays gated by `firewall list` and has no page-level tabs. Node detail gains a Firewall section using the same editor, rendered only for callers with `firewall view` and editable only with `firewall update`, with no firewall request when the permission is absent. The alternative of duplicating the editor in both places was rejected because the two copies would drift.

### Persistence and plan retirement

A migration drops `firewall_plans` and `node_firewalls` and removes the `FirewallPlan` entity, `FirewallPlanId`, `FirewallPlanRepository`, `ServerFirewallRepository` node methods, and `ServerFirewall.plan_id`. Existing `server_firewalls` payloads already hold the effective rules copied from any applied plan, so those rules remain readable; the old `plan_id` field is ignored on decode and disappears on the next save. The `/api/v1/firewall/plans` handlers and DTOs are removed, and server firewall clearing moves from `firewall delete` to `firewall update`. The alternative of migrating plans into per-node rules was rejected because plans were server rule sets, not node UFW policies, and the plan UI is being replaced.

### Node runtime

The node image in `docker/images.Dockerfile` installs the `ufw` package, and `scripts/setup-wsl.sh` installs it for the WSL2 node; `docs/agents/node.md` and `docs/agents/environment.md` describe the node firewall runtime and the forwarding requirement. When UFW is missing or cannot be used, the agent reports the node firewall unavailable with the reason and keeps serving all other node operations. The agent runs as root in the node container; on a host without UFW or without permission to run it, the same unavailable path applies rather than failing the agent.

## Risks / Trade-offs

- [A bad rule set locks the panel out of the node] → refuse enabling or replacing rules on an enabled node unless an allow rule covers the agent gRPC port, name the port in the 409, and confirm disabling in the UI.
- [Applying rules cuts off hosted instances] → ensure forwarding remains allowed as part of every apply and test the UFW command sequence against the Incus and Docker forwarding requirement.
- [A host command fails mid-apply] → snapshot before mutation, verify after mutation, restore the snapshot on any failure, and serialize operations per node.
- [Live list reads call every agent on the page] → bound the page size through the shared pagination contract, keep each agent call bounded, report unreachable nodes without failing the page, and accept the cost instead of serving stale cached state.
- [UFW output varies across versions or contains application profiles] → parse `ufw status verbose` and `ufw show added` with fixture tests, preserve application-profile rules, and fail the read with the reason on unrepresentable lines rather than overwriting them.
- [Removing plan permissions breaks stored role grants] → drop the retired grants in the same migration, keep `firewall list`, `firewall view`, and `firewall update`, and cover the migration with role tests.
- [Overlap with the active `minimal-interface` Firewalls placeholder] → this change's `admin-console` delta replaces the placeholder, and the implementation updates the active `minimal-interface` change's placeholder declaration in the same session so only one Firewalls screen definition exists.

## Migration Plan

1. Add the node firewall domain model, host firewall trait, UFW adapter, protocol calls, mock agent state, and panel gateway mapping.
2. Add the `FirewallService` node firewall use cases, audit events, HTTP endpoints, and permissions; keep the old plan routes until the frontend client is regenerated.
3. Regenerate the OpenAPI client, build the shared node firewall editor, replace the admin Firewalls placeholder with the node list and editor, add the node detail Firewall section, and remove plan client usage.
4. Remove the plan routes, handlers, DTOs, entities, repositories, cached node firewall persistence, and retired permissions; add the migration that drops `firewall_plans` and `node_firewalls` and preserves `server_firewalls` rules.
5. Install UFW in the node runtime and update the runbooks. Rollback before the table drop restores the plan routes and screen; node firewall state lives on the node, so no firewall data is lost by a rollback.

## Testing

Domain tests cover rule validation, the management-port guard, `ServerFirewall` without a plan, retired permissions, and audit event names. `node/ufw-firewall` tests cover command mapping, parsing, forwarding and default policies, profile preservation, snapshot and rollback, serialization, and unavailable UFW using a fake command runner. Agent-core and agent-grpc tests cover the host firewall trait, deterministic mock state, proto mapping, error mapping, and mTLS rejection. Gateway and service tests cover live reads, mutations, unreachable and unavailable mapping, and audit entries. Router tests cover the list and node firewall endpoints, every status code, node restrictions, retired plan routes, and server firewall permission changes. Frontend component tests cover the shared editor modes, presets, inline editing, staged changes, enable/disable confirmation, unavailable and unreachable states, the Firewalls screen gating, and the node detail section; E2E covers the full administrator flow and permission gating.
