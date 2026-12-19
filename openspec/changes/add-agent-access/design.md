# Design

## Context

Leaf exposes panel operations through the HTTP API under `/api/v1`, and every administrative action is authorized by the shared role permission vocabulary (`domain_access::Permission`) through the `Actor` extractor. Bearer authentication in `http-core` resolves session cookies and API keys through `ApiKeyService`, intersecting a key's scope with its owner's current permissions; administrator API credentials exist in `domain-platform`/`app-platform` with their own authentication helper but are not yet a bearer path for HTTP routes. The `leaf-api` binary in `backend/bins/api/src/main.rs` currently has `openapi`, `pki`, and `user` subcommands and is the natural home for operator tooling.

The Virtualizor-parity history at commit `2bf1ee3` contained a prototype: `domain-platform/src/mcp.rs` defined `McpSettings` and `McpKey` with a global switch and per-key tool allowlist; `PanelService` stored the whole document under the `mcp.settings` panel setting and audited enable, create, rotate, and revoke; `http-platform/src/panel.rs` exposed `/api/v1/mcp/settings`, `/api/v1/mcp/keys`, `/api/v1/mcp/keys/{id}/rotate`, `/api/v1/mcp/keys/{id}`, `/api/v1/mcp/configuration`, and `/api/v1/mcp/call`. The prototype was removed in merge `4652a6c` when `overhaul-web-interface` replaced the ACL/`is_admin` model with `Permission`/`Actor` and API keys. Its `/mcp/call` route authenticated a browser session and trusted a `key_id` in the request body without verifying a secret, had no actual MCP protocol surface, and used the old `require_admin_for` check. This change keeps the useful domain rules and endpoint shape, rebuilds MCP on the current permission and credential architecture, and adds a CLI + skill surface for shell-capable agents.

## Goals / Non-Goals

**Goals:**

- Provide both MCP and a CLI + skill combo for agent access, with a shared initial operation catalog and permission mapping.
- Keep MCP as a thin, administrator-controlled adapter over existing application services with no duplicated business rules.
- Authenticate MCP calls with dedicated, hashed, revocable MCP keys whose allowlist and owner permissions are enforced on every call.
- Authenticate CLI calls with existing API keys over the panel HTTP API, emitting stable JSON and structured errors.
- Ship an agent skill that documents the CLI's command grammar, authentication, permission and refusal semantics, and safe workflow.
- Integrate both surfaces with the shared `Permission` vocabulary, `Actor` model, audit log, OpenAPI, and admin interface.
- Rebuild the removed admin Extensions screen over the existing extension API and integrate extension-contributed capabilities and extension management with MCP and CLI agent access through the shared catalog and permission model.

**Non-Goals:**

- Adding new server, node, provisioning, or agent-protocol behavior; both surfaces expose existing operations.
- Building a standalone MCP client, OAuth authorization server, or per-user OAuth consent flow.
- Supporting MCP over stdio in the first pass; Streamable HTTP is the server transport.
- Implementing an interactive TUI or duplicating panel business rules in the CLI or skill.
- Changing `node/wings/` or adding a second hypervisor adapter.
- Changing extension discovery, manifest format, sandboxed execution, archive validation, or persistence; the existing extension backend crates remain the source of truth and this change only rebuilds the administrative surface and agent integration.

## Decisions

### Two surfaces sharing one operation catalog

Implement both surfaces in this change. The CLI + skill combo is the primary interface for shell-capable agents; MCP is a thin adapter for clients that speak the protocol natively. Both expose the same initial operation set: server list/view/create/delete/power, node list/view, panel info, universal search, tasks list, and audit log list. Each operation declares its required `Permission` and is mapped to the same application service or HTTP endpoint, so authorization, validation, ownership, and long-running behavior cannot diverge. Destructive panel/database/import operations stay out of the first pass.

Alternatives considered: MCP only (native client compatibility but no shell-agent path); CLI + skill only (smallest surface but no MCP-native discovery). Implementing both with a shared catalog keeps the review cost bounded and lets either surface be extended without changing the backend permission model.

### CLI binary, configuration, and output

