# Proposal

## Why

The archived `add-pelican-parity` change shipped with green unit tests, but an audit against its specs found cross-process wiring missing: extension management never reaches the API, batch transfers never execute, transfer starts never reach a node, backup downloads and install logs return empty defaults, suspension and skip-install flags are ignored, panel-originated events never trigger webhooks, and the Wings shim runs only inside the agent with no panel-side effects. The behavior is already specified in `openspec/specs/`; this change wires the implementation to the existing specs.

## What Changes

- **Plugins:** instantiate the extension host and extension point registry in the API binary; expose extension management and hub routes with OpenAPI and generated client; add extension list, import, enable, disable, reorder, and hub screens; feed extension contributions into permissions, webhook types, task types, providers, egg features, language packs, and render hooks.
- **Transfers:** persist batch transfers, start and advance items through the worker, abort the active item on cancel, expire timed-out items, stop and restart running servers, send the transfer to the node through the agent protocol with a scoped expiring credential, and move or delete backups according to the selection on success.
- **Webhooks:** dispatch panel-originated activity events, authenticate daemon ingestion with a node credential, prune delivery records and activity on a worker schedule, apply the configured timeout to the HTTP client, and deliver test webhooks asynchronously.
- **Agent and servers:** add configuration update, install script, install outcome, download backup, and install logs operations to the agent protocol and adapters; honor skip-install-scripts; propagate suspension and persist it even when the node is unreachable; mark servers running only from install outcomes.
- **Wings shim:** serve the daemon-facing remote endpoints from the panel, authenticate with node credentials, and apply panel-side effects (transient state reset, restore failure recovery, transfer callbacks, backup moves, notifications, SFTP denial activity).
- **Console UI:** command input, history recall, row and font preferences, and WebSocket failure banner.
- **Remaining wiring:** record the API key used by a request in activity, run retention on a worker schedule, validate installer steps, record changed fields in admin audits, default the installation language, enforce the node upload limit on regular uploads, complete allocation admin fields, serialize deployment placement in the database, and allow daemon credentials on backup completion endpoints.

## Capabilities

### Modified Capabilities

- `plugins`: extension management routes, host wiring, and UI.
- `transfers`: batch execution, persistence, cancellation, timeout, and node transfer protocol.
- `webhooks`: panel event dispatch, daemon authentication, retention, and delivery configuration.
- `agent-protocol`: configuration update, install script, install outcome, download backup, and install logs.
- `servers`, `provisioning`: suspension propagation, skip-install-scripts, install outcomes, and async job execution.
- `wings-shim`: panel-hosted remote endpoints and panel-side effects.
- `console`: command UI, history, preferences, and failure banner.
- `activity-log`, `panel-settings`: access token recording and scheduled pruning.
- `backups`: signed download through the agent and daemon completion credentials.
- `panel-installer`, `localization`, `deployment`, `nodes`: validation, default language, placement locking, and allocation admin fields.

The specs already state the required behavior; no new requirement text is needed, except the agent protocol backup requirement, narrowed so the agent supports node-local and S3 stores without an extension backup adapter.
