# Proposal

## Why

The current interface is a raw shadcn/ui shell with bespoke `useState` auth screens: login has no username support, 2FA is a single optional field on the login request with no challenge step or recovery codes, the dark palette exists in CSS but nothing toggles it, branding is hardcoded, and administration is two flat CRUD tables. Better Auth UI (`@better-auth-ui/*`) already provides production-grade shadcn authentication, settings, organization, 2FA, API-key, SSO, and theme components; adopting it as the interface base, backed by a compatibility layer over the Rust panel API, gives the panel a coherent, secure, customizable auth and admin experience without replacing the backend auth model.

## What Changes

- **Interface base:** adopt Better Auth UI's copied shadcn components and `@better-auth-ui/react` hooks, wired through a TypeScript compatibility layer that implements the Better Auth client contract over the panel's `/api/v1` REST API. The Rust backend keeps its idiomatic REST API, OpenAPI, and cookie sessions; no Better Auth server is introduced.
- **Authentication surface:** email or username sign-in, registration, a two-step 2FA challenge (TOTP, email code, backup codes), password reset, email verification, passkeys, linked OIDC identities, device session management, and account settings — using Better Auth UI's views and settings cards.
- **Username and profile:** users gain a unique username login identifier, profile preferences (language, timezone, avatar, display customization), and throttled email changes.
- **Organizations:** organizations become the ownership boundary for servers and volumes; users create, switch, and manage organizations, members, roles, and invitations; admins manage every organization.
- **Access control:** a unified permission model (roles, per-resource permissions, Root Admin, node-restricted roles, ACL enforcement) replaces the single `is_admin` boolean where permissions exist, with permission-aware UI.
- **API keys:** personal and organization API keys with scoped permissions, expiry, IP allowlists, and bearer authentication; managed from account, organization, and admin screens.
- **SSO and OAuth:** a generic OIDC provider plus social OAuth providers configured by admins, organization SSO discovery on sign-in, and signed session handoff.
- **Themes:** `next-themes` light/dark/system switching with a persisted per-user preference, an installation default theme, and an optional forced theme.
- **Branding and general settings:** an admin General Settings page for site name, logo, favicon, colors, accent color, default theme, light/dark enablement, naming, and a "Powered by Alkalines Leaf" footer linking to the GitHub repository.
- **Admin console:** a dedicated admin system with pages for Nodes, Users, Access Control, Organizations, Servers, Volumes, Networking, Monitoring, and General Settings. Pages for capabilities whose backend arrives in a parity change are hidden until that capability is integrated; the interface never renders a control backed by a missing endpoint.
- **Scope consolidation:** auth, theme, branding, access-control, and API-key capabilities previously listed under `add-virtualizor-parity` and `add-pelican-parity` move into this change; those changes are narrowed to avoid duplicate specs.

## Capabilities

### New Capabilities

- `auth-ui`: Better Auth UI-based authentication and settings interface with the client compatibility layer, covering sign-in (email/username), registration, 2FA challenge, password reset, email verification, passkeys, linked identities, account settings, and sessions.
- `organizations`: multi-tenant organizations as the ownership boundary for servers and volumes, with members, roles, and invitations.
- `access-control`: unified roles and permissions, Root Admin, node-restricted roles, ACL enforcement, and permission-aware interface controls.
- `api-keys`: personal and organization API keys with scoped permissions, expiry, IP allowlists, and bearer authentication.
- `sso`: generic OIDC and social OAuth provider configuration, organization SSO discovery, and signed session handoff.
- `themes`: light/dark/system theme selection with persisted user preference, installation default, and forced theme.
- `branding`: whitelabel general settings for site name, logo, favicon, colors, accent, default theme, dark/light enablement, and the Powered by Alkalines Leaf footer.
- `admin-console`: the admin system shell and management screens for nodes, users, access control, organizations, servers, volumes, networking, monitoring, and general settings.

### Modified Capabilities

- `users`: username identity, profile preferences, email change throttling, password reset, external identity, and avatar providers.
- `sessions`: two-step two-factor challenge, recovery codes, email MFA, device session management, required two-factor levels, login captcha, and password reset session revocation.
- `servers`: server ownership by an organization or a user.
- `http-api`: API-key bearer authentication and organization-scoped authorization.

## Impact

`backend/crates/domain/*`, `app/*`, `infra/*`, `http/*`, `bins/api`, database migrations, OpenAPI, and the frontend (`frontend/package.json`, `src/components/auth`, `src/components/ui`, `src/routes`, `src/features`, `src/lib`, `src/index.css`, `src/client` regenerated). Adds `next-themes` and Better Auth UI registry components. Session storage moves from in-process memory to durable storage. `docs/agents/frontend.md`, `docs/agents/rest-api.md`, and `docs/agents/base.md` are updated when the change is archived.

Billing, LDAP directory login, and plugin-provided themes remain in their owning parity changes and are not part of this change.