Add a `leaf` binary in a new `backend/bins/cli` package (`leaf-cli`). It calls the existing `/api/v1` HTTP API using `reqwest`, authenticates with an existing user or organization API key as `Authorization: Bearer <secret>`, and reads the panel URL and API key from `LEAF_API_URL` and `LEAF_API_KEY` (overridable with `--url` and `--api-key` flags). It does not use a browser session or add a new backend auth path. Commands default to stable JSON output so agents and scripts can parse results; errors are rendered from the panel's `problem+json` response and produce a non-zero exit code. Commands that delete or power off a server require an explicit `--yes` flag in non-interactive use. The CLI owns only argument parsing, HTTP calls, and output formatting; every rule remains in the backend.

### Agent skill

Ship `.agents/skills/leaf/SKILL.md` mirrored to `.claude/skills/leaf/SKILL.md`. The skill documents how to build or invoke the `leaf` binary, configure `LEAF_API_URL`/`LEAF_API_KEY`, discover commands, interpret JSON results and refusals, and follow a safe workflow (read before write, confirm destructive actions, never print secrets, respect permission errors). It references the shared operation catalog and points to the OpenAPI document as the source of truth; it contains no business rules or credentials. A documentation check verifies the two mirrors stay identical and that documented commands exist in the CLI catalog.

### Dedicated MCP crates instead of reviving the platform module

Create `domain-mcp`, `app-mcp`, and `http-mcp` following the existing ports-and-adapters layering: `domain-mcp` holds `McpKey`, `McpSettings`, and the `McpKeyRepository` port with fakes; `app-mcp` holds `McpService` for settings, key lifecycle, credential authentication, and audit; `http-mcp` holds the MCP protocol endpoint, tool catalog, and admin REST routes. `bins/api` wires the repository and service into `AppState` and merges the router and OpenAPI document. This keeps MCP protocol and credential concerns out of `domain-platform`/`app-platform`/`http-platform`, whose panel-operations service is already broad.

### Persistence: dedicated keys table and settings switch

Store the global switch as an `mcp.enabled` panel setting (default `false`, using the existing `PanelSettingsRepository`) and store keys in a new additive `mcp_keys` table through `McpKeyRepository` (`id`, public `key_id` unique, `secret_hash`, `owner_id`, tool allowlist, `revoked_at`, `created_at`). The parity prototype stored all keys in one JSON `mcp.settings` value; a dedicated table avoids read-modify-write races, supports lookup by key id, and gives each key a clear audit and lifecycle record. Keys keep the parity fields plus revocation timestamps; optional expiry or IP allowlist can be added later if MCP keys need the full API-key metadata set.

Secrets are generated as high-entropy random values, returned once on create or rotate, and stored hashed with the same approach as API keys/administrator API credentials. Reads never return the secret or hash. Rotating a key replaces the hash and invalidates the old secret immediately; revoking marks the key revoked and keeps it visible for audit.

### Permission vocabulary and authorization

Add `McpSettingsView`, `McpSettingsUpdate`, and `McpKeyList`, `McpKeyView`, `McpKeyCreate`, `McpKeyUpdate`, and `McpKeyDelete` to `domain_access::Permission`. Using dedicated permissions lets a role manage MCP keys without granting full settings or API-key administration; Root Admin bypasses them like every other permission. Management handlers use the existing `Actor` extractor and `require(...)` checks, returning `403` problem+json when absent. The global switch requires `McpSettingsUpdate`; key management requires the matching `McpKey*` permission; rotation uses `McpKeyUpdate`.

Alternative considered: reusing `SettingsView`/`SettingsUpdate` and `ApiKey*` permissions. Rejected because it conflates MCP credentials with general settings and API keys and makes delegation imprecise.

### MCP credential authentication

The MCP endpoint is `POST /api/v1/mcp` (Streamable HTTP JSON-RPC 2.0) and authenticates `Authorization: Bearer <key_id>:<secret>` as advertised by the client configuration endpoint, matching the parity configuration hint. Authentication looks up the key by public key id, verifies the hashed secret, rejects missing, malformed, unknown, or revoked keys with `401`, and refuses calls with `409` while the global switch is disabled. On success, the key resolves to its owner and loads the owner's current effective permissions from the access service on every call, so role changes take effect immediately.

