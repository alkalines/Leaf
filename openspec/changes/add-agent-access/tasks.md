# Tasks

## 1. Shared catalog, domain model, and permissions

- [ ] 1.1 Confirm the shared initial operation catalog and permission mapping for both MCP tools and CLI commands; verify the same operation names, required permissions, and input/result contracts are listed for both surfaces
- [ ] 1.2 Add `domain-mcp` with `McpSettings`, `McpKey`, and the `McpKeyRepository` port plus fakes, porting the parity validation rules; verify unit tests cover empty allowlist, blank id or hash, duplicate key id, rotation, revocation, disabled server, and unlisted tool
- [ ] 1.3 Add `McpSettingsView`, `McpSettingsUpdate`, and `McpKeyList`, `McpKeyView`, `McpKeyCreate`, `McpKeyUpdate`, and `McpKeyDelete` to `domain_access::Permission`; verify permission round-trip, uniqueness, and catalog tests pass
- [ ] 1.4 Add an additive migration and SeaORM entity for `mcp_keys` and wire `PgMcpKeyRepository` in persistence; verify repository contract tests pass against the fake and dev Postgres with `just test-db`

## 2. MCP application service and authorization

- [ ] 2.1 Add `app-mcp` with `McpService` for reading settings, toggling MCP, listing keys without secrets, creating, rotating, and revoking keys with one-time secrets hashed at rest, and auditing each action; verify service tests with fakes cover secret shown once, rotation invalidating the old secret, revocation, unknown key 404, and audit entries without secrets
- [ ] 2.2 Implement MCP credential authentication and owner permission resolution in `app-mcp`/`http-mcp`, rejecting session cookies and panel API keys on the MCP endpoint and rejecting MCP keys on REST routes; verify tests cover valid key, malformed, unknown, or revoked key 401, disabled 409, owner permission loss 403, and client-supplied identity ignored
- [ ] 2.3 Define the initial MCP tool catalog and dispatch to existing app services with declared required permissions and input schemas matching the shared operation catalog; verify tool calls match HTTP API results, refusals, validation errors, and accepted states for long-running operations
- [ ] 2.4 Enforce tool allowlist and unknown-tool errors in the authorization path; verify an unlisted tool returns 403 without mutation and an unknown tool returns 422

## 3. CLI and agent skill

- [ ] 3.1 Add the `leaf` CLI package at `backend/bins/cli` (`leaf-cli`) with `LEAF_API_URL`/`LEAF_API_KEY` and flag configuration, bearer API-key calls over the existing HTTP API, stable JSON output, `problem+json` error mapping with non-zero exits, and tests against a mock HTTP server
- [ ] 3.2 Implement the CLI command catalog (server list/view/create/delete/power, node list/view, panel info, search, tasks list, audit log list) with `--yes` required for destructive commands; verify CLI results, permission refusals, validation errors, and long-running accepted states match the HTTP API
- [ ] 3.3 Add a shared catalog test ensuring every initial CLI command and MCP tool maps to the same operation and required permission, and that both surfaces cover the catalog without omissions
- [ ] 3.4 Add `.agents/skills/leaf/SKILL.md` and its `.claude/skills/leaf/SKILL.md` mirror documenting CLI setup, command grammar, JSON output, permission/refusal handling, and the safe workflow; verify the mirrors match and documented commands exist in the CLI catalog

## 4. MCP HTTP endpoints and wiring

- [ ] 4.1 Add `http-mcp` with the MCP protocol endpoint `POST /api/v1/mcp` supporting initialize, tools/list, and tools/call over Streamable HTTP JSON-RPC; verify router tests cover advertised tools, tool results, structured validation errors, and JSON-RPC error mapping
- [ ] 4.2 Add admin REST routes for MCP settings, keys, rotation, revocation, and client configuration with `Actor` permission checks, problem+json errors, and OpenAPI annotations; verify router tests cover success, 403 permission refusal, 404 unknown key, 422 empty allowlist, and secret omission from reads
- [ ] 4.3 Wire `McpService`, `PgMcpKeyRepository`, `http-mcp::router()`, the OpenAPI document, and the `leaf` CLI package in `backend`; verify `cargo nextest run --workspace` and `just gen-api` succeed with regenerated OpenAPI and frontend client

