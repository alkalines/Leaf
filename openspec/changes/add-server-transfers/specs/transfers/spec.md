# Spec Delta

## ADDED Requirements

### Requirement: Server transfer permission
The server permission catalog SHALL include `settings.transfer` under the Settings area. Starting, reading, cancelling, and listing options for a single-server transfer SHALL be allowed only to the server owner, a member of the owning organization, an administrator holding `server update`, or a subuser holding `settings.transfer`; a stranger SHALL receive 404 and a visible caller without the permission SHALL receive 403.

#### Scenario: Catalog lists the transfer permission
- **WHEN** the server permission catalog is fetched
- **THEN** `settings.transfer` appears under the Settings area

#### Scenario: Owner transfers their server
- **WHEN** the owner starts a transfer of their server
- **THEN** the transfer is accepted

#### Scenario: Subuser with transfer permission starts and cancels
- **WHEN** a subuser holding `settings.transfer` starts and then cancels a transfer
- **THEN** both requests are accepted

#### Scenario: Subuser without transfer permission refused
- **WHEN** a subuser without `settings.transfer` requests the transfer, its options, or its cancellation
- **THEN** the response is 403

#### Scenario: Administrator with server update transfers
- **WHEN** an administrator holding `server update` starts a transfer
- **THEN** the transfer is accepted

#### Scenario: Stranger sees nothing
- **WHEN** a user who is neither the owner, an organization member, an administrator, nor a subuser requests the transfer or its options
- **THEN** the response is 404

### Requirement: Transfer options and selection
`GET /api/v1/servers/{id}/transfer/options` SHALL return the target nodes that are online, in the caller's node scope, different from the server's node, and able to host the server's resources including overallocation, each with its free allocations, plus the server's backups stored on the source node. The Transfers page SHALL offer node, allocation, and backup pickers instead of raw ids and SHALL state that unchosen source-node backups are deleted when the transfer succeeds.

#### Scenario: Options list eligible targets and choices
- **WHEN** a permitted caller requests transfer options
- **THEN** eligible target nodes with their free allocations and the source-node backups are returned

#### Scenario: Ineligible targets omitted
- **WHEN** a node is offline, outside the caller's node scope, the source node, lacks capacity, or has no free allocation
- **THEN** that node is absent from the options

#### Scenario: Backups on other nodes omitted
- **WHEN** the server has a backup stored on a node other than its source node
- **THEN** the backup is absent from the transfer options

#### Scenario: Options require permission
- **WHEN** a visible caller without `settings.transfer` requests transfer options
- **THEN** the response is 403

#### Scenario: Picker replaces raw ids
- **WHEN** the user opens the Start transfer sheet
- **THEN** target nodes, allocations, and backups appear as selectable choices and no comma-separated id fields are shown

#### Scenario: Source backups preselected with warning
- **WHEN** the server has backups on its source node
- **THEN** the sheet preselects them and states that unchosen source-node backups are deleted when the transfer succeeds

### Requirement: Transfer progress view
The transfer view SHALL expose the source and target node names, chosen allocations by address, chosen backups by name, phase (`queued`, `stopping`, `exporting`, `importing`, `finalizing`), progress percent and message, status, error, and timestamps. Progress SHALL advance only while the transfer is in progress and SHALL be persisted as the nodes stream steps.

#### Scenario: Phases advance in order
- **WHEN** the worker stops the server, exports it, imports it, and finalizes the transfer
- **THEN** the transfer view reports `stopping`, `exporting`, `importing`, and `finalizing` in order

#### Scenario: Progress percent and message update
- **WHEN** a node streams a progress step with a percent and message
- **THEN** the transfer view shows the latest percent and message and the percent never decreases

#### Scenario: Finished progress stays fixed
- **WHEN** a progress update arrives after the transfer finished
- **THEN** the finished transfer is not modified

### Requirement: Live transfer status
`GET /api/v1/servers/{id}/transfer` SHALL return the active transfer or the latest finished one. The Transfers page SHALL poll it while a transfer is in progress and stop polling once it finishes.

#### Scenario: Active or latest transfer returned
- **WHEN** the caller requests the transfer and no transfer is active
- **THEN** the latest finished transfer is returned, or 404 when none exists

#### Scenario: Page polls while active
- **WHEN** the Transfers page is open while a transfer is in progress
- **THEN** it refreshes the transfer and updates the phase, progress, and status, and stops polling once the transfer finishes

