# Tasks

## 1. Snapshot lifecycle

- [ ] 1.1 Add the snapshot port to `agent-core` (create, list, restore, delete; snapshot record with server id, kind, size, created time) with a deterministic mock; add red tests for the record and the port; verify `cargo test -p agent-core` passes.
- [ ] 1.2 Implement instance snapshot create, list, restore, and delete in `provider-incus` against the Incus snapshot endpoints, reporting the Incus reason on refusal; add red tests for each operation; verify `cargo test -p provider-incus` passes.
- [ ] 1.3 Implement a game server data snapshot in the agent: stop the server or use the Wings backup path, copy the data directory into the snapshot, and record its size; add red tests for a stopped server, a running server, and a refused snapshot; verify `cargo test -p agent-http` passes.
- [ ] 1.4 Serve the `instance.snapshot_*` actions from the action server; add red tests for create, list, restore, delete, unknown server, and refusal; verify `cargo test -p agent-http` passes.

## 2. Archive export

- [ ] 2.1 Add the archive port to `agent-core` and the agent: export a snapshot or backup as one compressed tarball into an archive location or an S3 host, writing to a partial file, flushing, renaming, and recording size, SHA-256, and a manifest; add red tests for the finished file, an interrupted export leaving no archive, and an S3 upload; verify `cargo test -p agent-core` passes.
- [ ] 2.2 Refuse an archive export into a location whose purpose is not archive, and record the location and path or object key with the archive; add red tests; verify `cargo test -p agent-http` passes.
- [ ] 2.3 Serve the `instance.archive_export` action and the archive read actions; add red tests for export, list, and unknown location purpose; verify `cargo test -p agent-http` passes.

## 3. Verify and restore

- [ ] 3.1 Verify an archive's SHA-256 before a restore and on a verify action, and report a missing file as missing and a mismatched file as corrupt; add red tests for a valid archive, a corrupt archive, a missing file, and an on-demand verify; verify `cargo test -p agent-core` passes.
- [ ] 3.2 Restore an archive into a new or existing server after verification, leaving the existing server unchanged when the import fails; add red tests for a new server, an existing server, and a failed import; verify `cargo test -p agent-http` passes.
- [ ] 3.3 Serve the `instance.archive_restore` and `instance.archive_verify` actions; add red tests; verify `cargo test -p agent-http` passes.

## 4. Panel service, persistence, and retention

- [ ] 4.1 Add the snapshot and archive records to the domain and persistence (server, kind, size, checksum, location and path or object key, lock, created time, integrity state) with a migration and red tests; verify `cargo test -p persistence` passes.
- [ ] 4.2 Add the panel service and HTTP routes for snapshot create, list, restore, and delete, archive export, restore, verify, download, lock, and delete, with permission checks and 404/409/422 behavior; add red `app-servers` and `http-servers` tests and document the routes in `docs/agents/rest-api.md`; verify the affected crate tests pass.
- [ ] 4.3 Add retention: keep the newest archives per server according to its retention count, prune the oldest, skip a locked archive and prune the next oldest, and remove file and record together; add red `app-servers` tests; verify `cargo test -p app-servers` passes.

## 5. Node report and download

- [ ] 5.1 Report every archive the node holds with its size and integrity state in the status snapshot, and show the state the node reports; add red `agent-http` and `app-nodes` tests for a present archive, a missing file, and a corrupt file; verify `cargo test -p agent-http -p app-nodes` passes.
- [ ] 5.2 Serve an archive download on the node's data port with a ticket the panel hands out after authorization; add red `agent-http` and `http-servers` tests that the panel answers a node data URL with a ticket and no archive bytes cross the panel; verify `cargo test -p agent-http -p http-servers` passes.

## 6. Frontend and docs

- [ ] 6.1 Add the snapshot and archive section to the server detail screen: create a snapshot, export it to a location, list snapshots and archives with size and integrity state, restore, delete, lock, and download; add red frontend tests for each action and the corrupt and missing states; run the focused frontend tests and verify `bun run lint` passes.
- [ ] 6.2 Update `docs/agents/interface-design.md` for the snapshot and archive section and the server detail copy, and `docs/agents/node.md` for snapshot and archive storage; verify `openspec validate --all --strict` passes.

## 7. Verification

- [ ] 7.1 Run `openspec validate add-node-snapshots-and-archives --strict` and fix every validation issue.
- [ ] 7.2 Run the affected crate tests, the focused frontend tests, and `just verify` where the environment allows; report any command blocked by unreachable Docker or missing host sockets.

## Workflow follow-up

- Archive `openspec/changes/rework-node-control-plane` before archiving this change, because this change builds on its action contract, storage locations, and data port.
- Sync the delta specs and archive this change once every task above is complete.
