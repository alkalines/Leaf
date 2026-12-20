# Proposal

## Why

`minimal-interface` removed the server Transfers page from the server sidebar because the existing implementation was an administrator-only form that required comma-separated allocation and backup ids, showed a static status, and depended on an unsafe node-report endpoint that no node calls. Server owners and permitted subusers cannot move their servers, the panel drops the progress steps the nodes already stream, a running server can be marked running on the new node without being started there, and an interrupted transfer can remain in progress forever.

## What Changes

- **Server transfer permission:** add `settings.transfer` to the server permission catalog under Settings. The server owner, a member of the owning organization, an administrator holding `server update`, and a subuser granted `settings.transfer` SHALL start, read, cancel, and list options for a single-server transfer through the shared server access rules; other callers SHALL be refused. Batch transfers remain administrator-only on node administration with `node update`.
- **Transfer options:** add `GET /api/v1/servers/{id}/transfer/options` returning the in-scope online target nodes with their free allocations and the server's backups stored on the source node, so the interface offers pickers instead of raw ids. Starting a transfer SHALL validate the target node, capacity, at least one free target allocation, and that every chosen backup belongs to the server and is stored on the source node, refusing invalid input with 422 and reserving nothing.
- **Safe execution and state transitions:** starting a transfer SHALL refuse locked, rescue-mode, suspended, uninstalled, restoring, and otherwise busy servers with 409. A running server SHALL be stopped before export, moved while the server is in the migrating state, and restarted on the target node after success; a failure or cancellation SHALL leave it on the source node in its prior state, restarting it when it was running, and SHALL release reserved allocations. Power, lifecycle, suspension, and deletion actions SHALL be refused with 409 while a transfer is active.
- **Progress-aware completion:** the transfer record SHALL carry a phase (`queued`, `stopping`, `exporting`, `importing`, `finalizing`), progress percent and message, whether the server was running, the initiating user, and an update time. The worker SHALL consume the progress steps and final result streamed by the source and target nodes, persist phase and throttled progress, settle success or failure itself, and ignore late or duplicate results. **BREAKING** `POST /api/v1/servers/{id}/transfer/report` is removed because it is user-authenticated, unused by nodes, and lets a caller fake completion; the transfer view identifies nodes by name and allocations and backups by address and name.
- **Cancellation and timeout:** cancelling an active transfer SHALL tell the node currently running the transfer (source while stopping or exporting, target while importing) to stop, release reserved allocations, restore the server's prior state, and record the cancelling actor. A new panel setting `transfer_timeout_minutes` SHALL fail a transfer whose worker stops reporting progress, cleaning up the node and reservations and continuing batch items; zero waits without limit.
- **Live Transfers page:** restore the server Transfers route and sidebar entry for both virtual machines and containers, shown only when the caller holds `settings.transfer`. The page SHALL show the active or latest transfer with status, phase, progress, node names, selected allocations and backups, error, and timestamps; poll while a transfer is in progress; start a transfer from a sheet with node, allocation, and backup pickers; and cancel after confirmation. Controls SHALL be hidden without permission, API refusals SHALL surface as errors, and terminal states SHALL refresh the server, allocations, and backups.
- **Audit and activity:** starting, completing, failing, cancelling, and timing out a transfer SHALL record server activity events naming the initiating actor when known, the source and target nodes, the selected allocations and backups, and the failure, timeout, or cancellation reason.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `transfers`: replaces the administrator-only transfer and callback flow with server-permission authorization, validated options and selection, safe stop-and-restart state transitions, progress-aware worker-owned completion, cancellation at the active node, timeout recovery, activity attribution, and the live Transfers page.
- `servers`: the server detail interface adds the permission-gated Transfers page back to its routed sidebar pages.

## Impact

`backend/crates/domain/domain-access` (server permission catalog), `backend/crates/domain/domain-servers` (transfer phase, progress, and state methods; server transfer state restoration), `backend/crates/domain/domain-nodes` (transfer progress sink on the node gateway), `backend/crates/infra/agent-client` (forward node transfer progress steps), `backend/crates/app/app-servers` (transfer authorization, options, execution, completion, cancellation, timeout, activity), `backend/crates/domain/domain-settings`, `backend/crates/app/app-settings`, and `backend/crates/http/http-settings` (transfer timeout setting), `backend/crates/http/http-servers` (transfer routes, options endpoint, removal of the report route, view fields), `backend/crates/infra/persistence` and `backend/crates/infra/db-migration` (transfer progress columns), `backend/bins/worker` (progress persistence and timeout recovery), the generated OpenAPI client, `frontend/src/components/interface/server-shell.tsx` and the server route tree (permission-gated Transfers entry), `frontend/src/features/servers/detail/transfers.tsx` (rebuilt page and tests), the admin runtime settings screen (transfer timeout), navigation and access tests, and `docs/agents/rest-api.md`.

This change depends on `minimal-interface` for the server-scoped sidebar and route layout. `minimal-interface` removes the Transfers page and lists it as not offered; the implementation SHALL restore the page and update that requirement so Transfers follows `settings.transfer` instead of being absent.