### Requirement: Transfer timeout and recovery
A transfer SHALL fail when the worker stops updating it for longer than the configured `transfer_timeout_minutes`; zero waits without limit. A timed-out transfer SHALL ask the active node to stop, release reserved allocations, restore the server to its prior state on the source node, record the timeout, and let a batch continue with its next item.

#### Scenario: Transfer times out
- **WHEN** an active transfer receives no progress update for longer than the configured timeout
- **THEN** it is failed with a timeout reason, its allocations are free, the active node is asked to stop, and the server is restored on the source node

#### Scenario: Zero timeout waits without limit
- **WHEN** the configured timeout is zero
- **THEN** an idle transfer is not failed by timeout

### Requirement: Transfer job idempotency
A retried transfer job SHALL NOT dispatch a second node transfer or undo a finished transfer. When a failure leaves the source instance unable to return to its prior state, the server SHALL be marked error with the reason.

#### Scenario: Retried job is idempotent
- **WHEN** the transfer job runs again for a dispatched or finished transfer
- **THEN** no second node transfer is dispatched and a finished transfer is unchanged

#### Scenario: Unrecoverable source failure
- **WHEN** a failure leaves the source instance unable to return to its prior state
- **THEN** the server is marked error with the reason

### Requirement: Transfer audit and activity
Starting, completing, failing, cancelling, and timing out a transfer SHALL each record a server activity event carrying the transfer id, source and target node ids, selected allocations and backups, and the initiating actor when known. Failure, timeout, and cancellation events SHALL carry the reason, and cancellation SHALL carry the cancelling actor. The events SHALL appear in the server Activity Log for callers holding `activity.read` or `log list`.

#### Scenario: Start and success logged
- **WHEN** the owner starts a transfer and it completes
- **THEN** the server activity feed records a start event and a complete event with the owner as actor and the source and target nodes

#### Scenario: Failure logged with reason
- **WHEN** a transfer fails on a node
- **THEN** the server activity feed records a fail event with the reason

#### Scenario: Cancel logged with canceller
- **WHEN** a subuser cancels a transfer
- **THEN** the server activity feed records a cancel event naming the subuser and the reason

#### Scenario: Timeout logged
- **WHEN** a transfer times out
- **THEN** the server activity feed records a timeout event with the reason

#### Scenario: Transfer events appear in Activity Log
- **WHEN** the owner holding `activity.read` opens the server Activity Log
- **THEN** the transfer events appear in the feed

### Requirement: Server Transfers page
The server detail SHALL offer a routed Transfers page for virtual machines and containers, shown in the server sidebar only when the caller holds `settings.transfer`. The page SHALL show the active or latest transfer with status, phase, progress, node names, allocations, backups, error, and timestamps, and SHALL hide controls and send no transfer request without the permission.

#### Scenario: Owner opens Transfers
- **WHEN** the owner opens a virtual machine or container
- **THEN** the server sidebar offers Transfers and the page opens at its own route without a tab bar

#### Scenario: Subuser with permission sees the page
- **WHEN** a subuser holding `settings.transfer` opens the server
- **THEN** the Transfers link and page controls appear

#### Scenario: Caller without permission sees no controls
- **WHEN** a caller without `settings.transfer` opens the server or its Transfers route directly
- **THEN** the sidebar omits Transfers, the page shows an empty state without controls, and no transfer request is sent

#### Scenario: Active transfer card
- **WHEN** a transfer is in progress
- **THEN** the page shows its status, phase, progress, source and target node names, allocations, backups, error when present, and a Cancel transfer button that asks for confirmation

### Requirement: Transfer page actions
The Transfers page SHALL start a transfer from a sheet using the option pickers, confirm cancellation, show API errors, and refresh the server, allocations, and backups when a transfer finishes.

#### Scenario: Start transfer from the sheet
- **WHEN** the user picks a target node, allocations, and backups in the Start transfer sheet and submits
- **THEN** the page sends the chosen ids, closes the sheet, and shows the active transfer

#### Scenario: API refusal surfaced
- **WHEN** starting or cancelling a transfer is refused by the API
- **THEN** the page shows the API error and keeps the current state

#### Scenario: Terminal state refreshes server data
- **WHEN** an active transfer finishes
- **THEN** the page shows the final status and refreshes the server, allocations, and backups

## MODIFIED Requirements

### Requirement: Single server transfer
An authorized caller SHALL start a transfer of an installed server to another node, choosing at least one free target allocation and optionally backups. The server SHALL be running or stopped, unlocked, not in rescue, suspended, restoring, or already transferring; the target SHALL be online, in the caller's node scope, differ from the source, and have capacity including overallocation. Partial reservations SHALL be released; invalid input SHALL fail with 422 and reserve nothing.

