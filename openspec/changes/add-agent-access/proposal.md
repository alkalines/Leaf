# Proposal

## Why

Leaf's HTTP API and role permission model are the single source of truth for panel operations, but external AI agents have no supported way to inspect and operate a panel. A Virtualizor-parity prototype added MCP keys and `/api/v1/mcp/*` routes, then was dropped during the merge with `overhaul-web-interface` because it predated the shared `Permission`/`Actor` access model, bearer API keys, and the current panel layout. This change adds two complementary agent-access surfaces: an MCP server for MCP-native clients and a CLI + skill combo for shell-capable agents. Both reuse the same permissions, audit log, and application services without duplicating business rules. The admin consolidation also removed the Settings > Extensions management screen while leaving the extension backend API in place; this change records the future rebuild of that screen and the integration of extension-contributed capabilities with agent access.

## What Changes

- **MCP server and credentials:** an administrator-controlled global switch and an MCP endpoint that speaks the Model Context Protocol over HTTP, authenticated by MCP key bearer credentials with a public key id and a secret shown once, stored hashed, rotatable, and revocable.
- **Permission-aware tool authorization:** each MCP key carries a non-empty tool allowlist; every tool call must pass the allowlist, the global switch, and the key owner's current effective permissions, and acts with the owner's visibility rules rather than trusting client-supplied identity.
- **MCP tool catalog:** a documented catalog of MCP tools mapped to existing panel operations, with each tool calling the same application services and enforcing the same validation, ownership, and permission rules as the HTTP API.
- **MCP administration surface:** REST endpoints and an admin screen to enable or disable MCP, list keys without secrets, create, rotate, and revoke keys, and read client configuration; key management requires dedicated permissions from the shared role vocabulary and is documented in OpenAPI.
- **CLI and agent skill:** a `leaf` CLI binary that authenticates with existing user or organization API keys, calls the panel HTTP API, emits stable JSON with structured API errors and non-zero exits, and exposes the same initial operation catalog as MCP. A repository-shipped agent skill documents the CLI commands, authentication, permission and refusal semantics, and safe workflow, mirrored under `.agents/skills/` and `.claude/skills/`.
- **Extensions administration (future):** rebuild the removed Settings > Extensions admin screen over the existing extension API, covering extension host settings and safety modes, extension hub configuration and browsing, installed extension lifecycle and settings, and extension-contributed admin screens and render hooks, all permission-gated and audited. Extension-contributed capabilities and extension management reuse the same extension application services and permissions in MCP and CLI agent access instead of duplicating extension rules in the agent adapters.
- **Auditing:** MCP key changes and tool calls are written to the audit log with the key, owner, tool, and outcome, never with a secret; CLI actions inherit the existing API audit and permission behavior.

## Capabilities

### New Capabilities

- `mcp`: MCP server switch, MCP key lifecycle and bearer authentication, permission-aware tool authorization, tool catalog behavior, administration endpoints and screen, and audit logging.
- `agent-cli`: CLI configuration and API-key authentication, command catalog and JSON output, error and permission behavior, shared operation catalog with MCP, and the repository-shipped agent skill.
- `extensions`: Extensions administration screen and navigation, extension host and hub settings, installed extension lifecycle and settings, extension admin screens and render hooks, extension audit and secret handling, and extension-contributed capabilities in MCP and CLI agent access.

### Modified Capabilities

- None.

## Impact

`backend/crates/domain/domain-mcp` (new), `backend/crates/app/app-mcp` (new), `backend/crates/http/http-mcp` (new), `backend/bins/cli` (new `leaf` binary), `backend/crates/domain/domain-access` for the new permission variants, `backend/crates/http/http-core` and `backend/bins/api` for wiring and authentication, database migrations for MCP keys and the global switch, OpenAPI and the generated frontend client, the admin frontend MCP screen and its tests, the rebuilt admin Extensions screen with its extension hub, extension management, extension settings form, extension screens, and tests, the extension points provider and render hook consumers, the shared agent operation catalog and permission checks for extension-contributed capabilities, `.agents/skills/leaf/` and its `.claude/skills/leaf/` mirror, and `docs/agents/rest-api.md`, `docs/agents/architecture.md`, `docs/agents/interface.md`, and `docs/agents/base.md` when the change is archived. The extension backend crates (`domain-extensions`, `app-extensions`, `http-extensions`, `infra/plugin-host`) already exist; this change rebuilds the admin surface and wires agent access to those services without replacing them.
