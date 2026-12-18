# Proposal

## Why

Leaf covers accounts, sessions, servers, nodes, provisioning, console, and the HTTP API, while Pelican Panel offers the operational surface a hosting panel needs to run game servers day to day: eggs, files, backups, schedules, subusers, activity logs, webhooks, mounts, databases, transfers, node deployment, panel operations, localization, and plugins. Closing that gap makes Leaf usable for the same audiences without leaving the panel for routine administration.

## What Changes

- **Access control:** per-server subusers with granular permissions; an append-only activity and audit log with account, server, and administrative feeds; webhooks with global and server scopes and registered types. Account security, roles, Root Admin, and personal and organization API keys are already delivered by the archived `overhaul-web-interface` change and live in the merged specs.
- **Programmable API:** per-resource rate limits and signed URLs for file and backup transfers.
- **Server lifecycle and capacity:** extended server states for installing, install failures, and reinstall failures on top of the existing lifecycle and suspension states; resource and feature limits (swap, IO, CPU percentage, CPU pinning, OOM killer, database/allocation/backup limits); settings, resources, and allocation endpoints; automatic node and allocation placement; single and batch node transfers with backup selection, cancellation, and timeouts.
- **Game server content:** eggs with startup commands, Docker images, install scripts, configuration files and process configuration, features, and validated variables; per-server file management with signed uploads and downloads; backups with hosts, locking, restore, and retention rules; cron schedules with ordered tasks and failure semantics; volume mounts; server databases against admin-managed hosts.
- **Nodes and agents:** node connection, resource, and overallocation fields; tags, public, and maintenance flags; configuration documents and deployment credentials; diagnostics and system information; bulk allocation creation; agent protocol operations for files, backups, configuration updates, installs, reinstall, transfers, and transfer cancellation; the Wings shim remote endpoints for SFTP authentication, server listing and reset, server details, install reporting, transfer callbacks, container status, and backup upload and status reports.
- **Panel operations:** runtime settings with environment locks and audit; health checks; log viewer and diagnostics; in-panel updater; web installer; notifications and per-server notification preferences; localization; a sandboxed plugin system with a hub, render hooks, and provider adapters.
- **HTTP and UI:** per-resource rate limits, signed URLs for file and backup transfers, and screens for every new capability.

- **Out of scope:** Pelican application API keys and themes are not part of this change; if wanted later, they belong in a separate change and spec.

## Capabilities

### New Capabilities
- `subusers`: per-server subusers and granular server permissions.
- `activity-log`: append-only activity and audit records, feeds, daemon ingestion, privacy, and pruning.
- `webhooks`: global and server-scoped webhook configurations, event catalog, delivery log, retry, and test delivery.
- `files`: per-server file browsing, reading, writing, archiving, permissions, signed transfers, and remote pull.
- `backups`: backup hosts, creation, completion reporting, restore, download, lock, rename, deletion, limits, and throttles.
- `schedules`: per-server cron schedules and ordered tasks with offsets, online-only execution, failure semantics, and manual runs.
- `databases`: database hosts and server database provisioning, rotation, and deletion.
- `mounts`: volume mounts associated with eggs, nodes, and servers.
- `eggs`: game server templates, variables, validation, startup rendering, process configuration, import/export, and egg changes.
- `transfers`: server transfers between nodes, single and batch, with backup selection, cancellation, and callback recovery.
- `deployment`: automatic node and allocation selection for server creation.
- `wings-shim`: daemon-facing endpoints for SFTP authentication, server listing and reset, server details, install reporting, transfer callbacks, container status, and backup reports.
- `panel-settings`: runtime panel settings with environment locks, audit, and queue restart.
- `panel-health`: dependency and node version health checks exposed in the UI and endpoint.
- `panel-logs`: log file viewer, download, deletion, and diagnostics upload.
- `panel-updater`: in-panel update flow with preflight, maintenance, backup, and rollback status.
- `panel-installer`: first-run web installer for requirements, configuration, migrations, and root admin.
- `localization`: language catalogs, per-user language selection, and plugin language packs.
- `plugins`: sandboxed extensions, lifecycle, hub, and extension points.
- `notifications`: account, server, backup, and subuser notifications with per-server preferences.

### Modified Capabilities
- `servers`: extended state machine, resource and feature limits, settings, resource and allocation endpoints, client allocations, delete variants, and suspension/reinstall behavior.
- `nodes`: node connection and capacity fields, configuration and deployment, diagnostics, version reporting, bulk allocations, and deletion guards.
- `console`: console command submission, command history, and subuser console access.
- `provisioning`: reinstall and suspension paths through the node provider.
- `agent-protocol`: file, backup, configuration, install, transfer, and transfer-cancel operations between panel and agent.
- `http-api`: per-resource rate limits and signed URLs.

## Impact

`backend/crates/domain/*`, `app/*`, `infra/*`, `http/*`, `node/*`, `bins/api`, `bins/worker`, `bins/agent`, the gRPC proto, database migrations, OpenAPI, and the frontend routes, features, generated client, and tests. The Wings shim gains the remote endpoints Wings expects for activity, SFTP authentication, backups, installs, transfers, container status, and server lifecycle reports. `docs/agents/base.md` and the capability map are updated when the change is archived.