#### Scenario: Transfer starts
- **WHEN** an authorized caller transfers an installed server to a node with capacity
- **THEN** a transfer record exists as in progress with phase `queued` and target allocations are reserved

#### Scenario: Target lacks capacity
- **WHEN** the target node cannot host the server's resources
- **THEN** the request fails with 406 and no allocation is reserved

#### Scenario: Busy server refused
- **WHEN** a transfer is requested while the server is suspended, locked, in rescue mode, restoring a backup, installing, or already transferring
- **THEN** the response is 409

#### Scenario: Partial allocation claim rolled back
- **WHEN** one of the requested allocations is taken
- **THEN** the request fails and any already-claimed allocations are released

#### Scenario: Invalid selection refused
- **WHEN** no allocation is chosen, an allocation is not free on the target, or a backup is unknown, foreign, or not on the source node
- **THEN** the response is 422 and no allocation is reserved

#### Scenario: Target outside node scope refused
- **WHEN** a node-restricted caller transfers to a node outside their scope
- **THEN** the response is 404

#### Scenario: Transfer to the source node refused
- **WHEN** the target node equals the server's current node
- **THEN** the response is 422

### Requirement: Transfer callbacks and completion
The panel SHALL settle a transfer from node results. On success it SHALL move the server to the target node and first chosen allocation as primary, release old allocations, move chosen backups, delete unchosen source-node backups, leave other-node backups untouched, remove the source instance, restart a previously running server, and mark it successful. On failure it SHALL mark it failed, release reserved allocations, keep the server on the source node in its prior state, and record the reason.

#### Scenario: Success from new node
- **WHEN** the new node reports transfer success
- **THEN** the server points to the new node and primary allocation, old allocations are free, the source instance is removed, and the transfer is successful

#### Scenario: Running server stops and restarts on target
- **WHEN** a running server's transfer succeeds
- **THEN** the source instance was stopped before export, the target instance is started, and the server reports running on the target node

#### Scenario: Listed backups move
- **WHEN** a transfer lists two backups and the new node reports success
- **THEN** the listed backups point to the new node and unlisted backups on the source node are removed

#### Scenario: Backup on another node untouched
- **WHEN** a backup is stored on a node other than the old node
- **THEN** the transfer leaves it unchanged

#### Scenario: Failure releases reservations
- **WHEN** either node reports failure
- **THEN** the transfer is failed with the reason, the target allocations are free, and the server remains on the source node in its prior state

#### Scenario: Success from old node refused
- **WHEN** the source node reports export completion without the target node reporting success
- **THEN** the transfer is not marked successful

#### Scenario: Late failure ignored
- **WHEN** a failure report arrives after the transfer succeeded
- **THEN** the completed transfer is not modified

#### Scenario: Replayed transfer grant refused
- **WHEN** a transfer grant is presented a second time
- **THEN** the node refuses the second use

### Requirement: Transfer cancellation
An authorized caller SHALL cancel an in-progress transfer. Cancellation SHALL ask the node currently running the transfer to stop, release reserved allocations, restore the server to its prior state on the source node, restarting it when it was running, and mark the transfer cancelled; cancelling with no active transfer SHALL fail with 406. A transfer SHALL block power, lifecycle, suspension, and deletion actions with 409 while active.

#### Scenario: Cancel active transfer
- **WHEN** an authorized caller cancels an in-progress transfer while the source node is exporting
- **THEN** the source node receives a cancel request, the transfer is cancelled, and the reserved allocations are free

#### Scenario: Cancel during import
- **WHEN** an authorized caller cancels an in-progress transfer while the target node is importing
- **THEN** the target node receives a cancel request and the transfer is cancelled

#### Scenario: Cancel without transfer
- **WHEN** an authorized caller cancels a server with no active transfer
- **THEN** the response is 406

#### Scenario: Power blocked during transfer
- **WHEN** a power action is requested during an active transfer
- **THEN** the response is 409

#### Scenario: Suspend and delete blocked during transfer
- **WHEN** a suspension or deletion is requested during an active transfer
- **THEN** the response is 409

#### Scenario: Cancelled running server restarted on source
- **WHEN** a running server was stopped for a transfer and the transfer is cancelled
- **THEN** the source instance is started again and the server reports running on the source node

#### Scenario: Cancel after completion refused
- **WHEN** a caller cancels after the transfer already succeeded
- **THEN** the response is 406 and the completed transfer is unchanged
