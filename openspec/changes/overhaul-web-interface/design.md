# Design

## Context

See `proposal.md` for motivation and `specs/` for required behavior. Current state that constrains the approach:

- Backend auth is cookie-session (`tower-sessions` `MemoryStore`), Argon2id, TOTP as a field on `POST /api/v1/sessions`, `is_admin` boolean, flat `owner_id` on servers. No session persistence, no username, recovery codes, passkeys, OAuth/SSO, API keys, or organizations.
- `oauth2 = "5.0.0"` and `axum-login = "0.19.0"` are declared in `[workspace.dependencies]` but unused.
- Frontend is TanStack Router + Query + shadcn (`radix-nova`, Tailwind v4 CSS vars). `.dark` palette exists in `src/index.css` but nothing applies it; no `next-themes`. Auth screens are bespoke `useState` forms; `@tanstack/react-form` is unused.
- Better Auth UI components are copied source (`shadcn add @better-auth-ui/*`) whose data layer (`@better-auth-ui/react` hooks) calls methods on a Better Auth `authClient` object (`signIn.email`, `signIn.username`, `twoFactor.*`, `organization.*`, `apiKey.*`, `useSession`, …).

## Goals / Non-Goals

**Goals:**
- Adopt Better Auth UI's shadcn components as the auth/settings interface base with minimal divergence from the copied source.
- Keep the Rust backend idiomatic (REST + OpenAPI + cookie sessions), using established Rust crates rather than custom protocol implementations.
- Persist sessions, move to a permission model, and make organizations the ownership boundary for servers/volumes.
- Theme and branding driven by backend settings, applied to both authenticated and unauthenticated screens.
- Never render UI for a backend capability that does not exist.

**Non-Goals:**
- Introducing a Node/Better Auth server process or replacing the Rust auth service.
- Billing, LDAP, plugin-provided themes, or capabilities owned by the parity changes.
- Migrating existing users to a new password hashing scheme (Argon2id stays).

## Decisions

### 1. Better Auth UI components are adapted directly to panel-native hooks

The copied Better Auth UI components render against the panel's own hooks (`features/sessions/hooks.ts`, `features/settings/hooks.ts`) and the generated `/api/v1` client instead of a Better Auth client compatibility layer. Each component calls the panel endpoints it needs and maps panel errors to its visible error surface. The Rust backend keeps its idiomatic REST API and OpenAPI contract; no Better Auth server or client contract is introduced.

- **Why:** the user chose direct component adaptation over translating the full Better Auth client contract. It is cheaper and easier to maintain, keeps the interface on the panel's real API, and avoids a compatibility layer whose shapes drift from the components.
- **Alternative rejected:** a TypeScript adapter implementing the Better Auth client contract over the generated client. It requires mapping every plugin method and response shape while keeping unused Better Auth endpoints out of the backend contract.

### 2. Backend auth endpoints grow along REST conventions

New/changed endpoints follow `docs/agents/rest-api.md`: `POST /sessions` returns 202 with a challenge when 2FA is active and `POST /sessions/verifications` completes it; recovery codes, passkeys, email verification, password reset, organizations, roles, API keys, and SSO each get their own `http-*` resource crates and OpenAPI annotations. The adapted interface components call these endpoints directly through the generated client.

- **Why:** preserves the existing API contract, error format (RFC 9457), and codegen pipeline.

### 3. Session store moves to Postgres

Replace `tower_sessions::MemoryStore` with `tower-sessions-sqlx-store` (PostgreSQL). Sessions become durable and support device metadata (name, IP, user agent, last active), listing, revocation, and expiry. A domain `Session` record (or session metadata columns) backs the device-session API; the `CurrentUser` extractor continues to resolve the user from the stored `user_id` and now checks session validity.

