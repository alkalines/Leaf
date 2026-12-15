# Proposal

## Why

Leaf covers accounts, sessions, servers, nodes, provisioning, console, and the HTTP API, while Pelican Panel offers the operational surface a hosting panel needs to run game servers day to day: eggs, files, backups, schedules, subusers, roles, a programmable API, activity logs, webhooks, mounts, databases, transfers, node deployment, panel operations, localization, themes, and extensions. Closing that gap makes Leaf usable for the same audiences without leaving the panel for routine administration.

## What Changes

- **Access control:** a programmable API with account and application access tokens and scoped permissions; admin roles with per-resource permissions, Root Admin, and node-restricted roles; per-server subusers with granular permissions; an append-only activity and audit log; webhooks with global and server scopes; account security additions (passkeys, OIDC linking, SSH keys, recovery codes, email MFA, email verification, login captcha).
- **Server lifecycle and capacity:** extended server states for installing, reinstall failures, suspension, and backup restore; resource and feature limits (swap, IO, CPU percentage, CPU pinning, OOM killer, database/allocation/backup limits); settings, command, resources, and allocation endpoints; automatic node and allocation placement; single and batch node transfers.
- **Game server content:** eggs with startup commands, Docker images, install scripts, configuration files, features, and validated variables; per-server file management with signed uploads and downloads; backups with hosts, locking, restore, and retention rules; cron schedules with ordered tasks; volume mounts; server databases against admin-managed hosts.
- **Nodes and agents:** node connection, resource, and overallocation fields; tags, public, and maintenance flags; configuration documents and deployment credentials; diagnostics and system information; bulk allocation creation; agent protocol operations for files, backups, configuration updates, installs, reinstall, and transfers.
- **Panel operations:** runtime settings with environment locks and audit; health checks; log viewer and diagnostics upload; in-panel updater; web installer; notifications and per-server notification preferences; localization; themes and per-user customization; a sandboxed plugin system with a hub.
- **HTTP and UI:** access token bearer authentication, per-resource rate limits, signed URLs for file and backup transfers, and screens for every new capability.

## Capabilities

### New Capabilities
- `programmable-api`: account and application access tokens with scoped permissions, allowed IPs, expiry, and usage tracking.
- `roles`: admin roles, permission strings, Root Admin, and node-restricted roles.
- `subusers`: per-server subusers and granular server permissions.
- `activity-log`: append-only activity and audit records, feeds, daemon ingestion, privacy, and pruning.
- `webhooks`: global and server-scoped webhook configurations, event catalog, delivery log, retry, and test delivery.
- `files`: per-server file browsing, reading, writing, archiving, permissions, signed transfers, and remote pull.
- `backups`: backup hosts, creation, completion reporting, restore, download, lock, rename, deletion, limits, and throttles.
- `schedules`: per-server cron schedules and ordered tasks with offsets, online-only execution, and manual runs.
- `databases`: database hosts and server database provisioning, rotation, and deletion.
- `mounts`: volume mounts associated with eggs, nodes, and servers.
- `eggs`: game server templates, variables, validation, startup rendering, import/export, and egg changes.
- `transfers`: server transfers between nodes, single and batch, with cancellation and callback recovery.
- `deployment`: automatic node and allocation selection for server creation.
- `panel-settings`: runtime panel settings with environment locks, audit, and queue restart.
- `panel-health`: dependency and node version health checks exposed in the UI and endpoint.
- `panel-logs`: log file viewer, download, deletion, and diagnostics upload.
- `panel-updater`: in-panel update flow with preflight, maintenance, backup, and rollback status.
- `panel-installer`: first-run web installer for requirements, configuration, migrations, and root admin.
- `localization`: language catalogs, per-user language selection, and plugin language packs.
- `themes`: theme selection and per-user interface customization.
- `plugins`: sandboxed extensions, lifecycle, hub, and extension points.
- `notifications`: account, server, backup, and subuser notifications with per-server preferences.
- `account-security`: passkeys, OIDC linking, SSH keys, TOTP recovery codes, email MFA, and email verification.

### Modified Capabilities
- `users`: username, profile preferences, email change throttling, password reset, and admin user protections.
- `sessions`: device and session management with revocation and configurable expiry.
- `servers`: extended state machine, resource and feature limits, settings, command and resource endpoints, client allocations, delete variants, and suspension/reinstall behavior.
- `nodes`: node connection and capacity fields, configuration and deployment, diagnostics, version reporting, bulk allocations, and deletion guards.
- `console`: console command submission and command history.
- `provisioning`: reinstall and suspension paths through the node provider.
- `agent-protocol`: file, backup, configuration, install, and transfer operations between panel and agent.
- `http-api`: access token bearer authentication and per-resource rate limits.

## Impact

`backend/crates/domain/*`, `app/*`, `infra/*`, `http/*`, `node/*`, `bins/api`, `bins/worker`, `bins/agent`, the gRPC proto, database migrations, OpenAPI, and the frontend routes, features, generated client, and tests. The Wings shim gains the remote endpoints Wings expects for activity, SFTP authentication, backups, and server lifecycle reports. `docs/agents/base.md` and the capability map are updated when the change is archived.
