# Proposal

## Why

When a VM (or any server) creation fails, the panel tells the user almost nothing about why. Two failure paths behave differently:

- A synchronous refusal (offline node, no capacity, no free allocation) reaches the creation dialog as a `problem+json` detail and is already rendered, but the backend messages are vague: "no capacity left on the node" does not say which resource does not fit, and "no free allocation is available on the node" does not name the node or what to do about it.
- An asynchronous provisioning failure records the reason on the server (`error_reason`, exposed by `GET /servers` and `GET /servers/{id}`), but no screen renders it: the user only sees an `error` badge with no way to learn what happened or what to change.

## What Changes

- **Placement refusals name the problem:** creating a server on a node whose capacity does not fit the request returns a 409 that names the node and each resource that does not fit with the requested and available amounts; a node without a free port allocation names the node in the refusal.
- **Failure reasons visible in the interface:** the server list shows a failed server's `error_reason` under its status badge, and the server-scoped sidebar shows it below the name and status, so a failed provisioning attempt explains itself without digging through the Activity Log.

## Capabilities

### Modified

- `servers` — placement and allocation refusals name the node and the blocking resource; the list and sidebar surface a failed server's failure reason.
- `interface` — the server-scoped sidebar shows the failure reason under the status; the server list status column shows the failure reason under the badge.

## Impact

- Backend: `domain-nodes` gains a capacity-shortage helper; `app-servers` uses it for the create conflict message. No API shape changes.
- Frontend: `features/servers/list.tsx` and `features/servers/server-sidebar.tsx` render `error_reason`; design contract and interface spec updated in the same change.
