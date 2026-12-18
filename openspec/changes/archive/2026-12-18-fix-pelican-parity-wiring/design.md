# Design

## Approach

Fix each gap at the layer where the wiring is missing, without changing the already-merged specs.

- **Plugins:** the API composition root builds the extension host from the configured data directory and registers its contributions in the shared extension point registry before building the HTTP routers. Extension management and hub endpoints live in `http-operations` (or a new `http-extensions` crate if the router grows past the crate limit), and the generated client feeds a new admin screen.
- **Transfers:** batches move from an in-memory list to a `transfer_batches`/`transfer_batch_items` persistence pair (domain port + Postgres adapter), driven by a worker loop that starts queued items, advances finished items, stops and restarts running servers, and expires stale items. Cancellation calls the agent's cancel RPC for the active item. The agent protocol gains export/import RPCs carrying a scoped, expiring credential; the success report moves selected backups and deletes the rest.
- **Webhooks:** panel services call the webhook dispatcher through a shared activity sink hook; daemon ingestion accepts a node credential; a worker task prunes deliveries and activity using the settings; the dispatcher builds its HTTP client with the configured timeout; test delivery is queued instead of inline.
- **Agent and servers:** extend `agent.proto` with configuration update, install script, install outcome, download backup, and install logs RPCs; adapt `agent-grpc`, `agent-client`, providers, and the mock. Provisioning waits for the install outcome instead of marking running after create. Suspension persists the desired state before contacting the node and reports the failure.
- **Wings shim:** the panel exposes the `/api/remote/*` routes backed by panel repositories and node credentials, forwarding to the agent where needed and applying the panel-side effects specified.
- **Console UI:** add the command input, history, row/font preference wiring, and the socket failure banner in `frontend/src/features/servers/console.tsx`.
- **Remaining wiring:** small targeted fixes in the owning service, each with a test that fails first.

## Risks

- Shared files (`bins/api/src/main.rs`, `bins/worker/src/main.rs`, `agent.proto`, routers, `Cargo.toml`, `tasks.md`) collide between parallel worktrees; the parent integrates patches one at a time and resolves conflicts.
- New migrations must be applied in order and tested against the dev Postgres.
- The Wings shim panel routes duplicate behavior currently in the in-agent shim; keep the agent shim for the agent process and add the panel routes without breaking existing shim tests.
