# Proposal

## Why

Server owners and permitted subusers cannot clone or migrate their own servers through the panel: `minimal-interface` temporarily removed the Clone and Migration sections from Server Settings and restricted `POST /api/v1/servers/{id}/clone` to administrators, while migration is already administrator-only. Once the temporary restriction is no longer needed, this change restores user-side cloning and node migration with an explicit permission model, safe state checks, and clear audit attribution.

## What Changes

- **Clone permission:** add `settings.clone` to the server permission catalog under the Settings area. The owning user, a member of the owning organization, an administrator holding `server update`, and a subuser granted `settings.clone` SHALL be allowed to clone a server. `POST /api/v1/servers/{id}/clone` SHALL authorize through the shared server access rules instead of an administrator-only check.
- **Migration permission:** add `settings.migrate` to the server permission catalog under the Settings area. The owning user, an organization member, an administrator holding `server update`, and a subuser granted `settings.migrate` SHALL be allowed to migrate a server. `POST /api/v1/servers/{id}/migrate` SHALL accept owners and permitted subusers instead of requiring an administrator.
- **Effective permissions endpoint:** expose `GET /api/v1/servers/{id}/permissions` returning the caller's effective server permission names so the interface can show Clone and Migration only when the caller may use them.
- **Server Settings entry points:** restore Clone and Migration sections on Server Settings for both virtual machines and containers, shown only when the caller holds the matching permission; the rest of the section layout stays as `minimal-interface` defines it.
- **Safeguards:** clone and migration SHALL refuse locked servers, servers in rescue mode, and servers in any state other than running or stopped with 409. Clone SHALL also refuse blank names with 422, name collisions with 409, and an unknown, offline, wrong-kind, or out-of-scope destination node. Migration SHALL keep the existing same-node (422), virtualization mismatch (422), live-unsupported (422), passthrough (409), destination capacity (409), and node-scope rules.
- **Audit and activity:** clone and migration requests SHALL record activity events naming the initiating actor; clone successes and failures SHALL name the new server and the failure reason, and migration outcomes SHALL name the destination node or the failure reason.
- **Out of scope:** disk-only pool migration, QCOW2 conversion, cross-cluster migration, and ownership transfer remain administrator-only or unchanged; no billing, quota, or pricing rules are added; the temporary `minimal-interface` restriction stays until this change is applied.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `vm-lifecycle`: restores user-side server clone, defines the `settings.clone` permission, clone ownership, destination node checks, busy, rescue, and locked safeguards, and clone activity events.
- `vm-migration`: restores user-side server migration, defines the `settings.migrate` permission, adds rescue and busy-state safeguards, node-scope checks, and migration activity events.
- `servers`: restores the Clone and Migration Server Settings sections for permitted callers, allows subusers holding the matching server permission to act, and adds the effective server permissions endpoint and catalog entries.

## Impact

`backend/crates/domain/domain-access` (server permission catalog and server access rules), `backend/crates/app/app-servers` (clone and migration authorization, effective permissions, destination checks, clone record copy, audit events), `backend/crates/http/http-servers` (clone, migration, and permissions routes), `backend/crates/http/http-core` (request actor carries administrative permissions), the generated OpenAPI client, `frontend/src/features/servers/detail` (Clone and Migration sections and permission gating), the server permission sheet and navigation tests, and backend and frontend tests covering authorization, safeguards, and audit events.
