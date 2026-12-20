# Design

## Context

See `proposal.md` for motivation. Current state that shapes the approach:

- `TransferService::start` and `cancel` reject non-administrators with `is_admin`, `start_batch` and `cancel_batch` do the same, and the HTTP transfer routes require `server update` or `node update`. The prior server Transfers page and sidebar entry were gated by the session's administrative permissions, and `minimal-interface` removes the page and sidebar entry, so owners and subusers cannot move servers.
- `Transfer` stores only ids, status (`in_progress`, `successful`, `failed`, `cancelled`), error, and timestamps. It has no phase, progress, `was_running`, initiating user, or update time, and `TransferView` returns raw node, allocation, and backup ids.
- The node protocol already streams `TransferProgress` steps with a message and optional percent for export and import, and `WingsProvider` emits steps such as "archiving the server files" and "restoring the server files". `agent-client` drains that stream in `drain_transfer`, discards every `Step`, and returns only the final result. `NodeGateway::transfer_instance` takes no progress callback.
- `TransferService::run_transfer` calls the gateway and handles failure, but on success it returns without moving the server or marking the transfer successful. Completion only happens through `POST /api/v1/servers/{id}/transfer/report`, a user-authenticated route requiring `server update` that no node calls; it also accepts a failure or success report after completion.
- A running server is moved without being stopped first: `Server::begin_migrate` sets the server to `migrating` and `complete_migrate` returns it to its prior status, which is `running` even though nothing started the instance on the target node. Failure and cancellation call `fail_migrate`, which puts the server in `error` instead of restoring its prior state. Cancellation always asks the source node to cancel, even while the target node is importing.
- `ServerAccess` and `GET /api/v1/servers/{id}/access` already resolve owner, organization member, administrator with `server update`, and subuser permissions; `ServerPermission` is a closed catalog grouped by area. `minimal-interface` defines the server-scoped sidebar and routed pages and currently removes the Transfers page; `add-user-server-clone-migration` proposes a separate `/servers/{id}/permissions` endpoint and `settings.clone`/`settings.migrate` permissions.
- `GET /api/v1/nodes/placement` lists visible nodes, but `GET /api/v1/nodes/{id}/allocations` requires the administrative `allocation list` permission and exposes every allocation on the node. `GET /api/v1/servers/{id}/backups` requires `backup.read` and lists backups on all nodes. Neither endpoint describes which nodes can host a specific server or which backups can move.
- Panel settings already carry `transfer_batch_timeout_minutes` with a zero-means-unlimited rule and an admin runtime settings field. Single transfers have no timeout or recovery path.
- The server Activity Log reads activity records from the audit sink; transfer code records `ServerTransferStart`, `ServerTransferComplete`, `ServerTransferFail`, `ServerTransferCancel`, `ServerTransferBatch`, and `ServerTransferBatchCancel`, while `ServerTransferTimedOut` exists unused.

## Goals / Non-Goals

**Goals:**

- One authorization path for single-server transfers through `ServerAccess` and a new `settings.transfer` server permission, with the interface reading the existing `/access` endpoint.
- Backend-computed transfer options and validation so the interface never selects an ineligible node, taken allocation, or foreign backup.
- Safe stop-and-restart execution, worker-owned settlement and progress persistence, cancellation at the active node, timeout recovery, and idempotent retries.
- A live Transfers page that shows progress, names instead of raw ids, selection pickers, cancellation confirmation, and error surfacing.
- Activity records that identify the initiating actor, nodes, selection, and outcome reason.

**Non-Goals:**

- Redesigning the administrator batch-transfer screen on node detail, changing batch endpoints, or exposing batch-item progress; shared settlement and cancellation helpers still serve batch items.
- Adding a WebSocket or server-sent event channel for transfer progress.
- Changing backup retention semantics: chosen source-node backups move, unchosen source-node backups are deleted on success, and backups on other nodes stay untouched.
- Ownership transfer, cross-cluster transfer, billing, quotas, or changing the node protobuf messages.

## Decisions

### 1. Single-server transfer is a server permission

Add `ServerPermission::SettingsTransfer` (`settings.transfer`) to the `Settings` area of `domain-access`. The single-transfer HTTP handlers resolve the server and actor through `actor_for_server` with `[ServerPermission::SettingsTransfer]` and pass the attached access to `TransferService`. The service checks `access.require(ServerPermission::SettingsTransfer)` for start, options, and cancel and resolves visibility for the read; `ServerAccess` already grants every server permission to the owner, an organization member, and an administrator holding `server update`, while a subuser holds only their explicit grant. Strangers get 404 and visible callers without the grant get 403. Batch transfer endpoints keep the administrative `node update` requirement because a batch operates on a whole node rather than one server's detail page.

