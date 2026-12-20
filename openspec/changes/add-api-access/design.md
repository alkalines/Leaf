# Design

## Context

See `proposal.md` for motivation. The panel already has backend routes and generated client calls for administrator API credentials (`/api/v1/api-credentials`) and personal, organization, and administrative API keys (`/api/v1/api-keys`, `/api/v1/organizations/{id}/api-keys`, `/api/v1/admin/api-keys`), with permission variants in `domain_access::Permission` and audit events for user and organization API keys. The minimal interface change intentionally replaced the live credential and API key screens with inert to-be-constructed placeholders and added an API endpoints table fed by `/api/v1/openapi.json`; the user has decided the API system is future work and endpoint documentation belongs in GitHub developer documentation. `add-agent-access` will use existing user and organization API keys for CLI authentication and adds separate MCP keys, so this change must keep the API-key contract stable.

## Goals / Non-Goals

**Goals:**

- Complete the credential and API key lifecycle with one hashed-secret model, permission-gated management, owner-scoped access, allowlist and logging enforcement, and audited actions.
- Authenticate administrator API credentials on the HTTP API bearer path alongside API keys without accepting both session and bearer credentials or leaking secrets.
- Replace the Admin API Credentials, account Security settings, and organization settings placeholders with live permission-aware screens and remove the in-app endpoints table.
- Publish developer API documentation in GitHub with an endpoint reference generated from the OpenAPI document and checked in CI.
- Keep existing stored credentials, keys, routes, generated client surfaces, and the `add-agent-access` CLI contract intact.

**Non-Goals:**

- Implementing MCP or the `leaf` CLI; those stay in `add-agent-access`.
- Adding new business endpoints beyond the existing credential and key routes and any additive fields needed by the lifecycle.
- Building a documentation site outside GitHub, a custom API console, or an in-app OpenAPI browser.
- Changing password hashing, session cookies, node-agent mTLS, or billing behavior.

## Decisions

### Reuse existing credential and API key modules and routes

Extend the existing `domain-platform`/`app-platform`/`http-platform` administrator credential model and the `domain-api-keys`/`app-api-keys`/`http-api-keys` API key modules rather than creating parallel crates or tables. Existing `/api/v1/api-credentials`, `/api/v1/api-keys`, `/api/v1/organizations/{id}/api-keys`, and `/api/v1/admin/api-keys` routes keep their paths and paged `problem+json` conventions, and the generated client is regenerated from the OpenAPI document. The alternative of a new unified credential crate was rejected because the two records have different owners, scopes, metadata, and existing permission sets, while both can share the bearer-resolution path and audit sink.

### One bearer resolution path for credentials and API keys

Resolve session cookies, API keys, and administrator API credentials in the HTTP authentication path. For a bearer credential, look up the public key id or key prefix, verify the hashed secret, reject missing, malformed, unknown, expired, or revoked credentials with 401, enforce the IP allowlist with 403, and resolve the actor as the owner with the intersection of the credential scope and the owner's current permissions. A request carrying both a session cookie and a bearer credential is refused, and API keys and administrator credentials do not cross-authenticate. The alternative of leaving administrator credentials on a separate helper was rejected because the HTTP API would have two bearer paths with divergent permission, allowlist, and logging behavior.

### Hashed secrets with one-time display and redaction

Generate high-entropy random secrets, show the plaintext only in the creation response or one-time screen dialog, and store only the hash using the existing API-key hashing helper. Reads return metadata only, and every error, log, audit entry, and API log redacts secrets and hashes. Revocation marks the record revoked and keeps metadata visible for audit; the alternative of deleting revoked records was rejected because operators need a visible history of revoked credentials and keys.

### Permission gating and organization ownership

Reuse the existing `ApiCredentialList`, `ApiCredentialView`, `ApiCredentialCreate`, `ApiCredentialUpdate`, `ApiCredentialDelete` and `ApiKeyList`, `ApiKeyView`, `ApiKeyCreate`, `ApiKeyUpdate`, `ApiKeyDelete` permissions with Root Admin bypass. A caller may always manage their own end-user credentials, administrator-scoped credentials require the matching administrator permission, and organization API keys require an organization owner or admin role while regular members receive 403. The frontend hides or disables controls the caller lacks permission for, but the backend remains the authority and surfaces 403 problem+json refusals.

