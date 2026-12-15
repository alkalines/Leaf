# Tasks

## 1. Foundation: permissions, roles, and access

- [ ] 1.1 Add the admin permission vocabulary (`<action> <resource>` plus special permissions) and the Root Admin seed to `domain-users` and the panel migration, and verify unit tests cover every permission string and Root Admin bypass
- [ ] 1.2 Implement the `roles` service and repository (create, list, view, update, delete, assign, remove, node restriction), and verify tests cover Root Admin protection, assigned-role deletion conflict, and node-restricted visibility
- [ ] 1.3 Wire permission checks into the `Actor` used by every service and admin HTTP extractor, replacing the `is_admin` boolean check where a role permission exists, and verify a non-admin with a role permission passes while a non-admin without it gets 403
- [ ] 1.4 Implement the `subusers` domain, repository, and service with the closed server permission set, actor clamping, self-edit refusal, owner exclusion, duplicate rejection, and SFTP revocation hook, and verify the contract tests and HTTP router tests
- [ ] 1.5 Add the server access helper that checks owner, admin, or subuser permission and use it in every server-scoped handler and WebSocket upgrade, and verify subuser allow and deny scenarios over HTTP
- [ ] 1.6 Add the server permission catalog endpoint and the client allocation and database feature flags, and verify the catalog and disabled-feature scenarios

## 2. Programmable API and authentication

- [ ] 2.1 Add the `access_tokens` table, domain entity, repository, and token creation/verification service (identifier plus encrypted secret, owner, permission subset, allowed CIDRs, expiry, memo, last-used), and verify tests cover creation, lookup, expiry, IP restriction, and permission clamping
- [ ] 2.2 Add bearer token authentication to `http-core` alongside session cookies, intersecting the token scope with the owner's current permissions and mapping missing, unknown, expired, or revoked tokens to 401 and missing permission to 403, and verify router tests for each case
- [ ] 2.3 Add the account and application access token endpoints and screens with OpenAPI annotations, and verify the list/create/revoke flow hides the secret after creation and that application tokens respect their permission map

## 3. Activity log and webhooks

- [ ] 3.1 Add the append-only `activity_logs` and subject tables, the `ActivitySink` port, and the service helper that records event, actor, IP, properties, access token, and subjects, and verify tests reject updates and deletes and prune only old records
- [ ] 3.2 Record activity from every mutating service path (servers, files, backups, schedules, subusers, databases, allocations, startup, settings, transfers, users, roles, tokens) and verify representative events are written with the expected actor and subjects
- [ ] 3.3 Add account and server activity feed endpoints with IP visibility and audit-record hiding, plus daemon activity ingestion that keeps only the reporting node's server events, and verify feed and ingestion scenarios
- [ ] 3.4 Add administrative audit records on managed-record changes with changed-fields-only and secret redaction, and verify changed-field, redacted-secret, and unchanged-save scenarios
- [ ] 3.5 Add webhook configuration and delivery tables, the closed event enum shared with activity events, CRUD endpoints, validation, test delivery, HMAC signing, retry with delivery log, pruning, and soft-delete history, and verify delivery, retry, validation, and redaction scenarios

## 4. Server lifecycle, limits, and settings

- [ ] 4.1 Extend the server entity and state machine with `installing`, `install_failed`, `reinstall_failed`, `suspended`, and `restoring_backup` and the derived conflict state, and verify exhaustive transition tests including reinstall preserving suspension
- [ ] 4.2 Add resource limits (swap, IO, CPU percentage, threads, OOM killer) and feature limits (databases, allocations, backups) with zero defaults to the server record, migration, DTOs, and admin build update, and verify range validation and defaults
- [ ] 4.3 Implement server settings endpoints (rename, description with the editable flag, Docker image within the egg, command submission, current resource utilization) with activity events, and verify each endpoint and its refusal cases
- [ ] 4.4 Implement suspension and unsuspension through the provider and agent configuration update, and verify suspend, unsuspend, no-op, and transfer-conflict scenarios
- [ ] 4.5 Implement reinstall and install completion through the agent, including node-restart recovery of interrupted installs, and verify success, failure, and reset scenarios
- [ ] 4.6 Implement server deletion variants (normal, force, keep backups) with allocation release and unknown-instance handling, and verify node-unreachable, forced, and keep-backups scenarios
- [ ] 4.7 Implement owner allocation management (list, add within limit, notes, primary, release with keep-one and attribute reset) and verify the allocation scenarios over HTTP
- [ ] 4.8 Implement toggle install state, install logs, server icon upload and removal, skip-install-scripts, docker labels, and short server identifier, and verify the toggle, install-log, icon, skip-script, and short-id scenarios

## 5. Deployment, transfers, and allocations

