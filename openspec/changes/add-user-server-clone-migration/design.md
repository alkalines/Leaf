# Design

## Context

See `proposal.md` for motivation. Current state that shapes the approach:

- `minimal-interface` removes the Clone and Migration sections from Server Settings and restricts `POST /api/v1/servers/{id}/clone` to administrators in `ServerService::clone`; `POST /api/v1/servers/{id}/migrate` requires the administrative `server update` permission at the HTTP layer and an administrator flag in `ServerService::migrate`.
- The node gateway, jobs, and server state machine already implement clone and migration: `Server::begin_clone` and `Server::begin_migrate` allow only running or stopped servers, refuse locked servers, and clone refuses rescue mode; migration currently does not refuse rescue mode.
- `domain-access` already models server-scoped authorization with `ServerAccess`: Root Admin, the owning user, an organization member, and an administrator holding `server update` hold every server permission, a subuser holds only their explicit `ServerPermissionSet`, and invisible servers return 404 while visible servers without the permission return 403. `ServerAccess::effective_permissions()` returns the caller's effective permission set.
- `ServerPermission` is a closed catalog grouped by `ServerPermissionArea`; the `Settings` area currently holds rename, description, reinstall, and change-icon. `GET /api/v1/server-permissions` exposes the catalog and the server Access Control sheet renders it.
- `app-servers::ServerService::Actor` carries the user id, an administrator flag, organization memberships, and the node scope, but not the administrative permission set or subuser permissions, so the service currently authorizes by ownership and the administrator flag only.
- Audit events `ServerCloneRequested`, `ServerCloneSucceeded`, `ServerCloneFailed`, `ServerMigrationRequested`, `ServerMigrationSucceeded`, and `ServerMigrationFailed` already exist. Clone records all three events in the request; migration records the requested event with the initiating user and the worker records the outcome with its system context.
- The frontend Server Settings page has no effective server permissions source today; the session carries administrative permissions only, which cannot describe a subuser's per-server grants.

## Goals / Non-Goals

**Goals:**

- One authorization model for clone and migration: server-level permissions `settings.clone` and `settings.migrate` checked through `ServerAccess`, with owners, organization members, administrators holding `server update`, and permitted subusers allowed.
- The interface shows Clone and Migration only when the caller may use them, without implementing business rules in React.
- Clone and migration enforce the same safe states for every caller: locked, rescue, busy, destination kind/scope/capacity, and name rules.
- Clone records the source owner and configuration; audit events identify the initiating actor and outcome.

**Non-Goals:**

- User-side disk pool migration, QCOW2 conversion, cross-cluster migration, or ownership transfer.
- Changing the server state machine transitions, job types, node gateway protocol, or provider implementations.
- New billing, quota, or pricing rules for cloning or migration.
- Replacing the administrative `server update` permission or the existing organization membership model.

## Decisions

### 1. Clone and migration are server permissions under Settings

Add `ServerPermission::SettingsClone` (`settings.clone`) and `ServerPermission::SettingsMigrate` (`settings.migrate`) to the `Settings` area of the server permission catalog in `domain-access`. The catalog endpoint and the server Access Control permission sheet pick them up automatically from `ServerPermission::ALL` and `ServerPermission::area()`.

- **Why:** clone and migration are server-scoped settings actions like reinstall and rename, and the existing catalog already drives subuser grants and UI permission choices. Adding them there gives one vocabulary for owners, admins, and subusers.
- **Alternative rejected:** a separate admin-only boolean or a generic `settings.manage` permission. The boolean blocks subusers and repeats the temporary restriction; a single generic permission is too coarse and would let a subuser grant clone while withholding reinstall.

### 2. Authorization is resolved through `ServerAccess` in the app service

Extend `app_servers::service::Actor` to carry the actor's administrative `PermissionSet` alongside the existing administrator flag, and inject the `domain_access::SubuserRepository` port into `ServerService`. Build `ServerAccess` for a server and actor from the owner id or organization, organization memberships, administrative permissions, node scope, and the actor's subuser grant, then:

- `ServerService::clone` calls `access.require(ServerPermission::SettingsClone)`.
- `ServerService::migrate` calls `access.require(ServerPermission::SettingsMigrate)`.
- `ServerService::effective_permissions` returns `access.effective_permissions()` for the server.

`ServerAccess` already implements the policy: Root Admin, owner, organization member, and administrator with `server update` hold every server permission; a subuser holds only their explicit set; an invisible server is 404 and a visible server without the permission is 403. Because access resolution happens before destination validation, a stranger cannot learn whether a node or server name exists.

- **Why:** the backend owns authorization, and `ServerAccess` is already the single helper used by server-scoped endpoints. Reusing it avoids a second permission check path and keeps subuser, organization, and node-scope behavior consistent.
- **Alternative rejected:** checking `actor.is_admin` or `Permission::ServerUpdate` only in the HTTP handler. That blocks owners and subusers, and leaves the app service unable to answer effective permissions or enforce the rule for non-HTTP callers.

### 3. Effective permissions are exposed by a dedicated endpoint

Add `GET /api/v1/servers/{id}/permissions` returning `{ "permissions": ["..."] }` with the caller's effective server permission names in catalog order. The route authorizes through the same server access resolution, so an invisible server returns 404. The frontend Server Settings page queries it and renders Clone only when `settings.clone` is present and Migration only when `settings.migrate` is present.