- **Why:** current memory store is lost on restart, single-process, and cannot support device management or revocation. The SQLx store is the maintained path for Postgres with tower-sessions.
- **Alternative rejected:** `tower-sessions-seaorm-store` (inactive, maintainer recommends the SQLx store).

### 4. Organizations own servers and volumes

Servers and volumes gain an owner that is either a user or an organization (`owner_type` + `owner_id`, or an enum/optional pair). An organization has members with roles (`owner`, `admin`, `member`) and invitations. Authorization for a resource checks: personal owner, organization membership role, or admin permission. Existing servers migrate to their current user owner.

- **Why:** the user chose organizations as the ownership boundary. Keeping `owner_id` nullable or a tagged owner avoids rewriting every reference while allowing both.
- **Alternative rejected:** organizations as grouping only (no ownership) — smaller migration but does not meet the requested model.

### 5. Unified permission model replaces the admin boolean where permissions exist

A role holds permissions `<action> <resource>`; Root Admin bypasses checks. `is_admin` remains as a derived/reported flag for compatibility but authorization checks permissions. `CurrentUser`/`AdminOnly` become permission-aware (`RequirePermission` extractor or `Actor` carrying the permission set).

- **Why:** requested admin access control and node-restricted roles; the parity changes already specified a permission vocabulary.
- **Alternative rejected:** a separate ACL layer alongside roles — duplicates concepts.

### 6. API keys use bearer authentication with hashed secrets

API keys are stored hashed (secret shown once), carry owner, scope, expiry, and IP allowlist. `http-core` authenticates either the session cookie or a bearer key, intersecting key scope with the owner's current permissions.

- **Why:** required by the API-key capability; a single auth extractor keeps authorization uniform.

### 7. Rust crates for backend additions

Use established crates instead of custom implementations:
- TOTP/recovery: `totp-rs` (already used); recovery codes generated with `rand` and stored hashed.
- OIDC/OAuth: `openidconnect` (declared `oauth2` is unused; prefer `openidconnect` for OIDC discovery/token validation, and the `oauth2` crate for social OAuth providers).
- Passkeys/WebAuthn: `webauthn-rs`.
- Email (verification, reset, 2FA codes): `lettre`.
- Session store: `tower-sessions-sqlx-store`.
- CSRF protection for cookie-authenticated mutations: a CSRF crate/middleware or same-site cookie policy.
- API key hashing/encryption: existing `crypto` crate (Argon2 or SHA-256 for high-entropy keys) and secret encryption for TOTP secrets at rest.

### 8. Themes via `next-themes` with backend-driven defaults

`ThemeProvider` from `next-themes` wraps the app in `__root.tsx`; `themePlugin({ useTheme })` wires it into Better Auth UI. Appearance preference is stored per-user in profile preferences (backend) and falls back to local storage for anonymous visitors. The installation default and forced theme come from public branding/settings fetched before auth.

- **Why:** Better Auth UI's theme plugin explicitly integrates with `next-themes`; backend settings satisfy the admin default/forced-mode requirements.

### 9. Branding and general settings are backend-owned and publicly readable

An admin settings resource stores site name, logo, favicon, colors, accent, default theme, light/dark enablement, naming, and attribution visibility. A public endpoint serves the subset needed by the sign-in view. The interface applies CSS custom properties and document metadata from these values.

- **Why:** the backend owns business rules; public branding must render before authentication.

### 10. Admin console is permission-aware and feature-gated

The admin shell derives navigation from the caller's permissions and from which capabilities are integrated. Volume, networking, and monitoring pages are specified now but hidden until their endpoints exist (they arrive in `add-virtualizor-parity`). No control renders without a backing endpoint.

- **Why:** user instruction to avoid showing features before their integration; keeps the admin shell stable as capabilities land.

### 11. Interface refinements follow Better Auth UI source