The frontend keeps using `GET /api/v1/servers/{id}/access`, which already returns `full_access` and the effective permission names, and shows the Transfers sidebar entry and page controls only when `settings.transfer` is held. No second permissions endpoint is added; if `add-user-server-clone-migration` lands first, its `/permissions` endpoint and `/access` must be reconciled to one source rather than keeping both.

- **Why:** transfer is a server-scoped settings action that owners and subusers should be able to hold, and `ServerAccess` is the single authorization helper for server endpoints.
- **Alternative rejected:** keeping the administrator-only check. That keeps the page unusable for owners and subusers and duplicates authorization between the HTTP layer and the service. Reusing `settings.migrate` was rejected because cluster migration and node transfer are separate operations with different preconditions and audit records.

### 2. A dedicated options endpoint feeds the pickers

Add `GET /api/v1/servers/{id}/transfer/options`, authorized by `settings.transfer`, returning the source node, eligible target nodes with their free allocations, and the server's source-node backups:

```json
{
  "source_node": { "id": "…", "name": "node-a" },
  "target_nodes": [
    {
      "id": "…",
      "name": "node-b",
      "status": "online",
      "allocations": [
        { "id": "…", "address": "203.0.113.10:25565", "alias": null }
      ]
    }
  ],
  "backups": [
    { "id": "…", "name": "daily-1", "created_at": "…", "size_bytes": 1024 }
  ]
}
```

The service includes only nodes that are online, fall within the caller's node scope, differ from the server's node, pass `Node::viable_for` for the server's spec against the target's current residents including overallocation, and have at least one free allocation. Backups are limited to those belonging to the server and stored on the source node. The same rules are enforced in `TransferService::start`: the target node must be online, in scope, different, and viable (404 for out-of-scope or unknown, 422 for the source node, 406 for capacity), at least one allocation is required and each must be free on the target (422 otherwise, rolling back any claimed reservations), and every chosen backup must belong to the server and be stored on the source node (422 otherwise). Duplicate allocation or backup ids are rejected with 422. The view returns allocation addresses and backup names, not raw ids.

- **Why:** the backend owns capacity, node scope, and ownership rules; reusing the administrative allocation endpoint would either expose every node port to owners or require relaxing its permission. Returning only eligible candidates also avoids leaking node capacity numbers.
- **Alternative rejected:** keeping comma-separated ids and validating only on submit. That makes the form error-prone and forces the user to know internal ids. Reusing `/nodes/placement` and `/nodes/{id}/allocations` was rejected because placement has no per-server capacity and allocations require `allocation list`.

### 3. Transfer execution stops and restarts the server safely

`Transfer` gains `was_running: bool` and `requested_by: Option<UserId>` in addition to phase and progress. `TransferService::start` accepts an installed server in `running` or `stopped` state only, refuses suspended, locked, rescue-mode, restoring-backup, installing, and otherwise busy servers with 409, and calls `Server::begin_migrate` with rescue refusal enabled. The worker's `stopping` phase stops the instance on the source node when `was_running` is true and marks the server stopped; a stopped server skips this phase.

On success the worker imports the archive on the target, restarts the instance on the target when `was_running` is true, and only then commits the move: `complete_migrate` sets the server's node to the target, the first reserved allocation becomes primary, old allocations are released, chosen backups move to the target, unchosen source-node backups are deleted, other-node backups stay untouched, and the source instance is deleted. If the target restart fails, the worker removes the target instance, fails the transfer, releases target allocations, and restores the source server's prior state, so a failure never leaves the server marked running on the wrong node. For a stopped server no target start is needed and the move commits after import.

On failure or cancellation the server stays on the source node in its prior state. Add a domain method that clears the pending node and returns the server to its previous status (running or stopped) for recoverable aborts; if `was_running` was true, the worker restarts the instance on the source node. If the source restart itself fails, the server is marked error with the reason and the transfer records both reasons. `fail_migrate` remains for unrecoverable failures. Power, lifecycle, suspension, and deletion actions are refused with 409 while the server is in `migrating` or has an active transfer.

- **Why:** a server marked running must actually run on the node the panel names; stopping before export and restarting on the target before committing makes success and failure states consistent for single transfers and mirrors what batch transfers already do.
- **Alternative rejected:** allowing running servers to transfer live. Providers do not support live export for every kind, and the existing state machine already enters `migrating`. Leaving the server in `error` on failure was rejected because the source instance is intact and the owner should not need to repair the server after a failed move.