- **Why:** a subuser's permissions are per server and cannot be derived from the session's administrative permissions, and React must not implement the rule. A dedicated endpoint keeps the server detail and list responses free of per-caller permission fields and their per-row lookup cost.
- **Alternative rejected:** adding `permissions` to every `ServerView`. List endpoints would compute effective permissions for every row and couple list payloads to the caller's identity. The alternative of always showing the sections and relying on 403 errors violates the permission-aware interface requirement.

### 4. Clone keeps the source owner and configuration

`ServerService::clone` loads and authorizes the source first, validates the name and destination node, then copies the source server's owner and configuration onto the new server record: kind, image, resource spec, template or ISO, hostname, and advanced VM configuration, plus the node's cloned provider id. The clone follows the existing provisioning flow (provisioning state, start job for a stopped source) and does not copy notes or tags.

Destination validation requires the node to exist, be online, serve the server's kind, and fall within the actor's node scope; unknown nodes return 404, offline nodes 409, wrong-kind nodes 422, and out-of-scope nodes 404. A blank name returns 422 and a duplicate name on the destination node returns 409.

- **Why:** the clone is a copy of the source for the same owner, and the `servers` spec requires cloning onto a live node of the same kind. Authorizing before validation prevents leaking node existence.
- **Alternative rejected:** always cloning onto the source node or into the caller's personal account. That breaks organization-owned servers and the chosen-node clone flow already specified.

### 5. Safeguards reuse the domain state machine

Clone and migration keep using `Server::begin_clone` and `Server::begin_migrate`. Migration changes to pass `refuse_in_rescue: true` so rescue mode refuses migration with 409 as it already refuses clone. Both operations refuse any state other than running or stopped, including provisioning, rebuilding, cloning, migrating, resizing, rescuing, restoring a backup, deleting, suspended, and error.

- **Why:** the state machine already encodes the busy-state and lock rules; rescue mode boots a rescue image and must not move to another node while active. Keeping the rules in the entity ensures every caller gets the same safeguards.
- **Alternative rejected:** filtering states in the HTTP handler. That duplicates the transition table and lets a service caller bypass the guard.

### 6. Audit events reuse the existing vocabulary

Clone continues to record `ServerCloneRequested`, `ServerCloneSucceeded`, and `ServerCloneFailed` from the request with the initiating actor's audit context, including the new server id and name on success and the failure reason on failure. Migration records `ServerMigrationRequested` with the initiating actor and the source and destination nodes; the worker keeps recording `ServerMigrationSucceeded` or `ServerMigrationFailed` with the destination node or the failure reason under its system context. Status transitions continue to be recorded with the previous and new status.

- **Why:** the event names and subjects already exist in the audit ledger and the server Activity Log reads the server audit feed. Changing only the authorization and safeguards avoids a new event taxonomy.
- **Alternative rejected:** introducing new user-side event names. That splits the activity feed by caller role and breaks existing audit queries.

### 7. HTTP routes accept the shared request actor

Switch `POST /api/v1/servers/{id}/clone` from `CurrentUser` to `http_core::Actor` so the handler has the caller's administrative permissions and audit context, and pass them into `app_servers::Actor`. Remove the `Permission::ServerUpdate` extractor from `POST /api/v1/servers/{id}/migrate`; both routes authorize through `ServerAccess` in the service, where an administrator with `server update` still passes because `ServerAccess` grants every server permission to that administrator. Document 403, 404, 409, and 422 responses on both routes and regenerate the OpenAPI client with `just gen-api`.

- **Why:** the administrative extractor rejects owners and subusers before the service can apply the server permission model. Passing the actor's permissions into the service keeps one authorization point and lets the admin path work unchanged through `ServerAccess`.
- **Alternative rejected:** keeping the admin extractor and branching in the handler for owners and subusers. That duplicates authorization and leaves the service unable to enforce the permission for other callers.

### 8. Server Settings restores the two sections behind permissions

`ServerSettingsSections` renders Clone and Migration for virtual machines and containers. The page loads `GET /api/v1/servers/{id}/permissions` and shows each section only when the corresponding permission is present; placement nodes are requested only when a visible section needs them. Lock and suspension and Ownership stay administrator-only. The sections keep their existing forms: clone name, include disks, and optional target node; migration target node and live or offline mode.

- **Why:** `minimal-interface` already defines the stacked section layout and the server-scoped sidebar. Restoring the sections conditionally preserves that layout and follows the permission-aware interface rule.
- **Alternative rejected:** gating with the session's `is_admin` flag. That hides the sections from owners and permitted subusers and misrepresents organization-owned access.

## Risks / Trade-offs

- [Adding `SubuserRepository` to `ServerService` widens its constructor and test fixtures] → Keep the port optional-free and build access only where needed; update fixtures once in the service tests.
- [Two permission names extend the catalog used by `add-pelican-parity`'s subuser spec] → When both changes land, update the catalog enumeration and permission sheet tests to include `settings.clone` and `settings.migrate`.
- [Migration outcome events remain worker-attributed] → The requested event carries the initiating user and the outcome event carries the destination or reason; if per-user outcome attribution is required later, carry the actor id on the migrate job.
- [Clone record copying can drift from the server record fields] → Copy the configuration fields in one constructor path and cover the copied fields with a service test.
- [Node-scope checks could hide a valid destination from a restricted admin] → Return 404 for out-of-scope nodes, matching the existing node-restricted role behavior, and list only permitted nodes in the placement picker.

## Open Questions

None.
