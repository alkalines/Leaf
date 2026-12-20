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
- Leave the Extensions administration rebuild and extension-contributed capabilities to the follow-up `add-extensions` change, which extends the shared operation catalog.

**Non-Goals:**

- Adding new server, node, provisioning, or agent-protocol behavior; both surfaces expose existing operations.
- Building a standalone MCP client, OAuth authorization server, or per-user OAuth consent flow.
- Supporting MCP over stdio in the first pass; Streamable HTTP is the server transport.
- Implementing an interactive TUI or duplicating panel business rules in the CLI or skill.
- Changing `node/wings/` or adding a second hypervisor adapter.
- Rebuilding the Extensions administration surface, extension lifecycle hooks, secret extension settings, and extension-contributed capabilities; the follow-up `add-extensions` change owns them, while extension discovery, manifest format, sandboxed execution, archive validation, and persistence stay owned by the existing extension backend crates.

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

### Extensions deferred to add-extensions

The admin consolidation removed the frontend extension system (the extension points provider, render hooks, extension admin screens, and the admin Hooks screen) while leaving the extension backend, its HTTP API, and its permissions and audit events in place. The rebuild of the Extensions screen, extension lifecycle hooks, secret handling, and the integration of extension-contributed capabilities and extension management into the shared MCP/CLI operation catalog are tracked in the follow-up `add-extensions` change instead of this one. The shared operation catalog and its permission mapping introduced here are the extension point `add-extensions` builds on, and its initial catalog excludes extension operations.

Alternatives considered: keeping the Extensions rebuild in this change (rejected because it combines two large surfaces, the extension administration rebuild and the agent-access adapters, and delays both); building extension-contributed agent access as a separate mechanism (rejected because it would diverge from the shared catalog, permission checks, and audit model defined here).

## Risks / Trade-offs

- **Protocol drift:** the MCP specification evolves quickly → keep protocol handling isolated in `http-mcp`, pin the supported protocol version, and keep business rules in application services.
- **Two adapters:** implementing MCP and CLI + skill creates two clients → share one operation catalog and permission mapping, keep both thin, and test both against the same HTTP/application behavior.
- **Credential leakage:** MCP keys and API keys grant panel access → show secrets once, hash at rest, never log secrets, support immediate rotation and revocation, and keep MCP keys scoped to the MCP endpoint.
- **Permission staleness:** a key could retain permissions after the owner loses a role → resolve the owner's effective permissions on every call like API-key authentication and cover permission loss with a regression test.
- **Catalog sprawl:** exposing every panel operation grows the surface and review cost → start with a small catalog, require a declared permission per operation, and expand only after the surface is proven.
- **Skill drift:** the agent skill could document commands that no longer exist → keep the command catalog in code/tests and add a docs check linking the skill to it.

## Migration Plan

The migration is additive: create the `mcp_keys` table and indexes, add the `mcp.enabled` setting defaulting to `false`, and add the new permission strings to the catalog (role rows store permission names and need no rewrite). The CLI and skill add no database schema. Existing installations start with MCP disabled and no keys. Rollback drops the `mcp_keys` table and removes the setting; no existing data is rewritten. Deploying with MCP disabled means a rollback or failed rollout cannot accept MCP traffic.

## Open Questions

- **Initial operation catalog:** should the first pass expose server lifecycle and power operations as recommended, or start read-only? Recommended: server read/lifecycle/power, node read, panel info, search, tasks, and audit logs; exclude destructive admin/database/import tools until the surfaces are proven.
- **MCP key ownership:** should keys remain administrator-managed with an explicit owner (parity behavior), or may regular users create their own MCP keys bounded by their permissions? Recommended: administrator-managed keys with an owner for the first pass; self-service can follow using the API-key owner-scoping pattern.
- **Admin screen scope:** should the MCP admin screen ship in this change or follow API/CLI management? Recommended: ship the minimal admin screen because the one-time secret needs a safe copy flow.
- **Credential unification:** keep dedicated MCP keys with a tool allowlist, or reuse API keys with an added tool-allowlist field? Recommended: dedicated MCP keys; reusing API keys would couple MCP tool policy to general API authentication.
