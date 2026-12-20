# Tasks

## 1. Domain model, permissions, and persistence

- [ ] 1.1 Review the existing administrator credential and API key domain models and routes; add or adjust validation tests for allowed IP and CIDR entries, blank or duplicate key ids, scopes, revocation, expiry, and hashed secrets without exposing plaintext
- [ ] 1.2 Verify the existing `ApiCredential*` and `ApiKey*` permissions cover list, view, create, update, and delete behavior, and add tests for Root Admin bypass and permission round-trip
- [ ] 1.3 Add any missing additive persistence fields or indexes and repository contract tests against the fakes and the dev Postgres database with `just test-db`
- [ ] 1.4 Add audit events and redaction tests for credential and API key create, update, and revoke actions without secrets or hashes

## 2. Bearer authentication and authorization

- [ ] 2.1 Wire administrator API credentials into the HTTP bearer authentication path alongside API keys, resolving the owner with the intersection of scope and current permissions; verify tests cover valid credentials, unknown or revoked 401, allowlist 403, permission loss 403, and refused session-plus-bearer combinations
- [ ] 2.2 Enforce credential and API key management permissions on the existing routes, including own end-user credential management and organization owner or admin checks; verify tests cover 403 and 404 refusals and regular-member organization refusals
- [ ] 2.3 Coordinate with `add-agent-access` tests so API keys and administrator credentials do not authenticate the MCP endpoint and MCP keys do not authenticate REST routes
- [ ] 2.4 Verify API keys and administrator credentials keep their existing create, list, and revoke response shapes and that reads omit secrets and hashes

## 3. API logs and lifecycle audit

- [ ] 3.1 Record API calls authenticated with a logging-enabled administrator credential or with an API key, redact secrets, log allowlist refusals even when logging is disabled, skip allowed calls when logging is disabled, and verify list filtering by credential, key, organization, and time range
- [ ] 3.2 Record credential and API key lifecycle actions in the audit log and organization audit log without secrets or hashes; verify organization key events appear in both feeds and secrets never appear in audit entries or application logs

## 4. Admin API Credentials screen

- [ ] 4.1 Write red frontend tests first for `/admin/settings/api-credentials`: credentials table replaces the placeholder, create shows the secret once with a copy control, edit metadata updates memo, allowlist, and logging, revoke confirms and marks the credential revoked, permission-lacking controls are hidden or disabled, and API errors surface
- [ ] 4.2 Write red assertions that the screen renders no API endpoints table and makes no `/api/v1/openapi.json` or `/api/v1/api-credentials` request before the credentials query runs, then implement the live `ApiCredentialsSettings` table, form sheet, secret dialog, and confirmation dialog
- [ ] 4.3 Remove the endpoints table and OpenAPI fetch from `AdminApiCredentialsScreen` and keep the page header and card context; verify the focused screen tests pass

## 5. Personal and organization API key screens

- [ ] 5.1 Write red frontend tests first for account Security settings: the personal API keys card replaces the placeholder, lists metadata without secrets, creates with name, scope, optional expiry, and optional allowed IPs, shows the secret once with a copy control, revokes with confirmation, and surfaces API errors
- [ ] 5.2 Write red frontend tests first for organization settings: the organization API keys card replaces the placeholder for owners and admins, creates and revokes organization keys with a one-time secret, and offers no organization key controls to regular members
- [ ] 5.3 Restore the `ApiKeys` component and its hooks for personal and organization owners, remove placeholder-only dead code, and verify the focused account and organization tests pass

## 6. GitHub developer documentation

- [ ] 6.1 Add GitHub developer documentation under `docs/api/` covering the base URL, API key and administrator credential authentication, one-time secrets, allowed IPs, logging, revocation, problem+json errors, pagination, filtering, rate limits, and permissions
- [ ] 6.2 Add a generator or script that produces the endpoint reference from `backend/openapi.json` and a check that fails when published endpoints are missing or removed endpoints remain; verify the check passes
- [ ] 6.3 Confirm no in-app endpoints table or `/api/v1/openapi.json` display fetch remains in the frontend and update `docs/agents/rest-api.md` and related runbooks to link to the GitHub developer documentation

## 7. Integration verification and archive

- [ ] 7.1 Regenerate `backend/openapi.json` and the frontend client with `just gen-api` if backend annotations or fields changed
- [ ] 7.2 Run `just verify` and verify formatting, lint, unit, database, API E2E, and browser checks are green
- [ ] 7.3 Run `openspec validate --all --strict` and archive the change with its capability map updates