## 5. Admin interface

- [ ] 5.1 Add the permission-aware MCP settings screen in the admin area with enable switch, key list, create, rotate, and revoke actions, one-time secret copy control, and client configuration; verify frontend tests cover secret shown once, rotation, hidden section without permission, and API error surfacing
- [ ] 5.2 Verify the frontend build and admin screen browser tests pass for the MCP screen with `bun run build` and the browser suite

## 6. Extensions administration and agent integration

- [ ] 6.1 Rebuild the permission-aware Extensions entry and screen under Settings using the shared admin primitives, gated by extension read and panel settings read permissions, with mutation controls gated by `ExtensionCreate`, `ExtensionUpdate`, `ExtensionDelete`, and `SettingsUpdate`; verify navigation visibility, route refusal, read-only sessions, Root Admin access, and API error surfacing
- [ ] 6.2 Rebuild the extension host settings section with safe mode, development mode, and import size limit over the panel settings API, honoring read-only and demo-mode locks; verify saving and reload, read-only explanation, safe-mode refusal of enabling an extension, development-mode error display, and import limit rejection
- [ ] 6.3 Rebuild the extension hub configuration section with hub URL, username, and write-only token state; verify stored-token indicator, blank field preserving the stored token, new token replacement, unconfigured-hub prompt, and hub requests using the configured endpoint and credentials
- [ ] 6.4 Rebuild installed extension management with a searchable, category-filtered table and lifecycle actions for import archive with optional checksum, install from URL, enable, disable, update from source, update from archive, settings form view and save, reorder, and uninstall confirmation; verify each action, update indicator, failure handling, and permission gating
- [ ] 6.5 Rebuild hub browsing with category and tag filters, install for uninstalled entries, update for installed entries, and failure handling that leaves installations unchanged; verify hub browse, search, install, update, and failure scenarios
- [ ] 6.6 Restore extension admin screens and render hooks through `/api/v1/extensions/points`; verify permission-filtered navigation, route refusal, unknown-route fallback, all eight render hook positions, and no contribution loading without a session
- [ ] 6.7 Wire extension-contributed capabilities and extension lifecycle operations into the shared MCP/CLI operation catalog using the existing extension services and `Extension*` permissions; verify owner extension-permission checks, key allowlist not granting permissions, disabled-extension and safe-mode removal, uninstall cleanup, and that extension screens and render hooks stay out of agent catalogs
- [ ] 6.8 Verify extension administrative changes write the expected audit events for import, install, enable, disable, update, hub install, hub update, reorder, settings update, and uninstall, and that hub tokens never appear in responses, the interface, audit entries, or application logs
- [ ] 6.9 Update `docs/agents/interface.md` with the rebuilt Extensions screen and extension point consumption, and update `docs/agents/rest-api.md` with extension permissions and agent catalog coverage; verify the docs match the routes, permissions, and screen behavior

## 7. Documentation and integration verification

- [ ] 7.1 Update `docs/agents/rest-api.md` with the MCP management routes and MCP endpoint and auth summary, update `docs/agents/architecture.md` with the MCP crates and CLI package, and update the agent skill references; verify documented commands and routes match the catalogs and OpenAPI
- [ ] 7.2 Run `just verify` and verify formatting, lint, unit, database, API E2E, and browser suites are green
- [ ] 7.3 Run `openspec validate --all --strict` and verify the change and all specs are valid

## Workflow follow-up

- Archive the change after review and update `docs/agents/base.md` with the `mcp`, `agent-cli`, and `extensions` capability map entries.
