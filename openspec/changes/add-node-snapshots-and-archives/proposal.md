# Proposal

## Why

A node can already back up a server to a node-local or S3 host, but it cannot take a point-in-time snapshot of a running server and keep it as one ordinary file. Incus snapshots are created only as an internal step for publishing a template (`backend/crates/node/provider-incus/src/capabilities.rs:369-399`), volume snapshots are not used at all, and there is no way to export a server's previous state as a single archive that an administrator can keep, move, verify, or download. This change builds on the storage locations added by `rework-node-control-plane`.

## What Changes

- A snapshot is a point-in-time copy of a server: an Incus snapshot for a VM or container, and a data-directory snapshot for a game server. An administrator can create, list, restore, and delete snapshots, and the panel records each one with its server, kind, size, and creation time.
- An archive is one file exported from a snapshot or a backup — a compressed tarball — written into a storage location on the node or to an S3-compatible host, with a recorded size, SHA-256 checksum, and a manifest naming the server, its kind, its configuration at that moment, and what the archive contains.
- Archives are written safely and verified: the node writes to a partial file, flushes it, renames it into place, records the checksum, verifies the checksum before a restore and on demand, and reports a missing or mismatched file as missing or corrupt instead of failing silently.
- An archive can be restored into a new or existing server on the same node, after its checksum is verified, and into a chosen storage location.
- Archives follow a retention policy: the panel keeps the newest count per server or per policy, prunes the oldest, and never prunes a locked archive. Pruning removes the file and the record together.
- The node reports every archive it holds — present, size, and last verified state — in its status snapshot, so a missing file is visible on the node and in the panel.
- The archive file can be downloaded by an administrator through the node's data port with a ticket.

## Capabilities

### New Capabilities

- `snapshots`: point-in-time copies of a server and the single-file archives exported from them, including verification, restore, retention, and the node's report of the files it holds.

### Modified Capabilities

- `storage`: an archive is stored on a storage location with an archive purpose, or on an S3-compatible host, and its location and path are recorded with it.

## Impact

- Node: `backend/crates/node/provider-incus` gains general instance snapshot create, list, restore, and delete and volume snapshots; `backend/crates/node/agent-core` gains snapshot and archive ports; `agent-http` gains the snapshot and archive actions; the agent writes and verifies archives on a storage location.
- Panel: `app-servers` or a new `app-snapshots` service, `http-servers`, persistence for snapshots and archives, and a server detail screen section listing snapshots and archives with create, restore, delete, and download.
- Frontend: server detail shows the snapshot and archive list and the actions.
- Docs: `docs/agents/node.md`, `docs/agents/rest-api.md`, and `docs/agents/interface-design.md`.
- Depends on `rework-node-control-plane` for the action contract, the storage locations, and the data port.

## Out of Scope

- Incremental or differential snapshot chains; every archive is a full copy.
- Cross-node server transfer; the `transfers` capability already covers moving a server, and an archive is a file, not a transfer.
- Database and panel backups; the `backups` capability already covers those.
- Automatic scheduled snapshots; this change adds the manual lifecycle and the retention policy, and a schedule is a later change.