### 4. The worker owns progress and settlement

Extend the domain `Transfer` with `phase` (`queued`, `stopping`, `exporting`, `importing`, `finalizing`), `progress_percent: Option<u8>`, `progress_message: Option<String>`, `was_running`, `requested_by`, and `updated_at`. Progress updates clamp percent to 0–100, never decrease, only apply while the transfer is active, and refresh `updated_at`. Add a migration adding these columns to `transfers` with defaults (`queued`, `false`, `null`, `created_at`), and update the persistence mapping and repository contract tests.

Change `NodeGateway::transfer_instance` to accept a progress sink (a `Send` callback or trait object receiving phase, optional percent, and message). `agent-client` forwards `TransferProgress::Step` messages from the export stream as `exporting` and from the import stream as `importing`, still returning the final result; the fake gateway records calls and can emit scripted progress. The worker `run_transfer` loads the active transfer, advances `stopping`, `exporting`, `importing`, and `finalizing`, persists phase changes immediately, throttles percent/message writes to meaningful changes (at least five percent or a message change, at most one write every two seconds), and settles success or failure through internal `complete_transfer` and `fail_transfer` methods shared by the worker, timeout recovery, and batch item completion. The public `POST /api/v1/servers/{id}/transfer/report` route, `TransferReport` DTO, and `TransferService::report` are removed. Batch `drive_batches` continues to observe the transfer status, so batch items settle from the worker's result without callbacks.

Add `TransferRepository::update_active` (or an equivalent conditional update) that changes a transfer only while its stored status is `in_progress`; terminal transitions also use a conditional update from `in_progress`. Whichever transition wins first is final, and late progress or results from the worker, cancel, or timeout are ignored. A retried job for a transfer that is already dispatched or finished does nothing, preserving idempotency.

- **Why:** the gateway call already streams progress and returns the final result; settling in the worker removes an unauthenticated completion endpoint and makes completion deterministic. Conditional updates make cancellation, timeout, and completion safe under races.
- **Alternative rejected:** keeping the HTTP report callback and securing it with a transfer credential. That adds a callback path nodes do not currently call and leaves the success path dependent on an external actor. Writing every progress step directly to Postgres was rejected because the node emits frequent steps and only meaningful updates need persistence.

### 5. Cancellation targets the active node and timeout recovers stuck transfers

Cancellation resolves the transfer's current phase: while queued, stopping, or exporting it asks the source node to cancel; while importing or finalizing it asks the target node (and the source node during finalizing) to cancel. It releases reserved allocations, restores the server's prior state on the source node (restarting a previously running server), marks the transfer cancelled only if still active, and records the cancelling actor and reason. Cancelling with no active transfer returns 406 and leaves a completed transfer untouched.

Add `transfer_timeout_minutes` to panel settings with the same validation as `transfer_batch_timeout_minutes` (default 60, zero waits without limit) and expose it in the admin runtime settings screen. The worker's transfer ticker scans active transfers whose `updated_at` is older than the timeout, cancels the active node, releases allocations, restores the server on the source node, marks the transfer failed with a timeout reason, and records `ServerTransferTimedOut`; batch items then observe the failed transfer and continue with the next item. A transfer whose job crashes without updating is recovered by this pass.

- **Why:** cancellation must stop whichever node is doing work, and a worker crash or unreachable node must not leave a server stuck in `migrating` with reserved allocations forever.
- **Alternative rejected:** reusing `transfer_batch_timeout_minutes` for single transfers. That setting is scoped to batch item waiting and its name would mislead operators; a separate setting keeps both timeouts explicit.

### 6. The interface polls the transfer while it runs

The Transfers page keeps the existing route `/servers/$serverId/transfers` and restores the sidebar entry for both virtual machines and containers with `allowed: access?.can("settings.transfer")`. The page queries `GET /api/v1/servers/{id}/transfer` with React Query and sets `refetchInterval` to two seconds only while the response status is `in_progress`; on a terminal transition it stops polling and invalidates the server detail, allocations, and backups queries. Transfer options are queried only when the Start transfer sheet opens. The page shows the active transfer in a `SettingsGroup` with a status badge, phase, progress bar and message, source and target node names, allocation addresses, backup names, error alert, timestamps, and a Cancel transfer button opening an `AlertDialog`. When no transfer is active, it shows the latest finished transfer's outcome and error, or an empty state when none exists. The Start transfer `FormSheet` holds a target node select, an allocation checkbox list reset when the node changes, and a backup checkbox list preselected with all source-node backups and a warning that unchosen source-node backups are deleted on success; submit stays disabled until a node and at least one allocation are selected, and API errors stay in the sheet. Callers without `settings.transfer` see the sidebar entry hidden and a direct route renders an empty state without issuing transfer requests.

