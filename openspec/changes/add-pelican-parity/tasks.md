# Tasks

## 1. Foundation: subusers and permissions

Roles, Root Admin, the permission vocabulary, account security, and personal and organization API keys were delivered by the archived `overhaul-web-interface` change and live in the merged specs. This change builds subusers on that permission model.

- [ ] 1.4 Implement the `subusers` domain, repository, and service with the closed server permission set, actor clamping, self-edit refusal, owner exclusion, duplicate rejection, and SFTP revocation hook, and verify the contract tests and HTTP router tests
- [ ] 1.5 Add the server access helper that checks owner, admin, or subuser permission and use it in every server-scoped handler and WebSocket upgrade, and verify subuser allow and deny scenarios over HTTP
- [ ] 1.6 Add the server permission catalog endpoint and the client allocation and database feature flags, and verify the catalog and disabled-feature scenarios

## 2. Programmable API

Personal and organization API keys and bearer authentication were delivered by `overhaul-web-interface`. This section adds per-resource rate limits and signed URLs. Pelican application API keys are out of scope for this change and belong in a separate spec if wanted later.

- [ ] 2.4 Add per-resource rate limits and signed transfer URLs minted by the panel, and verify limit and signed-URL scenarios

## 3. Activity log and webhooks

- [ ] 3.1 Add the append-only `activity_logs` and subject tables, routed through the shared `domain-audit::AuditSink` facade and closed `AuditEvent` vocabulary; the service helper records event, actor, IP, properties, access token, and subjects, and verify tests reject updates and deletes and prune only old activity records without touching audit entries
- [ ] 3.2 Record activity from every mutating service path (servers, files, backups, schedules, subusers, databases, allocations, startup, settings, transfers, users, roles, tokens) through the shared sink and verify representative events are written with the expected actor and subjects
- [ ] 3.3 Add account and server activity feed endpoints with IP visibility and audit-record hiding, plus daemon activity ingestion that keeps only the reporting node's server events, defaults the IP, and keeps unparseable timestamps, and verify feed and ingestion scenarios
- [ ] 3.4 Keep administrative audit records in the immutable audit ledger through the shared sink with changed-fields-only and secret redaction, and verify changed-field, redacted-secret, and unchanged-save scenarios
- [ ] 3.5 Add webhook configuration and delivery tables, subscriptions validated against the shared closed `AuditEvent`/`EventScope` catalog, webhook type registration with payload templates, CRUD endpoints, validation, test delivery, HMAC signing, timeout and retry with delivery log, pruning, and soft-delete history, and verify delivery, retry, validation, and redaction scenarios

## 4. Server lifecycle, limits, and settings

- [ ] 4.1 Extend the server entity and state machine with `installing`, `install_failed`, and `reinstall_failed` on top of the existing lifecycle and suspension states and the derived conflict state, and verify exhaustive transition tests including reinstall preserving suspension
- [ ] 4.2 Add resource limits (swap, IO, CPU percentage, threads, OOM killer) and feature limits (databases, allocations, backups) with zero defaults to the server record, migration, DTOs, and admin build update, and verify range validation and defaults
- [ ] 4.3 Implement server settings endpoints (rename, description with the editable flag, Docker image within the egg, current resource utilization) with activity events, and verify each endpoint and its refusal cases
- [ ] 4.4 Implement suspension and unsuspension through the provider and agent configuration update, including node push, no-op, transfer-conflict refusal, and owner unsuspend, and verify suspend, unsuspend, no-op, and transfer-conflict scenarios
- [ ] 4.5 Implement reinstall and install completion through the agent, including node-restart recovery of interrupted installs, and verify success, failure, and reset scenarios
- [ ] 4.6 Implement server deletion variants (normal, force, keep backups) with allocation release, database removal, and unknown-instance handling, and verify node-unreachable, forced, and keep-backups scenarios
- [ ] 4.7 Implement owner allocation management (list, add within limit, notes, primary, release with keep-one and attribute reset) and verify the allocation scenarios over HTTP
- [ ] 4.8 Implement toggle install state, install logs, server icon upload and removal, skip-install-scripts, docker labels, and short server identifier, and verify the toggle, install-log, icon, skip-script, and short-id scenarios
- [ ] 4.9 Implement console command submission through the server command endpoint and console history and sizing, and verify the command, offline, history, and failure scenarios

## 5. Deployment, transfers, and allocations