- [ ] 5.1 Add node capacity and overallocation fields, the allocated-resource calculation, and the viable-node query, and verify capacity, unlimited overallocation, tag filter, and maintenance exclusion
- [ ] 5.2 Implement automatic node and allocation placement in server creation with transactional locking against concurrent oversubscription, and verify auto-node, auto-allocation, no-capacity, and concurrent-create scenarios
- [ ] 5.3 Add bulk allocation creation (port ranges, CIDR blocks, bounds, duplicates skipped) and allocation alias, notes, lock, and show-port fields, and verify range, out-of-range, too-large, duplicate, and bound-deletion scenarios
- [ ] 5.4 Implement single-server transfer (capacity check, allocation reservation with rollback, old-node request, success and failure reports, cancellation, power blocking) and verify every transfer scenario
- [ ] 5.5 Implement batch transfer (node exclusivity, aggregate capacity, per-item statuses, stop and restart, cancellation) and verify batch success, conflict, capacity, cancel, and restart scenarios
- [ ] 5.6 Implement node reachability and WebSocket connectivity probes, bulk power actions, and the node transfer-batch listing, and verify probe, bulk-action, and skip-ineligible scenarios

## 6. Eggs, startup, mounts, and databases

- [ ] 6.1 Add the egg and egg variable entities, migration, admin CRUD, inheritance, deletion guards, and variable validation with reserved names, including force-outgoing-IP, privileged-script, log configuration, update URL, identifier, and icon, and verify CRUD, guard, and reserved-name scenarios
- [ ] 6.2 Implement egg import and export with document validation and reserved-name rewriting, and verify round-trip, rewrite, and malformed-document scenarios
- [ ] 6.2b Add egg catalog refresh, catalog and URL install, and egg feature rules (process limits, Steam disk space, Java version, Minecraft EULA, GSL token), and verify catalog, URL, feature, and unreachable scenarios
- [ ] 6.3 Implement server startup selection and variable editing with validation rules, user-viewable and user-editable enforcement, image restriction, and resolved-command substitution with hidden values, and verify each startup scenario
- [ ] 6.4 Implement egg change with default reset and optional variable preservation, and verify reset and preserve scenarios
- [ ] 6.5 Add mounts with CRUD, path validation, egg/node/server associations, node-restricted scoping, user-mountable attach/detach, and inclusion in server configuration, and verify mount scenarios
- [ ] 6.6 Add database hosts with encrypted credentials and limits, and server database provisioning, listing with password visibility, rotation, and deletion through a `DatabaseHost` port with strict name validation and quoting, and verify host and database scenarios
- [ ] 6.7 Add database feature enablement, random host and name selection, and client database flag behavior, and verify random-host and disabled-feature scenarios
- [ ] 6.8 Add database maximum connection count and global-host/random-host rule, and verify connection-limit and global-host scenarios

## 7. Files and backups through the agent

- [ ] 7.1 Extend the agent protocol with file operations (list, search, read, write, create directory, rename, copy, delete, chmod, compress, decompress, pull) with root-confined paths and distinct error kinds, and verify protocol contract tests against the mock provider
- [ ] 7.2 Implement file operations in `provider-incus` and `provider-wings` and update `wings-shim` where Wings calls the panel, and verify each provider against its adapter tests
- [ ] 7.3 Add signed file download and upload tokens minted by the panel and verified by the agent with instance, path, action, and configured expiry, and verify download, expiry, wrong-action, and oversized-upload scenarios
- [ ] 7.4 Add the file HTTP endpoints with subuser permissions, activity events, and the per-server pull rate limit, and verify permission, listing, read/write, traversal, archive, chmod, and rate-limit scenarios
- [ ] 7.5 Extend the agent protocol with backup create, delete, and restore and the node-local and S3 `BackupStore` adapters, and verify protocol and adapter contract tests
- [ ] 7.6 Add backup hosts (encrypted configuration, node associations, global fallback) and the backup service with limits, throttles, serialization, completion reporting, locking, rename, download, deletion, restore, and keep-backups, and verify every backup scenario
- [ ] 7.7 Add the Wings shim remote backup endpoints (upload parts, completion report, restore report) that Wings calls and forward them to the agent, and verify the shim contract tests
- [ ] 7.8 Add server configuration export and import, create-from-backup/configuration, the restore lifecycle record with pending/running/completed/failed status and node-restart recovery, and the scheduled backup marker, and verify the config, create, restore-status, and scheduled-marker scenarios
- [ ] 7.9 Add stale in-progress backup pruning, restore from S3 key and public URL with private-address rejection, backup-host node restriction and configuration visibility, and restore completion and failure notifications, and verify each scenario

## 8. Schedules

- [ ] 8.1 Add schedule and task entities, migration, cron validation, next-run computation in the schedule timezone, and schedule CRUD with activity events, and verify valid, invalid, update, and delete-cascade scenarios
- [ ] 8.2 Implement task CRUD with action-specific permissions, sequence rebalancing, offset bounds, task limit, and backup-at-zero-limit refusal, and verify each task scenario
- [ ] 8.3 Implement schedule execution in the worker with ordered tasks, offsets, online-only skip, manual run, and processing guard, and verify execution, skip, manual-run, and disabled scenarios
- [ ] 8.4 Add schedule import and export, and verify the round-trip and invalid-document scenarios
- [ ] 8.5 Add egg update checking against the update URL and YAML export format, and verify update-available and YAML round-trip scenarios

