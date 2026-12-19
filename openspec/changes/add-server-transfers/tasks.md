# Tasks

## 1. Transfer permission and domain state

- [ ] 1.1 Add `settings.transfer` to the `ServerPermission` catalog under Settings and cover the catalog listing and subuser set round-trip with `cargo test -p domain-access` tests.
- [ ] 1.2 Extend `Transfer` with phase, progress percent and message, `was_running`, `requested_by`, and `updated_at`, with methods for phase changes, monotonic active-only progress, terminal transitions, and restore; verify with `cargo test -p domain-servers` unit tests.
- [ ] 1.3 Add server transfer state handling: refuse locked and rescue-mode servers in `begin_migrate`, add a recoverable abort that restores the prior status, and refuse deletion during an active transfer; verify with `cargo test -p domain-servers` tests.
- [ ] 1.4 Add a conditional active-only transfer update to the repository contract and its in-memory and Postgres implementations, add the database migration for the new transfer columns, and map them in persistence; verify with repository contract tests and `cargo test -p persistence`.
- [ ] 1.5 Add `transfer_timeout_minutes` to panel settings with default 60 and zero-means-unlimited validation; verify with `cargo test -p domain-settings` and `cargo test -p app-settings` tests.

## 2. Gateway progress and transfer options

- [ ] 2.1 Add a progress sink to `NodeGateway::transfer_instance`, forward export and import `TransferProgress::Step` messages in `agent-client`, and update the fake gateway; verify with gateway and agent-client tests.
- [ ] 2.2 Add the transfer options service returning eligible target nodes with free allocations and source-node backups, and authorize single-server start, options, and cancel through `ServerAccess` with `settings.transfer` instead of administrator checks; verify with `cargo test -p app-servers` tests for owner, organization member, administrator, subuser, and stranger access.
- [ ] 2.3 Validate start input in the service: online in-scope target different from the source with capacity, at least one free target allocation, no duplicates, and backups that belong to the server and sit on the source node, rolling back partial reservations; verify with `cargo test -p app-servers` tests for each 404, 406, 409, and 422 case.

## 3. Execution, progress, cancellation, timeout, and activity

- [ ] 3.1 Implement worker transfer execution: stop a running source instance, advance phases, persist throttled progress, restart the target instance before committing the move, update the primary allocation and old allocations, settle backups, delete the source instance, and restore the prior server state on failure or cancellation; verify with `cargo test -p app-servers` transfer tests.
- [ ] 3.2 Remove `TransferService::report` and the public completion path, add internal complete and fail helpers using conditional transitions, and verify late results, duplicate job runs, and cancel races with `cargo test -p app-servers` tests.
- [ ] 3.3 Implement cancellation against the active node (source while queued, stopping, or exporting; target while importing or finalizing), releasing allocations and restarting a previously running server on the source; verify with `cargo test -p app-servers` tests including cancel without an active transfer.
- [ ] 3.4 Implement the single-transfer timeout recovery ticker using `transfer_timeout_minutes`, cancelling the active node, releasing allocations, restoring the server, recording `ServerTransferTimedOut`, and letting batch items continue; verify with worker and app-servers tests using a fixed clock, including the zero-unlimited case.
- [ ] 3.5 Record transfer activity events for start, complete, fail, cancel, and timeout with the initiating actor when known, source and target node ids, selected allocations and backups, and failure or cancellation reasons; verify with `cargo test -p app-servers` audit tests.

## 4. HTTP API, OpenAPI, settings API, and docs

- [ ] 4.1 Update transfer HTTP handlers to authorize through `actor_for_server` with `settings.transfer`, add `GET /api/v1/servers/{id}/transfer/options`, remove the report route and DTO, extend `TransferView` with node names, allocation addresses, backup names, phase, progress, and update time, and document error responses; verify with `cargo test -p http-servers` router tests.
- [ ] 4.2 Expose `transfer_timeout_minutes` through the panel settings HTTP API and its validation; verify with `cargo test -p http-settings` tests.
- [ ] 4.3 Regenerate the OpenAPI client with `just gen-api` and update the Transfers row in `docs/agents/rest-api.md` for the options endpoint and removed report route; verify the generated client and docs match the router.

## 5. Frontend Transfers page and runtime settings

- [ ] 5.1 Restore the Transfers route and server sidebar entry gated by `access.can("settings.transfer")` for virtual machines and containers, and update navigation and access tests to cover owner, subuser, and administrator visibility; verify with the server navigation and access component tests.
- [ ] 5.2 Rebuild the Transfers page with the active or latest transfer card showing status, phase, progress, node names, allocation addresses, backup names, error, and timestamps, polling only while in progress, refreshing server, allocations, and backups on terminal status, cancelling through a confirmation dialog, and rendering permission and empty states without transfer requests; verify with frontend component tests.
- [ ] 5.3 Add the Start transfer sheet with target node, allocation, and backup pickers, preselected source backups with the deletion warning, submit disabled until valid, and API errors kept in the sheet; verify with frontend component tests.
- [ ] 5.4 Add the `transfer_timeout_minutes` field to the admin runtime settings screen and update the panel setting mocks in frontend tests; verify with the runtime settings component tests.

## 6. Integration verification

- [ ] 6.1 Add a backend HTTP flow test covering start through progress phases to completion and cancellation for an owner and a permitted subuser; verify with `cargo test -p http-servers`.
- [ ] 6.2 Add a frontend integration test covering the owner and subuser transfer flow with polling and terminal refresh; verify with the server detail frontend test suite.
- [ ] 6.3 Run `just verify` and confirm every check passes.

## Workflow follow-up

- Update the archived `minimal-interface` server pages requirement so Transfers follows `settings.transfer` instead of administrator status.
- Archive the change after review and verification pass.
