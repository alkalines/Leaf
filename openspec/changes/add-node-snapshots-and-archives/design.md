# Design

## Context

See `proposal.md` for motivation. This change builds on `rework-node-control-plane`: it uses the action endpoint, the storage locations, the node data port, and the status snapshot that change adds.

- The Incus provider already creates instance backups, downloads their export archives, restores them, and imports archives (`backend/crates/node/provider-incus/src/api.rs:801-867`, `capabilities.rs:1460-1593`).
- It creates one fixed-name instance snapshot (`leaf-template`) as the source of a published image (`capabilities.rs:369-399`) and has no general snapshot list, restore, or delete.
- Wings creates local or S3 backups as tarballs (`node/wings/server/backup/backup.go:170`) and restores them (`router/router_server_backup.go`); a game server's data is a directory the agent can also read directly.
- The `backups` capability already covers backup hosts, plans, rotation, restore history, locking, and checksums.

## Goals / Non-Goals

**Goals:**

- A snapshot lifecycle a user can drive: create, list, restore, delete.
- One archive file per snapshot or backup, with a checksum, a manifest, and a known location.
- A restore path that refuses a file it cannot verify.
- Retention that never removes a locked archive and always removes file and record together.

**Non-Goals:**

- Incremental chains, scheduling, or cross-node transfer (see the proposal).
- Changing the existing backup mechanism: a backup stays a backup; an archive is an export of a snapshot or backup.

## Decisions

**Snapshots come from the runtime that owns the data.** For a VM or container, a snapshot is an Incus instance snapshot (`POST /instances/{name}/snapshots`), which Incus creates atomically; for a game server, it is a copy of the data directory taken by the agent while the server is stopped, or through Wings' own backup mechanism if the server is running. Rejected: snapshotting a running game server by copying its directory directly, because a running process writes into it and the copy would be inconsistent.

**An archive is the existing export, wrapped with integrity metadata.** For a VM or container, the archive is the Incus backup export of the snapshot, which the provider already produces and restores. For a game server, it is a compressed tar of the snapshot directory. Both are written as one file with a recorded SHA-256, size, and manifest. Rejected: a new archive format, because the provider already imports and exports Incus archives and a second format would be a second restore path to test.

**Write atomically, verify on both ends.** The node writes to `<archive>.partial`, flushes, and renames; it records the checksum of the finished file. The panel stores the checksum, and the node verifies it before a restore and on a verify action. A missing or mismatched file is reported as missing or corrupt in the status snapshot, so a restore never starts on a file it cannot trust. Rejected: trusting the file because the record exists, because the record and the file can drift when an operator cleans the disk by hand.

**Restore verifies first, then writes, and leaves the server alone on failure.** The node reads and verifies the archive before touching the instance; a failed import leaves the existing server as it was and reports the reason. Rejected: restoring in place and rolling back on failure, because a partial restore is worse than a refused one.

**Retention is a panel policy, pruning is a node action.** The panel decides which archives to prune from its records and tells the node to remove the file and the record together; a locked archive is skipped and the next oldest is pruned. Rejected: the node pruning on its own, because the panel owns the retention count and the lock flag.

**Archive placement uses the storage locations from the control-plane change.** An archive is written into a location with the archive purpose or uploaded to an S3 host; a location with another purpose is refused. The location and path or object key are recorded with the archive. Rejected: writing archives next to the instance's data, because that puts backups on the same disk as the data they protect.

## Risks / Trade-offs

- [A full archive per snapshot is expensive in space and time] → Retention counts and locking bound the space; the snapshot itself is cheap and can be kept without an archive until an archive is needed.
- [A running game server's snapshot can be inconsistent] → The agent stops the server or uses Wings' backup mechanism; the snapshot records which one it used.
- [Checksum verification reads the whole archive] → Verification on restore is paid once and is the point; the on-demand verify is explicit, not automatic on every snapshot read.
- [Archive files can be removed outside the panel] → The status snapshot reports them missing and a restore refuses them.

## Migration Plan

1. Land after `rework-node-control-plane`, which supplies the action contract, storage locations, and data port.
2. No data migration: existing backups stay as they are; archives are new records.
3. Rollback removes the snapshot and archive actions and their records; archive files already written stay on disk as ordinary files.

## Open Questions

None.