- **Why:** polling a single small authenticated endpoint fits the existing TanStack Query patterns, stops on its own, and needs no new realtime transport; the backend remains the only source of eligibility and state.
- **Alternative rejected:** a WebSocket or SSE stream. It adds connection management, authentication, and test complexity for a page that only needs second-level progress. Deriving eligibility or progress in React was rejected because the backend owns business rules.

### 7. Activity events reuse the existing transfer vocabulary

Keep the operational activity events `ServerTransferStart`, `ServerTransferComplete`, `ServerTransferFail`, `ServerTransferCancel`, `ServerTransferBatch`, and `ServerTransferBatchCancel`, and use the existing `ServerTransferTimedOut` for timeout failures. Each single-transfer event carries the transfer id, source and target node ids, chosen allocation ids and backup ids, and the initiating user from `Transfer.requested_by` as the audit actor when known; cancellation uses the cancelling actor, and timeout uses the system context. Failure, timeout, and cancellation properties carry the reason. Subjects remain the server. The existing server Activity Log visibility rules (`activity.read` or `log list`) apply unchanged.

- **Why:** the event names already exist and the server Activity Log reads them; carrying the initiating user on the transfer lets worker-recorded outcome events identify who started the move.
- **Alternative rejected:** introducing a new transfer event family. That splits existing feeds and webhook filters and duplicates the audit vocabulary.

### 8. API and client changes are a clean cutover

`TransferView` returns source and target nodes with ids and names, allocations as objects with id, address, and alias, backups as objects with id and name, plus status, phase, progress percent and message, `was_running`, error, and timestamps. `TransferStartRequest` keeps `target_node`, `allocations`, and `backups` as id arrays validated by the service. The report route and DTO are removed. The options route is added with documented 403, 404, and 422 responses, and start and cancel document 403, 404, 406, 409, and 422 where applicable. Regenerate the OpenAPI client with `just gen-api` and update `docs/agents/rest-api.md`.

- **Why:** the interface needs names and labels rather than raw ids, and the report endpoint has no valid caller; a clean shape change avoids parallel legacy fields.
- **Alternative rejected:** adding parallel `*_names` maps alongside raw ids. That duplicates data and leaves the raw-id form available to new callers.

## Risks / Trade-offs

- [Progress persistence could write too often] → Persist phase changes immediately and throttle percent/message writes to meaningful changes (five percent or message change, at most every two seconds); tests use a fixed clock to assert throttling.
- [Changing `NodeGateway::transfer_instance` touches fakes and provider tests] → Add the progress sink in one gateway change and update the fake and contract tests in the same task group.
- [Cancel, timeout, and worker completion can race] → Use conditional updates that only transition from `in_progress`; terminal state wins and late progress or results are ignored; cover the races with service tests.
- [Target restart can fail after import] → Restart the target before committing the move; on restart failure remove the target instance, fail the transfer, release allocations, and restore the source state.
- [Deleting unchosen source-node backups can surprise users] → The options payload lists source-node backups, the sheet preselects all of them, and the warning states that unchosen ones are deleted on success.
- [Restart failure on the source after a failed move] → Mark the server error with the reason and record both reasons on the transfer so operators can see the source did not come back.
- [The admin runtime settings screen and its tests carry panel setting snapshots] → Add `transfer_timeout_minutes` to the same snapshots and UI field as `transfer_batch_timeout_minutes` in one task group.
- [`minimal-interface` removes the Transfers page and lists it as not offered] → Apply this change after `minimal-interface`, restore the route and sidebar entry with `settings.transfer`, and update its "Server pages" requirement so Transfers follows the permission.

## Migration Plan

1. Add the transfer progress columns in a new database migration with defaults so existing rows become `queued` transfers with `updated_at = created_at`, `was_running = false`, and no initiating user; add `transfer_timeout_minutes` to panel settings defaults.
2. Ship the backend changes together: permission catalog, domain state and progress, persistence mapping, gateway progress sink, worker settlement and timeout ticker, HTTP routes (options added, report removed), and regenerated OpenAPI client.
3. Ship the frontend page, sidebar gating, runtime settings field, and tests; update `docs/agents/rest-api.md`.
4. Rollback drops the added columns and reverts the routes and client; no node protocol change is required, so nodes need no coordinated deployment.

## Open Questions

None.