MCP keys authenticate only the MCP endpoint and never panel REST routes; session cookies and panel API keys do not authenticate the MCP endpoint. This prevents an API key from bypassing the tool allowlist and prevents an MCP key from reaching administrative REST routes. The existing `resolve_actor` path stays unchanged for REST; `http-mcp` gets its own extractor/middleware for MCP credentials.

### Tool catalog and error mapping

`http-mcp` owns a static tool catalog that declares each tool's name, description, input schema, and required `Permission`, and dispatches calls to existing `AppState` services as the resolved owner. The initial catalog matches the CLI operation catalog. Tools return the same result shapes and validation errors as the corresponding HTTP operations; long-running operations return the same accepted or intermediate resource state rather than blocking.

Protocol-level failures use JSON-RPC error responses; admin management endpoints keep the panel's `problem+json` error format. Error mapping is fixed for the MCP endpoint: unknown tool `422`, tool outside the key allowlist `403`, owner lacking the required permission `403`, disabled server `409`, and invalid/revoked credentials `401`. Every key management action and allowed/refused tool call is written to the existing audit log with actor or key id, owner, action or tool, subject, and outcome, never with the secret.

### Administration endpoints and screen

REST management routes live in `http-mcp`: `GET`/`PUT /api/v1/mcp/settings`, `GET`/`POST /api/v1/mcp/keys`, `POST /api/v1/mcp/keys/{id}/rotate`, `DELETE /api/v1/mcp/keys/{id}`, and `GET /api/v1/mcp/configuration`. They follow the existing route, pagination, error, and OpenAPI conventions. The admin frontend adds an MCP settings section behind the new permissions, showing the enable switch, key list without secrets, create/rotate/revoke actions, one-time secret copy control, and the client configuration.

### Extensions administration rebuild deferred into this change

The admin consolidation removed the Settings > Extensions screen (`frontend/src/components/admin/extensions.tsx`, `platform/extension-hub.tsx`, `platform/extension-management.tsx`, `platform/extension-settings-form.tsx`, and `extension-screens.tsx`) because it mixed three concerns in one page: host and hub settings from the panel settings API, installed extension lifecycle and settings from the extension API, and hub browsing and installation. The backend API (`/api/v1/extensions`, `/api/v1/extensions/hub`, `/api/v1/extensions/points`, panel settings extension fields, and the `ExtensionList`, `ExtensionView`, `ExtensionCreate`, `ExtensionUpdate`, `ExtensionDelete` permissions) stays in place and is covered by existing tests, so removing the UI lost no backend behavior. The rebuild is recorded in this change rather than a separate change because the same work makes extension-contributed capabilities and extension management part of agent access, and both surfaces must share one permission, audit, and validation model.

The rebuilt screen will use the shared admin primitives and interface rules: an Extensions entry under Settings gated by extension read and panel settings read permissions, stacked `SettingsGroup`/`SettingsRow` sections for host and hub settings, a `ResourceTable` with search and filters for installed extensions and hub entries, `FormSheet` dialogs for import and install-from-URL, a confirmation dialog for uninstall, and the declared settings form for each extension. No business rule moves into React: the screen renders API state, hides or disables controls the session cannot use, and surfaces `problem+json` refusals. Panel settings locks (`read_only` and `demo_mode`) disable the host and hub form and explain why. The hub token is write-only in the interface: reads expose only whether a token is stored, leaving the field blank preserves the stored token, and entering a value replaces it.

Alternatives considered: keeping the removed screen as-is (rejected because it predates the shared admin kit and duplicates lifecycle controls that the consolidated admin patterns already cover); building Extensions in a separate change (rejected because agent access needs the same extension permission and catalog rules, and two changes would diverge on how extension-contributed operations are authorized).

### Extension-contributed capabilities in agent access

MCP tools and CLI commands that touch extension-contributed capabilities (extension-registered permissions, task types, webhook types, backup adapters, egg features, and any future extension operation) call the same `app-extensions`/application services and the same `Actor` checks as the HTTP API. The adapters do not reimplement enable/disable, safe-mode, compatibility, or sandbox rules: an operation contributed by a disabled extension is absent because the extension registry does not load it, safe mode unloads every extension, and the acting owner must hold the declared permission, including extension-registered permissions resolved through `allows_extension`. An MCP key allowlist can only narrow access; it can never grant an extension permission the owner lacks. Uninstalling an extension removes its contributed operations and permissions from subsequent calls.

