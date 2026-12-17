# Tasks

## 1. Session persistence and device sessions

- [x] 1.1 Add the `sessions` table, domain `Session` entity, and repository with device metadata (name, IP, user agent, created, last active, expiry), and verify unit and persistence contract tests cover creation, lookup, expiry, and revocation
- [x] 1.2 Replace the in-memory tower-sessions store with `tower-sessions-sqlx-store` (Postgres) and make `CurrentUser` validate the stored session, and verify a session survives an API restart and a revoked session stops authenticating
- [x] 1.3 Add device-session endpoints (`GET /sessions`, `PATCH /sessions/{id}`, `DELETE /sessions/{id}`, revoke others) and revoke-other-sessions on password change/reset, and verify each session scenario over HTTP
- [x] 1.4 Add configurable inactivity and remember-me expiry settings and verify expired sessions stop authenticating

## 2. Users: username, profile, password reset

- [x] 2.1 Add the unique lowercase `username` column and value object to `domain-users`, usable as a login identifier, and verify lowercase storage, duplicate conflict, and username login scenarios
- [x] 2.2 Add profile preferences (display name, language, timezone, avatar, customization) with validation and the avatar provider setting, and verify valid/invalid preference and avatar scenarios
- [x] 2.3 Add throttled email change requiring the current password (max three in 24h), and verify change, fourth-change 429, and same-email scenarios
- [x] 2.4 Add external identifier and externally-managed flag with change refusal and admin lookup, and verify unique, locked, found, and not-found scenarios
- [x] 2.5 Add password reset (single-use expiring token, uniform response for unknown email) and email verification (signed expiring link, email change clears verification), and verify each scenario
- [x] 2.6 Add recovery codes issued on 2FA activation, recovery-code login consuming the code, and regeneration, and verify login, reuse refusal, and regeneration scenarios

## 3. Two-factor challenge, email MFA, required levels

- [x] 3.1 Change login to return a two-factor challenge (202) instead of an authenticated session when 2FA is active, and add `POST /sessions/verifications` to complete with TOTP, recovery, or email code, and verify the challenge, success, failure, and no-session-before-verification scenarios
- [x] 3.2 Add email second factor with single-use time-limited codes and delivery, and verify email-code login, expiry, and reuse refusal
- [x] 3.3 Add the installation two-factor requirement levels (none, admins, all) and restrict unenrolled covered users to setup and logout, and verify both levels
- [x] 3.4 Add optional login captcha with a pluggable provider, and verify missing and valid captcha scenarios

## 4. Roles, permissions, and access control

- [x] 4.1 Add the permission vocabulary (`<action> <resource>` plus special permissions), the Root Admin seed, and role/permission entities to `domain-users` with migration, and verify every permission string and Root Admin bypass
- [x] 4.2 Implement the roles service and repository (CRUD, assign/remove, node restriction), and verify assigned-role deletion conflict, Root Admin protection, and node-restricted visibility
- [x] 4.3 Make authorization permission-aware across `http-core` and every admin endpoint, replacing the `is_admin` check where a permission exists, and verify a permitted user passes and an unpermitted user gets 403 on each admin route
- [x] 4.4 Add node-restricted role scoping to node/server/allocation queries, and verify restricted visibility and 404 on other-node targets
- [x] 4.5 Add the permission catalog endpoint and the caller's effective permissions on the session/user response, and verify the catalog and effective-permission reads

## 5. Organizations

- [x] 5.1 Add the `organizations`, `organization_members`, and `organization_invitations` tables, domain entities, and repositories, and verify slug uniqueness, membership, and invitation contract tests
- [x] 5.2 Implement the organizations service (create, update, delete, members, roles, invitations, accept/reject, expiry), and verify membership escalation refusal, invitation expiry, and duplicate membership conflict
- [x] 5.3 Add organization ownership to servers and volumes (owner is a user or an organization) with additive migration defaulting existing rows to their user owner, and verify organization-owned creation, member access, outsider refusal, and ownership transfer
- [x] 5.4 Add organization-scoped authorization to server and volume endpoints and the admin organization management endpoints, and verify member allow/deny and admin list/delete-conflict scenarios
- [x] 5.5 Add the active-organization selection to the interface and session preference persistence, and verify switch and persistence scenarios

## 6. API keys

- [x] 6.1 Add the `api_keys` table, domain entity, repository, and service (create with one-time secret, list metadata, revoke, expiry, IP allowlist, last-used, scope bounded by owner), and verify each contract scenario
- [x] 6.2 Add bearer API-key authentication to `http-core` intersecting scope with owner permissions, and verify authenticate, unknown 401, expired 401, out-of-allowlist 403, read-only write 403, and no-session-combination scenarios
- [x] 6.3 Add organization-owned API key management bounded by creator permissions, and verify owner create, member refusal, and owner-permission-loss scenarios
- [x] 6.4 Add the API key endpoints with OpenAPI annotations, and verify the list/create/revoke flow hides the secret after creation

## 7. SSO and OAuth