- [ ] 5.1 Add node capacity and overallocation fields, the allocated-resource calculation, and the viable-node query, and verify capacity, unlimited overallocation, tag filter, and maintenance exclusion
- [ ] 5.2 Implement automatic node and allocation placement in server creation with transactional locking against concurrent oversubscription, and verify auto-node, auto-allocation, no-capacity, and concurrent-create scenarios
- [ ] 5.3 Add bulk allocation creation (port ranges, CIDR blocks, bounds, duplicates skipped) and allocation alias, notes, lock, and show-port fields, and verify range, out-of-range, too-large, duplicate, and bound-deletion scenarios
- [ ] 5.4 Implement single-server transfer (capacity check, allocation reservation with rollback, backup selection, old-node request, success and failure reports, cancellation, power blocking) and verify every transfer scenario
- [ ] 5.5 Implement batch transfer (node exclusivity, aggregate capacity, per-item statuses, stop and restart, backup selection, cancellation, timeout) and verify batch success, conflict, capacity, cancel, restart, and timeout scenarios
- [ ] 5.6 Implement node reachability and WebSocket connectivity probes, bulk power actions, and the node transfer-batch listing, and verify probe, bulk-action, and skip-ineligible scenarios
- [ ] 5.7 Add transfer cancellation to the agent protocol and verify the cancellation contract and node-side discard scenarios

## 6. Eggs, startup, mounts, and databases

- [ ] 6.1 Add the egg and egg variable entities, migration, admin CRUD, inheritance, deletion guards, and variable validation with reserved names, including force-outgoing-IP, privileged-script, config files, startup detection, stop command, log configuration, update URL, identifier, and icon, and verify CRUD, guard, and reserved-name scenarios
- [ ] 6.2 Implement egg import and export with document validation and reserved-name rewriting, and verify round-trip, rewrite, and malformed-document scenarios
- [ ] 6.2b Add egg catalog refresh, catalog and URL install, and egg feature rules (process limits, Steam disk space, Java version, Minecraft EULA, GSL token), and verify catalog, URL, feature, and unreachable scenarios
- [ ] 6.3 Implement server startup selection and variable editing with validation rules, user-viewable and user-editable enforcement, image restriction, and resolved-command substitution with hidden values, and verify each startup scenario
- [ ] 6.4 Implement egg change with default reset and optional variable preservation, and verify reset and preserve scenarios
- [ ] 6.5 Add mounts with CRUD, path validation, egg/node/server associations, node-restricted scoping, user-mountable attach/detach, and inclusion in server configuration, and verify mount scenarios
- [ ] 6.6 Add database hosts with encrypted credentials, limits, and node associations, and server database provisioning, listing with password visibility, rotation, and deletion through a `DatabaseHost` port with strict name validation and quoting, and verify host and database scenarios
- [ ] 6.7 Add database feature enablement, random host and name selection, and client database flag behavior, and verify random-host and disabled-feature scenarios
- [ ] 6.8 Add database maximum connection count and global-host/random-host rule, and verify connection-limit and global-host scenarios
- [ ] 6.9 Add egg configuration file and process configuration resolution (find keys, conditional replacement, malformed-entry skip, stop signal, startup detection, log configuration) and verify each scenario

## 7. Files and backups through the agent

- [ ] 7.1 Extend the agent protocol with file operations (list, search, read, write, create directory, rename, copy, delete, chmod, compress, decompress, pull) with root-confined paths and distinct error kinds, and verify protocol contract tests against the mock provider
- [ ] 7.2 Implement file operations in `provider-incus` and `provider-wings` and update `wings-shim` where Wings calls the panel, and verify each provider against its adapter tests
- [ ] 7.3 Add signed file download and upload tokens minted by the panel and verified by the agent with instance, path, action, and configured expiry, and verify download, expiry, wrong-action, and oversized-upload scenarios
- [ ] 7.4 Add the file HTTP endpoints with subuser permissions, activity events, and the per-server pull rate limit, and verify permission, listing, read/write, traversal, archive, chmod, and rate-limit scenarios
- [ ] 7.5 Extend the agent protocol with backup create, delete, and restore and the node-local and S3 `BackupStore` adapters, and verify protocol and adapter contract tests
- [ ] 7.6 Add backup hosts (encrypted configuration, schema selection, node associations, global fallback) and the backup service with limits, throttles, serialization, completion reporting, locking, rename, download, deletion, restore, and keep-backups, and verify every backup scenario
- [ ] 7.7 Add the Wings shim remote backup endpoints (presigned upload parts, completion report, restore report) that Wings calls and forward them to the agent and panel services, and verify the shim contract tests
- [ ] 7.8 Add server configuration export and import, create-from-backup/configuration, the restore lifecycle record with pending/running/completed/failed status and node-restart recovery, and the scheduled backup marker, and verify the config, create, restore-status, and scheduled-marker scenarios
- [ ] 7.9 Add stale in-progress backup pruning, restore from S3 key and public URL with private-address rejection, backup-host node restriction and configuration visibility, and restore completion and failure notifications, and verify each scenario
- [ ] 7.10 Add the Wings shim daemon endpoints (SFTP authentication, server listing and state reset, server details, install script and completion report, transfer callbacks, container status) and verify each shim scenario

## 8. Schedules

