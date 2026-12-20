# Tasks

## 1. Backend guarantees and secret settings

- [ ] 1.1 Write failing tests against the existing extension API, permissions, audit events, safe-mode refusal, development-mode error surfacing, and import limit for every behavior in this change that is not yet covered; verify each test fails for the missing behavior before implementing
- [ ] 1.2 Add the optional `secret` flag to manifest setting fields in `domain-extensions` and `infra/plugin-host` defaulting to `false`; verify manifest parsing, validation, and round-trip tests cover secret and non-secret fields and existing manifests without the flag still load
- [ ] 1.3 Implement write-only secret settings through `infra/plugin-host` and `http-extensions`: reads report set state, blank or omitted preserves the stored value, a new value replaces it, an explicit clear removes it, and stored values reach only the sandbox environment; verify API and host tests cover reads, saves, clear, sandbox environment, audit redaction, and absence from application logs, then regenerate OpenAPI and the frontend client with `just gen-api`
- [ ] 1.4 Add audit events for hook registration and unregistration in `domain-audit` and `app-platform` if missing and emit them from the hook handlers; verify hook changes are recorded with actor, hook point, extension, and action, and unknown or duplicate hook registrations leave registrations unchanged
- [ ] 1.5 Verify hook execution resolves current extension state so disabled, failed, or uninstalled extensions and safe mode skip registered hooks; verify with a failing test and the host execution path

## 2. Extensions administration screen

- [ ] 2.1 Add the permission-aware Extensions entry and screen under Settings using the shared admin primitives, gated by extension read and panel settings read permissions, with mutation controls gated by `ExtensionCreate`, `ExtensionUpdate`, `ExtensionDelete`, `SettingsUpdate`, and the recipe/hook permissions; verify navigation visibility, route refusal, read-only sessions, Root Admin access, and API error surfacing
- [ ] 2.2 Add the extension host settings section with safe mode, development mode, and import size limit over the panel settings API, honoring read-only and demo-mode locks; verify saving and reload, read-only explanation, safe-mode refusal of enabling an extension, development-mode error display, and import limit rejection
- [ ] 2.3 Add the extension hub configuration section with hub URL, username, write-only token state, and explicit clear; verify the stored-token indicator, a blank field preserving the stored token, new token replacement, clear, the unconfigured-hub prompt, and hub requests using the configured endpoint and credentials
- [ ] 2.4 Add installed extension management with a searchable, category-filtered table and lifecycle actions for import archive with optional checksum, install from URL, enable, disable, update from source, update from archive, settings form view and save, reorder, and uninstall confirmation; verify each action, update indicator, failure handling, and permission gating
- [ ] 2.5 Add the extension settings form sheet showing declared fields, defaults, and current values, handling extensions with no settings and secret fields as write-only with set state, blank preservation, and explicit clear; verify form tests cover view, save, invalid value rejection, and secret handling
- [ ] 2.6 Add hub browsing with category and tag filters, install for uninstalled entries, update for installed entries, and failure handling that leaves installations unchanged; verify hub browse, search, install, update, and failure scenarios

## 3. Extension interface contributions

- [ ] 3.1 Restore the extension points provider that fetches `/api/v1/extensions/points` once a session exists and the render hook consumers at `footer-start`, `footer-end`, `header-actions`, `header-widgets`, `page-components`, `server-tabs`, `console-widgets`, and `form-steps`; verify all eight positions render and no contributions load without a session
- [ ] 3.2 Restore extension-contributed admin screens in administration navigation and route resolution with permission filtering, route refusal, unknown-route Not found fallback, and removal on disable or uninstall; verify navigation, route, fallback, and removal tests

## 4. Lifecycle hooks administration

- [ ] 4.1 Add the lifecycle hooks section to the Extensions screen with hook point selection and kind, registrations in priority order, register with priority, and unregister actions gated by the recipe/hook permissions; verify listing, ordering, register, unregister, validation errors, and permission gating

## 5. Agent access integration

- [ ] 5.1 Extend the shared MCP/CLI operation catalog from `add-agent-access` with extension-contributed operations and extension lifecycle operations mapped to the same application services and `Extension*` permissions; verify catalog tests cover both surfaces and their permission mappings
- [ ] 5.2 Enforce owner extension permissions, key allowlist narrowing, extension enabled state, safe mode, and removal of contributed operations and permissions after disable, uninstall, or safe mode; verify refusal tests and that extension admin screens and render hooks stay out of agent catalogs
- [ ] 5.3 Expose extension-contributed task types, webhook types, and provider catalogs through agent operations matching the HTTP API catalogs for the acting owner; verify catalog parity and disappearance after disable or uninstall

## 6. Documentation and verification

- [ ] 6.1 Update `docs/agents/interface.md` with the rebuilt Extensions screen, lifecycle hooks, and extension point consumption, `docs/agents/rest-api.md` with extension permissions, secret settings, hooks, and agent catalog coverage, and `docs/agents/frontend.md` with the restored extension components; verify the docs match the routes, permissions, and screen behavior
- [ ] 6.2 Run `just verify` and verify formatting, lint, unit, database, API E2E, and browser suites are green
- [ ] 6.3 Run `openspec validate --all --strict` and verify the change and all specs are valid

## Workflow follow-up

- Archive the change after review and update `docs/agents/base.md` with the `extensions` capability map entry.
