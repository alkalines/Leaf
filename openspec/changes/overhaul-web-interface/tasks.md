# Tasks

## 1. Session persistence and device sessions

- [ ] 1.1 Add the `sessions` table, domain `Session` entity, and repository with device metadata (name, IP, user agent, created, last active, expiry), and verify unit and persistence contract tests cover creation, lookup, expiry, and revocation
- [ ] 1.2 Replace the in-memory tower-sessions store with `tower-sessions-sqlx-store` (Postgres) and make `CurrentUser` validate the stored session, and verify a session survives an API restart and a revoked session stops authenticating
- [ ] 1.3 Add device-session endpoints (`GET /sessions`, `PATCH /sessions/{id}`, `DELETE /sessions/{id}`, revoke others) and revoke-other-sessions on password change/reset, and verify each session scenario over HTTP
- [ ] 1.4 Add configurable inactivity and remember-me expiry settings and verify expired sessions stop authenticating

## 2. Users: username, profile, password reset

- [ ] 2.1 Add the unique lowercase `username` column and value object to `domain-users`, usable as a login identifier, and verify lowercase storage, duplicate conflict, and username login scenarios
- [ ] 2.2 Add profile preferences (display name, language, timezone, avatar, customization) with validation and the avatar provider setting, and verify valid/invalid preference and avatar scenarios
- [ ] 2.3 Add throttled email change requiring the current password (max three in 24h), and verify change, fourth-change 429, and same-email scenarios
- [ ] 2.4 Add external identifier and externally-managed flag with change refusal and admin lookup, and verify unique, locked, found, and not-found scenarios
- [ ] 2.5 Add password reset (single-use expiring token, uniform response for unknown email) and email verification (signed expiring link, email change clears verification), and verify each scenario
- [ ] 2.6 Add recovery codes issued on 2FA activation, recovery-code login consuming the code, and regeneration, and verify login, reuse refusal, and regeneration scenarios

## 3. Two-factor challenge, email MFA, required levels

- [ ] 3.1 Change login to return a two-factor challenge (202) instead of an authenticated session when 2FA is active, and add `POST /sessions/verifications` to complete with TOTP, recovery, or email code, and verify the challenge, success, failure, and no-session-before-verification scenarios
- [ ] 3.2 Add email second factor with single-use time-limited codes and delivery, and verify email-code login, expiry, and reuse refusal
- [ ] 3.3 Add the installation two-factor requirement levels (none, admins, all) and restrict unenrolled covered users to setup and logout, and verify both levels
- [ ] 3.4 Add optional login captcha with a pluggable provider, and verify missing and valid captcha scenarios

## 4. Roles, permissions, and access control

- [ ] 4.1 Add the permission vocabulary (`<action> <resource>` plus special permissions), the Root Admin seed, and role/permission entities to `domain-users` with migration, and verify every permission string and Root Admin bypass
- [ ] 4.2 Implement the roles service and repository (CRUD, assign/remove, node restriction), and verify assigned-role deletion conflict, Root Admin protection, and node-restricted visibility
- [ ] 4.3 Make authorization permission-aware across `http-core` and every admin endpoint, replacing the `is_admin` check where a permission exists, and verify a permitted user passes and an unpermitted user gets 403 on each admin route
- [ ] 4.4 Add node-restricted role scoping to node/server/allocation queries, and verify restricted visibility and 404 on other-node targets
- [ ] 4.5 Add the permission catalog endpoint and the caller's effective permissions on the session/user response, and verify the catalog and effective-permission reads

## 5. Organizations

- [ ] 5.1 Add the `organizations`, `organization_members`, and `organization_invitations` tables, domain entities, and repositories, and verify slug uniqueness, membership, and invitation contract tests
- [ ] 5.2 Implement the organizations service (create, update, delete, members, roles, invitations, accept/reject, expiry), and verify membership escalation refusal, invitation expiry, and duplicate membership conflict
- [ ] 5.3 Add organization ownership to servers and volumes (owner is a user or an organization) with additive migration defaulting existing rows to their user owner, and verify organization-owned creation, member access, outsider refusal, and ownership transfer
- [ ] 5.4 Add organization-scoped authorization to server and volume endpoints and the admin organization management endpoints, and verify member allow/deny and admin list/delete-conflict scenarios
- [ ] 5.5 Add the active-organization selection to the interface and session preference persistence, and verify switch and persistence scenarios

## 6. API keys

