# Proposal

## Why

The panel's HTTP API is the single source of truth for automation, and existing backend routes already manage administrator API credentials and personal or organization API keys, but the interface intentionally replaced their live screens with inert to-be-constructed placeholders while the minimal interface work settled. API endpoint documentation belongs in the repository's GitHub developer documentation rather than an in-app endpoints table, so the placeholder screens currently hide the credential and key management users need without providing a durable developer reference. This change completes the API access system and restores the credential and key management surfaces alongside the future agent access work.

## What Changes

- **Administrator API credentials:** an administrator or permitted owner lists, views, creates, updates, and revokes API credentials with a public key id, a secret shown once and stored hashed, an `admin` or `end_user` scope, a memo, validated allowed IP addresses or CIDR blocks, a logging flag, and revocation state; reads never return the secret or hash.
- **Credential bearer authentication:** administrator API credentials authenticate panel HTTP API requests as their owner with the intersection of the credential scope and the owner's current permissions, enforce the IP allowlist and logging flag, refuse revoked credentials with 401, refuse allowlist violations and missing permissions with 403, and are never combined with a session cookie.
- **Personal and organization API keys:** users create, list, and revoke personal API keys with a name, permission scope bounded by their own permissions, optional expiry, optional allowed IPs, a one-time secret, and last-used metadata; organization owners and admins manage organization-owned keys while regular members are refused, and every lifecycle action is audited.
- **Admin API Credentials screen:** `/admin/settings/api-credentials` replaces its inert placeholder with a permission-gated credentials table and create, edit, and revoke controls, shows a newly created secret once with a copy control, surfaces API refusals, and removes the API endpoints table and any in-app OpenAPI display request.
- **Account and organization API key screens:** account Security settings and organization settings replace their inert API key placeholders with live personal and organization API keys cards that list metadata without secrets, offer create and revoke controls, show the secret once with a copy control, and follow the caller's permissions.
- **GitHub developer documentation:** the developer-facing API reference lives in the repository's GitHub documentation, covering base URL, bearer authentication for API keys and administrator API credentials, problem+json errors, pagination, filtering, rate limits, permissions, and an endpoint reference derived from the published OpenAPI document; no in-app endpoints table is rendered.
- **Audit and API logs:** credential and API key lifecycle actions are written to the audit log without secrets or hashes, organization key events appear in the organization audit log, and API calls with logging enabled are recorded with secrets redacted while IP allowlist refusals are recorded even when logging is disabled.
- **Out of scope:** MCP and CLI behavior owned by `add-agent-access`, billing, new server or node operations, changing the node agent protocol, and moving API documentation outside GitHub.

## Capabilities

### New Capabilities

- `api-documentation`: developer-facing API documentation published in GitHub, covering authentication, request and response conventions, and an endpoint reference derived from the published OpenAPI document, with no in-app endpoints table.

### Modified Capabilities

- `admin-api-credentials`: credential record fields and validation, permission-gated management, bearer authentication with scope and allowlist enforcement, and the live Admin API Credentials screen replacing the placeholder without an endpoints table.
- `api-keys`: live personal and organization API key management views replacing the placeholders, with one-time secrets, create and revoke controls, and permission-aware organization management.
- `http-api`: bearer authentication covers administrator API credentials in addition to API keys with owner-permission intersection, allowlist enforcement, and no session-cookie combination.
- `audit-logs`: API logs cover administrator API credentials and API keys with logging and allowlist-refusal behavior, and a new requirement records credential and key lifecycle events without secrets.

## Impact

Backend crates `domain-api-keys`, `app-api-keys`, `http-api-keys`, `domain-platform`, `app-platform`, `http-platform`, `http-core`, `domain-audit`, and `http-audit`, plus any additive persistence migration and generated OpenAPI client; frontend `components/admin/settings-api-credentials.tsx`, `components/admin/platform/credentials.tsx`, `components/auth/api-key/*`, `components/auth/settings/security/security-settings.tsx`, `components/auth/organization/organization-settings.tsx`, `features/settings/hooks.ts`, and their tests; repository developer documentation under `docs/api/` and the related agent runbooks. Existing credential and API key records stay valid, and no MCP or CLI implementation is included.