- [x] 7.1 Add generic OIDC provider configuration (issuer, client id/secret, scopes, callback) with validation, sign-in, and identity linking/unlinking using `openidconnect`, and verify OIDC sign-in, incomplete config 422, invalid assertion refusal, and link/unlink scenarios
- [x] 7.2 Add social OAuth provider configuration and sign-in using the `oauth2` crate, and verify provider offered on sign-in and incomplete config 422
- [x] 7.3 Add organization SSO provider configuration and email-first discovery, and verify SSO redirect and fallback to password methods
- [x] 7.4 Add signed, expiring session handoff tokens and console session reuse, and verify valid, forged, expired, and no-relogin console scenarios
- [x] 7.5 Add passkey registration/login/removal using `webauthn-rs`, and verify register, sign-in, remove refusal, and last-method refusal scenarios

## 8. Themes and branding

- [x] 8.1 Add the settings storage for general branding (site name, logo, favicon, primary color, accent, default theme, light/dark enablement, naming, attribution) with validation and admin endpoints, and verify save, persistence, and invalid-logo 422 scenarios
- [x] 8.2 Add the public branding endpoint serving the unauthenticated subset, and verify branding renders before sign-in
- [x] 8.3 Add per-user appearance preference storage and default/forced-theme resolution, and verify default, forced, user-override, disabled-mode, and persisted-preference scenarios
- [x] 8.4 Add the "Powered by Alkalines Leaf" footer metadata and hide toggle, and verify shown, hidden, and metadata scenarios

## 9. Frontend: panel-native auth UI and settings

- [x] 9.1 Add `next-themes` and the copied shadcn auth, settings, user-button, two-factor, username, api-key, organization, sso, and theme components, and verify the components install and build
- [x] 9.2 Adapt the copied auth, settings, organization, and account components directly to the panel-native hooks and generated `/api/v1` client (no Better Auth client compatibility layer), and verify the component flows and error mapping
- [x] 9.3 Wire `BrandingProvider` and `PanelThemeProvider` in the root, and verify light/dark/system switching and no flash of wrong theme
- [x] 9.4 Replace the bespoke auth screens with the panel-native sign-in, sign-up, two-factor challenge, forgot/reset password, and email verification views plus the auth path routes, and verify login (email/username), generic failure, 2FA challenge, and registration scenarios through the browser
- [x] 9.5 Add the settings area (account, security, appearance, organizations) with the profile, two-factor, passkey, linked-identity, API-key, and session-management cards, and verify each settings flow
- [x] 9.6 Add the organization shell, switcher, and people/settings tabs with members, invitations, roles, and organization API keys, and verify organization management flows
- [x] 9.7 Apply branding (name, logo, favicon, colors, accent) and the attribution footer across authenticated and sign-in screens, and verify each branding scenario
- [x] 9.8 Match the auth shell and every auth card to the Better Auth UI centered `max-w-sm` layout and verify the sign-in and sign-up cards span the standard auth column
- [x] 9.9 Move the organization switcher into the sidebar user menu with Personal first, organizations after, and Create organization, and verify Personal is always offered and clears the active organization
- [x] 9.10 Replace the native invitation role select with the standard shadcn/ui select and verify the role choice submits the selected role

## 10. Frontend: admin console

- [x] 10.1 Build the permission-aware admin shell and navigation gated by permissions and capability availability, and verify permitted sections show and unpermitted/ unavailable sections are hidden
- [x] 10.2 Build the admin nodes and users screens (register/edit/remove/maintenance; roles, admin capability, disable/delete, reset link) with API error surfacing, and verify each screen scenario
- [x] 10.3 Build the admin access-control screen (roles with permissions and node restrictions, assignment), and verify create, edit, delete-conflict, and assign scenarios
- [x] 10.4 Build the admin organizations screen (list, inspect, update, delete, memberships), and verify list and delete-conflict scenarios
- [x] 10.5 Build the admin servers screen with owner/organization filter, and verify all-servers listing and filtering
- [x] 10.6 Build the admin general settings screen (branding, colors, theme, naming, favicon, attribution, auth providers), and verify save and apply across the panel
- [x] 10.7 Add the admin volumes, networking, and monitoring screens behind capability availability checks, and verify they stay hidden until their endpoints exist and render when present
- [x] 10.8 Move admin navigation into the main sidebar Administration category with permission-filtered sections and remove the nested admin sidebar, and verify the navigation links and gating
- [x] 10.9 Add the reusable card-framed data-grid component from `@reui/c-data-grid-19`, use it for admin tables, and refactor admin users to a row actions menu with a consolidated edit dialog and confirmed deletion, and verify edit, role assignment, and delete flows
- [x] 10.10 Add the shadcn-style color picker component and use it for branding colors, and verify editing and saving a color
- [x] 10.11 Replace inline success messages in the admin screens with sonner toasts, and verify the confirmation appears after saving

## 11. Operator user management

- [x] 11.1 Add the `leaf-api user create|edit|delete|admin` command wired to the auth and access services, with parsing and service tests covering create, edit, password reset revoking sessions, delete protections, and Root Admin grant
- [x] 11.2 Expose the operator user command through `just user` against the dev database and verify the recipe invokes the command

## 12. Verification

- [x] 12.1 Run `just verify` and verify the full pipeline is green
- [x] 12.2 Run `openspec validate --all --strict` and verify every change and spec is valid
