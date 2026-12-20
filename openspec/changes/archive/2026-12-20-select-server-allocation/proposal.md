# Proposal

## Why

The container creation dialog asks for an Allocation limit but not for the allocation itself. Creating a container always binds the lowest free port on the node, so a user cannot pick a specific address even though the node already lists its free allocations. The backend create request has no way to name an allocation, and the only allocation list endpoint is restricted to administrators, so a regular user creating a container has no list to choose from.

## What Changes

- **Choose the allocation on creation:** `POST /api/v1/servers` accepts an optional `allocation_id` naming a free allocation on the named node. When present, the panel binds that allocation to the new server; when omitted, the panel keeps choosing the lowest free allocation. A bound allocation is refused with 409, and an unknown allocation or one on another node is refused with 404 without storing a server.
- **Available allocation read:** add `GET /api/v1/allocations/available?node_id=`, open to any authenticated caller that can see the node, returning only free allocations on that node with their displayed address (node hostname replacing an unspecified bind IP, alias and port display respected). The administrative `GET /nodes/{id}/allocations` stays permission-gated.
- **Container dialog allocation select:** the container creation dialog gains an Allocation select listing Automatic plus the free allocations of the selected node, sends the chosen allocation id, resets the choice when the node changes, and leaves Automatic as the default. The virtual machine dialog is unchanged.
- **Specs, client, and tests:** update the deployment and servers specs, the REST route map, regenerate the frontend client, and cover the new behavior with router, service, and frontend tests.

## Capabilities

### Modified Capabilities

- `deployment`: server creation can name a free allocation to bind, refuses a bound or foreign allocation, and exposes the available allocations read used by the creation dialog.
- `servers`: the container creation dialog offers an Allocation select and sends the chosen allocation id; the virtual machine dialog does not offer one.

## Impact

Backend `app-servers` create service and `NewServer`, `http-servers` create request, `http-nodes` available allocations endpoint, their tests, and the e2e service fixtures; frontend `features/servers/list.tsx` and its tests; generated client and `backend/openapi.json`; `docs/agents/rest-api.md`; `openspec/specs/deployment/spec.md` and `openspec/specs/servers/spec.md`.
