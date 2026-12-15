# Tasks

## 1. Authentication

- [x] 1.1 Implement registration and login in `app-auth` over the user repository and hasher ports, and verify the tests for registration, taken email, correct and wrong credentials pass
- [x] 1.2 Implement 2FA activation, confirmation, deactivation, and the login second gate, and verify the TOTP lifecycle tests pass
- [x] 1.3 Implement password change requiring the current password, and verify the change and wrong-current-password tests pass

## 2. Nodes

- [x] 2.1 Implement node administration (register, list, inspect, update, remove) with the servers-present conflict, and verify the administration tests pass
- [x] 2.2 Implement heartbeat handling and liveness derivation (online/offline from last-seen), and verify the heartbeat and silent-node tests pass

## 3. Servers and provisioning

- [x] 3.1 Implement owner-or-admin authorization on every server use case, and verify the owner, stranger, and admin access tests pass
- [x] 3.2 Implement server creation with the live-node rule, and verify the online-node and offline-node tests pass
- [x] 3.3 Implement the provisioning and deletion job handlers (state-driven, idempotent) and the power-action handler, and verify the success and failure paths of each pass over fakes

## 4. Verification

- [x] 4.1 Run `just test` and verify every use case's tests are green