## 9. Nodes, agents, and panel operations

- [ ] 9.1 Add node connection and service fields (address, scheme, behind-proxy, ports, SFTP alias, base directory, upload size, public, description, tags) with validation, and verify field, loopback, and behind-proxy scenarios
- [ ] 9.2 Implement the node configuration document with credential redaction, deployment command and one-time enrollment token with CSR signing, and credential rotation, and verify configuration, redaction, deployment, rotation, and push-failure scenarios
- [ ] 9.3 Add node system information, utilization, IP addresses, and redacted diagnostics through the agent, and verify reachable and unreachable scenarios
- [ ] 9.4 Extend node deletion guards to running transfer batches, and verify the batch guard scenario
- [ ] 9.5 Add panel settings with environment and read-only locks, demo-mode refusal, audit redaction, operational settings, operations settings, branding, and mail test, and verify each settings scenario
- [ ] 9.6 Add health checks (debug, environment, cache, database, queue, scheduler, disk, writable paths, migrations, installation marker, Root Admin, encryption key, version, node versions) with page, endpoint, secret protection, and refresh, and verify check, incompatible-node, no-node, and protected-endpoint scenarios
- [ ] 9.7 Add the log viewer (list, tail, download, delete), panel log upload, and node diagnostics with redaction, and verify listing, deletion-permission, upload, collect, and unreachable scenarios
- [ ] 9.8 Implement the panel updater flow (Root Admin only, preflight for extension compatibility, backup confirmation, archive checksum and path validation, steps, maintenance with bypass, rollback-failed status, status endpoint and dashboard progress) as an external handoff, and verify refusal, flow, failure, bypass, rollback, and status-visibility scenarios
- [ ] 9.9 Implement the first-run web installer (availability, steps, validation, completion, failure recovery), and verify availability, missing-requirement, database-step, completion, and failure scenarios

## 10. Account security, sessions, and notifications

- [ ] 10.1 Add username, profile preferences (language, timezone, avatar, customization), external identity and managed flag, email change throttle, and password reset to users, and verify each scenario
- [ ] 10.2 Implement device session tracking (list, rename, revoke one, revoke others, inactivity and remember expiry) and revoke other sessions on password change or reset, and verify every session scenario
- [ ] 10.3 Implement recovery codes on 2FA activation, recovery-code login, and regeneration, and verify login, reuse refusal, and regeneration scenarios
- [ ] 10.4 Implement passkeys, generic OIDC identity linking and unlinking, SSH keys with validation and SFTP authentication, and email verification, and verify each account-security scenario
- [ ] 10.5 Add notifications (account created, password changed, added to and removed from server, install complete, manual and scheduled backup completion) with per-server notification preferences, mail configuration respect, and failure isolation, and verify each notification scenario
- [ ] 10.6 Implement email MFA, the all-users required-2FA level, and login captcha with a pluggable captcha provider, and verify each scenario
- [ ] 10.7 Add backup restore notifications and demo read-only permission behavior, and verify both scenarios

## 11. Localization, themes, and extensions

- [ ] 11.1 Add language catalogs with compile-time key checking, per-user language resolution, fallback to English, and plugin language pack merging, and verify known, unknown, fallback, user-language, and plugin-language scenarios
- [ ] 11.2 Add theme selection (default, plugin themes, forced theme, fallback) and per-user customization preferences with validation, and verify theme and preference scenarios
- [ ] 11.3 Add named render hook positions in the layout, and verify an extension contributes content to a hook
- [ ] 11.4 Add the extension host crate with manifest discovery, sandboxed WASI execution, capability declaration, crash containment, and lifecycle (import, install, enable, disable, update, uninstall, load order, compatibility), and verify discovery, crash, capability, import, traversal, compatibility, and uninstall scenarios
- [ ] 11.5 Add extension points (admin screens, role and subuser permissions, access token resource names, webhook types, language packs, themes, render-hook content, background tasks) and the extension hub (browse, search, install and update with checksum and credentials), and verify extension-point and hub scenarios
- [ ] 11.6 Add extension status model, extension settings form, safe and development modes, and extension points for captcha, OAuth, avatar, backup adapters, and egg features, and verify each scenario
- [ ] 11.7 Add webhook replicate action and type-specific payload templates, and verify replicate and template scenarios

## 12. Frontend and verification

- [ ] 12.1 Regenerate the API client and add screens for roles, access tokens (account and application), subusers, activity, webhooks, files, backups, schedules, databases, mounts, eggs, startup, transfers, settings, health, logs, installer, extensions, account security, and sessions, and verify each screen against the API
- [ ] 12.2 Extend the server detail and node detail screens with the new tabs and operations and hide controls the caller lacks permission for, and verify owner, subuser, and admin views
- [ ] 12.3 Run `just verify` and verify the full pipeline is green