Extension lifecycle operations added to the shared agent operation catalog reuse the existing `ExtensionList`, `ExtensionView`, `ExtensionCreate`, `ExtensionUpdate`, and `ExtensionDelete` permissions and the existing audit events, so an agent managing extensions gets the same validation, safe-mode refusal, and audit record as the HTTP API. Extension-contributed admin screens and render hooks stay interface contributions: they are fetched from `/api/v1/extensions/points` for the UI and are not exposed as MCP tools or CLI commands. The `plugins` spec remains the owner of extension discovery, sandboxing, lifecycle validation, hub download, and extension-point runtime behavior; the `extensions` spec owns the administrative surface and the agent-access integration rules and links to `plugins` instead of restating backend guarantees.

Alternatives considered: giving extensions their own MCP tools or permission namespace (rejected because it would bypass the shared `Permission`/`Actor` model and audit log); letting agent adapters read the extension registry directly (rejected because safe-mode, enabled-state, and compatibility checks belong to the extension service, not each adapter).

## Risks / Trade-offs

- **Protocol drift:** the MCP specification evolves quickly → keep protocol handling isolated in `http-mcp`, pin the supported protocol version, and keep business rules in application services.
- **Two adapters:** implementing MCP and CLI + skill creates two clients → share one operation catalog and permission mapping, keep both thin, and test both against the same HTTP/application behavior.
- **Credential leakage:** MCP keys and API keys grant panel access → show secrets once, hash at rest, never log secrets, support immediate rotation and revocation, and keep MCP keys scoped to the MCP endpoint.
- **Permission staleness:** a key could retain permissions after the owner loses a role → resolve the owner's effective permissions on every call like API-key authentication and cover permission loss with a regression test.
- **Catalog sprawl:** exposing every panel operation grows the surface and review cost → start with a small catalog, require a declared permission per operation, and expand only after the surface is proven.
- **Skill drift:** the agent skill could document commands that no longer exist → keep the command catalog in code/tests and add a docs check linking the skill to it.
- **Extensions UI drift:** the rebuilt Extensions screen could diverge from the extension API while it is deferred → keep the backend API and its tests as the source of truth, map each screen action to an existing route, and cover permission gating, safe mode, and hub token handling with frontend and API tests.
- **Extension permission leakage through agent keys:** an MCP key allowlist could be mistaken for a grant of extension-registered permissions → require the owner's current effective permissions on every call, test that a key allowlist alone never grants an extension permission, and re-check after role changes and extension disable/uninstall.

## Migration Plan

The migration is additive: create the `mcp_keys` table and indexes, add the `mcp.enabled` setting defaulting to `false`, and add the new permission strings to the catalog (role rows store permission names and need no rewrite). The CLI and skill add no database schema. Existing installations start with MCP disabled and no keys. Rollback drops the `mcp_keys` table and removes the setting; no existing data is rewritten. Deploying with MCP disabled means a rollback or failed rollout cannot accept MCP traffic.

## Open Questions

- **Initial operation catalog:** should the first pass expose server lifecycle and power operations as recommended, or start read-only? Recommended: server read/lifecycle/power, node read, panel info, search, tasks, and audit logs; exclude destructive admin/database/import tools until the surfaces are proven.
- **MCP key ownership:** should keys remain administrator-managed with an explicit owner (parity behavior), or may regular users create their own MCP keys bounded by their permissions? Recommended: administrator-managed keys with an owner for the first pass; self-service can follow using the API-key owner-scoping pattern.
- **Admin screen scope:** should the MCP admin screen ship in this change or follow API/CLI management? Recommended: ship the minimal admin screen because the one-time secret needs a safe copy flow.
- **Credential unification:** keep dedicated MCP keys with a tool allowlist, or reuse API keys with an added tool-allowlist field? Recommended: dedicated MCP keys; reusing API keys would couple MCP tool policy to general API authentication.
- **Extension management in the initial agent catalog:** should extension lifecycle and settings be available to agents in the first pass, or only read-only extension listing? Recommended: expose extension list/view first and add mutating extension operations only with the `Extension*` permissions and audit path in place, keeping destructive administration explicit.