- [ ] 6.1 Add the `api_keys` table, domain entity, repository, and service (create with one-time secret, list metadata, revoke, expiry, IP allowlist, last-used, scope bounded by owner), and verify each contract scenario
- [ ] 6.2 Add bearer API-key authentication to `http-core` intersecting scope with owner permissions, and verify authenticate, unknown 401, expired 401, out-of-allowlist 403, read-only write 403, and no-session-combination scenarios
- [ ] 6.3 Add organization-owned API key management bounded by creator permissions, and verify owner create, member refusal, and owner-permission-loss scenarios
- [ ] 6.4 Add the API key endpoints with OpenAPI annotations, and verify the list/create/revoke flow hides the secret after creation

## 7. SSO and OAuth

- [ ] 7.1 Add generic OIDC provider configuration (issuer, client id/secret, scopes, callback) with validation, sign-in, and identity linking/unlinking using `openidconnect`, and verify OIDC sign-in, incomplete config 422, invalid assertion refusal, and link/unlink scenarios
- [ ] 7.2 Add social OAuth provider configuration and sign-in using the `oauth2` crate, and verify provider offered on sign-in and incomplete config 422
- [ ] 7.3 Add organization SSO provider configuration and email-first discovery, and verify SSO redirect and fallback to password methods
- [ ] 7.4 Add signed, expiring session handoff tokens and console session reuse, and verify valid, forged, expired, and no-relogin console scenarios
- [ ] 7.5 Add passkey registration/login/removal using `webauthn-rs`, and verify register, sign-in, remove refusal, and last-method refusal scenarios

## 8. Themes and branding

- [ ] 8.1 Add the settings storage for general branding (site name, logo, favicon, primary color, accent, default theme, light/dark enablement, naming, attribution) with validation and admin endpoints, and verify save, persistence, and invalid-logo 422 scenarios
- [ ] 8.2 Add the public branding endpoint serving the unauthenticated subset, and verify branding renders before sign-in
- [ ] 8.3 Add per-user appearance preference storage and default/forced-theme resolution, and verify default, forced, user-override, disabled-mode, and persisted-preference scenarios
- [ ] 8.4 Add the "Powered by Alkalines Leaf" footer metadata and hide toggle, and verify shown, hidden, and metadata scenarios

## 9. Frontend: compatibility layer and Better Auth UI

- [ ] 9.1 Add `next-themes` and the Better Auth UI registry components (auth, settings, user-button, two-factor, username, api-key, organization, sso, theme) via shadcn, and verify the components install and build
- [ ] 9.2 Implement the TypeScript compatibility adapter exposing the Better Auth client contract over the generated `/api/v1` client (signIn email/username, twoFactor, organization, apiKey, passkey, session, settings), and verify adapter unit tests for each mapped method and error mapping
- [ ] 9.3 Wire `ThemeProvider`, `AuthProvider`, TanStack Router `navigate`/`Link`, and the theme plugin in the root, and verify light/dark/system switching and no flash of wrong theme
- [ ] 9.4 Replace the bespoke auth screens with Better Auth UI sign-in, sign-up, two-factor challenge, forgot/reset password, and email verification views plus the auth path route, and verify login (email/username), generic failure, 2FA challenge, and registration scenarios through the browser
- [ ] 9.5 Add the settings area (account, security, appearance, organizations) with the profile, two-factor, passkey, linked-identity, API-key, and session-management cards, and verify each settings flow
- [ ] 9.6 Add the organization shell, switcher, and people/settings tabs with members, invitations, roles, and organization API keys, and verify organization management flows
- [ ] 9.7 Apply branding (name, logo, favicon, colors, accent) and the attribution footer across authenticated and sign-in screens, and verify each branding scenario

## 10. Frontend: admin console

- [ ] 10.1 Build the permission-aware admin shell and navigation gated by permissions and capability availability, and verify permitted sections show and unpermitted/ unavailable sections are hidden
- [ ] 10.2 Build the admin nodes and users screens (register/edit/remove/maintenance; roles, admin capability, disable/delete, reset link) with API error surfacing, and verify each screen scenario
- [ ] 10.3 Build the admin access-control screen (roles with permissions and node restrictions, assignment), and verify create, edit, delete-conflict, and assign scenarios
- [ ] 10.4 Build the admin organizations screen (list, inspect, update, delete, memberships), and verify list and delete-conflict scenarios
- [ ] 10.5 Build the admin servers screen with owner/organization filter, and verify all-servers listing and filtering
- [ ] 10.6 Build the admin general settings screen (branding, colors, theme, naming, favicon, attribution, auth providers), and verify save and apply across the panel
- [ ] 10.7 Add the admin volumes, networking, and monitoring screens behind capability availability checks, and verify they stay hidden until their endpoints exist and render when present

## 11. Verification

- [ ] 11.1 Run `just verify` and verify the full pipeline is green
- [ ] 11.2 Run `openspec validate --all --strict` and verify every change and spec is valid
