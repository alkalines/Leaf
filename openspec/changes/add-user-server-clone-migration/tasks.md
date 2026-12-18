# Tasks

## 1. Permissions and server access

- [ ] 1.1 Add `SettingsClone` (`settings.clone`) and `SettingsMigrate` (`settings.migrate`) to the `ServerPermission` catalog under the Settings area in `domain-access`; write red catalog tests asserting both names appear under Settings and are accepted in a `ServerPermissionSet`, then verify the focused tests pass.
- [ ] 1.2 Extend `app_servers::service::Actor` with the administrative permission set and inject the `SubuserRepository` port into `ServerService`; build `ServerAccess` per server and add `ServerService::effective_permissions`; write red tests for owner, organization member, administrator with `server update`, administrator without `server update`, subuser with and without the permissions, and a stranger, then verify the focused tests pass.

## 2. Clone restoration

- [ ] 2.1 Replace the administrator-only guard in `ServerService::clone` with `ServerAccess::require(ServerPermission::SettingsClone)`, authorize before destination validation, require a chosen destination node to exist, be online, serve the server's kind, and be inside the actor's node scope, and copy the source owner and configuration onto the clone record; write red service tests for the permission and destination cases and verify the focused tests pass.
- [ ] 2.2 Ensure clone records requested, succeeded, and failed activity events with the initiating actor, the new server id, and the failure reason; write red audit tests and verify the focused tests pass.
- [ ] 2.3 Switch `POST /api/v1/servers/{id}/clone` to the shared request actor, document the 403, 404, 409, and 422 responses, and write red router tests for owner, permitted subuser, unpermitted subuser, administrator without `server update`, and stranger; verify the focused tests pass.

## 3. Migration restoration

- [ ] 3.1 Replace the administrator-only check in `ServerService::migrate` with `ServerAccess::require(ServerPermission::SettingsMigrate)`, refuse migration while rescue mode is enabled, and validate the destination node's node scope; write red service tests for owner, organization member, permitted and unpermitted subusers, administrator with and without `server update`, rescue, locked, busy, and out-of-scope destination, then verify the focused tests pass.
- [ ] 3.2 Switch `POST /api/v1/servers/{id}/migrate` to the shared request actor, remove the admin-only `server update` extractor, document the 403, 404, 409, and 422 responses, and keep the requested event attributed to the initiating actor; write red router tests and verify the focused tests pass.

## 4. Effective permissions endpoint and client

- [ ] 4.1 Add `GET /api/v1/servers/{id}/permissions` returning the caller's effective server permission names and 404 for invisible servers; write red router tests for owner, organization member, administrator with `server update`, subuser, and stranger, then regenerate the OpenAPI client with `just gen-api`.
- [ ] 4.2 Update the server permission sheet tests and any catalog enumeration so `settings.clone` and `settings.migrate` appear under Settings.

## 5. Server Settings interface

- [ ] 5.1 Restore the Clone and Migration sections in `ServerSettingsSections` for virtual machines and containers, gated by `GET /api/v1/servers/{id}/permissions`, loading placement nodes only when a visible section needs them, and keeping Lock and suspension and Ownership administrator-only; write red component tests for owner, administrator, permitted and unpermitted subusers, and container settings, then verify they pass.
- [ ] 5.2 Verify the server Activity Log shows clone and migration events with their actor and outcome; add a red component or router test where coverage is missing and verify it passes.

## 6. Verification and documentation

- [ ] 6.1 Update the `servers`, `vm-lifecycle`, and `vm-migration` delta specs if implementation reveals behavior differences, update `docs/agents/interface.md` and `docs/agents/frontend.md` where the settings sections or permissions endpoint are documented, then run `just verify` and `openspec validate --all --strict`.
