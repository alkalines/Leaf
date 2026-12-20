# Proposal

## Why

The panel has no working node firewall: `GET/PUT /api/v1/nodes/{id}/firewall` only reads and writes a cached row that reports CSF, native, or unsupported and never contacts the node, while the admin Firewalls screen manages firewall plans that the server firewall no longer uses. Administrators need to manage the node's real UFW host firewall, with the same Simple and Advanced rule editing used for servers, applied safely through the node agent and visible from the Firewalls screen and node detail.

## What Changes

- **Live node firewall over the node agent:** each node's UFW host firewall is read and changed through the gRPC + mTLS `NodeAgent` service. The state reports UFW availability, enabled state, and ordered rules with action (allow or deny), protocol (tcp, udp, icmp, or any), source, destination, and port or port range. A node without UFW reports it unavailable with the reason; an unreachable node reports unreachable instead of an empty firewall.
- **Safe application:** replacing rules applies the complete rule list, keeps default policies and forwarding allowed so hosted instances keep connectivity, preserves application-profile rules, and restores the previous rules and enabled state when the node fails. Enabling, or replacing rules on an enabled node, is refused with 409 when the rules would not allow TCP to the agent's gRPC port, so the panel cannot lock itself out of the node. Disabling keeps the rules for re-enabling.
- **Node firewall API and permissions:** `GET /api/v1/firewall/nodes` lists visible nodes with live firewall summaries, `GET /api/v1/nodes/{id}/firewall` reads one node, `PUT /api/v1/nodes/{id}/firewall` enables or disables it, and `PUT /api/v1/nodes/{id}/firewall/rules` replaces its rules. The endpoints require `firewall list`, `firewall view`, and `firewall update`, honor node restrictions, and return 400, 403, 404, 409, 422, and 503 as appropriate.
- **Audit:** enabling, disabling, and replacing rules write append-only audit entries with actor, node subject, outcome, and previous and new enabled state and rule count; failed attempts record a failure outcome.
- **Shared node firewall editor:** Simple and Advanced modes mirror the server firewall editor through an icon button group without tabs, with an Add rule sheet and presets, inline Advanced rule editing staged until Save, and an enable/disable control beside the mode group with an "Are you sure?" confirmation.
- **Admin Firewalls screen and node detail:** the admin Firewalls screen at `/admin/firewall` replaces the to-be-constructed placeholder with a node list and the shared editor, gated by `firewall list` and `firewall update`. The node detail screen gains a permission-gated Firewall section using the same editor.
- **Firewall plans retired:** the `/api/v1/firewall/plans` routes, the firewall plan entity and storage, plan assignment on server firewalls, the cached node firewall storage, the CSF and native kinds, and the `firewall create` and `firewall delete` permissions are removed. Server firewall rules remain directly managed per server through `/api/v1/servers/{id}/firewall` and `/api/v1/servers/{id}/firewall/rules`. **BREAKING** the firewall plan API and UI are removed and node firewall responses change shape.
- **Node runtime:** the node runtime image and WSL2 setup install UFW so the agent can manage the host firewall in the node container and under `just agent-real`.

## Capabilities

### New Capabilities

None. The change extends the existing `firewall` capability and its seams in `agent-protocol`, `node-runtime`, `nodes`, `admin-console`, and `plans`.

### Modified Capabilities

- `firewall`: node UFW firewall state, rules, enable/disable, safe application and rollback, node firewall API permissions, audit, shared editor behavior, server firewall rules without plans, and firewall plan retirement.
- `admin-console`: the Firewalls screen replaces the to-be-constructed placeholder with node firewall management.
- `nodes`: node detail gains a permission-gated Firewall section and node firewall endpoints follow node visibility and permissions.
- `agent-protocol`: node firewall read, rule replacement, and enable/disable calls over mTLS.
- `node-runtime`: UFW is available in the node runtime with clear degradation when missing.
- `plans`: firewall plans are retired; DNS and backup plans remain.

## Impact

Backend crates `domain-firewall`, `domain-access`, `domain-audit`, `domain-nodes`, `app-firewall`, `http-firewall`, `http-core` (permission checks), `infra/agent-client`, `infra/persistence`, `infra/db-entities`, `infra/db-migration`, `node/agent-core`, `node/agent-grpc`, a new `node/ufw-firewall` crate, `backend/crates/proto`, `backend/bins/agent`, and `backend/bins/api`; frontend admin Firewalls route, node detail screen, shared node firewall editor, server firewall tests that reference plans, generated API client, and affected component and E2E tests; `docker/images.Dockerfile`, `scripts/setup-wsl.sh`, and the node and frontend runbooks. No billing work, no new external services, and no change to how per-server firewall rules are pushed to instance providers beyond removing plan assignment.