Auth views copy the Better Auth UI card width (`w-full max-w-sm`) inside a centered full-height shell, with branding above and the attribution footer below. The organization switcher moves into the sidebar `UserButton` menu as a radio group with `Personal` first, followed by the account's organizations and a create-organization item; the theme picker uses the Better Auth UI tabs-in-menu pattern so organization options are the menu's only radio items. The invitation role field uses the standard shadcn/ui `Select` instead of a native select element.

### 12. Operator user management runs through `leaf-api user`

The panel binary gains a `user` subcommand (`create`, `edit`, `delete`, `admin`) wired to the existing auth and access services, with password reset revoking device sessions and the same delete protections as the admin API. The root `justfile` exposes it as `just user ...`, running inside the backend container against the dev Postgres (`API_DATABASE_URL`), so operators can create, edit, delete, or grant Root Admin without the web interface.

### 13. Administration navigation lives in the main sidebar

The admin layout no longer renders its own navigation; the main sidebar lists Overview and every visible admin section under the Administration category using the same permission and capability filter (`visibleSections`). The admin route layout keeps only the access guard and `<Outlet />`, so the accessible tree has one navigation landmark.

### 14. Reusable data grid and color picker components

Admin tables use a reusable `DataGridCard` wrapper around the copied ReUI data-grid primitives (`@reui/c-data-grid-19`) from the `@reui` registry configured in `components.json`. The admin users screen supplies columns with row actions in an overflow menu (Edit, Reset password, Delete); Edit consolidates profile, roles, administrator, and externally-managed state, and Delete uses a confirmation dialog. Branding colors use a local `components/ui/color-picker.tsx` implementing the shadcn.io color-picker API on Ark UI (`@ark-ui/react`): swatch preview, hex input, area, hue/alpha sliders, transparency grid, and `parseColor`. The shadcn.io registry itself requires an account token, so the component is included in the repo with the same documented parts and props. Successful admin mutations confirm through sonner toasts; inline alerts stay for API failures.

## Risks / Trade-offs

- **Compatibility adapter drift:** Better Auth UI copied components may call client methods or expect response shapes not yet mapped. → Keep the adapter typed against the component hooks; cover each plugin with tests against the panel API; document unsupported methods.
- **Large surface in one change:** auth, orgs, permissions, API keys, SSO, themes, branding, and admin console is broad. → Order tasks by dependency (sessions/permissions first, then features, then UI), and keep each task testable.
- **Organization ownership migration:** existing servers must move to user ownership without data loss. → Additive migration with a default owner type of user; test persistence with existing rows.
- **Permission model cutover:** replacing `is_admin` checks risks gaps. → Keep a permission-check contract suite and verify every admin endpoint has a permission test; Root Admin bypass covered.
- **Security-sensitive additions:** OAuth/OIDC, WebAuthn, recovery codes, API keys, CSRF. → Use established crates, store secrets hashed/encrypted, add CSRF protection for cookie mutations, and test refusal paths.
- **Scope split with parity changes:** overlapping capabilities were removed from their deltas. → Cross-reference this change in their tasks; the archive order should land this change's auth/permission foundation before parity features that depend on it.

## Migration Plan

1. Add session persistence and device-session metadata without changing login semantics.
2. Add username, profile preferences, and the two-step 2FA challenge (keeping existing accounts working).
3. Introduce roles/permissions and the organization ownership model with additive migrations; migrate existing servers to user ownership and existing admins to Root Admin.
4. Add API keys, SSO/OIDC, passkeys, recovery codes, and email flows.
5. Add theme/branding settings and the public branding endpoint.
6. Build the Better Auth UI adapter and replace the auth screens; build the admin console.
7. Rollback: each backend addition is additive (new tables/columns/endpoints); the frontend can revert to the previous screens while keeping the backend compatible.

## Open Questions

- Exact Better Auth UI registry items to install beyond auth, settings, user-button, two-factor, username, api-key, organization, sso, and theme (e.g., passkey, email-otp, multi-session, delete-user) can be selected during implementation without changing specs or approach.