- [ ] 8.1 Add schedule and task entities, migration, cron validation, next-run computation in the schedule timezone, and schedule CRUD with activity events, and verify valid, invalid, update, timezone, and delete-cascade scenarios
- [ ] 8.2 Implement task CRUD with action-specific permissions, registered task types, sequence rebalancing, offset bounds, task limit, and backup-at-zero-limit refusal, and verify each task scenario
- [ ] 8.3 Implement schedule execution in the worker with ordered tasks, offsets, queue flag, online-only skip, manual run, processing guard, conflict-state skip, and failure semantics with continue-on-failure, and verify execution, skip, manual-run, disabled, failure, and conflict scenarios
- [ ] 8.4 Add schedule import and export, and verify the round-trip and invalid-document scenarios
- [ ] 8.5 Add egg update checking against the update URL and YAML export format, and verify update-available and YAML round-trip scenarios

## 9. Nodes, agents, and panel operations

- [ ] 9.1 Add node connection and service fields (address, scheme, behind-proxy, ports, SFTP alias, base directory, upload size, public, description, tags) with validation, and verify field, loopback, behind-proxy, and tag scenarios
- [ ] 9.2 Implement the node configuration document with credential redaction, deployment command and one-time enrollment token with CSR signing, and credential rotation, and verify configuration, redaction, deployment, rotation, and push-failure scenarios
- [ ] 9.3 Add node system information, utilization, IP addresses, and redacted diagnostics through the agent, and verify reachable and unreachable scenarios
- [ ] 9.4 Extend node deletion guards to running transfer batches, and verify the batch guard scenario
- [ ] 9.5 Add panel settings with environment and read-only locks, demo-mode refusal, audit redaction, operational settings, operations settings, mail test, and mail toggles, and verify each settings scenario
- [ ] 9.6 Add health checks (debug, environment, cache, database, database driver extension, runtime version and extensions, queue, scheduler, disk, writable paths, migrations, installation marker, Root Admin, encryption key, version, node versions) with page, endpoint, secret protection, and refresh, and verify check, incompatible-node, no-node, and protected-endpoint scenarios
- [ ] 9.7 Add the log viewer (list, tail, download, delete), panel log upload, and node diagnostics with redaction, and verify listing, deletion-permission, download, upload, collect, and unreachable scenarios
- [ ] 9.8 Implement the panel updater flow (Root Admin only, preflight for extension compatibility, backup confirmation, archive checksum and path validation, steps, maintenance with bypass, rollback-failed status, status endpoint and dashboard progress) as an external handoff, and verify refusal, flow, failure, bypass, rollback, and status-visibility scenarios
- [ ] 9.9 Implement the first-run web installer (availability, steps, validation, completion, failure recovery, egg selection), and verify availability, missing-requirement, database-step, completion, and failure scenarios

## 10. Account security, sessions, and notifications

Account security, username, sessions, password reset, and personal and organization API keys were delivered by `overhaul-web-interface`. This section keeps notifications and demo read-only behavior.

- [ ] 10.5 Add notifications (account created, password changed, added to and removed from server, install and reinstall completion, manual and scheduled backup completion, restore completion and failure) with per-server notification preferences, mail configuration respect, and failure isolation, and verify each notification scenario
- [ ] 10.7 Add backup restore notifications and demo read-only permission behavior, and verify both scenarios

## 11. Localization and extensions

Themes and per-user appearance were delivered by `overhaul-web-interface` and are out of scope for this change. This section keeps localization, render hooks, and extensions.

- [ ] 11.1 Add language catalogs with compile-time key checking, per-user language resolution, fallback to English, and plugin language pack merging, and verify known, unknown, fallback, user-language, and plugin-language scenarios
- [ ] 11.3 Add named render hook positions in the layout and server screens (footer start and end, server tabs, header actions, header widgets, page components, console widgets, form steps), and verify an extension contributes content to each hook kind
- [ ] 11.4 Add the extension host crate with manifest discovery, categories, sandboxed WASI execution, capability declaration, crash containment, and lifecycle (import, install, enable, disable, update, uninstall, load order, compatibility, settings, safe mode, development mode), and verify discovery, crash, capability, import, traversal, compatibility, settings, safe-mode, and uninstall scenarios
- [ ] 11.5 Add extension points (admin screens, role and subuser permissions, webhook types, task types, language packs, render-hook content, background tasks) and the extension hub (browse, search, install and update with checksum and credentials), and verify extension-point and hub scenarios
- [ ] 11.6 Add extension status model, extension settings form, safe and development modes, and extension points for captcha, OAuth, avatar, backup adapters, and egg features, and verify each scenario
- [ ] 11.7 Add webhook replicate action and type-specific payload templates, and verify replicate and template scenarios

## 12. Frontend and verification

- [ ] 12.1 Regenerate the API client and add screens for subusers, activity, webhooks, files, backups, schedules, databases, mounts, eggs, startup, transfers, settings, health, logs, installer, extensions, and notifications, and verify each screen against the API
- [ ] 12.2 Extend the server detail and node detail screens with the new tabs and operations and hide controls the caller lacks permission for, and verify owner, subuser, and admin views
- [ ] 12.3 Run `just verify` and verify the full pipeline is green