### Admin API Credentials screen replaces the placeholder without an endpoints table

Replace `ApiCredentialsSettings` with a `ResourceTable` of credential metadata and the existing `FormSheet` and confirmation dialog patterns for create, metadata edit, and revoke. The create flow shows the one-time secret in a dialog with a copy control, and errors render through the shared error surface. The screen makes no request to `/api/v1/openapi.json` and renders no API endpoints table; endpoint documentation is reached through the GitHub developer documentation instead. The alternative of keeping an in-app endpoints table was rejected because it duplicates the generated OpenAPI reference and the user decided developer documentation lives in GitHub.

### Account and organization API key screens replace their placeholders

Restore the personal API keys card in account Security settings and the organization API keys card in organization settings using the shared `Card`, `EmptyState`, `Dialog`, and form primitives. The cards list metadata without secrets, offer create with name, permission scope, optional expiry, and optional allowed IPs, show the secret once with a copy control, and revoke with confirmation. The organization card is offered only to organization owners and admins. The alternative of keeping the placeholders until `add-agent-access` lands was rejected because API key management is user-facing API access, not MCP access, and the placeholders would hide working backend behavior.

### Developer documentation in GitHub

Add developer documentation under `docs/api/` in the repository, rendered by GitHub, with an overview, authentication guide, error and pagination conventions, filtering and rate-limit rules, permission semantics, and an endpoint reference generated from `backend/openapi.json` by a repository script. A documentation check compares the generated endpoint reference with the OpenAPI document and fails when endpoints are missing or stale. The alternative of publishing only the raw OpenAPI document was rejected because authentication, allowlist, logging, and permission behavior need narrative guidance; the alternative of an in-app docs browser was rejected because the user wants documentation in GitHub.

### Audit and API logging at existing sinks

Write credential and API key create, update, and revoke actions to the existing audit sink with the actor, owner or organization, record id, action, changed metadata, and outcome, never the secret or hash. Organization key events also appear in the organization audit log. API calls authenticated with a credential that has logging enabled or with an API key write an API log entry with secrets redacted; an allowlist refusal is logged even when logging is disabled, and allowed calls with logging disabled are not logged. The alternative of per-route logging was rejected because the bearer path knows the credential and address centrally.

## Risks / Trade-offs

- **Credential leakage:** secrets grant panel access → show once, hash at rest, redact API responses, logs, audit entries, and API logs, and cover each surface with tests.
- **Permission staleness:** a credential could retain permissions after the owner loses a role → resolve the owner's current permissions on every request and test permission loss.
- **Two bearer types diverge:** API keys and administrator credentials could behave differently → share the bearer resolver, allowlist, logging, and error mapping, and test both with the same contract cases.
- **Documentation drift:** the GitHub endpoint reference could fall behind OpenAPI → generate the reference from `backend/openapi.json` and fail CI when it is stale.
- **Overlap with `add-agent-access`:** CLI authentication depends on API keys → preserve the API key create, list, revoke, scope, expiry, and allowlist contracts and coordinate permission/audit changes with that change.
- **IP allowlist parsing edge cases:** IPv4, IPv6, and CIDR entries can be misparsed → validate at the domain boundary and cover valid and invalid entries in domain and HTTP tests.
- **Placeholder regression:** an old placeholder or endpoints fetch could return → keep frontend tests that assert live cards/tables, no to-be-constructed text, no API endpoints table, and no `/api/v1/openapi.json` request.

## Migration Plan

The backend change is additive: existing credential and API key tables and stored records remain valid, any new fields or indexes are backward-compatible, and no secret is rewritten. Deploy the backend bearer and permission enforcement first, regenerate the OpenAPI document and frontend client, then replace the three placeholders and add the GitHub developer documentation in the same change. Rollback restores the placeholder screens and hides the live UI while leaving stored credentials and keys intact; no data is deleted. Existing API keys used by automation continue to authenticate throughout.

## Open Questions

- None blocking. The documentation home is the repository's GitHub-rendered `docs/api/` directory, and endpoint documentation stays out of the admin interface per the user decision.
